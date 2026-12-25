//! The keyboard over the list: one Escape closes one thing, what is on top first, and a group's
//! actions are within reach.

use super::*;

const TWO: [&str; 2] = ["fix the menu", "read the logs"];

/// A client with two threads selected.
fn selecting() -> Client {
    let mut client = Client::new();
    client.select(&TWO);
    client
}

/// Escape closed what was over the list; the next one clears the selection.
#[track_caller]
fn then_the_selection(client: &mut Client) {
    assert_eq!(client.selected(), TWO, "the selection is left alone");
    client.press(Key::Escape);
    assert_eq!(client.selected(), [""; 0]);
}

#[test]
fn escape_closes_a_dialog_before_the_selection_behind_it() {
    let mut client = selecting();
    client.menu("invoice totals");
    client.click("Tags…");
    client.press(Key::Escape);
    assert!(!client.shows("Done"), "the dialog closes first");
    then_the_selection(&mut client);

    let mut client = selecting();
    client.menu("Billing");
    client.click("Edit group");
    client.press(Key::Escape);
    assert!(!client.shows("Save"));
    then_the_selection(&mut client);

    let mut client = selecting();
    client.menu("invoice totals");
    client.scroll_down("Tags…");
    client.click("Delete");
    assert!(client.app().confirm.is_some());
    client.press(Key::Escape);
    assert!(client.app().confirm.is_none());
    then_the_selection(&mut client);

    let mut client = selecting();
    client.app().toggle_palette(crate::ui::palette::View::Root);
    client.harness.run_steps(4);
    assert!(client.shows("Navigate"));
    client.press(Key::Escape);
    assert!(!client.shows("Navigate"));
    then_the_selection(&mut client);
}

#[test]
fn escape_closes_a_menu_before_the_selection_behind_it() {
    let mut client = selecting();
    client.menu("invoice totals");
    client.press(Key::Escape);
    assert!(client.app().thread_menu.is_none());
    then_the_selection(&mut client);

    let mut client = selecting();
    client.menu("Billing");
    client.press(Key::Escape);
    assert!(client.app().organize.heading_menu.is_none());
    then_the_selection(&mut client);

    let mut client = selecting();
    client.menu("fix the menu");
    client.press(Key::Escape);
    assert!(client.app().selection_menu.is_none());
    then_the_selection(&mut client);

    let mut client = selecting();
    client.click("All projects");
    client.press(Key::Escape);
    assert!(client.app().open_menu.is_none());
    then_the_selection(&mut client);

    let mut client = selecting();
    let clock = client.settle_button("fix the menu") - Vec2::new(43.0, 0.0);
    client.button_at(clock, PointerButton::Primary, Modifiers::NONE);
    assert!(client.shows("Indefinitely"));
    client.press(Key::Escape);
    assert!(!client.shows("Indefinitely"));
    then_the_selection(&mut client);

    let mut client = Client::new();
    client.app().start_draft(Some("p".into()));
    client.app().composer = "an idea".into();
    client.app().start_draft(Some("p".into()));
    client.harness.run_steps(4);
    client.select(&TWO);
    client.menu("an idea");
    assert!(client.app().draft_menu.is_some());
    client.press(Key::Escape);
    assert!(client.app().draft_menu.is_none());
    then_the_selection(&mut client);
}

#[test]
fn escape_ends_a_rename_before_the_selection_behind_it() {
    let mut client = selecting();
    client.menu("invoice totals");
    client.click("Rename thread");
    client.press(Key::Escape);
    assert!(client.app().renaming.is_none());
    then_the_selection(&mut client);
}

#[test]
fn escape_gives_up_a_drag_before_the_selection_behind_it() {
    let mut client = selecting();
    let from = client.find("fix the menu").center();
    client.harness.event(egui::Event::PointerMoved(from));
    client.harness.run_steps(2);
    client.harness.event(egui::Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    client.harness.run_steps(1);
    let to = from - Vec2::new(0.0, 60.0);
    client.harness.event(egui::Event::PointerMoved(to));
    client.harness.run_steps(2);
    assert!(client.app().sidebar_drag.is_some());
    client.press(Key::Escape);
    assert!(client.app().sidebar_drag.is_none());
    then_the_selection(&mut client);
}

#[test]
fn escape_gives_up_a_sweep_before_the_selection_behind_it() {
    let mut client = selecting();
    client.start_sweep("fix the menu");
    client.press(Key::Escape);
    assert!(client.app().sidebar_sweep.is_none());
    then_the_selection(&mut client);
    assert!(client.commands().is_empty());
}

/// The window at 720 px, its sidebar open as a sheet.
fn sheet() -> Client {
    let size = Vec2::new(720.0, 1000.0);
    let mut client = Client::with(size, settings(), capabilities(), threads());
    client.app().sidebar_sheet_open = true;
    client.harness.run_steps(4);
    client
}

/// Escape closed what was over the sheet; the next one closes the sheet.
#[track_caller]
fn then_the_sheet(client: &mut Client) {
    assert!(client.app().sidebar_sheet_open, "the sheet stays");
    client.press(Key::Escape);
    assert!(!client.app().sidebar_sheet_open);
}

#[test]
fn escape_closes_what_is_over_the_sheet_before_the_sheet() {
    let mut client = sheet();
    client.menu("invoice totals");
    client.click("Tags…");
    client.press(Key::Escape);
    assert!(!client.shows("Done"));
    then_the_sheet(&mut client);

    let mut client = sheet();
    client.menu("invoice totals");
    client.press(Key::Escape);
    assert!(client.app().thread_menu.is_none());
    then_the_sheet(&mut client);

    let mut client = sheet();
    client.menu("Billing");
    client.press(Key::Escape);
    assert!(client.app().organize.heading_menu.is_none());
    then_the_sheet(&mut client);

    let mut client = sheet();
    client.menu("invoice totals");
    client.click("Rename thread");
    client.press(Key::Escape);
    assert!(client.app().renaming.is_none());
    then_the_sheet(&mut client);

    let mut client = sheet();
    client.click("All projects");
    client.press(Key::Escape);
    assert!(client.app().open_menu.is_none());
    then_the_sheet(&mut client);

    let mut client = sheet();
    client.select(&TWO);
    client.menu("fix the menu");
    client.press(Key::Escape);
    assert!(client.app().selection_menu.is_none());
    assert_eq!(client.selected(), TWO);
    client.press(Key::Escape);
    assert_eq!(client.selected(), [""; 0]);
    then_the_sheet(&mut client);
}

#[test]
fn a_groups_actions_are_reached_by_keyboard() {
    let mut client = Client::new();
    let actions = "Group actions for Billing";
    client.harness.get_by_label("Billing").focus();
    client.harness.run_steps(2);
    let count = client.places("2").len();
    client.press(Key::Tab);
    assert!(client.harness.get_by_label(actions).is_focused());
    assert_eq!(
        client.places("2").len(),
        count - 1,
        "the button takes the count's place"
    );
    client.press(Key::Enter);
    assert!(client.shows("Pin group") && client.shows("Ungroup threads"));
    client.press(Key::Escape);
    assert!(!client.shows("Pin group"));
}

/// Tab until `name` holds the keyboard.
#[track_caller]
fn tab_to(client: &mut Client, name: &str) {
    for _ in 0..20 {
        client.press(Key::Tab);
        if client.harness.get_by_label(name).is_focused() {
            return;
        }
    }
    panic!("Tab never reaches {name}");
}

/// Enter presses the button that holds the keyboard: Cancel cancels, and nothing else answers.
#[test]
fn enter_on_cancel_cancels() {
    let mut client = Client::new();
    let ask = |client: &mut Client| {
        client.app().confirm = Some(crate::ui::thread_menu::Confirm {
            title: "Delete the thread?".into(),
            message: "Its conversation goes.".into(),
            confirm_label: "Delete",
            command: crate::model::command("thread.delete", "fix the menu"),
            more: Vec::new(),
        });
        client.harness.run_steps(3);
        assert!(client.shows("Cancel"));
    };
    ask(&mut client);
    tab_to(&mut client, "Cancel");
    client.press(Key::Enter);
    assert!(client.app().confirm.is_none());
    assert!(client.commands().is_empty(), "the thread is kept");
    ask(&mut client);
    client.press(Key::Enter);
    assert_eq!(client.commands()[0]["type"], "thread.delete");
}

/// In the snooze dialog, Enter sends what is chosen, but presses the button that holds the keyboard.
#[test]
fn enter_snoozes_from_a_field_and_not_from_a_button() {
    let mut client = Client::new();
    let ask = |client: &mut Client| {
        client
            .app()
            .request_custom_snooze(vec!["fix the menu".to_owned()]);
        client.harness.run_steps(3);
    };
    ask(&mut client);
    tab_to(&mut client, "Cancel");
    client.press(Key::Enter);
    assert!(!client.shows("Custom snooze"));
    assert!(client.commands().is_empty(), "nothing is snoozed");
    ask(&mut client);
    client.click("Duration");
    let amount = client.find("2").center();
    client.button_at(amount, PointerButton::Primary, Modifiers::NONE);
    client.type_text("5");
    client.press(Key::Enter);
    assert_eq!(client.commands()[0]["type"], "thread.snooze");
    ask(&mut client);
    client.press(Key::Enter);
    assert_eq!(client.commands()[0]["type"], "thread.snooze");
}

fn delete(thread: &str) -> crate::ui::thread_menu::Confirm {
    crate::ui::thread_menu::Confirm {
        title: "Delete?".into(),
        message: String::new(),
        confirm_label: "Delete",
        command: crate::model::command("thread.delete", thread),
        more: Vec::new(),
    }
}

/// The key that answered a dialog, still held, presses neither the row nor the menu's button that
/// has the keyboard back, whether the composer is there or a page in its place.
#[test]
fn a_key_held_since_a_dialog_presses_nothing() {
    use crate::app::Page;
    const LOGS: &str = "read the logs, Demo";
    let pages = [None, Some(Page::Usage)];
    let cases = pages.into_iter().flat_map(|page| {
        let keys = [Key::Enter, Key::Space].into_iter();
        keys.flat_map(move |key| [LOGS, "Snooze thread"].map(|control| (page, key, control)))
    });
    for (page, key, control) in cases {
        let mut client = Client::new();
        client.app().selected = None;
        client.app().page = page;
        client.harness.run_steps(2);
        client.harness.get_by_label(LOGS).focus();
        client.harness.run_steps(2);
        if control != LOGS {
            client.press(Key::Tab);
            client.press(Key::Tab);
        }
        let acted =
            |client: &mut Client| client.app().selected.is_some() || client.shows("Custom…");
        assert!(!acted(&mut client));
        client.app().confirm = Some(delete("fix the menu"));
        client.harness.run_steps(3);
        tab_to(&mut client, "Cancel");
        let case = format!("{key:?}, {control}, {}", page.is_some());
        for _ in 0..12 {
            client.harness.key_down(key);
            client.harness.run_steps(1);
            assert!(!acted(&mut client), "{case}");
        }
        assert!(client.app().confirm.is_none());
        assert!(client.harness.get_by_label(control).is_focused(), "{case}");
        client.harness.key_up(key);
        client.harness.run_steps(1);
        client.press(key);
        assert!(acted(&mut client), "{case}: pressed anew");
    }
}

/// Once the key that answered a dialog was let go, one held again repeats.
#[test]
fn a_key_held_again_after_a_dialog_repeats() {
    let mut client = Client::new();
    client.app().confirm = Some(delete("fix the menu"));
    client.harness.run_steps(3);
    tab_to(&mut client, "Cancel");
    client.press(Key::Enter);
    assert!(client.app().confirm.is_none());
    client.app().composer_focus.opened();
    client.harness.run_steps(3);
    for _ in 0..3 {
        client
            .harness
            .key_down_modifiers(Modifiers::SHIFT, Key::Enter);
        client.harness.run_steps(1);
    }
    assert_eq!(client.app().composer, "\n\n\n");
}

/// A dialog gives the keyboard back to the row, or to the button of a row, that had it, however it
/// was opened and closed.
#[test]
fn a_dialog_gives_the_keyboard_back_to_the_list() {
    const LOGS: &str = "read the logs, Demo";
    let mut client = Client::new();
    let holds = |client: &Client, name: &str| client.harness.get_by_label(name).is_focused();
    client.harness.get_by_label(LOGS).focus();
    client.harness.run_steps(2);
    client.app().toggle_palette(crate::ui::palette::View::Root);
    client.harness.run_steps(3);
    assert!(!holds(&client, LOGS), "the palette has it");
    client.press(Key::Escape);
    assert!(!client.app().palette.open);
    assert!(holds(&client, LOGS), "after the palette");

    // A menu entry pressed with the pointer takes the keyboard from the button first.
    client.press(Key::Tab);
    client.press(Key::Tab);
    assert!(holds(&client, "Snooze thread"));
    client.press(Key::Enter);
    client.click("Custom…");
    assert!(client.shows("Custom snooze"));
    client.press(Key::Escape);
    assert!(!client.shows("Custom snooze"));
    assert!(holds(&client, "Snooze thread"), "after a menu's dialog");

    // The answer led to a thread, whose composer takes the keyboard.
    client.harness.get_by_label(LOGS).focus();
    client.harness.run_steps(2);
    client.app().toggle_palette(crate::ui::palette::View::Root);
    client.harness.run_steps(3);
    client.type_text("fix the menu");
    client.press(Key::Enter);
    assert_eq!(client.app().selected.as_deref(), Some("fix the menu"));
    client.harness.run_steps(3);
    let editor = client.app().cite.editor_id;
    assert!(editor.is_some() && client.harness.ctx.memory(|m| m.focused()) == editor);

    // The row leaves as the keyboard comes back to it: what has it then is drawn in that very
    // frame, whose widgets a screen reader is told of.
    client.harness.get_by_label(LOGS).focus();
    client.harness.run_steps(2);
    client.app().toggle_palette(crate::ui::palette::View::Root);
    client.harness.run_steps(3);
    client.app().toggle_palette(crate::ui::palette::View::Root);
    let mut closed = 0;
    while client.harness.ctx.memory(|m| m.top_modal_layer().is_some()) {
        client.harness.run_steps(1);
        closed += 1;
        assert!(closed < 5, "the palette closes");
    }
    let threads = &mut client.app().state.threads;
    threads.retain(|thread| thread.id != "read the logs");
    client.harness.run_steps(1);
    let ctx = &client.harness.ctx;
    let focused = ctx.memory(|m| m.focused());
    let drawn = |id| ctx.viewport(|viewport| viewport.this_pass.widgets.get(id).is_some());
    assert!(focused.is_none_or(drawn), "{focused:?}");
}
