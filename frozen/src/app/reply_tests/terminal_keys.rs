//! The keyboard has one owner: a terminal takes it as a field does, keeps the keys its program
//! needs, and gives it up to whatever is clicked, opened or shown in its place.

use super::*;
use crate::app::PanelTab;
use crate::ui::palette::View;
use crate::ui::terminal_drawer::DrawerAction;

/// A place in the middle of the drawer's terminal, clear of its toolbar.
const DRAWER: egui::Pos2 = egui::pos2(700.0, 800.0);

/// The thread `a` with its drawer open.
fn with_a_drawer() -> Desk {
    let mut desk = Desk::new();
    desk.app().toggle_terminal_drawer();
    desk.steps(3);
    desk.sent();
    desk
}

/// What each program was sent since the last call, in one text by terminal.
fn written(desk: &mut Desk) -> Vec<(String, String)> {
    let mut written: Vec<(String, String)> = Vec::new();
    for (_, _, payload) in desk
        .requests()
        .into_iter()
        .filter(|(_, method, _)| *method == "terminal.write")
    {
        let text = |field: &str| payload[field].as_str().expect("text").to_owned();
        let (id, data) = (text("terminalId"), text("data"));
        match written.last_mut().filter(|(last, _)| *last == id) {
            Some((_, all)) => all.push_str(&data),
            None => written.push((id, data)),
        }
    }
    written
}

fn write(desk: &mut Desk, text: &str) {
    desk.harness.event(egui::Event::Text(text.into()));
    desk.steps(2);
}

/// Which terminal has the keyboard, or the composer (""): what is typed goes there and nowhere
/// else.
#[track_caller]
fn keyboard(desk: &mut Desk) -> String {
    desk.app().composer.clear();
    desk.steps(2);
    written(desk);
    write(desk, "x");
    let mut places: Vec<String> = written(desk).into_iter().map(|(id, _)| id).collect();
    if desk.app().composer == "x" {
        places.push(String::new());
    }
    assert_eq!(places.len(), 1, "typed in {places:?}");
    places.remove(0)
}

fn press_with(desk: &mut Desk, event: egui::Event, modifiers: egui::Modifiers) {
    desk.harness.event_modifiers(event, modifiers);
    desk.steps(4);
}

fn copied(desk: &mut Desk, event: egui::Event, modifiers: egui::Modifiers) -> Vec<String> {
    // In one frame, whose output is read: `event_modifiers` takes several in one step.
    let events = &mut desk.harness.input_mut().events;
    events.extend([egui::Event::ModifiersChanged(modifiers), event]);
    let mut copied = Vec::new();
    for _ in 0..4 {
        desk.steps(1);
        desk.harness.event(egui::Event::ModifiersChanged(NONE));
        let commands = &desk.harness.output().platform_output.commands;
        copied.extend(commands.iter().filter_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        }));
    }
    copied
}

#[test]
fn what_is_typed_goes_to_one_place() {
    let mut desk = with_a_drawer();
    assert_eq!(keyboard(&mut desk), "default");
    desk.click_composer();
    assert!(!desk.app().terminal_focused());
    assert_eq!(keyboard(&mut desk), "");
    desk.click_at(DRAWER);
    assert_eq!(keyboard(&mut desk), "default");
    // Neither has it once something else is clicked.
    desk.ask(choice());
    desk.click("Which tests?");
    write(&mut desk, "x");
    assert_eq!(written(&mut desk), []);
}

/// It has the keyboard in its own thread only: here the digits answer, and the paging keys page.
#[test]
fn another_threads_terminal_holds_no_key() {
    let mut desk = Desk::new();
    desk.app().open_terminal_tab();
    desk.app().panel_mut().expect("a panel").open = true;
    desk.steps(3);
    desk.click_composer();
    desk.select("b");
    desk.app().toggle_terminal_drawer();
    desk.steps(3);
    assert_eq!(keyboard(&mut desk), "default");
    desk.select("a");
    assert!(!desk.app().terminal_focused());
    desk.ask(choice());
    desk.steps(3);
    for key in [
        egui::Key::Home,
        egui::Key::End,
        egui::Key::PageUp,
        egui::Key::PageDown,
    ] {
        desk.harness.event(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: NONE,
        });
        desk.steps(1);
        let left = desk.harness.ctx.input(|i| i.key_pressed(key));
        assert!(!left, "{key:?} did not page the timeline");
    }
    assert_eq!(written(&mut desk), []);
    desk.type_digit(1);
    desk.wait_for_a_pick();
    assert_eq!(desk.commands_of("runtime-request.respond").len(), 1);
}

/// The keys egui moves its focus with, or gives it up on, are the program's.
#[test]
fn the_program_has_every_key() {
    let mut desk = with_a_drawer();
    for (key, modifiers, bytes) in [
        (egui::Key::Tab, NONE, "\t"),
        (egui::Key::Tab, egui::Modifiers::SHIFT, "\x1b[Z"),
        (egui::Key::ArrowUp, NONE, "\x1b[A"),
        (egui::Key::ArrowDown, NONE, "\x1b[B"),
        (egui::Key::ArrowRight, NONE, "\x1b[C"),
        (egui::Key::ArrowLeft, NONE, "\x1b[D"),
        (egui::Key::Escape, NONE, "\x1b"),
        (egui::Key::Enter, NONE, "\r"),
        (egui::Key::Home, NONE, "\x1b[H"),
        (egui::Key::PageDown, NONE, "\x1b[6~"),
        (egui::Key::D, egui::Modifiers::CTRL, "\x04"),
    ] {
        desk.key(key, modifiers);
        desk.steps(2);
        let wanted = [("default".to_owned(), bytes.to_owned())];
        assert_eq!(written(&mut desk), wanted, "{key:?}");
        assert!(desk.app().terminal_focused(), "{key:?}");
    }
    press_with(&mut desk, egui::Event::Paste("two\nlines".into()), NONE);
    assert_eq!(written(&mut desk)[0].1, "two\nlines");
    assert_eq!(keyboard(&mut desk), "default");
}

/// The platform gives Ctrl+C and Ctrl+X as a copy and a cut. The program has them, unless there is
/// a selection to copy: then the next Ctrl+C is its own (`surface.ts`).
#[test]
fn ctrl_c_copies_a_selection_or_stops_the_program() {
    use egui::Event::{Copy, Cut};
    let ctrl = egui::Modifiers::CTRL | egui::Modifiers::COMMAND;
    let mut desk = with_a_drawer();
    assert_eq!(copied(&mut desk, Copy, ctrl), [""; 0]);
    assert_eq!(written(&mut desk)[0].1, "\x03");
    press_with(&mut desk, Cut, ctrl);
    assert_eq!(written(&mut desk)[0].1, "\x18");
    // A copy asked for otherwise, or with Shift, never stops a program.
    for modifiers in [NONE, ctrl | egui::Modifiers::SHIFT] {
        press_with(&mut desk, Copy, modifiers);
        press_with(&mut desk, Cut, modifiers);
    }
    assert_eq!(written(&mut desk), []);

    let history = json!({"type": "snapshot",
        "snapshot": {"history": "hello world", "status": "running"}});
    desk.receive(Event::Data(Route::Rpc("term:a\0default".into()), history));
    // Drags over the first word of the first row.
    let row = 900.0 - desk.app().drawers["a"].height + 11.0;
    let left = desk.app().sidebar_width() + 5.0;
    for (x, pressed) in [
        (left, Some(true)),
        (left + 8.0, None),
        (left + 60.0, None),
        (left + 60.0, Some(false)),
    ] {
        let pos = egui::pos2(x, row);
        desk.harness.event(egui::Event::PointerMoved(pos));
        desk.steps(1);
        if let Some(pressed) = pressed {
            desk.harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: NONE,
            });
            desk.steps(1);
        }
    }
    desk.steps(2);
    // The selection's menu has its own keys: Escape closes it, and does not reach the program.
    assert!(desk.shows("Jump to latest"));
    desk.key(egui::Key::Escape, NONE);
    desk.steps(2);
    assert!(!desk.shows("Jump to latest"));
    assert_eq!(written(&mut desk), []);
    let first = copied(&mut desk, Copy, ctrl | egui::Modifiers::SHIFT);
    assert_eq!(first.len(), 1);
    assert!("hello world".contains(&first[0]), "{first:?}");
    assert_eq!(written(&mut desk), []);
    // Shift leaves it selected, and so does Enter, which egui takes for a click.
    desk.key(egui::Key::Enter, NONE);
    assert_eq!(written(&mut desk)[0].1, "\r");
    assert_eq!(copied(&mut desk, Copy, ctrl), first);
    assert_eq!(written(&mut desk), []);
    assert_eq!(copied(&mut desk, Copy, ctrl), [""; 0]);
    assert_eq!(written(&mut desk)[0].1, "\x03");
    // A slow frame: Ctrl is up again by the time it is drawn.
    desk.harness.event(egui::Event::ModifiersChanged(ctrl));
    desk.steps(1);
    let events = &mut desk.harness.input_mut().events;
    events.extend([Copy, egui::Event::ModifiersChanged(NONE)]);
    desk.steps(2);
    assert_eq!(written(&mut desk)[0].1, "\x03");
}

/// Opened, new, split, chosen or left after another one closed, a terminal has the keyboard
/// (`focusActiveDrawerTerminal`); the drawer closed, the composer has it.
#[test]
fn the_drawers_active_terminal_takes_the_keyboard() {
    let mut desk = with_a_drawer();
    let command = |desk: &mut Desk, command: &str| {
        desk.click_composer();
        assert!(desk.app().terminal_command(command));
        desk.steps(3);
        keyboard(desk)
    };
    assert_eq!(command(&mut desk, "terminal.split"), "term-1");
    assert_eq!(command(&mut desk, "terminal.new"), "term-2");
    desk.click("Terminal 1");
    assert_eq!(keyboard(&mut desk), "term-1");
    desk.app()
        .drawer_action("a", DrawerAction::Closed("term-1".into()));
    desk.steps(3);
    assert_eq!(keyboard(&mut desk), "term-2");
    desk.app().toggle_terminal_drawer();
    desk.steps(3);
    assert_eq!(keyboard(&mut desk), "");
    desk.app().toggle_terminal_drawer();
    desk.steps(3);
    assert_eq!(keyboard(&mut desk), "term-2");
    for id in ["term-2", "default"] {
        desk.app()
            .drawer_action("a", DrawerAction::Closed(id.into()));
    }
    desk.steps(3);
    assert_eq!(keyboard(&mut desk), "");
}

#[test]
fn the_panels_terminal_takes_the_keyboard_when_it_shows() {
    let mut desk = Desk::new();
    desk.app().panel_mut().expect("a panel").open = true;
    desk.app().open_terminal_tab();
    desk.steps(3);
    assert_eq!(keyboard(&mut desk), "default");
    desk.click_composer();
    // The toolbar's "Split right".
    desk.click_at(egui::pos2(1354.5, 71.5));
    desk.steps(2);
    assert_eq!(keyboard(&mut desk), "term-1");
    desk.click_composer();
    desk.app().open_terminal_tab();
    desk.steps(3);
    assert_eq!(keyboard(&mut desk), "term-2");
    desk.click("Terminal 1");
    assert_eq!(keyboard(&mut desk), "term-1");
    // Hidden, it holds nothing; shown again, it has the keyboard.
    desk.app().state.config["keybindings"] = json!([{"command": "rightPanel.toggle",
        "shortcut": {"key": "b", "modKey": true, "altKey": true}}]);
    let toggle = egui::Modifiers::CTRL | egui::Modifiers::COMMAND | egui::Modifiers::ALT;
    for (open, holder) in [(false, ""), (true, "term-1")] {
        desk.key(egui::Key::B, toggle);
        desk.steps(3);
        assert_eq!(desk.app().panel_open(), open);
        assert_eq!(desk.app().terminal_focused(), open);
        if !open {
            desk.click_composer();
        }
        assert_eq!(keyboard(&mut desk), holder);
    }
    // Closed, it leaves it to the one that shows in its place, as any tab does.
    desk.app().close_terminal("a", "term-1");
    desk.steps(3);
    assert_eq!(keyboard(&mut desk), "default");
    let panel = desk.app().panel_mut().expect("a panel");
    panel.show(PanelTab::Diff, |tab| *tab == PanelTab::Diff);
    let diff = panel.active;
    desk.steps(3);
    assert!(!desk.app().terminal_focused());
    desk.app().close_panel_tab(diff, true);
    desk.steps(3);
    assert!(desk.app().terminal_focused());
    // A panel's terminal that is only there takes nothing.
    desk.click_composer();
    desk.select("b");
    desk.select("a");
    assert!(matches!(
        desk.app().panel().active_tab(),
        Some(PanelTab::Terminal { .. })
    ));
    assert_eq!(keyboard(&mut desk), "");
}

/// A tap of a touchpad: pressed and released before a frame is drawn.
#[test]
fn a_tap_gives_the_keyboard_to_a_terminal() {
    let mut desk = with_a_drawer();
    desk.click_composer();
    assert_eq!(keyboard(&mut desk), "");
    desk.harness.event(egui::Event::PointerMoved(DRAWER));
    desk.steps(1);
    let button = |pressed| egui::Event::PointerButton {
        pos: DRAWER,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let taps = [button(true), button(false)];
    desk.harness.input_mut().events.extend(taps);
    desk.steps(2);
    assert_eq!(keyboard(&mut desk), "default");
}

/// A thread opened again gives the keyboard to what had it last there, and one never typed in to
/// its open drawer (`restoreFocusOnThreadEnter`).
#[test]
fn a_thread_gives_the_keyboard_back_to_what_had_it() {
    let mut desk = with_a_drawer();
    assert_eq!(keyboard(&mut desk), "default");
    desk.select("b");
    assert!(!desk.app().terminal_focused());
    assert_eq!(keyboard(&mut desk), "");
    desk.select("a");
    assert_eq!(keyboard(&mut desk), "default");
    desk.click_composer();
    desk.steps(1);
    desk.select("b");
    desk.select("a");
    assert_eq!(keyboard(&mut desk), "");

    desk.receive(Event::Data(
        Route::Shell,
        json!({"kind": "thread.updated", "sequence": 2, "location": "active", "thread": row("c")}),
    ));
    // Opened out of sight, a drawer takes nothing, now or later.
    desk.app().open_terminal_drawer("c");
    desk.steps(5);
    assert_eq!(keyboard(&mut desk), "");
    desk.select("c");
    assert_eq!(keyboard(&mut desk), "default");
    assert_eq!(desk.app().selected.as_deref(), Some("c"));
}

/// The launcher's letters are typed when a terminal has the keyboard.
#[test]
fn the_launchers_letters_leave_a_terminal_alone() {
    let mut desk = with_a_drawer();
    desk.app().panel_mut().expect("a panel").open = true;
    desk.steps(3);
    assert!(desk.shows("Open a surface"));
    desk.click_at(egui::pos2(500.0, 800.0));
    let type_t = |desk: &mut Desk| {
        desk.harness.input_mut().events.extend([
            egui::Event::Key {
                key: egui::Key::T,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: NONE,
            },
            egui::Event::Text("t".into()),
        ]);
        desk.steps(3);
    };
    type_t(&mut desk);
    assert_eq!(written(&mut desk), [("default".into(), "t".into())]);
    assert!(desk.app().panel().tabs.is_empty(), "a surface opened");
    // Without it, the letter opens the surface and is typed nowhere.
    desk.click("Open a surface");
    desk.sent();
    type_t(&mut desk);
    assert_eq!(written(&mut desk), []);
    assert_eq!(desk.app().panel().tabs.len(), 1);
}

/// "Close terminal?" is asked with the terminal's own shortcut: Enter answers it, and is neither
/// typed nor sent.
#[test]
fn enter_answers_the_dialog_in_front() {
    let mut desk = with_a_drawer();
    let ask = |desk: &mut Desk| {
        assert!(desk.app().terminal_command("terminal.close"));
        desk.steps(3);
        assert!(desk.shows("Close terminal \"default\"?"));
        desk.sent();
    };
    ask(&mut desk);
    write(&mut desk, "x");
    desk.key(egui::Key::Escape, NONE);
    desk.steps(3);
    assert!(!desk.shows("Close terminal"));
    assert_eq!(written(&mut desk), []);
    assert_eq!(keyboard(&mut desk), "default", "it has the keyboard back");
    ask(&mut desk);
    desk.key(egui::Key::Enter, NONE);
    let sent = desk.requests();
    let methods: Vec<_> = sent.iter().map(|(_, method, _)| *method).collect();
    assert_eq!(methods, ["terminal.close"], "{sent:?}");
    desk.steps(3);
    assert_eq!(keyboard(&mut desk), "");

    // The composer's prompt is not sent either.
    let mut desk = with_a_drawer();
    desk.app().composer = "a prompt".into();
    desk.click_composer();
    ask(&mut desk);
    desk.key(egui::Key::Enter, NONE);
    assert_eq!(desk.commands_of("message.dispatch"), [] as [Value; 0]);
    assert_eq!(desk.app().composer, "a prompt");
    assert!(!desk.app().drawers.contains_key("a"));
}

/// Back from a page that took the thread's place, as when the thread opens.
#[test]
fn a_thread_has_the_keyboard_back_after_a_page() {
    let mut desk = with_a_drawer();
    for holder in ["default", ""] {
        if holder.is_empty() {
            desk.click_composer();
        }
        desk.app().settings_page = Some(0);
        desk.steps(4);
        assert!(!desk.app().terminal_focused());
        desk.app().settings_page = None;
        desk.steps(3);
        assert_eq!(keyboard(&mut desk), holder);
    }
}

/// Making the drawer taller is not leaving its terminal.
#[test]
fn a_resized_drawer_keeps_the_keyboard() {
    let mut desk = with_a_drawer();
    // The part of the handle that is over the chat.
    let edge = 900.0 - desk.app().drawers["a"].height - 2.0;
    for (y, pressed) in [(edge, true), (edge - 40.0, false)] {
        let pos = egui::pos2(700.0, y);
        desk.harness.event(egui::Event::PointerMoved(pos));
        desk.harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: NONE,
        });
        desk.steps(2);
    }
    desk.steps(3);
    assert!(desk.app().drawers["a"].height > 900.0 - edge);
    assert_eq!(keyboard(&mut desk), "default");
}

/// The palette takes the keyboard, and gives it back.
#[test]
fn a_terminal_has_the_keyboard_back_after_the_palette() {
    let mut desk = with_a_drawer();
    // It stays in its thread, whatever opens out of sight.
    desk.app().open_terminal_drawer("b");
    desk.steps(5);
    desk.app().toggle_palette(View::Root);
    desk.steps(3);
    write(&mut desk, "x");
    assert_eq!(desk.app().palette.query, "x");
    desk.key(egui::Key::Escape, NONE);
    desk.steps(3);
    assert!(!desk.app().palette.open);
    assert_eq!(written(&mut desk), []);
    assert_eq!(keyboard(&mut desk), "default");
}

/// A slow frame hands over several presses at once.
#[test]
fn what_follows_a_shortcut_in_the_same_frame_goes_where_it_leads() {
    let mut desk = Desk::new();
    desk.app().state.config["keybindings"] = json!([
        {"command": "commandPalette.toggle", "shortcut": {"key": "k", "modKey": true}}]);
    desk.click_composer();
    desk.steps(3);
    desk.sent();
    let press = |key, modifiers| {
        [true, false].map(|pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
    };
    let events = &mut desk.harness.input_mut().events;
    events.extend(press(
        egui::Key::K,
        egui::Modifiers::COMMAND | egui::Modifiers::CTRL,
    ));
    events.push(egui::Event::Text("open usage".into()));
    events.extend(press(egui::Key::Enter, NONE));
    desk.steps(6);
    assert_eq!(desk.app().composer, "");
    let sent = desk.sent();
    assert!(
        !sent
            .iter()
            .any(|action| matches!(action, Action::Dispatch(_))),
        "a message went to the agent"
    );
    assert_eq!(
        desk.app().page,
        Some(crate::app::Page::Usage),
        "the palette's answer opened"
    );
}

#[test]
fn an_open_terminal_draws_nothing_at_rest() {
    let mut desk = with_a_drawer();
    desk.click_composer();
    desk.steps(5);
    let causes = desk.harness.ctx.repaint_causes();
    assert!(
        !causes.iter().any(|cause| cause.file.contains("terminal")),
        "{causes:?}"
    );
}

#[test]
fn what_is_typed_after_a_click_elsewhere_goes_to_the_composer() {
    let mut desk = Desk::new();
    desk.click_composer();
    // The timeline: nothing there takes text.
    desk.click_at(egui::pos2(900.0, 400.0));
    assert!(desk.harness.ctx.memory(|m| m.focused().is_none()));
    write(&mut desk, "hello");
    assert_eq!(desk.app().composer, "hello");
    // A question's number keys stay its own, with nothing in its field.
    desk.ask(choice());
    desk.click_at(egui::pos2(900.0, 200.0));
    desk.sent();
    desk.key(egui::Key::Num1, NONE);
    desk.steps(20);
    assert_eq!(desk.app().composer, "hello");
    // Under a menu, it goes nowhere.
    let mut desk = Desk::new();
    desk.click("Full access");
    desk.steps(2);
    write(&mut desk, "x");
    assert_eq!(desk.app().composer, "");
}

#[test]
fn the_terminals_button_opens_and_closes_its_drawer() {
    let mut desk = Desk::new();
    // The second of the window's top right buttons.
    let button = egui::pos2(1440.0 - 13.0 - 32.0 - 14.0, 26.0);
    desk.click_at(button);
    assert!(desk.app().drawer_open());
    assert_eq!(keyboard(&mut desk), "default");
    desk.click_at(button);
    assert!(!desk.app().drawer_open());
}

/// A press that opens a dialog, itself or through a menu, takes the keyboard from the composer: it
/// has it back once the dialog closes.
#[test]
fn the_composer_has_the_keyboard_back_after_a_dialog_opened_by_the_pointer() {
    let mut desk = Desk::new();
    desk.click_composer();
    assert_eq!(keyboard(&mut desk), "");
    let field = desk.harness.ctx.memory(|m| m.focused());
    assert!(field.is_some());
    let row = desk.texts();
    let row = row
        .iter()
        .find(|(text, _)| text == "Thread b")
        .expect("the row")
        .1
        .center();
    desk.harness.event(egui::Event::PointerMoved(row));
    desk.steps(1);
    for pressed in [true, false] {
        desk.harness.event(egui::Event::PointerButton {
            pos: row,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: NONE,
        });
    }
    desk.steps(3);
    desk.click("Delete");
    assert!(desk.app().confirm.is_some());
    desk.key(egui::Key::Escape, NONE);
    desk.steps(3);
    assert!(desk.app().confirm.is_none());
    assert_eq!(desk.harness.ctx.memory(|m| m.focused()), field);

    // Given up by a press beside it before the palette opened: it does not have it.
    desk.click_at(egui::pos2(700.0, 300.0));
    assert_eq!(desk.harness.ctx.memory(|m| m.focused()), None);
    desk.app().state.config["keybindings"] = json!([
        {"command": "commandPalette.toggle", "shortcut": {"key": "k", "modKey": true}}]);
    desk.key(
        egui::Key::K,
        egui::Modifiers::COMMAND | egui::Modifiers::CTRL,
    );
    desk.steps(2);
    assert!(desk.app().palette.open);
    desk.key(egui::Key::Escape, NONE);
    desk.steps(3);
    assert!(!desk.app().palette.open);
    assert_eq!(desk.harness.ctx.memory(|m| m.focused()), None);
}
