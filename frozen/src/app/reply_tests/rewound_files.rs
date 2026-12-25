//! "Edit from here" gives the message's files and contexts back with its words, to the composer
//! that it was asked in. The files are copies (`work_locally_files.rs` has the server's part), and
//! one that cannot be had again is said while the words come all the same.

use super::side_by_side::content;
use super::side_chats::two_composers::{TURNS, box_of, of, text_of, two};
use super::work_locally::toasts;
use super::work_locally_files::{Files, bytes, text, wait};
use super::*;

const FAILED: &str = "Upload failed · Retry";

/// Has `files` on the server's shelf, as those of a thread's message.
fn store(files: &Files, attachments: &[Value]) {
    for attachment in attachments {
        let size = attachment["sizeBytes"].as_u64().expect("a size");
        let id = attachment["id"].as_str().expect("an id").to_owned();
        files.shelf().stored.insert(id, bytes(size as usize));
    }
}

/// Asks "Edit from here" in `thread` on `message`, in the pane where it is, and confirms.
fn rewind(desk: &mut Desk, thread: &str, message: crate::timeline::Message) -> Value {
    content(desk, thread, two_turns(thread));
    desk.sent();
    let asked = desk
        .app()
        .in_composer(thread, |app| app.request_rewind(&message));
    asked.expect("its composer is on screen");
    desk.steps(3);
    desk.click("Revert and keep changes");
    let sent = desk.commands_of("checkpoint.rollback");
    let [rollback] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!(rollback["threadId"], thread);
    rollback.clone()
}

fn with(thread: &str, attachments: &[Value]) -> crate::timeline::Message {
    crate::timeline::Message {
        attachments: attachments.to_vec(),
        ..second_message(thread)
    }
}

/// Sends what the composer of `thread` holds. Its text is under its files.
fn send_from(desk: &mut Desk, thread: &str) {
    let composer = box_of(desk, thread);
    desk.click_at(egui::pos2(composer.left() + 60.0, composer.bottom() - 70.0));
    desk.key(egui::Key::Enter, NONE);
}

/// The server answers what is asked of its files. Gives what was asked.
fn serve(files: &Files, desk: &mut Desk) -> Vec<(&'static str, Value)> {
    let asked: Vec<_> = desk
        .requests()
        .into_iter()
        .filter(|(_, method, input)| {
            // A project's icon is asked for in the same way.
            let resource = input["resource"]["_tag"].as_str();
            Files::has(method) && resource.is_none_or(|tag| tag == "attachment")
        })
        .collect();
    for (key, method, payload) in &asked {
        let route = Route::Rpc(key.clone());
        desk.receive(match files.answer(method, payload) {
            Ok(value) => Event::Data(route, value),
            Err(reason) => Event::Failed(route, reason),
        });
    }
    asked
        .into_iter()
        .map(|(_, m, payload)| (m, payload))
        .collect()
}

/// The states of the files of `composer`: their names, and whether they came.
fn copies(desk: &mut Desk, composer: &str) -> Vec<(String, Option<bool>)> {
    of(desk, composer, |app| {
        let files = app.composer_files.iter();
        let state = |file: &ComposerFile| file.upload.as_ref().map(Result::is_ok);
        files.map(|file| (file.name.clone(), state(file))).collect()
    })
}

fn settle(files: &Files, desk: &mut Desk, composer: &str) {
    for _ in 0..1000 {
        serve(files, desk);
        desk.steps(1);
        if copies(desk, composer)
            .iter()
            .all(|(_, came)| came.is_some())
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("{:?} {:?}", copies(desk, composer), files.shelf().log);
}

fn image(id: &str, name: &str) -> Value {
    json!({"type": "image", "id": id, "name": name, "mimeType": "image/png", "sizeBytes": 9})
}

/// Both kinds come back as copies, in the pane that asked and in no other, and leave with the next
/// message under the names that the server gave them, which its contexts follow.
#[test]
fn a_rewound_message_has_its_files_back() {
    for (thread, other) in TURNS {
        let mut desk = two();
        let environment = &mut desk.app().state.config["environment"];
        environment["capabilities"]["inlineMessageContext"] = json!(true);
        let files = Files::default();
        files.open(&mut desk);
        let sent = [image("t-1", "shot.png"), text("t-2", "notes.txt", 5)];
        store(&files, &sent);
        let words = "Look at ![shot.png](t3-context://v1/image/i-1) and [notes](t3-context://v1/file/f-2) please";
        let records = json!([
            {"kind": "image", "contextId": "i-1", "label": "shot.png", "attachmentId": "t-1"},
            {"kind": "file", "contextId": "f-2", "label": "notes", "attachmentId": "t-2"},
            {"kind": "terminal", "contextId": "gone", "label": "not named"}]);
        let message = crate::timeline::Message {
            text: words.into(),
            context: json!({"version": 1, "records": records}),
            ..with(thread, &sent)
        };
        let rollback = rewind(&mut desk, thread, message);
        assert!(
            serve(&files, &mut desk).is_empty(),
            "before the server took it"
        );
        desk.answer(&rollback, None);
        assert!(serve(&files, &mut desk).is_empty(), "before it is over");
        assert_eq!(text_of(&mut desk, thread), "");
        desk.roll_back_last_turn(thread);
        assert_eq!(text_of(&mut desk, thread), words);
        settle(&files, &mut desk, thread);
        let came = [("shot.png", Some(true)), ("notes.txt", Some(true))];
        assert_eq!(
            copies(&mut desk, thread),
            came.map(|(n, c)| (n.to_owned(), c))
        );
        assert_eq!(copies(&mut desk, other), []);
        assert_eq!(text_of(&mut desk, other), "");
        assert_eq!(toasts(&mut desk), [""; 0]);

        send_from(&mut desk, thread);
        let sent = desk.commands_of("message.dispatch");
        let [again] = sent.as_slice() else {
            panic!("{sent:?}");
        };
        assert_eq!(again["threadId"], thread);
        files
            .claim(&json!({"initialMessage": again}))
            .expect("the server takes them");
        let named = &again["attachments"];
        assert_eq!(
            (&named[0]["type"], &named[1]["type"]),
            (&json!("image"), &json!("file"))
        );
        for at in 0..2 {
            let id = &named[at]["id"];
            assert!(id.as_str().expect("an id").starts_with("pending-"), "{id}");
            assert_eq!(again["context"]["records"][at]["attachmentId"], *id);
        }
        assert_eq!(
            again["context"]["records"].as_array().map(Vec::len),
            Some(2)
        );
    }
}

/// What the server no longer has is said and can be asked for again; the words are there, and so
/// is the other file.
#[test]
fn a_file_that_is_gone_is_said() {
    let mut desk = Desk::new();
    let files = Files::default();
    files.open(&mut desk);
    let sent = [text("t-1", "kept.txt", 5), text("t-2", "gone.txt", 5)];
    store(&files, &sent);
    files.shelf().stored.remove("t-2");
    let rollback = rewind(&mut desk, "a", with("a", &sent));
    desk.rewound(&rollback);
    settle(&files, &mut desk, "a");
    assert_eq!(text_of(&mut desk, "a"), "prompt of a");
    let came = [("kept.txt", Some(true)), ("gone.txt", Some(false))];
    assert_eq!(copies(&mut desk, "a"), came.map(|(n, c)| (n.to_owned(), c)));
    assert_eq!(
        toasts(&mut desk),
        ["'gone.txt' could not be copied: Asset not found."]
    );

    // The message waits for the owner's choice.
    send_from(&mut desk, "a");
    assert!(desk.commands_of("message.dispatch").is_empty());
    assert!(
        desk.shows("'gone.txt' could not be uploaded: Asset not found. Try again, or remove it.")
    );
    store(&files, &sent[1..]);
    desk.click(FAILED);
    settle(&files, &mut desk, "a");
    assert!(!desk.shows(FAILED));
    send_from(&mut desk, "a");
    assert_eq!(desk.commands_of("message.dispatch").len(), 1);
}

/// A copy that fails once another thread is open names the thread it is for.
#[test]
fn a_file_lost_elsewhere_names_its_thread() {
    let mut desk = Desk::new();
    let files = Files::default();
    files.open(&mut desk);
    let rollback = rewind(&mut desk, "a", with("a", &[text("t-1", "gone.txt", 5)]));
    desk.select("b");
    desk.rewound(&rollback);
    serve(&files, &mut desk);
    assert_eq!(desk.app().composer, "");
    assert!(desk.shows("'gone.txt' could not be copied"));
    assert!(desk.shows("In “Thread a”."), "{:?}", desk.texts());
    desk.select("a");
    assert_eq!(desk.app().composer, "prompt of a");
    assert_eq!(
        copies(&mut desk, "a"),
        [("gone.txt".to_owned(), Some(false))]
    );
}

/// What this client does not know, and what no message may hold, is said and asks for nothing.
/// A chip that would name nothing goes with it.
#[test]
fn what_cannot_be_attached_again_is_said() {
    let mut desk = Desk::new();
    let unknown = json!({"type": "model", "id": "t-1", "name": "part.step", "sizeBytes": 6});
    let empty = text("t-2", "empty.txt", 0);
    let message = crate::timeline::Message {
        text: "Print [part](t3-context://v1/file/f-1) now".into(),
        context: json!({"records": [
            {"kind": "file", "contextId": "f-1", "label": "part", "attachmentId": "t-1"}]}),
        ..with("a", &[unknown, empty])
    };
    let rollback = rewind(&mut desk, "a", message);
    desk.rewound(&rollback);
    assert_eq!(text_of(&mut desk, "a"), "Print now");
    assert_eq!(copies(&mut desk, "a"), []);
    assert!(desk.app().composer_contexts.is_empty());
    let said = "'part.step' cannot be attached again. 'empty.txt' is empty.";
    assert_eq!(toasts(&mut desk), [said]);
    let asked = desk.requests();
    assert!(
        !asked.iter().any(|(_, method, _)| Files::has(method)),
        "{asked:?}"
    );
}

/// A message of files alone comes back as they are, without the words that the server put there.
#[test]
fn files_alone_come_back_alone() {
    let mut desk = Desk::new();
    let message = crate::timeline::Message {
        text: crate::ui::prompt_history::ATTACHMENT_ONLY_BOOTSTRAP_PROMPT.into(),
        ..with("a", &[text("t-1", "notes.txt", 5)])
    };
    let rollback = rewind(&mut desk, "a", message);
    desk.rewound(&rollback);
    assert_eq!(text_of(&mut desk, "a"), "");
    assert_eq!(copies(&mut desk, "a"), [("notes.txt".to_owned(), None)]);
}

/// The connection drops with the receipt, or during the copies: the words and the files are there,
/// each to be asked for again once the server is back.
#[test]
fn a_dropped_connection_leaves_files_to_ask_for_again() {
    for during_the_copies in [false, true] {
        let mut desk = Desk::new();
        let files = Files::default();
        files.open(&mut desk);
        let sent = [text("t-1", "notes.txt", 5)];
        store(&files, &sent);
        let rollback = rewind(&mut desk, "a", with("a", &sent));
        if during_the_copies {
            desk.rewound(&rollback);
        }
        desk.drop_connection();
        assert_eq!(text_of(&mut desk, "a"), "prompt of a");
        assert_eq!(
            copies(&mut desk, "a"),
            [("notes.txt".to_owned(), Some(false))]
        );
        desk.click(FAILED);
        settle(&files, &mut desk, "a");
        assert_eq!(
            copies(&mut desk, "a"),
            [("notes.txt".to_owned(), Some(true))]
        );
        assert_eq!(files.uploads(), ["notes.txt"], "{during_the_copies}");
    }
}

/// The address that the server signed may have expired when the file is asked for again.
#[test]
fn a_file_asked_for_again_has_a_new_address() {
    let mut desk = Desk::new();
    let files = Files::default();
    files.open(&mut desk);
    let sent = [text("t-1", "notes.txt", 5)];
    store(&files, &sent);
    let rollback = rewind(&mut desk, "a", with("a", &sent));
    desk.rewound(&rollback);
    // Where to read it is known; the connection drops before it is known where to send it.
    let asked = serve(&files, &mut desk);
    assert_eq!(asked[0].0, "assets.createUrl");
    desk.drop_connection();
    desk.sent();
    desk.click(FAILED);
    let asked = desk.requests();
    let asked: Vec<_> = asked.iter().map(|(_, method, _)| *method).collect();
    assert_eq!(asked, ["assets.createUrl"]);
}

/// A file taken out goes with its chip and its record, and the upload is not left on the server,
/// whether it was done or not.
#[test]
fn a_file_taken_out_leaves_nothing() {
    for done in [true, false] {
        let mut desk = Desk::new();
        let files = Files::default();
        files.open(&mut desk);
        let sent = [text("t-1", "notes.txt", 5)];
        store(&files, &sent);
        let message = crate::timeline::Message {
            text: "Read [notes](t3-context://v1/file/f-1) and [b](t3-context://v1/thread/f-2)"
                .into(),
            context: json!({"records": [
                {"kind": "file", "contextId": "f-1", "label": "notes", "attachmentId": "t-1"},
                {"kind": "thread", "contextId": "f-2", "label": "b"}]}),
            ..with("a", &sent)
        };
        let rollback = rewind(&mut desk, "a", message);
        desk.rewound(&rollback);
        let gate = files.gate.clone();
        let held = (!done).then(|| gate.lock().expect("the gate"));
        if done {
            settle(&files, &mut desk, "a");
            desk.app().name_copies();
        } else {
            serve(&files, &mut desk);
            serve(&files, &mut desk);
        }
        desk.app().remove_file(0);
        drop(held);
        for _ in 0..200 {
            serve(&files, &mut desk);
            desk.steps(1);
            let log = files.shelf().log.clone();
            if log.contains(&"store notes.txt".to_owned()) && files.uploads().is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(files.uploads(), [""; 0], "{done}");
        assert_eq!(
            text_of(&mut desk, "a").trim_end(),
            "Read and [b](t3-context://v1/thread/f-2)"
        );
        let records = desk.app().composer_contexts.clone();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0]["contextId"], "f-2");
    }
}

/// The next run has the copies, still of the kind that was announced, and asks again for one that
/// was not done.
#[test]
fn copies_are_there_at_the_next_run() {
    let mut desk = Desk::new();
    let files = Files::default();
    files.open(&mut desk);
    let address = desk.app().connect.server.clone();
    // The bench starts again on its own address: drafts are by server.
    desk.app().connect.server = "http://127.0.0.1:1".into();
    let sent = [image("t-1", "shot.png"), text("t-2", "late.txt", 5)];
    store(&files, &sent);
    let rollback = rewind(&mut desk, "a", with("a", &sent));
    desk.rewound(&rollback);
    let shot = desk.app().composer_files[0].id.clone();
    let done = (shot, "pending-shot".to_owned(), Ok(()));
    desk.app()
        .file_uploads
        .lock()
        .expect("the queue")
        .push(done);
    desk.steps(2);
    let mut desk = desk.restart();
    desk.select("a");
    let came = [("shot.png", Some(true)), ("late.txt", Some(false))];
    assert_eq!(copies(&mut desk, "a"), came.map(|(n, c)| (n.to_owned(), c)));
    let kinds: Vec<_> = desk
        .app()
        .composer_files
        .iter()
        .map(ComposerFile::kind)
        .collect();
    assert_eq!(kinds, ["image", "file"]);
    desk.app().connect.server = address;
    desk.click(FAILED);
    wait(&mut desk, |desk| {
        serve(&files, desk);
        copies(desk, "a")[1].1 == Some(true)
    });
}

/// More files than a message may hold: nothing is rewound before there is room, since the files
/// would come back to a composer that cannot send them.
#[test]
fn a_full_composer_holds_the_rewind() {
    let mut desk = Desk::new();
    desk.open("a", two_turns("a"));
    let full: Vec<Value> = (0..100)
        .map(|n| text(&format!("t-{n}"), "x.txt", 5))
        .collect();
    push(&desk.app().incoming_images.clone(), "mine.txt");
    desk.steps(2);
    desk.app().request_rewind(&with("a", &full));
    desk.steps(3);
    desk.click("Revert and keep changes");
    assert!(desk.commands_of("checkpoint.rollback").is_empty());
    assert!(desk.shows("Make room for this message's attachments"));
    assert_eq!(copies(&mut desk, "a").len(), 1);
    desk.app().composer_files.clear();
    rewind(&mut desk, "a", with("a", &full));
}
