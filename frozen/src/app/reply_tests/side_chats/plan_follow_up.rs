//! What the composer of a thread, and of the side chat beside it, sends while a plan waits: a command
//! of the client's runs, and is never feedback for the agent; after `/clear` the plan is left
//! behind, which the composer says.

use super::two_composers::{TURNS, box_of, in_plan_mode, of, press_in, text_of, write};
use super::*;

const ENTER: egui::Key = egui::Key::Enter;

/// A plan waits in both threads, after an answer that can be forked, on a server that knows a fresh
/// session and an agent that reports its limits.
pub(super) fn planned() -> Desk {
    let mut desk = in_plan_mode();
    let config = &mut desk.app().state.config;
    config["environment"]["capabilities"]["freshContext"] = json!(true);
    config["providers"][0]["usageLimits"] =
        json!({"windows": [{"kind": "session", "label": "Session", "usedPercent": 40}]});
    desk.app().client_settings["contextWindowMeterEnabled"] = json!(true);
    for thread in ["a", "s"] {
        let item = json!({"id": format!("a-{thread}"), "threadId": thread, "runId": "r1",
            "type": "assistant_message", "ordinal": 1, "status": "completed", "startedAt": AT,
            "updatedAt": AT, "text": "done"});
        desk.update_of(thread, "turn-item.updated", item);
    }
    desk.sent();
    desk
}

/// Writes `command` in the composer of `thread` and sends it by the plan's button, by Enter, or
/// picks it in the menu; what left.
fn send(desk: &mut Desk, thread: &str, command: &str, by: &str) -> Vec<Value> {
    press_in(desk, thread);
    write(desk, command);
    desk.sent();
    match by {
        "Refine" => desk.click("Refine"),
        "Enter" => {
            // The space closes the menu.
            write(desk, " ");
            desk.key(ENTER, NONE);
        }
        _ => desk.key(ENTER, NONE),
    }
    desk.commands()
}

/// The client's commands run, whichever way they are sent.
#[test]
fn a_command_is_no_feedback_on_a_plan() {
    for (thread, _) in TURNS {
        for by in ["Refine", "Enter", "the menu"] {
            let mut desk = planned();
            let sent = send(&mut desk, thread, "/clear", by);
            assert_eq!(sent, [] as [Value; 0], "{by} in {thread}");
            assert!(of(&mut desk, thread, |app| app.fresh_session_armed()));
            assert_eq!(text_of(&mut desk, thread).trim(), "");

            // The context meter gives its place to the plan's buttons: the limits have a page.
            let mut desk = planned();
            let sent = send(&mut desk, thread, "/usage-limits", by);
            assert_eq!(sent, [] as [Value; 0], "{by} in {thread}");
            assert_eq!(desk.app().page, Some(crate::app::Page::Usage));
            assert_eq!(desk.app().usage.metric, 2);
        }
    }
    for by in ["Refine", "Enter", "the menu"] {
        let mut desk = planned();
        let sent = send(&mut desk, "a", "/fork", by);
        assert_eq!(sent.len(), 1, "{by}: {sent:?}");
        assert_eq!(sent[0]["type"], "thread.fork", "{by}");
        assert_eq!(sent[0]["sourceThreadId"], "a");
        assert_eq!(sent[0]["sourcePoint"]["runId"], "r1");
    }
    // A side chat has no fork: said, and the word stays.
    for by in ["Refine", "Enter"] {
        let mut desk = planned();
        let sent = send(&mut desk, "s", "/fork", by);
        assert_eq!(sent, [] as [Value; 0], "{by}");
        assert!(desk.shows("Cannot fork from the last response."));
        assert_eq!(text_of(&mut desk, "s").trim(), "/fork");
    }
}

/// With a fresh session asked, nothing builds the plan any more: the composer promises none, Enter
/// on nothing does nothing, and what is written starts that session.
#[test]
fn a_fresh_session_leaves_the_plan_behind() {
    let says = |desk: &mut Desk, thread: &str, wanted: &str| {
        let place = box_of(desk, thread);
        let texts = desk.texts();
        let mut mine = texts.iter().filter(|(_, at)| place.contains(at.center()));
        mine.any(|(text, _)| text.contains(wanted))
    };
    let builds = "leave this blank to implement it";
    let starts = "Write a message to start a fresh session without this plan";
    for (thread, other) in TURNS {
        let mut desk = planned();
        assert!(says(&mut desk, thread, builds) && says(&mut desk, thread, "Implement"));
        send(&mut desk, thread, "/clear", "the menu");
        assert!(says(&mut desk, thread, starts), "{:?}", desk.texts());
        assert!(!says(&mut desk, thread, builds) && !says(&mut desk, thread, "Implement"));
        assert!(says(&mut desk, other, builds) && !says(&mut desk, other, starts));

        desk.key(ENTER, NONE);
        assert_eq!(desk.commands(), [] as [Value; 0]);
        write(&mut desk, "shorter");
        desk.key(ENTER, NONE);
        let sent = command(&mut desk);
        assert_eq!(
            (&sent["threadId"], &sent["text"], &sent["freshContext"]),
            (&json!(thread), &json!("shorter"), &json!(true))
        );

        // Taken back, the plan can be built again.
        let mut desk = planned();
        send(&mut desk, thread, "/clear", "the menu");
        of(&mut desk, thread, |app| app.keep_session());
        desk.steps(2);
        assert!(says(&mut desk, thread, builds) && says(&mut desk, thread, "Implement"));
    }
}
