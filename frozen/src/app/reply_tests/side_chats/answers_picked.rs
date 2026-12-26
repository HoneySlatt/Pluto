//! An option picked after something was given to an answer stands, however late that is read: files
//! and links wait beside the text that the option replaced, and are back once the question ends.

use std::path::PathBuf;
use std::sync::Arc;

use egui_kittest::kittest::Queryable;

use super::super::files_being_read::{answers, pixel, settle, stuck};
use super::super::large_images::{Folder, drop_all_on, wait};
use super::super::side_by_side::ask_in;
use super::super::work_locally::toasts;
use super::answer_files::{able, press_in, which};
use super::answers_being_read::{
    chosen, drop_one, ended, held, prompt_holds, queue, shows_in, two_questions,
};
use super::two_composers::{TURNS, of, text_of, write};
use super::*;
use crate::requests::DraftAnswer;

const ENTER: egui::Key = egui::Key::Enter;
const ASIDE: &str = "Your files were set aside";
const LINK_ASIDE: &str = "The link to your folder was set aside";

fn pick(desk: &mut Desk, thread: &str, value: &str) {
    of(desk, thread, |app| {
        let mode = app.composer_mode(false);
        let question = app.active_question(&mode).expect("a question").clone();
        app.pick_answer(&question, value);
    });
    desk.steps(1);
}

/// The answer to the question shown.
fn answer(desk: &mut Desk, thread: &str) -> DraftAnswer {
    of(desk, thread, |app| {
        let mode = app.composer_mode(false);
        let question = app.active_question(&mode).expect("a question").clone();
        app.question_draft(&question)
    })
}

fn is_told(desk: &mut Desk, title: &str) -> bool {
    toasts(desk).iter().any(|said| said == title)
}

fn folder_in(folder: &Folder) -> PathBuf {
    let docs = folder.0.join("docs");
    std::fs::create_dir(&docs).expect("a folder");
    docs
}

/// Nothing is left to read for the answers.
fn all_came(desk: &mut Desk) {
    wait(desk, |desk| desk.app().drafts.questions.readings() == 0);
    desk.steps(1);
}

/// A file, then a folder, each behind a slow disk, given to the first of two questions; an option is
/// picked in their place, and the second question shows. The pick leaves alone, before they are read
/// or after.
#[test]
fn an_option_picked_after_a_drop_stands() {
    for (thread, _) in TURNS {
        for with_a_folder in [false, true] {
            for read_first in [false, true] {
                let folder = Folder::new();
                let slow = stuck(&folder, "shot.png");
                let behind = if with_a_folder {
                    folder_in(&folder)
                } else {
                    folder.file("notes.txt", b"abc")
                };
                let mut desk = able();
                two_questions(&mut desk, thread, &which());
                drop_all_on(&mut desk, thread, &[slow.clone(), behind]);
                desk.steps(1);
                assert!(shows_in(&mut desk, thread, "shot.png"));
                pick(&mut desk, thread, "Unit");
                assert!(is_told(&mut desk, ASIDE), "{:?}", toasts(&mut desk));
                assert!(!desk.shows("Reading…"));
                press_in(&mut desk, thread);
                desk.key(ENTER, NONE);
                desk.steps(1);
                write(&mut desk, "here");

                if read_first {
                    answers(&slow, &pixel());
                    all_came(&mut desk);
                    assert_eq!(answer(&mut desk, thread).custom, "here");
                    assert_eq!(held(&mut desk, thread), (0, 0));
                    assert_eq!(is_told(&mut desk, LINK_ASIDE), with_a_folder);
                    desk.harness.get_by_label("Previous question").click();
                    desk.steps(2);
                    assert_eq!(answer(&mut desk, thread).selected, ["Unit"]);
                    assert_eq!(answer(&mut desk, thread).custom, "");
                    assert_eq!(held(&mut desk, thread), (0, 0));
                    desk.read();
                    desk.click("Next");
                }
                desk.read();
                desk.sent();
                desk.click("Submit");
                let sent = command(&mut desk);
                assert_eq!(sent["answers"], json!({"q": "Unit", "p": "here"}));
                assert!(sent.get("attachmentsByQuestionId").is_none(), "{sent}");
                desk.answer(&sent, None);
                ended(&mut desk, thread);
                if !read_first {
                    assert!(shows_in(&mut desk, thread, "shot.png"));
                    answers(&slow, &pixel());
                }
                let files = usize::from(!with_a_folder);
                wait(&mut desk, |desk| prompt_holds(desk, thread) == (1, files));
                settle(&mut desk);
                let linked = text_of(&mut desk, thread).contains("[docs](");
                assert_eq!(linked, with_a_folder);
            }
        }
    }
}

/// The option gives way again: what was given before it is the answer's, as what was read then.
#[test]
fn what_is_read_follows_the_answer_both_ways() {
    for (thread, _) in TURNS {
        let folder = Folder::new();
        let slow = stuck(&folder, "shot.png");
        let mut desk = able();
        ask_in(&mut desk, thread, &which());
        drop_one(&mut desk, thread, &slow);
        pick(&mut desk, thread, "Unit");
        assert!(!desk.shows("Reading…"));
        press_in(&mut desk, thread);
        write(&mut desk, "mine");
        assert!(shows_in(&mut desk, thread, "shot.png"));
        // Given now, it waits behind the first.
        drop_one(&mut desk, thread, &folder.file("notes.txt", b"abc"));
        settle(&mut desk);
        assert_eq!(held(&mut desk, thread), (0, 0));
        answers(&slow, &pixel());
        wait(&mut desk, |desk| held(desk, thread) == (1, 1));
        assert_eq!(answer(&mut desk, thread).custom, "mine");
    }
}

/// What is given with an option stays with the one picked after it, where words would not: the file
/// joins the answer, and the link is set aside.
#[test]
fn another_option_keeps_the_files_and_no_link() {
    for (thread, _) in TURNS {
        let folder = Folder::new();
        let slow = stuck(&folder, "shot.png");
        let docs = folder_in(&folder);
        let mut desk = able();
        ask_in(&mut desk, thread, &which());
        pick(&mut desk, thread, "Unit");
        drop_all_on(&mut desk, thread, &[slow.clone(), docs]);
        pick(&mut desk, thread, "Interface");
        assert!(shows_in(&mut desk, thread, "shot.png"));
        assert_eq!(toasts(&mut desk), [] as [&str; 0]);
        // Given to the option that was picked last, it is read without the first ones.
        drop_one(&mut desk, thread, &folder.file("notes.txt", b"abc"));
        wait(&mut desk, |desk| held(desk, thread) == (0, 1));

        press_in(&mut desk, thread);
        desk.sent();
        desk.key(ENTER, NONE);
        assert_eq!(desk.commands(), [] as [Value; 0], "it waits for the file");
        answers(&slow, &pixel());
        wait(&mut desk, |desk| held(desk, thread) == (1, 1));
        all_came(&mut desk);
        assert!(is_told(&mut desk, LINK_ASIDE));
        assert_eq!(answer(&mut desk, thread).selected, ["Interface"]);
        assert_eq!(answer(&mut desk, thread).custom, "");
        ended(&mut desk, thread);
        assert!(text_of(&mut desk, thread).contains("[docs]("));
        assert_eq!(prompt_holds(&mut desk, thread), (1, 1));
    }
}

/// Files of the same question that wait apart show together, and each can be taken back.
#[test]
fn files_given_before_and_after_an_option_are_taken_back() {
    for (thread, _) in TURNS {
        let folder = Folder::new();
        let files = [stuck(&folder, "one.png"), stuck(&folder, "two.png")];
        let mut desk = able();
        ask_in(&mut desk, thread, &which());
        pick(&mut desk, thread, "Unit");
        drop_one(&mut desk, thread, &files[0]);
        pick(&mut desk, thread, "Interface");
        drop_one(&mut desk, thread, &files[1]);
        for name in ["two.png", "one.png"] {
            assert!(shows_in(&mut desk, thread, name));
            super::super::files_being_read::take_out(&mut desk, name);
            desk.steps(1);
            assert!(!desk.shows(name));
        }
        assert_eq!(desk.app().drafts.questions.readings(), 0);
    }
}

/// A chooser that was open when the option was picked shows nothing then: what it brings is set
/// aside with a word, which names the thread where another one is on screen.
#[test]
fn what_a_chooser_brings_after_the_option_is_set_aside() {
    let folder = Folder::new();
    let notes = folder.file("notes.txt", b"abc");
    for elsewhere in [false, true] {
        let mut desk = Desk::new();
        let environment = &mut desk.app().state.config["environment"];
        environment["capabilities"]["questionAttachments"] = json!(true);
        desk.ask(which());
        let chooser = Arc::downgrade(&queue(&mut desk, "a"));
        pick(&mut desk, "a", "Unit");
        assert!(!is_told(&mut desk, ASIDE));
        if elsewhere {
            desk.select("b");
        }
        chosen(&mut desk, chooser.upgrade(), &notes);
        drop(chooser);
        all_came(&mut desk);
        assert!(is_told(&mut desk, ASIDE));
        assert_eq!(desk.shows("In “Thread a”."), elsewhere);
        if elsewhere {
            desk.select("a");
        }
        assert_eq!(held(&mut desk, "a"), (0, 0));
        desk.question_is("resolved");
        desk.steps(2);
        assert_eq!(prompt_holds(&mut desk, "a"), (0, 1));
    }
}

/// What is set aside has the bound of an answer.
#[test]
fn a_hundred_files_are_set_aside() {
    for (thread, _) in TURNS {
        let mut desk = able();
        ask_in(&mut desk, thread, &which());
        let many = queue(&mut desk, thread);
        pick(&mut desk, thread, "Unit");
        for number in 0..101 {
            push(&many, &format!("{number}.txt"));
        }
        drop(many);
        all_came(&mut desk);
        assert!(is_told(
            &mut desk,
            "You can attach up to 100 files per message."
        ));
        ended(&mut desk, thread);
        assert_eq!(prompt_holds(&mut desk, thread), (0, 100));
    }
}
