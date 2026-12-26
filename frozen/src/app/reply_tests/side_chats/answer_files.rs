//! Images and files attached to the answer to a question: whose they are, how they leave, and that
//! nothing loses them. The server's side is `ThreadMessageIntake.ts` (the files of an answer, claimed
//! by id) and `assets.persistChatAttachments` in `ws.ts` (its images).

use std::sync::Arc;

use egui_kittest::kittest::Queryable;

use super::super::side_by_side::{ask_in, drop_and_come_back};
use super::two_composers::{Dropped, TURNS, box_of, of, text_of, two, write};
use super::*;
use crate::ui::attachments::{ComposerImage, Incoming};
use crate::ui::composer::Mode;

const ENTER: egui::Key = egui::Key::Enter;
const NO_FILES: &str = "This question cannot accept attachments.";
const TOO_OLD: &str = "Update this server to send files with question answers";
const STILL_READ: &str = "Wait for the files to be read, or close the file chooser.";

fn take_files(desk: &mut Desk, taken: bool) {
    let environment = &mut desk.app().state.config["environment"];
    environment["capabilities"]["questionAttachments"] = json!(taken);
}

/// Both threads, on a server that takes files with the answers.
pub(super) fn able() -> Desk {
    let mut desk = two();
    take_files(&mut desk, true);
    desk
}

/// Which of the options, or anything else.
pub(super) fn which() -> Value {
    json!({"id": "q", "header": "Tests", "question": "Which tests?",
        "options": [{"label": "Unit"}, {"label": "Interface"}]})
}

/// Puts the caret in the field of `thread`, under what is attached to it.
pub(super) fn press_in(desk: &mut Desk, thread: &str) {
    let place = box_of(desk, thread);
    desk.click_at(place.left_bottom() + egui::vec2(37.0, -72.0));
}

fn asked(app: &mut App) -> Mode {
    let mode = app.composer_mode(false);
    assert!(matches!(mode, Mode::Question(_)), "no question");
    mode
}

/// How many images and files the answer shown in `thread` holds.
fn held(desk: &mut Desk, thread: &str) -> (usize, usize) {
    of(desk, thread, |app| {
        let mode = asked(app);
        app.answer_files(app.active_question(&mode).expect("a question"))
    })
}

/// How many the prompt of `thread` holds.
fn prompt_holds(desk: &mut Desk, thread: &str) -> (usize, usize) {
    of(desk, thread, |app| {
        (app.composer_images.len(), app.composer_files.len())
    })
}

/// Something starts to be read for the question of `thread`, until what is returned is dropped.
fn reading(desk: &mut Desk, thread: &str) -> Incoming {
    of(desk, thread, |app| {
        let mode = asked(app);
        app.attach_here(&mode)
    })
}

/// A file is read for what has the field of `thread`, and its upload ends as `upload` says.
pub(super) fn attach(
    desk: &mut Desk,
    thread: &str,
    name: &str,
    upload: Option<Result<(), String>>,
) {
    let into = reading(desk, thread);
    push(&into, name);
    drop(into);
    desk.steps(2);
    if let Some(result) = upload {
        uploaded(desk, name, result);
    }
}

fn uploaded(desk: &mut Desk, name: &str, result: Result<(), String>) {
    let ended = (format!("id-{name}"), format!("up-{name}"), result);
    desk.app().file_uploads.lock().expect("ends").push(ended);
    desk.steps(2);
}

fn picture(name: &str) -> ComposerImage {
    ComposerImage {
        // Of its own: the thumbnails are kept by it, for every window of the program.
        id: uuid::Uuid::new_v4().to_string(),
        name: name.into(),
        mime_type: "image/png".into(),
        bytes: Arc::new(png()),
        preview: Arc::new(image::RgbaImage::from_pixel(
            2,
            2,
            image::Rgba([90, 140, 220, 255]),
        )),
    }
}

/// An image that can be read again after a restart.
fn png() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(2, 2)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("an image");
    bytes.into_inner()
}

pub(super) fn attach_image(desk: &mut Desk, thread: &str, name: &str) {
    let into = reading(desk, thread);
    let read = Ok(Attached::Image(picture(name)));
    into.lock().expect("the queue").push(read);
    drop(into);
    desk.steps(2);
}

fn sent_file(name: &str) -> Value {
    json!({"type": "file", "id": format!("up-{name}"), "name": name, "mimeType": "text/plain",
        "sizeBytes": 3})
}

fn stored(name: &str) -> Value {
    json!({"type": "image", "id": format!("stored-{name}"), "name": name, "mimeType": "image/png",
        "sizeBytes": 1})
}

/// The one request to store images since the last call, and its key.
fn storing(desk: &mut Desk) -> (String, Value) {
    let mut asked = desk.requests();
    asked.retain(|(_, method, _)| *method == "assets.persistChatAttachments");
    assert_eq!(asked.len(), 1, "{asked:?}");
    let (key, _, payload) = asked.remove(0);
    (key, payload)
}

fn store(desk: &mut Desk, key: &str, names: &[&str]) {
    let stored: Vec<Value> = names.iter().map(|name| stored(name)).collect();
    desk.receive(Event::Data(
        Route::Rpc(key.into()),
        json!({"attachments": stored}),
    ));
}

fn said(desk: &mut Desk, wanted: &str) -> bool {
    let titles = desk.app().toasts.titles();
    titles.iter().any(|title| title.contains(wanted)) || desk.shows(wanted)
}

/// Lets a file fall on the composer of `thread`.
fn drop_on(desk: &mut Desk, thread: &str, path: &str) {
    let at = box_of(desk, thread).center();
    desk.harness.event(egui::Event::PointerMoved(at));
    desk.steps(1);
    let file = Arc::new(Dropped(path.into()));
    desk.harness.input_mut().dropped_files.push(file);
    desk.steps(1);
    desk.harness.input_mut().dropped_files.clear();
}

/// Steps until `done`, for what another thread reads.
fn wait_until(desk: &mut Desk, done: impl Fn(&mut Desk) -> bool) {
    for _ in 0..200 {
        if done(desk) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        desk.steps(1);
    }
    panic!("it never came: {:?}", desk.texts());
}

/// A file dropped on a question is that answer's: seen there, sent by itself with it, and neither
/// the prompt's nor the other thread's.
#[test]
fn a_dropped_file_leaves_with_the_answer_it_fell_on() {
    for (thread, other) in TURNS {
        let mut desk = able();
        for each in [other, thread] {
            ask_in(&mut desk, each, &name());
        }
        press_in(&mut desk, other);
        let before = box_of(&mut desk, thread).height();
        drop_on(&mut desk, thread, "Cargo.toml");
        wait_until(&mut desk, |desk| held(desk, thread) == (0, 1));
        desk.steps(2);
        assert_eq!(held(&mut desk, other), (0, 0));
        for each in [thread, other] {
            assert_eq!(prompt_holds(&mut desk, each), (0, 0));
        }
        let place = box_of(&mut desk, thread);
        assert!(place.height() > before, "no room was made for it");
        let texts = desk.texts();
        let chip = texts.iter().find(|(text, _)| text == "Cargo.toml");
        assert!(place.contains_rect(chip.expect("its chip").1));

        // Not before the server has it.
        press_in(&mut desk, thread);
        desk.key(ENTER, NONE);
        let asked = desk.sent();
        let left = |sent: &[Action]| sent.iter().any(|sent| matches!(sent, Action::Dispatch(_)));
        assert!(!left(&asked));
        assert!(said(&mut desk, "Wait for the files to finish uploading."));
        let upload = asked.into_iter().find_map(|sent| match sent {
            Action::Request { key, payload, .. } if key.starts_with("file-upload:") => {
                Some((key, payload))
            }
            _ => None,
        });
        let (key, payload) = upload.expect("its upload is asked for");
        let size = std::fs::metadata("Cargo.toml").expect("a file").len();
        assert_eq!(payload["sizeBytes"], size);
        let id = key.trim_start_matches("file-upload:").to_owned();
        let ended = (id, "up-1".to_owned(), Ok(()));
        desk.app().file_uploads.lock().expect("ends").push(ended);
        desk.steps(2);

        desk.key(ENTER, NONE);
        let mut sent = command(&mut desk);
        assert_eq!(sent["type"], "runtime-request.respond");
        let id = sent["commandId"].take();
        assert!(id.is_string());
        let file = json!({"type": "file", "id": "up-1", "name": "Cargo.toml",
            "mimeType": payload["mimeType"], "sizeBytes": size});
        assert_eq!(
            sent,
            json!({"type": "runtime-request.respond", "commandId": null, "threadId": thread,
                "requestId": format!("r-{thread}"), "answers": {"q": ""},
                "attachmentsByQuestionId": {"q": [file]}})
        );
    }
}

/// Images are stored before the answer goes, which stays as it is meanwhile; they come before its
/// files. Refused, all of it is still there.
#[test]
fn an_answers_images_are_stored_then_sent() {
    for (thread, other) in TURNS {
        let mut desk = able();
        ask_in(&mut desk, thread, &name());
        attach(&mut desk, thread, "notes.txt", Some(Ok(())));
        attach_image(&mut desk, thread, "one.png");
        attach_image(&mut desk, thread, "two.png");
        press_in(&mut desk, thread);
        write(&mut desk, "blue");
        desk.sent();
        desk.key(ENTER, NONE);
        let (key, payload) = storing(&mut desk);
        assert_eq!(payload["threadId"], thread);
        assert!(payload["messageId"].is_string());
        let images = payload["attachments"].as_array().expect("images");
        let names: Vec<_> = images.iter().map(|image| &image["name"]).collect();
        assert_eq!(names, ["one.png", "two.png"]);
        assert!(
            images[0]["dataUrl"]
                .as_str()
                .is_some_and(|url| url.starts_with("data:image/png;base64,"))
        );

        // Sent once, and no longer edited; the other thread's prompt goes its own way.
        assert!(desk.shows("Submitting..."));
        desk.harness.get_by_label("Remove one.png").click();
        desk.steps(2);
        desk.key(ENTER, NONE);
        assert!(desk.requests().is_empty());
        assert_eq!(held(&mut desk, thread), (2, 1));
        press_in(&mut desk, other);
        write(&mut desk, "beside");
        assert_eq!(text_of(&mut desk, other), "beside");
        store(&mut desk, &key, &["one.png", "two.png"]);
        let sent = command(&mut desk);
        assert_eq!(sent["answers"], json!({"q": "blue"}));
        assert_eq!(
            sent["attachmentsByQuestionId"],
            json!({"q": [stored("one.png"), stored("two.png"), sent_file("notes.txt")]})
        );

        desk.answer(&sent, Some("Not now."));
        assert!(said(&mut desk, "Not now."));
        assert_eq!(held(&mut desk, thread), (2, 1));
        press_in(&mut desk, thread);
        desk.key(ENTER, NONE);
        let (key, _) = storing(&mut desk);
        store(&mut desk, &key, &["one.png", "two.png"]);
        let sent = command(&mut desk);
        desk.answer(&sent, None);
        desk.update_of(
            thread,
            "runtime-request.updated",
            json!({"id": format!("r-{thread}"), "kind": "user_input", "status": "resolved",
                "createdAt": AT, "responseCapability": {"type": "live"}}),
        );
        // The agent has them: they are nobody's here.
        assert_eq!(prompt_holds(&mut desk, thread), (0, 0));
        assert_eq!(text_of(&mut desk, thread), "");
    }
}

/// Images that the server does not store, or not all: the answer never left, and says so.
#[test]
fn an_answer_whose_images_are_refused_stays() {
    for (thread, _) in TURNS {
        let mut desk = able();
        ask_in(&mut desk, thread, &name());
        attach_image(&mut desk, thread, "one.png");
        press_in(&mut desk, thread);
        for answer in [
            Err("The disk is full."),
            Ok(json!({"attachments": []})),
            Ok(json!({"attachments": "x"})),
            Ok(json!({})),
        ] {
            desk.key(ENTER, NONE);
            let (key, _) = storing(&mut desk);
            let route = Route::Rpc(key);
            desk.receive(match answer {
                Err(error) => Event::Failed(route, error.into()),
                Ok(value) => Event::Data(route, value),
            });
            assert!(desk.commands().is_empty());
            assert!(said(&mut desk, "Could not upload the images: "));
            assert!(desk.shows("Submit"), "it can be sent again");
            assert_eq!(held(&mut desk, thread), (1, 0));
        }
    }
}

/// The connection drops while the images are stored: they are stored again, under the same ids,
/// and the answer goes with them. After it left, it waits for the list, which says whether the
/// question still does. Refused, all of it is back with the question.
#[test]
fn a_lost_connection_leaves_the_files_with_the_question() {
    for (thread, _) in TURNS {
        for left in [false, true] {
            let mut desk = able();
            ask_in(&mut desk, thread, &name());
            attach_image(&mut desk, thread, "one.png");
            attach(&mut desk, thread, "a.txt", Some(Ok(())));
            press_in(&mut desk, thread);
            desk.sent();
            desk.key(ENTER, NONE);
            let (key, stored) = storing(&mut desk);
            let first = left.then(|| {
                store(&mut desk, &key, &["one.png"]);
                command(&mut desk)
            });
            drop_and_come_back(&mut desk);
            take_files(&mut desk, true);
            let answer = if let Some(first) = first {
                assert!(desk.commands().is_empty(), "sent before the list came");
                let mut asking = match thread {
                    "a" => row("a"),
                    _ => child("s", "a"),
                };
                asking["pendingRuntimeRequest"] =
                    json!({"id": format!("r-{thread}"), "kind": "user_input", "createdAt": AT});
                list(&mut desk, asking);
                assert!(desk.commands().is_empty(), "sent before the list was whole");
                desk.receive(Event::Data(
                    Route::Shell,
                    json!({"kind": "synchronized", "throughSequence": desk.sequence}),
                ));
                let again = command(&mut desk);
                assert_eq!(again, first);
                again
            } else {
                let again = storing(&mut desk);
                assert_eq!(again, (key.clone(), stored));
                store(&mut desk, &key, &["one.png"]);
                command(&mut desk)
            };
            assert!(!said(&mut desk, "The connection dropped while answering."));
            desk.answer(&answer, Some("No."));
            assert_eq!(held(&mut desk, thread), (1, 1));
            assert!(desk.shows("Submit"));
        }
    }
}

/// The question is answered elsewhere while its images are stored: nothing is sent, and what was
/// written and attached is in the thread's composer.
#[test]
fn a_question_that_ends_gives_the_files_back() {
    for (thread, other) in TURNS {
        for images in [false, true] {
            let mut desk = able();
            of(&mut desk, thread, |app| app.composer = "a prompt".into());
            ask_in(&mut desk, thread, &name());
            attach(&mut desk, thread, "a.txt", Some(Ok(())));
            if images {
                attach_image(&mut desk, thread, "one.png");
            }
            press_in(&mut desk, thread);
            write(&mut desk, "blue");
            desk.sent();
            let key = images.then(|| {
                desk.key(ENTER, NONE);
                storing(&mut desk).0
            });
            let mut ended = question("resolved");
            ended["id"] = json!(format!("r-{thread}"));
            desk.update_of(thread, "runtime-request.updated", ended);
            if let Some(key) = key {
                store(&mut desk, &key, &["one.png"]);
            }
            assert!(desk.commands().is_empty());
            assert_eq!(text_of(&mut desk, thread), "a prompt\n\nblue");
            assert_eq!(
                prompt_holds(&mut desk, thread),
                (usize::from(images), 1),
                "{thread}"
            );
            assert_eq!(prompt_holds(&mut desk, other), (0, 0));
            assert!(said(&mut desk, "The question ended before your answer was"));
            let place = if thread == "s" {
                "that thread's"
            } else {
                "the"
            };
            let told = format!("What you typed and attached is in {place} composer.");
            assert!(said(&mut desk, &told));
        }
    }
}

/// Picking an option sets the files aside with the text; without it they are the answer's again,
/// and what is attached after a pick goes with it.
#[test]
fn an_option_takes_the_files_place() {
    for (thread, _) in TURNS {
        let mut desk = able();
        ask_in(&mut desk, thread, &which());
        attach(&mut desk, thread, "a.txt", Some(Ok(())));
        press_in(&mut desk, thread);
        let pick = |desk: &mut Desk, value: &str| {
            of(desk, thread, |app| {
                let mode = asked(app);
                let question = app.active_question(&mode).expect("a question").clone();
                app.pick_answer(&question, value);
            });
            desk.steps(2);
        };
        pick(&mut desk, "Unit");
        assert!(said(&mut desk, "Your files were set aside"));
        assert_eq!(held(&mut desk, thread), (0, 0));
        // Typed instead, then picked again: they follow the text both ways.
        write(&mut desk, "mine");
        assert_eq!(held(&mut desk, thread), (0, 1));
        pick(&mut desk, "Interface");
        assert!(said(&mut desk, "Your typed text and files were set aside"));
        assert_eq!(held(&mut desk, thread), (0, 0));
        attach(&mut desk, thread, "b.txt", Some(Ok(())));
        pick(&mut desk, "Unit");
        assert_eq!(held(&mut desk, thread), (0, 1));
        desk.sent();
        desk.key(ENTER, NONE);
        let sent = command(&mut desk);
        assert_eq!(sent["answers"], json!({"q": "Unit"}));
        assert_eq!(
            sent["attachmentsByQuestionId"],
            json!({"q": [sent_file("b.txt")]})
        );
        desk.answer(&sent, None);
        let mut ended = question("resolved");
        ended["id"] = json!(format!("r-{thread}"));
        desk.update_of(thread, "runtime-request.updated", ended);
        assert_eq!(text_of(&mut desk, thread), "mine");
        let names = of(&mut desk, thread, |app| {
            let files = app.composer_files.iter();
            files.map(|file| file.name.clone()).collect::<Vec<_>>()
        });
        assert_eq!(names, ["a.txt"]);
    }
}

/// Two questions of one request: each has its own files, and removing one deletes its upload.
#[test]
fn each_question_has_its_files() {
    for (thread, _) in TURNS {
        let mut desk = able();
        let request = format!("r-{thread}");
        let mut second = name();
        second["id"] = json!("p");
        second["question"] = json!("Which place?");
        let item = json!({"id": "i", "threadId": thread, "type": "user_input_request",
            "ordinal": 1, "status": "waiting", "startedAt": AT, "updatedAt": AT,
            "requestId": request, "questions": [name(), second]});
        desk.update_of(thread, "turn-item.updated", item);
        let mut state = question("pending");
        state["id"] = json!(request);
        desk.update_of(thread, "runtime-request.updated", state);

        attach(&mut desk, thread, "a.txt", Some(Ok(())));
        attach(&mut desk, thread, "b.txt", Some(Ok(())));
        press_in(&mut desk, thread);
        desk.key(ENTER, NONE);
        assert_eq!(held(&mut desk, thread), (0, 0), "the next question's");
        attach_image(&mut desk, thread, "one.png");
        attach(&mut desk, thread, "c.txt", Some(Err("Too large.".into())));
        desk.click("Submit");
        assert!(said(&mut desk, "'c.txt' could not be uploaded: Too large."));
        assert!(desk.commands().is_empty());
        desk.harness.get_by_label("Remove c.txt").click();
        desk.steps(2);
        assert_eq!(held(&mut desk, thread), (1, 0));
        desk.harness.get_by_label("Previous question").click();
        desk.steps(2);
        assert_eq!(held(&mut desk, thread), (0, 2));
        desk.sent();
        desk.harness.get_by_label("Remove a.txt").click();
        desk.steps(2);
        let asked = desk.requests();
        assert!(
            asked.iter().any(|(_, method, payload)| {
                *method == "attachments.delete" && payload["attachmentId"] == "up-a.txt"
            }),
            "{asked:?}"
        );
        desk.read();
        desk.click("Next");
        desk.read();
        desk.click("Submit");
        let (key, _) = storing(&mut desk);
        store(&mut desk, &key, &["one.png"]);
        let sent = command(&mut desk);
        assert_eq!(sent["answers"], json!({"q": "", "p": ""}));
        assert_eq!(
            sent["attachmentsByQuestionId"],
            json!({"q": [sent_file("b.txt")], "p": [stored("one.png")]})
        );
    }
}

/// What a question cannot take is said, and stays where it was: an answer by its options only, and
/// a server that knows no files in an answer.
#[test]
fn a_question_that_takes_no_file_says_so() {
    for (thread, _) in TURNS {
        let mut desk = able();
        ask_in(&mut desk, thread, &choice());
        assert!(desk.harness.query_by_label("Attach files").is_some());
        let clips = desk.harness.query_all_by_label("Attach files").count();
        assert_eq!(clips, 1, "only the other composer's");
        drop_on(&mut desk, thread, "Cargo.toml");
        wait_until(&mut desk, |desk| said(desk, NO_FILES));
        assert_eq!(prompt_holds(&mut desk, thread), (0, 0));

        let mut desk = able();
        take_files(&mut desk, false);
        ask_in(&mut desk, thread, &name());
        drop_on(&mut desk, thread, "Cargo.toml");
        wait_until(&mut desk, |desk| said(desk, TOO_OLD));
        assert_eq!(held(&mut desk, thread), (0, 0));
        desk.app().status = None;
        desk.steps(1);
        // The button: the notice's words are read out as well.
        let button = egui::accesskit::Role::Button;
        desk.harness.get_by_role_and_label(button, TOO_OLD).click();
        desk.steps(2);
        assert_eq!(
            desk.app().drafts.questions.readings(),
            0,
            "a chooser opened"
        );
        // A large text stays one.
        press_in(&mut desk, thread);
        let text = "long ".repeat(8_000);
        desk.harness.event(egui::Event::Paste(text.clone()));
        desk.steps(2);
        assert_eq!(held(&mut desk, thread), (0, 0));
        desk.sent();
        desk.key(ENTER, NONE);
        let sent = command(&mut desk);
        assert_eq!(sent["answers"], json!({"q": text.trim()}));
        assert!(sent.get("attachmentsByQuestionId").is_none());
    }
}

/// A large text pasted in an answer is its file, under a name of its own.
#[test]
fn a_large_paste_is_the_answers_file() {
    for (thread, other) in TURNS {
        let mut desk = able();
        ask_in(&mut desk, thread, &name());
        press_in(&mut desk, thread);
        for _ in 0..2 {
            let text = "long ".repeat(8_000);
            desk.harness.event(egui::Event::Paste(text));
            desk.steps(3);
        }
        assert_eq!(held(&mut desk, thread), (0, 2));
        assert!(desk.shows("pasted-text.txt") && desk.shows("pasted-text-2.txt"));
        for each in [thread, other] {
            assert_eq!(prompt_holds(&mut desk, each), (0, 0));
        }
    }
}

/// Ctrl+Shift+V keeps a large text in the prompt, and in an answer.
#[test]
fn a_large_paste_with_shift_stays_in_the_words() {
    let text = "long ".repeat(8_000);
    let held_keys = egui::Modifiers::COMMAND | egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
    let paste = |desk: &mut Desk| {
        let pasted = egui::Event::Paste(text.clone());
        desk.harness.event_modifiers(pasted, held_keys);
        desk.steps(3);
        assert!(!desk.shows("pasted-text.txt"));
        desk.sent();
        desk.key(ENTER, NONE);
        command(desk)
    };
    for (thread, _) in TURNS {
        let mut desk = able();
        super::two_composers::press_in(&mut desk, thread);
        assert_eq!(paste(&mut desk)["text"], text.trim());

        let mut desk = able();
        ask_in(&mut desk, thread, &name());
        press_in(&mut desk, thread);
        let sent = paste(&mut desk);
        assert_eq!(sent["answers"], json!({"q": text.trim()}));
        assert!(sent.get("attachmentsByQuestionId").is_none());
    }
}

/// An answer does not leave without the file that is still being read for it, which would come too
/// late; the other thread's goes meanwhile.
#[test]
fn an_answer_waits_for_what_is_being_read() {
    for (thread, other) in TURNS {
        let mut desk = able();
        for each in [thread, other] {
            ask_in(&mut desk, each, &name());
        }
        let slow = reading(&mut desk, thread);
        press_in(&mut desk, thread);
        write(&mut desk, "as in the picture");
        desk.sent();
        for by in ["Enter", "Submit"] {
            if by == "Enter" {
                desk.key(ENTER, NONE);
            } else {
                let at = box_of(&mut desk, thread).right_bottom() - egui::vec2(45.0, 33.0);
                desk.click_at(at);
            }
            assert_eq!(desk.commands(), [] as [Value; 0], "{by} in {thread}");
            assert!(said(&mut desk, STILL_READ), "{by}: {:?}", desk.texts());
            desk.app().status = None;
        }
        press_in(&mut desk, other);
        write(&mut desk, "blue");
        desk.key(ENTER, NONE);
        assert_eq!(command(&mut desk)["threadId"], other);

        push(&slow, "shot.png");
        drop(slow);
        desk.steps(3);
        assert_eq!(held(&mut desk, thread), (0, 1));
        assert_eq!(prompt_holds(&mut desk, thread), (0, 0));
        uploaded(&mut desk, "shot.png", Ok(()));
        press_in(&mut desk, thread);
        desk.sent();
        desk.key(ENTER, NONE);
        let sent = command(&mut desk);
        assert_eq!(sent["answers"], json!({"q": "as in the picture"}));
        assert_eq!(
            sent["attachmentsByQuestionId"],
            json!({"q": [sent_file("shot.png")]})
        );
    }
}

/// A file chooser left open, or a folder that never answers, holds an answer for fifteen seconds
/// after it was first sent, or after the last file that came; and what is refused holds none.
#[test]
fn what_never_ends_does_not_hold_an_answer() {
    for (thread, _) in TURNS {
        let mut desk = able();
        ask_in(&mut desk, thread, &name());
        let slow = reading(&mut desk, thread);
        press_in(&mut desk, thread);
        write(&mut desk, "blue");
        // Before the answer is sent, the time does not count. A step is a quarter of a second.
        desk.steps(4 * 20);
        desk.sent();
        let try_after = |desk: &mut Desk, seconds: usize| {
            desk.steps(4 * seconds);
            press_in(desk, thread);
            desk.key(ENTER, NONE);
            desk.commands()
        };
        assert_eq!(try_after(&mut desk, 0), [] as [Value; 0]);
        assert_eq!(try_after(&mut desk, 11), [] as [Value; 0]);
        push(&slow, "one.txt");
        desk.steps(2);
        uploaded(&mut desk, "one.txt", Ok(()));
        desk.sent();
        assert_eq!(
            try_after(&mut desk, 6),
            [] as [Value; 0],
            "another one came"
        );
        assert_eq!(try_after(&mut desk, 11), [] as [Value; 0]);
        let sent = try_after(&mut desk, 4);
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(
            sent[0]["attachmentsByQuestionId"],
            json!({"q": [sent_file("one.txt")]})
        );

        let mut desk = able();
        take_files(&mut desk, false);
        ask_in(&mut desk, thread, &name());
        let _refused = reading(&mut desk, thread);
        press_in(&mut desk, thread);
        write(&mut desk, "blue");
        desk.sent();
        desk.key(ENTER, NONE);
        assert_eq!(command(&mut desk)["answers"], json!({"q": "blue"}));
    }
}

/// The upload of a file set aside for an option ends all the same: brought back by words, it does
/// not hold the answer.
#[test]
fn a_file_set_aside_ends_its_upload() {
    for (thread, _) in TURNS {
        let mut desk = able();
        ask_in(&mut desk, thread, &which());
        attach(&mut desk, thread, "a.txt", None);
        of(&mut desk, thread, |app| {
            let mode = asked(app);
            let question = app.active_question(&mode).expect("a question").clone();
            app.pick_answer(&question, "Unit");
        });
        desk.steps(2);
        assert_eq!(held(&mut desk, thread), (0, 0));
        uploaded(&mut desk, "a.txt", Ok(()));
        press_in(&mut desk, thread);
        write(&mut desk, "mine");
        assert_eq!(held(&mut desk, thread), (0, 1));
        desk.sent();
        desk.key(ENTER, NONE);
        assert_eq!(
            command(&mut desk)["attachmentsByQuestionId"],
            json!({"q": [sent_file("a.txt")]})
        );
    }
}

/// A file taken off an answer is taken off what is saved: the drafts are written when their
/// revision changes, which drawing them does not do.
#[test]
fn a_file_taken_off_is_saved() {
    for (thread, _) in TURNS {
        let mut desk = able();
        ask_in(&mut desk, thread, &name());
        for file in ["a.txt", "b.txt"] {
            attach(&mut desk, thread, file, Some(Ok(())));
            let revision = desk.app().drafts.questions.revision;
            desk.steps(4);
            assert_eq!(desk.app().drafts.questions.revision, revision, "drawn");
        }
        for file in ["b.txt", "a.txt"] {
            let revision = desk.app().drafts.questions.revision;
            let label = format!("Remove {file}");
            desk.harness.get_by_label(&label).click();
            desk.steps(2);
            assert_ne!(desk.app().drafts.questions.revision, revision, "{file}");
            assert!(!saved(&mut desk).to_string().contains(file));
        }
    }
}

/// An answer takes as many files as a message, and those of the prompt are not counted with them.
#[test]
fn an_answer_takes_a_hundred_files() {
    for (thread, _) in TURNS {
        let mut desk = able();
        let prompt = of(&mut desk, thread, |app| app.incoming_images.clone());
        push(&prompt, "the prompt's");
        desk.steps(2);
        ask_in(&mut desk, thread, &name());
        let many = reading(&mut desk, thread);
        for number in 0..100 {
            push(&many, &format!("{number}.txt"));
        }
        drop(many);
        desk.steps(2);
        assert_eq!(held(&mut desk, thread), (0, 100));
        attach(&mut desk, thread, "more.txt", None);
        assert!(said(
            &mut desk,
            "You can attach up to 100 files per message."
        ));
        assert_eq!(held(&mut desk, thread), (0, 100));
        assert_eq!(prompt_holds(&mut desk, thread), (0, 1));
    }
}

/// A request that its agent no longer waits for takes no file: the answer cannot leave.
#[test]
fn an_answer_that_cannot_leave_takes_no_file() {
    for (thread, _) in TURNS {
        let mut desk = able();
        ask_in(&mut desk, thread, &name());
        let mut state = question("pending");
        state["id"] = json!(format!("r-{thread}"));
        state["responseCapability"] = json!({"type": "not_resumable"});
        desk.update_of(thread, "runtime-request.updated", state);
        drop_on(&mut desk, thread, "Cargo.toml");
        wait_until(&mut desk, |desk| said(desk, NO_FILES));
        assert_eq!(held(&mut desk, thread), (0, 0));
        assert_eq!(prompt_holds(&mut desk, thread), (0, 0));
    }
}

/// Kept with the answer when the program stops, but for what was still going up; and a server that
/// takes none by then is not sent any, nor are they lost.
#[test]
fn the_files_are_there_after_a_restart() {
    let mut desk = Desk::new();
    take_files(&mut desk, true);
    desk.ask(name());
    let into = |desk: &mut Desk| {
        let mode = asked(desk.app());
        desk.app().attach_here(&mode)
    };
    let image = into(&mut desk);
    let read = Ok(Attached::Image(picture("one.png")));
    image.lock().expect("the queue").push(read);
    for file in ["a.txt", "late.txt"] {
        push(&into(&mut desk), file);
    }
    drop(image);
    desk.steps(2);
    uploaded(&mut desk, "a.txt", Ok(()));
    let mut next = desk.restart();
    next.open("a", json!({"runtimeRequests": [question("pending")]}));
    next.ask(name());
    let count = |desk: &mut Desk| {
        let mode = asked(desk.app());
        let app = desk.app();
        app.answer_files(app.active_question(&mode).expect("a question"))
    };
    assert_eq!(count(&mut next), (1, 1));
    next.sent();
    next.click("Submit");
    assert!(said(&mut next, TOO_OLD));
    assert!(next.sent().iter().all(|sent| {
        !matches!(
            sent,
            Action::Dispatch(_)
                | Action::Request {
                    method: "assets.persistChatAttachments",
                    ..
                }
        )
    }));
    assert_eq!(count(&mut next), (1, 1));
    take_files(&mut next, true);
    next.click("Submit");
    let (key, _) = storing(&mut next);
    store(&mut next, &key, &["one.png"]);
    assert_eq!(
        command(&mut next)["attachmentsByQuestionId"],
        json!({"q": [stored("one.png"), sent_file("a.txt")]})
    );
}

/// What is read slowly finds its question: the thread was left, the question ended, or its answer
/// had gone. On another server it waits.
#[test]
fn a_file_read_late_finds_its_place() {
    let reading = |desk: &mut Desk| {
        let mode = asked(desk.app());
        desk.app().attach_here(&mode)
    };
    let asking = || {
        let mut desk = Desk::new();
        take_files(&mut desk, true);
        desk.ask(name());
        desk
    };
    let files = |desk: &mut Desk| {
        let mode = asked(desk.app());
        let app = desk.app();
        app.answer_files(app.active_question(&mode).expect("a question"))
    };

    // Left for another thread.
    let mut desk = asking();
    let slow = reading(&mut desk);
    desk.select("b");
    push(&slow, "a.txt");
    drop(slow);
    desk.steps(2);
    assert_eq!(desk.app().composer_files.len(), 0);
    desk.select("a");
    assert_eq!(files(&mut desk), (0, 1));

    // Another server's own thread `a` is not asked the same.
    let slow = reading(&mut desk);
    let here = desk.app().connect.server.clone();
    desk.app().connect.server = "http://127.0.0.1:2".into();
    push(&slow, "b.txt");
    drop(slow);
    desk.steps(2);
    assert_eq!(files(&mut desk), (0, 0));
    desk.app().connect.server = here;
    desk.steps(2);
    assert_eq!(files(&mut desk), (0, 2));

    // The answer is on its way, tired of waiting for it: it goes without it, to the prompt.
    let slow = reading(&mut desk);
    for file in ["a.txt", "b.txt"] {
        uploaded(&mut desk, file, Ok(()));
    }
    desk.sent();
    desk.click("Submit");
    assert_eq!(desk.commands(), [] as [Value; 0]);
    desk.steps(4 * 15);
    desk.click("Submit");
    let sent = command(&mut desk);
    push(&slow, "c.txt");
    drop(slow);
    desk.steps(2);
    assert_eq!(files(&mut desk), (0, 2));
    assert_eq!(desk.app().composer_files.len(), 1);
    assert!(said(&mut desk, "Added to your prompt"));
    desk.answer(&sent, None);

    // The question ended.
    let mut desk = asking();
    let slow = reading(&mut desk);
    desk.question_is("resolved");
    push(&slow, "a.txt");
    drop(slow);
    desk.steps(2);
    assert_eq!(desk.app().composer_files.len(), 1);
    assert!(!said(&mut desk, "The question ended"));
    // Nothing is asked of a reader that is done.
    assert_eq!(desk.app().drafts.questions.readings(), 0);
}
