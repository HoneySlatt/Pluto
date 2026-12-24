//! "Tool calls in chat": what leaves the threads on screen, and what stays where it is.

use super::side_by_side::{both, command_waits_in};
use super::*;
use crate::ui::settings::RowAction;

/// A message of five paragraphs, each of which says whose it is.
fn message(id: &str, kind: &str, run: &str, ordinal: u64) -> Value {
    let text: String = (0..5).map(|n| format!("Says {id}, {n}\n\n")).collect();
    json!({"id": id, "type": kind, "messageId": id, "runId": run, "ordinal": ordinal,
        "status": "completed", "startedAt": AT, "completedAt": AT, "updatedAt": AT,
        "inputIntent": "turn_start", "text": text})
}

/// `turns` finished turns of `thread`, each with a step, two calls that ended well, one that failed
/// and an answer, all unfolded.
fn worked(desk: &mut Desk, thread: &str, turns: usize) {
    let mut items = Vec::new();
    for n in 0..turns {
        let run = format!("{thread}-r{n}");
        let call = |name: &str, status: &str| {
            json!({"id": format!("{thread}-{name}{n}"), "type": "command_execution", "runId": run,
                "ordinal": 3, "status": status, "startedAt": AT, "completedAt": AT,
                "updatedAt": AT, "input": format!("make {thread}-{name}{n}")})
        };
        items.push(message(
            &format!("{thread}-ask{n}"),
            "user_message",
            &run,
            1,
        ));
        items.push(call("before", "completed"));
        items.push(message(
            &format!("{thread}-step{n}"),
            "assistant_message",
            &run,
            2,
        ));
        items.push(call("fails", "failed"));
        items.push(message(
            &format!("{thread}-last{n}"),
            "assistant_message",
            &run,
            4,
        ));
        let expansion = |app: &mut App| app.expansion.turns.insert(run.clone());
        if thread == "a" {
            expansion(desk.app());
        } else {
            desk.app().in_panel_pane(expansion);
        }
    }
    let visible: Vec<Value> = items
        .into_iter()
        .enumerate()
        .map(|(position, mut item)| {
            item["threadId"] = json!(thread);
            json!({"position": position, "visibility": "local", "sourceThreadId": thread,
                "sourceItemId": item["id"], "item": item})
        })
        .collect();
    super::side_by_side::content(desk, thread, json!({"visibleTurnItems": visible}));
    desk.steps(5);
}

fn choose(desk: &mut Desk, choice: &str) {
    let action = RowAction::Select(choice.into());
    desk.app().apply_general("tool-call-visibility", action);
    desk.steps(3);
}

/// Where each text that starts with `wanted` is on screen.
fn places(desk: &Desk, wanted: &str) -> Vec<egui::Rect> {
    let shapes = desk.harness.output().shapes.iter();
    let found = shapes.filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text().starts_with(wanted) => {
            let place = text.galley.rect.translate(text.pos.to_vec2());
            shape.clip_rect.intersects(place).then_some(place)
        }
        _ => None,
    });
    found.collect()
}

fn wheel(desk: &mut Desk, by: f32) {
    let middle = egui::pos2(700.0, 400.0);
    desk.harness.event(egui::Event::PointerMoved(middle));
    desk.harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, by),
        phase: egui::TouchPhase::Move,
        modifiers: NONE,
    });
    desk.steps(20);
}

#[test]
fn each_choice_hides_what_it_says() {
    let mut desk = Desk::new();
    worked(&mut desk, "a", 1);
    let shown = |desk: &Desk| {
        [
            "make a-before0",
            "make a-fails0",
            "Says a-step0",
            "Says a-last0",
        ]
        .map(|text| desk.shows(text))
    };
    assert_eq!(shown(&desk), [true; 4]);
    choose(&mut desk, "hideSuccessful");
    assert_eq!(shown(&desk), [false, true, true, true]);
    choose(&mut desk, "hideAll");
    assert_eq!(shown(&desk), [false, false, true, true]);
    choose(&mut desk, "zen");
    assert_eq!(shown(&desk), [false, false, false, true]);
    // A choice this version does not know hides nothing, and stays as it was.
    desk.app().client_settings["toolCallVisibility"] = json!("hideReads");
    desk.steps(3);
    assert_eq!(shown(&desk), [true; 4]);
    assert_eq!(desk.app().client_setting("toolCallVisibility"), "hideReads");
}

/// While the agent works, zen says what it is writing on one line, then "Thinking".
#[test]
fn zen_previews_the_answer_that_comes() {
    let mut desk = Desk::new();
    let mut row = row("a");
    row["status"] = json!("running");
    row["latestRunId"] = json!("r");
    row["activeRunId"] = json!("r");
    super::side_by_side::list(&mut desk, row);
    choose(&mut desk, "zen");
    let mut ask = message("ask", "user_message", "r", 1);
    ask["threadId"] = json!("a");
    desk.update("turn-item.updated", ask);
    assert!(desk.shows("Thinking"));
    let mut step = message("step", "assistant_message", "r", 2);
    step["threadId"] = json!("a");
    step["text"] = json!("I look at the **parser** first. Then the rest.");
    desk.update("turn-item.updated", step);
    assert!(
        desk.shows("I look at the parser first."),
        "{:?}",
        desk.texts()
    );
    assert!(!desk.shows("Then the rest") && !desk.shows("Thinking"));
}

#[test]
fn what_waits_for_the_reader_shows_in_every_thread() {
    let mut desk = both();
    for choice in ["hideSuccessful", "hideAll", "zen"] {
        choose(&mut desk, choice);
        for thread in ["a", "s"] {
            command_waits_in(&mut desk, thread);
            assert!(desk.shows(&format!("rm {thread}")), "{choice}");
        }
    }
}

/// The search shows the steps that it can find, in its own thread alone, while it is open.
#[test]
fn an_open_search_shows_the_steps_in_its_thread() {
    let mut desk = both();
    worked(&mut desk, "a", 1);
    worked(&mut desk, "s", 1);
    choose(&mut desk, "zen");
    assert!(!desk.shows("Says a-step0") && !desk.shows("Says s-step0"));
    assert!(desk.shows("Says a-last0") && desk.shows("Says s-last0"));
    desk.app().open_thread_find();
    desk.steps(3);
    assert!(desk.shows("Says a-step0") && !desk.shows("Says s-step0"));
    assert!(!desk.shows("make a-fails0"), "the calls stay hidden");
    desk.key(egui::Key::Escape, NONE);
    desk.steps(3);
    assert!(!desk.shows("Says a-step0"));
}

/// The first message in sight stays where it is as the calls above and around it leave and return.
#[test]
fn what_is_read_stays_in_place() {
    let mut desk = Desk::new();
    worked(&mut desk, "a", 12);
    // The view starts in the middle of a message: its row is the first in sight.
    let first = |desk: &Desk| -> (String, egui::Rect) {
        let texts = desk.texts().into_iter();
        let top = |(_, place): &(String, egui::Rect)| place.top();
        let said = texts.filter(|(text, place)| {
            text.starts_with("Says a-") && !places(desk, text).is_empty() && place.top() > 52.0
        });
        said.min_by(|a, b| top(a).total_cmp(&top(b)))
            .expect("a message is in sight")
    };
    wheel(&mut desk, 1500.0);
    while !first(&desk).0.contains(", 2") {
        wheel(&mut desk, 20.0);
    }
    let (read, place) = first(&desk);
    for choice in ["hideSuccessful", "hideAll", "showAll", "hideAll"] {
        choose(&mut desk, choice);
        desk.steps(5);
        let now = places(&desk, &read);
        assert_eq!(now.len(), 1, "{choice}: {read}");
        let moved = (now[0].top() - place.top()).abs();
        assert!(moved < 1.0, "{choice}: {read} moved by {moved}");
    }
}
