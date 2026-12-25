//! A file is on screen from the moment it is given to a composer. One whose disk no longer answers,
//! here a pipe that nobody writes in, is taken back like any other, and holds nothing after that.

use std::path::PathBuf;
use std::process::Command;

use egui_kittest::kittest::Queryable;

use super::large_images::{Folder, drop_all_on, images, reading, wait};
use super::side_chats::two_composers::{TURNS, box_of, of, press_in, text_of, two, write};
use super::work_locally::toasts;
use super::*;

/// A file whose read does not end.
pub(super) fn stuck(folder: &Folder, name: &str) -> PathBuf {
    let path = folder.0.join(name);
    let made = Command::new("mkfifo").arg(&path).status();
    assert!(made.expect("mkfifo").success());
    path
}

/// The disk answers at last, with `bytes`. Something must be reading `path`.
pub(super) fn answers(path: &std::path::Path, bytes: &[u8]) {
    use std::io::Write;
    let mut pipe = std::fs::OpenOptions::new().write(true).open(path);
    let written = pipe.as_mut().expect("the pipe").write_all(bytes);
    written.expect("a reader");
}

pub(super) fn pixel() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let image = image::RgbImage::new(1, 1);
    let written = image.write_to(&mut bytes, image::ImageFormat::Png);
    written.expect("a PNG");
    bytes.into_inner()
}

/// Presses the cross of the file `name`.
pub(super) fn take_out(desk: &mut Desk, name: &str) {
    let label = format!("Remove {name}");
    let at = desk.harness.get_by_label(&label).rect().center();
    desk.click_at(at);
}

fn files(desk: &mut Desk, thread: &str) -> Vec<String> {
    of(desk, thread, |app| {
        let files = app.composer_files.iter();
        files.map(|file| file.name.clone()).collect()
    })
}

/// Time for a reader to go as far as it can.
pub(super) fn settle(desk: &mut Desk) {
    std::thread::sleep(std::time::Duration::from_millis(250));
    desk.steps(3);
}

#[test]
fn a_file_that_is_never_read_shows_and_can_be_taken_back() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    for (thread, other) in TURNS {
        let mut desk = two();
        for each in [other, thread] {
            press_in(&mut desk, each);
            write(&mut desk, "go");
        }
        drop_all_on(&mut desk, thread, std::slice::from_ref(&file));
        desk.steps(1);
        let texts = desk.texts();
        let chip = texts.iter().find(|(text, _)| text == "shot.png");
        let (_, chip) = chip.expect("it shows from the drop on");
        assert!(box_of(&mut desk, thread).contains_rect(*chip));
        assert!(desk.shows("Reading…"));

        // Its message waits for it, and no other does.
        settle(&mut desk);
        desk.key(egui::Key::Enter, NONE);
        assert_eq!(desk.commands(), [] as [Value; 0]);
        assert_eq!(toasts(&mut desk), ["Wait for the attachments to be read."]);
        press_in(&mut desk, other);
        desk.key(egui::Key::Enter, NONE);
        let sent = desk.commands_of("message.dispatch");
        assert_eq!((sent.len(), &sent[0]["threadId"]), (1, &json!(other)));

        take_out(&mut desk, "shot.png");
        assert!(!desk.shows("shot.png"));
        assert!(!reading(&mut desk, thread));
        press_in(&mut desk, thread);
        desk.key(egui::Key::Enter, NONE);
        let sent = desk.commands_of("message.dispatch");
        assert_eq!((sent.len(), &sent[0]["threadId"]), (1, &json!(thread)));
        assert_eq!(text_of(&mut desk, thread), "");
    }
}

/// It waits with its thread, whose draft is kept.
#[test]
fn a_file_being_read_comes_back_with_its_thread() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    let mut desk = Desk::new();
    drop_all_on(&mut desk, "a", std::slice::from_ref(&file));
    desk.select("b");
    assert!(!desk.shows("shot.png"));
    desk.send("go");
    assert_eq!(desk.commands_of("message.dispatch").len(), 1);
    desk.select("a");
    assert!(desk.shows("shot.png") && desk.shows("Reading…"));
    // Read at last, it is attached as any other.
    answers(&file, &pixel());
    wait(&mut desk, |desk| images(desk, "a") == 1);
    assert!(!desk.shows("Reading…"));
}

#[test]
fn the_files_behind_one_that_is_never_read_are_read_without_it() {
    let folder = Folder::new();
    let first = stuck(&folder, "first.png");
    let second = stuck(&folder, "second.png");
    let [notes, more] = ["notes.txt", "more.txt"].map(|name| folder.file(name, b"abc"));
    let mut desk = two();
    drop_all_on(
        &mut desk,
        "a",
        &[first.clone(), notes, second.clone(), more],
    );
    settle(&mut desk);
    assert!(
        ["first.png", "notes.txt", "second.png", "more.txt"].map(|name| desk.shows(name))
            == [true; 4]
    );
    assert_eq!(files(&mut desk, "a"), [""; 0]);
    // One that waited its turn leaves the others where they are.
    take_out(&mut desk, "more.txt");
    settle(&mut desk);
    assert_eq!(files(&mut desk, "a"), [""; 0]);
    take_out(&mut desk, "first.png");
    wait(&mut desk, |desk| files(desk, "a") == ["notes.txt"]);
    assert!(desk.shows("second.png") && reading(&mut desk, "a"));

    // What was taken back does not come, however late it is read.
    answers(&first, &pixel());
    settle(&mut desk);
    assert_eq!(images(&mut desk, "a"), 0);
    answers(&second, &pixel());
    wait(&mut desk, |desk| !reading(desk, "a"));
    assert_eq!(images(&mut desk, "a"), 1);
    assert_eq!(files(&mut desk, "a"), ["notes.txt"]);
    assert_eq!(toasts(&mut desk), [""; 0]);
}

/// Each file given to a disk that does not answer keeps a thread: past a few, no more are read.
#[test]
fn a_disk_that_never_answers_keeps_few_threads() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    let notes = folder.file("notes.txt", b"abc");
    let mut desk = Desk::new();
    let mut tries = 0;
    while toasts(&mut desk).is_empty() {
        assert!(tries < 100, "one more thread each time");
        drop_all_on(&mut desk, "a", std::slice::from_ref(&file));
        desk.steps(1);
        // Each has begun to read before it is taken back.
        std::thread::sleep(std::time::Duration::from_millis(20));
        if desk.shows("Reading…") {
            take_out(&mut desk, "shot.png");
        }
        tries += 1;
    }
    assert!(tries > 16, "a composer beside those has room: {tries}");
    let said = "'shot.png' was not read: too many files wait for a disk that does not answer.";
    assert_eq!(toasts(&mut desk), [said]);
    assert!(!reading(&mut desk, "a"));
    // Once it answers, there is room again.
    answers(&file, b"");
    wait(&mut desk, |desk| {
        let read = files(desk, "a") == ["notes.txt"];
        // Its threads end one after the other.
        if !read && !reading(desk, "a") {
            drop_all_on(desk, "a", std::slice::from_ref(&notes));
        }
        read
    });
}

/// The same mount can be lost after it said how large the file is.
#[test]
fn uploads_that_never_end_keep_few_threads() {
    let mut desk = Desk::new();
    let key = desk.attach("notes.txt");
    // Each upload holds the list until it ends.
    let others = vec![desk.app().file_uploads.clone(); 200];
    let target = json!({"attachmentId": "stored", "relativeUrl": "/upload"});
    desk.receive(Event::Data(Route::Rpc(key), target));
    let upload = desk.app().composer_files[0].upload.clone();
    let said = "Too many other uploads have not ended.";
    assert_eq!(upload, Some(Err(said.into())));
    let deleted = desk.requests().remove(0);
    assert_eq!(deleted.1, "attachments.delete");
    drop(others);
    desk.click("Upload failed · Retry");
    let (key, _, _) = desk.requests().remove(0);
    let target = json!({"attachmentId": "again", "relativeUrl": "/upload"});
    desk.receive(Event::Data(Route::Rpc(key), target));
    let upload = desk.app().composer_files[0].upload.clone();
    assert_ne!(upload, Some(Err(said.into())));
}

/// More files than a message may hold are refused at once, by one notice.
#[test]
fn a_composer_waits_for_as_many_files_as_a_message_holds() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    let mut desk = Desk::new();
    drop_all_on(&mut desk, "a", &vec![file; 1_000]);
    desk.steps(2);
    let waited = crate::ui::attachments::files_being_read(&desk.app().incoming_images);
    assert_eq!(waited.len(), 100);
    let said = "You can attach up to 100 files per message.";
    assert_eq!(toasts(&mut desk), [said]);
}

/// The New design screen has the same files, and no composer.
#[test]
fn a_file_being_read_can_be_taken_out_of_a_new_design() {
    let folder = Folder::new();
    let file = stuck(&folder, "shot.png");
    let mut desk = Desk::new();
    desk.app().page = Some(crate::app::Page::Design);
    desk.steps(2);
    drop_all_on(&mut desk, "a", &[file]);
    desk.steps(1);
    assert!(desk.shows("shot.png") && desk.shows("Reading…"));
    assert!(desk.app().file_attachments().is_err());
    take_out(&mut desk, "shot.png");
    assert!(!desk.shows("shot.png"));
    assert_eq!(desk.app().file_attachments(), Ok(vec![]));
}

/// What says it is a small image, and never ends, does not fill the memory.
#[test]
fn a_file_without_end_is_not_read_whole() {
    let folder = Folder::new();
    let huge = folder.file("huge.png", b"");
    let opened = std::fs::OpenOptions::new().write(true).open(&huge);
    opened.expect("a file").set_len(1 << 40).expect("a size");
    let zeros = folder.0.join("zeros.png");
    std::os::unix::fs::symlink("/dev/zero", &zeros).expect("a link");
    let said = [
        (huge, "'huge.png' is too large to attach (50 MB at most)."),
        (zeros, "'zeros.png' is empty."),
    ];
    // Each alone: a notice goes away while a slow machine reads the other.
    for (file, said) in said {
        let mut desk = Desk::new();
        drop_all_on(&mut desk, "a", &[file]);
        wait(&mut desk, |desk| !reading(desk, "a"));
        assert_eq!(toasts(&mut desk), [said]);
    }
}
