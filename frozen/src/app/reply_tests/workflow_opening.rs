//! A workflow's own thread: over its script, the phases and the agents that the thread which
//! launched it records, followed for that and no longer.

use super::side_by_side::{child, content, list, unlist};
use super::subagents_page::{in_sight, merge, picture, place, record, rests};
use super::*;

/// The first prompt of the thread `id`.
fn prompt(id: &str, script: bool) -> Value {
    let item = json!({"id": "i", "threadId": id, "runId": "r", "type": "user_message", "ordinal": 1,
        "status": "completed", "startedAt": AT, "updatedAt": AT, "messageId": "m",
        "text": "export const meta = {};\nstep();", "inputIntent": "turn_start",
        "attachments": [], "workflowScript": script});
    json!({"visibleTurnItems": [{"position": 0, "visibility": "local", "sourceThreadId": id,
        "sourceItemId": "i", "item": item}]})
}

fn native(id: &str) -> Value {
    merge(child(id, "a"), json!({"creationSource": "provider"}))
}

/// The agent `index` of a workflow, whose thread is `step`.
fn agent(index: u64, phase: Value, state: &str, thread: Value) -> Value {
    json!({"index": index, "label": format!("Step {index}"), "state": state, "phaseIndex": phase,
        "startedAt": 1_000, "durationMs": 61_000, "childThreadId": thread,
        "result": "Read forty files"})
}

/// What the thread `a` records of the workflow in the thread `flow`.
fn launched(agents: Value) -> Value {
    let workflow = json!({"name": "Review the crate", "status": "running", "phases": [
        {"index": 0, "title": "Read"}, {"index": 1, "title": "Write"}], "agents": agents});
    let fields = json!({"origin": "provider_native", "driver": "claudeAgent",
        "title": "Find what is left to do", "workflow": workflow});
    json!({"subagents": [record("flow", "running", fields)]})
}

fn agents() -> Value {
    json!([
        agent(1, json!(0), "completed", json!("step")),
        agent(2, json!(1), "running", Value::Null),
        agent(3, json!(1), "failed", Value::Null),
        agent(4, Value::Null, "queued", Value::Null)
    ])
}

/// The thread `flow` of a workflow in the main view, opened from the thread `b`.
fn opened() -> Desk {
    let mut desk = Desk::new();
    list(&mut desk, native("flow"));
    list(&mut desk, native("step"));
    desk.select("b");
    desk.sent();
    desk.open("flow", prompt("flow", true));
    desk
}

#[test]
fn a_workflow_shows_its_phases_and_its_agents() {
    let mut desk = opened();
    // Its script is there at once; the rest is with the thread that launched it.
    assert!(desk.shows("Workflow started"));
    assert!(desk.shows("Helper flow") && !desk.shows("Step 1"));
    assert_eq!(desk.subscriptions(), ["select flow", "follow a"]);
    content(&mut desk, "a", launched(agents()));
    for wanted in [
        "Review the crate",
        "Find what is left to do",
        "4 agents · 2 working · 1 done · 1 failed",
        "Read",
        "1/1",
        "Write",
        "1/2",
        "Step 4",
        "Read forty files",
        "1m 01s",
    ] {
        assert!(desk.shows(wanted), "{wanted}: {:?}", desk.texts());
    }
    // From its heading down to its script, each agent under its phase.
    let order = [
        "Review the crate",
        "Read",
        "Step 1",
        "Write",
        "Step 2",
        "Step 3",
        "Step 4",
    ];
    let tops = order.map(|text| place(&desk, text).top());
    assert!(tops.is_sorted(), "{tops:?}");
    let texts = desk.texts();
    let script = texts.iter().find(|(text, _)| text.contains("step();"));
    assert!(script.expect("the script").1.top() > tops[6]);

    // What it launches meanwhile shows as it comes.
    let more = merge(
        record("flow", "running", json!({})),
        launched(json!([agent(1, json!(0), "completed", json!("step"))]))["subagents"][0].clone(),
    );
    desk.update_of("a", "subagent.updated", more);
    assert!(desk.shows("1 agent · 1 done"), "{:?}", desk.texts());
    assert!(!desk.shows("Step 2"));
}

/// An agent that has a thread opens it, and the thread that launched the workflow is followed for
/// no longer than the workflow is on screen.
#[test]
fn an_agent_opens_its_thread_and_the_parent_is_left() {
    let mut desk = opened();
    content(&mut desk, "a", launched(agents()));
    desk.sent();
    let at = place(&desk, "Step 2").center();
    desk.click_at(at);
    assert!(desk.sent().is_empty(), "it has no thread");
    let at = place(&desk, "Step 1").center();
    desk.click_at(at);
    assert_eq!(desk.app().panel_thread().as_deref(), Some("step"));
    assert_eq!(desk.subscriptions(), ["follow step"]);
    desk.select("b");
    let mut left = desk.subscriptions();
    left.sort();
    assert_eq!(left, ["select b", "unfollow a", "unfollow step"]);
}

/// Beside the thread that launched it, it takes what that one already receives.
#[test]
fn a_workflow_beside_its_parent_follows_nothing_more() {
    let mut desk = Desk::new();
    list(&mut desk, native("flow"));
    desk.open("a", launched(agents()));
    desk.sent();
    desk.app().open_related_thread("flow", None);
    desk.steps(3);
    content(&mut desk, "flow", prompt("flow", true));
    assert_eq!(desk.subscriptions(), ["follow flow"]);
    assert!(desk.shows("Step 1"), "{:?}", desk.texts());
}

#[test]
fn only_a_workflow_has_its_parent_followed() {
    // A subagent's prompt, a thread of the app's own that quotes a script, a parent gone.
    let mut desk = Desk::new();
    list(&mut desk, native("flow"));
    list(&mut desk, child("own", "a"));
    let orphan = merge(
        child("orphan", "gone"),
        json!({"creationSource": "provider"}),
    );
    list(&mut desk, orphan);
    desk.select("b");
    desk.sent();
    for (thread, script) in [("flow", false), ("own", true), ("orphan", true)] {
        desk.open(thread, prompt(thread, script));
        assert_eq!(desk.subscriptions(), [format!("select {thread}")]);
    }

    // The parent goes meanwhile, or cannot say: the script stays.
    let mut desk = opened();
    content(&mut desk, "a", launched(json!("agents")));
    assert!(desk.shows("Review the crate") && !desk.shows(" agents · "));
    desk.sent();
    unlist(&mut desk, "a");
    assert_eq!(desk.subscriptions(), ["unfollow a"]);
    assert!(desk.shows("Workflow started") && desk.shows("Helper flow"));
}

/// The thread that launched the panel's workflow is removed with it, or right after: the panel's is
/// not asked of the server again.
#[test]
fn a_removed_workflow_is_not_followed_again_when_its_parent_goes() {
    for together in [true, false] {
        let mut desk = Desk::new();
        list(&mut desk, native("flow"));
        desk.select("b");
        desk.app().open_related_thread("flow", None);
        desk.steps(3);
        content(&mut desk, "flow", prompt("flow", true));
        let mut followed = desk.subscriptions();
        followed.sort();
        assert_eq!(followed, ["follow a", "follow flow", "select b"]);
        for id in ["flow", "a"] {
            desk.sequence += 1;
            let removed =
                json!({"kind": "thread.removed", "sequence": desk.sequence, "threadId": id});
            desk.events
                .send(Event::Data(Route::Shell, removed))
                .unwrap();
            if !together {
                desk.steps(3);
            }
        }
        desk.steps(4);
        let mut left = desk.subscriptions();
        left.sort();
        assert_eq!(
            left,
            ["unfollow a", "unfollow flow"],
            "together: {together}"
        );
    }
}

/// The panel is on a thread that was removed when the one that launched the main view's workflow
/// is removed too.
#[test]
fn a_removed_thread_is_not_followed_again_when_another_goes() {
    let mut desk = opened();
    list(&mut desk, child("gone", "b"));
    desk.app().open_related_thread("gone", None);
    desk.steps(3);
    desk.sent();
    unlist(&mut desk, "gone");
    assert_eq!(desk.app().panel_thread().as_deref(), Some("gone"));
    assert_eq!(desk.subscriptions(), ["unfollow gone"]);
    unlist(&mut desk, "a");
    desk.steps(4);
    assert_eq!(desk.subscriptions(), ["unfollow a"]);
}

/// A thousand agents cost no more than what is in view, and the seconds tick only while one that is
/// in view works.
#[test]
fn a_large_workflow_draws_what_is_in_view_and_rests() {
    let many = |state: &str| {
        let agents = (0..1_000).map(|index| agent(index, json!(0), state, Value::Null));
        launched(agents.collect())
    };
    let mut desk = opened();
    content(&mut desk, "a", many("completed"));
    assert!(desk.shows("1000/1000"), "{:?}", desk.texts());
    let texts = desk.texts();
    let drawn = texts
        .iter()
        .filter(|(text, _)| text.starts_with("Step "))
        .count();
    assert!((1..60).contains(&drawn), "{drawn}");
    let ticks = |desk: &mut Desk| {
        rests(desk);
        let causes = desk.harness.ctx.repaint_causes();
        causes
            .iter()
            .any(|cause| cause.file.ends_with("subagents/opening.rs"))
    };
    assert!(!ticks(&mut desk));
    content(&mut desk, "a", many("running"));
    assert!(ticks(&mut desk));
}

#[test]
fn a_workflow_fits_every_width() {
    for width in [360.0, 720.0, 1440.0] {
        let mut desk = opened();
        content(&mut desk, "a", launched(agents()));
        desk.harness.set_size(egui::vec2(width, 900.0));
        desk.steps(3);
        for wanted in ["Review the crate", "Read", "1/1", "Step 1", "1m 01s"] {
            let mut texts = in_sight(&desk).into_iter();
            let whole =
                texts.any(|(text, rect, all)| text == wanted && all && rect.right() < width);
            assert!(whole, "{wanted} at {width}: {:?}", desk.texts());
        }
        picture(&mut desk, "workflow", width);
    }
}
