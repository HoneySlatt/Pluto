//! What the composer of a thread, and of the side chat beside it, sends while a plan waits: a command
//! of the client's runs, and is never feedback for the agent; after `/clear` the plan is left
//! behind, which the composer says.

use super::super::files_being_read::{answers, pixel, stuck, take_out};
use super::super::large_images::{Folder, drop_all_on, images, wait};
use super::super::work_locally::toasts;
use super::answer_files::press_in as under_files;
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

const WAITS: &str = "Wait for the attachments to be read.";

/// A file that shows is part of what is sent: nothing leaves without it, neither words, nor a command
/// taken for words, nor the plan itself. Taken back, the plan waits as before.
#[test]
fn a_plan_is_not_followed_up_without_a_file_that_shows() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    for (thread, _) in TURNS {
        for words in ["like this", "", "/clear", "/fork", "/usage-limits"] {
            let mut desk = planned();
            drop_all_on(&mut desk, thread, std::slice::from_ref(&file));
            desk.steps(1);
            assert!(desk.shows("Reading…"));
            // What is sent now is a message: the plan's buttons are the other thread's alone.
            let texts = desk.texts();
            let buttons = texts.iter().filter(|(text, _)| text == "Implement");
            assert_eq!(buttons.count(), 1, "{thread}");
            under_files(&mut desk, thread);
            if !words.is_empty() {
                // The space closes the menu.
                write(&mut desk, &format!("{words} "));
            }
            desk.sent();
            desk.key(ENTER, NONE);
            desk.steps(1);
            assert_eq!(desk.commands(), [] as [Value; 0], "{words:?} in {thread}");
            assert_eq!(toasts(&mut desk), [WAITS], "{words:?} in {thread}");
            assert_eq!(text_of(&mut desk, thread).trim(), words);
            assert!(!of(&mut desk, thread, |app| app.fresh_session_armed()));
            assert_eq!(desk.app().page, None);
            take_out(&mut desk, "shot.png");
        }
    }

    for (thread, _) in TURNS {
        let mut desk = planned();
        drop_all_on(&mut desk, thread, std::slice::from_ref(&file));
        desk.steps(1);
        take_out(&mut desk, "shot.png");
        desk.steps(1);
        desk.sent();
        under_files(&mut desk, thread);
        desk.key(ENTER, NONE);
        // The thread leaves plan mode first.
        let mode = command(&mut desk);
        assert_eq!(mode["interactionMode"], "default");
        desk.answer(&mode, None);
        let built = command(&mut desk);
        assert_eq!(built["sourcePlanRef"]["planId"], format!("plan-{thread}"));

        // The readers of the first one, taken back, still wait for it.
        let folder = Folder::new();
        let file = stuck(&folder, "shot.png");
        let mut desk = planned();
        drop_all_on(&mut desk, thread, std::slice::from_ref(&file));
        answers(&file, &pixel());
        wait(&mut desk, |desk| images(desk, thread) == 1);
        under_files(&mut desk, thread);
        write(&mut desk, "like this");
        desk.sent();
        desk.key(ENTER, NONE);
        let stored = desk.requests();
        let image = "assets.persistChatAttachments";
        assert!(
            stored.iter().any(|(_, method, _)| *method == image),
            "it leaves with its picture: {stored:?}"
        );
    }
}

/// A picture that is being pasted does not show yet, and leaves with what is sent all the same.
#[test]
fn a_plan_waits_for_what_is_being_pasted() {
    for (thread, _) in TURNS {
        for words in ["shorter", ""] {
            let mut desk = planned();
            let pasting = of(&mut desk, thread, |app| app.incoming_images.clone());
            press_in(&mut desk, thread);
            if !words.is_empty() {
                write(&mut desk, words);
            }
            desk.sent();
            desk.key(ENTER, NONE);
            desk.steps(1);
            assert_eq!(desk.commands(), [] as [Value; 0], "{words:?} in {thread}");
            assert_eq!(toasts(&mut desk), [WAITS]);
            drop(pasting);
            desk.key(ENTER, NONE);
            assert!(!desk.commands().is_empty(), "{words:?} in {thread}");
        }
    }
}
