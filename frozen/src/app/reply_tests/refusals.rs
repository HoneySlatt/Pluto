//! What the server refused, or never answered: the text comes back where it can be read, and the
//! notice says what is known, of the thread it is about.

use super::*;
use crate::protocol::NO_RECEIPT;
use crate::ui::citations::MAX_COMMENT_LENGTH;

/// Thread `a` leaves the list: deleted, or archived.
fn remove_a(desk: &mut Desk) {
    desk.receive(Event::Data(
        Route::Shell,
        json!({"kind": "thread.removed", "sequence": 2, "threadId": "a", "location": "active"}),
    ));
}

/// The new threads being written, the open one aside: their key, text and project.
fn drafts(desk: &mut Desk) -> Vec<(String, String, Option<String>)> {
    let rows = desk.app().draft_rows(None).into_iter();
    rows.map(|row| (row.key, row.preview, row.session.project_id))
        .collect()
}

/// No receipt in time is no refusal: the agent may have the answer. It goes again as long as the
/// question waits.
#[test]
fn an_answer_whose_receipt_is_late_is_not_called_unsent() {
    let mut desk = Desk::new();
    let sent = desk.answer_name("pluto");
    desk.list_again(true);
    desk.answer(&sent, Some(NO_RECEIPT));
    assert!(!desk.shows(NO_RECEIPT), "{:?}", desk.texts());
    assert_eq!(
        desk.commands_of("runtime-request.respond"),
        std::slice::from_ref(&sent)
    );

    for (failure, wanted) in [
        (None, "Your answer may have reached the agent"),
        (
            Some("Refused."),
            "The question ended before your answer was sent",
        ),
    ] {
        let mut desk = Desk::new();
        let sent = desk.answer_name("pluto");
        match failure {
            Some(failure) => {
                desk.answer(&sent, Some(failure));
                assert!(desk.shows(failure));
            }
            None => {
                desk.list_again(false);
                desk.answer(&sent, Some(NO_RECEIPT));
                assert_eq!(
                    desk.commands_of("runtime-request.respond"),
                    [] as [Value; 0]
                );
            }
        }
        desk.question_is("resolved");
        assert_eq!(desk.app().composer, "pluto");
        assert!(desk.shows(wanted), "{failure:?}: {:?}", desk.texts());
    }
}

/// It goes again, as it was, and says nothing of it; its text comes back when it is refused.
#[test]
fn a_message_whose_receipt_is_late_is_not_called_unsent() {
    let mut desk = Desk::new();
    desk.send("for a");
    let sent = desk.commands_of("message.dispatch");
    desk.answer(&sent[0], Some(NO_RECEIPT));
    assert!(!desk.shows("Message not sent"));
    assert!(!desk.shows("Your text is back"), "{:?}", desk.texts());
    assert_eq!(desk.app().composer, "");
    assert_eq!(desk.commands_of("message.dispatch"), sent);
    desk.answer(&sent[0], Some("Refused."));
    assert!(desk.shows("Message not sent"));
    assert!(desk.shows("Refused. Your text is back in the composer."));
    assert_eq!(desk.app().composer, "for a");

    let mut desk = Desk::new();
    desk.app().start_draft(Some("p".into()));
    desk.steps(2);
    desk.send("a new task");
    let launch = desk.requests();
    let launch = launch.iter().find(|(key, ..)| key.starts_with("launch:"));
    let launch = launch.expect("a launch").clone();
    let route = Route::Rpc(launch.0.clone());
    desk.receive(Event::Failed(route.clone(), NO_RECEIPT.into()));
    assert!(!desk.shows("Could not start the thread"));
    assert!(!desk.shows(NO_RECEIPT), "{:?}", desk.texts());
    assert!(!desk.requests().contains(&launch), "it may be under way");
    desk.drop_connection();
    assert!(!desk.shows("Could not start the thread"));
    assert!(desk.requests().contains(&launch), "the same launch again");
    desk.receive(Event::Failed(route, "Refused.".into()));
    assert!(desk.shows("Could not start the thread"));
    assert_eq!(desk.app().composer, "a new task");
}

/// The thread may have been rewound: its prompt comes back, as when the connection drops.
#[test]
fn a_rewind_whose_receipt_is_late_gives_its_prompt_back() {
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click("Revert and keep changes");
    let sent = desk.commands_of("checkpoint.rollback");
    desk.answer(&sent[0], Some(NO_RECEIPT));
    assert!(!desk.app().rewinding());
    assert_eq!(desk.app().composer, "prompt of a");
    assert!(desk.shows("Your text is back in the composer."));
    // What the server wrote on the thread, had it taken it, is still told.
    desk.open(
        "a",
        json!({"thread": {"id": "a", "rollbackFailure":
            {"requestId": sent[0]["commandId"], "message": "Nothing to rewind."}}}),
    );
    assert!(desk.shows("Nothing to rewind."), "{:?}", desk.texts());
}

/// Its thread is gone, open or not when it went: the message is in a new thread of its project.
#[test]
fn a_message_refused_after_its_thread_went_is_a_draft_of_its_project() {
    for left in [true, false] {
        let mut desk = Desk::new();
        desk.send("for a");
        let sent = desk.commands_of("message.dispatch");
        if left {
            desk.select("b");
        }
        remove_a(&mut desk);
        assert_eq!(drafts(&mut desk), [], "nothing came back yet");
        desk.answer(&sent[0], Some("Refused."));
        assert!(!desk.shows("Open thread"));
        assert!(
            desk.shows("Your text is back in a new draft of “Demo”, in the Code sidebar."),
            "{:?}",
            desk.texts()
        );
        let kept = drafts(&mut desk);
        assert_eq!(kept.len(), 1, "{kept:?}");
        let (key, text, project) = &kept[0];
        assert_eq!(
            (text.as_str(), project.as_deref()),
            ("for a", Some("p")),
            "left: {left}"
        );
        desk.app().open_draft_session(key);
        assert_eq!(desk.app().composer, "for a");
    }
}

/// Several things on their way share the draft; what the server takes leaves none behind.
#[test]
fn a_thread_that_went_leaves_one_draft_at_most() {
    let mut desk = Desk::new();
    desk.send("one");
    desk.send("two");
    let sent = desk.commands_of("message.dispatch");
    assert_eq!(sent.len(), 2);
    desk.select("b");
    remove_a(&mut desk);
    desk.answer(&sent[0], Some("Refused."));
    desk.answer(&sent[1], Some("Refused."));
    let kept = drafts(&mut desk);
    assert_eq!(kept.len(), 1, "{kept:?}");
    let key = kept[0].0.clone();
    desk.app().open_draft_session(&key);
    assert_eq!(desk.app().composer, "one\n\ntwo");

    let mut desk = Desk::new();
    desk.send("taken");
    let sent = desk.commands_of("message.dispatch");
    remove_a(&mut desk);
    desk.answer(&sent[0], None);
    assert_eq!(drafts(&mut desk), []);

    // The connection drops, or a rewind waits.
    let mut desk = Desk::new();
    desk.ask_rewind("a");
    desk.click("Revert and keep changes");
    desk.select("b");
    remove_a(&mut desk);
    desk.drop_connection();
    assert!(desk.shows("Your text is back in a new draft of “Demo”, in the Code sidebar."));
    assert_eq!(drafts(&mut desk)[0].1, "prompt of a");
}

/// Archived, then back in the list before the server refused: the thread has its message.
#[test]
fn a_thread_that_came_back_has_its_message() {
    let mut desk = Desk::new();
    desk.send("for a");
    let sent = desk.commands_of("message.dispatch");
    desk.select("b");
    remove_a(&mut desk);
    desk.receive(Event::Data(
        Route::Shell,
        json!({"kind": "thread.updated", "sequence": 3, "location": "active", "thread": row("a")}),
    ));
    desk.answer(&sent[0], Some("Refused."));
    assert!(desk.shows("Your text is back in “Thread a”."));
    assert_eq!(drafts(&mut desk), []);
    desk.select("a");
    assert_eq!(desk.app().composer, "for a");
}

/// It cannot be saved in its citation: it stays open there, as long as it is
/// (`closeCitationForHiddenThread`).
#[test]
fn a_comment_that_is_too_long_waits_for_its_thread() {
    let mut desk = Desk::new();
    let long = format!("{} end", "x".repeat(MAX_COMMENT_LENGTH));
    commenting(&mut desk, &long);
    let citation = desk.app().composer.clone();
    assert!(desk.shows("Shorten comment"));
    desk.select("b");
    assert!(!desk.shows("Shorten comment"));
    desk.app().composer = citation.clone();
    desk.steps(3);
    assert!(!desk.shows("Shorten comment"), "it is not b's");
    desk.select("a");
    assert_eq!(desk.app().composer, citation);
    assert!(desk.shows("Shorten comment"));
    assert!(desk.shows(&long));
    // A draft thrown away takes its comment with it.
    desk.app().start_draft(Some("p".into()));
    commenting(&mut desk, &long);
    let key = desk.app().draft_key.clone();
    desk.app().discard_draft_session(&key);
    desk.app().composer = citation;
    desk.steps(3);
    assert!(!desk.shows("Shorten comment"));
}

/// Sent with a comment that is too long open, a message is refused: the comment is back too, on
/// its own citation.
#[test]
fn a_refused_message_has_its_comment_back() {
    for (written, index) in [("", 0), ("@notes.txt meanwhile", 1)] {
        let mut desk = Desk::new();
        let long = "x".repeat(MAX_COMMENT_LENGTH + 1);
        commenting(&mut desk, &long);
        let text = desk.app().composer.clone();
        let held = desk.app().take_composer();
        desk.app().hold_sent("command:c".into(), "a".into(), held);
        desk.app().composer = written.into();
        desk.steps(3);
        assert!(!desk.shows("Shorten comment"));
        assert!(desk.app().give_back("command:c"));
        desk.steps(3);
        assert!(desk.app().composer.ends_with(&text));
        assert!(desk.shows("Shorten comment"), "{written:?}");
        let comment = desk.app().cite.comment.as_ref();
        assert_eq!(comment.map(|comment| comment.index), Some(index));
    }
}

/// The server owes nothing for a search that was stopped: no record of it stays.
#[test]
fn a_stopped_search_leaves_no_record() {
    let mut desk = Desk::new();
    desk.app().open_thread_find();
    let mut owed = Vec::new();
    for query in ["parser", "lexer", "", "tokens"] {
        desk.app().find.query = query.into();
        // Past the pause in typing.
        for _ in 0..100 {
            desk.steps(1);
        }
        let asked = desk.app().replies.asked.keys();
        owed.push(asked.filter(|key| key.starts_with("thread-find")).count());
    }
    desk.app().close_thread_find();
    let asked = desk.app().replies.asked.keys();
    owed.push(asked.filter(|key| key.starts_with("thread-find")).count());
    assert_eq!(owed, [1, 1, 0, 1, 0]);
}

/// An action of the sidebar on another thread than the open one.
#[test]
fn a_refused_command_names_its_own_thread() {
    let mut desk = Desk::new();
    let pin = crate::model::command("thread.pin", "b");
    desk.app().dispatch(pin.clone());
    desk.answer(&pin, Some("Refused."));
    assert!(desk.shows("In “Thread b”."), "{:?}", desk.texts());
    desk.click("Open thread");
    assert_eq!(desk.app().selected.as_deref(), Some("b"));
}

#[test]
fn a_refused_command_without_a_thread_blames_none() {
    let mut desk = Desk::new();
    let command = json!({"type": "something.new", "commandId": "c"});
    desk.app().dispatch(command.clone());
    desk.select("b");
    desk.answer(&command, Some("Refused."));
    assert!(desk.shows("Refused."));
    assert!(!desk.shows("Thread a”"), "{:?}", desk.texts());
    assert!(!desk.shows("Open thread"));
}

/// The large video is no layer of egui's: its keys are its own all the same.
#[test]
fn a_digit_over_the_large_video_answers_nobody() {
    let mut desk = Desk::new();
    desk.ask(choice());
    desk.app().video_overlay = Some(("none".into(), "clip.mp4".into()));
    desk.steps(2);
    desk.type_digit(1);
    desk.wait_for_a_pick();
    assert_eq!(desk.commands_of("runtime-request.respond").len(), 0);
    desk.key(egui::Key::Escape, NONE);
    desk.type_digit(2);
    desk.wait_for_a_pick();
    assert_eq!(desk.commands_of("runtime-request.respond").len(), 1);
}

/// Another server took the connection before the receipt came: back on the first one, the answer
/// is neither lost nor called unsent.
#[test]
fn an_answer_left_with_its_server_comes_back_with_the_truth() {
    let mut desk = Desk::new();
    desk.answer_name("pluto");
    desk.app().forget_server();
    desk.app().composer.clear();
    desk.connect();
    desk.load();
    desk.open("a", json!({"runtimeRequests": [question("resolved")]}));
    assert_eq!(desk.app().composer, "pluto");
    assert!(
        desk.shows("Your answer may have reached the agent"),
        "{:?}",
        desk.texts()
    );
}
