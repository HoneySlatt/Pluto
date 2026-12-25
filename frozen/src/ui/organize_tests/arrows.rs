//! The arrows go through the sidebar's list from the row that has the keyboard, and what is typed
//! elsewhere never moves it.

use egui_kittest::kittest::NodeT;

use super::*;
use crate::ui::sidebar_keys::Kind;

impl Client {
    /// Gives the keyboard to the row or the button that a screen reader calls `name`.
    fn go_to(&mut self, name: &str) {
        self.harness.get_by_label(name).focus();
        self.harness.run_steps(3);
        assert_eq!(self.focused(), name);
    }

    /// What a screen reader calls the control that has the keyboard.
    #[track_caller]
    fn focused(&self) -> String {
        let mut found = self.harness.query_all_by(|node| node.is_focused());
        let node = found.next().expect("something has the keyboard");
        node.accesskit_node().label().unwrap_or_default()
    }

    /// The names that `count` presses of `key` lead to, each seen: a ring around it, whole.
    #[track_caller]
    fn walk(&mut self, key: Key, count: usize) -> Vec<String> {
        let step = |_| {
            self.press(key);
            self.ring();
            self.focused()
        };
        (0..count).map(step).collect()
    }

    /// The ring around the control that has the keyboard, the only one.
    #[track_caller]
    fn ring(&self) -> Rect {
        let shapes = &self.harness.output().shapes;
        let primary = egui::Stroke::new(2.0, crate::theme::primary());
        let rings = shapes.iter().filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(shape) if shape.stroke == primary => {
                Some((shape.rect, clipped.clip_rect))
            }
            _ => None,
        });
        let rings: Vec<_> = rings.collect();
        let [(ring, clip)] = rings[..] else {
            panic!("{rings:?} around {}", self.focused())
        };
        assert!(clip.expand(3.0).contains_rect(ring), "{ring:?} in {clip:?}");
        ring
    }

    fn nothing_has_the_keyboard(&self) -> bool {
        self.harness.ctx.memory(|m| m.focused()).is_none()
    }

    /// The thread in the row that has the keyboard.
    fn in_hand(&mut self) -> Option<String> {
        let threads = self.app().state.threads.clone();
        let app = self.app();
        let mut held = threads.iter().filter(|t| app.holds((Kind::Thread, &t.id)));
        held.next().map(|thread| thread.id.clone())
    }
}

const FIX: &str = "fix the menu, Demo";
const LOGS: &str = "read the logs, Demo";
const TOTALS: &str = "invoice totals, Demo";
const LAYOUT: &str = "invoice layout, Demo";
const INDEX: &str = "search index, Demo";

#[test]
fn the_arrows_go_through_the_lines_shown_and_round_the_ends() {
    let mut client = Client::new();
    client.go_to("Search");
    let down = client.walk(Key::ArrowDown, 8);
    let list = [
        INDEX,
        "Billing",
        TOTALS,
        LAYOUT,
        FIX,
        LOGS,
        "Settled (0)",
        "Search",
    ];
    assert_eq!(down, list);
    assert_eq!(client.walk(Key::ArrowUp, 2), ["Settled (0)", LOGS]);

    // A folded group's rows are passed over, and so are a filtered project's.
    client.go_to("Billing");
    client.press(Key::Enter);
    assert!(!client.shows("invoice totals"));
    assert_eq!(client.walk(Key::ArrowDown, 1), [FIX]);
    assert_eq!(client.walk(Key::ArrowUp, 1), ["Billing"]);
    client.press(Key::Space);
    assert_eq!(client.walk(Key::ArrowDown, 1), [TOTALS]);
    // Left and right stay in the list.
    assert_eq!(client.walk(Key::ArrowRight, 1), [TOTALS]);
    assert_eq!(client.walk(Key::ArrowLeft, 1), [TOTALS]);
}

#[test]
fn a_shelf_opens_from_its_header_and_its_rows_follow() {
    let mut list = threads();
    list.push(thread(
        "done long ago",
        2,
        json!({"settledOverride": "settled",
        "settledAt": "2026-12-01T12:00:00Z"}),
    ));
    list.push(thread(
        "for tomorrow",
        3,
        json!({"snoozedAt": "2026-12-01T12:00:00Z",
        "snoozedUntil": "9999-12-31T23:59:59.000Z"}),
    ));
    let size = Vec2::new(1440.0, 1000.0);
    let mut client = Client::with(size, settings(), capabilities(), list);
    client.go_to("Snoozed (1)");
    assert_eq!(client.walk(Key::ArrowDown, 1), ["Settled (1)"]);
    client.press(Key::Enter);
    assert_eq!(client.focused(), "Settled", "the header keeps the keyboard");
    assert_eq!(client.walk(Key::ArrowDown, 1), ["done long ago, Demo"]);
    client.go_to("Snoozed (1)");
    client.press(Key::Enter);
    let rows = client.walk(Key::ArrowDown, 2);
    assert_eq!(rows, ["for tomorrow, Demo", "Settled"]);
}

#[test]
fn enter_opens_the_row_in_hand_and_twice_does_not_rename_it() {
    let mut client = Client::new();
    client.go_to(LOGS);
    // Closer than the two clicks that rename, in frames of a screen at 60 Hz.
    let start = client.harness.ctx.input(|input| input.time);
    for frame in 1..=20 {
        client.harness.input_mut().time = Some(start + f64::from(frame) / 60.0);
        if frame % 5 == 1 {
            client.harness.get_by_label(LOGS).focus();
        }
        if frame % 5 == 3 {
            client.harness.key_press(Key::Enter);
        }
        client.harness.step();
        assert!(client.app().renaming.is_none(), "frame {frame}");
    }
    assert_eq!(client.app().selected.as_deref(), Some("read the logs"));
    // Two clicks do.
    let row = client.find("read the logs").center();
    for frame in 21..=28 {
        client.harness.input_mut().time = Some(start + f64::from(frame) / 60.0);
        client.harness.event(egui::Event::PointerMoved(row));
        if frame % 4 != 0 {
            client.harness.event(egui::Event::PointerButton {
                pos: row,
                button: PointerButton::Primary,
                pressed: frame % 2 == 1,
                modifiers: Modifiers::NONE,
            });
        }
        client.harness.step();
    }
    assert!(client.app().renaming.is_some());
}

/// Whatever is open over the list, its keys are not those of what is under it.
#[test]
fn a_menu_over_the_list_takes_enter_from_what_is_under_it() {
    const DRAFT: &str = "a letter to nobody, Unsent draft, Demo";
    const NEXT: &str = "Settle thread";
    let mut client = Client::new();
    client.click_named("New thread");
    client.type_text("a letter to nobody");
    client.click("fix the menu");
    client.sent();
    let folds = client.app().thread_group_folds();
    let hold = |client: &mut Client, name: &str| {
        client.go_to(if name == NEXT { LOGS } else { name });
        if name == NEXT {
            client.press(Key::Tab);
            assert_eq!(client.focused(), NEXT);
        }
    };
    let actions = "Group actions for Billing";
    for name in [DRAFT, "Billing", actions, LOGS, NEXT, "Settled (0)"] {
        for menu in ["a list", "fix the menu", "Billing"] {
            hold(&mut client, name);
            match menu {
                "a list" => client.app().open_menu = Some("scope".into()),
                _ => client.menu(menu),
            }
            for key in [Key::Enter, Key::Space] {
                client.press(key);
                let why = format!("{key:?} on {name} under {menu}");
                assert_eq!(client.commands().len(), 0, "{why}");
                let app = client.app();
                assert_eq!(app.selected.as_deref(), Some("fix the menu"), "{why}");
                assert!(!app.settled_expanded, "{why}");
                assert_eq!(app.thread_group_folds(), folds, "{why}");
                let headings = app.organize.heading_menu.is_some();
                assert_eq!(headings, menu == "Billing", "{why}");
            }
            client.app().open_menu = None;
            client.press(Key::Escape);
            assert!(client.app().thread_menu.is_none());
            assert!(client.app().organize.heading_menu.is_none());
        }
        // Without one, each is pressed.
        hold(&mut client, name);
        client.press(Key::Enter);
        let app = client.app();
        let (opened, open) = (app.selected.clone(), app.settled_expanded);
        let changed = opened.as_deref() != Some("fix the menu")
            || open
            || app.thread_group_folds() != folds
            || app.organize.heading_menu.take().is_some();
        assert!(changed || client.commands().len() == 1, "{name}");
        let app = client.app();
        app.settled_expanded = false;
        app.client_settings[FOLDS] = json!(folds);
        app.select_thread(Some("fix the menu".into()));
        client.harness.run_steps(3);
        client.sent();
    }
}

#[test]
fn the_line_in_hand_is_held_by_what_it_is() {
    let mut client = Client::new();
    client.go_to(TOTALS);
    // Its turn starts: it goes to the top of its group, and its group to the top of the list.
    client.thread_becomes("invoice totals", |thread| {
        thread.active_run_id = Some("r".into());
        thread.latest_user_message_at = Some("2026-12-05T10:00:00.000Z".into());
    });
    client.harness.run_steps(3);
    assert_eq!(client.in_hand().as_deref(), Some("invoice totals"));
    let next = client.walk(Key::ArrowDown, 1);
    assert_eq!(next, [LAYOUT], "the next key goes on from where it is now");
}

#[test]
fn the_line_that_leaves_the_list_gives_its_place_to_the_next() {
    let mut client = Client::new();
    client.go_to(LOGS);
    client.thread_becomes("read the logs", |thread| {
        thread.archived_at = Some("2026-12-05T10:00:00Z".into());
    });
    client.harness.run_steps(3);
    assert_eq!(client.focused(), "Settled (0)");
    client.ring();
    client.go_to(FIX);
    client.app().state.threads.clear();
    client.harness.run_steps(4);
    assert!(client.nothing_has_the_keyboard(), "nothing is left to hold");
}

/// Ctrl, Alt and Shift with an arrow are other keys.
#[test]
fn an_arrow_held_with_another_key_moves_nothing() {
    let mut client = Client::new();
    client.go_to(FIX);
    for modifiers in [
        Modifiers::CTRL | Modifiers::COMMAND,
        Modifiers::ALT,
        Modifiers::SHIFT,
    ] {
        for key in [Key::ArrowDown, Key::ArrowUp] {
            client.harness.key_press_modifiers(modifiers, key);
            client.harness.run_steps(3);
            assert_eq!(client.focused(), FIX, "{modifiers:?} and {key:?}");
        }
    }
    assert_eq!(client.walk(Key::ArrowDown, 1), [LOGS]);
}

/// The key that lets go of the list closes nothing else.
#[test]
fn escape_does_one_thing() {
    let mut client = Client::new();
    client.click("read the logs");
    client.go_to(LOGS);
    // What a terminal said, opened from a message.
    let chip = Rect::from_min_size(Pos2::new(900.0, 400.0), Vec2::new(80.0, 20.0));
    let excerpt = json!({"kind": "terminal", "text": "all is well", "terminalLabel": "Terminal 1"});
    client.app().bubble_popover = Some((chip, excerpt));
    client.harness.run_steps(3);
    client.press(Key::Escape);
    assert!(client.nothing_has_the_keyboard());
    assert!(client.app().bubble_popover.is_some(), "it was the list's");
    client.press(Key::Escape);
    assert!(client.app().bubble_popover.is_none());
}

/// The list goes before the line that an arrow led to has the keyboard: it does not take it from
/// what has it when the list is back.
#[test]
fn a_list_that_was_away_holds_no_line() {
    let mut client = Client::new();
    client.click("read the logs");
    client.go_to(FIX);
    client.harness.key_down(Key::ArrowDown);
    client.harness.step();
    client.app().toggle_sidebar();
    client.harness.key_up(Key::ArrowDown);
    client.harness.run_steps(8);
    assert!(!client.shows("fix the menu"));
    let editor = client.app().cite.editor_id.expect("the composer");
    client.harness.ctx.memory_mut(|m| m.request_focus(editor));
    client.app().toggle_sidebar();
    client.harness.run_steps(8);
    assert!(client.shows("fix the menu"));
    assert_eq!(client.in_hand(), None);
    let focused = client.harness.ctx.memory(|m| m.focused());
    assert_eq!(focused, Some(editor));
}

/// Enough threads for the list to scroll, on their own.
fn many() -> Client {
    let list = (0..40).map(|i| thread(&format!("thread {i:02}"), i, json!({})));
    let size = Vec2::new(1440.0, 700.0);
    Client::with(size, settings(), capabilities(), list.collect())
}

#[test]
fn the_list_scrolls_to_the_line_in_hand() {
    let mut client = many();
    client.go_to("thread 39, Demo");
    for i in (0..39).rev() {
        client.press(Key::ArrowDown);
        assert_eq!(client.focused(), format!("thread {i:02}, Demo"));
        client.ring();
    }
    assert_eq!(
        client.walk(Key::ArrowDown, 2),
        ["Settled (0)", "thread 39, Demo"]
    );
}

#[test]
fn keys_pressed_in_one_frame_fall_on_the_line_each_leads_to() {
    let mut client = Client::new();
    client.go_to("Search");
    for key in [Key::ArrowDown, Key::ArrowDown, Key::ArrowDown, Key::Enter] {
        client.harness.key_press(key);
    }
    client.harness.run_steps(4);
    let opened = client.app().selected.clone();
    assert_eq!(opened.as_deref(), Some("invoice totals"));
}

#[test]
fn a_line_that_moves_away_is_followed_and_one_left_behind_is_not() {
    let mut client = many();
    client.go_to("thread 39, Demo");
    // Others start to work, above it.
    for thread in client.app().state.threads.iter_mut().take(20) {
        Arc::make_mut(thread).active_run_id = Some("r".into());
    }
    client.harness.run_steps(4);
    assert_eq!(client.focused(), "thread 39, Demo");
    client.ring();

    // The wheel leaves it behind: the list stays where it was put as it changes, and the keyboard
    // stays on the line.
    let last = client
        .texts()
        .iter()
        .rev()
        .find(|(text, _)| text.starts_with("thread"))
        .unwrap()
        .0
        .clone();
    client.scroll_down(&last);
    let seen = client.texts();
    let seen = seen
        .iter()
        .find(|(text, _)| text.starts_with("thread"))
        .unwrap();
    let (seen, place) = (seen.0.clone(), seen.1.top());
    client.thread_becomes("thread 05", |thread| thread.active_run_id = None);
    client.harness.run_steps(4);
    assert!((client.find(&seen).top() - place).abs() < 84.0);
    assert_eq!(client.in_hand().as_deref(), Some("thread 39"));
    // The next key goes on from it, and shows where.
    client.press(Key::ArrowDown);
    assert_eq!(client.focused(), "thread 38, Demo");
    client.ring();
}

#[test]
fn a_line_out_of_sight_asks_for_no_frame() {
    let mut client = many();
    client.app().terminal_metadata.insert(
        ("thread 39".into(), "t".into()),
        json!({"threadId": "thread 39", "terminalId": "t", "hasRunningSubprocess": true}),
    );
    client.go_to("thread 39, Demo");
    let second = std::time::Duration::from_secs(1);
    let next_frame = |client: &mut Client| {
        client.harness.run_steps(60);
        client.harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
    };
    assert!(next_frame(&mut client) < second, "the badge pulses");
    client.scroll_down("thread 38");
    assert_eq!(client.in_hand().as_deref(), Some("thread 39"));
    // The drafts are saved within the first second, by the machine's clock.
    let deadline = std::time::Instant::now() + 3 * second;
    while next_frame(&mut client) < second {
        assert!(
            std::time::Instant::now() < deadline,
            "it still asks for frames"
        );
        std::thread::sleep(second / 50);
    }
}

#[test]
fn f2_renames_the_thread_in_hand_and_gives_the_keyboard_back() {
    let mut client = Client::new();
    client.go_to(LOGS);
    client.press(Key::F2);
    client
        .harness
        .key_press_modifiers(Modifiers::COMMAND, Key::A);
    client.type_text("logs, read");
    // The arrows are the field's.
    client.press(Key::ArrowDown);
    assert_eq!(client.in_hand().as_deref(), Some("read the logs"));
    client.press(Key::Enter);
    let commands = client.commands();
    let renames: Vec<&Value> = commands.iter().filter(|c| !c["title"].is_null()).collect();
    assert_eq!(renames.len(), 1, "{commands:?}");
    let expected = json!({"type": "thread.metadata.update", "commandId": renames[0]["commandId"],
        "threadId": "read the logs", "title": "logs, read"});
    assert_eq!(*renames[0], expected);
    assert_eq!(client.focused(), LOGS);

    client.press(Key::F2);
    client.press(Key::Escape);
    assert!(client.app().renaming.is_none());
    assert_eq!(client.focused(), LOGS, "a name given up too");
}

#[test]
fn escape_lets_go_of_the_list_once_nothing_else_answers_it() {
    let mut client = Client::new();
    client.select(&["read the logs"]);
    client.go_to(LOGS);
    client.press(Key::Escape);
    assert_eq!(client.selected(), [""; 0]);
    assert_eq!(client.focused(), LOGS, "the selection went first");
    client.press(Key::Escape);
    assert!(client.nothing_has_the_keyboard());
    client.press(Key::ArrowDown);
    assert_eq!(client.in_hand(), None);

    // A menu over the list takes the key, and the arrows do not move what is under it.
    client.menu("fix the menu");
    client.go_to(LOGS);
    assert!(client.app().thread_menu.is_some());
    client.press(Key::ArrowDown);
    assert_eq!(client.focused(), LOGS);
    client.press(Key::Escape);
    assert!(client.app().thread_menu.is_none());
    assert_eq!(client.focused(), LOGS);
}

#[test]
fn a_rows_buttons_are_reached_from_it() {
    let mut list = threads();
    list.push(thread(
        "kept",
        40,
        json!({"pinnedAt": "2026-12-01T12:00:00Z"}),
    ));
    let size = Vec2::new(1440.0, 1000.0);
    let mut client = Client::with(size, settings(), capabilities(), list);
    client.go_to("kept, Demo");
    let buttons = client.walk(Key::Tab, 3);
    assert_eq!(buttons, ["Settle thread", "Snooze thread", "Unpin thread"]);
    // The arrows go on from the row that the button is of.
    assert_eq!(client.walk(Key::ArrowDown, 1), ["Search"]);
    client.walk(Key::ArrowUp, 1);
    client.sent();
    client.walk(Key::Tab, 3);
    client.press(Key::Enter);
    let commands = client.commands();
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert_eq!(commands[0]["type"], "thread.unpin");
    assert_eq!(ids(&commands), ["kept"]);
    // The pin goes, and the row keeps the keyboard.
    client.thread_becomes("kept", |thread| thread.pinned_at = None);
    client.harness.run_steps(3);
    assert_eq!(client.focused(), "kept, Demo");

    // A thread settled from its row is followed to the shelf when it shows there.
    client.app().settled_expanded = true;
    client.go_to(LOGS);
    client.walk(Key::Tab, 1);
    client.press(Key::Enter);
    let commands = client.commands();
    assert_eq!(commands[0]["type"], "thread.settle");
    client.thread_becomes("read the logs", |thread| {
        thread.settled_override = Some("settled".into());
        thread.settled_at = Some("2026-12-05T10:00:00Z".into());
    });
    client.harness.run_steps(3);
    assert_eq!(client.focused(), LOGS);
    assert_eq!(client.walk(Key::Tab, 1), ["Un-settle thread"]);
}

#[test]
fn every_control_of_the_sidebar_shows_when_it_has_the_keyboard() {
    let mut client = Client::new();
    client.go_to("Toggle Sidebar");
    let reached = client.walk(Key::Tab, 6);
    let top = [
        "Code",
        "Chat",
        "New thread",
        "All projects",
        "Add project",
        "Search",
    ];
    assert_eq!(reached, top);
    client.go_to("Settled (0)");
    let footer = client.walk(Key::Tab, 5);
    let controls = ["Settings", "Pull requests", "Issues", "Usage", "New design"];
    assert_eq!(footer, controls);
}

#[test]
fn what_is_typed_after_a_row_opened_is_for_its_thread() {
    for key in [Key::Enter, Key::Space] {
        let mut client = Client::new();
        client.go_to(LOGS);
        client.press(key);
        assert_eq!(client.app().selected.as_deref(), Some("read the logs"));
        assert_eq!(client.in_hand(), None, "{key:?}");
        client.type_text("go on");
        assert_eq!(client.app().composer, "go on", "{key:?}");
    }
    // So it is for a draft's row.
    let mut client = Client::new();
    client.app().select_thread(None);
    client.harness.run_steps(3);
    client.type_text("a letter");
    client.app().select_thread(Some("fix the menu".into()));
    client.harness.run_steps(3);
    client.go_to("a letter, Unsent draft, Demo");
    client.press(Key::Enter);
    client.type_text(" to nobody");
    assert_eq!(client.app().composer, "a letter to nobody");
    // Added to the selection, a row opens nothing: the next one can follow it.
    let mut client = Client::new();
    client.go_to(LOGS);
    let toggle = Modifiers::COMMAND | Modifiers::CTRL;
    client.harness.key_press_modifiers(toggle, Key::Enter);
    client.harness.run_steps(3);
    assert_eq!(client.selected(), ["read the logs"]);
    assert_eq!(client.in_hand().as_deref(), Some("read the logs"));
}

#[test]
fn keys_typed_elsewhere_leave_the_list_alone() {
    let mut client = Client::new();
    client.click("read the logs");
    client.harness.run_steps(4);
    client.type_text("one\ntwo");
    let typing = client.harness.ctx.memory(|m| m.focused());
    assert!(typing.is_some(), "the composer has the keyboard");
    for key in [
        Key::ArrowUp,
        Key::ArrowUp,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::F2,
    ] {
        client.press(key);
        assert_eq!(client.in_hand(), None, "{key:?}");
        assert_eq!(client.harness.ctx.memory(|m| m.focused()), typing);
    }
    assert!(client.app().renaming.is_none());
    assert_eq!(client.app().selected.as_deref(), Some("read the logs"));
}
