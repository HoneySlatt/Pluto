//! The prompt that an agent suggests after a turn: followed only while it can show, shown in its own
//! thread's empty composer, and written there by a key or its hint.

use egui_kittest::kittest::Queryable;

use super::super::side_by_side::{ask_in, content, drop_and_come_back};
use super::super::subagents_page::{merge, rests};
use super::two_composers::{TURNS, box_of, of, press_in, text_of, two_with, write};
use super::*;

const HINT: &str = "Use suggested prompt";

/// A run that ended, and one that is under way when `running`.
fn turns(thread: &str, running: bool) -> Value {
    let run = |id: &str, ordinal: u64, status: &str| {
        json!({"id": id, "threadId": thread, "ordinal": ordinal, "status": status,
            "userMessageId": format!("m{ordinal}"), "requestedAt": AT, "startedAt": AT,
            "completedAt": (status == "completed").then_some(AT)})
    };
    let mut runs = vec![run("r1", 1, "completed")];
    if running {
        runs.push(run("r2", 2, "running"));
    }
    let answer = json!({"position": 1, "visibility": "local", "sourceThreadId": thread,
        "sourceItemId": "a1", "item": {"id": "a1", "threadId": thread, "runId": "r1",
            "type": "assistant_message", "ordinal": 1, "status": "completed", "text": "Done.",
            "startedAt": AT, "updatedAt": AT}});
    json!({"runs": runs, "visibleTurnItems": [answer]})
}

fn ended() -> Value {
    json!({"latestRunId": "r1", "status": "completed"})
}

fn set(desk: &mut Desk, on: bool) {
    desk.app().state.config["settings"]["promptSuggestionsEnabled"] = json!(on);
    desk.steps(2);
}

/// Both threads after a turn, on a server that makes suggestions; neither has come.
fn after_a_turn() -> Desk {
    let mut desk = two_with(ended(), |thread| turns(thread, false));
    set(&mut desk, true);
    desk
}

/// The subscriptions opened and closed since the last look.
fn streams(desk: &mut Desk) -> Vec<String> {
    let seen = desk.sent().into_iter().filter_map(|action| match action {
        Action::Stream {
            method: "orchestration.subscribePromptSuggestion",
            payload,
            ..
        } => {
            let thread = payload["threadId"].as_str().expect("a thread");
            assert_eq!(payload, json!({"threadId": thread}));
            Some(format!("open {thread}"))
        }
        Action::StopStream(key) => {
            let thread = key.strip_prefix("prompt-suggestion:")?;
            Some(format!("close {thread}"))
        }
        _ => None,
    });
    let mut seen: Vec<String> = seen.collect();
    seen.sort();
    seen
}

fn frame(desk: &mut Desk, thread: &str, frame: Value) {
    let route = Route::Rpc(format!("prompt-suggestion:{thread}"));
    desk.receive(Event::Data(route, frame));
}

/// The agent of each thread suggests something of its own.
pub(super) fn suggested() -> Desk {
    let mut desk = after_a_turn();
    for thread in ["a", "s"] {
        frame(
            &mut desk,
            thread,
            json!({"runId": "r1", "text": format!("Test {thread}")}),
        );
    }
    desk.sent();
    desk
}

/// Whether the suggestion of `thread` is drawn, in its own composer.
fn shown(desk: &mut Desk, thread: &str) -> bool {
    let place = box_of(desk, thread);
    let texts = desk.texts().into_iter();
    let wanted = format!("Test {thread}");
    let mut found = texts.filter(|(text, _)| *text == wanted);
    let Some((_, rect)) = found.next() else {
        return false;
    };
    assert!(place.contains_rect(rect), "{rect:?} out of {place:?}");
    true
}

/// Nothing is asked while the setting is off, or on a server that has not heard of it.
#[test]
fn suggestions_are_followed_only_while_they_can_show() {
    let mut desk = two_with(ended(), |thread| turns(thread, false));
    assert_eq!(streams(&mut desk), [] as [&str; 0]);
    set(&mut desk, false);
    assert_eq!(streams(&mut desk), [] as [&str; 0]);
    set(&mut desk, true);
    assert_eq!(streams(&mut desk), ["open a", "open s"]);
    desk.steps(5);
    assert_eq!(streams(&mut desk), [] as [&str; 0]);
    set(&mut desk, false);
    assert_eq!(streams(&mut desk), ["close a", "close s"]);

    // Off screen: a page, the settings, another tab of the panel, another thread.
    set(&mut desk, true);
    streams(&mut desk);
    desk.app().page = Some(crate::app::Page::Usage);
    desk.steps(3);
    assert_eq!(streams(&mut desk), ["close a", "close s"]);
    desk.app().page = None;
    desk.steps(3);
    assert_eq!(streams(&mut desk), ["open a", "open s"]);
    desk.app().open_settings_page(0);
    desk.steps(3);
    assert_eq!(streams(&mut desk), ["close a", "close s"]);
    desk.app().settings_page = None;
    desk.steps(3);
    streams(&mut desk);
    desk.app().open_subagents();
    desk.steps(3);
    assert_eq!(streams(&mut desk), ["close s"]);
    // The thread `b` had no turn: there is nothing to suggest after.
    desk.select("b");
    assert_eq!(streams(&mut desk), ["close a"]);
}

/// Tab, the right arrow and the hint write the suggestion in the composer it is of, from which it
/// is sent like any message; until then Enter sends nothing.
#[test]
fn a_suggestion_is_written_in_its_own_composer() {
    for (thread, other) in TURNS {
        for by in ["tab", "arrow", "hint"] {
            let mut desk = suggested();
            assert!(shown(&mut desk, thread) && shown(&mut desk, other));
            press_in(&mut desk, thread);
            desk.key(egui::Key::Enter, NONE);
            assert_eq!(desk.commands(), [] as [Value; 0], "an empty message left");
            match by {
                "tab" => desk.key(egui::Key::Tab, NONE),
                "arrow" => desk.key(egui::Key::ArrowRight, NONE),
                _ => {
                    press_in(&mut desk, other);
                    let place = box_of(&mut desk, thread);
                    let hints = desk.harness.get_all_by_label(HINT);
                    let mut mine = hints.filter(|hint| place.contains_rect(hint.rect()));
                    let at = mine.next().expect("its hint").rect().center();
                    drop(mine);
                    desk.click_at(at);
                }
            }
            assert_eq!(text_of(&mut desk, thread), format!("Test {thread}"), "{by}");
            assert_eq!(text_of(&mut desk, other), "", "{by}");
            assert!(shown(&mut desk, other));
            // The caret is after it, in the same field.
            write(&mut desk, "!");
            assert_eq!(text_of(&mut desk, thread), format!("Test {thread}!"));
            desk.key(egui::Key::Enter, NONE);
            let sent = command(&mut desk);
            assert_eq!(
                (&sent["type"], &sent["threadId"], &sent["text"]),
                (
                    &json!("message.dispatch"),
                    &json!(thread),
                    &json!(format!("Test {thread}!"))
                )
            );
        }
    }
}

/// The row of `thread` in the list.
fn listed(thread: &str) -> Value {
    if thread == "a" {
        super::super::row("a")
    } else {
        used("s", "a")
    }
}

/// A key held since before the suggestion came does not take it, and is the field's or the
/// window's; pressed anew, it does.
#[test]
fn a_held_key_takes_no_suggestion() {
    let send = |desk: &mut Desk, key: egui::Key, pressed: bool| {
        // egui tells a repetition by itself: the key was not released.
        desk.harness.event(egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: NONE,
        });
        desk.steps(2);
    };
    for (thread, _) in TURNS {
        for key in [egui::Key::Tab, egui::Key::ArrowRight] {
            let mut desk = after_a_turn();
            press_in(&mut desk, thread);
            send(&mut desk, key, true);
            let made = json!({"runId": "r1", "text": format!("Test {thread}")});
            frame(&mut desk, thread, made);
            // Tab went on to the next control.
            press_in(&mut desk, thread);
            send(&mut desk, key, true);
            assert_eq!(text_of(&mut desk, thread), "", "{key:?} in {thread}");
            assert!(shown(&mut desk, thread));
            send(&mut desk, key, false);
            press_in(&mut desk, thread);
            send(&mut desk, key, true);
            let taken = format!("Test {thread}");
            assert_eq!(text_of(&mut desk, thread), taken, "{key:?}");
        }
    }
}

/// With Shift, Tab goes back to the control before and the arrow selects: neither takes anything.
#[test]
fn shift_takes_no_suggestion() {
    for (thread, _) in TURNS {
        for key in [egui::Key::Tab, egui::Key::ArrowRight] {
            let mut desk = suggested();
            press_in(&mut desk, thread);
            let focused = |desk: &Desk| desk.harness.ctx.memory(|memory| memory.focused());
            let field = focused(&desk);
            assert!(field.is_some());
            desk.key(key, egui::Modifiers::SHIFT);
            assert_eq!(text_of(&mut desk, thread), "", "{key:?} in {thread}");
            assert!(shown(&mut desk, thread));
            assert_eq!(focused(&desk) != field, key == egui::Key::Tab, "{key:?}");
        }
    }
}

/// Another server may have a thread of the same name: it is asked anew, and what the first one
/// said is not shown.
#[test]
fn another_server_is_asked_anew() {
    let mut desk = suggested();
    desk.app().connect.server = "http://127.0.0.1:2".into();
    desk.steps(3);
    let asked = streams(&mut desk);
    assert_eq!(asked, ["close a", "close s", "open a", "open s"]);
    assert!(!desk.shows("Test a") && !desk.shows("Test s"));
}

/// Escape puts it away in its thread, for good; Tab goes on to the next control then.
#[test]
fn a_suggestion_is_put_away_by_escape() {
    for (thread, other) in TURNS {
        let mut desk = suggested();
        press_in(&mut desk, thread);
        desk.steps(2);
        desk.key(egui::Key::Escape, NONE);
        assert!(!shown(&mut desk, thread) && shown(&mut desk, other));
        write(&mut desk, "k");
        assert_eq!(text_of(&mut desk, thread), "k", "the field keeps the keys");
        desk.key(egui::Key::Backspace, NONE);
        desk.key(egui::Key::Tab, NONE);
        assert_eq!(text_of(&mut desk, thread), "");

        desk.select("b");
        desk.select("a");
        for each in ["a", "s"] {
            let made = json!({"runId": "r1", "text": format!("Test {each}")});
            frame(&mut desk, each, made);
        }
        assert!(!shown(&mut desk, thread) && shown(&mut desk, other));
        // The next turn's is another one.
        let mut fields = turns(thread, true);
        fields["runs"][1]["status"] = json!("completed");
        fields["runs"][1]["completedAt"] = json!(AT);
        content(&mut desk, thread, fields);
        let row = merge(ended(), json!({"latestRunId": "r2"}));
        list(&mut desk, merge(listed(thread), row));
        let next = json!({"runId": "r2", "text": format!("Test {thread}")});
        frame(&mut desk, thread, next);
        assert!(shown(&mut desk, thread));
    }
}

/// It shows where the composer's usual words would, never over something else.
#[test]
fn a_suggestion_waits_while_something_else_has_the_composer() {
    type Change = (&'static str, fn(&mut Desk, &str));
    let changes: [Change; 9] = [
        ("words", |desk, thread| {
            of(desk, thread, |app| app.composer = "mine".into());
        }),
        ("a file", |desk, thread| {
            let incoming = of(desk, thread, |app| app.incoming_images.clone());
            push(&incoming, "notes");
        }),
        ("a question", |desk, thread| ask_in(desk, thread, &name())),
        ("a message on its way", |desk, thread| {
            press_in(desk, thread);
            write(desk, "mine");
            desk.key(egui::Key::Enter, NONE);
            assert_eq!(text_of(desk, thread), "");
        }),
        ("a fresh session", |desk, thread| {
            let environment = &mut desk.app().state.config["environment"];
            environment["capabilities"]["freshContext"] = json!(true);
            of(desk, thread, |app| app.arm_fresh_session());
        }),
        ("a turn", |desk, thread| {
            content(desk, thread, turns(thread, true));
            let running = json!({"latestRunId": "r2", "activeRunId": "r2", "status": "running"});
            list(desk, merge(listed(thread), running));
        }),
        ("a folder that is missing", |desk, thread| {
            let gone = json!({"lastError": "This thread's workspace folder no longer exists or \
                is not a directory: /fixture/demo"});
            list(desk, merge(merge(listed(thread), ended()), gone));
            assert!(desk.shows("This thread's folder is missing"));
        }),
        ("an agent that is gone", |desk, thread| {
            let gone = json!({"modelSelection": {"instanceId": "gone", "model": "gpt"}});
            list(desk, merge(merge(listed(thread), ended()), gone));
            assert!(desk.shows("Enable a provider in Settings to send a message"));
        }),
        ("the setting", |desk, _| set(desk, false)),
    ];
    for (thread, other) in TURNS {
        for (what, change) in changes {
            let mut desk = suggested();
            change(&mut desk, thread);
            desk.steps(3);
            assert!(!shown(&mut desk, thread), "{thread}: {what}");
            assert_eq!(shown(&mut desk, other), what != "the setting", "{what}");
        }
    }
}

/// What cannot be read is no suggestion, one taken back goes, and a subscription that fails is not
/// asked at each frame.
#[test]
fn what_is_no_suggestion_shows_the_usual_words() {
    let mut desk = suggested();
    for none in [
        json!(null),
        json!({"runId": "r1"}),
        json!({"runId": "gone", "text": "Test a"}),
        json!("Test a"),
    ] {
        frame(&mut desk, "a", none.clone());
        assert!(!shown(&mut desk, "a"), "{none}");
        press_in(&mut desk, "a");
        desk.key(egui::Key::ArrowRight, NONE);
        assert_eq!(text_of(&mut desk, "a"), "");
    }
    desk.sent();
    let route = Route::Rpc("prompt-suggestion:a".into());
    desk.receive(Event::Failed(route, "Unknown request".into()));
    desk.steps(5);
    assert_eq!(streams(&mut desk), [] as [&str; 0]);
    assert!(!desk.shows("Unknown request"));
    assert!(shown(&mut desk, "s"));
    // Asked again with the thread, and only then.
    desk.select("b");
    desk.select("a");
    assert_eq!(streams(&mut desk), ["close s", "open a", "open s"]);
}

/// The connection comes back: each is subscribed once.
#[test]
fn suggestions_come_back_with_the_connection() {
    let mut desk = suggested();
    let providers = desk.app().state.config["providers"].clone();
    drop_and_come_back(&mut desk);
    desk.app().state.config["providers"] = providers;
    set(&mut desk, true);
    let opened = streams(&mut desk);
    let count = |line: &str| opened.iter().filter(|seen| *seen == line).count();
    let left = |thread: &str| {
        count(&format!("open {thread}")) as i64 - count(&format!("close {thread}")) as i64
    };
    // The config that came back first had the setting off.
    assert_eq!((left("a"), left("s")), (1, 1), "{opened:?}");
    let made = json!({"runId": "r1", "text": "Test a"});
    frame(&mut desk, "a", made);
    assert!(shown(&mut desk, "a"));
}

/// However long, it stays in its box, at any width, and its hint with it.
#[test]
fn a_long_suggestion_stays_in_its_box() {
    let long = "Run the whole suite again\n\nand say which ones fail ".repeat(200);
    for width in [360.0, 720.0, 1440.0] {
        let mut desk = after_a_turn();
        desk.app().panel_mut().expect("a panel").open = false;
        desk.harness.set_size(egui::vec2(width, 900.0));
        desk.steps(4);
        frame(&mut desk, "a", json!({"runId": "r1", "text": long}));
        let place = box_of(&mut desk, "a");
        let texts = desk.texts();
        let written = texts.iter().find(|(text, _)| text.starts_with("Run the"));
        let (_, rect) = written.unwrap_or_else(|| panic!("{width}: {texts:?}"));
        let hint = desk.harness.get_by_label(HINT).rect();
        assert!(place.contains_rect(*rect), "{width}: {rect:?} in {place:?}");
        assert!(place.contains_rect(hint), "{width}: {hint:?} in {place:?}");
        assert!(!rect.shrink(1.0).intersects(hint), "{width}");
        press_in(&mut desk, "a");
        desk.key(egui::Key::Tab, NONE);
        assert_eq!(text_of(&mut desk, "a"), long, "all of it");
    }
}

/// A suggestion on screen draws nothing again by itself: the window rests as long as without it.
#[test]
fn a_suggestion_rests() {
    let usual = rests(&mut after_a_turn());
    let shown = rests(&mut suggested());
    assert!(shown > std::time::Duration::from_secs(20), "{shown:?}");
    assert!(
        shown + std::time::Duration::from_secs(1) >= usual,
        "{shown:?} after {usual:?}"
    );
}
