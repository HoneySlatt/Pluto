//! Which thread events deserve a notification (`threadNotifications.ts`):
//! a thread finished, failed, hit a usage limit, or needs input or approval.
//! Shared by the desktop's notifications and the phone's background service.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use crate::model::{RunSummary, Thread};
use crate::timeline::parse_time;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Approval,
    Input,
    Working,
    /// Stopped, with background work that will wake it (runtime `idle`), or waiting for another
    /// thread.
    Waiting,
    Failed,
    /// Failed on a usage limit.
    Limited,
    Ready,
}

/// `resolveThreadListStatus`.
pub fn status(thread: &Thread) -> Status {
    let subagent = thread.pending_subagent_request.as_deref();
    let runtime = thread.runtime.as_ref();
    if thread.has_pending_approvals || subagent == Some("approval") {
        Status::Approval
    } else if thread.has_pending_user_input || subagent == Some("user_input") {
        Status::Input
    } else if runtime.is_some_and(|r| r.status == "idle")
        || (runtime.is_some_and(|r| r.status == "running")
            && thread.blocked_on_thread_wait == Some(true))
    {
        Status::Waiting
    } else if runtime.is_some_and(|r| r.is_active()) {
        Status::Working
    } else if let Some(runtime) = runtime.filter(|r| r.status == "failed") {
        if runtime.last_error_class.as_deref() == Some("usage_limit") {
            Status::Limited
        } else {
            Status::Failed
        }
    } else {
        Status::Ready
    }
}

/// `resolveThreadListRowStatus`: the status in a list of threads, for a user who last read
/// `thread` at `visited`. A failure that was opened since is over there, as an end is.
pub fn row_status(thread: &Thread, visited: Option<&str>) -> Status {
    let status = status(thread);
    let failed = thread.latest_run.as_ref().filter(|r| r.status == "failed");
    match failed {
        // What failed without a run has no time to compare: it stays.
        Some(run) if status == Status::Failed && !unseen_failure(run, visited) => Status::Ready,
        _ => status,
    }
}

/// `hasUnseenRunFailure`: a time that is missing, or cannot be read, hides no failure.
pub(crate) fn unseen_failure(run: &RunSummary, visited: Option<&str>) -> bool {
    // A run of older data that says no end is dated by its start.
    let failed = run.completed_at.as_deref().or(run.started_at.as_deref());
    let failed = failed.or(run.requested_at.as_deref()).and_then(parse_time);
    match failed.zip(visited.and_then(parse_time)) {
        Some((failed, visited)) => failed > visited,
        None => true,
    }
}

/// `canMarkLatestRunUnread`: whether the end of the latest run left something to read. One that was
/// stopped or cancelled did not, nor did a scheduled check that said nothing.
pub fn left_something_to_read(thread: &Thread) -> bool {
    let run = thread.latest_run.as_ref();
    run.is_some_and(|run| {
        run.completed_at.is_some() && !matches!(run.status.as_str(), "interrupted" | "cancelled")
    }) && thread.latest_run_quiet != Some(true)
}

/// `hasUnseenCompletion`: whether `thread` left something to read since the user last read it, at
/// `visited`. A thread never read counts as read.
pub fn is_unread(thread: &Thread, visited: Option<&str>) -> bool {
    let run = thread.latest_run.as_ref();
    let ended = run.and_then(|run| run.completed_at.as_deref());
    let Some((ended, visited)) = ended.and_then(parse_time).zip(visited) else {
        return false;
    };
    left_something_to_read(thread) && parse_time(visited).is_none_or(|visited| ended > visited)
}

/// `RELEASED_COMPLETION_GRACE_MS`: how long the end of a run that background work began waits
/// before it is told. The last line of a monitor may begin one more run at once.
const GRACE: Duration = Duration::from_secs(5);

/// The name of what `thread`, at `state`, needs the user for. A request has one of its own, its id,
/// which both servers send: a message queued meanwhile becomes the latest run, and the request
/// stays the same. A wait on something to do, which has no card, and a failure are their run's.
fn attention(thread: &Thread, state: Status) -> Option<String> {
    let own = thread.pending_runtime_request.as_ref();
    let below = thread.pending_subagent_request_id.as_deref();
    let (kind, request) = match state {
        Status::Approval if thread.has_pending_approvals => ("approval", own.map(|own| &*own.id)),
        Status::Approval => ("approval", below),
        Status::Input => match own.filter(|own| own.kind == "user_input") {
            Some(question) => ("input", Some(&*question.id)),
            None if thread.pending_subagent_request.is_some() => ("input", below),
            None => ("action", None),
        },
        Status::Failed => ("failed", None),
        Status::Limited => ("limited", None),
        Status::Working | Status::Waiting | Status::Ready => return None,
    };
    Some(match request {
        Some(id) => format!("{kind}:{id}"),
        None => of_the_run(thread, kind),
    })
}

fn of_the_run(thread: &Thread, kind: &str) -> String {
    let run = thread.latest_run.as_ref().map(|run| run.run_id.as_str());
    format!("{}:{kind}", run.unwrap_or_default())
}

/// The name that [`Heard`] gave the same before it knew the requests' own.
fn former_attention(thread: &Thread, state: Status) -> Option<String> {
    match state {
        Status::Approval => Some(of_the_run(thread, "approval")),
        Status::Input => Some(of_the_run(thread, "input")),
        _ => None,
    }
}

struct Note {
    thread: Arc<Thread>,
    /// What needed the user since the thread last needed nothing, the present one last: a request
    /// that another one hid for a while is not told again.
    attended: Vec<String>,
    /// When the latest run that was told, or left unsaid, completed.
    completion: Option<i64>,
}

impl Note {
    /// Whether `attention`, what the thread needs the user for now, is still to tell.
    fn attend(&mut self, attention: Option<String>) -> bool {
        let Some(attention) = attention else {
            self.attended.clear();
            return false;
        };
        let told = self.attended.iter().position(|told| *told == attention);
        if let Some(told) = told {
            self.attended.remove(told);
        }
        self.attended.push(attention);
        told.is_none()
    }
}

/// The end of a run that waits for [`GRACE`].
struct End {
    /// When the run completed.
    completed: i64,
    /// Since when it waits, on the clock of [`Scanner::released`], once that saw it.
    since: Option<Duration>,
}

/// What the last scan saw of each thread.
#[derive(Default)]
pub struct Scanner {
    previous: HashMap<String, Note>,
    /// The ends still to tell, by thread.
    waiting: BTreeMap<String, End>,
    lists_asides: bool,
}

/// What was told so far, small enough to outlive the program: a client that starts again, or finds
/// its server again, tells from it what happened meanwhile. A run that ended before the last one
/// heard of, but was told only once its background work ended, is the one thing it misses.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Heard {
    /// When the latest completed run ended, in milliseconds.
    pub completion: Option<i64>,
    /// What needed the user, by thread ([`attention`], or [`former_attention`]).
    pub attention: BTreeMap<String, String>,
    /// When the runs whose end is still to tell completed, by thread.
    #[serde(default)]
    pub waiting: BTreeMap<String, i64>,
}

impl Heard {
    /// What was told of `thread`, at `state`.
    fn of(&self, thread: &Arc<Thread>, state: Status) -> Note {
        let told = self.attention.get(&thread.id).map(|told| {
            let same = former_attention(thread, state).as_ref() == Some(told);
            let named = attention(thread, state).filter(|_| same);
            named.unwrap_or_else(|| told.clone())
        });
        // An end that waited is news, though others that came after it were told.
        let waiting = self
            .waiting
            .get(&thread.id)
            .map(|end| end.saturating_sub(1));
        Note {
            thread: thread.clone(),
            attended: told.into_iter().collect(),
            completion: waiting.map_or(self.completion, |before| self.completion.min(Some(before))),
        }
    }
}

/// Something a thread did that the user should hear about.
#[derive(Debug, PartialEq)]
pub struct Event {
    pub thread_id: String,
    pub completion: bool,
    pub title: &'static str,
    pub body: String,
}

impl Event {
    fn of(thread: &Thread, title: &'static str) -> Self {
        Self {
            thread_id: thread.id.clone(),
            completion: title == COMPLETED,
            title,
            body: thread.title.clone(),
        }
    }
}

const COMPLETED: &str = "Thread completed";

impl Scanner {
    /// For a client whose lists hold side chats and workflows' steps among the other threads.
    pub fn with_asides() -> Self {
        Self {
            lists_asides: true,
            ..Self::default()
        }
    }

    /// Whether the client lists `thread`.
    fn lists(&self, thread: &Thread) -> bool {
        thread.is_listed() || (self.lists_asides && !thread.is_subagent())
    }

    /// What was told so far, for [`Self::scan_since`].
    pub fn heard(&self) -> Heard {
        let notes = self.previous.iter();
        let waiting = self.waiting.iter();
        Heard {
            completion: self.previous.values().filter_map(|n| n.completion).max(),
            attention: notes
                .filter_map(|(id, note)| Some((id.clone(), note.attended.last()?.clone())))
                .collect(),
            waiting: waiting
                .map(|(id, end)| (id.clone(), end.completed))
                .collect(),
        }
    }

    /// The events in `threads` since the last scan. A thread seen for the
    /// first time only sets its baseline. An end that waits is told by [`Self::released`].
    pub fn scan(&mut self, threads: &[Arc<Thread>]) -> Vec<Event> {
        self.compare(threads, None)
    }

    /// As [`Self::scan`], but a thread seen for the first time tells what it did since `heard`.
    pub fn scan_since(&mut self, threads: &[Arc<Thread>], heard: &Heard) -> Vec<Event> {
        self.compare(threads, Some(heard))
    }

    /// Takes `threads` as they are, which the client had not listed before: what they did until now
    /// is no news.
    pub fn learn(&mut self, threads: &[Arc<Thread>]) {
        let mut fresh = Self {
            lists_asides: self.lists_asides,
            ..Self::default()
        };
        fresh.compare(threads, None);
        for (id, note) in fresh.previous {
            self.previous.entry(id).or_insert(note);
        }
    }

    /// The ends that waited long enough at `now`, and how long the next one still waits. Called
    /// after each scan, where the ones it brings begin to wait, then once that time is over. `now`
    /// is the time since any moment, the same each time; [`Duration::MAX`] ends every wait.
    pub fn released(&mut self, now: Duration) -> (Vec<Event>, Option<Duration>) {
        let mut events = Vec::new();
        let mut next: Option<Duration> = None;
        let previous = &mut self.previous;
        self.waiting.retain(|id, end| {
            // A clock set back makes a wait start over, not last as long as it went back.
            let since = end.since.map_or(now, |since| since.min(now));
            end.since = Some(since);
            let left = since.saturating_add(GRACE).saturating_sub(now);
            if !left.is_zero() {
                next = Some(next.map_or(left, |next| next.min(left)));
                return true;
            }
            if let Some(note) = previous.get_mut(id) {
                note.completion = Some(end.completed);
                events.push(Event::of(&note.thread, COMPLETED));
            }
            false
        });
        (events, next)
    }

    fn compare(&mut self, threads: &[Arc<Thread>], heard: Option<&Heard>) -> Vec<Event> {
        let mut previous = std::mem::take(&mut self.previous);
        let mut events = Vec::new();
        for thread in threads {
            let seen = match previous.remove(&thread.id) {
                // The same thread cannot produce a new notification.
                Some(seen) if Arc::ptr_eq(&seen.thread, thread) => {
                    self.previous.insert(thread.id.clone(), seen);
                    continue;
                }
                seen => seen,
            };
            let run = thread.latest_run.as_ref();
            let mut state = status(thread);
            if state == Status::Ready && run.is_some_and(|run| run.status == "failed") {
                state = Status::Failed;
            }
            let prior = seen.or_else(|| Some(heard?.of(thread, state)));
            let known = prior.is_some();
            let mut note = prior.unwrap_or_else(|| Note {
                thread: thread.clone(),
                attended: Vec::new(),
                completion: None,
            });
            note.thread = thread.clone();
            let asks = note.attend(attention(thread, state));
            // What the agent awaits holds the end; what it leaves running (a dev server) does not.
            let completed = run
                .filter(|run| run.status == "completed" && !thread.background_holds_end())
                .filter(|_| state == Status::Ready)
                .and_then(|run| parse_time(run.completed_at.as_deref()?))
                .map(|at| at.timestamp_millis())
                .filter(|at| note.completion.is_none_or(|told| *at > told));
            // A thread the lists leave out says nothing of its own: what a
            // subagent or a side chat asks shows on the thread above it. It
            // has a baseline all the same, for a workflow's step, which is
            // listed as soon as it asks.
            let heard_of = known && thread.archived_at.is_none() && self.lists(thread);
            let ends = completed.is_some()
                && heard_of
                && thread.latest_run_stop_requested != Some(true)
                && thread.latest_run_quiet != Some(true);
            let waits =
                completed.filter(|_| ends && thread.latest_run_background_wake == Some(true));
            match waits {
                Some(completed) => {
                    let waiting = self.waiting.get(&thread.id);
                    if waiting.is_none_or(|end| end.completed != completed) {
                        let since = None;
                        let end = End { completed, since };
                        self.waiting.insert(thread.id.clone(), end);
                    }
                }
                None => {
                    self.waiting.remove(&thread.id);
                    note.completion = completed.or(note.completion);
                }
            }
            self.previous.insert(thread.id.clone(), note);
            // Where a side chat is listed too, its thread still says what it asks, once for both.
            let above = |other: &Arc<Thread>| {
                other.archived_at.is_none()
                    && thread.lineage.parent_thread_id.as_ref() == Some(&other.id)
            };
            let told_above = matches!(state, Status::Approval | Status::Input)
                && thread.is_side_chat()
                && threads.iter().any(above);
            if asks && heard_of && !told_above {
                let title = match state {
                    Status::Approval => "Approval needed",
                    Status::Limited => "Usage limit reached",
                    Status::Failed => "Thread failed",
                    _ => "Input needed",
                };
                events.push(Event::of(thread, title));
            } else if ends && waits.is_none() {
                events.push(Event::of(thread, COMPLETED));
            }
        }
        self.waiting.retain(|id, _| self.previous.contains_key(id));
        events
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::model::RunSummary;

    fn thread(id: &str, run: Option<(&str, &str, Option<&str>)>) -> Arc<Thread> {
        Arc::new(Thread {
            id: id.into(),
            title: format!("Thread {id}"),
            created_at: "2026-10-28T10:00:00.000Z".into(),
            updated_at: "2026-10-28T10:00:00.000Z".into(),
            latest_run: run.map(|(run_id, status, completed_at)| RunSummary {
                run_id: run_id.into(),
                status: status.into(),
                completed_at: completed_at.map(Into::into),
                ..Default::default()
            }),
            ..Default::default()
        })
    }

    #[test]
    fn a_finished_run_notifies_once_and_a_new_thread_only_sets_its_baseline() {
        let mut notes = Scanner::default();
        let running = thread("a", Some(("r1", "running", None)));
        assert!(notes.scan(&[running]).is_empty());
        let done = thread(
            "a",
            Some(("r1", "completed", Some("2026-10-28T10:05:00.000Z"))),
        );
        let events = notes.scan(std::slice::from_ref(&done));
        assert_eq!(
            events,
            [Event {
                thread_id: "a".into(),
                completion: true,
                title: "Thread completed",
                body: "Thread a".into(),
            }]
        );
        // The same run seen again, as a new object after a reload, stays quiet.
        let reloaded = thread(
            "a",
            Some(("r1", "completed", Some("2026-10-28T10:05:00.000Z"))),
        );
        assert!(notes.scan(&[reloaded]).is_empty());
        // A thread that arrives already finished does not notify.
        let other = thread(
            "b",
            Some(("r2", "completed", Some("2026-10-28T10:06:00.000Z"))),
        );
        assert!(notes.scan(&[done, other]).is_empty());
    }

    /// A client that starts again tells what happened while it was not running, once.
    /// Read late, from a page: only what happens next is told.
    #[test]
    fn what_a_thread_did_before_it_was_read_is_no_news() {
        let ended = thread(
            "old",
            Some(("r1", "completed", Some("2026-10-28T10:00:01.000Z"))),
        );
        let known = thread("new", Some(("r1", "running", None)));
        let mut notes = Scanner::default();
        notes.scan(std::slice::from_ref(&known));
        let heard = notes.heard();
        // What it knew better stays: the end of `new` is still to tell.
        let done = thread(
            "new",
            Some(("r1", "completed", Some("2026-10-28T10:00:05.000Z"))),
        );
        notes.learn(&[ended.clone(), done.clone()]);
        let told = |events: Vec<Event>| -> Vec<String> {
            events.into_iter().map(|event| event.thread_id).collect()
        };
        let now = [ended, done.clone()];
        assert_eq!(told(notes.scan_since(&now, &heard)), ["new"]);
        let next = thread("old", Some(("r2", "failed", None)));
        assert_eq!(told(notes.scan(&[next, done])), ["old"]);
    }

    #[test]
    fn what_was_heard_tells_a_new_scanner_what_it_missed() {
        let (before, after) = ("2026-10-28T10:05:00.000Z", "2026-10-28T10:09:00.000Z");
        let asks = |id: &str, run: &str| {
            let mut thread = (*thread(id, Some((run, "waiting", None)))).clone();
            thread.has_pending_user_input = true;
            Arc::new(thread)
        };
        let mut notes = Scanner::default();
        notes.scan(&[
            thread("done", Some(("r1", "completed", Some(before)))),
            thread("ends", Some(("r2", "running", None))),
            thread("stops", Some(("r3", "running", None))),
            asks("asked", "r4"),
        ]);
        let heard = notes.heard();
        let text = serde_json::to_string(&heard).expect("json");
        let heard: Heard = serde_json::from_str(&text).expect("read back");
        let now = [
            thread("done", Some(("r1", "completed", Some(before)))),
            thread("ends", Some(("r2", "completed", Some(after)))),
            asks("stops", "r3"),
            asks("asked", "r4"),
            // Created meanwhile.
            thread("new", Some(("r5", "completed", Some(after)))),
        ];
        let mut again = Scanner::default();
        let events = again.scan_since(&now, &heard);
        let said: Vec<_> = events
            .iter()
            .map(|e| (e.thread_id.as_str(), e.title))
            .collect();
        assert_eq!(
            said,
            [
                ("ends", "Thread completed"),
                ("stops", "Input needed"),
                ("new", "Thread completed"),
            ]
        );
        assert!(again.scan(&now).is_empty());
        // Nothing heard before, as at the first start: the list is no news.
        assert!(Scanner::default().scan(&now).is_empty());
    }

    #[test]
    fn failures_and_subagents() {
        let mut notes = Scanner::default();
        let mut child = (*thread("c", Some(("r3", "running", None)))).clone();
        child.lineage.relationship_to_parent = Some("subagent".into());
        let running = thread("a", Some(("r1", "running", None)));
        assert!(notes.scan(&[running, Arc::new(child.clone())]).is_empty());
        let failed = thread("a", Some(("r1", "failed", None)));
        child.latest_run = Some(RunSummary {
            run_id: "r3".into(),
            status: "completed".into(),
            completed_at: Some("2026-10-28T10:07:00.000Z".into()),
            ..Default::default()
        });
        let events = notes.scan(&[failed, Arc::new(child)]);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].title, "Thread failed");
    }

    /// A run that was asked to stop, or a scheduled one without an answer; what it waits on is
    /// heard all the same.
    #[test]
    fn a_stopped_or_a_quiet_run_does_not_say_that_it_finished() {
        let row = |fields: serde_json::Value, completed_at: &str| {
            let mut raw = serde_json::json!({"id": "a", "title": "A", "latestRunId": "r",
                "status": "completed", "latestRunCompletedAt": completed_at});
            raw.as_object_mut()
                .expect("a row")
                .extend(fields.as_object().expect("fields").clone());
            Arc::new(Thread::from_shell(&raw).expect("a shell thread"))
        };
        let yes = serde_json::json!(true);
        for (field, value, heard) in [
            ("latestRunStopRequested", yes.clone(), 0),
            ("latestRunQuiet", yes.clone(), 0),
            ("latestRunQuiet", serde_json::json!(false), 1),
            // What a later server may send.
            ("latestRunQuiet", serde_json::json!("sometimes"), 1),
            ("latestRunStopRequested", serde_json::Value::Null, 1),
        ] {
            let mut notes = Scanner::default();
            let running = serde_json::json!({"status": "running"});
            assert!(notes.scan(&[row(running, "")]).is_empty());
            let first = "2026-10-28T10:05:00.000Z";
            let fields = serde_json::json!({ field: value });
            let events = notes.scan(&[row(fields.clone(), first)]);
            assert_eq!(events.len(), heard, "{field}: {value}");
            // Nor later, once it is not marked any more; the next run is heard.
            let plain = serde_json::json!({});
            assert!(notes.scan(&[row(plain.clone(), first)]).is_empty());
            let next = row(plain, "2026-10-28T10:06:00.000Z");
            assert_eq!(notes.scan(&[next]).len(), 1, "{field}: {value}");
            let mut asks = fields;
            asks["pendingRuntimeRequest"] =
                serde_json::json!({"id": "q", "kind": "command", "createdAt": ""});
            assert_eq!(notes.scan(&[row(asks, first)]).len(), 1, "{field}");
        }
    }

    #[test]
    fn side_chats_and_workflow_steps_stay_quiet() {
        let child = |lineage: &str, status: &str| {
            let raw = format!(
                r#"{{"id":"c","title":"Aside","latestRunId":"r","status":"{status}",
                "latestRunCompletedAt":"2026-10-28T10:07:00.000Z",
                "lineage":{{"parentThreadId":"a","relationshipToParent":"fork",{lineage}
                "rootThreadId":"a"}}}}"#
            );
            let raw = serde_json::from_str(&raw).expect("a thread");
            Arc::new(Thread::from_shell(&raw).expect("a shell thread"))
        };
        for (lineage, heard) in [
            (r#""sideChat":true,"#, 0),
            (r#""workflowStep":true,"#, 0),
            // A fork is a thread of its own.
            ("", 1),
            (r#""sideChat":false,"workflowStep":null,"#, 1),
        ] {
            let mut notes = Scanner::default();
            assert!(notes.scan(&[child(lineage, "running")]).is_empty());
            let events = notes.scan(&[child(lineage, "completed")]);
            assert_eq!(events.len(), heard, "{lineage}");
        }
    }

    /// The phone lists them among the others: their end is heard there, and what a side chat asks
    /// is heard once, on its thread as long as that is listed.
    #[test]
    fn side_chats_and_workflow_steps_are_heard_where_they_are_listed() {
        let child = |lineage: &str, status: &str, asks: bool| {
            let mut raw = serde_json::json!({"id": "c", "title": "Aside", "latestRunId": "r",
                "status": status, "latestRunCompletedAt": "2026-10-28T10:07:00.000Z",
                "lineage": {"parentThreadId": "a", "rootThreadId": "a",
                    "relationshipToParent": "fork"}});
            if asks {
                raw["pendingRuntimeRequest"] =
                    serde_json::json!({"id": "q", "kind": "command", "createdAt": ""});
            }
            match lineage {
                "subagent" => raw["lineage"]["relationshipToParent"] = "subagent".into(),
                _ => raw["lineage"][lineage] = true.into(),
            }
            Arc::new(Thread::from_shell(&raw).expect("a shell thread"))
        };
        let parent = |asks: bool| {
            let mut parent = (*thread("a", None)).clone();
            parent.pending_subagent_request = asks.then(|| "approval".into());
            Arc::new(parent)
        };
        for (lineage, end, ask, alone) in [
            ("sideChat", true, vec!["a"], vec!["c"]),
            // Its thread says nothing of a step.
            ("workflowStep", true, vec!["c"], vec!["c"]),
            ("subagent", false, vec!["a"], vec![]),
        ] {
            for (status, title) in [
                ("completed", "Thread completed"),
                ("failed", "Thread failed"),
            ] {
                let mut notes = Scanner::with_asides();
                assert!(notes.scan(&[child(lineage, "running", false)]).is_empty());
                let events = notes.scan(&[child(lineage, status, false)]);
                let titles: Vec<_> = events.iter().map(|event| event.title).collect();
                let wanted: &[&str] = if end { &[title] } else { &[] };
                assert_eq!(titles, wanted, "{lineage}");
                assert!(notes.scan(&[child(lineage, status, false)]).is_empty());
            }
            let heard = |before: &[Arc<Thread>], after: &[Arc<Thread>]| {
                let mut notes = Scanner::with_asides();
                assert!(notes.scan(before).is_empty());
                let events = notes.scan(after).into_iter();
                events.map(|event| event.thread_id).collect::<Vec<_>>()
            };
            let running = child(lineage, "running", false);
            let asks = child(lineage, "waiting", true);
            let before = [parent(false), running.clone()];
            let after = [parent(lineage != "workflowStep"), asks.clone()];
            assert_eq!(heard(&before, &after), ask, "{lineage}");
            assert_eq!(
                heard(&[running], &[asks]),
                alone,
                "{lineage} without its thread"
            );
            let archived = |thread: &Arc<Thread>| {
                let mut thread = (**thread).clone();
                thread.archived_at = Some("2026-10-28T10:00:00.000Z".into());
                Arc::new(thread)
            };
            let before = [archived(&before[0]), before[1].clone()];
            let after = [archived(&after[0]), after[1].clone()];
            assert_eq!(heard(&before, &after), alone, "{lineage}, archived thread");
        }
    }

    fn with(mut row: Value, fields: &Value) -> Value {
        for (key, value) in fields.as_object().expect("fields") {
            row[key] = value.clone();
        }
        row
    }

    /// The row of "a" while its run `run` is at `status`, with `fields`, as the older server lists
    /// it.
    fn older(run: &str, status: &str, fields: &Value) -> Value {
        let row = json!({"id": "a", "title": "A", "latestRunId": run, "status": status});
        with(row, fields)
    }

    /// The same as T3 v0.1.17 lists it: it says of each thread what the older one never does.
    fn newer(run: &str, status: &str, fields: &Value) -> Value {
        let says = json!({"latestRunBackgroundWake": false, "latestRunQuiet": false,
            "latestRunStopRequested": false, "blockedOnThreadWait": false});
        with(older(run, status, &says), fields)
    }

    fn read(row: &Value) -> Arc<Thread> {
        Arc::new(Thread::from_shell(row).expect("a shell thread"))
    }

    fn asks(id: &str, kind: &str) -> Value {
        json!({"pendingRuntimeRequest": {"id": id, "kind": kind, "createdAt": ""}})
    }

    /// A sign-in link to open, which only the user can end.
    fn waits() -> Value {
        json!({"pendingBackgroundTasks": [{"kind": "command", "taskId": "login", "awaited": true,
            "needsUserAction": true}]})
    }

    fn titles(events: Vec<Event>) -> Vec<&'static str> {
        events.into_iter().map(|event| event.title).collect()
    }

    /// Both servers name each request.
    #[test]
    fn each_request_is_told_once_whichever_run_is_the_latest() {
        let (approval, input) = (["Approval needed"].as_slice(), ["Input needed"].as_slice());
        for row in [newer, older] {
            let mut notes = Scanner::default();
            let quiet = json!({});
            assert!(
                notes
                    .scan(&[read(&row("r1", "running", &quiet))])
                    .is_empty()
            );
            for (run, status, fields, told) in [
                ("r1", "waiting", asks("q1", "command"), approval),
                // Another one takes its place at once.
                ("r1", "waiting", asks("q2", "command"), approval),
                // A message queued meanwhile is the latest run.
                ("r2", "queued", asks("q2", "command"), &[]),
                ("r2", "queued", asks("q3", "user_input"), input),
                // Answered, it leaves the one before it.
                ("r2", "queued", asks("q2", "command"), &[]),
                ("r2", "running", quiet.clone(), &[]),
                ("r2", "waiting", asks("q4", "command"), approval),
            ] {
                let events = notes.scan(&[read(&row(run, status, &fields))]);
                assert_eq!(titles(events), told, "{run} {fields}");
            }
        }
    }

    #[test]
    fn a_question_after_a_wait_on_the_user_is_told() {
        let input = ["Input needed"];
        let mut notes = Scanner::default();
        notes.scan(&[read(&newer("r1", "running", &json!({})))]);
        let both = with(waits(), &asks("q1", "user_input"));
        for (fields, told) in [
            (waits(), input.as_slice()),
            (both, &input),
            // Answered: the wait that is left was told.
            (waits(), &[]),
            (asks("q2", "user_input"), &input),
        ] {
            let events = notes.scan(&[read(&newer("r1", "completed", &fields))]);
            assert_eq!(titles(events), told, "{fields}");
        }
    }

    /// The phone's file named a request by its run and kind: what waits when the app is updated was
    /// told, and only that.
    #[test]
    fn what_was_told_under_the_former_keys_is_not_told_again() {
        for (told, before, after, title) in [
            (
                "r1:approval",
                asks("q1", "command"),
                asks("q2", "command"),
                "Approval needed",
            ),
            (
                "r1:input",
                asks("q1", "user_input"),
                asks("q2", "user_input"),
                "Input needed",
            ),
            (
                "r1:input",
                waits(),
                asks("q1", "user_input"),
                "Input needed",
            ),
        ] {
            let heard = json!({"completion": null, "attention": {"a": told}});
            let heard: Heard = serde_json::from_value(heard).expect("a former file");
            let row = |run: &str, fields: &Value| read(&newer(run, "completed", fields));
            let mut notes = Scanner::default();
            assert_eq!(notes.scan_since(&[row("r1", &before)], &heard), []);
            assert_eq!(titles(notes.scan(&[row("r1", &after)])), [title], "{told}");
            // Another run's request, or one of another kind, was not told.
            let mut other = Scanner::default();
            let events = other.scan_since(&[row("r2", &before)], &heard);
            assert_eq!(events.len(), 1, "{told}");
        }
        let heard = json!({"completion": null, "attention": {"a": "r1:failed"}});
        let heard: Heard = serde_json::from_value(heard).expect("a former file");
        let failed = read(&newer("r1", "failed", &json!({})));
        assert_eq!(Scanner::default().scan_since(&[failed], &heard), []);
    }

    /// "a" once its run `run`, that a monitor's line began, ended at `minute`.
    fn woken(run: &str, minute: u32) -> Value {
        newer(
            run,
            "completed",
            &json!({"latestRunBackgroundWake": true,
                "latestRunCompletedAt": format!("2026-12-26T10:{minute:02}:00.000Z")}),
        )
    }

    const fn at(seconds: u64) -> Duration {
        Duration::from_secs(1_000 + seconds)
    }

    const NOTHING: (Vec<Event>, Option<Duration>) = (Vec::new(), None);

    /// A scanner that saw "a" work, then rest at `woken("r1", 5)`, at 0 s.
    fn waiting() -> Scanner {
        let mut notes = Scanner::default();
        let works = newer("r1", "running", &json!({"latestRunBackgroundWake": true}));
        notes.scan(&[read(&works)]);
        assert_eq!(notes.scan(&[read(&woken("r1", 5))]), []);
        assert_eq!(notes.released(at(0)), (Vec::new(), Some(GRACE)));
        notes
    }

    /// `RELEASED_COMPLETION_GRACE_MS`: the last line of a monitor may begin one more run at once.
    #[test]
    fn the_end_of_a_run_that_background_work_began_waits_a_little() {
        let mut notes = waiting();
        // What changes elsewhere in the thread leaves the wait as it is.
        let renamed = with(woken("r1", 5), &json!({"title": "B"}));
        assert_eq!(notes.scan(&[read(&renamed)]), []);
        let (events, left) = notes.released(at(3));
        assert_eq!((events, left), (Vec::new(), Some(Duration::from_secs(2))));
        let (events, left) = notes.released(at(5));
        assert_eq!((events[0].body.as_str(), left), ("B", None));
        assert_eq!(titles(events), ["Thread completed"]);
        // Once.
        assert_eq!(notes.released(at(60)), NOTHING);
        assert_eq!(notes.scan(&[read(&woken("r1", 5))]), []);
        assert_eq!(notes.released(at(61)), NOTHING);

        // Another run begins meanwhile: its own end is the one told.
        let mut notes = waiting();
        let works = newer("r2", "running", &json!({"latestRunBackgroundWake": true}));
        assert_eq!(notes.scan(&[read(&works)]), []);
        assert_eq!(notes.released(at(5)), NOTHING);
        assert_eq!(notes.scan(&[read(&woken("r2", 6))]), []);
        assert_eq!(notes.released(at(6)), (Vec::new(), Some(GRACE)));
        assert_eq!(titles(notes.released(at(11)).0), ["Thread completed"]);

        // The run that the user began, and every one of the older server, ends at once.
        let ended = json!({"latestRunCompletedAt": "2026-12-26T10:05:00.000Z"});
        for row in [newer, older] {
            let mut notes = Scanner::default();
            notes.scan(&[read(&row("r1", "running", &json!({})))]);
            let events = notes.scan(&[read(&row("r1", "completed", &ended))]);
            assert_eq!(titles(events), ["Thread completed"]);
            assert_eq!(notes.released(at(60)), NOTHING);
        }
    }

    #[test]
    fn an_end_that_waits_is_dropped_when_it_is_no_news_any_more() {
        let changed = |change: &Value| read(&with(woken("r1", 5), change));
        for (change, why) in [
            (
                json!({"archivedAt": "2026-12-26T10:06:00.000Z"}),
                "archived",
            ),
            (json!({"latestRunQuiet": true}), "it had nothing to say"),
            (json!({"latestRunStopRequested": true}), "it was stopped"),
        ] {
            let mut notes = waiting();
            assert_eq!(notes.scan(&[changed(&change)]), [], "{why}");
            assert_eq!(notes.released(at(5)), NOTHING, "{why}");
            assert_eq!(notes.scan(&[read(&woken("r1", 5))]), [], "{why}");
            assert_eq!(notes.released(at(60)), NOTHING, "{why}");
        }
        // The thread is gone.
        let mut notes = waiting();
        assert_eq!(notes.scan(&[]), []);
        assert_eq!(notes.released(at(5)), NOTHING);
        // It asks something first, and ends all the same.
        let mut notes = waiting();
        let events = notes.scan(&[changed(&asks("q", "command"))]);
        assert_eq!(titles(events), ["Approval needed"]);
        assert_eq!(notes.released(at(5)), NOTHING);
        assert_eq!(notes.scan(&[read(&woken("r1", 5))]), []);
        assert_eq!(notes.released(at(6)), (Vec::new(), Some(GRACE)));
    }

    #[test]
    fn a_wait_ends_whatever_the_clock_does() {
        let mut notes = waiting();
        // Set back an hour: it starts over, and no more.
        let back = Duration::from_secs(10);
        assert_eq!(notes.released(back), (Vec::new(), Some(GRACE)));
        assert_eq!(titles(notes.released(back + GRACE).0), ["Thread completed"]);
        // Nobody can wait any longer.
        let mut notes = waiting();
        let (events, left) = notes.released(Duration::MAX);
        assert_eq!((titles(events), left), (vec!["Thread completed"], None));
        let mut notes = Scanner::default();
        notes.scan(&[read(&newer("r1", "running", &json!({})))]);
        notes.scan(&[read(&woken("r1", 5))]);
        assert_eq!(notes.released(Duration::MAX).0.len(), 1);
    }

    /// The client stops while an end waits, and starts again.
    #[test]
    fn an_end_that_waited_is_told_once_by_the_next_scanner() {
        let other = |minute: u32| {
            let ended = format!("2026-12-26T10:{minute:02}:00.000Z");
            let ended = json!({"id": "b", "latestRunCompletedAt": ended});
            read(&newer("r", "completed", &ended))
        };
        let stopped = |notes: &Scanner| -> Heard {
            let text = serde_json::to_string(&notes.heard()).expect("json");
            serde_json::from_str(&text).expect("read back")
        };
        let mut notes = Scanner::default();
        let works = newer("r1", "running", &json!({"latestRunBackgroundWake": true}));
        notes.scan(&[read(&works), other(1)]);
        // Another thread ends after it, and is told first.
        let events = notes.scan(&[read(&woken("r1", 5)), other(6)]);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].thread_id, "b");
        let heard = stopped(&notes);

        let mut again = Scanner::default();
        assert_eq!(
            again.scan_since(&[read(&woken("r1", 5)), other(6)], &heard),
            []
        );
        assert_eq!(again.released(at(0)), (Vec::new(), Some(GRACE)));
        let (events, _) = again.released(at(5));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].thread_id, "a");
        let heard = stopped(&again);
        let mut third = Scanner::default();
        assert_eq!(
            third.scan_since(&[read(&woken("r1", 5)), other(6)], &heard),
            []
        );
        assert_eq!(third.released(at(60)), NOTHING);

        // It went on meanwhile: what it ended with is the news.
        let heard = stopped(&waiting());
        let mut again = Scanner::default();
        assert_eq!(again.scan_since(&[read(&works)], &heard), []);
        assert_eq!(again.released(at(60)), NOTHING);
        let end = json!({"latestRunCompletedAt": "2026-12-26T10:09:00.000Z"});
        let events = again.scan(&[read(&newer("r2", "completed", &end))]);
        assert_eq!(titles(events), ["Thread completed"]);
    }

    #[test]
    fn a_workflow_step_notifies_only_what_it_waits_on() {
        let step = |status: &str, request: serde_json::Value| {
            let raw = serde_json::json!({"id": "s", "title": "Step", "latestRunId": "r",
                "status": status, "latestRunCompletedAt": "2026-10-28T10:07:00.000Z",
                "pendingRuntimeRequest": request,
                "lineage": {"rootThreadId": "s", "workflowStep": true}});
            Arc::new(Thread::from_shell(&raw).expect("a shell thread"))
        };
        let quiet = serde_json::Value::Null;
        let asks = |kind: &str| serde_json::json!({"id": "q", "kind": kind, "createdAt": ""});
        for (kind, title) in [
            ("command", "Approval needed"),
            ("user_input", "Input needed"),
        ] {
            let mut notes = Scanner::default();
            assert!(notes.scan(&[step("running", quiet.clone())]).is_empty());
            // At work from the first scan, it is heard as soon as it asks,
            // and once.
            let events = notes.scan(&[step("waiting", asks(kind))]);
            assert_eq!(events.len(), 1, "{kind}");
            assert_eq!(events[0].title, title);
            assert!(notes.scan(&[step("waiting", asks(kind))]).is_empty());
            // Answered: its end belongs to the workflow's run.
            assert!(notes.scan(&[step("running", quiet.clone())]).is_empty());
            // It asks again.
            assert_eq!(notes.scan(&[step("waiting", asks(kind))]).len(), 1);
            assert!(notes.scan(&[step("completed", quiet.clone())]).is_empty());
        }
    }
}
