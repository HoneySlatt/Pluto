//! T3's cases (`MessagesTimeline.logic.test.ts`), and what its rules say of the others.

use serde_json::json;

use super::*;
use crate::model::{RuntimeSummary, Thread};
use crate::timeline::{Expansion, Row, rows_showing, unfold};

const AT: &str = "2026-01-01T00:00:00Z";

/// An item of the run `r`.
fn item(id: &str, kind: &str, fields: Value) -> Value {
    let mut item = json!({"id": id, "threadId": "t", "runId": "r", "ordinal": 0, "type": kind,
        "status": "completed", "startedAt": AT, "completedAt": AT, "updatedAt": AT});
    for (key, value) in fields.as_object().expect("fields") {
        item[key] = value.clone();
    }
    item
}

fn user(id: &str) -> Value {
    let fields = json!({"messageId": id, "text": id, "inputIntent": "turn_start", "runId": null});
    item(id, "user_message", fields)
}

fn steer(id: &str) -> Value {
    let fields = json!({"messageId": id, "text": id, "inputIntent": "steer", "runId": null});
    item(id, "user_message", fields)
}

fn says(id: &str) -> Value {
    item(
        id,
        "assistant_message",
        json!({"messageId": id, "text": id}),
    )
}

fn command(id: &str, status: &str) -> Value {
    item(
        id,
        "command_execution",
        json!({"input": "ls", "status": status}),
    )
}

/// Where the thread is.
#[derive(Clone, Copy, PartialEq)]
enum Run {
    Settled,
    Running,
    /// The provider's turn is over, the run is not settled yet.
    Ended,
}

fn thread(run: Run) -> Thread {
    let working = run != Run::Settled;
    let status = if working { "running" } else { "completed" };
    Thread {
        id: "t".into(),
        latest_run: Some(RunSummary {
            run_id: "r".into(),
            status: status.into(),
            completed_at: (!working).then(|| AT.into()),
            ..Default::default()
        }),
        runtime: working.then(|| RuntimeSummary {
            status: status.into(),
            active_run_id: Some("r".into()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn detail(run: Run, items: &[Value]) -> Detail {
    let visible: Vec<Value> = items
        .iter()
        .map(|item| {
            json!({"visibility": "local", "sourceThreadId": "t", "sourceItemId": item["id"],
                "item": item})
        })
        .collect();
    let turn = if run == Run::Running {
        "running"
    } else {
        "completed"
    };
    serde_json::from_value(json!({"thread": {"id": "t"}, "visibleTurnItems": visible,
        "runs": [{"id": "r", "status": "running", "activeAttemptId": "try"}],
        "providerTurns": [
            {"runAttemptId": "try", "ordinal": 1, "status": "failed"},
            {"runAttemptId": "try", "ordinal": 2, "status": turn},
            {"runAttemptId": "other", "ordinal": 3, "status": "completed"}]}))
    .expect("a detail")
}

fn names(rows: Vec<Row>) -> Vec<String> {
    rows.into_iter()
        .flat_map(|row| match row {
            Row::User(m) | Row::Assistant { message: m, .. } => vec![m.id],
            Row::Work { id, .. } | Row::Event { id, .. } | Row::Compaction { id, .. } => vec![id],
            Row::WorkDetails { entries, .. } | Row::LiveWork { entries, .. } => {
                entries.into_iter().map(|entry| entry.id).collect()
            }
            Row::TurnFold { .. } => vec!["fold".into()],
            Row::WorkToggle { summary, .. } => vec![summary],
            Row::Working { .. } => vec!["working".into()],
            Row::Thinking { .. } => vec!["thinking".into()],
            other => panic!("{other:?}"),
        })
        .collect()
}

fn shown(run: Run, calls: ToolCalls, items: &[Value]) -> Vec<String> {
    let mut expansion = Expansion::default();
    expansion.turns.insert("r".into());
    let showing = Showing {
        calls,
        revealed: None,
    };
    names(rows_showing(
        &thread(run),
        &detail(run, items),
        &expansion,
        &showing,
    ))
}

#[test]
fn a_setting_of_a_newer_version_shows_everything() {
    let read = |setting: Value| ToolCalls::read(&setting);
    assert_eq!(read(json!("showAll")), ToolCalls::ShowAll);
    assert_eq!(read(json!("hideSuccessful")), ToolCalls::HideSuccessful);
    assert_eq!(read(json!("hideAll")), ToolCalls::HideAll);
    assert_eq!(read(json!("zen")), ToolCalls::Zen);
    for other in [Value::Null, json!("hideReads"), json!(2), json!({})] {
        assert_eq!(read(other), ToolCalls::ShowAll);
    }
}

#[test]
fn calls_leave_and_failures_stay() {
    let turn = [
        user("user"),
        says("step"),
        command("passed", "completed"),
        command("failed", "failed"),
        says("final"),
    ];
    let settled = |calls| shown(Run::Settled, calls, &turn);
    assert_eq!(
        settled(ToolCalls::ShowAll),
        ["user", "fold", "step", "Ran 2 commands", "final"]
    );
    assert_eq!(
        settled(ToolCalls::HideSuccessful),
        ["user", "fold", "step", "failed", "final"]
    );
    assert_eq!(
        settled(ToolCalls::HideAll),
        ["user", "fold", "step", "final"]
    );
    assert_eq!(settled(ToolCalls::Zen), ["user", "final"]);
    // Nothing left to fold.
    let short = [user("user"), command("failed", "failed"), says("final")];
    assert_eq!(
        shown(Run::Settled, ToolCalls::HideAll, &short),
        ["user", "final"]
    );
}

/// A call that ended well while its output says otherwise is a failure too.
#[test]
fn every_kind_of_call_leaves_and_an_exit_code_keeps_it() {
    let kinds = [
        "command_execution",
        "file_change",
        "file_search",
        "web_search",
        "dynamic_tool",
    ];
    for kind in kinds {
        let turn = [user("u"), item("call", kind, json!({"toolName": "x"}))];
        for calls in [
            ToolCalls::HideSuccessful,
            ToolCalls::HideAll,
            ToolCalls::Zen,
        ] {
            assert_eq!(shown(Run::Settled, calls, &turn), ["u"], "{kind}");
        }
    }
    let mut broken = command("broken", "completed");
    broken["exitCode"] = json!(1);
    let turn = [user("u"), broken, says("final")];
    assert_eq!(
        shown(Run::Settled, ToolCalls::HideSuccessful, &turn),
        ["u", "fold", "broken", "final"]
    );
}

/// What is not a call stays with every choice.
#[test]
fn approvals_questions_and_errors_always_show() {
    let answers = json!({"requestId": "q", "status": "completed",
        "questions": [{"id": "n", "question": "Which?"}],
        "questionAnswer": {"requestId": "q", "answers": {"n": "This"}}});
    let turn = [
        user("u"),
        item(
            "asks",
            "approval_request",
            json!({"status": "waiting", "requestId": "waits", "prompt": "rm"}),
        ),
        item("question", "user_input_request", answers),
        item(
            "error",
            "error",
            json!({"status": "failed", "failure": {"message": "No credit"}}),
        ),
        item("compaction", "compaction", json!({})),
        item("child", "subagent", json!({"status": "running"})),
        item("fork", "fork", json!({})),
    ];
    let shown = |calls| {
        let mut detail = detail(Run::Running, &turn);
        let request = json!({"id": "waits", "kind": "command", "status": "pending"});
        detail.runtime_requests = vec![serde_json::from_value(request).expect("a request")];
        let showing = Showing {
            calls,
            revealed: None,
        };
        let expansion = Expansion::default();
        names(rows_showing(
            &thread(Run::Running),
            &detail,
            &expansion,
            &showing,
        ))
    };
    for calls in [
        ToolCalls::HideSuccessful,
        ToolCalls::HideAll,
        ToolCalls::Zen,
    ] {
        let rows = shown(calls);
        for kept in ["asks", "question", "error", "compaction", "fork"] {
            assert!(rows.iter().any(|row| row == kept), "{kept}: {rows:?}");
        }
        let child = rows.iter().any(|row| row == "child");
        assert_eq!(child, calls != ToolCalls::Zen, "{rows:?}");
    }
}

/// A message can answer every approval that waits: none is folded with the calls around it.
#[test]
fn each_approval_that_waits_has_its_own_row() {
    let asks = |id: &str| {
        let fields = json!({"status": "waiting", "requestId": id, "prompt": "rm"});
        item(id, "approval_request", fields)
    };
    let mut turn = vec![user("u")];
    for id in ["one", "two"] {
        turn.extend((0..4).map(|n| command(&format!("{id}-{n}"), "completed")));
        turn.push(asks(id));
    }
    turn.extend((0..4).map(|n| command(&format!("last-{n}"), "completed")));
    let rows = |statuses: [&str; 2]| {
        let mut detail = detail(Run::Running, &turn);
        let requests = ["one", "two"].into_iter().zip(statuses);
        let requests = requests.map(|(id, status)| {
            let request = json!({"id": id, "kind": "command", "status": status});
            serde_json::from_value(request).expect("a request")
        });
        detail.runtime_requests = requests.collect();
        let rows = rows_showing(
            &thread(Run::Running),
            &detail,
            &Expansion::default(),
            &Showing::default(),
        );
        let mut rows = names(rows);
        rows.retain(|row| ["one", "two"].contains(&row.as_str()));
        rows
    };
    assert_eq!(rows(["pending", "pending"]), ["one", "two"]);
    assert_eq!(rows(["resolved", "pending"]), ["two"]);
}

/// "Shows Thinking while the agent works": a running call shows only where the successful leave.
#[test]
fn a_hidden_call_that_runs_reads_thinking() {
    let turn = [user("u"), command("runs", "running")];
    let shown = |calls| shown(Run::Running, calls, &turn);
    assert_eq!(shown(ToolCalls::HideSuccessful), ["u", "working", "runs"]);
    assert_eq!(shown(ToolCalls::HideAll), ["u", "working", "thinking"]);
    assert_eq!(shown(ToolCalls::Zen), ["u", "working", "thinking"]);
}

#[test]
fn zen_keeps_what_answered_a_steer() {
    let zen = |run, items: &[Value]| shown(run, ToolCalls::Zen, items);
    let call = || command("call", "completed");
    assert_eq!(
        zen(
            Run::Settled,
            &[user("user"), steer("steer"), says("answer"), says("final")]
        ),
        ["user", "steer", "answer", "final"]
    );
    assert_eq!(
        zen(
            Run::Settled,
            &[
                user("user"),
                steer("steer"),
                says("step"),
                call(),
                says("final")
            ]
        ),
        ["user", "steer", "final"]
    );
    assert_eq!(
        zen(
            Run::Running,
            &[user("user"), steer("steer"), says("answer"), says("step")]
        ),
        ["user", "working", "steer", "answer", "thinking"]
    );
}

/// The answer shows once the provider's turn is over, before the run settles.
#[test]
fn zen_shows_the_answer_when_the_turn_ends() {
    let zen = |run, items: &[Value]| shown(run, ToolCalls::Zen, items);
    let mut turn = vec![user("user"), says("step"), says("final")];
    assert_eq!(zen(Run::Running, &turn), ["user", "working", "thinking"]);
    assert_eq!(zen(Run::Ended, &turn), ["user", "final"]);
    // The next prompt waits for its own answer.
    turn.push(user("next"));
    assert_eq!(zen(Run::Ended, &turn), ["user", "final", "next", "working"]);
}

/// While the agent works, the last thing written is no answer yet: neither what the run that works
/// wrote before a prompt that waits, nor what another run wrote since the prompt.
#[test]
fn zen_hides_the_steps_of_the_turn_that_runs() {
    let zen = |run, items: &[Value]| shown(run, ToolCalls::Zen, items);
    let waits = [user("user"), says("step"), user("next")];
    let rows = ["user", "next", "working", "thinking"];
    assert_eq!(zen(Run::Running, &waits), rows);
    let mut other = says("other");
    other["runId"] = json!("before");
    let since = [user("user"), other.clone(), says("step")];
    let rows = ["user", "working", "thinking"];
    assert_eq!(zen(Run::Running, &since), rows);
    // Before the prompt, it answered the one before.
    let before = [user("first"), other, user("user"), says("step")];
    let rows = ["first", "other", "user", "working", "thinking"];
    assert_eq!(zen(Run::Running, &before), rows);
}

#[test]
fn an_answer_that_says_it_is_final_shows_at_once() {
    let mut answer = says("done");
    answer["phase"] = json!("final_answer");
    let turn = [user("u"), says("step"), answer, says("more")];
    assert_eq!(
        shown(Run::Running, ToolCalls::Zen, &turn),
        ["u", "working", "done", "thinking"]
    );
}

#[test]
fn a_citation_reveals_what_zen_hides() {
    let detail = detail(Run::Settled, &[user("u"), says("step"), says("final")]);
    let thread = thread(Run::Settled);
    let mut showing = Showing {
        calls: ToolCalls::Zen,
        revealed: Some("step".into()),
    };
    let rows = rows_showing(&thread, &detail, &Expansion::default(), &showing);
    assert_eq!(names(rows), ["u", "step", "final"]);
    // There is no fold to open for it; the other choices have theirs.
    let mut expansion = Expansion::default();
    assert!(!unfold(&thread, &detail, &showing, "step", &mut expansion));
    showing.calls = ToolCalls::HideAll;
    assert!(unfold(&thread, &detail, &showing, "step", &mut expansion));
    assert!(expansion.turns.contains("r"), "its turn is open");
}

#[test]
fn the_live_answer_is_the_last_line_written_since_the_prompt() {
    let live = |items: &[Value]| live_answer(&detail(Run::Running, items));
    let thought = |text: &str| item("t", "reasoning", json!({"text": text}));
    let passed = || command("c", "completed");
    assert_eq!(
        live(&[user("u"), says("step"), passed()]).as_deref(),
        Some("step")
    );
    assert_eq!(
        live(&[
            user("u"),
            says("step"),
            thought("**Reading**\n\nIt is long.")
        ])
        .as_deref(),
        Some("Reading")
    );
    assert_eq!(
        live(&[user("u"), says("step"), thought("  ")]).as_deref(),
        Some("step")
    );
    assert_eq!(live(&[says("before"), user("u"), passed()]), None);
    assert_eq!(
        live(&[says("before"), steer("s")]).as_deref(),
        Some("before")
    );
    let huge = "é".repeat(1 << 20);
    let line = live(&[
        user("u"),
        item("m", "assistant_message", json!({"text": huge})),
    ]);
    assert!(line.is_some_and(|line| line.len() <= PREVIEW));
}
