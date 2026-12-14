//! The scenarios' assertions, ported from `crates/pluto-recording/fork-harness/scenarios.ts` to a
//! reference document (`pluto_engine::reference`). They read only what the reference shows, as the
//! originals read only what T3's adapter reported: an approval's decision and a question's answers
//! are checked when shown, and otherwise through what followed.
//!
//! Shared by the engines' tests: `pluto-engine-acp`'s include this file by its path.

use serde_json::Value;

/// Asserts that `scenario`'s assertions hold on `document`, a reference.
pub fn assert_holds(scenario: &str, document: &Value) {
    let view = &document["thread"];
    match scenario {
        "turn" => turn(view),
        "approval" => approval(view),
        "question" => question(view),
        "interrupt" => interrupt(view),
        "resume" => resume(view),
        "wake" => wake(view),
        other => panic!("no scenario {other:?}"),
    }
}

fn list(value: &Value) -> &Vec<Value> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("{value} is not a list"))
}

fn only_session(view: &Value) -> &Value {
    let sessions = list(&view["sessions"]);
    assert_eq!(sessions.len(), 1, "one session");
    assert_eq!(sessions[0]["resumed"], false, "the session is a new one");
    &sessions[0]
}

fn only_turn(view: &Value) -> &Value {
    let turns = list(&only_session(view)["turns"]);
    assert_eq!(turns.len(), 1, "one turn");
    &turns[0]
}

fn items_of<'a>(turn: &'a Value, kind: &str) -> Vec<&'a Value> {
    list(&turn["items"])
        .iter()
        .filter(|item| item["kind"] == kind)
        .collect()
}

fn assistant_text(turn: &Value) -> String {
    items_of(turn, "assistant")
        .iter()
        .map(|item| item["text"].as_str().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_completed_with_text(turn: &Value, text: &str) {
    assert_eq!(
        turn["outcome"], "completed",
        "turn {} completed",
        turn["turn"]
    );
    assert!(
        assistant_text(turn)
            .to_lowercase()
            .contains(&text.to_lowercase()),
        "turn {}'s reply holds {text:?}",
        turn["turn"]
    );
}

/// The turn's only approval's tool call; the approval's decision is checked when shown.
fn approved_tool(turn: &Value) -> &Value {
    let approvals = items_of(turn, "approval");
    assert_eq!(approvals.len(), 1, "one approval");
    let approval = approvals[0];
    if !approval["answer"].is_null() {
        assert_eq!(
            approval["answer"], "accept",
            "the approval was answered allow"
        );
    }
    items_of(turn, "tool")
        .into_iter()
        .find(|tool| tool["id"] == approval["toolCall"])
        .expect("the approval names the tool call it asks about")
}

fn turn(view: &Value) {
    let only = only_turn(view);
    assert_completed_with_text(only, "pluto turn ok");
    assert!(items_of(only, "tool").is_empty(), "no tool call");
    assert!(items_of(only, "approval").is_empty(), "no approval");
    assert!(items_of(only, "question").is_empty(), "no question");
}

fn approval(view: &Value) {
    let only = only_turn(view);
    assert_eq!(only["outcome"], "completed", "the turn completed");
    let approved = approved_tool(only);
    assert_eq!(
        approved["status"], "completed",
        "the approved tool call completed"
    );
    assert!(
        approved["input"].to_string().contains("hello.txt"),
        "the approved tool call writes hello.txt"
    );
    for tool in items_of(only, "tool") {
        assert_eq!(tool["status"], "completed", "{} completed", tool["name"]);
    }
}

fn question(view: &Value) {
    let only = only_turn(view);
    let questions = items_of(only, "question");
    assert_eq!(questions.len(), 1, "one question");
    let asked = list(&questions[0]["questions"]);
    assert_eq!(asked.len(), 1, "one question asked");
    let first = &asked[0];
    let options = list(&first["options"]);
    assert!(options.len() >= 2, "the question offers its options");
    let first_option = options[0].as_str().expect("an option is text");
    if !questions[0]["answer"].is_null() {
        let id = first["id"].as_str().expect("a question's id is text");
        assert_eq!(
            questions[0]["answer"],
            serde_json::json!({ id: first_option }),
            "answered with the first option"
        );
    }
    // The reply names the option the harness chose.
    assert_completed_with_text(only, first_option);
}

fn interrupt(view: &Value) {
    let only = only_turn(view);
    // T3's own Grok assertion accepts both: Grok reports a cancelled prompt as cancelled.
    let outcome = only["outcome"].as_str().unwrap_or_default();
    assert!(
        ["interrupted", "cancelled"].contains(&outcome),
        "the turn was interrupted, not {outcome}"
    );
    let status = approved_tool(only)["status"].as_str().unwrap_or_default();
    assert!(
        ["stopped", "interrupted"].contains(&status),
        "the approved tool call was stopped, not {status}"
    );
    assert!(
        !assistant_text(only).to_lowercase().contains("slept"),
        "the turn did not finish"
    );
}

fn resume(view: &Value) {
    let sessions = list(&view["sessions"]);
    assert_eq!(sessions.len(), 2, "two sessions");
    let (first, second) = (&sessions[0], &sessions[1]);
    assert_eq!(first["resumed"], false, "the first session is new");
    assert_eq!(second["resumed"], true, "the second session resumes");
    assert!(
        !first["nativeThread"].is_null(),
        "the first session has a native thread"
    );
    assert_eq!(
        second["nativeThread"], first["nativeThread"],
        "on the first session's native thread"
    );
    assert_eq!(
        list(&first["turns"]).len(),
        1,
        "one turn in the first session"
    );
    assert_eq!(
        list(&second["turns"]).len(),
        1,
        "one turn in the second session"
    );
    assert_completed_with_text(&first["turns"][0], "noted");
    assert_completed_with_text(&second["turns"][0], "plum");
}

fn wake(view: &Value) {
    let session = only_session(view);
    let turns = list(&session["turns"]);
    assert_eq!(turns.len(), 2, "the person's turn, then the agent's own");
    let (root, woken) = (&turns[0], &turns[1]);
    assert_completed_with_text(root, "ROOT_DONE");
    assert_eq!(
        approved_tool(root)["status"],
        "completed",
        "the background command completed"
    );
    assert_eq!(
        woken["from"], "agent",
        "the second turn is the agent's wake turn"
    );
    assert_completed_with_text(woken, "tock");
}
