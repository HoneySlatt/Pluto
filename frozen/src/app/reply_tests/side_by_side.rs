//! The main thread and one of its subagents, both on screen: what is pressed, typed, asked or
//! answered in one never reaches the other, whichever is the active one.

use std::sync::Arc;

use super::*;
use crate::app::PanelTab;

/// Where the panel's own thread starts, under its tabs and its header.
const PANE: egui::Pos2 = egui::pos2(1000.0, 120.0);
const MAIN: egui::Pos2 = egui::pos2(500.0, 120.0);

/// The row of `id`, a subagent of `parent`.
pub(super) fn child(id: &str, parent: &str) -> Value {
    let mut child = row(id);
    child["title"] = json!(format!("Subagent: Helper {id}"));
    child["lineage"] = json!({"parentThreadId": parent, "relationshipToParent": "subagent",
        "rootThreadId": parent});
    child
}

pub(super) fn list(desk: &mut Desk, thread: Value) {
    desk.sequence += 1;
    let sequence = desk.sequence;
    desk.receive(Event::Data(
        Route::Shell,
        json!({"kind": "thread.updated", "sequence": sequence, "location": "active",
            "thread": thread}),
    ));
}

pub(super) fn unlist(desk: &mut Desk, id: &str) {
    desk.sequence += 1;
    let sequence = desk.sequence;
    desk.receive(Event::Data(
        Route::Shell,
        json!({"kind": "thread.removed", "sequence": sequence, "threadId": id}),
    ));
}

/// The content of the panel's thread arrives.
pub(super) fn content(desk: &mut Desk, id: &str, fields: Value) {
    let mut projection = json!({"thread": {"id": id}});
    for (key, value) in fields.as_object().expect("fields") {
        projection[key] = value.clone();
    }
    desk.receive(Event::Data(
        Route::Thread(id.into()),
        json!({"kind": "snapshot", "snapshotSequence": 1, "projection": projection}),
    ));
}

/// The thread `a`, and its subagent `s` in a tab beside it.
pub(super) fn both() -> Desk {
    beside(child("s", "a"))
}

/// The thread `a`, and the thread `s` of this row in a tab beside it.
pub(super) fn beside(thread: Value) -> Desk {
    let mut desk = Desk::new();
    list(&mut desk, thread);
    desk.sent();
    desk.app().open_related_thread("s", None);
    desk.steps(3);
    assert_eq!(desk.subscriptions(), ["follow s"]);
    content(&mut desk, "s", json!({}));
    desk
}

/// An agent asks `asked` in `thread`; the request is named after it.
pub(super) fn ask_in(desk: &mut Desk, thread: &str, asked: &Value) {
    let request = format!("r-{thread}");
    let item = json!({"id": "i", "threadId": thread, "type": "user_input_request", "ordinal": 1,
        "status": "waiting", "startedAt": AT, "updatedAt": AT, "requestId": request,
        "questions": [asked]});
    desk.update_of(thread, "turn-item.updated", item);
    let mut state = question("pending");
    state["id"] = json!(request);
    desk.update_of(thread, "runtime-request.updated", state);
}

pub(super) fn command_waits_in(desk: &mut Desk, thread: &str) {
    let request = format!("c-{thread}");
    let item = json!({"id": "c", "threadId": thread, "type": "approval_request", "ordinal": 2,
        "status": "waiting", "startedAt": AT, "updatedAt": AT, "requestId": request,
        "requestKind": "command", "prompt": format!("rm {thread}")});
    desk.update_of(thread, "turn-item.updated", item);
    desk.update_of(
        thread,
        "runtime-request.updated",
        json!({"id": request, "kind": "command", "status": "pending", "createdAt": AT,
            "responseCapability": {"type": "live"}}),
    );
}

fn panel_shows(desk: &mut Desk) -> Option<String> {
    desk.app().panel_thread()
}

/// The threads that the commands since the last call are for.
fn answered(desk: &mut Desk) -> Vec<(String, Value)> {
    let commands = desk.commands_of("runtime-request.respond").into_iter();
    commands
        .map(|command| {
            let thread = command["threadId"].as_str().expect("a thread").to_owned();
            (thread, command["requestId"].clone())
        })
        .collect()
}

/// Its tab is followed, and only while it is shown.
#[test]
fn a_thread_is_followed_only_while_its_tab_is_shown() {
    let mut desk = both();
    assert_eq!(desk.app().selected.as_deref(), Some("a"));
    assert!(desk.shows("Helper s"));
    let close = egui::pos2(1440.0 - 6.0 - 12.0, 52.0 + 18.0);
    desk.app().open_subagents();
    desk.steps(3);
    assert_eq!(desk.subscriptions(), ["unfollow s"]);
    desk.app().open_related_thread("s", None);
    desk.steps(3);
    assert_eq!(desk.subscriptions(), ["follow s"]);

    // A page that takes the place of the thread hides its panel too.
    desk.app().page = Some(crate::app::Page::Usage);
    desk.steps(3);
    assert_eq!(desk.subscriptions(), ["unfollow s"]);
    desk.app().page = None;
    desk.steps(3);
    assert_eq!(desk.subscriptions(), ["follow s"]);

    desk.select("b");
    assert_eq!(desk.subscriptions(), ["select b", "unfollow s"]);
    desk.select("a");
    assert_eq!(desk.subscriptions(), ["select a", "follow s"]);
    assert_eq!(panel_shows(&mut desk).as_deref(), Some("s"));

    // Closed, the tab before it shows; the last one closes the panel.
    desk.click_at(close);
    assert_eq!(desk.subscriptions(), ["unfollow s"], "{:?}", desk.texts());
    assert!(desk.app().panel_open());
    let mut desk = both();
    desk.click_at(close);
    assert!(!desk.app().panel_open());
}

/// The digit answers the question of the active thread, the last pressed.
#[test]
fn a_digit_answers_the_active_thread() {
    let mut desk = both();
    ask_in(&mut desk, "a", &choice());
    ask_in(&mut desk, "s", &choice());
    let mut places = Vec::new();
    for at in [PANE, MAIN, PANE] {
        desk.click_at(at);
        desk.key(egui::Key::Num1, NONE);
        desk.wait_for_a_pick();
        places.extend(answered(&mut desk));
    }
    // The first answer is on its way: its question takes no other.
    let wanted = [("s", "r-s"), ("a", "r-a")];
    let wanted = wanted.map(|(thread, request)| (thread.to_owned(), json!(request)));
    assert_eq!(places, wanted);
}

/// What is typed with nothing focused is for the active thread's field, and Enter sends that one's
/// answer.
#[test]
fn an_answer_is_typed_and_sent_in_the_active_thread() {
    for (at, thread, other) in [(PANE, "s", "a"), (MAIN, "a", "s")] {
        let mut desk = both();
        ask_in(&mut desk, "a", &name());
        ask_in(&mut desk, "s", &name());
        desk.app().composer.clear();
        desk.click_at(at);
        for letter in ["p", "l", "u"] {
            desk.harness.event(egui::Event::Text(letter.into()));
            desk.steps(2);
        }
        let drafts = |desk: &mut Desk| {
            let app = desk.app();
            let of = |app: &App| {
                let question = crate::requests::derive(&app.current_detail().expect("content"));
                app.question_draft(&question.user_inputs[0].questions[0])
                    .custom
            };
            (of(app), app.in_panel_pane(|app| of(app)).expect("a pane"))
        };
        let wanted = if thread == "a" {
            ("plu", "")
        } else {
            ("", "plu")
        };
        let (main, pane) = drafts(&mut desk);
        assert_eq!((main.as_str(), pane.as_str()), wanted);
        desk.key(egui::Key::Enter, NONE);
        let commands = desk.commands();
        assert_eq!(commands.len(), 1, "{commands:?}");
        assert_eq!(commands[0]["type"], "runtime-request.respond");
        assert_eq!(commands[0]["threadId"], thread);
        assert_eq!(commands[0]["requestId"], format!("r-{thread}"));
        assert_eq!(commands[0]["answers"], json!({"q": "plu"}));
        let app = desk.app();
        assert!(app.responding.contains(&format!("r-{thread}")));
        assert!(!app.responding.contains(&format!("r-{other}")));
    }
}

/// The main prompt has the keyboard; a press in the panel takes it, at once and not when the
/// button comes back up: what is typed meanwhile is not the main thread's, but the panel's.
#[test]
fn a_press_in_the_panel_takes_the_keyboard_from_the_main_prompt() {
    let mut desk = both();
    desk.click_composer();
    desk.harness.event(egui::Event::Text("x".into()));
    desk.steps(2);
    assert_eq!(desk.app().composer, "x");
    assert!(!desk.app().panel_thread_active());
    let press = |desk: &mut Desk, pressed| {
        desk.harness.event(egui::Event::PointerButton {
            pos: PANE,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: NONE,
        });
        desk.steps(2);
    };
    desk.harness.event(egui::Event::PointerMoved(PANE));
    press(&mut desk, true);
    desk.harness.event(egui::Event::Text("y".into()));
    desk.key(egui::Key::Enter, NONE);
    assert!(desk.app().panel_thread_active());
    press(&mut desk, false);
    desk.harness.event(egui::Event::Text("z".into()));
    desk.key(egui::Key::Enter, NONE);
    assert_eq!(desk.app().composer, "x");
    let messages = |desk: &mut Desk| -> Vec<(Value, Value)> {
        let sent = desk.commands();
        let each = sent.iter().map(|sent| {
            assert_eq!(sent["type"], "message.dispatch", "{sent}");
            (sent["threadId"].clone(), sent["text"].clone())
        });
        each.collect()
    };
    let to = |thread: &str, text: &str| (json!(thread), json!(text));
    assert_eq!(messages(&mut desk), [to("s", "y"), to("s", "z")]);
    // Back in the prompt, the message is the main thread's.
    desk.click_composer();
    desk.key(egui::Key::Enter, NONE);
    assert_eq!(messages(&mut desk), [to("a", "x")]);
}

/// Each thread has its approval: a click on one says nothing in the other.
#[test]
fn an_approval_is_given_in_its_own_thread() {
    let mut desk = both();
    command_waits_in(&mut desk, "a");
    command_waits_in(&mut desk, "s");
    let accept = |desk: &Desk| -> Vec<egui::Rect> {
        let mut found: Vec<egui::Rect> = desk
            .texts()
            .into_iter()
            .filter(|(text, _)| text == "Approve" || text == "Approve once")
            .map(|(_, rect)| rect)
            .collect();
        found.sort_by(|a, b| a.left().total_cmp(&b.left()));
        found
    };
    let buttons = accept(&desk);
    assert_eq!(buttons.len(), 2, "{:?}", desk.texts());
    desk.click_at(buttons[1].center());
    let given = answered(&mut desk);
    assert_eq!(given, [("s".to_owned(), json!("c-s"))]);
    desk.click_at(buttons[0].center());
    let given = answered(&mut desk);
    assert_eq!(given, [("a".to_owned(), json!("c-a"))]);
}

/// A refusal is told of the thread that was answered, whose question can be answered again.
#[test]
fn a_refused_answer_leaves_the_other_thread_alone() {
    let mut desk = both();
    ask_in(&mut desk, "s", &choice());
    desk.click_at(PANE);
    desk.type_digit(1);
    desk.wait_for_a_pick();
    let sent = desk.commands_of("runtime-request.respond");
    desk.answer(&sent[0], Some("Not now."));
    assert!(desk.shows("Not now."), "{:?}", desk.texts());
    assert!(desk.app().responding.is_empty());
    assert_eq!(desk.app().composer, "");
    desk.type_digit(2);
    desk.wait_for_a_pick();
    let sent = desk.commands_of("runtime-request.respond");
    assert_eq!(sent[0]["threadId"], "s");
}

/// Several lines, so that a page of the timeline is less than all of it.
pub(super) fn long(thread: &str) -> Value {
    let text: String = (0..200).map(|n| format!("{thread} line {n}\n\n")).collect();
    json!({"id": "m", "threadId": thread, "type": "assistant_message", "ordinal": 1,
        "status": "completed", "text": text, "startedAt": AT, "updatedAt": AT})
}

/// Both threads, each with more text than its view holds.
fn both_long() -> Desk {
    let mut desk = both();
    for thread in ["a", "s"] {
        desk.update_of(thread, "turn-item.updated", long(thread));
    }
    desk.steps(5);
    desk
}

/// Page Up moves the active thread's timeline and leaves the other where it is.
#[test]
fn the_paging_keys_move_the_active_thread() {
    let mut desk = both_long();
    let lines = |desk: &Desk, thread: &str| -> Vec<(String, i32)> {
        let of_it = desk.texts().into_iter();
        of_it
            .filter(|(text, _)| text.starts_with(&format!("{thread} line")))
            .map(|(text, rect)| (text, rect.top() as i32))
            .collect()
    };
    for (at, moved, still) in [(PANE, "s", "a"), (MAIN, "a", "s")] {
        desk.click_at(at);
        let before = (lines(&desk, moved), lines(&desk, still));
        assert!(!before.0.is_empty() && !before.1.is_empty());
        desk.key(egui::Key::PageUp, NONE);
        desk.steps(3);
        assert_ne!(lines(&desk, moved), before.0, "{moved} pages");
        assert_eq!(lines(&desk, still), before.1, "{still} stays");
    }
}

/// The search opens in the active thread, over its own rows; the two can be open, and an answer
/// goes to the one that asked.
#[test]
fn each_thread_has_its_own_search() {
    let mut desk = both_long();
    desk.app().state.config["keybindings"] =
        json!([{"command": "chat.find", "shortcut": {"key": "f", "modKey": true}}]);
    let search = |desk: &mut Desk| {
        let held = egui::Modifiers::CTRL | egui::Modifiers::COMMAND;
        desk.harness.key_press_modifiers(held, egui::Key::F);
        desk.steps(4);
    };
    desk.click_at(PANE);
    search(&mut desk);
    assert!(!desk.app().find.is_open());
    let open = desk.app().in_panel_pane(|app| app.find.is_open());
    assert_eq!(open, Some(true));
    desk.harness.event(egui::Event::Text("line".into()));
    desk.steps(3);
    // Past the time it waits for the rest of a word.
    std::thread::sleep(std::time::Duration::from_millis(250));
    desk.steps(5);
    let searches = |desk: &mut Desk| -> Vec<(String, Value)> {
        let sent = desk.sent().into_iter();
        sent.filter_map(|action| match action {
            Action::Stream { key, payload, .. } if key.starts_with("thread-find") => {
                Some((key, payload))
            }
            Action::Request { key, payload, .. } if key.starts_with("thread-find") => {
                Some((key, payload))
            }
            _ => None,
        })
        .collect()
    };
    let sent = searches(&mut desk);
    assert!(!sent.is_empty());
    assert!(sent.iter().all(|(_, payload)| payload["threadId"] == "s"));
    let (key, _) = sent.last().expect("a search").clone();
    let found = json!({"totalMatches": 7, "matches": [], "complete": true});
    desk.receive(Event::Data(Route::Rpc(key), found));
    let totals = (
        desk.app().find.total(),
        desk.app().in_panel_pane(|app| app.find.total()),
    );
    assert_eq!(totals, (0, Some(7)));

    // Escape closes the active one's.
    let open = |desk: &mut Desk| {
        let app = desk.app();
        let beside = app.in_panel_pane(|app| app.find.is_open());
        (app.find.is_open(), beside.expect("a pane"))
    };
    desk.click_at(MAIN);
    search(&mut desk);
    assert_eq!(open(&mut desk), (true, true));
    desk.key(egui::Key::Escape, NONE);
    assert_eq!(open(&mut desk), (false, true));
    search(&mut desk);
    desk.click_at(PANE);
    assert_eq!(open(&mut desk), (true, true));
    desk.key(egui::Key::Escape, NONE);
    assert_eq!(open(&mut desk), (true, false));
}

/// What is typed is for the active thread. One without a field, a subagent its provider runs or a
/// thread that waits for a yes or a no: it goes nowhere, and never into a message to the thread the
/// user has left.
#[test]
fn what_is_typed_for_a_thread_without_a_field_goes_nowhere() {
    let type_in = |desk: &mut Desk| {
        desk.harness.event(egui::Event::Text("x".into()));
        desk.steps(2);
        desk.harness.event(egui::Event::Paste("pasted".into()));
        desk.steps(2);
        desk.key(egui::Key::Enter, NONE);
    };
    let mut native = child("s", "a");
    native["creationSource"] = json!("provider");
    for (thread, waits) in [(native, false), (child("s", "a"), true)] {
        let mut desk = beside(thread);
        if waits {
            command_waits_in(&mut desk, "s");
        }
        desk.click_at(PANE);
        type_in(&mut desk);
        assert_eq!(desk.app().composer, "");
        assert_eq!(desk.commands(), [] as [Value; 0]);
        let focused = desk.harness.ctx.memory(|m| m.focused());
        assert_eq!(focused, None);
        assert!(desk.app().panel_thread_active());
        // The user comes back to the main thread: what is typed is for it again.
        desk.click_at(MAIN);
        desk.harness.event(egui::Event::Text("y".into()));
        desk.steps(2);
        assert_eq!(desk.app().composer, "y");
    }
}

/// The main thread asks while the panel's is the active one: its new field does not take the
/// keyboard, and what is typed is not its answer but the panel's message.
#[test]
fn a_question_of_the_main_thread_leaves_the_keyboard_alone() {
    let mut desk = both();
    desk.click_at(PANE);
    ask_in(&mut desk, "a", &name());
    desk.steps(5);
    assert!(desk.app().panel_thread_active());
    desk.harness.event(egui::Event::Text("x".into()));
    desk.steps(2);
    desk.key(egui::Key::Enter, NONE);
    let app = desk.app();
    let asked = crate::requests::derive(&app.current_detail().expect("content"));
    let draft = app.question_draft(&asked.user_inputs[0].questions[0]);
    assert_eq!(draft.custom, "");
    assert_eq!(app.composer, "");
    let sent = desk.commands();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["type"], "message.dispatch");
    assert_eq!(
        (&sent[0]["threadId"], &sent[0]["text"]),
        (&json!("s"), &json!("x"))
    );
}

/// A side chat has the turns of its source, by the same ids: opened in one, a turn stays closed in
/// the other.
#[test]
fn a_turn_opens_in_its_own_thread() {
    let mut desk = both();
    for thread in ["a", "s"] {
        let run = json!({"id": "r", "threadId": thread, "ordinal": 1, "status": "completed",
            "requestedAt": AT, "startedAt": AT, "completedAt": AT});
        let item = |id: &str, kind: &str, ordinal: u64, fields: Value| {
            let item = json!({"id": id, "threadId": thread, "runId": "r", "type": kind,
                "ordinal": ordinal, "status": "completed", "startedAt": AT, "updatedAt": AT,
                "completedAt": AT});
            super::subagents_page::merge(item, fields)
        };
        let looked = json!({"text": format!("{thread} looked"), "messageId": "m1"});
        let ended = json!({"text": format!("{thread} ended"), "messageId": "m2"});
        desk.update_of(thread, "run.created", run);
        for item in [
            item(
                "u",
                "user_message",
                1,
                json!({"text": "Go", "messageId": "m0"}),
            ),
            item("i1", "assistant_message", 2, looked),
            item("i2", "assistant_message", 3, ended),
        ] {
            desk.update_of(thread, "turn-item.updated", item);
        }
    }
    let folds = |desk: &Desk| -> Vec<egui::Rect> {
        let mut folds: Vec<egui::Rect> = desk
            .texts()
            .into_iter()
            .filter(|(text, _)| text.starts_with("Worked"))
            .map(|(_, rect)| rect)
            .collect();
        folds.sort_by(|a, b| a.left().total_cmp(&b.left()));
        folds
    };
    let open = |desk: &Desk| (desk.shows("a looked"), desk.shows("s looked"));
    assert_eq!(folds(&desk).len(), 2, "{:?}", desk.texts());
    assert_eq!(open(&desk), (false, false));
    let beside = folds(&desk)[1].center();
    desk.click_at(beside);
    desk.steps(3);
    assert_eq!(open(&desk), (false, true));
    let main = folds(&desk)[0].center();
    desk.click_at(main);
    desk.steps(3);
    assert_eq!(open(&desk), (true, true));
    desk.click_at(beside);
    desk.steps(3);
    assert_eq!(open(&desk), (true, false));
}

/// In a narrow window the panel covers the main thread: what is pressed or turned there does nothing
/// to what lies under it, even where a row reads the pointer itself.
#[test]
fn nothing_goes_through_the_panel() {
    let mut desk = both_long();
    let details = json!({"id": "d", "threadId": "a", "type": "assistant_message", "ordinal": 2,
        "messageId": "d",
        "status": "completed", "startedAt": AT, "updatedAt": AT,
        "text": "<details><summary>More</summary>\n\nhidden words\n\n</details>"});
    desk.update("turn-item.updated", details);
    let mut asked = choice();
    asked["header"] = json!("Main asks");
    ask_in(&mut desk, "a", &asked);
    desk.harness.set_size(egui::vec2(640.0, 900.0));
    desk.steps(5);
    let edge = 640.0 - desk.app().panel_width;
    assert!(edge > 60.0, "the panel covers a part only");
    let line = |desk: &Desk, label: &str| {
        let texts = desk.texts();
        let found = texts.iter().find(|(text, _)| text == label);
        let Some((_, rect)) = found else {
            panic!("{label:?} is not drawn: {texts:?}");
        };
        rect.center().y
    };
    let rows = [line(&desk, "Main asks"), line(&desk, "More")];
    let main_at = desk.app().timeline_view.offset;
    for y in rows {
        let mut x = edge + 4.0;
        while x < 636.0 {
            desk.click_at(egui::pos2(x, y));
            x += 8.0;
        }
    }
    let folded = desk.app().question_collapsed.clone();
    assert_eq!((folded, desk.shows("hidden words")), (None, false));
    desk.harness
        .event(egui::Event::PointerMoved(egui::pos2(edge + 100.0, 300.0)));
    desk.steps(1);
    desk.harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 200.0),
        phase: egui::TouchPhase::Move,
        modifiers: NONE,
    });
    let beside = |desk: &mut Desk| desk.app().in_panel_pane(|app| app.timeline_view.offset);
    let panel_at = beside(&mut desk);
    desk.steps(5);
    assert_eq!(desk.app().timeline_view.offset, main_at);
    assert!(beside(&mut desk) < panel_at);
}

/// What one receives changes neither the other's content nor what its rows are made from.
#[test]
fn an_event_of_one_thread_changes_nothing_of_the_other() {
    let mut desk = both();
    let seen = |desk: &mut Desk| {
        let of = |app: &mut App| (app.rows_revision(), format!("{:?}", app.current_detail()));
        let app = desk.app();
        (of(app), app.in_panel_pane(of).expect("a pane"))
    };
    let item = |thread: &str, text: &str| {
        json!({"id": "m", "threadId": thread, "type": "assistant_message", "ordinal": 1,
            "status": "completed", "text": text, "startedAt": AT, "updatedAt": AT})
    };
    let (main, pane) = seen(&mut desk);
    desk.update_of("s", "turn-item.updated", item("s", "from the subagent"));
    let (main_after, pane_after) = seen(&mut desk);
    assert_eq!(main_after, main);
    assert_ne!(pane_after, pane);
    desk.update_of("a", "turn-item.updated", item("a", "from the main one"));
    let (main_last, pane_last) = seen(&mut desk);
    assert_ne!(main_last, main_after);
    assert_eq!(pane_last, pane_after);
    assert!(desk.shows("from the subagent") && desk.shows("from the main one"));
}

/// Deleted or archived elsewhere, the main thread leaves with its panel.
#[test]
fn the_main_thread_leaves_with_its_panel() {
    let mut desk = both();
    unlist(&mut desk, "a");
    let sent = desk.subscriptions();
    assert!(sent.contains(&"unfollow s".to_owned()), "{sent:?}");
    assert_eq!(desk.app().selected, None);
    assert_eq!(panel_shows(&mut desk), None);
    let lone = desk.app().in_panel_pane(|_| ());
    assert_eq!(lone, None);
    // Typed now, it is the draft's.
    desk.click_composer();
    desk.harness.event(egui::Event::Text("x".into()));
    desk.steps(2);
    assert_eq!(desk.app().composer, "x");
}

/// The panel's thread deleted: its tab says so and asks for it no more; the main one stays.
#[test]
fn a_thread_that_is_gone_says_so_in_its_tab() {
    let mut desk = both();
    desk.app().composer = "a prompt".into();
    unlist(&mut desk, "s");
    desk.steps(5);
    assert_eq!(desk.subscriptions(), ["unfollow s"]);
    assert!(desk.shows("This thread is no longer available."));
    let app = desk.app();
    assert_eq!(app.selected.as_deref(), Some("a"));
    assert_eq!(app.composer, "a prompt");
    assert!(!app.in_panel());
    // The server lists it again: it is live again.
    list(&mut desk, child("s", "a"));
    assert_eq!(desk.subscriptions(), ["follow s"]);

    // Saved in a tab, and gone since: the server refuses it.
    let mut desk = Desk::new();
    let panel = desk.app().panel_mut().expect("a panel");
    panel.tabs.push(PanelTab::Thread { id: "old".into() });
    panel.open = true;
    desk.steps(3);
    assert_eq!(desk.subscriptions(), ["follow old"]);
    assert!(!desk.shows("This thread is no longer available."));
    let refused = Event::Failed(Route::Thread("old".into()), "Not found.".into());
    desk.receive(refused);
    assert!(desk.shows("This thread is no longer available."));
}

/// The drawing of the panel's thread returns early here: no content, no row in the list.
#[test]
fn the_main_thread_is_back_whatever_the_panel_drew() {
    let mut desk = both();
    desk.app().open_thread_find();
    desk.steps(2);
    let kept = |desk: &mut Desk| {
        let app = desk.app();
        assert!(!app.in_panel());
        assert_eq!(app.selected.as_deref(), Some("a"));
        assert!(app.find.is_open());
    };
    kept(&mut desk);
    // The panel is the main thread's, for what is in it too.
    let open = desk.app().in_panel_pane(|app| app.panel_open());
    assert_eq!(open, Some(true));
    unlist(&mut desk, "s");
    kept(&mut desk);
    // What the panel's thread asks of the main view is done once that one is back.
    let selected = desk.app().in_panel_pane(|app| {
        app.select_thread(Some("b".into()));
        app.selected.clone()
    });
    assert_eq!(selected, Some(Some("s".into())));
    assert_eq!(desk.app().selected.as_deref(), Some("b"));
}

/// The connection drops, and the server is there again at once.
pub(super) fn drop_and_come_back(desk: &mut Desk) {
    desk.receive(Event::Disconnected("gone".into()));
    let (connection, actions, events) = Connection::fake(crate::repaint(&desk.harness.ctx));
    desk.app().connection = Some(connection);
    (desk.actions, desk.events) = (actions, events);
    desk.receive(Event::Data(
        Route::Config,
        json!({"type": "snapshot", "config": {"settings": {}}}),
    ));
}

/// The connection drops: both come back, each subscribed once, and nothing crossed.
#[test]
fn both_threads_come_back_with_the_connection() {
    let mut desk = both();
    ask_in(&mut desk, "s", &choice());
    drop_and_come_back(&mut desk);
    let mut sent = desk.subscriptions();
    sent.sort();
    assert_eq!(sent, ["follow s", "select a"]);
    content(&mut desk, "s", json!({}));
    assert!(!desk.shows("Which tests?"), "answered meanwhile");
    assert_eq!(panel_shows(&mut desk).as_deref(), Some("s"));
}

/// Another server knows none of these threads: nothing of them is asked of it.
#[test]
fn another_server_is_asked_nothing_of_the_panels_thread() {
    let mut desk = both();
    desk.app().forget_server();
    // At once: the next server's first answers can come before the next frame.
    assert_eq!(desk.app().in_panel_pane(|_| ()), None);
    desk.connect();
    desk.load();
    desk.open("b", json!({}));
    desk.steps(3);
    let sent = desk.subscriptions();
    assert_eq!(sent, ["select b"]);
    assert_eq!(desk.app().in_panel_pane(|_| ()), None);
}

/// The thread on the main view has no tab beside itself, however it is asked.
#[test]
fn a_thread_is_never_beside_itself() {
    let mut desk = both();
    let intent = Some(crate::ui::thread_pane::OpenIntent::Primary);
    desk.app().open_related_thread("a", intent);
    desk.app()
        .in_panel_pane(|app| app.open_related_thread("a", intent));
    desk.steps(3);
    let app = desk.app();
    assert_eq!(app.selected.as_deref(), Some("a"));
    assert_eq!(app.panel().tabs.len(), 1);
    // Moved to the main view, it leaves the panel it was in.
    desk.app()
        .in_panel_pane(|app| app.move_to_main_view("s".into()));
    desk.steps(3);
    assert_eq!(desk.app().selected.as_deref(), Some("s"));
    assert!(!desk.app().panel_open());
    assert_eq!(desk.app().panels["a"].tabs.len(), 0);
    assert_eq!(desk.subscriptions(), ["select s", "unfollow s"]);
}

/// Laying out a growing answer is what a frame costs: when both grow in the same one, a thread shows
/// its new text at once and the other on the very next frame, each first in turn. One that grows
/// alone never waits, and once both are shown nothing asks for another frame.
#[test]
fn two_answers_that_grow_together_take_turns() {
    let mut desk = both();
    let grow = |desk: &mut Desk, thread: &str, to: usize| {
        desk.sequence += 1;
        let item = json!({"id": "m", "threadId": thread, "type": "assistant_message",
            "messageId": "m", "ordinal": 1, "status": "completed", "startedAt": AT,
            "updatedAt": AT, "text": format!("{thread} said {to}{}", " word".repeat(to))});
        let event = json!({"kind": "event", "sequence": desk.sequence,
            "event": {"type": "turn-item.updated", "threadId": thread, "occurredAt": AT,
                "payload": item}});
        let event = Event::Data(Route::Thread(thread.into()), event);
        desk.events.send(event).expect("the client listens");
    };
    let said = |desk: &Desk, thread: &str| -> usize {
        let start = format!("{thread} said ");
        let texts = desk.texts();
        let number = texts.iter().find_map(|(text, _)| text.strip_prefix(&start));
        let number = number.expect("on screen").split(' ').next();
        number.and_then(|n| n.parse().ok()).expect("a number")
    };
    // How many answers had their text laid out for this frame: their galleys were not in the last
    // one, which `kept` holds so that no address serves twice.
    let mut kept = Vec::new();
    let mut laid_out = |desk: &Desk| -> usize {
        let shapes = desk.harness.output().shapes.iter();
        let texts = shapes.filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.clone()),
            _ => None,
        });
        let answers = texts.filter(|galley| galley.text().contains(" said "));
        let last = std::mem::replace(&mut kept, answers.collect());
        let new = |now: &&Arc<egui::Galley>| !last.iter().any(|then| Arc::ptr_eq(then, now));
        kept.iter().filter(new).count()
    };
    let at_rest = |desk: &Desk| {
        let output = &desk.harness.output().viewport_output;
        !output[&egui::ViewportId::ROOT].repaint_delay.is_zero()
    };
    for thread in ["a", "s"] {
        grow(&mut desk, thread, 0);
    }
    desk.steps(5);
    for alone in ["a", "s"] {
        for to in 1..=3 {
            grow(&mut desk, alone, to);
            desk.steps(1);
            assert_eq!(said(&desk, alone), to);
        }
        desk.steps(2);
    }
    laid_out(&desk);
    desk.steps(1);
    assert_eq!(laid_out(&desk), 0, "nothing came");
    let mut first = Vec::new();
    for to in 4..=20 {
        if to == 12 {
            // A frame laid out twice, as when a dialog finds its height, gives one turn all the same.
            let twice = |ui: &mut egui::Ui| {
                if ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("the test asks for it");
                }
            };
            desk.harness.ctx.on_end_pass("twice", Arc::new(twice));
        }
        for thread in ["a", "s"] {
            grow(&mut desk, thread, to);
        }
        desk.steps(1);
        assert_eq!(laid_out(&desk), 1, "both grew to {to}");
        match (said(&desk, "a"), said(&desk, "s")) {
            (a, s) if (a, s) == (to, to - 1) => first.push("a"),
            (a, s) if (a, s) == (to - 1, to) => first.push("s"),
            shown => panic!("{shown:?} on screen when {to} came"),
        }
        assert!(!at_rest(&desk));
    }
    assert!(first.windows(2).all(|pair| pair[0] != pair[1]), "{first:?}");
    desk.steps(1);
    assert_eq!((said(&desk, "a"), said(&desk, "s")), (20, 20));
    assert_eq!(laid_out(&desk), 1);
    desk.steps(3);
    assert!(at_rest(&desk));

    // What the user opens does not wait for the other thread.
    grow(&mut desk, "a", 21);
    grow(&mut desk, "s", 21);
    let expansion = |app: &mut App| app.expansion.turns.insert("r".into());
    desk.app().in_panel_pane(expansion);
    desk.steps(1);
    assert_eq!((said(&desk, "a"), said(&desk, "s")), (21, 21));
}
