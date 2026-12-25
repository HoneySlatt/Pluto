//! F6 goes round the parts of the window, and the keys of a thread's turns and of its citation act
//! on what is in sight only.

use egui_kittest::kittest::{NodeT, Queryable};

use super::side_by_side::both;
use super::*;
use crate::app::{Page, PanelTab};
use crate::ui::palette::View;

const CTRL: egui::Modifiers = egui::Modifiers {
    ctrl: true,
    command: true,
    ..egui::Modifiers::NONE
};
const SHIFT: egui::Modifiers = egui::Modifiers::SHIFT;

/// T3's keys for the parts of the window, and three of the reader's own: T3 binds none to these.
fn bindings() -> Value {
    let key = |command: &str, key: &str, held: &[&str]| {
        let mut shortcut = json!({"key": key, "metaKey": false, "ctrlKey": false,
            "shiftKey": false, "altKey": false, "modKey": false});
        for held in held {
            shortcut[held] = json!(true);
        }
        json!({"command": command, "shortcut": shortcut})
    };
    json!([
        key("workspace.focusNext", "f6", &[]),
        key("workspace.focusPrevious", "f6", &["shiftKey"]),
        key("workspace.focusNext", "f6", &["modKey"]),
        key("workspace.focusPrevious", "f6", &["modKey", "shiftKey"]),
        key("thread.previousTurn", "arrowup", &["modKey"]),
        key("thread.nextTurn", "arrowdown", &["modKey"]),
        key("chat.citeSelection", "c", &["modKey", "altKey"]),
    ])
}

fn bound(mut desk: Desk) -> Desk {
    desk.app().state.config["keybindings"] = bindings();
    desk.steps(4);
    desk
}

fn desk() -> Desk {
    bound(Desk::new())
}

/// The projection of `thread` after `count` turns, whose answers are of forty lines.
fn turns(thread: &str, count: usize) -> Value {
    let mut items = Vec::new();
    for turn in 0..count {
        let answer: String = (0..40)
            .map(|n| format!("Answer {turn}, line {n}\n\n"))
            .collect();
        for (kind, name, text) in [
            ("user_message", "ask", format!("Prompt {turn}")),
            ("assistant_message", "tell", answer),
        ] {
            let id = format!("{thread}-{name}{turn}");
            let item = json!({"id": id, "threadId": thread, "type": kind, "messageId": id,
                "runId": format!("{thread}-r{turn}"), "ordinal": 1, "status": "completed",
                "startedAt": AT, "completedAt": AT, "updatedAt": AT,
                "inputIntent": "turn_start", "text": text});
            items.push(json!({"position": items.len(), "visibility": "local",
                "sourceThreadId": thread, "sourceItemId": id, "item": item}));
        }
    }
    json!({"visibleTurnItems": items})
}

/// What has the keyboard: a part of the window, by its main control, or the control's name.
fn keyboard(desk: &mut Desk) -> String {
    let Some(focused) = desk.harness.ctx.memory(|m| m.focused()) else {
        return "nothing".into();
    };
    let app = desk.app();
    if app.terminal_focused() {
        return "terminal".into();
    } else if app.cite.editor_id == Some(focused) {
        return "composer".into();
    } else if app.field_beside() == Some(focused) {
        return "composer beside".into();
    }
    let mut found = desk.harness.query_all_by(|node| node.is_focused());
    let node = found
        .next()
        .expect("what has the keyboard is told")
        .accesskit_node();
    let name = node
        .label()
        .unwrap_or_else(|| format!("{:?} {:?}", node.role(), node.raw_bounds()));
    // A row says its project after its title.
    name.trim_end_matches(", Demo").to_owned()
}

/// Where the keyboard is after each press of F6, `count` times.
fn round(desk: &mut Desk, modifiers: egui::Modifiers, count: usize) -> Vec<String> {
    let step = |_| {
        desk.key(egui::Key::F6, modifiers);
        desk.steps(3);
        keyboard(desk)
    };
    (0..count).map(step).collect()
}

fn with_a_drawer(mut desk: Desk) -> Desk {
    desk.app().toggle_terminal_drawer();
    desk.steps(4);
    desk
}

#[test]
fn f6_goes_round_the_parts_of_the_window_both_ways() {
    let mut desk = desk();
    desk.click_composer();
    let there = round(&mut desk, NONE, 4);
    assert_eq!(there, ["Thread a", "Conversation", "composer", "Thread a"]);
    let back = round(&mut desk, SHIFT, 4);
    assert_eq!(back, ["composer", "Conversation", "Thread a", "composer"]);
    // The same with Ctrl, which T3 has for the browsers that keep F6.
    assert_eq!(round(&mut desk, CTRL, 1), ["Thread a"]);
    assert_eq!(round(&mut desk, CTRL | SHIFT, 1), ["composer"]);
    assert_eq!(desk.app().composer, "");
    // Nothing went to the agent, nor to the server.
    assert_eq!(desk.commands(), Vec::<Value>::new());
}

/// A terminal gives the key up, and is one of the parts while it is open.
#[test]
fn f6_leaves_a_terminal_and_comes_back_to_it() {
    let mut desk = with_a_drawer(desk());
    assert_eq!(keyboard(&mut desk), "terminal");
    desk.sent();
    let there = round(&mut desk, NONE, 4);
    assert_eq!(there, ["Thread a", "Conversation", "composer", "terminal"]);
    let written = desk.requests().into_iter();
    let written = written.filter(|(_, method, _)| *method == "terminal.write");
    assert_eq!(written.count(), 0, "the program got the key");
    desk.app().toggle_terminal_drawer();
    desk.steps(4);
    assert_eq!(round(&mut desk, NONE, 2), ["Thread a", "Conversation"]);
}

/// The panel comes after the composer, and the terminal it shows has the keyboard there.
#[test]
fn f6_goes_through_the_panel() {
    let mut desk = desk();
    desk.click_composer();
    let panel = desk.app().panel_mut().expect("the thread's panel");
    panel.open = true;
    panel.tabs = vec![PanelTab::Diff];
    desk.steps(4);
    let there = round(&mut desk, NONE, 2);
    assert_eq!(there, ["Changes", "Thread a"]);
    let terminal = PanelTab::Terminal {
        id: "one".into(),
        number: 1,
        split: Vec::new(),
        active: 0,
        vertical: false,
    };
    desk.app().panel_mut().expect("the panel").tabs = vec![terminal];
    desk.steps(4);
    assert_eq!(round(&mut desk, SHIFT, 1), ["terminal"]);
    assert_eq!(round(&mut desk, SHIFT, 1), ["composer"]);
}

/// The thread that the panel shows has a conversation and a composer of its own, and the keys of
/// the one that is reached.
#[test]
fn f6_goes_through_the_thread_beside() {
    let mut desk = bound(both());
    desk.click_composer();
    let there = round(&mut desk, NONE, 2);
    assert_eq!(there, ["Conversation", "composer beside"]);
    assert!(desk.app().panel_thread_active());
    let there = round(&mut desk, NONE, 4);
    assert_eq!(there[1..], ["Thread a", "Conversation", "composer"]);
    assert!(!desk.app().panel_thread_active());
}

/// A part hidden by the window's width, or folded, is not one.
#[test]
fn f6_passes_over_what_is_not_on_screen() {
    let mut desk = desk();
    desk.click_composer();
    desk.app().toggle_sidebar();
    desk.steps(4);
    assert_eq!(round(&mut desk, NONE, 2), ["Conversation", "composer"]);
    // In a narrow window the panel covers the thread: the keyboard does not go under it.
    let mut desk = bound(both());
    desk.harness.set_size(egui::vec2(640.0, 900.0));
    desk.steps(4);
    let there = round(&mut desk, NONE, 4);
    assert!(!there.contains(&"composer".to_owned()), "{there:?}");
    assert!(there.contains(&"composer beside".to_owned()), "{there:?}");
}

/// What had the keyboard in a part has it again, while it is still in sight.
#[test]
fn a_part_gives_the_keyboard_back_to_what_had_it() {
    let mut desk = desk();
    desk.click_composer();
    assert_eq!(round(&mut desk, NONE, 1), ["Thread a"]);
    desk.key(egui::Key::ArrowDown, NONE);
    desk.steps(3);
    assert_eq!(keyboard(&mut desk), "Thread b");
    assert_eq!(round(&mut desk, SHIFT, 1), ["composer"]);
    assert_eq!(round(&mut desk, NONE, 1), ["Thread b"]);
    // Gone from the list, it leaves its place to the open one.
    assert_eq!(round(&mut desk, SHIFT, 1), ["composer"]);
    super::side_by_side::unlist(&mut desk, "b");
    assert_eq!(round(&mut desk, NONE, 1), ["Thread a"]);
}

/// The conversation scrolls by the arrows and the page keys once it has the keyboard; Tab goes on
/// from there, and what is typed is for the composer.
#[test]
fn the_conversation_scrolls_by_the_keys_and_gives_way_to_what_is_typed() {
    let mut desk = desk();
    desk.open("a", turns("a", 3));
    desk.steps(4);
    desk.click_composer();
    assert_eq!(round(&mut desk, SHIFT, 1), ["Conversation"]);
    let offset = |desk: &mut Desk| desk.app().timeline_view.offset;
    let end = offset(&mut desk);
    assert!(end > 500.0, "{end}");
    desk.key(egui::Key::ArrowUp, NONE);
    assert_eq!(offset(&mut desk), end - 40.0);
    assert_eq!(keyboard(&mut desk), "Conversation", "the arrows scroll it");
    desk.key(egui::Key::ArrowDown, NONE);
    assert_eq!(offset(&mut desk), end);
    desk.key(egui::Key::PageUp, NONE);
    assert!(offset(&mut desk) < end - 200.0);
    desk.key(egui::Key::Home, NONE);
    assert_eq!(offset(&mut desk), 0.0);
    desk.harness.event(egui::Event::Text("hello".into()));
    desk.steps(4);
    assert_eq!(desk.app().composer, "hello");
    assert_eq!(keyboard(&mut desk), "composer");
}

/// A dialog, a menu, the sheet of a narrow window and the palette keep the keyboard, and the key
/// does nothing once they are gone.
#[test]
fn f6_stays_in_what_is_over_the_window() {
    type Cover = (&'static str, fn(&mut App), fn(&mut App));
    let covers: [Cover; 4] = [
        (
            "a dialog",
            |app| {
                let rewind = crate::ui::rewind::Rewind::Confirm {
                    thread: "a".into(),
                    checkpoint: "c".into(),
                    scope: "s".into(),
                    folder: crate::ui::rewind::TaskFolder::Known(Ok(Value::Null)),
                    prompt: "".into(),
                };
                app.rewind = Some(rewind);
            },
            |app| app.rewind = None,
        ),
        (
            "a menu",
            |app| app.open_menu = Some("model-picker".into()),
            |app| app.open_menu = None,
        ),
        (
            "the palette",
            |app| app.toggle_palette(View::Root),
            |app| app.toggle_palette(View::Root),
        ),
        (
            "the selection's menu",
            |app| {
                let menu = crate::ui::context_menu::State::new(egui::pos2(700.0, 400.0));
                app.text_menu = Some((menu, None, false));
            },
            |app| app.text_menu = None,
        ),
    ];
    for (name, open, close) in covers {
        let mut desk = desk();
        desk.steps(4);
        // Nothing has the keyboard but what is opened.
        desk.harness.ctx.memory_mut(|m| {
            let focused = m.focused();
            focused.inspect(|id| m.surrender_focus(*id));
        });
        open(desk.app());
        desk.steps(3);
        let before = keyboard(&mut desk);
        assert_eq!(round(&mut desk, NONE, 1), [before.as_str()], "{name}");
        close(desk.app());
        desk.steps(6);
        let after = keyboard(&mut desk);
        assert!(
            ["nothing", "composer"].contains(&after.as_str()),
            "{name}: {after}"
        );
    }
    // The composer's field keeps the keyboard under its own menus, and under a row's.
    type Menu = (&'static str, fn(&mut App));
    let menus: [Menu; 2] = [
        ("a menu of the composer", |app| {
            app.open_menu = Some("traits-picker".into());
        }),
        ("the menu of a row", |app| {
            app.open_thread_menu("b", egui::pos2(100.0, 300.0));
        }),
    ];
    for (name, open) in menus {
        let mut desk = self::desk();
        desk.click_composer();
        open(desk.app());
        desk.steps(3);
        assert_eq!(keyboard(&mut desk), "composer", "{name}");
        assert_eq!(round(&mut desk, NONE, 1), ["composer"], "{name}");
    }
    // A dialog takes it from the composer. The key can come first.
    let mut desk = self::desk();
    desk.click_composer();
    (covers[0].1)(desk.app());
    desk.steps(1);
    let first = round(&mut desk, NONE, 1);
    assert_eq!(first, [keyboard(&mut desk)], "a dialog over the composer");
    assert_eq!(first, ["Cancel"]);
    let mut desk = self::desk();
    desk.harness.set_size(egui::vec2(640.0, 900.0));
    desk.steps(4);
    desk.app().toggle_sidebar();
    desk.steps(4);
    let before = keyboard(&mut desk);
    assert_eq!(round(&mut desk, NONE, 1), [before.as_str()], "the sheet");
}

/// A page has the place of the conversation; the settings have two parts of their own, and leave
/// the key to the shortcut being recorded.
#[test]
fn f6_goes_round_a_page_and_the_settings() {
    let mut desk = desk();
    desk.app().open_usage();
    desk.steps(4);
    let there = round(&mut desk, NONE, 3);
    assert_eq!(there, ["Thread a", "All environments", "Thread a"]);
    assert_eq!(desk.app().page, Some(Page::Usage));

    desk.app().open_settings();
    desk.app().open_settings_page(2);
    desk.steps(4);
    desk.harness.ctx.memory_mut(|m| {
        let focused = m.focused();
        focused.inspect(|id| m.surrender_focus(*id));
    });
    let there = round(&mut desk, NONE, 3);
    assert_eq!(there, ["Keybindings", "Project", "Keybindings"]);
    let mut edit = crate::ui::keybindings::KeybindingEdit::new_binding();
    edit.record();
    desk.app().new_keybinding = Some(edit);
    desk.steps(2);
    let before = desk.harness.ctx.memory(|m| m.focused());
    desk.key(egui::Key::F6, NONE);
    desk.steps(3);
    let edit = desk
        .app()
        .new_keybinding
        .as_ref()
        .expect("the form is open");
    assert_eq!(edit.recorded(), "f6");
    assert_eq!(desk.harness.ctx.memory(|m| m.focused()), before);
}

/// The palette closes, then the keyboard goes on from the part it had been in.
#[test]
fn the_palette_goes_round_the_parts_once_it_is_closed() {
    let mut desk = desk();
    desk.click_composer();
    for (entry, wanted) in [
        ("Focus Next Workspace Area", "Thread a"),
        ("Focus Next Workspace Area", "Conversation"),
        ("Focus Previous Workspace Area", "Thread a"),
    ] {
        desk.app().toggle_palette(View::Root);
        desk.steps(3);
        desk.harness.event(egui::Event::Text(entry.into()));
        desk.steps(3);
        assert!(desk.shows(entry));
        desk.key(egui::Key::Enter, NONE);
        desk.steps(6);
        assert!(!desk.app().palette.open);
        assert_eq!(keyboard(&mut desk), wanted, "{entry}");
    }
}

/// The parts are gone round, and the palette tells of it, in a window as narrow as a phone too.
#[test]
fn the_keys_go_round_a_window_of_any_width() {
    for width in [360.0, 720.0, 1440.0] {
        let mut desk = desk();
        desk.harness.set_size(egui::vec2(width, 900.0));
        desk.open("a", turns("a", 3));
        desk.steps(4);
        desk.click_composer();
        assert_eq!(round(&mut desk, SHIFT, 1), ["Conversation"], "{width}");
        desk.picture("window-parts-conversation");
        assert_eq!(round(&mut desk, NONE, 1), ["composer"], "{width}");
        desk.app().toggle_palette(View::Root);
        desk.steps(3);
        desk.harness
            .event(egui::Event::Text("workspace area".into()));
        desk.steps(3);
        assert!(desk.shows("Focus Next Workspace Area"), "{width}");
        desk.picture("window-parts-palette");
        desk.app().toggle_palette(View::Root);
        desk.app().open_settings_page(2);
        desk.steps(6);
        round(&mut desk, NONE, 1);
        desk.picture("window-parts-settings");
    }
}

/// Once the keyboard is there nothing is drawn any more, and the frame after is no other's.
#[test]
fn a_conversation_with_the_keyboard_draws_nothing_at_rest() {
    let mut desk = Desk::by_steps_of(1.0);
    desk.app().state.config["keybindings"] = bindings();
    desk.click_composer();
    assert_eq!(round(&mut desk, SHIFT, 1), ["Conversation"]);
    desk.steps(30);
    let windows = &desk.harness.output().viewport_output;
    let rest = windows[&egui::ViewportId::ROOT].repaint_delay;
    assert!(rest >= std::time::Duration::from_secs(1), "{rest:?}");
}

/// The prompt at the top of the conversation.
fn at_the_top(desk: &mut Desk) -> Option<String> {
    let prompt = |(text, rect): &(String, egui::Rect)| {
        text.starts_with("Prompt ") && (52.0..130.0).contains(&rect.top()) && rect.left() > 300.0
    };
    desk.texts().into_iter().find(prompt).map(|(text, _)| text)
}

/// From one turn to the next, wherever the keyboard is, and no further than the last.
#[test]
fn the_keys_go_from_turn_to_turn() {
    let mut desk = desk();
    desk.open("a", turns("a", 4));
    desk.steps(4);
    desk.click_composer();
    let mut seen = Vec::new();
    for key in [egui::Key::ArrowUp, egui::Key::ArrowDown] {
        for _ in 0..4 {
            desk.key(key, CTRL);
            desk.steps(3);
            seen.push(at_the_top(&mut desk));
        }
    }
    let turn = |n: usize| Some(format!("Prompt {n}"));
    // It opens at its end, in the last answer.
    assert_eq!(seen[..3], [turn(2), turn(1), turn(0)]);
    assert_eq!(seen[3], turn(0), "the first has none before it");
    assert_eq!(seen[4..7], [turn(1), turn(2), turn(3)]);
    assert_eq!(keyboard(&mut desk), "composer", "the keyboard stays");
    assert!(!desk.app().timeline_view.follow || seen[7] == turn(3));
}

/// Of two threads on screen, the active one goes.
#[test]
fn the_turns_are_those_of_the_active_thread() {
    let mut desk = bound(both());
    desk.open("a", turns("a", 3));
    super::side_by_side::content(&mut desk, "s", turns("s", 3));
    desk.steps(5);
    let offsets = |desk: &mut Desk| {
        let app = desk.app();
        let beside = app.in_panel_pane(|app| app.timeline_view.offset);
        (app.timeline_view.offset, beside.expect("a pane"))
    };
    let (main, beside) = offsets(&mut desk);
    desk.click_at(egui::pos2(1000.0, 120.0));
    desk.key(egui::Key::ArrowUp, CTRL);
    let (same, moved) = offsets(&mut desk);
    assert_eq!(same, main);
    assert!(moved < beside - 200.0, "{moved} from {beside}");
}

/// A page, a dialog, a menu or the palette over the thread: its turns stay where they are, and
/// nothing is cited.
#[test]
fn the_keys_of_a_thread_leave_it_alone_while_it_is_hidden() {
    type Cover = (&'static str, fn(&mut App));
    let covers: [Cover; 5] = [
        ("a page", |app| app.open_usage()),
        ("the palette", |app| app.toggle_palette(View::Root)),
        ("a menu", |app| app.open_menu = Some("model-picker".into())),
        ("the panel", |app| {
            let panel = app.panel_mut().expect("the thread's panel");
            (panel.open, panel.maximized) = (true, true);
            panel.tabs = vec![PanelTab::Diff];
        }),
        ("a dialog", |app| {
            app.rewind = Some(crate::ui::rewind::Rewind::Confirm {
                thread: "a".into(),
                checkpoint: "c".into(),
                scope: "s".into(),
                folder: crate::ui::rewind::TaskFolder::Known(Ok(Value::Null)),
                prompt: "".into(),
            });
        }),
    ];
    for (name, open) in covers {
        let mut desk = desk();
        desk.open("a", turns("a", 3));
        select_words(&mut desk);
        let before = desk.app().timeline_view.offset;
        open(desk.app());
        desk.steps(3);
        desk.key(egui::Key::ArrowUp, CTRL);
        desk.key(egui::Key::C, CTRL | egui::Modifiers::ALT);
        desk.steps(3);
        let app = desk.app();
        assert_eq!(app.timeline_view.turn, None, "{name}");
        assert_eq!(app.timeline_view.offset, before, "{name}");
        assert_eq!(app.composer, "", "{name}");
    }
}

/// Selects some words of the last answer with the pointer.
fn select_words(desk: &mut Desk) {
    desk.steps(4);
    let texts = desk.texts();
    let line = texts.iter().rfind(|(text, rect)| {
        text.starts_with("Answer ") && rect.bottom() < 600.0 && rect.left() > 300.0
    });
    let (_, line) = line.expect("an answer is in sight");
    drag(desk, line.left_center(), line.right_center());
    assert!(desk.shows("Cite"), "{:?}", desk.texts());
}

fn drag(desk: &mut Desk, from: egui::Pos2, to: egui::Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
    desk.harness.event(egui::Event::PointerMoved(from));
    desk.steps(1);
    desk.harness.event(button(from, true));
    desk.steps(1);
    for step in 1..=4 {
        let at = from.lerp(to, step as f32 / 4.0);
        desk.harness.event(egui::Event::PointerMoved(at));
        desk.steps(1);
    }
    desk.harness.event(button(to, false));
    desk.steps(6);
}

/// The key does what the Cite button does, the composer's field having the keyboard or not, and
/// nothing without a selection.
#[test]
fn a_key_cites_the_selection() {
    let mut desk = desk();
    desk.open("a", turns("a", 1));
    desk.steps(4);
    desk.key(egui::Key::C, CTRL | egui::Modifiers::ALT);
    assert_eq!(desk.app().composer, "");
    select_words(&mut desk);
    desk.key(egui::Key::C, CTRL | egui::Modifiers::ALT);
    desk.steps(3);
    let cited = desk.app().composer.clone();
    assert!(cited.contains("//a/a-tell0?text=Answer+0"), "{cited}");
    assert!(desk.shows("Add an optional comment..."));
    assert!(!desk.shows("Cite"));
}

/// One too long to be cited says so on its button. The key does no more than that button.
#[test]
fn a_selection_too_long_to_cite_stays() {
    let mut desk = desk();
    desk.harness.set_size(egui::vec2(1440.0, 3200.0));
    let mut content = turns("a", 1);
    let answer = &mut content["visibleTurnItems"][1]["item"]["text"];
    *answer = json!("words ".repeat(1800));
    desk.open("a", content);
    desk.steps(4);
    let texts = desk.texts();
    let (_, answer) = (texts.iter())
        .find(|(text, _)| text.starts_with("words words"))
        .expect("the answer is shown");
    let end = answer.right_bottom() - egui::vec2(4.0, 6.0);
    drag(&mut desk, answer.left_top() + egui::vec2(1.0, 6.0), end);
    assert!(desk.shows("Shorten selection"));
    desk.key(egui::Key::C, CTRL | egui::Modifiers::ALT);
    desk.steps(3);
    assert_eq!(desk.app().composer, "");
    assert!(desk.shows("Shorten selection"));
}

/// The palette offers it while there is a selection, and only then. Pressed with the pointer, which
/// ends the selection, it still cites it; left alone, the button goes with the selection.
#[test]
fn the_palette_cites_the_selection() {
    let mut desk = desk();
    desk.open("a", turns("a", 1));
    let look = |desk: &mut Desk, text: &str| {
        desk.app().toggle_palette(View::Root);
        desk.steps(3);
        desk.harness.event(egui::Event::Text(text.into()));
        desk.steps(3);
    };
    look(&mut desk, "cite");
    assert!(!desk.shows("Cite selection"));
    assert!(desk.app().palette.open);
    desk.app().toggle_palette(View::Root);
    desk.steps(4);
    select_words(&mut desk);
    look(&mut desk, "cite");
    desk.click("Cite selection");
    desk.steps(6);
    assert!(!desk.app().palette.open);
    assert!(
        desk.app().composer.contains("Answer"),
        "{}",
        desk.app().composer
    );
    assert!(desk.shows("Add an optional comment..."));

    let mut desk = self::desk();
    desk.open("a", turns("a", 1));
    select_words(&mut desk);
    look(&mut desk, "cite");
    // Beside the palette, which closes.
    desk.click_at(egui::pos2(1400.0, 860.0));
    desk.steps(4);
    assert!(!desk.app().palette.open);
    assert!(!desk.shows("Cite"));
    assert_eq!(desk.app().composer, "");
}

/// The palette's own entries for the turns, offered in a thread only.
#[test]
fn the_palette_goes_from_turn_to_turn() {
    let mut desk = desk();
    desk.open("a", turns("a", 3));
    desk.steps(4);
    let before = desk.app().timeline_view.offset;
    desk.app().toggle_palette(View::Root);
    desk.steps(3);
    desk.harness
        .event(egui::Event::Text("go to previous turn".into()));
    desk.steps(3);
    desk.key(egui::Key::Enter, NONE);
    desk.steps(4);
    assert!(desk.app().timeline_view.offset < before - 200.0);
    desk.app().open_usage();
    desk.app().toggle_palette(View::Root);
    desk.steps(3);
    desk.harness.event(egui::Event::Text("turn".into()));
    desk.steps(3);
    assert!(!desk.shows("Go to previous turn"));
}
