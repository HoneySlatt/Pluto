//! Where the keys go: to the thread that is in sight, and to the one the user is in the middle of.

use super::super::side_by_side::{ask_in, content};
use super::super::subagents_page::rests;
use super::*;

/// `a`, and its side chat `s` in the panel.
fn two() -> Desk {
    let mut desk = desk();
    list(&mut desk, used("s", "a"));
    desk.app().open_related_thread("s", None);
    desk.steps(3);
    content(&mut desk, "s", json!({}));
    desk.steps(2);
    desk.sent();
    desk
}

fn write(desk: &mut Desk, text: &str) {
    desk.harness.event(egui::Event::Text(text.into()));
    desk.steps(2);
}

/// What the main composer holds, and the panel's.
fn texts(desk: &mut Desk) -> [String; 2] {
    [desk.app().composer.clone(), panel_text(desk)]
}

fn size(desk: &mut Desk, width: f32) {
    desk.harness.set_size(egui::vec2(width, 900.0));
    desk.steps(4);
}

fn panel(desk: &mut Desk) -> &mut crate::app::Panel {
    desk.app().panel_mut().expect("a panel")
}

/// The key of `navigation.back`, `times` in the next frame.
fn press_back(desk: &mut Desk, times: usize) {
    desk.app().state.config["keybindings"] = json!([
        {"command": "navigation.back", "shortcut": {"key": "b", "altKey": true}}]);
    for _ in 0..times {
        for pressed in [true, false] {
            desk.harness.input_mut().events.push(egui::Event::Key {
                key: egui::Key::B,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::ALT,
            });
        }
    }
}

fn back(desk: &mut Desk, times: usize) {
    press_back(desk, times);
    desk.steps(1);
}

/// However the panel came to hide the main thread, wholly or in part, the thread it shows is the
/// active one: words, digits and Enter are its own.
#[test]
fn the_keys_are_for_the_thread_in_sight() {
    type Way = fn(&mut Desk);
    let ways: [(&str, Way); 11] = [
        ("another thread and back, 360", |desk| {
            size(desk, 360.0);
            desk.select("b");
            desk.select("a");
        }),
        ("another thread and back, 640", |desk| {
            size(desk, 640.0);
            desk.select("b");
            desk.select("a");
        }),
        ("the same thread again", |desk| {
            size(desk, 640.0);
            desk.select("a");
        }),
        ("another thread and back, maximized", |desk| {
            panel(desk).maximized = true;
            desk.steps(3);
            desk.select("b");
            desk.select("a");
        }),
        ("Back", |desk| {
            size(desk, 640.0);
            desk.select("b");
            back(desk, 1);
            desk.steps(3);
        }),
        ("narrowed", |desk| {
            desk.click_composer();
            size(desk, 640.0);
        }),
        ("narrowed to a phone", |desk| {
            desk.click_composer();
            size(desk, 360.0);
        }),
        ("maximized", |desk| {
            desk.click_composer();
            panel(desk).maximized = true;
            desk.steps(3);
        }),
        ("opened", |desk| {
            panel(desk).open = false;
            size(desk, 640.0);
            desk.click_composer();
            panel(desk).open = true;
            desk.steps(3);
        }),
        ("another tab closed", |desk| {
            size(desk, 640.0);
            let tabs = &mut panel(desk).tabs;
            tabs.push(PanelTab::Diff);
            let last = tabs.len() - 1;
            panel(desk).active = last;
            desk.steps(3);
            desk.app().close_panel_tab(last, true);
            desk.steps(3);
        }),
        ("the settings closed", |desk| {
            size(desk, 640.0);
            desk.app().open_settings_page(0);
            desk.steps(3);
            desk.app().settings_page = None;
            desk.steps(3);
        }),
    ];
    for (way, act) in ways {
        for mine in [false, true] {
            let mut desk = two();
            // The question of a thread that is not in sight is there too.
            ask_in(&mut desk, "a", &choice());
            if mine {
                ask_in(&mut desk, "s", &choice());
            }
            desk.commands();
            act(&mut desk);
            assert!(desk.app().main_composer_covered(), "{way}");
            assert_eq!(desk.commands(), [] as [Value; 0], "{way}");
            if mine {
                desk.read();
                desk.type_digit(1);
                desk.wait_for_a_pick();
                let answers = desk.commands_of("runtime-request.respond");
                assert_eq!(answers.len(), 1, "{way}");
                assert_eq!(answers[0]["threadId"], "s", "{way}");
                continue;
            }
            desk.type_digit(1);
            desk.wait_for_a_pick();
            assert_eq!(desk.commands(), [] as [Value; 0], "{way}");
            write(&mut desk, " typed");
            assert_eq!(panel_text(&mut desk), "1 typed", "{way}");
            assert_eq!(desk.app().composer, "", "{way}");
            desk.key(egui::Key::Enter, NONE);
            let sent = command(&mut desk);
            assert_eq!(
                (&sent["threadId"], &sent["text"]),
                (&json!("s"), &json!("1 typed"))
            );
        }
    }
}

/// Under a panel that shows something else than a thread, the hidden one takes no key either; and
/// it has them again once it is back in sight.
#[test]
fn nothing_is_typed_under_another_tab() {
    for maximized in [true, false] {
        let mut desk = desk();
        desk.ask(choice());
        desk.click_composer();
        desk.app().open_subagents();
        panel(&mut desk).maximized = maximized;
        size(&mut desk, if maximized { 1440.0 } else { 360.0 });
        desk.commands();
        desk.type_digit(1);
        desk.wait_for_a_pick();
        assert_eq!(desk.commands(), [] as [Value; 0], "{maximized}");
        panel(&mut desk).open = false;
        desk.read();
        // The first is still down.
        desk.type_digit(2);
        desk.wait_for_a_pick();
        assert_eq!(desk.commands_of("runtime-request.respond").len(), 1);
    }
}

/// In a window where some of the main thread is left in sight, a press there makes it the active
/// one, and one on the window's own buttons or on the sidebar does not.
#[test]
fn a_press_beside_the_panel_chooses_the_main_thread() {
    let mut desk = two();
    desk.app().panel_width = 360.0;
    size(&mut desk, 640.0);
    write(&mut desk, "one ");
    assert_eq!(panel_text(&mut desk), "one ");
    // Between the window's button and the title.
    desk.click_at(egui::pos2(47.0, 26.0));
    write(&mut desk, "two");
    assert_eq!(panel_text(&mut desk), "one two");
    let place = desk.app().composer_rect.expect("some of it is in sight");
    desk.click_at(place.min + egui::vec2(37.0, 25.0));
    write(&mut desk, "to a");
    assert_eq!(desk.app().composer, "to a");
    assert_eq!(panel_text(&mut desk), "one two");
    // Until it is opened again.
    desk.select("a");
    write(&mut desk, "!");
    assert_eq!(panel_text(&mut desk), "one two!");
    // On its conversation too, where no field takes the keyboard.
    desk.click_at(egui::pos2(100.0, 300.0));
    assert!(!desk.app().panel_thread_active());
    write(&mut desk, "?");
    assert_eq!(panel_text(&mut desk), "one two!");
}

/// What gives the keyboard back to the hidden thread, a dialog that closes for one, does not make it
/// the active one.
#[test]
fn a_hidden_thread_does_not_take_the_keyboard() {
    let mut desk = two();
    desk.click_composer();
    let field = desk.app().cite.editor_id.expect("the main field");
    panel(&mut desk).maximized = true;
    desk.steps(3);
    let ctx = desk.harness.ctx.clone();
    ctx.memory_mut(|m| m.request_focus(field));
    desk.steps(3);
    assert!(desk.app().panel_thread_active());
    write(&mut desk, "k");
    assert_eq!(texts(&mut desk), ["", "k"]);
}

/// A key opens the thread that the panel covers, and words come in the same frame: they are not for
/// the thread that is out of sight by the time it is drawn.
#[test]
fn what_is_typed_with_a_shortcut_is_for_the_thread_in_sight() {
    for width in [640.0, 360.0] {
        let mut desk = two();
        size(&mut desk, width);
        desk.select("b");
        desk.click_composer();
        press_back(&mut desk, 1);
        // The key is still down when the word comes.
        let events = &mut desk.harness.input_mut().events;
        events.pop();
        events.push(egui::Event::Text("k".into()));
        desk.steps(3);
        assert_eq!(desk.app().selected.as_deref(), Some("a"));
        assert_eq!(texts(&mut desk), ["", "k"], "{width}");
    }
}

/// The keyboard goes with the keys: a terminal of the hidden thread gives it up too.
#[test]
fn a_terminal_under_the_panel_has_no_keyboard() {
    let mut desk = two();
    desk.app().toggle_terminal_drawer();
    desk.steps(3);
    assert!(desk.app().terminal_focused());
    size(&mut desk, 640.0);
    assert!(!desk.app().terminal_focused());
    write(&mut desk, "k");
    assert_eq!(panel_text(&mut desk), "k");
    // Nor does it take it back when its thread is opened again.
    desk.select("b");
    desk.select("a");
    assert!(!desk.app().terminal_focused());
    write(&mut desk, "k");
    assert_eq!(panel_text(&mut desk), "kk");
}

/// Side by side, the thread that opens has the keys, and widening the window takes them from
/// nobody.
#[test]
fn side_by_side_nothing_changes_hands() {
    let mut desk = two();
    size(&mut desk, 640.0);
    write(&mut desk, "aside");
    size(&mut desk, 1440.0);
    write(&mut desk, "!");
    assert_eq!(panel_text(&mut desk), "aside!");
    desk.select("b");
    desk.select("a");
    write(&mut desk, "main");
    assert_eq!(desk.app().composer, "main");
}

/// The side chat takes the main view and leaves it in one frame: its pane is whole again, and the
/// window rests.
#[test]
fn a_pane_is_back_after_its_thread_came_and_went() {
    for keys in [false, true] {
        let mut desk = two();
        desk.app()
            .in_panel_pane(|app| app.composer = "aside".into());
        if keys {
            desk.select("s");
            desk.select("a");
            back(&mut desk, 2);
        } else {
            desk.app().select_thread(Some("s".into()));
            desk.app().select_thread(Some("a".into()));
        }
        desk.steps(3);
        assert_eq!(desk.app().selected.as_deref(), Some("a"));
        assert!(desk.app().composer_on_screen("s"), "{keys}");
        assert!(desk.shows("Add to chat"), "{keys}");
        assert_eq!(panel_text(&mut desk), "aside", "{keys}");
        let rest = rests(&mut desk);
        assert!(rest > std::time::Duration::from_secs(1), "{keys}: {rest:?}");
    }
}

/// The side chat is ready while the user writes on, or searches: the sentence is not cut, wherever
/// the panel goes.
#[test]
fn the_keyboard_stays_with_who_went_on() {
    let mut desk = desk();
    let first = fork(&mut desk, "/side why?");
    let id = made(&mut desk, &first);
    let sent = command(&mut desk);
    write(&mut desk, "now remove ");
    desk.answer(&sent, None);
    write(&mut desk, "the old file");
    assert_eq!(tabs(&mut desk, "a"), beside(&id));
    assert_eq!(desk.app().composer, "now remove the old file");
    assert_eq!(panel_text(&mut desk), "");
    desk.key(egui::Key::Enter, NONE);
    let sent = command(&mut desk);
    assert_eq!(
        (&sent["threadId"], &sent["text"]),
        (&json!("a"), &json!("now remove the old file"))
    );

    // Typed in the very frame of the answer.
    let mut desk = super::desk();
    let first = fork(&mut desk, "/side why?");
    made(&mut desk, &first);
    let sent = command(&mut desk);
    desk.harness.event(egui::Event::Text("now ".into()));
    desk.answer(&sent, None);
    write(&mut desk, "this");
    assert_eq!(desk.app().composer, "now this");

    // In the thread's search.
    let mut desk = super::desk();
    let first = fork(&mut desk, "/side why?");
    made(&mut desk, &first);
    let sent = command(&mut desk);
    desk.app().open_thread_find();
    desk.steps(3);
    write(&mut desk, "fin");
    desk.answer(&sent, None);
    write(&mut desk, "d");
    assert_eq!(texts(&mut desk), ["", ""]);

    // A click counts as much, an empty side chat too.
    let mut desk = super::desk();
    let first = fork(&mut desk, "/side ");
    desk.click_composer();
    made(&mut desk, &first);
    write(&mut desk, "on");
    assert_eq!(texts(&mut desk), ["on", ""]);

    // Nothing else was done: the keyboard is the side chat's.
    let mut desk = super::desk();
    let first = fork(&mut desk, "/side why?");
    made(&mut desk, &first);
    let sent = command(&mut desk);
    desk.harness
        .event(egui::Event::PointerMoved(egui::pos2(700.0, 300.0)));
    desk.answer(&sent, None);
    assert_eq!(typed_in_panel(&mut desk).as_deref(), Some("k"));

    // Whatever was done while the last one started.
    let mut desk = super::desk();
    let first = fork(&mut desk, "/side why?");
    write(&mut desk, "x");
    made(&mut desk, &first);
    let sent = command(&mut desk);
    desk.answer(&sent, None);
    let next = fork(&mut desk, "/side how?");
    made(&mut desk, &next);
    let sent = command(&mut desk);
    desk.answer(&sent, None);
    assert_eq!(typed_in_panel(&mut desk).as_deref(), Some("k"));
}

/// Nor does the side chat come over a terminal of the panel, which is being typed in though
/// nothing was pressed there.
#[test]
fn a_side_chat_ready_leaves_the_panels_terminal() {
    let mut desk = desk();
    let first = fork(&mut desk, "/side why?");
    let id = made(&mut desk, &first);
    let sent = command(&mut desk);
    desk.app().panels.entry("a".into()).or_default().open = true;
    desk.app().open_terminal_tab();
    desk.steps(3);
    assert!(desk.app().terminal_focused());
    write(&mut desk, "ls");
    desk.answer(&sent, None);
    assert!(desk.app().terminal_focused());
    let (all, shown) = tabs(&mut desk, "a");
    assert_eq!((all, shown), (vec![id], None));
    assert!(desk.shows("Side chat ready"), "{:?}", desk.texts());
}

/// Where the side chat would hide what the user went on with, its tab waits: it is said, and opens
/// from there.
#[test]
fn a_side_chat_ready_does_not_hide_what_is_written() {
    for busy in ["narrow", "maximized", "another tab"] {
        let mut desk = desk();
        if busy == "narrow" {
            size(&mut desk, 640.0);
        }
        if busy == "maximized" {
            desk.app().panels.entry("a".into()).or_default().maximized = true;
            desk.steps(2);
        }
        let first = fork(&mut desk, "/side why?");
        if busy == "another tab" {
            list(&mut desk, used("s", "a"));
            desk.app().open_related_thread("s", None);
            desk.steps(3);
            content(&mut desk, "s", json!({}));
            click_panel_composer(&mut desk);
        }
        write(&mut desk, "half a ");
        let id = made(&mut desk, &first);
        let sent = desk.commands_of("message.dispatch");
        desk.answer(&sent[0], None);
        write(&mut desk, "sentence");
        let written = if busy == "another tab" {
            panel_text(&mut desk)
        } else {
            desk.app().composer.clone()
        };
        assert_eq!(written, "half a sentence", "{busy}");
        let (all, shown) = tabs(&mut desk, "a");
        assert!(all.contains(&id), "{busy}: {all:?}");
        assert_ne!(shown.as_ref(), Some(&id), "{busy}");
        assert!(desk.shows("Side chat ready"), "{busy}: {:?}", desk.texts());
        desk.click("Open");
        desk.steps(3);
        assert_eq!(desk.app().selected.as_deref(), Some("a"), "{busy}");
        assert_eq!(tabs(&mut desk, "a").1.as_ref(), Some(&id), "{busy}");
    }
}

/// The keyboard asked for the side chat is for nobody else: the panel shows another by the time it
/// would be given.
#[test]
fn the_keyboard_is_not_for_another_tabs_thread() {
    let mut desk = two();
    desk.click_composer();
    desk.app().write_in_panel("t");
    desk.steps(3);
    write(&mut desk, "k");
    assert_eq!(texts(&mut desk), ["k", ""]);
    // Nor later, once its own is shown.
    list(&mut desk, used("t", "a"));
    let tabs = &mut panel(&mut desk).tabs;
    tabs.push(PanelTab::Thread { id: "t".into() });
    let last = tabs.len() - 1;
    panel(&mut desk).active = last;
    desk.steps(3);
    write(&mut desk, "k");
    assert_eq!(texts(&mut desk), ["kk", ""]);
}

/// Each command that left with its thread, and the threads whose level of effort changed.
type Asked = (Vec<(String, String)>, Vec<&'static str>);

/// What Ctrl+Y, Ctrl+G and Ctrl+E ask in `desk`: read or unread, a new title and more effort.
fn asked(desk: &mut Desk) -> Asked {
    let bound = |command: &str, key: &str| json!({"command": command, "shortcut": {"key": key, "modKey": true}});
    let config = &mut desk.app().state.config;
    config["keybindings"] = json!([
        bound("thread.toggleRead", "y"),
        bound("thread.regenerateTitle", "g"),
        bound("composer.increaseEffort", "e"),
    ]);
    config["environment"]["capabilities"]["threadTitleRegeneration"] = json!(true);
    let levels = [
        json!({"id": "low", "isDefault": true}),
        json!({"id": "high"}),
    ];
    config["providers"][0]["models"][0]["capabilities"] = json!({"optionDescriptors": [
        {"id": "effort", "type": "select", "options": levels}]});
    desk.steps(2);
    desk.commands();
    for key in [egui::Key::Y, egui::Key::G, egui::Key::E] {
        desk.key(key, egui::Modifiers::CTRL | egui::Modifiers::COMMAND);
    }
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let commands = desk.commands().into_iter();
    let commands = commands.map(|c| (text(&c["type"]), text(&c["threadId"])));
    let commands = commands.collect();
    let chosen = &desk.app().composer_selection;
    let changed = ["a", "s"].into_iter().filter(|id| chosen.contains_key(*id));
    (commands, changed.collect())
}

/// `row`, whose last answer was read.
fn answered(mut row: Value) -> Value {
    row["latestRunId"] = json!("r");
    row["status"] = json!("idle");
    row["latestRunCompletedAt"] = json!(AT);
    row["lastVisitedAt"] = json!(AT);
    row
}

/// The panel shows the changes in place of the thread.
fn to_changes(desk: &mut Desk) {
    let panel = panel(desk);
    panel.tabs.push(PanelTab::Diff);
    panel.active = panel.tabs.len() - 1;
    desk.steps(3);
}

/// `s` is a subagent that its provider runs, pressed.
fn to_native(desk: &mut Desk) {
    let mut native = answered(child("s", "a"));
    native["creationSource"] = json!("provider");
    list(desk, native);
    desk.click_at(egui::pos2(1300.0, 400.0));
}

/// The commands on a thread are for the active one, and for none when it is out of sight: the
/// other never changes behind the user's back. A new title is for the main thread alone.
#[test]
fn a_threads_commands_are_for_the_one_in_sight() {
    type Way = fn(&mut Desk);
    let read = |id: &str| ("thread.mark-unread".to_owned(), id.to_owned());
    let title = ("thread.metadata.update".to_owned(), "a".to_owned());
    let ways: [(&str, Way, Asked); 9] = [
        (
            "main",
            Desk::click_composer,
            (vec![read("a"), title.clone()], vec!["a"]),
        ),
        ("beside", click_panel_composer, (vec![read("s")], vec!["s"])),
        (
            "over",
            |desk| size(desk, 640.0),
            (vec![read("s")], vec!["s"]),
        ),
        (
            "a subagent without a composer",
            to_native,
            (vec![read("s")], vec![]),
        ),
        (
            "the changes beside",
            to_changes,
            (vec![read("a"), title.clone()], vec!["a"]),
        ),
        // Some of the main thread is in sight, its composer is not.
        (
            "the changes over",
            |desk| {
                desk.app().panel_width = 360.0;
                size(desk, 640.0);
                to_changes(desk);
            },
            (vec![read("a"), title], vec![]),
        ),
        (
            "the changes alone",
            |desk| {
                panel(desk).maximized = true;
                to_changes(desk);
            },
            (vec![], vec![]),
        ),
        (
            "under a menu of the other one",
            |desk| {
                click_panel_composer(desk);
                desk.app().open_menu = Some(crate::ui::thread_details::MENU.into());
            },
            (vec![], vec!["s"]),
        ),
        (
            "beside an open menu",
            |desk| {
                desk.click_composer();
                desk.app()
                    .in_panel_pane(|app| app.open_menu = Some("model-picker".into()));
            },
            (vec![], vec!["a"]),
        ),
    ];
    for (way, act, wanted) in ways {
        let mut desk = two();
        list(&mut desk, answered(row("a")));
        list(&mut desk, answered(used("s", "a")));
        act(&mut desk);
        assert_eq!(asked(&mut desk), wanted, "{way}");
    }
}

/// The panel's model picker is followed by the keyboard as the main one is, for its own thread.
#[test]
fn the_panels_picker_takes_the_arrows() {
    let mut desk = two();
    let models = json!([{"slug": "gpt", "name": "GPT"}, {"slug": "next", "name": "Next"}]);
    desk.app().state.config["providers"][0]["models"] = models;
    click_panel_composer(&mut desk);
    desk.app()
        .in_panel_pane(|app| app.open_menu = Some("model-picker".into()));
    desk.steps(3);
    desk.commands();
    desk.key(egui::Key::ArrowDown, NONE);
    desk.key(egui::Key::Enter, NONE);
    let chosen = &desk.app().composer_selection;
    let model = |id: &str| chosen.get(id).map(|chosen| chosen.model.as_str());
    assert_eq!((model("a"), model("s")), (None, Some("next")));
    assert_eq!(desk.commands(), [] as [Value; 0]);
}
