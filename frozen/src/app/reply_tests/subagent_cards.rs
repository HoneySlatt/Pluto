//! The card over a subagent's row, in the timeline and in the Subagents panel: with the pointer, with
//! the keyboard, and without a word to the server.

use egui_kittest::kittest::{NodeT, Queryable};

use super::opened_at_prompt::showing;
use super::side_by_side::{beside, child, content, list};
use super::subagents_page::{hover, many, merge, place, record};
use super::*;

/// The agents of these tests: two accounts of one agent, and a model with an effort.
fn configure(desk: &mut Desk) {
    let effort = json!({"optionDescriptors": [{"id": "effort", "type": "select", "role": "reasoning",
        "options": [{"id": "high", "label": "High"},
            {"id": "medium", "label": "Medium", "isDefault": true}]}]});
    let agent = |instance: &str, name: &str| {
        json!({"instanceId": instance, "driver": "claudeAgent", "displayName": name,
            "enabled": true, "status": "ready",
            "models": [{"slug": "opus", "name": "Opus", "capabilities": effort}]})
    };
    desk.app().state.config["providers"] = json!([
        {"instanceId": "codex", "driver": "codex", "displayName": "Codex", "enabled": true,
            "status": "ready", "models": [{"slug": "gpt", "name": "GPT"}]},
        agent("home", "Claude"), agent("work", "Claude at work")]);
}

/// The content of `thread`, whose timeline holds its subagent `id`.
fn launching(thread: &str, id: &str, agent: Value) -> Value {
    let item = json!({"id": format!("item-{id}"), "threadId": thread, "runId": "run",
        "type": "subagent", "ordinal": 1, "status": "completed", "subagentId": id,
        "childThreadId": agent["childThreadId"], "title": agent["title"], "driver": agent["driver"],
        "origin": agent["origin"], "startedAt": AT, "completedAt": AT, "updatedAt": AT});
    let mut content = showing(thread, vec![item]);
    content["subagents"] = json!([agent]);
    content
}

fn finished(id: &str, thread: &str) -> Value {
    let fields = json!({"threadId": thread, "title": "Look for it", "origin": "provider_native",
        "driver": "claudeAgent", "providerInstanceId": "work", "model": "opus",
        "modelSelection": {"instanceId": "work", "model": "opus",
            "options": [{"id": "effort", "value": "high"}, {"id": "fastMode", "value": true}]},
        "completedAt": "2026-12-24T10:01:05.000Z", "result": "**Two** findings\nand more"});
    record(id, "completed", fields)
}

/// The thread `a` with its subagent `x`, which works in a checkout of its own.
fn timeline() -> Desk {
    timeline_in(Desk::new())
}

fn timeline_in(mut desk: Desk) -> Desk {
    configure(&mut desk);
    let own = json!({"worktreePath": "/worktrees/parser", "branch": "fix-parser",
        "title": "Subagent: Look for the parser"});
    list(&mut desk, merge(child("x", "a"), own));
    desk.open("a", launching("a", "x", finished("x", "a")));
    unfold(&mut desk);
    desk.sent();
    desk
}

/// Shows the work of the turn that is over.
fn unfold(desk: &mut Desk) {
    desk.steps(3);
    let texts = desk.texts();
    let fold = texts
        .iter()
        .find(|(text, _)| text.starts_with("Worked for"));
    desk.click_at(fold.expect("a fold").1.center());
    desk.steps(3);
}

/// The texts of a card, which nothing else on screen says.
const SAID: [&str; 3] = ["Opus · Claude at work", "Completed", "fix-parser"];

/// All that is on screen in one text: figures of one width are drawn letter by letter.
fn run_on(desk: &Desk) -> String {
    desk.texts().into_iter().map(|(text, _)| text).collect()
}

fn assert_card(desk: &Desk, title: &str) {
    for wanted in SAID.iter().chain([&title]) {
        let shown = desk.texts().iter().any(|(text, _)| text == wanted);
        assert!(shown, "{wanted:?} in {:?}", desk.texts());
    }
    let all = run_on(desk);
    let end = |wanted: &str| all.rfind(wanted);
    // The effort chosen, and the time under it.
    assert!(
        end("High").is_some() && end("High") < end("1m 05s"),
        "{all}"
    );
}

#[test]
fn the_pointer_resting_on_a_row_shows_its_card() {
    let mut desk = timeline();
    let row = place(&desk, "Look for it").center();
    assert!(!desk.shows("Claude at work"));
    hover(&mut desk, row);
    // Its thread was renamed since; its time and what it said, on one line.
    assert_card(&desk, "Look for the parser");
    assert!(desk.shows("**Two** findings and more"));
    // It follows no thread and asks nothing for it.
    assert!(desk.sent().is_empty());
    hover(&mut desk, row + egui::vec2(0.0, 300.0));
    assert!(!desk.shows("Claude at work"));

    // A press closes it, also where the row's thread opens beside.
    hover(&mut desk, row);
    desk.click_at(row);
    desk.steps(3);
    assert_eq!(desk.app().panel_thread().as_deref(), Some("x"));
    assert!(!desk.shows("Claude at work"), "{:?}", desk.texts());
}

#[test]
fn a_card_waits_for_the_pointer_to_rest() {
    let mut desk = timeline_in(Desk::by_steps_of(0.05));
    let row = place(&desk, "Look for it").center();
    desk.harness.event(egui::Event::PointerMoved(row));
    desk.steps(3);
    assert!(!desk.shows("Claude at work"));
    desk.steps(3);
    assert!(desk.shows("Claude at work"));
}

/// Presses Tab until the keyboard is on the row that a screen reader names `name`.
fn tab_to(desk: &mut Desk, name: &str) {
    for _ in 0..150 {
        desk.key(egui::Key::Tab, NONE);
        let node = desk.harness.query_all_by(|node| node.is_focused()).next();
        // A row that opens nothing is a text: its name is its value.
        let on = node.map(|node| (node.accesskit_node().label(), node.accesskit_node().value()));
        if on.is_some_and(|(label, value)| label.or(value).is_some_and(|said| said == name)) {
            return;
        }
    }
    panic!("the keyboard does not reach {name:?}");
}

fn description(desk: &Desk, label: &str) -> Option<String> {
    let node = desk.harness.query_all_by_label(label).next()?;
    node.accesskit_node().description()
}

#[test]
fn the_keyboard_shows_a_card_and_a_screen_reader_says_it() {
    let mut desk = timeline();
    let row = "Open Look for it";
    assert_eq!(description(&desk, row), None);
    tab_to(&mut desk, row);
    desk.steps(1);
    assert_card(&desk, "Look for the parser");
    let said = description(&desk, row).expect("a description");
    let wanted = "Opus · Claude at work High, Completed 1m 05s, Branch fix-parser, \
        **Two** findings and more";
    assert_eq!(said, wanted);
    assert!(desk.sent().is_empty());
    desk.key(egui::Key::Tab, NONE);
    desk.steps(1);
    assert!(!desk.shows("Claude at work"));
}

/// In the panel the card is beside it, for the rows that open nothing too.
#[test]
fn the_panel_shows_the_cards_of_its_rows() {
    let mut desk = many();
    configure(&mut desk);
    desk.steps(2);
    let panel = 1440.0 - desk.app().panel_width;
    let row = place(&desk, "Helper native").center();
    assert!(!desk.shows("Reading src/parser.rs, "));
    hover(&mut desk, row);
    let texts = desk.texts();
    let of_card = |wanted: &str| {
        let mut texts = texts.iter();
        texts.any(|(text, rect)| text == wanted && rect.right() < panel && rect.left() > 700.0)
    };
    for wanted in ["Helper native", "GPT", "Running", "Reading src/parser.rs"] {
        assert!(of_card(wanted), "{wanted:?} left of {panel} in {texts:?}");
    }
    hover(&mut desk, egui::pos2(5.0, 895.0));
    // A subagent on another machine, and a step of a workflow, whose thread is not listed.
    for (label, wanted) in [
        ("Build for ARM, Done", "Completed"),
        ("Step 2, Running", "Not reported"),
    ] {
        tab_to(&mut desk, label);
        desk.steps(1);
        let texts = desk.texts();
        let card = texts
            .iter()
            .any(|(text, rect)| text == wanted && rect.right() < panel);
        assert!(card, "{wanted:?} of {label:?} in {texts:?}");
    }
    // One card at a time: the row under the pointer comes before the keyboard's.
    hover(&mut desk, row);
    assert!(desk.shows("Reading src/parser.rs") && !desk.shows("Not reported"));
    hover(&mut desk, egui::pos2(5.0, 895.0));
    assert!(desk.shows("Not reported"));
    assert!(desk.commands().is_empty());
}

/// Under a row of the thread beside, where it works is told from that thread, not the main one. An
/// effort that nobody chose is not told: what the model does then is not known here.
#[test]
fn a_card_beside_is_of_the_thread_beside() {
    let away = json!({"worktreePath": "/worktrees/side", "branch": "side"});
    let plain = json!({"instanceId": "work", "model": "opus"});
    let said = |effort: &str, place: &str| {
        format!("Opus · Claude at work{effort}, Completed 1m 05s{place}, **Two** findings and more")
    };
    let (mut unsaid, chosen) = (finished("x", "s"), finished("x", "s"));
    unsaid["modelSelection"] = plain;
    for (of_child, agent, wanted) in [
        (away.clone(), chosen, said(" High", "")),
        (json!({}), unsaid, said("", ", Workspace demo")),
    ] {
        let mut desk = beside(merge(child("s", "a"), away.clone()));
        configure(&mut desk);
        list(&mut desk, merge(child("x", "s"), of_child));
        content(&mut desk, "s", launching("s", "x", agent));
        unfold(&mut desk);
        let row = place(&desk, "Look for it").center();
        assert!(row.x > 1440.0 - desk.app().panel_width);
        hover(&mut desk, row);
        assert!(desk.shows("Opus · Claude at work"), "{:?}", desk.texts());
        assert_eq!(description(&desk, "Open Look for it"), Some(wanted));
    }
}

#[test]
fn a_card_is_whole_in_a_small_window() {
    for width in [360.0, 720.0] {
        let mut desk = timeline();
        desk.harness.set_size(egui::vec2(width, 640.0));
        desk.steps(4);
        let row = place(&desk, "Look for it").center();
        hover(&mut desk, row);
        let texts = desk.texts();
        let of_card = texts
            .iter()
            .filter(|(text, _)| SAID.contains(&text.as_str()) || text == "Look for the parser");
        let of_card: Vec<_> = of_card.collect();
        assert_eq!(of_card.len(), 4, "{texts:?}");
        for (text, rect) in of_card {
            assert!(rect.left() > 5.0 && rect.right() < width - 5.0, "{text}");
            assert!(rect.top() > 5.0 && rect.bottom() < 635.0, "{text}");
        }
    }
}
