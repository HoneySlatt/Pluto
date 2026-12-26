//! What is said of the threads' turns, in T3's words (`threadActivityAnnouncement.ts`,
//! `backgroundThreadAnnouncement.ts`). A thread on screen says when its turn starts, waits on the
//! user and ends. Another one says the same with its title, except the start. A thread seen for the
//! first time, or opened, says nothing of what happened before. After a lost connection, what a
//! thread asks since is said, and nothing else that happened meanwhile.

use std::collections::HashMap;
use std::sync::Arc;

use crate::model::{Detail, Thread, Threads, run_status_is_active};
use crate::ui::queue::latest_executed_run;
use crate::ui::toasts::{Action, Toast};

/// A thread on screen, and its content once it is there.
type Open = (Arc<Thread>, Option<Arc<Detail>>);

#[derive(Default)]
pub(super) struct Turns {
    open: Vec<OnScreen>,
    others: HashMap<String, Seen>,
    /// The stamp of the list that `others` comes from.
    list: Option<u64>,
    /// The connection dropped since, and `others` is what was known before.
    lost: bool,
}

/// What is said of a thread: with its title, unless it is on screen.
pub(super) struct Told {
    pub thread: Arc<Thread>,
    words: &'static str,
    on_screen: bool,
}

impl Told {
    pub fn text(&self) -> String {
        if self.on_screen {
            return self.words.to_owned();
        }
        format!("{}: {}", self.words, self.thread.title)
    }

    /// Whether `toast` is this event's, among those of `thread_notifications`. One says more than
    /// what is told: which limit made a run fail.
    pub fn is_shown_by(&self, toast: &Toast) -> bool {
        let words = match toast.title.as_str() {
            "Thread completed" => "Done",
            "Thread failed" => "Failed",
            "Approval needed" => Request::Approval.words(),
            "Input needed" => Request::Input.words(),
            _ => return false,
        };
        let opens =
            matches!(&toast.action, Some((_, Action::OpenThread(id))) if *id == self.thread.id);
        opens && words == self.words
    }

    /// Whether its toast may still come: the end of a run that background work began waits a little
    /// before it shows (`Scanner::released`), as long as no other run follows in `threads`.
    pub fn shows_later(&self, threads: &Threads) -> bool {
        let run = |thread: &Thread| Some(thread.latest_run.as_ref()?.run_id.clone());
        let now = threads.get(&self.thread.id);
        self.words == "Done"
            && self.thread.latest_run_background_wake == Some(true)
            && now.is_some_and(|now| run(now) == run(&self.thread))
    }
}

/// What a thread waits on the user for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Request {
    Approval,
    Input,
}

impl Request {
    fn words(self) -> &'static str {
        match self {
            Self::Approval => "Needs approval",
            Self::Input => "Needs your input",
        }
    }
}

/// `resolveBackgroundThreadRequest`: what `thread` asks, and the request's id. That of a subagent
/// has one too, which upstream does not carry up: one that takes another's place is said.
fn request(thread: &Thread) -> Option<(Request, Option<&str>)> {
    let own = thread.pending_runtime_request.as_ref();
    let own = own.map(|request| request.id.as_str());
    let subagent = thread.pending_subagent_request.as_deref();
    let below = thread.pending_subagent_request_id.as_deref();
    if thread.has_pending_approvals {
        Some((Request::Approval, own))
    } else if subagent == Some("approval") {
        Some((Request::Approval, below))
    } else if thread.has_pending_user_input {
        Some((Request::Input, own))
    } else if subagent == Some("user_input") {
        Some((Request::Input, below))
    } else {
        None
    }
}

/// `runOutcomeText`: how a run ended, if it did.
fn outcome(status: &str) -> Option<&'static str> {
    match status {
        "completed" => Some("Done"),
        "failed" => Some("Failed"),
        "interrupted" | "cancelled" => Some("Stopped"),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Status {
    Working,
    Asks(Request),
    Idle,
}

/// `ThreadActivitySnapshot`: what an open thread does now.
#[derive(Clone, Debug, PartialEq)]
struct Moment {
    status: Status,
    request: Option<String>,
    run: Option<String>,
    run_status: String,
}

impl Moment {
    fn of((thread, detail): &Open) -> Self {
        let runtime = thread.runtime.as_ref();
        let request = request(thread);
        let status = match request {
            Some((request, _)) => Status::Asks(request),
            None if runtime.is_some_and(|runtime| runtime.is_active()) => Status::Working,
            None => Status::Idle,
        };
        let active = runtime.filter(|runtime| runtime.is_active());
        let active = active.and_then(|runtime| {
            let run = runtime.active_run_id.clone()?;
            Some((run, runtime.status.clone()))
        });
        let run = active.or_else(|| {
            let run = thread.latest_run.as_ref()?;
            if run.status != "cancelled" || run.started_at.is_some() {
                return Some((run.run_id.clone(), run.status.clone()));
            }
            // `announcedRun`: a queued message taken back never ran, so the turn ended as the last
            // run that did.
            let run = latest_executed_run(&detail.as_ref()?.runs)?;
            Some((run.id.clone(), run.status.clone()))
        });
        let (run, run_status) = run.unzip();
        Self {
            status,
            request: request.and_then(|(_, id)| id).map(str::to_owned),
            run,
            run_status: run_status.unwrap_or_default(),
        }
    }

    /// The run is the next turn's, not what is left of the last one.
    fn starts(&self) -> bool {
        matches!(
            self.run_status.as_str(),
            "queued" | "preparing" | "starting"
        )
    }

    /// The run that works, unless it is `rested`.
    fn new_run(&self, rested: Option<&String>) -> Option<String> {
        let works = run_status_is_active(&self.run_status) && self.run_status != "queued";
        let run = self.run.as_ref().filter(|_| works);
        run.filter(|run| Some(*run) != rested).cloned()
    }
}

/// The turn under way in a thread on screen.
#[derive(Debug, PartialEq)]
enum Turn {
    None,
    /// Its run is not known yet.
    Unnamed,
    Of(String),
}

/// `ThreadAnnouncementMemory`: what was heard of a thread on screen.
struct OnScreen {
    thread: String,
    last: Moment,
    turn: Turn,
    /// The run whose end is known: it is not said again.
    settled: Option<String>,
    /// The run seen while the thread rested: the last turn's, even when it settles later.
    rested: Option<String>,
}

impl OnScreen {
    fn new(thread: &str, now: Moment) -> Self {
        let idle = now.status == Status::Idle;
        Self {
            thread: thread.to_owned(),
            turn: match now.new_run(None) {
                _ if idle => Turn::None,
                None => Turn::Unnamed,
                Some(run) => Turn::Of(run),
            },
            settled: (now.run.clone()).filter(|_| outcome(&now.run_status).is_some()),
            rested: (now.run.clone()).filter(|_| idle && !now.starts()),
            last: now,
        }
    }

    /// `nextThreadAnnouncement`.
    fn hear(&mut self, now: Moment) -> Option<&'static str> {
        if now == self.last {
            return None;
        }
        let before = std::mem::replace(&mut self.last, now);
        let now = &self.last;
        if now.status != Status::Idle {
            let new = now.new_run(self.rested.as_ref());
            // A turn is tied to its run as soon as one shows. Only another run is another turn.
            let starts = match (&self.turn, &new) {
                (Turn::None, _) => true,
                (Turn::Of(turn), Some(new)) => turn != new,
                _ => false,
            };
            if starts || self.turn == Turn::Unnamed {
                self.turn = new.map_or(Turn::Unnamed, Turn::Of);
            }
            let asks = before.status != now.status || before.request != now.request;
            return match now.status {
                Status::Asks(request) => asks.then(|| request.words()),
                _ => starts.then_some("Working"),
            };
        }
        let rested = self.rested.clone();
        if !now.starts() {
            self.rested = now.run.clone();
        }
        let outcome = outcome(&now.run_status);
        if self.turn == Turn::None {
            // It settled unseen: a send that fails later must not claim it.
            if outcome.is_some() {
                self.settled = now.run.clone();
            }
            return None;
        }
        if now.run_status == "rolled_back" {
            self.turn = Turn::None;
            self.settled = now.run.clone();
            return None;
        }
        // Work can stop a moment before its run settles: the end waits for it.
        let outcome = outcome?;
        if now.run == self.settled {
            // The work stopped without a run of its own.
            self.turn = Turn::None;
            return None;
        }
        self.settled = now.run.clone();
        if self.turn == Turn::Unnamed && now.run == rested {
            // The last turn's run settles while this one waits for its own.
            return None;
        }
        self.turn = Turn::None;
        Some(outcome)
    }
}

/// What was last seen of a thread, on screen or not.
struct Seen {
    thread: Arc<Thread>,
    /// The last run whose end is known, so that each end is said once.
    settled: Option<String>,
}

/// `resolveBackgroundThreadRunStatus`: how the latest run stands. An end that tells nothing (a quiet
/// run, one that was asked to stop), or that work left behind it holds back, is none.
fn run_status(thread: &Thread) -> Option<&str> {
    let status = thread.latest_run.as_ref()?.status.as_str();
    let quiet = thread.latest_run_stop_requested == Some(true)
        || thread.latest_run_quiet == Some(true)
        || thread.background_holds_end();
    (status != "completed" || !quiet).then_some(status)
}

impl Turns {
    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.open.is_empty() && self.others.is_empty()
    }

    /// What the threads on screen say. A subagent's says nothing: it is a part of the turn above it.
    pub(super) fn of_open_threads(&mut self, open: &[Open]) -> Vec<Told> {
        self.open
            .retain(|heard| open.iter().any(|(thread, _)| thread.id == heard.thread));
        let mut texts = Vec::new();
        for shown in open.iter().filter(|(thread, _)| !thread.is_subagent()) {
            let id = shown.0.id.as_str();
            let now = Moment::of(shown);
            match self.open.iter_mut().find(|heard| heard.thread == id) {
                Some(heard) => texts.extend(heard.hear(now).map(|words| Told {
                    thread: shown.0.clone(),
                    words,
                    on_screen: true,
                })),
                None => self.open.push(OnScreen::new(id, now)),
            }
        }
        texts
    }

    /// The connection dropped. `others` stays, to tell what is asked until the list is back.
    pub(super) fn connection_lost(&mut self) {
        self.open.clear();
        self.list = None;
        self.lost = true;
    }

    /// Whether the list changed since the last call, `stamp` being its own now: one of thousands
    /// is not gone over at each frame, nor at each word of an answer.
    pub(super) fn changed(&mut self, stamp: u64) -> bool {
        self.list.replace(stamp) != Some(stamp)
    }

    /// `nextBackgroundThreadAnnouncement`: what the threads that are not in `open` say, and what
    /// they all ask since a lost connection.
    pub(super) fn of_other_threads(&mut self, threads: &[Arc<Thread>], open: &[Open]) -> Vec<Told> {
        let back = std::mem::take(&mut self.lost);
        let mut texts = Vec::new();
        let mut before = std::mem::take(&mut self.others);
        for thread in threads {
            let Some((id, mut seen)) = before.remove_entry(&thread.id) else {
                let seen = Seen {
                    thread: thread.clone(),
                    settled: settled(thread),
                };
                self.others.insert(thread.id.clone(), seen);
                continue;
            };
            if !Arc::ptr_eq(&seen.thread, thread) {
                let on_screen = open.iter().any(|(open, _)| open.id == thread.id);
                let heard = if on_screen {
                    back && !thread.is_subagent()
                } else {
                    thread.archived_at.is_none() && thread.is_listed()
                };
                if heard {
                    let said = seen.says(thread, back).into_iter();
                    texts.extend(said.map(|words| Told {
                        thread: thread.clone(),
                        words,
                        on_screen,
                    }));
                }
                seen.settled = settled(thread).or(seen.settled);
                seen.thread = thread.clone();
            }
            self.others.insert(id, seen);
        }
        texts
    }
}

/// The latest run of `thread` once its end is known.
fn settled(thread: &Thread) -> Option<String> {
    let status = run_status(thread)?;
    let run = thread.latest_run.as_ref()?;
    let ended = outcome(status).is_some() || status == "rolled_back";
    ended.then(|| run.run_id.clone())
}

impl Seen {
    /// What `now` says, or only what it asks once the connection is `back`.
    fn says(&self, now: &Thread, back: bool) -> Vec<&'static str> {
        let mut says = Vec::new();
        if let Some(asked) = request(now)
            && Some(asked) != request(&self.thread)
        {
            says.push(asked.0.words());
        }
        let Some(run) = now.latest_run.as_ref().filter(|_| !back) else {
            return says;
        };
        // A queued message taken back while another run works does not end the thread's work.
        let active = now.runtime.as_ref();
        let active = active.and_then(|runtime| runtime.active_run_id.as_ref());
        let other_works = active.is_some_and(|active| *active != run.run_id);
        if self.settled.as_ref() != Some(&run.run_id) && !other_works {
            says.extend(run_status(now).and_then(outcome));
        }
        says
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// The row of the thread `id` with `fields`, as the server sends it.
    fn row(id: &str, title: &str, fields: &Value) -> Arc<Thread> {
        let mut row = json!({"id": id, "title": title, "createdAt": "", "updatedAt": "",
            "status": "idle"});
        for (key, value) in fields.as_object().expect("fields") {
            row[key] = value.clone();
        }
        Arc::new(Thread::from_shell(&row).expect("a row"))
    }

    /// A thread whose run `id` is at `status`.
    fn run(id: &str, status: &str) -> Value {
        let works = run_status_is_active(status);
        json!({"latestRunId": id, "status": status, "latestRunStartedAt": "2026-12-24T10:00:00Z",
            "activeRunId": works.then_some(id)})
    }

    /// `thread` with what `more` adds.
    fn with(mut thread: Value, more: Value) -> Value {
        for (key, value) in more.as_object().expect("fields") {
            thread[key] = value.clone();
        }
        thread
    }

    fn asks(run: Value, id: &str, kind: &str) -> Value {
        let request = json!({"id": id, "kind": kind, "createdAt": ""});
        with(run, json!({"pendingRuntimeRequest": request}))
    }

    /// What a thread on screen says as it goes through `steps`, with the runs of its content.
    fn heard_with(steps: &[(Value, Option<Value>)]) -> Vec<String> {
        let mut turns = Turns::default();
        let mut heard = Vec::new();
        for (fields, runs) in steps {
            let detail = runs.as_ref().map(|runs| {
                let runs = serde_json::from_value(runs.clone()).expect("runs");
                Arc::new(Detail {
                    runs,
                    ..Default::default()
                })
            });
            let open = [(row("a", "Fix login", fields), detail)];
            heard.extend(turns.of_open_threads(&open).iter().map(Told::text));
            // A frame where nothing changed says nothing.
            assert!(turns.of_open_threads(&open).is_empty(), "{fields}");
        }
        heard
    }

    fn heard(steps: &[Value]) -> Vec<String> {
        let steps: Vec<_> = steps.iter().map(|step| (step.clone(), None)).collect();
        heard_with(&steps)
    }

    #[test]
    fn a_turn_on_screen_is_heard_from_its_start_to_its_end() {
        let before = run("r1", "completed");
        for (status, end) in [
            ("completed", "Done"),
            ("failed", "Failed"),
            ("interrupted", "Stopped"),
            ("cancelled", "Stopped"),
        ] {
            let steps = [
                before.clone(),
                run("r2", "preparing"),
                run("r2", "starting"),
                run("r2", "running"),
                run("r2", status),
                run("r2", status),
            ];
            assert_eq!(heard(&steps), ["Working", end], "{status}");
        }
        // The turn was undone, or its end is one that this client does not know.
        for status in ["rolled_back", "evaporated"] {
            let steps = [before.clone(), run("r2", "running"), run("r2", status)];
            assert_eq!(heard(&steps), ["Working"], "{status}");
        }
    }

    #[test]
    fn a_thread_that_opens_says_nothing_of_what_happened_before() {
        let done = run("r1", "completed");
        assert!(heard(&[done.clone(), done.clone()]).is_empty());
        let working = run("r2", "running");
        assert!(heard(&[working.clone(), working.clone()]).is_empty());
        assert!(heard(&[asks(working.clone(), "q", "command")]).is_empty());
        assert!(heard(&[json!({}), json!({})]).is_empty());
        // Opened in the middle of a turn, it says how the turn ends.
        assert_eq!(heard(&[working, run("r2", "completed")]), ["Done"]);
        // One that is left and opened again starts anew.
        let mut turns = Turns::default();
        let open = |fields: &Value| [(row("a", "Fix login", fields), None)];
        assert!(turns.of_open_threads(&open(&done)).is_empty());
        assert!(turns.of_open_threads(&[]).is_empty());
        assert!(
            turns
                .of_open_threads(&open(&run("r2", "failed")))
                .is_empty()
        );
    }

    #[test]
    fn each_request_on_screen_is_heard_once_and_work_that_goes_on_is_not() {
        let works = || run("r2", "running");
        let steps = [
            run("r1", "completed"),
            works(),
            asks(works(), "q1", "command"),
            // The run stands otherwise, and the request is the same.
            asks(run("r2", "waiting"), "q1", "command"),
            works(),
            asks(works(), "q2", "user_input"),
            // One comes right after another.
            asks(works(), "q3", "user_input"),
            asks(works(), "q4", "file-change"),
            asks(works(), "q5", "file-change"),
            works(),
            run("r2", "completed"),
        ];
        let said = [
            "Working",
            "Needs approval",
            "Needs your input",
            "Needs your input",
            "Needs approval",
            "Needs approval",
            "Done",
        ];
        assert_eq!(heard(&steps), said);
    }

    #[test]
    fn a_turn_ends_with_the_run_that_did_its_work() {
        let runs = |second: Value| {
            let first = json!({"id": "r1", "ordinal": 1, "status": "completed",
                "startedAt": "2026-12-24T10:00:00Z", "completedAt": "2026-12-24T10:05:00Z"});
            Some(json!([first, second]))
        };
        let queued = |status: &str| json!({"id": "r2", "ordinal": 2, "status": status});
        let taken_back = json!({"latestRunId": "r2", "status": "cancelled"});
        // A queued message taken back never ran.
        let works = with(run("r1", "running"), json!({"latestRunId": "r2"}));
        let steps = [
            (works.clone(), None),
            // The content of the thread is late: the end waits for it.
            (taken_back.clone(), None),
            (taken_back.clone(), runs(queued("queued"))),
            (taken_back, runs(queued("cancelled"))),
        ];
        assert_eq!(heard_with(&steps), ["Done"]);
        // The queued message is the next turn.
        let steps = [
            works,
            run("r2", "queued"),
            run("r2", "running"),
            run("r2", "completed"),
        ];
        assert_eq!(heard(&steps), ["Working", "Done"]);
        // The work stops a moment before the run settles.
        let parked = json!({"pendingBackgroundTasks": [{"kind": "subagent"}], "activeRunId": null});
        let steps = [
            run("r1", "running"),
            with(run("r1", "running"), parked),
            run("r1", "completed"),
        ];
        assert_eq!(heard(&steps), ["Done"]);
    }

    #[test]
    fn a_turn_that_never_had_a_run_does_not_claim_the_one_before() {
        // Something works, and the last run is still the one before.
        let sends = |status: &str| {
            with(
                run("r1", status),
                json!({"activityRunStatus": "starting", "activeRunId": null}),
            )
        };
        let steps = [
            run("r1", "completed"),
            sends("completed"),
            run("r1", "completed"),
            sends("completed"),
            run("r2", "running"),
            run("r2", "completed"),
        ];
        assert_eq!(heard(&steps), ["Working", "Working", "Done"]);
        // The last turn's run settles while the next one waits for its own.
        let steps = [
            with(
                run("r1", "waiting"),
                json!({"activityRunStatus": "completed", "activeRunId": null}),
            ),
            sends("waiting"),
            run("r1", "completed"),
            run("r2", "running"),
            run("r2", "failed"),
        ];
        assert_eq!(heard(&steps), ["Working", "Failed"]);
    }

    #[test]
    fn a_subagents_thread_on_screen_says_nothing() {
        let mut turns = Turns::default();
        let lineage = |kind: &str| {
            json!({"lineage": {"parentThreadId": "a", "rootThreadId": "a",
                "relationshipToParent": kind, "sideChat": kind == "fork"}})
        };
        for (kind, said) in [("subagent", 0), ("fork", 1)] {
            let open = |status| {
                let fields = with(run("r1", status), lineage(kind));
                [(row("s", "Helper", &fields), None)]
            };
            assert!(turns.of_open_threads(&open("running")).is_empty());
            let texts = turns.of_open_threads(&open("completed"));
            assert_eq!(texts.len(), said, "{kind}");
        }
    }

    /// The toast of another event, or of another thread, is one to read.
    #[test]
    fn a_toast_shows_the_event_that_was_told_or_another() {
        use crate::ui::toasts::Kind;
        let toast = |title: &str, thread: &str| {
            let mut toast = Toast::new(Kind::Info, title).description("Fix login");
            toast.action = Some(("Open thread".into(), Action::OpenThread(thread.into())));
            toast
        };
        let events = [
            ("Done", "Thread completed"),
            ("Failed", "Thread failed"),
            ("Needs approval", "Approval needed"),
            ("Needs your input", "Input needed"),
        ];
        for (words, own) in events {
            let told = Told {
                thread: login(json!({})),
                words,
                on_screen: false,
            };
            let others = events.map(|(_, title)| title);
            for title in others.into_iter().chain(["Usage limit reached", "Copied"]) {
                let shows = told.is_shown_by(&toast(title, "login"));
                assert_eq!(shows, title == own, "{words}: {title}");
            }
            assert!(!told.is_shown_by(&toast(own, "docs")));
            assert!(!told.is_shown_by(&Toast::new(Kind::Info, own)));
        }
    }

    /// The list can come back as it was: the first change after that is told.
    #[test]
    fn a_list_that_comes_back_unchanged_is_gone_over_once() {
        let mut turns = Turns::default();
        let hear = |turns: &mut Turns, list: &[Arc<Thread>]| {
            assert!(turns.changed(7) && !turns.changed(7));
            let told = turns.of_other_threads(list, &[]);
            told.iter().map(Told::text).collect::<Vec<_>>()
        };
        let works = [login(run("r1", "running"))];
        assert!(hear(&mut turns, &works).is_empty());
        turns.connection_lost();
        assert!(hear(&mut turns, &works).is_empty());
        let done = turns.of_other_threads(&[login(run("r1", "completed"))], &[]);
        assert_eq!(done[0].text(), "Done: Fix login");
    }

    /// What the threads of `steps` say while none is on screen, each step a list of them.
    fn told(steps: &[Vec<Arc<Thread>>]) -> Vec<String> {
        let mut turns = Turns::default();
        let mut told = Vec::new();
        for threads in steps {
            let texts = turns.of_other_threads(threads, &[]);
            told.extend(texts.iter().map(Told::text));
        }
        told
    }

    fn login(fields: Value) -> Arc<Thread> {
        row("login", "Fix login", &fields)
    }

    /// What the thread says as it goes through `steps`.
    fn login_tells(steps: &[Value]) -> Vec<String> {
        let steps: Vec<_> = steps.iter().cloned().map(login).collect();
        told(&steps.into_iter().map(|step| vec![step]).collect::<Vec<_>>())
    }

    #[test]
    fn another_thread_is_named_with_the_same_words() {
        let works = || run("r1", "running");
        let steps = [
            works(),
            asks(works(), "q1", "command"),
            asks(works(), "q1", "command"),
            asks(works(), "q2", "command"),
            works(),
            asks(works(), "q3", "user_input"),
            run("r1", "completed"),
            run("r2", "failed"),
            // The run can end between two updates.
            run("r3", "interrupted"),
            run("r4", "running"),
        ];
        let said = [
            "Needs approval: Fix login",
            "Needs approval: Fix login",
            "Needs your input: Fix login",
            "Done: Fix login",
            "Failed: Fix login",
            "Stopped: Fix login",
        ];
        assert_eq!(login_tells(&steps), said);
    }

    #[test]
    fn a_subagents_request_is_told_by_the_thread_above_it() {
        let asks = |id: &str, kind: &str| {
            let mut thread = (*login(run("r1", "running"))).clone();
            thread.pending_subagent_request = Some(kind.into());
            thread.pending_subagent_request_id = Some(id.into());
            vec![Arc::new(thread)]
        };
        let steps = [
            vec![login(run("r1", "running"))],
            asks("q1", "approval"),
            asks("q1", "approval"),
            // Another one takes its place at once.
            asks("q2", "approval"),
            asks("q3", "user_input"),
        ];
        let said = [
            "Needs approval: Fix login",
            "Needs approval: Fix login",
            "Needs your input: Fix login",
        ];
        assert_eq!(told(&steps), said);
    }

    #[test]
    fn the_end_of_each_run_is_told_once() {
        let steps = [
            run("r1", "running"),
            run("r1", "completed"),
            // Renamed, or marked unread.
            with(run("r1", "completed"), json!({"title": "Fix the login"})),
            with(
                run("r1", "completed"),
                json!({"updatedAt": "2026-12-24T11:00:00Z"}),
            ),
            run("r2", "rolled_back"),
        ];
        assert_eq!(login_tells(&steps), ["Done: Fix login"]);
        // A queued message taken back while another run works.
        let steps = [
            run("r1", "running"),
            with(run("r2", "cancelled"), json!({"activeRunId": "r1"})),
        ];
        assert!(login_tells(&steps).is_empty());
    }

    #[test]
    fn an_end_with_nothing_to_tell_or_held_back_by_other_work_is_not_told() {
        let done = || run("r1", "completed");
        let task = |kind: &str| json!({"pendingBackgroundTasks": [{"kind": kind, "taskId": "t"}]});
        let awaited = json!({"pendingBackgroundTasks": [{"kind": "command", "awaited": true}]});
        let wake = |id: &str| {
            json!({"latestRunBackgroundWake": true,
                "pendingBackgroundTasks": [{"kind": "monitor", "taskId": id}]})
        };
        // T3 v0.1.17 says so of each thread, and marks what the agent awaits.
        let marks = |fields: Value| with(fields, json!({"latestRunBackgroundWake": false}));
        for (fields, told) in [
            (json!({"latestRunQuiet": true}), 0),
            (json!({"latestRunStopRequested": true}), 0),
            // What cannot be read is as if absent.
            (
                json!({"latestRunStopRequested": "maybe", "latestRunBackgroundWake": 3}),
                1,
            ),
            (task("subagent"), 0),
            (task("background_task"), 0),
            (awaited, 0),
            // A command or a monitor may be there to stay. The older server cannot say it of a
            // monitor.
            (task("command"), 1),
            (task("monitor"), 0),
            (marks(task("monitor")), 1),
            // A later server's: some work that this version cannot name.
            (task("something new"), 0),
            (wake("m"), 0),
            (wake("pull-request-watch:7"), 1),
        ] {
            let steps = [run("r1", "running"), with(done(), fields.clone())];
            assert_eq!(login_tells(&steps).len(), told, "{fields}");
        }
        // Once that work is over, the end is told.
        let steps = [run("r1", "running"), with(done(), task("subagent")), done()];
        assert_eq!(login_tells(&steps), ["Done: Fix login"]);
        // A failure is told whatever is left behind it.
        let failed = with(run("r1", "failed"), json!({"latestRunQuiet": true}));
        assert_eq!(
            login_tells(&[run("r1", "running"), failed]),
            ["Failed: Fix login"]
        );
    }

    #[test]
    fn threads_seen_for_the_first_time_or_out_of_the_lists_say_nothing() {
        let docs = |fields: Value| row("docs", "Update docs", &fields);
        let steps = [
            vec![login(run("r1", "completed"))],
            // It comes with its request.
            vec![
                login(run("r1", "completed")),
                docs(asks(run("r1", "running"), "q", "command")),
            ],
            // The list is empty for a moment, then comes back changed.
            vec![],
            vec![login(run("r2", "failed")), docs(run("r1", "completed"))],
        ];
        assert!(told(&steps).is_empty());
        for aside in [
            json!({"archivedAt": "2026-12-24T10:00:00Z"}),
            json!({"lineage": {"parentThreadId": "a", "relationshipToParent": "subagent"}}),
            json!({"lineage": {"parentThreadId": "a", "relationshipToParent": "fork",
                "sideChat": true}}),
        ] {
            let steps = [
                with(run("r1", "running"), aside.clone()),
                with(run("r1", "completed"), aside.clone()),
            ];
            assert!(login_tells(&steps).is_empty(), "{aside}");
        }
    }

    #[test]
    fn a_thread_on_screen_is_not_told_as_another_one_even_once_left() {
        let mut turns = Turns::default();
        let mut tell = |fields: Value, on_screen: bool| {
            let thread = login(fields);
            let open: Vec<Open> = on_screen
                .then(|| (thread.clone(), None))
                .into_iter()
                .collect();
            let threads = [thread];
            let texts = turns.of_other_threads(&threads, &open);
            texts.iter().map(Told::text).collect::<Vec<_>>()
        };
        assert!(tell(run("r1", "running"), false).is_empty());
        assert!(tell(run("r1", "completed"), true).is_empty());
        assert!(tell(run("r1", "completed"), false).is_empty());
        assert_eq!(tell(run("r2", "completed"), false), ["Done: Fix login"]);
    }
}
