//! The tasks that linked machines run for a thread, in its details.

use super::side_by_side::{child, content, list};
use super::subagents_page::{in_sight, merge, picture, place, record};
use super::*;

const LONG: &str = "The build machine of the third floor, beside the window";

/// The task `id`, which runs in the thread `thread` of the machine that calls itself `label`.
fn away(id: &str, thread: &str, label: &str, status: &str, fields: Value) -> Value {
    let child = json!({"environmentId": "e", "threadId": thread, "label": label});
    let own = json!({"id": id, "childThreadId": null, "remoteChild": child, "driver": "remote",
        "origin": "app_owned"});
    merge(record(id, status, fields), own)
}

fn ended(title: &str) -> Value {
    json!({"title": title, "startedAt": "2026-12-01T10:00:00Z",
        "completedAt": "2026-12-01T10:01:01Z"})
}

/// The details of the thread `a`, which sent `tasks` away.
fn details(tasks: Value) -> Desk {
    let mut desk = Desk::new();
    list(&mut desk, child("here", "a"));
    desk.open("a", json!({"subagents": tasks}));
    desk.app().open_menu = Some(crate::ui::thread_details::MENU.into());
    desk.steps(3);
    desk.sent();
    desk
}

fn tasks() -> Value {
    json!([
        away(
            "one",
            "x",
            "Studio",
            "running",
            json!({"title": "Port the parser",
            "startedAt": AT, "completedAt": null})
        ),
        away(
            "two",
            "y",
            LONG,
            "failed",
            ended("Bake the light of the whole level")
        ),
        away(
            "three",
            "z",
            "Studio",
            "completed",
            ended("Subagent: measure")
        ),
        away(
            "four",
            "w",
            "",
            "from_the_future",
            json!({"title": null, "startedAt": null,
            "completedAt": null})
        ),
    ])
}

/// The card asked to be drawn again, for the seconds of what works.
fn ticks(desk: &Desk) -> bool {
    let causes = desk.harness.ctx.repaint_causes();
    causes
        .iter()
        .any(|cause| cause.file.ends_with("thread_details.rs"))
}

#[test]
fn the_details_have_the_tasks_of_linked_machines() {
    let mut desk = details(tasks());
    // The thread that is here, and the one of the other machine that works.
    assert!(desk.shows("Lineage · 1 running"), "{:?}", desk.texts());
    for shown in [
        "Helper here",
        "Port the parser",
        "on Studio",
        "Subagent",
        "on another machine",
        " · Unknown",
        "Previous agents (2)",
    ] {
        assert!(desk.shows(shown), "{shown}: {:?}", desk.texts());
    }
    assert!(ticks(&desk));
    // It has no thread here to open, and the server is asked for none.
    let at = place(&desk, "Port the parser").center();
    desk.click_at(at);
    assert_eq!(desk.app().selected.as_deref(), Some("a"));
    assert_eq!(desk.app().panel_thread(), None);
    assert!(desk.sent().is_empty());

    desk.click("Previous agents (2)");
    desk.steps(2);
    for shown in ["measure", " · 1m 01s", " · Failed"] {
        assert!(desk.shows(shown), "{shown}: {:?}", desk.texts());
    }
    // A long name gives way: how it goes, and what it is, keep their room.
    let texts = desk.texts();
    let machine = texts
        .iter()
        .find(|(text, _)| text.starts_with("on The build"));
    let (_, at) = machine.expect("the machine");
    assert!(at.width() < 140.0);
    let failed = place(&desk, " · Failed");
    assert!(at.right() <= failed.left() + 1.0 && failed.right() < 1440.0 - 8.0);

    // Finished, it goes with the previous ones, and nothing ticks any more.
    let done = away("one", "x", "Studio", "completed", ended("Port the parser"));
    desk.update_of("a", "subagent.updated", done);
    desk.steps(2);
    assert!(desk.shows("Port the parser"), "{:?}", desk.texts());
    assert!(!desk.shows("1 running"));
    assert!(!ticks(&desk));

    // The lineage is hidden with all it has.
    desk.app().client_settings[crate::ui::shown_items::DETAILS] = json!({"lineage": false});
    desk.steps(2);
    assert!(!desk.shows("Port the parser") && !desk.shows("Lineage"));
}

/// A thread whose only relatives are away has a lineage too.
#[test]
fn a_thread_with_only_remote_tasks_shows_them() {
    let mut desk = Desk::new();
    desk.open(
        "b",
        json!({"subagents": [away("one", "x", "Studio", "pending", ended("Wait"))]}),
    );
    desk.app().open_menu = Some(crate::ui::thread_details::MENU.into());
    desk.steps(3);
    assert!(
        desk.shows("Lineage") && desk.shows("Wait"),
        "{:?}",
        desk.texts()
    );
    content(&mut desk, "b", json!({"subagents": []}));
    assert!(!desk.shows("Lineage"));
}

/// Many of them come a page at a time.
#[test]
fn many_tasks_come_a_page_at_a_time() {
    let many = (0..2_000).map(|n| {
        let title = json!({"title": format!("Task {n}")});
        away(
            &format!("n{n}"),
            &format!("x{n}"),
            "Studio",
            "running",
            title,
        )
    });
    let mut desk = details(many.collect());
    let shown = |desk: &Desk| {
        let texts = desk.texts();
        texts.iter().filter(|(text, _)| text == "on Studio").count()
    };
    // The child that is here is the first of the six.
    assert_eq!(shown(&desk), 5);
    desk.click("Show 12 more");
    // Those in view, of the seventeen.
    assert!((6..=17).contains(&shown(&desk)), "{:?}", desk.texts());
}

#[test]
fn the_rows_fit_every_width() {
    for width in [360.0, 720.0, 1440.0] {
        let mut desk = details(tasks());
        desk.click("Previous agents (2)");
        desk.harness.set_size(egui::vec2(width, 900.0));
        desk.steps(3);
        for wanted in ["Port the parser", "on Studio", " · Failed", "measure"] {
            let mut texts = in_sight(&desk).into_iter();
            let whole =
                texts.any(|(text, rect, all)| text == wanted && all && rect.right() < width);
            assert!(whole, "{wanted} at {width}: {:?}", desk.texts());
        }
        picture(&mut desk, "remote-tasks", width);
    }
}
