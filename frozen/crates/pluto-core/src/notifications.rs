//! Which thread events deserve a notification (`threadNotifications.ts`):
//! a thread finished, failed, hit a usage limit, or needs input or approval.
//! Shared by the desktop's notifications and the phone's background service.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::model::Thread;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Approval,
    Input,
    Working,
    /// Stopped, with background work that will wake it (runtime `idle`).
    Waiting,
    Failed,
    /// Failed on a usage limit.
    Limited,
    Ready,
}

/// `resolveSidebarThreadStatus`.
pub fn status(thread: &Thread) -> Status {
    let subagent = thread.pending_subagent_request.as_deref();
    let runtime = thread.runtime.as_ref();
    if thread.has_pending_approvals || subagent == Some("approval") {
        Status::Approval
    } else if thread.has_pending_user_input || subagent == Some("user_input") {
        Status::Input
    } else if runtime.is_some_and(|r| r.is_active()) {
        Status::Working
    } else if runtime.is_some_and(|r| r.status == "idle") {
        Status::Waiting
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

#[derive(Clone)]
struct Note {
    thread: Arc<Thread>,
    /// The run and status that need the user, once notified.
    attention: Option<String>,
    /// When the latest completed run ended.
    completion: Option<i64>,
}

/// What the last scan saw of each thread.
#[derive(Default)]
pub struct Scanner {
    previous: HashMap<String, Note>,
    lists_asides: bool,
}

/// What was told so far, small enough to outlive the program: a client that starts again, or finds
/// its server again, tells from it what happened meanwhile. A run that ended before the last one
/// heard of, but was told only once its background work ended, is the one thing it misses.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Heard {
    /// When the latest completed run ended, in milliseconds.
    pub completion: Option<i64>,
    /// The run and status that needed the user, by thread.
    pub attention: BTreeMap<String, String>,
}

/// Something a thread did that the user should hear about.
#[derive(Debug, PartialEq)]
pub struct Event {
    pub thread_id: String,
    pub completion: bool,
    pub title: &'static str,
    pub body: String,
}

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
        Heard {
            completion: self.previous.values().filter_map(|n| n.completion).max(),
            attention: self
                .previous
                .iter()
                .filter_map(|(id, note)| Some((id.clone(), note.attention.clone()?)))
                .collect(),
        }
    }

    /// The events in `threads` since the last scan. A thread seen for the
    /// first time only sets its baseline.
    pub fn scan(&mut self, threads: &[Arc<Thread>]) -> Vec<Event> {
        self.compare(threads, None)
    }

    /// As [`Self::scan`], but a thread seen for the first time tells what it did since `heard`.
    pub fn scan_since(&mut self, threads: &[Arc<Thread>], heard: &Heard) -> Vec<Event> {
        self.compare(threads, Some(heard))
    }

    fn compare(&mut self, threads: &[Arc<Thread>], heard: Option<&Heard>) -> Vec<Event> {
        let mut next = HashMap::new();
        let mut events = Vec::new();
        for thread in threads {
            let first = heard.map(|heard| Note {
                thread: thread.clone(),
                attention: heard.attention.get(&thread.id).cloned(),
                completion: heard.completion,
            });
            let seen = self.previous.get(&thread.id);
            // The same thread cannot produce a new notification.
            if let Some(seen) = seen.filter(|seen| Arc::ptr_eq(&seen.thread, thread)) {
                next.insert(thread.id.clone(), seen.clone());
                continue;
            }
            let prior = seen.or(first.as_ref());
            let run = thread.latest_run.as_ref();
            let mut state = status(thread);
            if state == Status::Ready && run.is_some_and(|run| run.status == "failed") {
                state = Status::Failed;
            }
            let attention = match state {
                Status::Input => Some("input"),
                Status::Approval => Some("approval"),
                Status::Failed => Some("failed"),
                Status::Limited => Some("limited"),
                _ => None,
            }
            .map(|kind| {
                let run_id = run.map(|run| run.run_id.as_str()).unwrap_or_default();
                format!("{run_id}:{kind}")
            });
            // Commands left running (a dev server) read as ready; subagents and monitors wait.
            let completed_at = run
                .filter(|run| run.status == "completed")
                .and_then(|run| run.completed_at.as_deref())
                .and_then(crate::timeline::parse_time)
                .map(|at| at.timestamp_millis());
            let completion = if state == Status::Ready && completed_at.is_some() {
                completed_at
            } else {
                prior.and_then(|prior| prior.completion)
            };
            next.insert(
                thread.id.clone(),
                Note {
                    thread: thread.clone(),
                    attention: attention.clone(),
                    completion,
                },
            );
            let Some(prior) = prior else { continue };
            // A thread the lists leave out says nothing of its own: what a
            // subagent or a side chat asks shows on the thread above it. It
            // has a baseline all the same, for a workflow's step, which is
            // listed as soon as it asks.
            if thread.archived_at.is_some() || !self.lists(thread) {
                continue;
            }
            // Where a side chat is listed too, its thread still says what it asks, once for both.
            let above = |other: &Arc<Thread>| {
                other.archived_at.is_none()
                    && thread.lineage.parent_thread_id.as_ref() == Some(&other.id)
            };
            if matches!(state, Status::Approval | Status::Input)
                && thread.is_side_chat()
                && threads.iter().any(above)
            {
                continue;
            }
            let title = if attention.is_some() && attention != prior.attention {
                match state {
                    Status::Approval => "Approval needed",
                    Status::Limited => "Usage limit reached",
                    Status::Failed => "Thread failed",
                    _ => "Input needed",
                }
            } else if completion.is_some_and(|at| prior.completion.is_none_or(|before| at > before))
                && thread.latest_run_stop_requested != Some(true)
                && thread.latest_run_quiet != Some(true)
            {
                "Thread completed"
            } else {
                continue;
            };
            events.push(Event {
                thread_id: thread.id.clone(),
                completion: title == "Thread completed",
                title,
                body: thread.title.clone(),
            });
        }
        self.previous = next;
        events
    }
}

#[cfg(test)]
mod tests {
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
