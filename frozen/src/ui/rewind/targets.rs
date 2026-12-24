//! Where a thread's conversation can go back to (`ChatView.logic.ts`'s
//! `deriveAvailableRevertTurnCounts`, `threadCheckpoints.ts`'s `findRevertCheckpoint`).
//!
//! A rewind names a checkpoint of the thread's own folder. That checkpoint marks a place in the
//! conversation even when it holds no files (no Git, a failed capture); what the conversation
//! needs is a provider thread that still remembers the turns before it.
use serde_json::Value;

use crate::model::{Checkpoint, Detail, Run, TurnItem};
use crate::timeline::repository_scope;

/// The checkpoint that undoes the turn `run` and every later one, and nothing before it.
pub(super) fn target<'a>(detail: &'a Detail, run: &str) -> Option<&'a Checkpoint> {
    let previous = previous_turn(detail, run)?;
    let checkpoint = checkpoint_at(detail, previous.map_or(0, |run| run.ordinal))?;
    let Some(active) = detail.thread.get("activeProviderThreadId") else {
        // Nothing says what the provider remembers: a snapshot is then the only sure place.
        return holds_files(checkpoint).then_some(checkpoint);
    };
    let active = active.as_str()?;
    let provider_thread = detail.provider_threads.iter().find(|p| p["id"] == active)?;
    let instance = provider_thread["providerInstanceId"].as_str()?;
    if provider_thread["providerSessionId"].as_str().is_none()
        || detail.thread["modelSelection"]["instanceId"] != instance
    {
        return None;
    }
    let remembered = match previous {
        None => true,
        Some(run) => {
            ended_on(detail, run, active)
                || (checkpoint.conversation_only == Some(true)
                    && handed_over_inline(detail, run, provider_thread))
        }
    };
    remembered.then_some(checkpoint)
}

/// The turn before `run`, `Some(None)` for the thread's first, and `None` when nothing tells
/// (`deriveRevertTurnCountByUserMessageId`).
///
/// The server sends the runs of a window of rows, and older pages bring rows without their runs.
/// So a turn missing from the runs may still have come before: the last one listed counts only if
/// the rows shown between it and `run` are of no turn that is unknown.
fn previous_turn<'a>(detail: &'a Detail, run: &str) -> Option<Option<&'a Run>> {
    let ordinal = detail.run(run)?.ordinal;
    let last = detail
        .runs
        .iter()
        .filter(|r| r.ordinal < ordinal && ran(r))
        .max_by_key(|r| r.ordinal);
    let rows = &detail.visible;
    let own = rows
        .iter()
        .rposition(|row| row.item.run_id.as_deref() == Some(run) && asks(&row.item));
    // Backwards, and no further than the start of that last turn: a thread can hold thousands of
    // rows, and every message on the screen asks at every frame.
    let mut heard = false;
    for row in rows[..own.unwrap_or(rows.len())].iter().rev() {
        // A fork shows the turns of its source: they are not its own to undo.
        let Some(id) = row
            .item
            .run_id
            .as_deref()
            .filter(|_| row.visibility != "inherited")
        else {
            continue;
        };
        if last.is_some_and(|last| last.id == id) {
            if asks(&row.item) || row.item.kind == "notification" {
                return Some(last);
            }
            heard |= row.item.kind == "assistant_message";
        } else if detail.run(id).is_none_or(|r| r.ordinal > ordinal && ran(r)) {
            return None;
        }
    }
    // That turn's start is not shown. While older pages remain, an answer of its is enough, but
    // not another item: one of its commands can end after later turns, which those pages hold.
    (heard || !detail.history.partial()).then_some(last)
}

/// Whether an item is the message that starts a turn.
fn asks(item: &TurnItem) -> bool {
    item.kind == "user_message"
        && matches!(item.str("inputIntent"), Some("turn_start" | "queued_turn"))
}

/// Whether a run is a turn of the conversation as it stands.
fn ran(run: &Run) -> bool {
    run.status != "rolled_back"
        // Cancelled in the queue: it never ran, so nothing was captured.
        && !(run.status == "cancelled" && run.started_at.is_none())
}

/// Whether the workspace's files can go back to a checkpoint (`rewindFileRestore`).
pub(super) fn holds_files(checkpoint: &Checkpoint) -> bool {
    checkpoint.status == "ready" && checkpoint.conversation_only != Some(true)
}

/// `findRevertCheckpoint`: the thread's place after its first `turn` turns.
fn checkpoint_at(detail: &Detail, turn: u64) -> Option<&Checkpoint> {
    detail.checkpoints.iter().rev().find(|c| {
        c.status != "stale"
            && match c.app_run_ordinal {
                Some(ordinal) => ordinal == turn,
                // The thread's start, and the places that later runs marked, name no turn.
                None => {
                    c.ordinal_within_scope == turn
                        && (turn == 0 || c.conversation_only == Some(true))
                }
            }
            // A repository's checkpoints follow the thread's own.
            && repository_scope(detail, &c.scope_id).is_none()
    })
}

/// Whether a captured run's last provider turn belongs to the provider thread `active`.
fn ended_on(detail: &Detail, run: &Run, active: &str) -> bool {
    let captured = detail.checkpoints.iter().any(|c| {
        c.run_id.as_deref() == Some(&run.id) && c.app_run_ordinal.is_some() && c.status != "stale"
    });
    let Some(attempt) = run.active_attempt_id.as_deref().filter(|_| captured) else {
        return false;
    };
    let turns = &detail.provider_turns;
    turns
        .iter()
        .filter(|turn| turn["runAttemptId"] == attempt)
        .max_by_key(|turn| turn["ordinal"].as_u64())
        .or_else(|| {
            let attempt = detail.attempts.iter().find(|a| a.id == attempt)?;
            let id = attempt.provider_turn_id.as_deref()?;
            turns.iter().find(|turn| turn["id"] == id)
        })
        .is_some_and(|turn| turn["providerThreadId"] == active)
}

/// Whether the provider thread took over right after `run`, which failed on another one, with
/// the conversation so far in its first prompt (`findProviderHandoffAtRewindBoundary`).
fn handed_over_inline(detail: &Detail, run: &Run, provider_thread: &Value) -> bool {
    let Some(source) = run.provider_thread_id.as_deref() else {
        return false;
    };
    run.status == "failed"
        && run.checkpoint_id.is_none()
        && provider_thread["id"] != source
        && provider_thread["firstRunOrdinal"].as_u64() == run.ordinal.checked_add(1)
        && detail
            .context_handoffs
            .iter()
            .find(|handoff| {
                handoff["toProviderThreadId"] == provider_thread["id"]
                    && handoff["fromProviderThreadIds"]
                        .as_array()
                        .is_some_and(|from| from.iter().any(|id| id == source))
                    && handoff["coveredRunOrdinals"]["to"] == run.ordinal
                    && handoff["strategy"] == "full_thread_summary"
                    && handoff["status"] == "ready"
            })
            .is_some_and(|handoff| handoff["delivery"]["status"] == "inline")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Two turns on the provider thread `live`, with a repository beside the thread's folder.
    fn two_turns() -> Value {
        json!({
            "thread": {"activeProviderThreadId": "live", "modelSelection": {"instanceId": "codex"}},
            "runs": [
                {"id": "r1", "ordinal": 1, "status": "completed", "activeAttemptId": "try1",
                    "providerThreadId": "live", "checkpointId": "c1"},
                {"id": "r2", "ordinal": 2, "status": "completed", "activeAttemptId": "try2",
                    "providerThreadId": "live", "checkpointId": "c2"}],
            "attempts": [{"id": "try1", "providerTurnId": "turn1"}],
            "providerThreads": [{"id": "live", "providerSessionId": "session",
                "providerInstanceId": "codex", "firstRunOrdinal": 1}],
            "providerTurns": [
                {"id": "turn1", "providerThreadId": "live", "runAttemptId": "try1", "ordinal": 1}],
            "checkpointScopes": [{"id": "s"}, {"id": "lib", "repositoryPath": "/work/lib"}],
            "checkpoints": [
                {"id": "start", "scopeId": "s", "ordinalWithinScope": 0, "status": "missing"},
                {"id": "c1", "scopeId": "s", "runId": "r1", "ordinalWithinScope": 1,
                    "appRunOrdinal": 1, "status": "missing"},
                {"id": "lib0", "scopeId": "lib", "ordinalWithinScope": 0, "status": "ready"},
                {"id": "lib1", "scopeId": "lib", "runId": "r1", "ordinalWithinScope": 1,
                    "appRunOrdinal": null, "conversationOnly": true, "status": "ready"}]})
    }

    /// Where the thread's first message goes back to, then its second.
    fn targets(projection: Value) -> [Option<String>; 2] {
        let detail: Detail = serde_json::from_value(projection).unwrap();
        ["r1", "r2"].map(|run| target(&detail, run).map(|c| c.id.clone()))
    }

    /// Rows of a thread by the kind and the run of their items: `inherited` is another thread's.
    fn rows(items: &[(&str, &str)]) -> Value {
        let row = |(kind, run): &(&str, &str)| {
            let (kind, visibility) = match kind.strip_prefix("inherited ") {
                Some(kind) => (kind, "inherited"),
                None => (*kind, "local"),
            };
            let (kind, intent) = match kind {
                "steer" => ("user_message", "steer"),
                kind => (kind, "turn_start"),
            };
            json!({"visibility": visibility,
                "item": {"type": kind, "runId": run, "inputIntent": intent}})
        };
        items.iter().map(row).collect()
    }

    /// Where the message of `run` goes back to, once `shown` is on the screen.
    fn target_among(
        projection: &Value,
        shown: &[(&str, &str)],
        partial: bool,
        run: &str,
    ) -> Option<String> {
        let mut detail: Detail = serde_json::from_value(projection.clone()).unwrap();
        detail.visible = serde_json::from_value(rows(shown)).unwrap();
        detail.history.has_more = partial;
        target(&detail, run).map(|c| c.id.clone())
    }

    const ASKED: &str = "user_message";
    const ANSWERED: &str = "assistant_message";
    const RAN: &str = "command_execution";

    #[test]
    fn the_rows_shown_before_a_message_say_which_turn_came_before() {
        let thread = two_turns();
        let at = |shown: &[(&str, &str)], partial, run| target_among(&thread, shown, partial, run);
        let whole = [(ASKED, "r1"), (ANSWERED, "r1"), (ASKED, "r2")];
        assert_eq!(at(&whole, false, "r1").as_deref(), Some("start"));
        assert_eq!(at(&whole, false, "r2").as_deref(), Some("c1"));
        // Older pages remain: the first message shown may not be the first, the next one is known.
        assert_eq!(at(&whole, true, "r1"), None);
        assert_eq!(at(&whole, true, "r2").as_deref(), Some("c1"));
        // Turns whose runs were not sent came before: alone, or before one that was.
        let paged = [&[(ASKED, "old"), (ANSWERED, "old")], &whole[..]].concat();
        assert_eq!(at(&paged, false, "r1"), None);
        assert_eq!(at(&paged, false, "r2").as_deref(), Some("c1"));
        let between = [(ASKED, "r1"), (ASKED, "old"), (ASKED, "r2")];
        assert_eq!(at(&between, false, "r2"), None);
        // One that said nothing leaves its other rows.
        assert_eq!(at(&[(RAN, "old"), (ASKED, "r1")], false, "r1"), None);
        // An older run can be listed alone, for its to-do list: the turns between are not loaded.
        assert_eq!(at(&[(ASKED, "r2")], true, "r2"), None);
        // So can a late command of an older turn, at the top of the window.
        assert_eq!(at(&[(RAN, "r1"), (ASKED, "r2")], true, "r2"), None);
        // The window can start in the middle of the turn before.
        let cut = [
            (RAN, "r1"),
            (ANSWERED, "r1"),
            (ASKED, "r2"),
            ("steer", "r2"),
        ];
        assert_eq!(at(&cut, true, "r2").as_deref(), Some("c1"));
        // A turn can start without a message, and a message can wait in the queue meanwhile.
        let woken = [(ASKED, "old"), ("notification", "r1"), (ASKED, "r2")];
        assert_eq!(at(&woken, false, "r2").as_deref(), Some("c1"));
        let queued = [(ASKED, "r1"), (ASKED, "r2"), (ANSWERED, "r1"), (RAN, "r2")];
        assert_eq!(at(&queued, false, "r2").as_deref(), Some("c1"));
        // Moved ahead in the queue, a later turn ran first: nothing undoes this one alone.
        assert_eq!(at(&[(ASKED, "r2"), (ASKED, "r1")], false, "r1"), None);
    }

    #[test]
    fn an_older_turns_late_answer_is_not_the_turn_before() {
        let mut thread = two_turns();
        thread["runs"][1]["ordinal"] = json!(3);
        let shown = [
            (ASKED, "r1"),
            (ASKED, "old"),
            (ANSWERED, "r1"),
            (ASKED, "r2"),
        ];
        assert_eq!(target_among(&thread, &shown, false, "r2"), None);
    }

    /// Ordinals keep growing: after a rewind to the start, the first message left has the next.
    #[test]
    fn the_first_message_left_after_a_rewind_goes_back_to_the_start() {
        let mut thread = two_turns();
        thread["runs"][0]["status"] = json!("rolled_back");
        let shown = [(ASKED, "r2")];
        let start = Some("start".to_owned());
        assert_eq!(target_among(&thread, &shown, false, "r2"), start);
        // The runs it undid may be out of the window.
        thread["runs"].as_array_mut().unwrap().remove(0);
        assert_eq!(target_among(&thread, &shown, false, "r2"), start);
        assert_eq!(target_among(&thread, &shown, true, "r2"), None);
    }

    #[test]
    fn a_forks_first_message_goes_back_to_the_start_of_the_fork() {
        let shown = [
            ("inherited user_message", "source"),
            ("inherited assistant_message", "source"),
            (ASKED, "r1"),
            (ASKED, "r2"),
        ];
        let at = |run| target_among(&two_turns(), &shown, false, run);
        assert_eq!(at("r1").as_deref(), Some("start"));
        assert_eq!(at("r2").as_deref(), Some("c1"));
    }

    #[test]
    fn a_message_cancelled_in_the_queue_is_no_turn() {
        let mut thread = two_turns();
        thread["runs"][0]["status"] = json!("cancelled");
        let at = |thread: &Value, shown: &[(&str, &str)]| target_among(thread, shown, false, "r2");
        let cancelled = [(ASKED, "r1"), (ASKED, "r2")];
        assert_eq!(at(&thread, &cancelled).as_deref(), Some("start"));
        // It hides nothing of what came before it.
        let after = [(ASKED, "old"), (ASKED, "r1"), (ASKED, "r2")];
        assert_eq!(at(&thread, &after), None);
        // Cancelled once started, it is one.
        thread["runs"][0]["startedAt"] = json!("2026-10-01T00:00:00.000Z");
        assert_eq!(at(&thread, &cancelled).as_deref(), Some("c1"));
    }

    fn both() -> [Option<String>; 2] {
        [Some("start".into()), Some("c1".into())]
    }

    #[test]
    fn a_place_needs_no_files_and_is_never_a_repositorys() {
        assert_eq!(targets(two_turns()), both());
        let mut discarded = two_turns();
        discarded["checkpoints"][0]["status"] = json!("stale");
        discarded["checkpoints"][1]["status"] = json!("stale");
        assert_eq!(targets(discarded), [None, None]);
    }

    #[test]
    fn the_provider_must_remember_the_conversation() {
        let changed = |pointer: &str, value: Value| {
            let mut projection = two_turns();
            *projection.pointer_mut(pointer).unwrap() = value;
            targets(projection)
        };
        for (pointer, value) in [
            ("/thread/activeProviderThreadId", json!(null)),
            ("/thread/activeProviderThreadId", json!("gone")),
            ("/thread/modelSelection/instanceId", json!("claude")),
            ("/thread/modelSelection", json!(null)),
            ("/providerThreads/0/providerSessionId", json!(null)),
            ("/providerThreads/0/providerInstanceId", json!(null)),
            ("/providerThreads", json!([])),
            ("/providerThreads", json!([null, 3])),
        ] {
            assert_eq!(
                changed(pointer, value.clone()),
                [None, None],
                "{pointer} {value}"
            );
        }
        // The first turn ran on a thread the provider has left: only the start is left.
        let start = [Some("start".into()), None];
        for (pointer, value) in [
            ("/providerTurns/0/providerThreadId", json!("older")),
            ("/providerTurns", json!([])),
            ("/runs/0/activeAttemptId", json!(null)),
            ("/checkpoints/1/runId", json!(null)),
        ] {
            assert_eq!(changed(pointer, value.clone()), start, "{pointer} {value}");
        }
        // Without a turn that names the attempt, the attempt names its turn.
        assert_eq!(
            changed("/providerTurns/0/runAttemptId", json!(null)),
            both()
        );
        // The last turn of an attempt counts.
        let last = json!([
            {"id": "b", "providerThreadId": "older", "runAttemptId": "try1", "ordinal": 2},
            {"id": "a", "providerThreadId": "live", "runAttemptId": "try1", "ordinal": 1}]);
        assert_eq!(changed("/providerTurns", last), start);
    }

    /// A thread that says nothing of its provider keeps the rule Pluto had: a snapshot.
    #[test]
    fn a_silent_thread_goes_back_to_a_snapshot_only() {
        let mut projection = two_turns();
        projection["thread"] = json!({});
        assert_eq!(targets(projection.clone()), [None, None]);
        projection["checkpoints"][1]["status"] = json!("ready");
        assert_eq!(targets(projection), [None, Some("c1".into())]);
    }

    /// The first provider failed at once, and the next one took the conversation over.
    #[test]
    fn a_failed_first_turn_is_a_place_once_the_conversation_was_handed_over() {
        let mut projection = two_turns();
        projection["runs"][0] = json!({"id": "r1", "ordinal": 1, "status": "failed",
            "activeAttemptId": "try1", "providerThreadId": "failed", "checkpointId": null});
        projection["providerThreads"][0]["firstRunOrdinal"] = json!(2);
        projection["providerTurns"] = json!([]);
        projection["checkpoints"][1] = json!({"id": "c1", "scopeId": "s", "runId": "r2",
            "ordinalWithinScope": 1, "appRunOrdinal": null, "conversationOnly": true,
            "status": "missing"});
        projection["contextHandoffs"] = json!([{"toProviderThreadId": "live",
            "fromProviderThreadIds": ["failed"], "coveredRunOrdinals": {"from": 1, "to": 1},
            "strategy": "full_thread_summary", "status": "ready",
            "delivery": {"status": "inline"}}]);
        assert_eq!(targets(projection.clone()), both());
        for (pointer, value) in [
            ("/contextHandoffs", json!([])),
            ("/contextHandoffs/0/delivery", json!(null)),
            ("/contextHandoffs/0/delivery/status", json!("pending")),
            ("/contextHandoffs/0/fromProviderThreadIds", json!("failed")),
            ("/contextHandoffs/0/status", json!("failed")),
            ("/contextHandoffs/0/coveredRunOrdinals/to", json!(2)),
            ("/providerThreads/0/firstRunOrdinal", json!(null)),
            ("/runs/0/status", json!("completed")),
            ("/runs/0/checkpointId", json!("c0")),
            ("/runs/0/providerThreadId", json!("live")),
            ("/checkpoints/1/conversationOnly", json!("yes")),
        ] {
            let mut other = projection.clone();
            *other.pointer_mut(pointer).unwrap() = value.clone();
            assert_eq!(
                targets(other),
                [Some("start".into()), None],
                "{pointer} {value}"
            );
        }
    }
}
