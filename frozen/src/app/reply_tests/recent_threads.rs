//! The switcher of recent threads: a tap of its keys goes back to the last thread, a hold shows the
//! list, which stays as it was opened until Ctrl comes up.

use egui_kittest::kittest::{NodeT, Queryable};

use super::side_by_side::{list, unlist};
use super::side_chats::two_composers::{press_in, two};
use super::subagents_page::rests;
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

/// Ctrl+Tab and Ctrl+Shift+Tab, as someone binds them in the settings.
fn bind(desk: &mut Desk) {
    let bound = |command: &str, shift: bool| {
        json!({"command": command, "shortcut": {"key": "tab", "ctrlKey": true, "shiftKey": shift},
            "whenAst": {"type": "identifier", "name": "isDesktop"}})
    };
    desk.app().state.config["keybindings"] = json!([
        {"command": "thread.next", "shortcut": {"key": "tab", "ctrlKey": true}},
        bound("thread.recent.next", false),
        bound("thread.recent.previous", true),
        {"command": "thread.recent.next", "shortcut": {"key": "j", "altKey": true}},
    ]);
}

/// Frames short enough to be before or after the list shows.
fn desk() -> Desk {
    let mut desk = Desk::by_steps_of(0.02);
    bind(&mut desk);
    for id in ["c", "d"] {
        list(&mut desk, row(id));
    }
    // `d` was never opened here; `c` was last, before `a`.
    for id in ["b", "c", "a"] {
        desk.select(id);
    }
    desk.sent();
    desk
}

fn hold(desk: &mut Desk, held: egui::Modifiers) {
    desk.harness.event(egui::Event::ModifiersChanged(held));
    desk.steps(1);
}

fn tab(desk: &mut Desk, held: egui::Modifiers) {
    desk.key(egui::Key::Tab, held);
}

fn tap(desk: &mut Desk, held: egui::Modifiers) {
    hold(desk, held);
    tab(desk, held);
    hold(desk, NONE);
    desk.steps(2);
}

fn opened(desk: &mut Desk) -> String {
    desk.app().selected.clone().unwrap_or_default()
}

/// The rows of the list, as a screen reader reads them, and whether each is the chosen one.
fn rows(desk: &Desk) -> Vec<(String, bool)> {
    let rows = desk.harness.query_all_by(|node| node.toggled().is_some());
    let rows = rows.filter_map(|row| {
        let label = row.accesskit_node().label()?;
        let chosen = row.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
        label.contains(" of ").then_some((label, chosen))
    });
    rows.collect()
}

fn highlighted(desk: &Desk) -> Option<String> {
    let rows = rows(desk).into_iter();
    let mut rows = rows.filter(|(_, selected)| *selected);
    let (row, _) = rows.next()?;
    assert!(rows.next().is_none());
    Some(row[..8].to_owned())
}

#[test]
fn a_tap_goes_back_and_forth() {
    let mut desk = desk();
    tap(&mut desk, CTRL);
    assert_eq!(opened(&mut desk), "c");
    tap(&mut desk, CTRL);
    assert_eq!(opened(&mut desk), "a");
    assert!(rows(&desk).is_empty(), "a tap shows nothing");
    // The oldest of those opened here.
    tap(&mut desk, CTRL_SHIFT);
    assert_eq!(opened(&mut desk), "b");
}

fn tab_goes(pressed: bool) -> egui::Event {
    egui::Event::Key {
        key: egui::Key::Tab,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: CTRL,
    }
}

/// Everything in one slow frame, whatever comes up first.
#[test]
fn a_whole_tap_in_one_frame_switches() {
    let held = egui::Event::ModifiersChanged;
    let orders = [
        [held(CTRL), tab_goes(true), tab_goes(false), held(NONE)],
        [held(CTRL), tab_goes(true), held(NONE), tab_goes(false)],
        [held(CTRL), held(NONE), tab_goes(true), tab_goes(false)],
        [tab_goes(true), held(CTRL), tab_goes(false), held(NONE)],
        [tab_goes(true), tab_goes(false), held(CTRL), held(NONE)],
    ];
    for order in orders {
        let mut desk = desk();
        desk.harness.input_mut().events.extend(order.clone());
        desk.steps(1);
        assert_eq!(opened(&mut desk), "c", "{order:?}");
        desk.steps(20);
        assert!(rows(&desk).is_empty(), "nothing is left open: {order:?}");
        assert_eq!(opened(&mut desk), "c", "{order:?}");
    }
}

/// They go there and back, and are not a hold.
#[test]
fn two_taps_in_one_frame_come_back() {
    let held = egui::Event::ModifiersChanged;
    let mut desk = desk();
    let tap = [held(CTRL), tab_goes(true), tab_goes(false), held(NONE)];
    let taps = [tap.clone(), tap].concat();
    desk.harness.input_mut().events.extend(taps);
    desk.steps(20);
    assert_eq!(opened(&mut desk), "a");
    assert!(rows(&desk).is_empty());
}

/// Ctrl came up from another shortcut, then was pressed again: that release is not of this hold.
#[test]
fn a_hold_begins_after_a_release_of_the_same_frame() {
    let held = egui::Event::ModifiersChanged;
    let mut desk = desk();
    hold(&mut desk, CTRL);
    let events = [held(NONE), held(CTRL), tab_goes(true)];
    desk.harness.input_mut().events.extend(events);
    desk.steps(20);
    assert_eq!(opened(&mut desk), "a");
    assert_eq!(highlighted(&desk).as_deref(), Some("Thread c"));
    hold(&mut desk, NONE);
    desk.steps(2);
    assert_eq!(opened(&mut desk), "c");
}

#[test]
fn the_keyboard_lost_in_the_frame_of_the_press_opens_nothing() {
    let held = egui::Event::ModifiersChanged;
    let mut desk = desk();
    let input = desk.harness.input_mut();
    input.events.extend([
        held(CTRL),
        tab_goes(true),
        egui::Event::WindowFocused(false),
    ]);
    input.focused = false;
    desk.steps(20);
    assert_eq!(opened(&mut desk), "a");
    assert!(rows(&desk).is_empty());
}

/// Ctrl released in the same slow frame as the keys: each press counts, in its order.
#[test]
fn presses_faster_than_the_frames_all_count() {
    let mut desk = desk();
    let input = desk.harness.input_mut();
    input.events.push(egui::Event::ModifiersChanged(CTRL));
    for _ in 0..2 {
        input.events.extend([tab_goes(true), tab_goes(false)]);
    }
    input.events.push(egui::Event::ModifiersChanged(NONE));
    desk.steps(5);
    assert_eq!(opened(&mut desk), "b");
}

/// The list shows once held, at once on a second press. It opens nothing before Ctrl comes up.
#[test]
fn a_hold_shows_the_list_until_ctrl_comes_up() {
    let mut desk = desk();
    hold(&mut desk, CTRL);
    tab(&mut desk, CTRL);
    assert!(!desk.shows("Recent threads"));
    desk.steps(12);
    assert!(desk.shows("Recent threads") && desk.shows("Release to open"));
    assert_eq!(rows(&desk).len(), 4);
    assert_eq!(highlighted(&desk).as_deref(), Some("Thread c"));
    assert_eq!(rows(&desk)[0].0, "Thread a, Demo, current, 1 of 4");
    // Held, it waits without a frame, once the text cursor under it no longer blinks.
    rests(&mut desk);
    desk.steps(600);
    let output = desk.harness.output();
    let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(delay > std::time::Duration::from_secs(1), "{delay:?}");

    tab(&mut desk, CTRL);
    assert_eq!(highlighted(&desk).as_deref(), Some("Thread b"));
    tab(&mut desk, CTRL_SHIFT);
    tab(&mut desk, CTRL_SHIFT);
    tab(&mut desk, CTRL_SHIFT);
    assert_eq!(highlighted(&desk).as_deref(), Some("Thread d"), "around");
    assert_eq!(opened(&mut desk), "a");
    hold(&mut desk, NONE);
    desk.steps(2);
    assert_eq!(opened(&mut desk), "d");
    assert!(!desk.shows("Recent threads"));
}

/// Threads that change, arrive or leave meanwhile move no row: each keeps its place by what it is.
#[test]
fn the_list_stays_as_it_was_opened() {
    let mut desk = desk();
    hold(&mut desk, CTRL);
    tab(&mut desk, CTRL);
    tab(&mut desk, CTRL);
    assert_eq!(highlighted(&desk).as_deref(), Some("Thread b"));
    let mut newer = row("d");
    newer["latestUserMessageAt"] = json!("2027-01-01T00:00:00.000Z");
    newer["title"] = json!("Thread D renamed");
    list(&mut desk, newer);
    list(&mut desk, row("e"));
    let places: Vec<String> = rows(&desk).into_iter().map(|(row, _)| row).collect();
    assert!(places[3].starts_with("Thread D renamed"), "{places:?}");
    assert_eq!(places.len(), 4);
    assert_eq!(highlighted(&desk).as_deref(), Some("Thread b"));

    // The one chosen goes away: it is not opened.
    unlist(&mut desk, "b");
    assert_eq!(rows(&desk).len(), 3);
    hold(&mut desk, NONE);
    desk.steps(2);
    assert_eq!(opened(&mut desk), "a");
}

#[test]
fn escape_a_press_outside_or_another_window_opens_nothing() {
    type Way = (&'static str, fn(&mut Desk));
    let ways: [Way; 3] = [
        ("escape", |desk| desk.key(egui::Key::Escape, CTRL)),
        ("outside", |desk| desk.click_at(egui::pos2(20.0, 800.0))),
        ("window", |desk| {
            desk.harness.input_mut().focused = false;
            desk.harness.event(egui::Event::WindowFocused(false));
            desk.steps(1);
            desk.harness.input_mut().focused = true;
        }),
    ];
    for (name, leave) in ways {
        let mut desk = desk();
        desk.click_composer();
        let field = desk.harness.ctx.memory(|m| m.focused());
        assert!(field.is_some());
        hold(&mut desk, CTRL);
        tab(&mut desk, CTRL);
        tab(&mut desk, CTRL);
        assert!(desk.shows("Recent threads"), "{name}");
        leave(&mut desk);
        desk.steps(2);
        assert!(!desk.shows("Recent threads"), "{name}");
        hold(&mut desk, NONE);
        desk.steps(2);
        assert_eq!(opened(&mut desk), "a", "{name}");
        // The keyboard is where it was; a press elsewhere takes it, as it does everywhere.
        let focused = desk.harness.ctx.memory(|m| m.focused());
        let pressed = name == "outside";
        assert_eq!(focused, field.filter(|_| !pressed), "{name}");
    }
}

/// While it is open, the keys are the list's: none writes, sends or stops anything.
#[test]
fn the_keys_reach_nothing_under_the_list() {
    let mut desk = desk();
    desk.app().composer = "a prompt".into();
    desk.click_composer();
    hold(&mut desk, CTRL);
    tab(&mut desk, CTRL);
    desk.key(egui::Key::S, CTRL);
    desk.harness.event(egui::Event::Text("x".into()));
    desk.steps(1);
    desk.key(egui::Key::Enter, CTRL);
    desk.steps(2);
    assert_eq!(opened(&mut desk), "c", "Enter opens");
    assert!(desk.commands().is_empty());
    desk.select("a");
    assert_eq!(desk.app().composer, "a prompt");
}

#[test]
fn a_row_is_chosen_by_a_click() {
    let mut desk = desk();
    hold(&mut desk, CTRL);
    tab(&mut desk, CTRL);
    desk.steps(12);
    let texts = desk.texts();
    let row = texts.iter().rev().find(|(text, _)| text == "Thread d");
    let row = row.expect("the row shows").1.center();
    desk.click_at(row);
    desk.steps(2);
    assert_eq!(opened(&mut desk), "d");
    hold(&mut desk, NONE);
    assert_eq!(opened(&mut desk), "d", "once");
}

/// From a page or a new thread, the first row is the thread left behind.
#[test]
fn from_elsewhere_a_tap_comes_back() {
    let mut desk = desk();
    desk.app().page = Some(crate::app::Page::Usage);
    desk.steps(2);
    tap(&mut desk, CTRL);
    assert_eq!(opened(&mut desk), "a");
    assert_eq!(desk.app().page, None);
    desk.app().start_draft(None);
    desk.steps(2);
    tap(&mut desk, CTRL);
    assert_eq!(opened(&mut desk), "a");
}

/// The release that never came, for the window had lost the keyboard: the next key without Ctrl says
/// it, and is not the list's.
#[test]
fn a_key_without_ctrl_ends_a_hold() {
    let mut desk = desk();
    desk.click_composer();
    hold(&mut desk, CTRL);
    tab(&mut desk, CTRL);
    assert_eq!(opened(&mut desk), "a");
    desk.key(egui::Key::X, NONE);
    assert_eq!(opened(&mut desk), "c");
    assert!(rows(&desk).is_empty());
}

/// Archived by another client while the list is open, the chosen thread is not opened.
#[test]
fn a_thread_archived_meanwhile_is_not_opened() {
    let mut desk = desk();
    hold(&mut desk, CTRL);
    tab(&mut desk, CTRL);
    let mut archived = row("c");
    archived["archivedAt"] = json!(AT);
    list(&mut desk, archived);
    hold(&mut desk, NONE);
    desk.steps(2);
    assert_eq!(opened(&mut desk), "a");
}

/// Those of a tag that the list of threads hides are not brought back by the switcher.
#[test]
fn a_thread_that_a_tag_hides_is_not_in_the_list() {
    let mut desk = desk();
    let mut tagged = row("c");
    tagged["tags"] = json!(["later"]);
    list(&mut desk, tagged);
    tap(&mut desk, CTRL);
    assert_eq!(opened(&mut desk), "c", "before the tag is hidden");
    desk.select("a");
    desk.app().state.config["settings"] =
        json!({"hideTaggedThreads": true, "hiddenThreadTags": ["later"]});
    desk.steps(2);
    tap(&mut desk, CTRL);
    assert_eq!(opened(&mut desk), "b");
}

/// The threads opened on a server are not those of the next one, though it may have their ids.
#[test]
fn another_server_starts_without_recent_threads() {
    let mut desk = desk();
    desk.app().forget_server();
    desk.connect();
    desk.load();
    bind(&mut desk);
    let mut newer = row("d");
    newer["latestUserMessageAt"] = json!("2027-01-01T00:00:00.000Z");
    list(&mut desk, row("c"));
    list(&mut desk, newer);
    desk.select("a");
    tap(&mut desk, CTRL);
    assert_eq!(opened(&mut desk), "d", "the last one used there");
}

/// A key without Ctrl has nothing to hold the list with: it switches at once.
#[test]
fn another_key_switches_at_once() {
    let mut desk = desk();
    desk.key(egui::Key::J, egui::Modifiers::ALT);
    desk.steps(2);
    assert_eq!(opened(&mut desk), "c");
    assert!(!desk.shows("Recent threads"));
}

/// It opens over no dialog, and an archived thread is not in it.
#[test]
fn it_opens_over_no_dialog() {
    let mut desk = desk();
    desk.app().toggle_palette(crate::ui::palette::View::Root);
    desk.steps(2);
    tap(&mut desk, CTRL);
    assert_eq!(opened(&mut desk), "a");
    assert!(desk.app().palette.open);
    desk.key(egui::Key::Escape, NONE);
    unlist(&mut desk, "c");
    tap(&mut desk, CTRL);
    assert_eq!(opened(&mut desk), "b");
}

/// It is the main view's: from a side chat, the thread beside it changes.
#[test]
fn a_side_chat_leaves_the_switcher_to_the_main_view() {
    let mut desk = two();
    bind(&mut desk);
    desk.select("b");
    desk.select("a");
    tap(&mut desk, CTRL);
    assert_eq!(opened(&mut desk), "b");
}

/// Back on the first row, the thread on screen: nothing is opened, and a side chat keeps the keys.
#[test]
fn the_row_of_the_thread_on_screen_changes_nothing() {
    let mut desk = two();
    bind(&mut desk);
    desk.select("b");
    desk.select("a");
    press_in(&mut desk, "s");
    assert!(desk.app().panel_thread_active());
    hold(&mut desk, CTRL);
    tab(&mut desk, CTRL);
    tab(&mut desk, CTRL_SHIFT);
    hold(&mut desk, NONE);
    desk.steps(2);
    assert_eq!(opened(&mut desk), "a");
    assert!(desk.app().panel_thread_active());
}

/// Nothing is bound by default, nor by an older server: the keys are free.
#[test]
fn without_a_binding_nothing_opens() {
    let mut desk = desk();
    desk.app().state.config["keybindings"] = json!([]);
    tap(&mut desk, CTRL);
    assert_eq!(opened(&mut desk), "a");
}
