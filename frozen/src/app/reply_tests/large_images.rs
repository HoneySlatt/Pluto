//! What is dropped on a composer: a large image made smaller before it is sent, and a folder that
//! the prompt links to.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::side_chats::two_composers::{Dropped, TURNS, box_of, of, press_in, text_of, two, write};
use super::work_locally::toasts;
use super::*;

/// A folder of files for one test, which goes with it.
pub(super) struct Folder(pub(super) PathBuf);

impl Folder {
    pub(super) fn new() -> Self {
        let path = std::env::temp_dir().join(format!("pluto-drop-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    pub(super) fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).expect("a file");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A screenshot of these sizes, where nothing repeats.
fn screenshot(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([
            (x * y % 251) as u8,
            (x * 7 % 256) as u8,
            (y * 13 % 256) as u8,
        ])
    });
    let mut bytes = Cursor::new(Vec::new());
    let written = image.write_to(&mut bytes, image::ImageFormat::Png);
    written.expect("a PNG");
    bytes.into_inner()
}

/// Drops `path` on the composer of `thread`.
fn drop_on(desk: &mut Desk, thread: &str, path: &Path) {
    drop_all_on(desk, thread, &[path.to_owned()]);
}

/// Drops several files at once.
pub(super) fn drop_all_on(desk: &mut Desk, thread: &str, paths: &[PathBuf]) {
    let at = box_of(desk, thread).center();
    desk.harness.event(egui::Event::PointerMoved(at));
    desk.steps(1);
    for path in paths {
        let dropped = Arc::new(Dropped(path.clone()));
        desk.harness.input_mut().dropped_files.push(dropped);
    }
    desk.steps(1);
    desk.harness.input_mut().dropped_files.clear();
}

/// Whether something is still being read for `thread`.
pub(super) fn reading(desk: &mut Desk, thread: &str) -> bool {
    of(desk, thread, |app| {
        crate::ui::attachments::expected(&app.incoming_images)
    })
}

/// Waits for what is read for the composers.
pub(super) fn wait(desk: &mut Desk, done: impl Fn(&mut Desk) -> bool) {
    for _ in 0..2_000 {
        if done(desk) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
        desk.steps(1);
    }
    panic!("nothing came: {:?}", toasts(desk));
}

pub(super) fn images(desk: &mut Desk, thread: &str) -> usize {
    of(desk, thread, |app| app.composer_images.len())
}

/// The one that leaves is the smaller one, from the composer it fell on; nothing leaves without it.
#[test]
fn a_large_image_leaves_smaller() {
    let folder = Folder::new();
    let bytes = screenshot(2_400, 600);
    let file = folder.file("shot.png", &bytes);
    for (thread, other) in TURNS {
        let mut desk = two();
        press_in(&mut desk, thread);
        write(&mut desk, "look");
        // The thread that reads holds the queue: here it takes its time.
        let slow = of(&mut desk, thread, |app| app.incoming_images.clone());
        drop_on(&mut desk, thread, &file);
        desk.key(egui::Key::Enter, NONE);
        assert!(desk.commands().is_empty());
        assert_eq!(toasts(&mut desk), ["Wait for the attachments to be read."]);
        assert_eq!(text_of(&mut desk, thread), "look");
        drop(slow);

        wait(&mut desk, |desk| !reading(desk, thread));
        assert_eq!(images(&mut desk, thread), 1);
        assert_eq!(images(&mut desk, other), 0);
        desk.key(egui::Key::Enter, NONE);
        // The server keeps the image, then the message names it.
        let (_, _, sent) = desk.requests().remove(0);
        assert_eq!(sent["threadId"], thread);
        let sent = &sent["attachments"][0];
        assert_eq!(
            (&sent["name"], &sent["mimeType"]),
            (&json!("shot.png"), &json!("image/png"))
        );
        let data = sent["dataUrl"].as_str().expect("an image");
        let data = data.strip_prefix("data:image/png;base64,").expect("a PNG");
        use base64::Engine;
        let data = base64::engine::general_purpose::STANDARD.decode(data);
        let data = data.expect("its bytes");
        assert_eq!(sent["sizeBytes"], data.len());
        assert!(data.len() < bytes.len());
        let shown = image::load_from_memory(&data).expect("an image");
        assert_eq!((shown.width(), shown.height()), (2_000, 500));
    }
}

/// An image over the server's limit that cannot be made smaller still goes, as a file does.
#[test]
fn an_image_that_stays_too_large_goes_as_a_file() {
    let folder = Folder::new();
    let file = folder.file("broken.png", &vec![0; 10 * 1024 * 1024 + 1]);
    let mut desk = two();
    press_in(&mut desk, "a");
    drop_on(&mut desk, "a", &file);
    wait(&mut desk, |desk| !desk.app().composer_files.is_empty());
    let file = &desk.app().composer_files[0];
    assert_eq!(
        (&*file.name, file.size),
        ("broken.png", 10 * 1024 * 1024 + 1)
    );
    assert_eq!(images(&mut desk, "a"), 0);
}

/// The capture of a whole page is longer than any picture drawn here: it is made smaller, and one that
/// cannot be, for it moves or is cut, goes to the agent as it is.
#[test]
fn a_very_long_capture_is_attached() {
    let folder = Folder::new();
    let long = folder.file("page.png", &screenshot(400, 17_000));
    let mut moves = Vec::new();
    image::codecs::gif::GifEncoder::new(&mut moves)
        .encode(
            &[0; 20 * 17_000 * 3],
            20,
            17_000,
            image::ExtendedColorType::Rgb8,
        )
        .expect("a GIF");
    let mut cut = screenshot(2_400, 600);
    cut.truncate(cut.len() / 2);
    let whole = [
        folder.file("moves.gif", &moves),
        folder.file("cut.png", &cut),
    ];
    let mut desk = two();
    press_in(&mut desk, "a");
    drop_all_on(&mut desk, "a", &[&[long][..], &whole].concat());
    wait(&mut desk, |desk| !reading(desk, "a"));
    let attached = &desk.app().composer_images;
    let sent = image::load_from_memory(&attached[0].bytes).expect("an image");
    assert_eq!((sent.width(), sent.height()), (47, 2_000));
    let files = desk.app().composer_files.iter();
    let files: Vec<_> = files.map(|file| (&*file.name, file.size)).collect();
    let as_they_are = [("moves.gif", moves.len()), ("cut.png", cut.len())];
    assert_eq!(files, as_they_are.map(|(name, size)| (name, size as u64)));
    assert_eq!(toasts(&mut desk), [""; 0]);
}

/// Its link follows the words, and the caret follows the link.
#[test]
fn a_dropped_folder_becomes_a_link_to_it() {
    let folder = Folder::new();
    let notes = folder.0.join("old (notes)");
    std::fs::create_dir_all(&notes).expect("a folder");
    let root = folder.0.display();
    for (thread, other) in TURNS {
        let mut desk = two();
        press_in(&mut desk, thread);
        write(&mut desk, "Tidy");
        for _ in 0..3 {
            desk.key(egui::Key::ArrowLeft, NONE);
        }
        drop_on(&mut desk, thread, &notes.join(""));
        wait(&mut desk, |desk| text_of(desk, thread) != "Tidy");
        desk.steps(2);
        write(&mut desk, "please");
        let wanted = format!("Tidy [old (notes)]({root}/old%20%28notes%29) please");
        assert_eq!(text_of(&mut desk, thread), wanted);
        assert_eq!(text_of(&mut desk, other), "");
        assert_eq!(of(&mut desk, thread, |app| app.composer_files.len()), 0);
        desk.key(egui::Key::Enter, NONE);
        let sent = desk.commands_of("message.dispatch").remove(0);
        assert_eq!(
            (&sent["threadId"], &sent["text"]),
            (&json!(thread), &json!(wanted))
        );
    }
}

/// A path of this machine says nothing to a server on another.
#[test]
fn a_folder_is_not_linked_for_a_server_elsewhere() {
    let folder = Folder::new();
    let mut desk = two();
    desk.app().connect.server = "http://10.0.0.2:3773".into();
    press_in(&mut desk, "a");
    write(&mut desk, "Tidy");
    drop_on(&mut desk, "a", &folder.0);
    wait(&mut desk, |desk| !toasts(desk).is_empty());
    let said = "Folders can only be referenced on a server running on this computer";
    assert_eq!(toasts(&mut desk), [said]);
    assert_eq!(text_of(&mut desk, "a"), "Tidy");
}

/// Read after its thread was left, a folder joins that thread's draft.
#[test]
fn a_folder_read_late_joins_the_draft_it_fell_on() {
    let mut desk = Desk::new();
    let incoming = desk.app().incoming_images.clone();
    desk.app().composer = "Tidy".into();
    desk.open("b", json!({}));
    let read = Ok(Attached::Folder("/work/notes".into()));
    incoming.lock().expect("the queue").push(read);
    drop(incoming);
    desk.steps(2);
    assert_eq!(desk.app().composer, "");
    desk.open("a", json!({}));
    assert_eq!(desk.app().composer, "Tidy [notes](/work/notes) ");
}

/// On the New design screen the words are those of the brief.
#[test]
fn a_folder_dropped_on_a_new_design_joins_its_brief() {
    let mut desk = Desk::new();
    desk.app().page = Some(crate::app::Page::Design);
    desk.app().design_home.brief = "Like".into();
    let incoming = desk.app().incoming_images.clone();
    let read = Ok(Attached::Folder("/work/notes".into()));
    incoming.lock().expect("the queue").push(read);
    drop(incoming);
    desk.steps(2);
    assert_eq!(desk.app().design_home.brief, "Like [notes](/work/notes) ");
    assert_eq!(desk.app().composer, "");
}

/// A file chooser left open, or a clipboard that takes its time, brings nothing yet: the message
/// does not wait for it. What it brings later still finds its composer.
#[test]
fn nothing_waits_for_what_may_not_come() {
    let mut desk = two();
    let chooser = Arc::downgrade(&desk.app().incoming_images);
    press_in(&mut desk, "a");
    write(&mut desk, "go");
    assert!(crate::ui::attachments::expected(
        &desk.app().incoming_images
    ));
    desk.key(egui::Key::Enter, NONE);
    assert_eq!(desk.commands_of("message.dispatch")[0]["text"], "go");
    push(&chooser.upgrade().expect("the composer's"), "late.txt");
    desk.steps(1);
    assert_eq!(desk.app().composer_files[0].name, "late.txt");
}
