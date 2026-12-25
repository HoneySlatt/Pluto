//! What the page says of each state that the server, its trackers and the filters may be in.

use std::time::Duration;

use eframe::egui::{Key, Vec2};
use pluto_core::issues::list::Filters;
use pluto_core::protocol::remote_error;
use serde_json::{Value, json};

use super::fake::*;
use crate::app::Page;

const SIZE: Vec2 = Vec2::new(1280.0, 800.0);

/// What the protocol says of a server without this method.
fn unknown(method: &str) -> String {
    let defect = format!("Unknown request tag: {method}");
    remote_error(&json!({"cause": [{"_tag": "Die", "defect": defect}]}))
}

/// The capabilities, some of which are gone.
fn without(names: &[&str]) -> Value {
    let mut all = capabilities();
    for name in names {
        all.as_object_mut().unwrap().remove(*name);
    }
    all
}

#[test]
fn a_server_without_issues_is_said_so_in_one_line_and_asked_nothing() {
    let mut desk = Desk::with(SIZE, without(&["issues"]), json!({}));
    for _ in 0..3 {
        // The sidebar leads to the page all the same.
        desk.client.click_named("Issues");
        assert_eq!(desk.app().page, Some(Page::Issues));
        assert!(desk.shows("Issues unavailable"));
        assert!(desk.mentions("This server is older and does not read issues."));
        assert!(!desk.client.has_named("Search issues"));
        assert!(!desk.client.has_named("Refresh issues"));
        assert_eq!(desk.asked(), []);
        assert_eq!(desk.client.toasts(), [""; 0]);
        desk.app().page = None;
        desk.client.steps(2);
    }
    desk.app().page = Some(Page::Issues);
    assert!(desk.client.rest() > Duration::from_secs(1));
}

#[test]
fn a_server_that_says_it_has_issues_and_refuses_them_is_asked_once() {
    let mut desk = Desk::new(SIZE);
    desk.refuses.insert("issues.list", unknown("issues.list"));
    desk.open_page();
    assert!(desk.shows("Could not load issues"));
    assert!(!desk.shows("Retry"));
    let lists = |desk: &mut Desk| {
        let requests = desk.requests();
        requests.iter().filter(|one| one.0 == "issues.list").count()
    };
    assert_eq!(lists(&mut desk), 1);
    desk.app().page = None;
    desk.client.steps(2);
    desk.open_page();
    assert_eq!(lists(&mut desk), 0);
}

#[test]
fn it_waits_then_shows_the_issues() {
    let mut desk = Desk::new(SIZE);
    desk.slow = vec!["issues.list"];
    desk.open_page();
    assert!(desk.client.has_named("Loading issues…"));
    // What stands for them does not move: nothing is drawn while the trackers look.
    assert!(desk.client.rest() > Duration::from_secs(1));
    desk.arrive(false);
    assert!(!desk.client.has_named("Loading issues…"));
    assert_eq!(desk.rows(), ["#12", "#13", "#5"]);
    assert!(desk.client.rest() > Duration::from_secs(1));
}

#[test]
fn what_could_not_be_loaded_says_why_and_is_tried_again_on_a_press() {
    let mut desk = Desk::new(SIZE);
    desk.refuses
        .insert("issues.list", "The server is busy.".into());
    desk.open_page();
    assert!(desk.shows("Could not load issues") && desk.shows("The server is busy."));
    // Not by itself.
    desk.asked();
    desk.client.steps(60);
    assert_eq!(desk.asked(), []);
    desk.refuses.clear();
    desk.client.click("Retry");
    assert_eq!(desk.listed()["refresh"], true);
    assert_eq!(desk.rows(), ["#12", "#13", "#5"]);

    // The rows that were read stay when a later reading fails.
    desk.refuses
        .insert("issues.list", "The server is busy.".into());
    desk.client.click_named("Refresh issues");
    desk.serve();
    assert!(desk.shows("The server is busy. Showing the issues that loaded."));
    assert_eq!(desk.rows(), ["#12", "#13", "#5"]);
    desk.refuses.clear();
    desk.client.click("Retry");
    desk.serve();
    assert!(!desk.mentions("Showing the issues that loaded."));
}

#[test]
fn every_project_may_be_hidden_and_shown_again() {
    let mut desk = Desk::new(SIZE);
    desk.open_page();
    desk.client.click_named("Filters");
    desk.asked();
    desk.client.click_named("Projects, All projects");
    desk.client.click_named("Show all");
    desk.client.press(Key::Escape);
    desk.client.press(Key::Escape);
    assert!(desk.shows("Every project is hidden"));
    assert_eq!(desk.asked(), [], "there is nothing to list");
    assert!(desk.client.rest() > Duration::from_secs(1));
    desk.client.click("Show all projects");
    assert_eq!(desk.listed().get("excludeProjectIds"), None);
    assert_eq!(desk.rows(), ["#12", "#13", "#5"]);
}

#[test]
fn no_project_on_a_tracker_is_said() {
    let mut desk = Desk::new(SIZE);
    desk.projects(Vec::clear);
    desk.held.clear();
    desk.open_page();
    assert!(desk.shows("No trackers to read"));
    assert!(desk.shows("Add a project whose remote is on GitHub, GitLab or Forgejo."));
}

#[test]
fn a_tracker_that_cannot_be_read_and_a_project_that_failed_are_said_among_the_others() {
    let mut desk = Desk::new(SIZE);
    let why = "Sign in with glab auth login, then retry.";
    let unusable = json!({"configured": false, "detail": why});
    desk.trackers.insert("gitlab.example".into(), unusable);
    desk.errors = vec![
        json!({"projectId": ENGINE, "projectTitle": "Engine (bob/engine)",
        "message": "HTTP 502"}),
    ];
    desk.open_page();
    assert!(desk.shows(why));
    assert!(desk.shows("Engine (bob/engine): HTTP 502"));
    // The issues of the rest of that tracker are there.
    assert_eq!(desk.rows(), ["#12", "#13"]);
    assert!(!desk.mentions("No issues under these filters."));
    // The tracker that cannot be read is not one to choose.
    desk.client.click_named("Filter by tracker: All");
    desk.asked();
    desk.client.click("GitLab (gitlab.example)");
    assert_eq!(desk.asked(), []);
}

/// Reads the list, which is of no issue: what it says is `trackers` and `errors`.
fn answered(desk: &mut Desk, trackers: Value, errors: Value) {
    desk.slow = vec!["issues.list"];
    desk.app().open_issues();
    desk.client.steps(3);
    desk.serve();
    let (_, key, _) = desk.waiting.remove(0);
    let list = json!({"viewers": {}, "trackers": trackers, "nextCursors": {}, "entries": [],
        "errors": errors});
    desk.answer(&key, Ok(list));
    desk.slow.clear();
}

#[test]
fn a_failure_is_said_though_the_answer_names_no_tracker() {
    let mut desk = Desk::new(SIZE);
    let of_engine = json!({"projectId": ENGINE, "projectTitle": "Engine (bob/engine)",
        "message": "HTTP 502"});
    // One of a later server, that names no project either.
    let of_none = json!({"message": "The trackers are away."});
    answered(&mut desk, json!([]), json!([of_engine, of_none]));
    assert!(desk.shows("Engine (bob/engine): HTTP 502"));
    assert!(desk.shows("The trackers are away."));
    assert!(desk.shows("No trackers to read"));
    assert!(desk.client.rest() > Duration::from_secs(1));
}

#[test]
fn however_many_projects_fail_what_is_under_them_is_reached() {
    let mut desk = Desk::new(SIZE);
    desk.app().issues.cache.narrow(Filters {
        host: Some("gone.example".into()),
        ..Filters::default()
    });
    let github = json!({"tracker": "github", "host": "github.com", "projectCount": 1,
        "configured": true, "detail": null});
    let failed = |n: u32| {
        json!({"projectId": format!("p{n}"), "projectTitle": format!("Project {n}"),
        "message": "HTTP 502"})
    };
    let failures: Value = (0..100).map(failed).collect();
    answered(&mut desk, json!([github]), failures);
    let texts = desk.client.texts();
    let last = texts.iter().find(|one| one.0 == "Project 99: HTTP 502");
    let (_, last) = last.expect("the last failure");
    assert!(last.top() > SIZE.y, "they are higher than the window");
    // The list is made wide again from there.
    desk.enter_on("Show all trackers");
    assert_eq!(desk.listed().get("host"), None);
    assert_eq!(desk.rows(), ["#12", "#13", "#5"]);
}

#[test]
fn a_tracker_with_nothing_to_show_says_which_way() {
    let mut desk = Desk::new(SIZE);
    desk.held.retain(|issue| issue["projectId"] == ENGINE);
    desk.open_page();
    assert_eq!(desk.rows(), ["#12", "#13"]);
    assert!(desk.shows("No issues under these filters."));
    desk.client.click_named("Search issues");
    desk.client.type_text("weather");
    desk.client.press(Key::Enter);
    assert_eq!(desk.listed()["query"], "weather");
    assert_eq!(desk.rows(), [""; 0]);
    assert!(desk.shows("Nothing matches that."));
}

#[test]
fn without_a_connection_what_was_read_stays_and_is_said_to_be_old() {
    let mut desk = Desk::new(SIZE);
    desk.lose_connection();
    desk.open_page();
    assert!(desk.shows("Could not load issues") && desk.shows("The server is not connected."));
    assert!(!desk.shows("Retry"));
    desk.reconnect();
    desk.serve();
    assert_eq!(desk.rows(), ["#12", "#13", "#5"]);
    desk.asked();

    desk.lose_connection();
    assert!(desk.shows("Not connected. This list may be old."));
    assert_eq!(desk.rows(), ["#12", "#13", "#5"]);
    desk.client.click_named("Refresh issues");
    desk.reconnect();
    assert!(!desk.mentions("Not connected."));
    assert_eq!(desk.rows(), ["#12", "#13", "#5"]);
    assert_eq!(
        desk.asked(),
        [],
        "neither by itself, nor for a press of before"
    );
}

#[test]
fn an_answer_that_a_lost_connection_took_is_asked_again() {
    let mut desk = Desk::new(SIZE);
    desk.slow = vec!["issues.list"];
    desk.open_page();
    desk.lose_connection();
    desk.slow.clear();
    desk.reconnect();
    desk.serve();
    assert_eq!(desk.rows(), ["#12", "#13", "#5"]);
}

#[test]
fn another_server_is_shown_nothing_of_the_one_before() {
    let mut desk = Desk::new(SIZE);
    desk.open_page();
    desk.client.click("The mill stops 12");
    desk.slow = vec!["issues.list", "issues.detail"];
    desk.client.click_named("Refresh issues");
    desk.serve();
    let (_, key, _) = desk.waiting.remove(0);
    let late = json!({"viewers": {}, "trackers": [], "nextCursors": {}, "errors": [],
        "entries": [entry(ENGINE, 99)]});
    desk.app().forget_server();
    desk.answer(&key, Ok(late));
    assert!(!desk.mentions("The mill stops 99"));
    assert_eq!(desk.app().issues.opened, None);
    assert_eq!(desk.app().issues.cache.groups(&[]).0.len(), 0);
}

#[test]
fn an_issue_of_a_tracker_without_a_connection_and_one_that_cannot_be_read_are_both_told() {
    let mut desk = Desk::new(SIZE);
    // A later server's: a kind of state and a tracker that this version does not know.
    let linear = json!({"tracker": "linear", "host": "linear.app", "scope": "ENG", "key": "7",
        "displayKey": "ENG-7", "title": "From Linear", "url": "https://linear.app/x/ENG-7",
        "state": {"category": "triage", "name": "Triage"}, "projectId": ENGINE,
        "updatedAt": "2026-11-01T10:00:00Z"});
    desk.slow = vec!["issues.list"];
    desk.open_page();
    let (_, key, _) = desk.waiting.remove(0);
    let list = json!({"viewers": {}, "nextCursors": {}, "errors": [],
        "trackers": [{"tracker": "github", "host": "github.com", "projectCount": 1,
            "configured": true, "detail": null}],
        "entries": [entry(ENGINE, 12), linear, {"key": "no-tracker"}, 7]});
    desk.answer(&key, Ok(list));
    assert!(desk.shows("Linear") && desk.shows("ENG-7") && desk.shows("From Linear"));
    assert!(desk.client.has_named("ENG-7 From Linear, Triage"));
    assert!(desk.shows("2 issues came that this version cannot read."));
}
