//! A thread is read while its conversation is in sight, in the window that has the focus.

use super::side_by_side::{beside, child, list};
use super::subagents_page::merge;
use super::*;
use crate::app::Page;

fn later(minute: u64) -> String {
    format!("2026-12-24T10:{minute:02}:00.000Z")
}

/// The thread's run `minute` ended then, on a server that keeps what was read.
fn answers(minute: u64) -> Value {
    json!({"lastVisitedAt": null, "updatedAt": later(minute), "status": "completed",
        "latestRunId": format!("r{minute}"), "latestRunCompletedAt": later(minute)})
}

/// The threads that the server was told are read, since the last call.
fn read(desk: &mut Desk) -> Vec<(String, String)> {
    let text = |value: &Value| value.as_str().expect("a text").to_owned();
    let visits = desk.commands_of("thread.visit").into_iter();
    let visits = visits.map(|one| (text(&one["threadId"]), text(&one["visitedAt"])));
    visits.collect()
}

fn at(thread: &str, minute: u64) -> (String, String) {
    (thread.to_owned(), later(minute))
}

type Act = fn(&mut Desk);

/// What takes the thread `a` out of sight, and what brings it back.
const OUT_OF_SIGHT: [(&str, Act, Act); 4] = [
    (
        "behind another window",
        |desk| desk.harness.input_mut().focused = false,
        |desk| desk.harness.input_mut().focused = true,
    ),
    (
        "a page",
        |desk| desk.app().page = Some(Page::Usage),
        |desk| desk.app().page = None,
    ),
    (
        "the settings",
        |desk| desk.app().settings_page = Some(0),
        |desk| desk.app().settings_page = None,
    ),
    (
        "the whole panel",
        |desk| {
            let panel = desk.app().panels.entry("a".into()).or_default();
            (panel.open, panel.maximized) = (true, true);
        },
        |desk| desk.app().panels.entry("a".into()).or_default().open = false,
    ),
];

#[test]
fn an_answer_that_nobody_saw_is_read_on_coming_back() {
    for (over, hide, show) in OUT_OF_SIGHT {
        let mut desk = Desk::new();
        list(&mut desk, merge(row("a"), answers(1)));
        assert_eq!(read(&mut desk), [at("a", 1)], "{over}");
        hide(&mut desk);
        desk.steps(2);
        list(&mut desk, merge(row("a"), answers(2)));
        assert_eq!(read(&mut desk), [], "under {over}");
        show(&mut desk);
        desk.steps(2);
        assert_eq!(read(&mut desk), [at("a", 2)], "back from {over}");
        desk.steps(5);
        assert_eq!(read(&mut desk), [], "once");
    }
}

/// One that the user marked unread stays so, wherever they went since.
#[test]
fn a_thread_marked_unread_is_not_read_by_coming_back() {
    for (over, hide, show) in OUT_OF_SIGHT {
        let mut desk = Desk::new();
        list(&mut desk, merge(row("a"), answers(2)));
        assert_eq!(read(&mut desk), [at("a", 2)]);
        let marked = json!({"lastVisitedAt": "2026-12-24T10:01:59.999Z"});
        list(&mut desk, merge(merge(row("a"), answers(2)), marked));
        for act in [hide, show] {
            act(&mut desk);
            desk.steps(2);
        }
        assert_eq!(read(&mut desk), [], "back from {over}");
    }
}

#[test]
fn a_whole_panel_shows_its_thread_and_hides_the_other() {
    let mut desk = beside(child("s", "a"));
    desk.app().panel_mut().expect("a panel").maximized = true;
    desk.steps(3);
    desk.sent();
    list(&mut desk, merge(row("a"), answers(1)));
    list(&mut desk, merge(child("s", "a"), answers(2)));
    assert_eq!(read(&mut desk), [at("s", 2)]);
    desk.app().panel_mut().expect("a panel").maximized = false;
    desk.steps(3);
    assert_eq!(read(&mut desk), [at("a", 1)]);
}

/// The window has the focus, but something else is in it.
#[test]
fn the_open_thread_has_its_notices_while_it_is_hidden() {
    for (over, hide, show) in &OUT_OF_SIGHT[1..] {
        let mut desk = Desk::new();
        desk.app().client_settings["inAppNotificationsEnabled"] = json!(true);
        let ends = |desk: &mut Desk, minute: u64| {
            let works = json!({"status": "running", "latestRunCompletedAt": null});
            list(desk, merge(merge(row("a"), answers(minute)), works));
            list(desk, merge(row("a"), answers(minute)));
            desk.app().toasts.titles().len()
        };
        assert_eq!(ends(&mut desk, 1), 0, "in sight");
        hide(&mut desk);
        desk.steps(2);
        assert_eq!(ends(&mut desk, 2), 1, "under {over}");
        show(&mut desk);
        desk.steps(2);
        assert_eq!(ends(&mut desk, 3), 1, "back from {over}");
    }
}
