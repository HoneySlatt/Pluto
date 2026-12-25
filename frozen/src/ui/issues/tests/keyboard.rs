//! The issues with the keyboard alone.

use eframe::egui::{Key, Vec2};
use serde_json::json;

use super::fake::*;
use crate::app::{Page, PanelTab};
use crate::ui::palette::View;

const SIZE: Vec2 = Vec2::new(1280.0, 800.0);

#[test]
fn the_page_is_walked_from_its_search_to_its_rows() {
    let mut desk = Desk::new(SIZE);
    desk.open_page();
    desk.reach("Search issues");
    // From the left to the right, then down.
    let walked = desk.client.tabs(8);
    assert_eq!(
        walked,
        [
            "Sort issues",
            "Filters",
            "Filter by tracker: All",
            "Refresh issues",
            "New issue",
            "#12 The mill stops 12, Open",
            "#13 The mill stops 13, Open",
            "#5 The mill stops 5, Open",
        ]
    );
}

#[test]
fn an_issue_is_opened_read_and_left_and_its_row_gets_the_keyboard_back() {
    let mut desk = Desk::new(SIZE);
    let body: String = (0..80).map(|n| format!("Paragraph {n}.\n\n")).collect();
    desk.details.insert("#13".into(), json!({"body": body}));
    desk.open_page();
    let row = "#13 The mill stops 13, Open";
    desk.enter_on(row);
    desk.serve();
    desk.client.steps(3);
    // The keyboard is on its text, which it scrolls.
    let text = "Issue #13, The mill stops 13";
    assert_eq!(desk.focused().as_deref(), Some(text));
    assert!(desk.shows("Paragraph 0.") && !desk.shows("Paragraph 79."));
    desk.client.press(Key::PageDown);
    desk.client.steps(3);
    assert!(!desk.shows("The mill stops 13") || !desk.shows("Paragraph 0."));
    desk.client.press(Key::End);
    desk.client.steps(6);
    assert!(desk.shows("Paragraph 79."));
    desk.client.press(Key::Home);
    desk.client.steps(6);
    assert!(desk.shows("Paragraph 0."));
    desk.client.press(Key::Escape);
    desk.client.steps(3);
    assert!(!desk.app().issues.panel);
    assert_eq!(desk.app().page, Some(Page::Issues));
    assert_eq!(desk.focused().as_deref(), Some(row));
}

#[test]
fn in_a_narrow_window_the_issue_covers_the_list_and_gives_it_back() {
    let mut desk = Desk::new(Vec2::new(480.0, 800.0));
    desk.app().sidebar_open = false;
    desk.open_page();
    let row = "#12 The mill stops 12, Open";
    desk.enter_on(row);
    desk.serve();
    desk.client.steps(3);
    assert!(desk.shows("What #12 is about."));
    assert!(!desk.client.has_named(row) && !desk.client.has_named("Search issues"));
    desk.client.press(Key::Escape);
    desk.client.steps(3);
    assert_eq!(desk.focused().as_deref(), Some(row));
}

#[test]
fn the_filters_are_chosen_with_the_arrows() {
    let mut desk = Desk::new(SIZE);
    desk.open_page();
    desk.asked();
    desk.enter_on("Filters");
    assert_eq!(desk.focused().as_deref(), Some("Filters, State: Open"));
    desk.client.press(Key::Enter);
    assert_eq!(desk.focused().as_deref(), Some("State, Open"));
    desk.client.press(Key::ArrowDown);
    desk.client.press(Key::Space);
    assert_eq!(desk.listed()["state"], "closed");
    // Back in the first list, at the row that led here; then to the button.
    desk.client.press(Key::Escape);
    assert_eq!(desk.focused().as_deref(), Some("Filters, State: Closed"));
    desk.client.press(Key::Escape);
    assert_eq!(desk.focused().as_deref(), Some("Filters, 1 set"));
    assert_eq!(desk.app().page, Some(Page::Issues));
}

#[test]
fn a_menu_is_opened_and_closed_by_one_press_each() {
    let mut desk = Desk::new(SIZE);
    desk.open_page();
    desk.asked();
    desk.enter_on("Sort issues");
    assert!(desk.shows("Newest"));
    assert_eq!(desk.asked(), [], "the press that opened it chose nothing");
    // From the button, up is to the last one.
    desk.client.press(Key::ArrowUp);
    desk.client.press(Key::Enter);
    assert_eq!(desk.listed()["sort"], "created");
    assert!(!desk.shows("Newest"));
    assert_eq!(desk.focused().as_deref(), Some("Sort issues"));
}

#[test]
fn the_page_and_a_threads_issues_are_found_in_the_palette() {
    let named = json!({"issues": [link(ENGINE, 12)]});
    let mut desk = Desk::with(SIZE, capabilities(), named);
    desk.app().toggle_palette(View::Root);
    desk.client.steps(2);
    desk.client.type_text("triage");
    desk.client.press(Key::Enter);
    assert_eq!(desk.app().page, Some(Page::Issues));
    // From there, over the page.
    desk.app().toggle_palette(View::Root);
    desk.client.steps(2);
    desk.client.type_text("linked issues");
    desk.client.press(Key::Enter);
    desk.client.steps(2);
    assert_eq!(desk.app().page, None);
    assert!(desk.shows("The mill stops 12") && desk.shows("Linked items"));
}

#[test]
fn what_a_thread_is_linked_to_shows_from_the_palette_whatever_page_is_open() {
    let pull = json!({"host": "github.com", "repository": "ada/engine", "number": 7,
        "url": "https://github.com/ada/engine/pull/7", "source": "manual", "linkedAt": AT,
        "snapshot": {"state": "open", "title": "Turn the mill"}});
    let named = json!({"pullRequests": [pull], "issues": [link(ENGINE, 12)]});
    let mut desk = Desk::with(SIZE, capabilities(), named);
    for entry in ["linked issues", "linked pull requests"] {
        for page in [Page::Issues, Page::PullRequests, Page::Usage] {
            desk.app().page = Some(page);
            desk.client.steps(3);
            assert!(!desk.shows("Turn the mill"), "{entry} on {page:?}");
            desk.app().toggle_palette(View::Root);
            desk.client.steps(2);
            desk.client.type_text(entry);
            desk.client.press(Key::Enter);
            desk.client.steps(2);
            assert_eq!(desk.app().page, None, "{entry} on {page:?}");
            assert!(desk.shows("Turn the mill"), "{entry} on {page:?}");
            assert!(desk.shows("The mill stops 12"), "{entry} on {page:?}");
            desk.app().panel_mut().expect("a thread").open = false;
        }
    }
    // The settings are over the pages, and the palette over them.
    desk.app().open_settings_page(0);
    desk.app().toggle_palette(View::Root);
    desk.client.steps(2);
    desk.client.type_text("linked issues");
    desk.client.press(Key::Enter);
    desk.client.steps(2);
    assert_eq!(desk.app().settings_page, None);
    assert!(desk.shows("Turn the mill"));
}

#[test]
fn a_list_that_opens_by_itself_takes_nobody_off_a_page() {
    let mut desk = Desk::new(SIZE);
    desk.app().client_settings["proactivePanelsEnabled"] = json!(true);
    let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
        "thread": {"id": "t", "projectId": ENGINE, "title": "Mend the mill"}, "updatedAt": AT}});
    desk.app().load_offline_thread(&detail).expect("the thread");
    desk.open_page();
    let pull = json!({"host": "github.com", "repository": "ada/engine", "number": 7,
        "url": "https://github.com/ada/engine/pull/7", "source": "agent", "linkedAt": AT,
        "snapshot": {"state": "open", "title": "Turn the mill"}});
    desk.threads(|threads| threads[0]["pullRequests"] = json!([pull]));
    desk.client.steps(2);
    // It is there for when the page is left.
    assert!(desk.app().panel().tabs == [PanelTab::PullRequests]);
    assert_eq!(desk.app().page, Some(Page::Issues));
    assert!(desk.shows("The mill stops 12"));
}

#[test]
fn a_threads_issues_are_reached_opened_and_taken_off() {
    let named = json!({"issues": [link(ENGINE, 12), link(ENGINE, 13)]});
    let mut desk = Desk::with(SIZE, capabilities(), named);
    desk.app().show_linked_pull_requests();
    desk.client.steps(3);
    desk.serve();
    desk.reach("#13 The mill stops 13, Open");
    let more = desk.client.tabs(1);
    assert_eq!(more, ["More actions"]);
    desk.client.press(Key::Enter);
    assert!(desk.shows("Unlink from thread"));
    assert_eq!(desk.commands().len(), 0);
    desk.client.press(Key::ArrowUp);
    desk.client.press(Key::Enter);
    let commands = desk.commands();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0]["type"], "thread.issue.unlink");
    assert_eq!(commands[0]["key"], "13");
}

#[test]
fn the_list_of_a_thread_is_opened_from_the_panel_under_the_name_of_what_it_holds() {
    let mut desk = Desk::with(SIZE, capabilities(), json!({}));
    let open = |desk: &mut Desk| {
        desk.app().panel_mut().expect("a thread").open = true;
        desk.client.steps(3);
    };
    open(&mut desk);
    assert!(desk.shows("Linked pull requests") && !desk.shows("Linked items"));
    desk.client.press(Key::L);
    assert!(desk.app().panel().tabs.is_empty(), "the thread names none");
    desk.names(json!([link(ENGINE, 12)]));
    assert!(desk.shows("Linked items") && !desk.shows("Linked pull requests"));
    desk.client.press(Key::L);
    desk.client.steps(2);
    // The tab, and what it holds.
    assert!(desk.shows("Linked items") && desk.shows("The mill stops 12"));
}
