//! What a turn that ended leaves in sight beside its last answer: what the agent sent with a tool,
//! the answer that a sign-off followed, what the user answered, and what was refused or failed.

use super::opened_at_prompt::{item, showing};
use super::subagents_page::merge;
use super::*;

const SENT: &str = "The build is green, and here is the link.";
const FINDINGS: &str = "The parser drops the last line of a file that does not end with a line \
    break. It reads until the next break and gives up at the end of the file, so what stands after \
    the last one is lost. Every other line is read.";

/// The thread `a` once its turn ended: a prompt, `did`, and a short last answer.
fn after(did: Vec<Value>) -> Desk {
    let mut items = vec![item("a", "p", "user_message", 0, "What is wrong with it?")];
    items.extend(did);
    items.push(item("a", "bye", "assistant_message", 90, "All done."));
    let items = items
        .into_iter()
        .map(|one| merge(one, json!({"runId": "run"})));
    let mut desk = Desk::new();
    desk.open("a", showing("a", items.collect()));
    desk
}

fn command(ordinal: u64, input: &str, more: Value) -> Value {
    let one = item(
        "a",
        &format!("c{ordinal}"),
        "command_execution",
        ordinal,
        "",
    );
    merge(merge(one, json!({"input": input})), more)
}

fn sending(ordinal: u64, status: &str) -> Value {
    let call = json!({"toolName": "mcp__t3-code__send_to_user", "status": status,
        "input": {"message": SENT}, "output": {"sentMessage": SENT}});
    merge(item("a", "sent", "dynamic_tool", ordinal, ""), call)
}

/// How many times `wanted` is drawn, alone on its line.
fn times(desk: &Desk, wanted: &str) -> usize {
    let texts = desk.texts();
    texts.iter().filter(|(text, _)| text == wanted).count()
}

#[test]
fn a_folded_turn_leaves_what_it_said_in_sight() {
    let question = json!({"questions": [{"id": "q", "question": "Repair it too?"}],
        "questionAnswer": {"requestId": "x", "answers": {"q": "Yes, please"}}});
    let mut desk = after(vec![
        command(1, "cargo test", json!({})),
        item("a", "found", "assistant_message", 2, FINDINGS),
        merge(item("a", "asked", "user_input_request", 3, ""), question),
        command(4, "cargo fmt", json!({})),
        sending(5, "completed"),
        command(6, "cargo clippy", json!({})),
    ]);
    desk.picture("said-in-a-turn");
    for text in [FINDINGS, "Repair it too?", "Yes, please", SENT, "All done."] {
        assert_eq!(times(&desk, text), 1, "{text}: {:?}", desk.texts());
    }
    for hidden in ["cargo", "Ran", "send_to_user"] {
        assert!(!desk.shows(hidden), "{hidden}: {:?}", desk.texts());
    }
    assert!(desk.shows("Worked"), "{:?}", desk.texts());
}

/// Opened, each question stands over its own answer: the server keeps them by the questions' ids.
#[test]
fn an_opened_question_shows_its_own_answer() {
    let asked = json!({"questions": [{"id": "z", "question": "Which color?"},
            {"id": "m", "question": "Any note?"}, {"id": "a", "question": "How many?"}],
        "questionAnswer": {"requestId": "x", "answers": {"a": "Three", "m": "", "z": "Blue"}}});
    let question = merge(item("a", "asked", "user_input_request", 3, ""), asked);
    let mut desk = after(vec![command(1, "ls", json!({})), question]);
    let asked = "Which color? · Any note? · How many?";
    assert_eq!(times(&desk, "Blue · Three"), 1, "{:?}", desk.texts());
    let texts = desk.texts();
    let row = texts.iter().find(|(text, _)| text == asked);
    let row = row.expect("the questions").1;
    desk.click_at(row.center());
    let opened = "Which color?\n→ Blue\nAny note?\nHow many?\n→ Three";
    assert_eq!(times(&desk, opened), 1, "{:?}", desk.texts());
}

/// What the agent sent is copied as an answer is: whole, from the button under it.
#[test]
fn what_an_agent_sent_is_copied_as_its_words() {
    let mut desk = after(vec![sending(1, "completed"), command(2, "ls", json!({}))]);
    assert_eq!(times(&desk, SENT), 1, "{:?}", desk.texts());
    let texts = desk.texts();
    let sent = texts.iter().find(|(text, _)| text == SENT);
    let sent = sent.expect("counted above").1;
    let button = egui::pos2(sent.left() + 12.0, sent.bottom() + 20.0);
    desk.harness.event(egui::Event::PointerMoved(button));
    desk.steps(1);
    let mut copied = Vec::new();
    for pressed in [true, false] {
        desk.harness.event(egui::Event::PointerButton {
            pos: button,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: NONE,
        });
        desk.steps(1);
        let commands = &desk.harness.output().platform_output.commands;
        copied.extend(commands.iter().filter_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        }));
    }
    assert_eq!(copied, [SENT]);
}

/// The turn said something: its empty end is not "(empty response)".
#[test]
fn a_turn_that_only_sent_a_text_has_no_empty_answer() {
    let mut items = vec![item("a", "p", "user_message", 0, "What is wrong with it?")];
    items.push(sending(5, "completed"));
    items.push(item("a", "bye", "assistant_message", 90, ""));
    let items = items
        .into_iter()
        .map(|one| merge(one, json!({"runId": "run"})));
    let mut desk = Desk::new();
    desk.open("a", showing("a", items.collect()));
    assert_eq!(times(&desk, SENT), 1, "{:?}", desk.texts());
    assert_eq!(times(&desk, "(empty response)"), 0, "{:?}", desk.texts());
}

/// A call that did not reach the user stays a call, and says so.
#[test]
fn what_was_not_sent_reads_as_a_failed_call() {
    let desk = after(vec![sending(1, "failed")]);
    assert_eq!(times(&desk, SENT), 0, "{:?}", desk.texts());
}

#[test]
fn what_was_refused_is_named_so_in_an_open_turn() {
    let refused = json!({"status": "cancelled", "toolNonExecutionKind": "declined"});
    let told = json!({"description": "Read the manual"});
    let mut desk = after(vec![
        command(1, "rm -rf target", refused.clone()),
        item("a", "then", "assistant_message", 2, "I leave it there."),
        command(3, "man ls", told),
        item("a", "last", "assistant_message", 4, "I read it."),
        merge(sending(5, "cancelled"), refused),
    ]);
    desk.click_worked();
    desk.picture("refused-in-a-turn");
    for text in [
        "Declined · rm -rf target",
        "Read the manual",
        "Declined to send a message",
    ] {
        assert_eq!(times(&desk, text), 1, "{text}: {:?}", desk.texts());
    }
}

impl Desk {
    /// Opens the turn that is folded.
    fn click_worked(&mut self) {
        let texts = self.texts();
        let folded = texts.iter().find(|(text, _)| text.starts_with("Worked"));
        let (_, rect) = folded.unwrap_or_else(|| panic!("no fold: {texts:?}"));
        self.click_at(rect.center());
    }
}
