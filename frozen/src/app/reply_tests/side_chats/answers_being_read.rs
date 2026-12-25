//! The files given to an answer have the rules of a message's (`files_being_read`): each shows while it
//! is read, can be taken back, and holds what it is for, and that alone.

use std::path::Path;
use std::sync::Arc;

use egui_kittest::kittest::Queryable;

use super::super::files_being_read::{answers, pixel, settle, stuck, take_out};
use super::super::large_images::{Folder, drop_all_on, wait};
use super::super::opened_at_prompt::{conversation, wheel_at};
use super::super::side_by_side::{ask_in, content};
use super::super::work_locally::toasts;
use super::answer_files::{able, attach, press_in, which};
use super::two_composers::{Dropped, TURNS, box_of, of, text_of, write};
use super::*;
use crate::ui::attachments::Incoming;
use crate::ui::composer_fold::LINE;

const ENTER: egui::Key = egui::Key::Enter;
const ANSWER_WAITS: &str = "Wait for the files to be read, or close the file chooser.";
const PROMPT_WAITS: &str = "Wait for the attachments to be read.";

/// `thread` asks for a name.
pub(super) fn asked(desk: &mut Desk, thread: &str) {
    ask_in(desk, thread, &name());
}

/// `thread` asks `first`, then for a place.
pub(super) fn two_questions(desk: &mut Desk, thread: &str, first: &Value) {
    ask_in(desk, thread, first);
    let mut second = name();
    second["id"] = json!("p");
    second["question"] = json!("Which place?");
    let item = json!({"id": "i", "threadId": thread, "type": "user_input_request",
        "ordinal": 1, "status": "waiting", "startedAt": AT, "updatedAt": AT,
        "requestId": format!("r-{thread}"), "questions": [first, second]});
    desk.update_of(thread, "turn-item.updated", item);
    desk.steps(2);
}

pub(super) fn ended(desk: &mut Desk, thread: &str) {
    let mut request = question("resolved");
    request["id"] = json!(format!("r-{thread}"));
    desk.update_of(thread, "runtime-request.updated", request);
    desk.steps(2);
}

/// The images and the files of the answer shown in `thread`.
pub(super) fn held(desk: &mut Desk, thread: &str) -> (usize, usize) {
    of(desk, thread, |app| {
        let mode = app.composer_mode(false);
        app.answer_files(app.active_question(&mode).expect("a question"))
    })
}

/// Those of its prompt.
pub(super) fn prompt_holds(desk: &mut Desk, thread: &str) -> (usize, usize) {
    of(desk, thread, |app| {
        (app.composer_images.len(), app.composer_files.len())
    })
}

/// The files that the prompt of `thread` waits for.
fn prompt_waits(desk: &mut Desk, thread: &str) -> usize {
    of(desk, thread, |app| app.files_being_read(None).len())
}

/// Whether the file `name` shows in the composer of `thread`, being read.
pub(super) fn shows_in(desk: &mut Desk, thread: &str, name: &str) -> bool {
    let place = box_of(desk, thread);
    let texts = desk.texts();
    let inside = |wanted: &str| {
        let mut texts = texts.iter();
        texts.any(|(text, rect)| text == wanted && place.contains_rect(*rect))
    };
    inside(name) && inside("Reading…")
}

pub(super) fn drop_one(desk: &mut Desk, thread: &str, file: &Path) {
    drop_all_on(desk, thread, &[file.to_path_buf()]);
    desk.steps(2);
}

#[test]
fn a_file_dropped_on_an_answer_shows_and_can_be_taken_back() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    for (thread, other) in TURNS {
        let mut desk = able();
        for each in [other, thread] {
            asked(&mut desk, each);
            press_in(&mut desk, each);
            write(&mut desk, "blue");
        }
        let before = box_of(&mut desk, thread).height();
        drop_one(&mut desk, thread, &file);
        assert!(shows_in(&mut desk, thread, "shot.png"));
        assert!(!shows_in(&mut desk, other, "shot.png"));
        assert!(box_of(&mut desk, thread).height() > before, "it has room");
        // It is the answer's alone: neither prompt waits for it.
        for each in [thread, other] {
            let waits = of(&mut desk, each, |app| {
                crate::ui::attachments::expected(&app.incoming_images)
            });
            assert!(!waits, "the prompt of {each}");
        }

        // However long it takes, the answer does not leave without what it shows.
        press_in(&mut desk, thread);
        desk.sent();
        desk.key(ENTER, NONE);
        desk.steps(4 * 40);
        desk.key(ENTER, NONE);
        assert_eq!(desk.commands(), [] as [Value; 0]);
        assert!(toasts(&mut desk).iter().any(|said| said == ANSWER_WAITS));
        press_in(&mut desk, other);
        desk.key(ENTER, NONE);
        assert_eq!(command(&mut desk)["threadId"], other);

        take_out(&mut desk, "shot.png");
        desk.steps(1);
        assert!(!desk.shows("shot.png"));
        assert_eq!(box_of(&mut desk, thread).height(), before);
        press_in(&mut desk, thread);
        desk.key(ENTER, NONE);
        let sent = command(&mut desk);
        assert_eq!(sent["answers"], json!({"q": "blue"}));
        assert!(sent.get("attachmentsByQuestionId").is_none());
        assert_eq!(desk.app().drafts.questions.readings(), 0);
    }
}

/// Read at last, the file joins its answer, and those behind it follow.
#[test]
fn what_is_read_for_an_answer_joins_it() {
    for (thread, _) in TURNS {
        let folder = Folder::new();
        let file = stuck(&folder, "shot.png");
        let notes = folder.file("notes.txt", b"abc");
        let mut desk = able();
        asked(&mut desk, thread);
        drop_one(&mut desk, thread, &file);
        // Given apart, it waits its turn all the same.
        drop_one(&mut desk, thread, &notes);
        settle(&mut desk);
        assert!(shows_in(&mut desk, thread, "notes.txt"));
        assert_eq!(held(&mut desk, thread), (0, 0));
        answers(&file, &pixel());
        wait(&mut desk, |desk| held(desk, thread) == (1, 1));
        assert_eq!(prompt_holds(&mut desk, thread), (0, 0));
        desk.steps(1);
        assert!(!desk.shows("Reading…"));
        assert_eq!(desk.app().drafts.questions.readings(), 0);
    }
}

/// Of two questions of one request, each shows what is read for it, which joins its answer. They
/// leave together: the last one waits for the file of the first.
#[test]
fn each_question_waits_for_its_own_file() {
    for (thread, _) in TURNS {
        let folder = Folder::new();
        let file = stuck(&folder, "shot.png");
        let mut desk = able();
        two_questions(&mut desk, thread, &name());
        press_in(&mut desk, thread);
        write(&mut desk, "blue");
        drop_one(&mut desk, thread, &file);
        assert!(shows_in(&mut desk, thread, "shot.png"));
        press_in(&mut desk, thread);
        desk.key(ENTER, NONE);
        desk.steps(2);
        assert!(!desk.shows("shot.png"), "the next question's");

        drop_one(&mut desk, thread, &folder.file("notes.txt", b"abc"));
        settle(&mut desk);
        wait(&mut desk, |desk| held(desk, thread) == (0, 1));
        desk.sent();
        desk.click("Submit");
        assert_eq!(desk.commands(), [] as [Value; 0]);
        assert!(toasts(&mut desk).iter().any(|said| said == ANSWER_WAITS));

        answers(&file, &pixel());
        wait(&mut desk, |desk| {
            desk.app().drafts.questions.readings() == 0
        });
        assert_eq!(held(&mut desk, thread), (0, 1));
        desk.harness.get_by_label("Previous question").click();
        desk.steps(2);
        assert_eq!(held(&mut desk, thread), (1, 0));
    }
}

/// A question comes while a file is read for the prompt: it is not the answer's, which leaves.
#[test]
fn an_answer_does_not_wait_for_the_prompts_files() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    for (thread, _) in TURNS {
        let mut desk = able();
        of(&mut desk, thread, |app| app.composer = "a prompt".into());
        drop_one(&mut desk, thread, &file);
        asked(&mut desk, thread);
        assert!(!desk.shows("shot.png"));
        press_in(&mut desk, thread);
        write(&mut desk, "blue");
        desk.sent();
        desk.key(ENTER, NONE);
        let sent = command(&mut desk);
        assert_eq!(sent["answers"], json!({"q": "blue"}));
        desk.answer(&sent, None);
        ended(&mut desk, thread);
        // The prompt still has it, and waits.
        assert!(shows_in(&mut desk, thread, "shot.png"));
        press_in(&mut desk, thread);
        desk.key(ENTER, NONE);
        assert_eq!(desk.commands(), [] as [Value; 0]);
        assert!(toasts(&mut desk).iter().any(|said| said == PROMPT_WAITS));
        take_out(&mut desk, "shot.png");
    }
}

/// The question ends while a file is read for its answer: the prompt has it, with all its rules,
/// where the thread is on screen as where it was left meanwhile.
#[test]
fn a_question_that_ends_leaves_its_files_to_the_prompt() {
    for (thread, other) in TURNS {
        for taken_back in [true, false] {
            let folder = Folder::new();
            let file = stuck(&folder, "shot.png");
            let mut desk = able();
            asked(&mut desk, thread);
            drop_one(&mut desk, thread, &file);
            ended(&mut desk, thread);
            assert!(shows_in(&mut desk, thread, "shot.png"));
            assert_eq!(prompt_waits(&mut desk, other), 0);
            press_in(&mut desk, thread);
            write(&mut desk, "go");
            desk.sent();
            desk.key(ENTER, NONE);
            assert_eq!(desk.commands(), [] as [Value; 0]);
            assert!(toasts(&mut desk).iter().any(|said| said == PROMPT_WAITS));
            if taken_back {
                take_out(&mut desk, "shot.png");
                press_in(&mut desk, thread);
                desk.key(ENTER, NONE);
                assert_eq!(command(&mut desk)["type"], "message.dispatch");
                assert!(!desk.shows("shot.png"));
            } else {
                answers(&file, &pixel());
                wait(&mut desk, |desk| prompt_holds(desk, thread) == (1, 0));
                assert_eq!(prompt_waits(&mut desk, thread), 0);
                assert_eq!(text_of(&mut desk, thread), "go");
            }
        }
    }

    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    let mut desk = Desk::new();
    let environment = &mut desk.app().state.config["environment"];
    environment["capabilities"]["questionAttachments"] = json!(true);
    desk.ask(name());
    drop_one(&mut desk, "a", &file);
    desk.question_is("resolved");
    desk.steps(1);
    assert_eq!(desk.app().files_being_read(None).len(), 1);
    desk.select("b");
    assert!(!desk.shows("shot.png"));
    desk.select("a");
    assert!(shows_in(&mut desk, "a", "shot.png"));
    desk.select("b");
    answers(&file, &pixel());
    settle(&mut desk);
    assert_eq!(prompt_holds(&mut desk, "b"), (0, 0));
    desk.select("a");
    assert_eq!(prompt_holds(&mut desk, "a"), (1, 0));
}

/// What is read for the answer shown in `thread`. A file chooser holds it weakly.
pub(super) fn queue(desk: &mut Desk, thread: &str) -> Incoming {
    of(desk, thread, |app| {
        let mode = app.composer_mode(false);
        app.attach_here(&mode)
    })
}

/// `file` is chosen for `queue`, if somebody still waits for it.
pub(super) fn chosen(desk: &mut Desk, queue: Option<Incoming>, file: &Path) {
    let file = Arc::new(Dropped(file.to_path_buf()));
    let queue = queue.expect("somebody waits for it");
    crate::ui::attachments::add_dropped_files(&queue, &desk.harness.ctx, vec![file]);
    drop(queue);
    desk.steps(2);
}

/// The answer left without what a chooser had not brought: what comes then is not shown as its own,
/// unless it comes back. What is attached anew is waited for anew.
#[test]
fn an_answer_that_left_shows_no_file_more() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    for (thread, _) in TURNS {
        let mut desk = able();
        asked(&mut desk, thread);
        press_in(&mut desk, thread);
        write(&mut desk, "blue");
        let first = Arc::downgrade(&queue(&mut desk, thread));
        let enter = |desk: &mut Desk| {
            press_in(desk, thread);
            desk.sent();
            desk.key(ENTER, NONE);
            desk.commands()
        };
        assert_eq!(enter(&mut desk), [] as [Value; 0]);
        desk.steps(4 * 16);
        let _second = Arc::downgrade(&queue(&mut desk, thread));
        assert_eq!(enter(&mut desk), [] as [Value; 0]);
        desk.steps(4 * 16);
        let sent = enter(&mut desk).remove(0);
        chosen(&mut desk, first.upgrade(), &file);
        assert!(!desk.shows("shot.png"));
        desk.answer(&sent, Some("Not now."));
        desk.steps(2);
        assert!(shows_in(&mut desk, thread, "shot.png"));
        take_out(&mut desk, "shot.png");
    }
}

/// The question ends under an open chooser, and the thread is left: what is chosen is for the
/// prompt of that thread.
#[test]
fn a_chooser_left_open_by_a_question_brings_to_the_prompt() {
    let folder = Folder::new();
    let notes = folder.file("notes.txt", b"abc");
    let mut desk = Desk::new();
    let environment = &mut desk.app().state.config["environment"];
    environment["capabilities"]["questionAttachments"] = json!(true);
    desk.ask(name());
    let open = Arc::downgrade(&queue(&mut desk, "a"));
    desk.question_is("resolved");
    desk.steps(2);
    // While it brings something, the prompt does not leave without it.
    let brings = open.upgrade().expect("the prompt waits for it");
    desk.app().composer = "go".into();
    press_in(&mut desk, "a");
    desk.sent();
    desk.key(ENTER, NONE);
    assert_eq!(desk.commands(), [] as [Value; 0]);
    assert_eq!(toasts(&mut desk), [PROMPT_WAITS]);
    drop(brings);
    desk.select("b");
    chosen(&mut desk, open.upgrade(), &notes);
    settle(&mut desk);
    assert_eq!(prompt_holds(&mut desk, "b"), (0, 0));
    desk.select("a");
    assert_eq!(prompt_holds(&mut desk, "a"), (0, 1));
    drop(open);
    desk.steps(2);
    let prompt = desk.app().incoming_images.clone();
    assert_eq!(crate::ui::attachments::joined(&prompt), 0, "nor followed");
    drop(prompt);
    let waits = crate::ui::attachments::expected(&desk.app().incoming_images);
    assert!(!waits, "nothing is left to wait for");
}

/// An answer waits for as many files as a message, however many times some are dropped.
#[test]
fn an_answer_waits_for_a_hundred_files() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    let mut desk = able();
    asked(&mut desk, "a");
    for _ in 0..2 {
        drop_all_on(&mut desk, "a", &vec![file.clone(); 60]);
        desk.steps(1);
    }
    let waited = of(&mut desk, "a", |app| {
        let mode = app.composer_mode(false);
        app.files_being_read(app.active_question(&mode)).len()
    });
    assert_eq!(waited, 100);
    let said = "You can attach up to 100 files per message.";
    assert_eq!(toasts(&mut desk), [said]);
}

/// What an answer cannot take is not read: nothing would show it, and a lost disk would keep it.
#[test]
fn a_file_refused_is_not_read() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    let mut desk = able();
    let environment = &mut desk.app().state.config["environment"];
    environment["capabilities"]["questionAttachments"] = json!(false);
    asked(&mut desk, "a");
    drop_one(&mut desk, "a", &file);
    let said = "Update this server to send files with question answers";
    assert_eq!(toasts(&mut desk), [said]);
    assert_eq!(desk.app().drafts.questions.readings(), 0);
}

/// A folder is linked to in the words of the answer, in place of an option picked before. Too late
/// for them, it is in the prompt's.
#[test]
fn a_folder_dropped_on_an_answer_is_a_link_in_it() {
    let folder = Folder::new();
    let docs = folder.0.join("docs");
    std::fs::create_dir(&docs).expect("a folder");
    let words = |desk: &mut Desk, thread: &str| {
        of(desk, thread, |app| {
            let mode = app.composer_mode(false);
            let question = app.active_question(&mode).expect("a question").clone();
            app.question_draft(&question)
        })
    };
    for (thread, _) in TURNS {
        let mut desk = able();
        ask_in(&mut desk, thread, &which());
        press_in(&mut desk, thread);
        write(&mut desk, "see");
        drop_one(&mut desk, thread, &docs);
        wait(&mut desk, |desk| words(desk, thread).custom != "see");
        let linked = words(&mut desk, thread).custom;
        assert!(linked.starts_with("see [docs]("), "{linked:?}");
        // Whoever goes on writing does so after it.
        desk.steps(1);
        write(&mut desk, "first");
        assert_eq!(words(&mut desk, thread).custom, format!("{linked}first"));
        assert_eq!(text_of(&mut desk, thread), "");

        of(&mut desk, thread, |app| {
            let mode = app.composer_mode(false);
            let question = app.active_question(&mode).expect("a question").clone();
            app.pick_answer(&question, "Unit");
        });
        drop_one(&mut desk, thread, &docs);
        wait(&mut desk, |desk| !words(desk, thread).custom.is_empty());
        assert!(words(&mut desk, thread).selected.is_empty());

        // The answer left, tired of waiting for a chooser.
        let chooser = Arc::downgrade(&queue(&mut desk, thread));
        press_in(&mut desk, thread);
        desk.key(ENTER, NONE);
        desk.steps(4 * 16);
        desk.sent();
        desk.key(ENTER, NONE);
        command(&mut desk);
        chosen(&mut desk, chooser.upgrade(), &docs);
        wait(&mut desk, |desk| text_of(desk, thread).contains("[docs]("));
    }
}

/// An upload that failed is tried again from the answer, as from a message.
#[test]
fn an_answers_file_is_uploaded_again() {
    for (thread, _) in TURNS {
        let mut desk = able();
        asked(&mut desk, thread);
        attach(&mut desk, thread, "a.txt", Some(Err("Too large.".into())));
        press_in(&mut desk, thread);
        desk.sent();
        desk.key(ENTER, NONE);
        let said = "'a.txt' could not be uploaded: Too large. Try again, or remove it.";
        assert!(toasts(&mut desk).iter().any(|toast| toast == said));
        desk.click("Upload failed · Retry");
        let asked = desk.requests();
        let mut keys = asked.iter().map(|(key, _, _)| key);
        assert!(keys.any(|key| key == "file-upload:id-a.txt"), "{asked:?}");
        let ended = ("id-a.txt".to_owned(), "up-again".to_owned(), Ok(()));
        desk.app().file_uploads.lock().expect("ends").push(ended);
        desk.steps(2);
        press_in(&mut desk, thread);
        desk.key(ENTER, NONE);
        let sent = command(&mut desk);
        assert_eq!(
            sent["attachmentsByQuestionId"]["q"][0]["id"],
            json!("up-again")
        );
    }
}

/// The composer is folded when a question takes its place: the answer has all of it, the files being
/// read for it too, and its prompt is not found folded over one of them.
#[test]
fn a_question_over_a_folded_composer_has_its_files() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    for (thread, _) in TURNS {
        let mut desk = able();
        content(&mut desk, thread, conversation(thread, 200));
        desk.steps(5);
        let over = box_of(&mut desk, thread).center() - egui::vec2(0.0, 300.0);
        let line = |desk: &mut Desk| box_of(desk, thread).height() == LINE;
        wheel_at(&mut desk, over, 300.0);
        assert!(line(&mut desk), "folded");
        asked(&mut desk, thread);
        let open = box_of(&mut desk, thread).height();
        assert!(open > LINE);
        drop_one(&mut desk, thread, &file);
        assert!(shows_in(&mut desk, thread, "shot.png"));
        assert!(box_of(&mut desk, thread).height() > open);
        press_in(&mut desk, thread);
        write(&mut desk, "blue");
        wheel_at(&mut desk, over, 300.0);
        assert!(shows_in(&mut desk, thread, "shot.png"));
        let texts = desk.texts();
        let words = texts.iter().find(|(text, _)| text == "blue");
        let chip = texts.iter().find(|(text, _)| text == "shot.png");
        let (_, words) = words.expect("the answer shows");
        let (_, chip) = chip.expect("its file shows");
        assert!(words.top() > chip.bottom(), "{words:?} under {chip:?}");

        // Its words and its file are the prompt's once it ends: neither is folded away.
        ended(&mut desk, thread);
        of(&mut desk, thread, |app| app.composer.clear());
        wheel_at(&mut desk, over, 300.0);
        assert!(shows_in(&mut desk, thread, "shot.png"));
        take_out(&mut desk, "shot.png");
        wheel_at(&mut desk, over, 300.0);
        assert!(line(&mut desk), "nothing keeps it whole");
    }
}

/// What a composer waits for is not words alone: a command does not leave it behind, and no
/// suggestion is written over it.
#[test]
fn a_command_waits_for_a_file_being_read() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    for (thread, _) in TURNS {
        let mut desk = super::composer_commands::after_a_turn();
        press_in(&mut desk, thread);
        drop_one(&mut desk, thread, &file);
        // The space closes the menu.
        write(&mut desk, "/clear ");
        desk.sent();
        desk.key(ENTER, NONE);
        assert_eq!(text_of(&mut desk, thread), "/clear ");
        assert!(toasts(&mut desk).iter().any(|said| said == PROMPT_WAITS));

        let mut desk = super::suggested_prompt::suggested();
        let suggestion = format!("Test {thread}");
        assert!(desk.shows(&suggestion));
        drop_one(&mut desk, thread, &file);
        assert!(!desk.shows(&suggestion));
        take_out(&mut desk, "shot.png");
        desk.steps(1);
        assert!(desk.shows(&suggestion));
    }
}
