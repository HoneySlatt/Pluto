//! `composer.sendAndNextThread`: the message goes, and the next thread of the sidebar opens.

use super::side_by_side::list;
use super::side_chats::two_composers::{both_run, of, press_in, two, write};
use super::work_locally::toasts;
use super::*;

const CTRL: egui::Modifiers = egui::Modifiers {
    ctrl: true,
    command: true,
    ..NONE
};
const CTRL_SHIFT: egui::Modifiers = egui::Modifiers {
    shift: true,
    ..CTRL
};

/// The two bindings of Enter as T3's server sends them (`shared/keybindings.ts`).
fn bind(desk: &mut Desk) {
    let name = |name: &str| json!({"type": "identifier", "name": name});
    let not = |name: &str| json!({"type": "not", "node": {"type": "identifier", "name": name}});
    let and = |left: Value, right: Value| json!({"type": "and", "left": left, "right": right});
    let key = |shift: bool| {
        json!({"key": "enter", "metaKey": false, "ctrlKey": false, "shiftKey": shift,
            "altKey": false, "modKey": true})
    };
    let at_rest = and(not("draftThreadRoute"), not("turnRunning"));
    desk.app().state.config["keybindings"] = json!([
        {"command": "thread.steerQueuedMessage", "shortcut": key(true),
            "whenAst": not("terminalFocus")},
        {"command": "composer.sendAlternate", "shortcut": key(false),
            "whenAst": and(name("composerFocus"), name("turnRunning"))},
        {"command": "composer.sendAndNextThread", "shortcut": key(false),
            "whenAst": and(name("composerFocus"), at_rest)},
    ]);
}

/// Four threads: `a`, `d`, then one put to sleep and one settled, their shelves open.
fn desk() -> Desk {
    let mut desk = Desk::new();
    bind(&mut desk);
    let threads = [("a", 9), ("b", 8), ("c", 7), ("d", 6)];
    for (id, hour) in threads {
        let mut thread = row(id);
        thread["createdAt"] = json!(format!("2026-12-24T0{hour}:00:00.000Z"));
        thread["updatedAt"] = thread["createdAt"].clone();
        match id {
            "b" => thread["snoozedUntil"] = json!("2126-12-24T00:00:00.000Z"),
            "c" => thread["settledOverride"] = json!("settled"),
            _ => {}
        }
        list(&mut desk, thread);
    }
    desk.app().snoozed_expanded = true;
    desk.app().settled_expanded = true;
    let order = desk.app().ordered_sidebar_threads();
    assert_eq!(order, ["a", "d", "b", "c"]);
    desk.sent();
    desk
}

/// Writes `text` in the open thread and presses Enter with `modifiers`; the messages that left, by
/// their thread, words and way of joining the turn.
fn press_enter(desk: &mut Desk, text: &str, modifiers: egui::Modifiers) -> Vec<[String; 3]> {
    desk.app().composer = text.into();
    desk.steps(2);
    desk.click_composer();
    desk.key(egui::Key::Enter, modifiers);
    messages(desk)
}

fn messages(desk: &mut Desk) -> Vec<[String; 3]> {
    let sent = desk.commands_of("message.dispatch").into_iter();
    let words = |sent: Value| {
        ["threadId", "text", "deliveryIntent"]
            .map(|key| sent[key].as_str().unwrap_or_default().to_owned())
    };
    sent.map(words).collect()
}

fn opened(desk: &mut Desk) -> Option<String> {
    desk.app().selected.clone()
}

/// It passes what sleeps and what is settled, and stops at the end of the list: a new thread of the
/// same project.
#[test]
fn the_next_thread_opens_once_the_message_left() {
    let mut desk = desk();
    let sent = press_enter(&mut desk, "for a", CTRL);
    assert_eq!(sent, [["a", "for a", "auto"].map(str::to_owned)]);
    assert_eq!(opened(&mut desk).as_deref(), Some("d"));
    assert_eq!(desk.app().composer, "");

    let sent = press_enter(&mut desk, "for d", CTRL);
    assert_eq!(sent, [["d", "for d", "auto"].map(str::to_owned)]);
    assert_eq!(opened(&mut desk), None);
    assert_eq!(desk.app().draft_project_id.as_deref(), Some("p"));

    // One can go back.
    desk.select("a");
    let sent = press_enter(&mut desk, "again", NONE);
    assert_eq!(sent.len(), 1);
    assert_eq!(opened(&mut desk).as_deref(), Some("a"), "Enter only sends");
}

/// A turn that starts brings its thread to the top: the next one is still what followed it.
#[test]
fn the_next_thread_is_the_one_that_followed_when_it_left() {
    let mut desk = desk();
    desk.select("d");
    let mut last = row("e");
    last["createdAt"] = json!("2026-12-24T05:00:00.000Z");
    list(&mut desk, last);
    press_enter(&mut desk, "for d", CTRL);
    assert_eq!(opened(&mut desk).as_deref(), Some("e"));
}

/// The refusal is seen from the thread opened since: it names the other one and leads to it, where
/// the words are.
#[test]
fn a_refusal_is_seen_from_the_next_thread() {
    let mut desk = desk();
    desk.app().composer = "for a".into();
    desk.steps(2);
    desk.click_composer();
    desk.key(egui::Key::Enter, CTRL);
    let sent = desk.commands_of("message.dispatch");
    assert_eq!(opened(&mut desk).as_deref(), Some("d"));
    write(&mut desk, "for d");
    desk.answer(&sent[0], Some("The thread is busy."));
    assert_eq!(toasts(&mut desk), ["Message not sent: The thread is busy."]);
    assert!(desk.shows("Your text is back in “Thread a”."));
    assert_eq!(desk.app().composer, "for d", "what is written since stays");
    desk.click("Open thread");
    desk.steps(3);
    assert_eq!(opened(&mut desk).as_deref(), Some("a"));
    assert_eq!(desk.app().composer, "for a");
}

/// During a turn the same key sends the other way, and one stays.
#[test]
fn a_turn_keeps_its_reader() {
    let mut desk = both_run();
    bind(&mut desk);
    press_in(&mut desk, "a");
    write(&mut desk, "to queue");
    // Held, as a hand holds it: the send reads the keys that are down.
    desk.harness.key_press_modifiers(CTRL, egui::Key::Enter);
    desk.steps(3);
    let sent = messages(&mut desk);
    assert_eq!(sent, [["a", "to queue", ""].map(str::to_owned)]);
    assert_eq!(opened(&mut desk).as_deref(), Some("a"));
}

/// The list is the main view's: the message of a side chat leaves both where they are.
#[test]
fn a_side_chats_message_only_goes() {
    let mut desk = two();
    bind(&mut desk);
    of(&mut desk, "a", |app| app.composer = "kept".into());
    press_in(&mut desk, "s");
    write(&mut desk, "for s");
    desk.key(egui::Key::Enter, CTRL);
    let sent = messages(&mut desk);
    assert_eq!(sent, [["s", "for s", "auto"].map(str::to_owned)]);
    assert_eq!(opened(&mut desk).as_deref(), Some("a"));
    assert_eq!(of(&mut desk, "a", |app| app.composer.clone()), "kept");
    assert!(desk.app().composer_on_screen("s"));
}

/// Where Ctrl+Enter is what sends, the key asks for Shift too.
#[test]
fn it_gives_way_to_the_key_that_sends() {
    for (setting, text) in [("mod-enter", "one"), ("mod-enter-multiline", "one\ntwo")] {
        let mut desk = desk();
        desk.app().client_settings["sendShortcut"] = json!(setting);
        assert_eq!(press_enter(&mut desk, text, CTRL).len(), 1, "{setting}");
        assert_eq!(opened(&mut desk).as_deref(), Some("a"), "{setting}");
        assert_eq!(press_enter(&mut desk, text, CTRL_SHIFT).len(), 1);
        assert_eq!(opened(&mut desk).as_deref(), Some("d"), "{setting}");
    }
}

/// A server that does not have the command binds no key to it: Ctrl+Enter sends, as before.
#[test]
fn an_older_server_leaves_the_key_as_it_was() {
    let mut desk = desk();
    desk.app().state.config["keybindings"] = json!([]);
    assert_eq!(press_enter(&mut desk, "for a", CTRL).len(), 1);
    assert_eq!(opened(&mut desk).as_deref(), Some("a"));
}

/// With nothing written, nothing goes and nothing opens.
#[test]
fn an_empty_prompt_goes_nowhere() {
    let mut desk = desk();
    assert!(press_enter(&mut desk, " ", CTRL).is_empty());
    assert_eq!(opened(&mut desk).as_deref(), Some("a"));
}
