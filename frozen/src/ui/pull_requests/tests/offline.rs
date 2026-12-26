//! The code of a pull request while the server is away: what was read stays, the page says what
//! waits for the connection, and nothing is drawn while nothing happens.

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{Key, Vec2};
use egui_kittest::kittest::NodeT;

use super::diffs::*;
use super::fake::*;
use super::remarks::{SIZE, add, plain, push};
use super::*;

const WAITS: &str = "The rest of the files is read once the server is back.";

fn many(from: usize) -> String {
    let names = (from..from + 60).map(|n| format!("file-{n:03}.rs"));
    names.map(|name| patch_of(&name, HUNK)).collect()
}

/// The first page of two, or the other one.
fn half(asked: &Value) -> Value {
    if !asked["cursor"].is_null() {
        return page(&many(60));
    }
    let mut first = page(&many(0));
    first["nextCursor"] = json!("2");
    first
}

fn assert_rests(forge: &mut Forge) {
    let rest = forge.client.rest();
    assert!(rest > Duration::from_secs(1), "it is drawn after {rest:?}");
}

#[test]
fn the_end_of_a_page_waits_for_the_connection() {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    let diffs = Diffs::say(&mut forge, |asked| Some((200, half(asked).to_string())));
    forge.open_code();
    forge.client.click_named("Show file tree");
    assert_eq!(diffs.asked(), [json!({})]);
    forge.client.lose_connection();
    forge.client.press(Key::End);
    assert_rests(&mut forge);
    let texts = forge.client.texts();
    assert!(
        forge.shows(WAITS) && !forge.shows("Loading more files..."),
        "{texts:?}"
    );
    // What reads them by a press waits too.
    assert!(
        forge
            .client
            .named("Load more files")
            .accesskit_node()
            .is_disabled()
    );
    forge.client.click("Load more files");
    assert_rests(&mut forge);
    assert_eq!(diffs.asked(), Vec::<Value>::new());

    // They are read by themselves once the server is back.
    forge.client.reconnect();
    forge.read_diffs();
    let asked = diffs.asked();
    assert!(asked.contains(&json!({"cursor": "2"})), "{asked:?}");
    assert!(!forge.shows(WAITS) && forge.shows("120 files"));
}

/// The file of a comment that waits is looked for on the next pages, wherever the reader is.
#[test]
fn a_comment_that_was_not_found_yet_waits_for_the_connection() {
    let mut forge = plain(Kind::GitHub);
    let (go, wait) = channel::<()>();
    let wait = Mutex::new(wait);
    let diffs = Diffs::say(&mut forge, move |asked| {
        wait.lock().unwrap().recv().ok()?;
        Some((200, half(asked).to_string()))
    });
    add(&mut forge, "turn(mill)", "Mine");
    push(&mut forge);
    forge.client.click("Load new commits");
    forge.serve();
    // The page was on its way, and comes all the same.
    forge.client.lose_connection();
    go.send(()).unwrap();
    forge.client.wait(|app| app.prs.fetches.is_empty());
    assert!(
        forge.client.has_named("file-000.rs"),
        "{:?}",
        forge.client.texts()
    );
    assert!(forge.shows("Review (1)"), "it waits");
    // The end of the page, which asks for the next one too, is far below the view.
    forge.client.harness.set_size(Vec2::new(SIZE.x, 500.0));
    forge.client.steps(3);
    let texts = forge.client.texts();
    let last = texts.iter().find(|(text, _)| text == "file-059.rs");
    assert!(last.is_none_or(|(_, at)| at.top() > 1_000.0), "{texts:?}");
    assert_rests(&mut forge);
    assert_eq!(diffs.asked(), [json!({})]);
}

/// What was read of the last commits stays, and is said to be of them.
#[test]
fn old_files_say_that_the_new_ones_wait_for_the_connection() {
    let mut forge = plain(Kind::GitHub);
    push(&mut forge);
    let gone = Arc::new(Mutex::new(Vec::<Value>::new()));
    let asked = gone.clone();
    let _diffs = Diffs::say(&mut forge, move |payload| {
        asked.lock().unwrap().push(payload.clone());
        None
    });
    forge.client.click("Load new commits");
    forge.serve();
    forge.client.lose_connection();
    forge.client.wait(|app| app.prs.fetches.is_empty());
    assert_eq!(gone.lock().unwrap().len(), 1);
    assert_rests(&mut forge);
    let texts = forge.client.texts();
    let why = "These files are of 0123456: no line can be chosen until those of the new commits are \
               read, once the server is back.";
    assert!(forge.mentions(why), "{texts:?}");
    assert!(!forge.shows("Retry"), "{texts:?}");
    // They are asked for by themselves then.
    forge.client.reconnect();
    forge.read_diffs();
    assert_eq!(gone.lock().unwrap().len(), 2);
}

/// The pull request may still have its review, once the server is back.
#[test]
fn a_comment_is_promised_without_the_connection() {
    let mut forge = plain(Kind::GitHub);
    add(&mut forge, "turn(mill)", "Mine");
    forge.client.lose_connection();
    forge.client.steps(3);
    let texts = forge.client.texts();
    assert!(
        forge.mentions("Pending. Sent when you submit the review"),
        "{texts:?}"
    );
}

/// Nothing is offered that cannot be done: neither to try again what could not be read, nor the
/// rest of it.
#[test]
fn nothing_is_tried_again_without_the_connection() {
    for (first, words, again) in [
        (false, "Couldn't load the changes", "Try again"),
        (true, "The rest of this diff could not be loaded. ", "Retry"),
    ] {
        let mut forge = Forge::acting(Kind::GitHub, SIZE);
        let _diffs = Diffs::say(&mut forge, move |asked| {
            let first = first && asked["cursor"].is_null();
            let mut said = small();
            said["nextCursor"] = json!("2");
            first.then(|| (200, said.to_string()))
        });
        forge.open_code();
        let texts = forge.client.texts();
        assert!(forge.mentions(words) && forge.shows(again), "{texts:?}");
        forge.client.lose_connection();
        forge.client.steps(3);
        let texts = forge.client.texts();
        assert!(forge.mentions(words) && !forge.shows(again), "{texts:?}");
        assert_rests(&mut forge);
    }
}

/// The tries of a lost server, and the words on it, follow the machine's clock. A slow machine had
/// one fall due while the tests above waited for the page to rest.
#[test]
fn no_try_of_a_lost_server_falls_due_while_a_page_is_watched() {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    let _diffs = Diffs::say(&mut forge, |_| Some((200, small().to_string())));
    forge.open_code();
    forge.client.lose_connection();
    assert_eq!(forge.client.app().link.next_try(), None);
    let rest = forge.client.rest();
    assert!(rest > Duration::from_secs(20), "it is drawn after {rest:?}");
}
