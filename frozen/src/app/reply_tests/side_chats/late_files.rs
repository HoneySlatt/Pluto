//! What is read while a queued message is edited is for the prompt, which waits behind it: a queued
//! message takes no file. Nothing of it is lost, however the edit ends.

use std::path::{Path, PathBuf};

use super::super::files_being_read::{answers, pixel, settle, stuck};
use super::super::large_images::{Folder, drop_all_on, wait};
use super::super::work_locally::toasts;
use super::answers_being_read::{asked, ended, prompt_holds, shows_in};
use super::two_composers::{TURNS, both_run, of, press_in, text_of, write};
use super::*;
use crate::ui::queue::QueuedRun;

const ENTER: egui::Key = egui::Key::Enter;
const ADDED: &str = "Added to your prompt";

/// Opens the queued message of `thread` in its composer.
fn edit(desk: &mut Desk, thread: &str) {
    let ctx = desk.harness.ctx.clone();
    assert!(of(desk, thread, |app| app.edit_latest_queued(&ctx)));
    desk.steps(2);
}

/// How many images and files wait with the prompt of `thread`, behind the queued message.
fn aside(desk: &mut Desk, thread: &str) -> (usize, usize) {
    of(desk, thread, |app| {
        let prompt = app.prompt_aside().expect("a queued message is edited");
        (prompt.images.len(), prompt.files.len())
    })
}

/// What is given: a picture whose disk is slow, and what waits behind it.
fn given(folder: &Folder) -> [PathBuf; 3] {
    let docs = folder.0.join("docs");
    std::fs::create_dir(&docs).expect("a folder");
    let notes = folder.file("notes.txt", b"abc");
    [stuck(folder, "shot.png"), notes, docs]
}

/// The picture, the file and the link to the folder are the prompt's, which has the composer back.
fn is_whole(desk: &mut Desk, thread: &str, docs: &Path) {
    desk.steps(2);
    assert_eq!(prompt_holds(desk, thread), (1, 1), "{thread}");
    let link = crate::ui::command_menu::file_link(docs.to_str().expect("a path"));
    assert_eq!(text_of(desk, thread), format!("kept {link} "));
    let requests = desk.requests();
    let mut methods = requests.iter().map(|(_, method, _)| method);
    let deleted = methods.any(|method| *method == "attachments.delete");
    assert!(!deleted, "{requests:?}");
}

/// Given to an answer whose question ends, or to the prompt itself, before a queued message was
/// opened: saved or cancelled, the edit leaves it to the prompt.
#[test]
fn what_is_read_during_an_edit_is_the_prompts() {
    for (thread, _) in TURNS {
        for to_an_answer in [true, false] {
            for saved in [true, false] {
                let folder = Folder::new();
                let all = given(&folder);
                let mut desk = both_run();
                let environment = &mut desk.app().state.config["environment"];
                environment["capabilities"]["questionAttachments"] = json!(true);
                of(&mut desk, thread, |app| app.composer = "kept".into());
                if to_an_answer {
                    asked(&mut desk, thread);
                }
                drop_all_on(&mut desk, thread, &all);
                desk.steps(1);
                assert!(shows_in(&mut desk, thread, "shot.png"));
                edit(&mut desk, thread);
                if to_an_answer {
                    ended(&mut desk, thread);
                }
                let queued = format!("queued in {thread}");
                assert_eq!(text_of(&mut desk, thread), queued);
                assert!(!desk.shows("Reading…"), "it is not the queued message's");

                desk.sent();
                answers(&all[0], &pixel());
                wait(&mut desk, |desk| aside(desk, thread) == (1, 1));
                settle(&mut desk);
                assert_eq!(text_of(&mut desk, thread), queued);
                assert_eq!(prompt_holds(&mut desk, thread), (0, 0));
                assert_eq!(toasts(&mut desk).last().map(String::as_str), Some(ADDED));
                if saved {
                    press_in(&mut desk, thread);
                    of(&mut desk, thread, |app| app.composer.push('!'));
                    desk.key(ENTER, NONE);
                    let sent = command(&mut desk);
                    assert_eq!(sent["type"], "queued-run.edit");
                    assert_eq!(sent["text"], format!("{queued}!"));
                } else {
                    desk.click("Cancel");
                    assert_eq!(desk.commands(), [] as [Value; 0]);
                }
                is_whole(&mut desk, thread, &all[2]);
            }
        }
    }
}

/// A file still read when the edit ends is the prompt's again, with its chip, and holds it.
#[test]
fn an_edit_is_not_held_by_the_files_of_the_prompt() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    for (thread, _) in TURNS {
        let mut desk = both_run();
        edit(&mut desk, thread);
        // Dropped on the queued message, which takes none.
        drop_all_on(&mut desk, thread, std::slice::from_ref(&file));
        press_in(&mut desk, thread);
        write(&mut desk, "!");
        desk.sent();
        desk.key(ENTER, NONE);
        assert_eq!(command(&mut desk)["type"], "queued-run.edit");
        assert!(shows_in(&mut desk, thread, "shot.png"));
        desk.key(ENTER, NONE);
        desk.steps(1);
        assert_eq!(desk.commands(), [] as [Value; 0]);
        let waits = "Wait for the attachments to be read.";
        assert!(toasts(&mut desk).iter().any(|said| said == waits));
        super::super::files_being_read::take_out(&mut desk, "shot.png");
    }
}

/// The message starts while it is edited: what was written stays, beside the files that came.
#[test]
fn an_edit_that_its_run_ends_keeps_its_words_and_the_files() {
    for (thread, _) in TURNS {
        let folder = Folder::new();
        let notes = folder.file("notes.txt", b"abc");
        let mut desk = both_run();
        edit(&mut desk, thread);
        of(&mut desk, thread, |app| app.composer.push('!'));
        drop_all_on(&mut desk, thread, std::slice::from_ref(&notes));
        wait(&mut desk, |desk| aside(desk, thread) == (0, 1));
        let run = json!({"id": "r2", "threadId": thread, "ordinal": 2, "status": "running",
            "userMessageId": "m2", "requestedAt": AT, "activeAttemptId": "t"});
        desk.update_of(thread, "run.updated", run);
        desk.steps(2);
        assert_eq!(text_of(&mut desk, thread), format!("queued in {thread}!"));
        assert_eq!(prompt_holds(&mut desk, thread), (0, 1));
        assert!(desk.shows("Your unsaved edit was kept in the composer."));
    }
}

/// The page of a new design shares the composer's files: those given there while a queued message is
/// open do not go with it, nor are lost with it.
#[test]
fn a_picture_left_in_the_edit_is_the_prompts() {
    let folder = Folder::new();
    let mut desk = both_run();
    edit(&mut desk, "a");
    desk.app().page = Some(crate::app::Page::Design);
    desk.steps(2);
    let shot = folder.file("shot.png", &pixel());
    drop_all_on(&mut desk, "a", &[shot, folder.file("notes.txt", b"abc")]);
    wait(&mut desk, |desk| desk.app().composer_files.len() == 1);
    assert_eq!(prompt_holds(&mut desk, "a"), (1, 1));
    desk.app().page = None;
    desk.steps(2);
    // It shows there: saving would leave it behind, and says so.
    let ctx = desk.harness.ctx.clone();
    desk.sent();
    desk.app().save_queued_edit(&ctx);
    assert_eq!(desk.commands(), [] as [Value; 0]);

    // Another queued message is opened, then left.
    let other = QueuedRun {
        run_id: "r2".into(),
        text: "another".into(),
        attachments: Vec::new(),
    };
    desk.app().begin_queued_edit(&ctx, "a", &other);
    assert_eq!(prompt_holds(&mut desk, "a"), (0, 0));
    assert_eq!(aside(&mut desk, "a"), (1, 1));
    desk.app().end_queued_edit(&ctx);
    assert_eq!(prompt_holds(&mut desk, "a"), (1, 1));
    assert_eq!(text_of(&mut desk, "a"), "");
}

/// The prompt that waits takes no more files than one that shows.
#[test]
fn a_prompt_behind_an_edit_takes_a_hundred_files() {
    for (thread, _) in TURNS {
        let mut desk = both_run();
        edit(&mut desk, thread);
        let many = of(&mut desk, thread, |app| app.incoming_images.clone());
        for number in 0..101 {
            push(&many, &format!("{number}.txt"));
        }
        drop(many);
        desk.steps(2);
        assert_eq!(aside(&mut desk, thread), (0, 100));
        let said = "You can attach up to 100 files per message.";
        assert!(toasts(&mut desk).iter().any(|toast| toast == said));
    }
}
