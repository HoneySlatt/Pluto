//! What waits for the user, over all the threads: one row for each that asks something, whatever the
//! list it shows in. Pluto's own: upstream says it on each thread's row alone.

use std::sync::Arc;

use crate::background_tasks;
use crate::model::{Thread, Threads, needs_user_action};
use crate::notifications::{Status, status, unseen_failure};
use crate::requests::approval_label;

/// What a thread asks.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask<'a> {
    /// Its approval, of this kind.
    Approval(&'a str),
    Question,
    /// What only the user has: a secret, or a machine to link. The list does not say which.
    OfTheUser,
    /// Something to do that has no card, in the agent's words: a sign-in page to open.
    ToDo(&'a str),
    /// Its provider's limit stopped it, until this time when it is known.
    Limit(Option<&'a str>),
}

impl Ask<'_> {
    pub fn words(&self) -> &str {
        match self {
            Self::Approval(kind) => approval_label(kind),
            Self::Question => "Question",
            Self::OfTheUser => "Secret or machine to link",
            Self::ToDo(what) => what,
            Self::Limit(_) => "Usage limit reached",
        }
    }
}

/// A thread that waits for the user, and has what it asks on its own page.
#[derive(Debug)]
pub struct Row<'a> {
    pub thread: &'a Arc<Thread>,
    pub ask: Ask<'a>,
    /// When it was asked, when the server says.
    pub since: Option<&'a str>,
}

/// The rows, what stops an agent before a limit, and the one that waits the longest first: a row
/// stays in its place when another comes.
pub fn rows(threads: &Threads) -> Vec<Row<'_>> {
    let rows = threads.iter().filter(|thread| {
        thread.archived_at.is_none() && thread.settled_override.as_deref() != Some("settled")
    });
    let mut rows: Vec<Row<'_>> = rows
        .filter_map(|thread| {
            let (ask, since) = asked(threads, thread)?;
            let since = since.filter(|since| !since.is_empty());
            Some(Row { thread, ask, since })
        })
        .collect();
    // The server writes every time in one form: the alphabet's order is that of time.
    rows.sort_by_key(|row| (matches!(row.ask, Ask::Limit(_)), row.since, &row.thread.id));
    rows
}

/// What `thread` asks on its own page, and since when: its card first.
fn asked<'a>(threads: &Threads, thread: &'a Thread) -> Option<(Ask<'a>, Option<&'a str>)> {
    let below = thread.is_subagent() || thread.is_side_chat();
    if !below || thread.asks_user_from_below(threads) {
        let request = thread.pending_runtime_request.as_ref();
        if let Some(request) = request.filter(|request| request.is_card()) {
            let ask = match request.kind.as_str() {
                "user_input" if request.user_only == Some(true) => Ask::OfTheUser,
                "user_input" => Ask::Question,
                kind => Ask::Approval(kind),
            };
            return Some((ask, Some(&request.created_at)));
        }
        let mut tasks = thread.pending_background_tasks.iter();
        if let Some(task) = tasks.find(|task| needs_user_action(task)) {
            let since = task["needsUserActionAt"].as_str();
            return Some((Ask::ToDo(background_tasks::label(task)), since));
        }
    }
    // Nothing to answer: it was heard of once the thread was opened since. A subagent's is for the
    // agent above it.
    let run = thread.latest_run.as_ref()?;
    let read = thread.last_visited_at.as_ref().and_then(Option::as_deref);
    let stopped = status(thread) == Status::Limited && !thread.is_subagent();
    (stopped && unseen_failure(run, read)).then(|| {
        let runtime = thread.runtime.as_ref();
        let until = runtime.and_then(|runtime| runtime.usage_limit_reset_at.as_deref());
        (Ask::Limit(until), run.completed_at.as_deref())
    })
}

/// The conversation that `thread` belongs to: itself, or for a subagent the first thread above it
/// that is none.
pub fn conversation<'a>(threads: &'a Threads, thread: &'a Arc<Thread>) -> &'a Arc<Thread> {
    let mut seen = vec![&thread.id];
    let mut current = thread;
    while current.is_subagent()
        && let Some(above) = current.lineage.parent_thread_id.as_ref()
        && let Some(above) = threads
            .get(above)
            .filter(|above| !seen.contains(&&above.id))
    {
        seen.push(&above.id);
        current = above;
    }
    current
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::model::State;

    const EARLY: &str = "2026-12-26T09:00:00.000Z";
    const ASKED: &str = "2026-12-26T10:00:00.000Z";
    const LATER: &str = "2026-12-26T11:00:00.000Z";

    fn with(mut row: Value, changes: Value) -> Value {
        for (key, value) in changes.as_object().unwrap() {
            row[key] = value.clone();
        }
        row
    }

    /// A thread at work that asks nothing.
    fn working(id: &str) -> Value {
        json!({"id": id, "projectId": "p", "title": format!("The {id}"), "status": "running",
            "createdAt": EARLY, "updatedAt": EARLY, "latestRunId": format!("run-{id}"),
            "latestRunRequestedAt": EARLY, "latestRunStartedAt": EARLY,
            "activityRunStatus": "running", "activeRunId": format!("run-{id}"),
            "lineage": {"rootThreadId": id}})
    }

    fn asking(id: &str, kind: &str, at: &str) -> Value {
        let request = json!({"id": format!("request-{id}"), "kind": kind, "createdAt": at});
        let row = with(working(id), json!({"pendingRuntimeRequest": request}));
        with(
            row,
            json!({"status": "waiting", "activityRunStatus": "waiting"}),
        )
    }

    /// Stopped by a limit at `at`.
    fn limited(id: &str, at: &str) -> Value {
        let over = json!({"status": "failed", "lastError": "Limit", "activeRunId": null,
            "lastErrorClass": "usage_limit", "usageLimitResetAt": LATER,
            "latestRunCompletedAt": at, "activityRunStatus": null});
        with(working(id), over)
    }

    fn child(row: Value, parent: &str, how: &str) -> Value {
        let mut lineage = json!({"rootThreadId": parent, "parentThreadId": parent});
        match how {
            "side chat" => lineage["sideChat"] = json!(true),
            "step" => lineage["workflowStep"] = json!(true),
            how => lineage["relationshipToParent"] = json!(how),
        }
        with(row, json!({"lineage": lineage}))
    }

    fn state(threads: &[Value]) -> State {
        let mut state = State::default();
        let list = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [], "threads": threads}});
        state.shell(&list).unwrap();
        state
    }

    /// The threads that wait, each with what it asks and since when.
    fn told(state: &State) -> Vec<(&str, String, Option<&str>)> {
        let rows = rows(&state.threads).into_iter();
        rows.map(|row| (&*row.thread.id, row.ask.words().to_owned(), row.since))
            .collect()
    }

    #[test]
    fn each_thing_asked_has_its_row_the_oldest_first() {
        let task = json!({"kind": "command", "taskId": "login", "awaited": true,
            "needsUserAction": true, "needsUserActionAt": ASKED,
            "description": "Open the sign-in page"});
        let mut secret = asking("secret", "user_input", LATER);
        secret["pendingRuntimeRequest"]["userOnly"] = json!(true);
        let state = state(&[
            working("busy"),
            limited("stopped", EARLY),
            secret,
            asking("run", "command", ASKED),
            asking("ask", "user_input", EARLY),
            with(working("page"), json!({"pendingBackgroundTasks": [task]})),
            // The provider signs in again by itself, or its card is elsewhere.
            asking("token", "auth_refresh", EARLY),
        ]);
        assert_eq!(
            told(&state),
            [
                ("ask", "Question".into(), Some(EARLY)),
                ("page", "Open the sign-in page".into(), Some(ASKED)),
                ("run", "Command approval".into(), Some(ASKED)),
                ("secret", "Secret or machine to link".into(), Some(LATER)),
                ("stopped", "Usage limit reached".into(), Some(EARLY)),
            ]
        );
        assert_eq!(rows(&state.threads)[4].ask, Ask::Limit(Some(LATER)));
    }

    /// Answered here or on another device, the server says so in the list.
    #[test]
    fn a_row_leaves_with_its_request() {
        let mut state = state(&[asking("t", "command", ASKED), limited("l", EARLY)]);
        assert_eq!(told(&state).len(), 2);
        let changes = [
            working("t"),
            with(limited("l", EARLY), json!({"lastVisitedAt": ASKED})),
        ];
        for (sequence, thread) in (2..).zip(changes) {
            let item = json!({"kind": "thread.updated", "sequence": sequence,
                "location": "active", "thread": thread});
            state.shell(&item).unwrap();
        }
        assert_eq!(told(&state), []);
    }

    #[test]
    fn what_the_user_put_away_does_not_wait() {
        let settled = json!({"settledOverride": "settled", "settledAt": LATER});
        let state = state(&[
            with(asking("settled", "command", ASKED), settled),
            with(
                asking("archived", "command", ASKED),
                json!({"archivedAt": LATER}),
            ),
        ]);
        assert_eq!(told(&state), []);
    }

    /// The request of a thread below is on its own page: its row leads there, not to the thread
    /// that says it too.
    #[test]
    fn what_is_asked_from_below_is_said_once() {
        let asks = |id, kind| asking(id, kind, ASKED);
        let native = with(
            asks("native", "command"),
            json!({"creationSource": "provider"}),
        );
        let state = state(&[
            working("main"),
            child(asks("one", "command"), "main", "subagent"),
            child(asks("two", "file-change"), "main", "subagent"),
            // Its agent answers first.
            child(asks("three", "user_input"), "main", "subagent"),
            // The thread above asks it already.
            child(native, "main", "subagent"),
            child(limited("four", EARLY), "main", "subagent"),
            child(asks("aside", "user_input"), "main", "side chat"),
            child(asks("step", "command"), "main", "step"),
        ]);
        let rows = told(&state);
        let ids: Vec<&str> = rows.iter().map(|row| row.0).collect();
        assert_eq!(ids, ["aside", "one", "step", "two"]);
        let conversation = |id: &str| {
            let thread = state.threads.get(id).unwrap();
            conversation(&state.threads, thread).id.clone()
        };
        assert_eq!(conversation("one"), "main");
        assert_eq!(conversation("aside"), "aside", "it is one of its own");
        assert_eq!(conversation("main"), "main");
    }

    /// At rest, the agent above leaves the question of its subagent to the user.
    #[test]
    fn a_question_left_by_the_agent_above_waits_for_the_user() {
        let rests = json!({"status": "completed", "activityRunStatus": null, "activeRunId": null,
            "latestRunRequestedAt": LATER, "latestRunCompletedAt": LATER});
        let below = child(asking("below", "user_input", ASKED), "main", "subagent");
        let state = state(&[with(working("main"), rests), below]);
        assert_eq!(told(&state), [("below", "Question".into(), Some(ASKED))]);
    }

    /// Threads that each say the other is above them: a server's mistake ends nothing here.
    #[test]
    fn a_circle_of_threads_has_a_conversation() {
        let state = state(&[
            child(working("a"), "b", "subagent"),
            child(working("b"), "a", "subagent"),
        ]);
        let thread = state.threads.get("a").unwrap();
        let conversation = conversation(&state.threads, thread);
        assert!(["a", "b"].contains(&conversation.id.as_str()));
    }
}
