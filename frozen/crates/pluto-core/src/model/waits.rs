//! What a thread waits for: the work its agent left in the background, its user, and what the
//! threads below it ask (`orchestrationV2PendingBackgroundWork.ts`, `models.ts`, `threadShell.ts`).

use std::cmp::Reverse;
use std::collections::HashMap;

use serde_json::Value;

use super::{PendingRequestSummary, Thread, Threads};
use crate::timeline::parse_time;

/// What a thread asks through the one above it (`RolledUpRequest`), the strongest last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Asked {
    /// A question that the agent above may answer.
    Question,
    /// An answer, or something to do, that only the user can give.
    OfTheUser,
    Approval,
}

impl Asked {
    /// As [`Thread::pending_subagent_request`] tells it.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Question | Self::OfTheUser => "user_input",
            Self::Approval => "approval",
        }
    }
}

/// What a thread shows of those below it: the strongest, then the oldest, is the greatest.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Below {
    pub asked: Asked,
    since: Reverse<String>,
    /// The request's id, or that of the thread that waits without a card.
    pub id: String,
}

/// `needsUserAction`: work that only the user can end, such as a sign-in link to open.
pub fn needs_user_action(task: &Value) -> bool {
    task["needsUserAction"] == true
}

impl Thread {
    /// `backgroundWorkHoldsCompletion`: whether the agent waits for work it left in the background,
    /// so that the end of its run is not the end.
    pub fn awaits_background_work(&self) -> bool {
        let mut tasks = self.pending_background_tasks.iter();
        tasks.any(|task| self.awaits(task))
    }

    /// Whether the agent waits for `task`, one of its own. A command or a monitor is as often a
    /// development server or what watches it: it waits only for one that it marked.
    pub fn awaits(&self, task: &Value) -> bool {
        // The older server marks nothing: there, every monitor is awaited. It never sends this
        // field either, which v0.1.17 sends for every thread.
        let marks = self.latest_run_background_wake.is_some();
        let kind = task["kind"].as_str();
        let stays = kind == Some("command") || (marks && kind == Some("monitor"));
        task["awaited"] == true || !stays
    }

    /// Whether work in the background says that the end of the latest run is not the end: what the
    /// agent awaits, or the monitor that began that run and begins another at each line
    /// (`monitorHoldsWakeCompletion`). The watch of a pull request begins one only for news.
    pub fn background_holds_end(&self) -> bool {
        let monitored = self.latest_run_background_wake == Some(true)
            && self.pending_background_tasks.iter().any(|task| {
                let id = task["taskId"].as_str().unwrap_or_default();
                task["kind"] == "monitor" && !id.starts_with("pull-request-watch:")
            });
        monitored || self.awaits_background_work()
    }

    /// `backgroundWorkNeedsUserAction`: whether the agent waits for what only the user can end. It
    /// has no card, and its end wakes the agent.
    pub fn waits_on_user_action(&self) -> bool {
        self.pending_background_tasks.iter().any(needs_user_action)
    }

    /// `pendingUserInputAt`: when the user was last asked for words, or for something to do; None
    /// when the server does not say.
    pub fn input_asked_at(&self) -> Option<&str> {
        let request = self.pending_runtime_request.as_ref();
        let question = request.filter(|request| request.kind == "user_input");
        let tasks = self.pending_background_tasks.iter();
        let waits = tasks
            .filter(|task| needs_user_action(task))
            .filter_map(|task| task["needsUserActionAt"].as_str());
        // The server writes both in one form: the last in the alphabet is the last in time.
        waits.chain(question.map(|q| q.created_at.as_str())).max()
    }

    /// `isChildRunLive`.
    fn child_run_live(&self) -> bool {
        match &self.activity_run_status {
            Some(status) => status.is_some(),
            None => matches!(
                self.status.as_str(),
                "preparing" | "starting" | "running" | "waiting"
            ),
        }
    }

    /// `asksParent`: whether this thread asks the user something that the thread above it shows
    /// too.
    pub fn asks_parent(&self) -> bool {
        self.asked_above().is_some()
    }

    /// `subagentRequest`, `sideChatRequest`: what this thread asks through the one above it. A
    /// subagent asks while its run is live, unless its provider asks on the thread above already;
    /// what only the user can answer or do outlives that run. A side chat has no agent above it: it
    /// asks its user, at any time. With the card that asks it, if one does.
    fn asked_above(&self) -> Option<(Asked, Option<&PendingRequestSummary>)> {
        let side_chat = self.is_side_chat();
        if !side_chat && (!self.is_subagent() || self.is_provider_native_subagent()) {
            return None;
        }
        let waits = self.waits_on_user_action().then_some(Asked::OfTheUser);
        let request = self.pending_runtime_request.as_ref();
        let user_only = request.is_some_and(|request| request.user_only == Some(true));
        let heard = side_chat || user_only || self.child_run_live();
        let card = request.filter(|_| heard);
        let asked = card.and_then(|request| match request.kind.as_str() {
            "auth_refresh" => None,
            "user_input" if side_chat || user_only => Some(Asked::OfTheUser),
            "user_input" => Some(Asked::Question),
            _ => Some(Asked::Approval),
        });
        let strongest = asked.max(waits)?;
        Some((strongest, card.filter(|_| asked == Some(strongest))))
    }

    /// Whether what this thread asks through the one above it is for the user: a question stops at
    /// the first agent that can answer it, one at work, or about to be woken for it.
    pub(crate) fn asks_user_from_below(&self, threads: &Threads) -> bool {
        let Some((asked, card)) = self.asked_above() else {
            return false;
        };
        let above = self.lineage.parent_thread_id.as_ref();
        let above = above.and_then(|id| threads.get(id));
        asked != Asked::Question
            || above.is_some_and(|above| {
                let answers = card.is_some_and(|card| above.is_yet_to_answer(&card.created_at));
                !answers && !above.child_run_live()
            })
    }

    /// `wakeIsPending`: whether the agent of this thread is still to look at the question that a
    /// subagent asked at `asked_at`. The server wakes it for that, a little later when it is at
    /// rest: it has left the question to the user once a run asked for since has ended, or once it
    /// was stopped since.
    fn is_yet_to_answer(&self, asked_at: &str) -> bool {
        // A question that says no time holds nothing back.
        let Some(asked) = parse_time(asked_at) else {
            return false;
        };
        let since = |at: Option<&String>| {
            let at = at.and_then(|at| parse_time(at));
            at.is_some_and(|at| at >= asked)
        };
        let run = self.latest_run.as_ref();
        let woken = run.is_some_and(|run| since(run.requested_at.as_ref()));
        let stopped = matches!(self.status.as_str(), "interrupted" | "cancelled")
            && run.is_some_and(|run| since(run.completed_at.as_ref()));
        self.status == "queued" || !(woken || stopped)
    }
}

/// `pendingSubagentRequestsByThread`: what each thread shows of those below it that wait on the
/// user: every thread above a subagent, and the one a side chat belongs to. A question stops at the
/// first agent that can answer it: one at work, or about to be woken for it.
pub(super) fn asked_below(threads: &Threads) -> HashMap<String, Below> {
    let mut requests: HashMap<String, Below> = HashMap::new();
    for child in threads.asking_parent() {
        let Some((asked, card)) = child.asked_above() else {
            continue;
        };
        if !child.asks_user_from_below(threads) {
            continue;
        }
        let mut above = child.lineage.parent_thread_id.as_ref();
        let since = card.map_or(child.input_asked_at(), |card| Some(&card.created_at));
        let below = Below {
            asked,
            since: Reverse(since.unwrap_or_default().to_owned()),
            id: card.map_or(&child.id, |card| &card.id).clone(),
        };
        let mut seen = vec![&child.id];
        while let Some(id) = above.filter(|id| !seen.contains(id)) {
            seen.push(id);
            let thread = threads.get(id);
            if asked == Asked::Question && thread.is_none_or(|thread| thread.child_run_live()) {
                break;
            }
            let shown = requests.entry(id.clone());
            let shown = shown.or_insert_with(|| below.clone());
            if below > *shown {
                *shown = below.clone();
            }
            // What a side chat asks stops at the thread it belongs to.
            above = thread
                .filter(|_| !child.is_side_chat())
                .filter(|thread| thread.is_subagent() || thread.is_side_chat())
                .and_then(|thread| thread.lineage.parent_thread_id.as_ref());
        }
    }
    requests
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use serde_json::{Value, json};

    use crate::model::{State, Thread};
    use crate::notifications::{Scanner, Status, status};

    /// A run was asked for, then ended, or asked something.
    const ASKED: &str = "2026-12-20T10:00:00.000Z";
    const ENDED: &str = "2026-12-20T10:05:00.000Z";
    /// The agent above was woken for it.
    const WOKEN: &str = "2026-12-20T10:06:00.000Z";

    fn with(mut row: Value, changes: Value) -> Value {
        for (key, value) in changes.as_object().unwrap() {
            row[key] = value.clone();
        }
        row
    }

    /// A thread at rest, as the older server lists it.
    fn older(id: &str) -> Value {
        json!({"id": id, "projectId": "p", "title": id, "status": "completed",
            "createdAt": ASKED, "updatedAt": ENDED, "latestRunId": format!("{id}-run"),
            "latestRunRequestedAt": ASKED, "latestRunStartedAt": ASKED,
            "latestRunCompletedAt": ENDED, "activityRunStatus": null, "creationSource": "mcp",
            "activeProviderThreadId": "pt", "providerInstanceId": "claudeAgent",
            "pendingRuntimeRequest": null, "pendingBackgroundTasks": [],
            "lineage": {"rootThreadId": id},
            "modelSelection": {"instanceId": "claudeAgent", "model": "m"}})
    }

    /// The same as T3 v0.1.17 lists it: it says of each thread what the older one never does.
    fn newer(id: &str) -> Value {
        with(
            older(id),
            json!({"latestRunBackgroundWake": false, "latestRunQuiet": false,
                "latestRunStopRequested": false, "blockedOnThreadWait": false}),
        )
    }

    /// Its run goes.
    fn at_work() -> Value {
        json!({"status": "running", "activityRunStatus": "running", "latestRunCompletedAt": null})
    }

    fn left(tasks: Value) -> Value {
        json!({ "pendingBackgroundTasks": tasks })
    }

    fn read(row: Value) -> Thread {
        Thread::from_shell(&row).expect("a shell thread")
    }

    /// What is told of a thread that worked, then became each of `rows` for a minute.
    fn told(rows: &[Value]) -> Vec<Vec<&'static str>> {
        let mut scanner = Scanner::default();
        let mut minutes = (0..).map(|minute| Duration::from_secs(60 * minute));
        // The server lists nothing in the background while a run goes.
        let works = with(with(rows[0].clone(), at_work()), left(json!([])));
        scanner.scan(&[Arc::new(read(works))]);
        let mut said = |row: &Value| {
            let mut events = scanner.scan(&[Arc::new(read(row.clone()))]);
            for minute in minutes.by_ref().take(2) {
                events.extend(scanner.released(minute).0);
            }
            events.into_iter().map(|event| event.title).collect()
        };
        rows.iter().map(&mut said).collect()
    }

    /// Such as a sign-in link to open.
    fn sign_in(at: &str) -> Value {
        json!({"kind": "command", "taskId": "login", "awaited": true, "needsUserAction": true,
            "needsUserActionAt": at})
    }

    #[test]
    fn a_wait_that_only_the_user_can_end_asks_for_input() {
        let waits = with(newer("t"), left(json!([sign_in(ENDED)])));
        assert_eq!(status(&read(waits.clone())), Status::Input);
        assert_eq!(
            told(&[waits, newer("t")]),
            [["Input needed"], ["Thread completed"]]
        );
        // One that its agent waits for by itself asks nothing.
        for more in [json!(false), Value::Null] {
            let task = with(sign_in(ENDED), json!({ "needsUserAction": more }));
            let waits = read(with(newer("t"), left(json!([task]))));
            assert_eq!(status(&waits), Status::Waiting);
        }
    }

    #[test]
    fn only_the_work_an_agent_awaits_holds_its_end() {
        for (task, holds) in [
            (json!({"kind": "subagent"}), true),
            (json!({"kind": "background_task"}), true),
            // Read as a task, whatever a later version names it.
            (json!({"kind": "browser"}), true),
            (json!({"kind": "command", "awaited": true}), true),
            (json!({"kind": "monitor", "awaited": true}), true),
            // As often a development server, or what watches it.
            (json!({"kind": "command"}), false),
            (json!({"kind": "monitor"}), false),
        ] {
            let row = with(
                newer("t"),
                left(json!([with(task.clone(), json!({"taskId": "w"}))])),
            );
            let end: &[&str] = &["Thread completed"];
            let (state, said) = match holds {
                true => (Status::Waiting, [&[], end]),
                false => (Status::Ready, [end, &[]]),
            };
            assert_eq!(status(&read(row.clone())), state, "{task}");
            assert_eq!(told(&[row, newer("t")]), said, "{task}");
        }
    }

    /// The older server never says that a monitor is awaited: there, every one holds the end.
    #[test]
    fn a_monitor_of_the_older_server_holds_the_end_of_its_run() {
        for (kind, state) in [
            ("monitor", Status::Waiting),
            ("subagent", Status::Waiting),
            ("command", Status::Ready),
        ] {
            let row = with(older("t"), left(json!([{"kind": kind, "taskId": "w"}])));
            assert_eq!(status(&read(row)), state, "{kind}");
        }
    }

    /// A monitor wakes the agent at each line: the end of a run that one began is no end while it
    /// goes. The watch of a pull request wakes it only with news.
    #[test]
    fn a_run_that_a_monitor_began_ends_with_it() {
        let woken = |task: &str| {
            let row = with(
                newer("t"),
                left(json!([{"kind": "monitor", "taskId": task}])),
            );
            with(row, json!({"latestRunBackgroundWake": true}))
        };
        let end = with(newer("t"), json!({"latestRunBackgroundWake": true}));
        let none: &[&str] = &[];
        assert_eq!(
            status(&read(woken("build"))),
            Status::Ready,
            "it is at rest"
        );
        assert_eq!(
            told(&[woken("build"), end.clone()]),
            [none, &["Thread completed"]]
        );
        let watch = woken("pull-request-watch:7");
        assert_eq!(told(&[watch, end]), [&["Thread completed"], none]);
    }

    /// Its last line begins a run, whose end is the one to tell.
    #[test]
    fn a_monitor_that_stops_is_told_once() {
        let wake = |run: &str, ended: &str| {
            with(
                newer("t"),
                json!({"latestRunBackgroundWake": true, "latestRunId": run,
                    "latestRunCompletedAt": ended}),
            )
        };
        let mut scanner = Scanner::default();
        let mut said = Vec::new();
        for (second, row) in [
            (0, with(newer("t"), at_work())),
            (
                10,
                with(
                    wake("line", ENDED),
                    left(json!([{"kind": "monitor", "taskId": "w"}])),
                ),
            ),
            // It stopped, and its last line is on its way.
            (20, wake("line", ENDED)),
            (22, with(wake("last", ENDED), at_work())),
            (30, wake("last", WOKEN)),
            (40, wake("last", WOKEN)),
        ] {
            let now = Duration::from_secs(second);
            let mut events = scanner.released(now).0;
            events.extend(scanner.scan(&[Arc::new(read(row))]));
            events.extend(scanner.released(now).0);
            said.extend(events.into_iter().map(|event| (second, event.title)));
        }
        assert_eq!(said, [(40, "Thread completed")]);
    }

    /// An imported one has the provider's thread, and no run.
    #[test]
    fn a_thread_that_never_ran_waits_for_nothing() {
        let imported = json!({"latestRunId": null, "status": "idle", "latestRunCompletedAt": null,
            "latestRunStartedAt": null, "latestRunRequestedAt": null});
        for row in [newer("t"), older("t")] {
            assert_eq!(status(&read(with(row, imported.clone()))), Status::Ready);
        }
    }

    /// `thread` below `parent`: a subagent, or a side chat.
    fn below(parent: &str, thread: &str, side_chat: bool) -> Value {
        let lineage = match side_chat {
            true => json!({"parentThreadId": parent, "rootThreadId": "top",
                "relationshipToParent": "fork", "sideChat": true}),
            false => json!({"parentThreadId": parent, "rootThreadId": "top",
                "relationshipToParent": "subagent"}),
        };
        with(newer(thread), json!({ "lineage": lineage }))
    }

    fn asks(kind: &str) -> Value {
        json!({"pendingRuntimeRequest": {"id": "q", "kind": kind, "createdAt": ENDED}})
    }

    /// A card that only the user can answer, such as a machine to link.
    fn link() -> Value {
        json!({"pendingRuntimeRequest": {"id": "q", "kind": "user_input", "createdAt": ENDED,
            "userOnly": true}})
    }

    fn woken() -> Value {
        json!({"latestRunRequestedAt": WOKEN, "latestRunCompletedAt": WOKEN})
    }

    /// The threads that carry what one below them asks, with what it is.
    fn carried(rows: &[Value]) -> Vec<(String, String)> {
        let mut state = State::default();
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [], "threads": rows, "archivedThreads": []}});
        state.shell(&shell).expect("the shell loads");
        let threads = state.threads.iter();
        let asked = threads.filter_map(|thread| {
            let request = thread.pending_subagent_request.clone()?;
            Some((thread.id.clone(), request))
        });
        asked.collect()
    }

    fn on(threads: &[&str], request: &str) -> Vec<(String, String)> {
        let on = |thread: &&str| ((*thread).to_owned(), request.to_owned());
        threads.iter().map(on).collect()
    }

    /// Its run may have ended, and the agent above may work: neither changes who can answer.
    #[test]
    fn what_only_the_user_can_answer_shows_above_a_subagent_at_any_time() {
        let waits = left(json!([sign_in(ENDED)]));
        for (what, asked) in [("a link", link()), ("a wait", waits)] {
            for parent in [newer("top"), with(newer("top"), at_work())] {
                for run in [json!({}), at_work()] {
                    let agent = with(with(below("top", "agent", false), run), asked.clone());
                    let rows = [parent.clone(), agent];
                    assert_eq!(
                        carried(&rows),
                        on(&["top"], "user_input"),
                        "{what}: {rows:?}"
                    );
                }
            }
        }
        // Once its run ended, nobody waits for the answer to any other question.
        for kind in ["user_input", "command"] {
            let agent = with(below("top", "agent", false), asks(kind));
            assert_eq!(carried(&[with(newer("top"), woken()), agent]), [], "{kind}");
        }
    }

    /// The server wakes the agent above for a question: the user is called once it left it.
    #[test]
    fn a_question_is_first_for_the_agent_above() {
        let agent = with(
            with(below("top", "agent", false), at_work()),
            asks("user_input"),
        );
        for (parent, calls, why) in [
            (at_work(), false, "it works"),
            (json!({}), false, "it is about to be woken"),
            (
                json!({"status": "queued", "latestRunRequestedAt": WOKEN}),
                false,
                "it is woken",
            ),
            (woken(), true, "it was, and left the question"),
            (
                json!({"status": "interrupted", "latestRunCompletedAt": WOKEN}),
                true,
                "stopped since",
            ),
            (
                json!({"status": "cancelled", "latestRunCompletedAt": ASKED}),
                false,
                "stopped before",
            ),
        ] {
            let on = if calls {
                on(&["top"], "user_input")
            } else {
                Vec::new()
            };
            assert_eq!(
                carried(&[with(newer("top"), parent), agent.clone()]),
                on,
                "{why}"
            );
        }
        // An approval is the user's alone.
        let agent = with(agent, asks("command"));
        assert_eq!(
            carried(&[with(newer("top"), at_work()), agent]),
            on(&["top"], "approval")
        );
    }

    #[test]
    fn a_question_goes_up_to_the_first_agent_that_can_answer() {
        let agent = with(
            with(below("middle", "agent", false), at_work()),
            asks("user_input"),
        );
        let middle = |changes| with(below("top", "middle", false), changes);
        let top = |changes| with(newer("top"), changes);
        for (above, flagged) in [
            ([top(woken()), middle(woken())], vec!["top", "middle"]),
            ([top(at_work()), middle(woken())], vec!["middle"]),
            ([top(woken()), middle(at_work())], vec![]),
        ] {
            let rows = [above[0].clone(), above[1].clone(), agent.clone()];
            assert_eq!(carried(&rows), on(&flagged, "user_input"), "{rows:?}");
        }
        // What only the user can answer goes all the way up.
        let agent = with(agent, link());
        let rows = [top(at_work()), middle(at_work()), agent];
        assert_eq!(carried(&rows), on(&["top", "middle"], "user_input"));
    }

    /// A side chat has no agent above it: its user is asked, whatever the thread it left does.
    #[test]
    fn what_a_side_chat_asks_shows_on_its_thread() {
        let waits = left(json!([sign_in(ENDED)]));
        for (asked, request) in [
            (asks("user_input"), "user_input"),
            (link(), "user_input"),
            (waits, "user_input"),
            (asks("command"), "approval"),
        ] {
            let side = with(below("top", "side", true), asked);
            let rows = [with(newer("top"), at_work()), side];
            assert_eq!(carried(&rows), on(&["top"], request));
        }
    }

    /// The thread above tells each request once: by its id, as it tells its own.
    #[test]
    fn what_is_asked_below_is_told_once_by_the_thread_above() {
        let request = |id: &str, kind: &str, at: &str| json!({"pendingRuntimeRequest": {"id": id, "kind": kind, "createdAt": at}});
        let agent = |id: &str, asked: Value| with(with(below("top", id, false), at_work()), asked);
        let quiet = || agent("agent", json!({}));
        let next_run = || {
            with(
                newer("top"),
                json!({"latestRunId": "next", "status": "queued"}),
            )
        };
        let top_waits = || with(newer("top"), left(json!([sign_in(ENDED)])));
        let other = || agent("other", request("o", "command", WOKEN));
        let (approval, input): (&[_], &[_]) = (&["Approval needed"], &["Input needed"]);
        let mut state = State::default();
        let mut scanner = Scanner::default();
        for (step, (rows, told)) in [
            (vec![newer("top"), quiet()], [].as_slice()),
            (
                vec![newer("top"), agent("agent", request("a", "command", ENDED))],
                approval,
            ),
            // Another one takes its place at once.
            (
                vec![newer("top"), agent("agent", request("b", "command", ENDED))],
                approval,
            ),
            // A message queued on the thread above is its latest run.
            (
                vec![next_run(), agent("agent", request("b", "command", ENDED))],
                &[],
            ),
            // Another subagent asks after it: it is told in its turn.
            (
                vec![
                    next_run(),
                    other(),
                    agent("agent", request("b", "command", ENDED)),
                ],
                &[],
            ),
            (vec![next_run(), other(), quiet()], approval),
            (vec![next_run(), quiet()], &[]),
            // The thread above waits on the user itself, then something else is asked below.
            (vec![top_waits(), quiet()], input),
            (vec![top_waits(), agent("agent", link())], input),
            // A subagent waits without a card.
            (vec![newer("top"), quiet()], &[]),
            (
                vec![newer("top"), agent("agent", left(json!([sign_in(ENDED)])))],
                input,
            ),
            (
                vec![next_run(), agent("agent", left(json!([sign_in(ENDED)])))],
                &[],
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": step,
                "projects": [], "threads": rows, "archivedThreads": []}});
            state.shell(&shell).expect("the shell loads");
            let events = scanner.scan(&state.threads).into_iter();
            let said: Vec<_> = events.map(|event| (event.thread_id, event.title)).collect();
            let told: Vec<_> = told
                .iter()
                .map(|title| ("top".to_owned(), *title))
                .collect();
            assert_eq!(said, told, "step {step}");
        }
    }

    #[test]
    fn an_approval_is_said_before_a_question() {
        let agent = |id: &str, asked| with(with(below("top", id, false), at_work()), asked);
        let mut rows = vec![
            with(newer("top"), woken()),
            agent("a", asks("user_input")),
            agent("b", asks("command")),
            agent("c", link()),
        ];
        assert_eq!(carried(&rows), on(&["top"], "approval"));
        rows[1..].reverse();
        assert_eq!(carried(&rows), on(&["top"], "approval"));
    }
}
