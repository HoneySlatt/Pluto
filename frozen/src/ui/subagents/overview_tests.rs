use serde_json::{Value, json};

use super::*;

const HOST: &str = "a";

fn at(minute: u32) -> String {
    format!("2026-12-24T10:{minute:02}:00.000Z")
}

fn with(mut base: Value, fields: Value) -> Value {
    for (key, value) in fields.as_object().expect("fields") {
        base[key] = value.clone();
    }
    base
}

/// The thread `id`, a subagent of `parent`, as the list has it.
fn shell(id: &str, parent: Option<&str>, fields: Value) -> Arc<Thread> {
    let lineage = match parent {
        Some(parent) => json!({"parentThreadId": parent, "relationshipToParent": "subagent",
            "rootThreadId": HOST}),
        None => json!({"rootThreadId": id}),
    };
    let base = json!({"id": id, "title": format!("Thread {id}"), "createdAt": at(0),
        "updatedAt": at(0), "status": "idle", "lineage": lineage});
    Arc::new(Thread::from_shell(&with(base, fields)).expect("a thread"))
}

/// A record of the subagent `id`, whose thread is `t-<id>`.
fn record(id: &str, status: &str, fields: Value) -> Value {
    let base = json!({"id": id, "runId": "run", "parentNodeId": "root", "origin": "app_owned",
        "driver": "codex", "providerInstanceId": "codex", "childThreadId": format!("t-{id}"),
        "prompt": "Look into it", "status": status, "startedAt": at(1), "updatedAt": at(1)});
    with(base, fields)
}

fn detail(subagents: Value) -> Detail {
    serde_json::from_value(json!({"thread": {"id": HOST}, "subagents": subagents,
        "runs": [{"id": "run", "threadId": HOST, "ordinal": 1, "status": "completed"},
            {"id": "undone", "threadId": HOST, "ordinal": 2, "status": "rolled_back"}]}))
    .expect("a detail")
}

/// Each row's thread, or its title without one, after its depth.
fn tree(rows: &[Row]) -> Vec<String> {
    let name = |row: &Row| row.thread_id.clone().unwrap_or_else(|| row.title.clone());
    rows.iter()
        .map(|row| format!("{}{}", "> ".repeat(row.depth), name(row)))
        .collect()
}

#[test]
fn the_active_come_first_then_the_latest() {
    let detail = detail(json!([
        record("old", "completed", json!({"completedAt": at(2)})),
        record(
            "new",
            "failed",
            json!({"startedAt": at(3), "completedAt": at(9)})
        ),
        record("busy", "running", json!({})),
    ]));
    let listed = ["old", "new", "busy"].map(|id| shell(&format!("t-{id}"), Some(HOST), json!({})));
    let mut threads = vec![shell(HOST, None, json!({}))];
    threads.extend(listed);
    let rows = overview(HOST, Some(&detail), &threads);
    assert_eq!(tree(&rows), ["t-busy", "t-new", "t-old"]);
    let statuses: Vec<&str> = rows.iter().map(|row| row.standing.status).collect();
    assert_eq!(statuses, ["running", "failed", "completed"]);
    assert_eq!(rows[2].standing.elapsed().as_deref(), Some("1m 00s"));
    assert!(any(HOST, Some(&detail), &threads));
    assert!(any_working(HOST, Some(&detail), &threads));
}

/// Nested as they were launched, whether their thread or their provider says so; one that works
/// brings those above it to the front.
#[test]
fn each_is_under_the_one_that_launched_it() {
    let native = json!({"origin": "provider_native", "parentNodeId": "lead"});
    let detail = detail(json!([
        record(
            "done",
            "completed",
            json!({"startedAt": at(8), "completedAt": at(9)})
        ),
        record(
            "lead",
            "completed",
            json!({"origin": "provider_native", "completedAt": at(2)})
        ),
        record("aide", "completed", native),
    ]));
    let threads = [
        shell(HOST, None, json!({})),
        shell("t-done", Some(HOST), json!({})),
        shell("t-lead", Some(HOST), json!({})),
        shell("t-aide", Some(HOST), json!({})),
        shell("deep", Some("t-aide"), json!({"status": "running"})),
        // A side chat and another thread's subagent are not this one's.
        shell(
            "side",
            Some(HOST),
            json!({"lineage": {"parentThreadId": HOST, "sideChat": true,
            "relationshipToParent": "fork", "rootThreadId": HOST}}),
        ),
        shell("foreign", Some("elsewhere"), json!({})),
    ];
    let rows = overview(HOST, Some(&detail), &threads);
    assert_eq!(tree(&rows), ["t-lead", "> t-aide", "> > deep", "t-done"]);
    assert_eq!((rows[0].children, rows[2].children), (1, 0));
}

#[test]
fn a_child_asked_again_is_one_row_as_it_stands_last() {
    let again = json!({"childThreadId": "t-one", "startedAt": at(5), "updatedAt": at(5),
        "progress": "Second pass"});
    let detail = detail(json!([
        record(
            "one",
            "completed",
            json!({"completedAt": at(2), "result": "First"})
        ),
        record("two", "running", again),
    ]));
    let threads = [
        shell(HOST, None, json!({})),
        shell("t-one", Some(HOST), json!({})),
    ];
    let rows = overview(HOST, Some(&detail), &threads);
    assert_eq!(tree(&rows), ["t-one"]);
    assert_eq!(rows[0].standing.status, "running");
    assert_eq!(rows[0].preview.as_deref(), Some("Second pass"));
    assert_eq!(
        record_of(&detail, "t-one").map(|a| a.id.as_str()),
        Some("two")
    );
    assert_eq!(record_of(&detail, "t-none"), None);
}

/// Its record is settled, and someone wrote to its thread since.
#[test]
fn a_thread_at_work_says_more_than_its_settled_record() {
    let detail = detail(json!([record(
        "one",
        "completed",
        json!({"completedAt": at(2), "result": "First answer"})
    )]));
    let working = json!({"status": "running", "activityRunStatus": "running",
        "activityRunStartedAt": at(20), "activeRunId": "r9",
        "latestVisibleMessage": {"role": "assistant", "text": "On it again"}});
    let threads = [
        shell(HOST, None, json!({})),
        shell("t-one", Some(HOST), working),
    ];
    let row = &overview(HOST, Some(&detail), &threads)[0];
    assert_eq!(row.standing.status, "running");
    assert_eq!(row.standing.started_at, Some(at(20)));
    assert_eq!(row.standing.completed_at, None);
    assert_eq!(row.preview.as_deref(), Some("On it again"));

    // Nothing new there: the record stands.
    let quiet = json!({"status": "idle", "activityRunStatus": null});
    let threads = [
        shell(HOST, None, json!({})),
        shell("t-one", Some(HOST), quiet),
    ];
    let row = &overview(HOST, Some(&detail), &threads)[0];
    assert_eq!(row.standing.status, "completed");
    assert_eq!(row.preview.as_deref(), Some("First answer"));
}

#[test]
fn those_archived_or_undone_leave_the_list() {
    let detail = detail(json!([
        record("gone", "completed", json!({})),
        record("early", "running", json!({})),
        record("undone", "completed", json!({"runId": "undone"})),
    ]));
    // The list holds the parent, so it is whole: `t-gone` was archived; `t-early` works before the
    // list has it.
    let threads = [
        shell(HOST, None, json!({})),
        shell("t-undone", Some(HOST), json!({})),
    ];
    assert_eq!(tree(&overview(HOST, Some(&detail), &threads)), ["t-early"]);
    // The list is not there yet: all that is recorded shows.
    let rows = overview(HOST, Some(&detail), &[]);
    assert_eq!(tree(&rows).len(), 2);
    let undone = [shell("t-undone", Some(HOST), json!({}))];
    let only_undone = self::detail(json!([record(
        "undone",
        "running",
        json!({"runId": "undone"})
    )]));
    assert!(!any(HOST, Some(&only_undone), &undone));
    assert!(!any_working(HOST, Some(&only_undone), &undone));
}

fn workflow(status: &str) -> Value {
    let step = |index: i64, phase: i64, state: &str, fields: Value| {
        let base = json!({"index": index, "label": format!("step {index}"), "state": state,
            "phaseIndex": phase, "startedAt": 1_000 * index, "childThreadId": format!("w-{index}")});
        with(base, fields)
    };
    let value = json!({"name": "review", "status": status, "phases": [
            {"index": 0, "title": "Read"}, {"index": 1, "title": "Write"}],
        "agents": [step(2, 1, "running", json!({})), step(1, 0, "completed",
            json!({"completedAt": 62_000, "result": "Two findings"})),
            {"index": 3, "prompt": "Sum it up\nin a line", "state": "queued"}]});
    record(
        "flow",
        status,
        json!({"workflow": value, "childThreadId": null,
        "origin": "provider_native", "driver": "claudeAgent"}),
    )
}

/// Its steps are under it by phase, not beside it.
#[test]
fn a_workflow_has_its_phases() {
    let detail = detail(json!([workflow("running")]));
    let threads = [
        shell(HOST, None, json!({})),
        shell("w-1", Some(HOST), json!({})),
        shell("w-2", Some(HOST), json!({})),
        shell("below", Some("w-2"), json!({})),
    ];
    let rows = overview(HOST, Some(&detail), &threads);
    assert_eq!(tree(&rows), ["review", "> below"]);
    let workflow = rows[0].workflow.as_ref().expect("a workflow");
    let phases: Vec<(&str, usize, usize, bool)> = workflow
        .phases
        .iter()
        .map(|p| (p.title.as_str(), p.settled(), p.members.len(), p.running()))
        .collect();
    assert_eq!(phases, [("Read", 1, 1, false), ("Write", 0, 1, true)]);
    assert_eq!(workflow.phases[0].elapsed(0).as_deref(), Some("1m 01s"));
    assert_eq!(workflow.phases[1].elapsed(5_000).as_deref(), Some("3s"));
    assert_eq!(workflow.unphased[0].title, "Sum it up");
    assert_eq!(
        workflow.phases[0].members[0].detail.as_deref(),
        Some("Two findings")
    );
    assert_eq!(
        rows[0].stop,
        Some(Stop::Workflow {
            subagent_id: "flow".into()
        })
    );
}

/// The coordinator failed: a step that says it runs does not any more.
#[test]
fn the_steps_of_a_workflow_that_ended_are_over() {
    let detail = detail(json!([workflow("failed")]));
    let rows = overview(HOST, Some(&detail), &[shell(HOST, None, json!({}))]);
    let steps = rows[0].workflow.as_ref().expect("a workflow").members();
    let statuses: Vec<&str> = steps.map(|step| step.status).collect();
    assert_eq!(statuses, ["completed", "failed", "failed"]);
    assert_eq!(rows[0].stop, None);
}

#[test]
fn a_subagent_on_another_machine_opens_nothing_here() {
    let remote = json!({"childThreadId": null, "title": "Away",
        "remoteChild": {"environmentId": "e", "threadId": "t", "label": "Studio"}});
    let detail = detail(json!([
        record("r", "running", remote.clone()),
        record(
            "again",
            "completed",
            with(remote, json!({"startedAt": at(0), "updatedAt": at(0)}))
        )
    ]));
    let rows = overview(HOST, Some(&detail), &[shell(HOST, None, json!({}))]);
    assert_eq!(tree(&rows), ["Away"]);
    assert_eq!(rows[0].remote.as_deref(), Some("Studio"));
    assert_eq!(rows[0].standing.status, "running");
}

#[test]
fn what_stops_a_subagent_is_what_runs_it() {
    let running = json!({"status": "running", "activityRunStatus": "running",
        "activeRunId": "child-run"});
    let unrecorded = shell("t-own", Some(HOST), running.clone());
    let standing_of = |shell: &Thread| standing(None, Some(shell));
    let stop = stop_target(None, None, Some(&unrecorded), &standing_of(&unrecorded));
    let own = Some(Stop::Thread {
        run_id: "child-run".into(),
    });
    assert_eq!(stop, own);
    // The provider's: only its parent's record says how.
    let native = shell(
        "t-own",
        Some(HOST),
        with(running, json!({"creationSource": "provider"})),
    );
    assert_eq!(
        stop_target(None, None, Some(&native), &standing_of(&native)),
        None
    );
    let idle = shell("t-own", Some(HOST), json!({}));
    assert_eq!(
        stop_target(None, None, Some(&idle), &standing_of(&idle)),
        None
    );
}

/// A field that is missing, unknown or of another type is read for what it is worth, and those
/// that launch each other end.
#[test]
fn what_is_missing_unknown_or_malformed_still_shows() {
    let detail = detail(json!([
        {"id": "bare"},
        record("odd", "hibernating", json!({"startedAt": "yesterday", "title": "  ", "prompt": "",
            "workflow": {"agents": "none", "phases": [3, {"index": "x"}], "status": 4}})),
        record("one", "running", json!({"origin": "provider_native", "parentNodeId": "two"})),
        record("two", "running", json!({"origin": "provider_native", "parentNodeId": "one"})),
        record("self", "idle", json!({"origin": "provider_native", "parentNodeId": "self",
            "parked": true})),
    ]));
    let rows = overview(HOST, Some(&detail), &[]);
    assert_eq!(rows.len(), 5);
    let of = |key: &str| rows.iter().find(|row| row.key == key).expect("a row");
    assert_eq!(of("subagent:bare").title, "Subagent");
    assert_eq!(of("subagent:bare").standing.status, "idle");
    let odd = of("thread:t-odd");
    assert_eq!(
        (odd.title.as_str(), odd.standing.status),
        ("Subagent", "idle")
    );
    assert_eq!(odd.workflow, Some(Workflow::default()));
    assert_eq!(odd.standing.elapsed(), None);
    assert_eq!(of("thread:t-self").shown_status(), "waiting");
    assert_eq!(of("thread:t-self").standing.status, "idle");
    assert_eq!(overview(HOST, None, &[]), []);
    assert!(!any(HOST, None, &[]));
}

#[test]
fn a_threads_dot_tells_what_waits_before_what_works() {
    let activity = |fields: Value| activity_of(&shell("t", Some(HOST), fields));
    let running = json!({"status": "running", "latestRunId": "r"});
    assert_eq!(activity(json!({})), None);
    assert_eq!(activity(running.clone()), Some(Activity::Running));
    let request = |kind: &str| json!({"pendingRuntimeRequest": {"id": "q", "kind": kind}});
    let asks = with(running, request("user_input"));
    assert_eq!(activity(asks.clone()), Some(Activity::Input));
    let approval = with(asks, request("command"));
    assert_eq!(activity(approval), Some(Activity::Approval));
}

#[test]
fn a_model_that_was_replaced_is_no_preview() {
    let said = "Requested model a; the provider reported running b. **Done** with `it`";
    assert_eq!(compact(said).as_deref(), Some("Done with it"));
    assert_eq!(compact(" \n "), None);
    assert_eq!(
        prompt_title(&format!("\n{}", "x".repeat(90)))
            .chars()
            .count(),
        80
    );
}
