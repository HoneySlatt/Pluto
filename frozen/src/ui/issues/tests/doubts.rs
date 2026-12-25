//! What becomes of a write whose answer is a refusal, late, or lost: it is never sent twice, and
//! what nobody knows is said and read again.

use eframe::egui::Vec2;
use pluto_core::protocol::NO_RECEIPT;
use serde_json::{Value, json};

use super::fake::*;

const SIZE: Vec2 = Vec2::new(1440.0, 1400.0);
const MOVE: &str = "issues.setState";
const STATE: &str = "Issue state, Open";
const LOST: &str = "The answer was lost: it is not known whether the issue was closed.";

fn close(desk: &mut Desk) {
    desk.client.click_named(STATE);
    desk.client.click("Completed");
    desk.confirm("Confirm close?");
}

/// The closing of number 12 that was sent, its answer still on its way.
fn closing() -> Desk {
    let mut desk = Desk::new(SIZE);
    desk.open_issue(12, json!({}));
    desk.slow = vec![MOVE];
    close(&mut desk);
    assert_eq!(desk.writes().len(), 1);
    desk
}

/// The tracker closed it, whatever the client heard.
fn closed(desk: &mut Desk) {
    desk.held[0]["state"] = json!({"category": "closed", "name": "Completed",
        "closeReason": "completed"});
}

#[test]
fn one_write_at_a_time_for_an_issue() {
    let mut desk = closing();
    assert!(desk.shows("Closing..."));
    desk.client.click("Closing...");
    assert!(!desk.shows("Duplicate"), "{:?}", desk.client.texts());
    desk.client.click_named("Add a comment");
    desk.client.type_text("And more");
    desk.client.click("Comment");
    assert_eq!(desk.writes(), []);
    // Another issue is not held by it.
    desk.details.insert("#13".into(), open_to_all());
    desk.client.click("#13");
    desk.serve();
    close(&mut desk);
    assert_eq!(desk.writes().len(), 1);
    // Done, it is read again before the next may leave: the page is from before.
    desk.client.click("#12");
    desk.serve();
    desk.slow = vec!["issues.detail"];
    let (_, key, _) = desk.waiting.remove(0);
    closed(&mut desk);
    desk.answer(&key, Ok(Value::Null));
    desk.client.click("Comment");
    assert_eq!(desk.writes(), []);
    desk.arrive(false);
    assert!(desk.has("Issue state, Completed"));
    desk.client.click("Comment");
    assert_eq!(desk.writes(), [("comment", json!({"body": "And more"}))]);
}

#[test]
fn a_refusal_is_said_in_the_trackers_words_and_may_be_tried_again() {
    let mut desk = closing();
    let long = format!("GitHub refused it. {}", "x".repeat(5_000));
    desk.refuses.insert(MOVE, long);
    desk.arrive(false);
    let texts = desk.client.texts();
    let said = texts.iter().find(|one| one.0.contains("GitHub refused it"));
    let said = &said.expect("the tracker's words").0;
    let start = "The state could not be changed. GitHub refused it.";
    assert!(said.starts_with(start), "{said}");
    assert!(said.chars().count() < 400, "{}", said.len());
    assert_eq!(desk.client.toasts(), [""; 0], "the page says it");
    // A stranger's words are text: no link, no formatting.
    let words = "See [here](file:///etc/passwd) **now** \u{202e}";
    desk.refuses.insert(MOVE, words.into());
    close(&mut desk);
    assert_eq!(desk.writes().len(), 1, "the reader sent it again");
    assert!(desk.mentions("See [here](file:///etc/passwd) **now**"));
    assert!(!desk.mentions("\u{202e}"));
    desk.client.click("Dismiss");
    assert!(!desk.mentions("See [here]"));
}

#[test]
fn an_answer_that_never_comes_is_unknown_and_nothing_is_sent_again() {
    let mut desk = closing();
    let (_, key, _) = desk.waiting.remove(0);
    desk.slow = vec!["issues.detail"];
    desk.answer(&key, Err(NO_RECEIPT.into()));
    assert!(desk.mentions(LOST), "{:?}", desk.client.texts());
    assert!(desk.mentions("The page is being read again."));
    let sent = desk.requests();
    let read = |(method, payload): &(&str, Value)| {
        // The tracker itself is asked, not only what the server kept.
        *method == "issues.detail" && payload["refresh"] == true
    };
    assert!(sent.iter().any(read), "{sent:?}");
    assert!(!sent.iter().any(|one| one.0 == MOVE), "{sent:?}");
    // Nothing can be done before that is read.
    assert!(!desk.takes(STATE));
    // It was closed after all.
    closed(&mut desk);
    desk.arrive(false);
    assert!(desk.has("Issue state, Completed"));
    // The answer that comes too late does nothing.
    let toasts = desk.client.toasts();
    desk.answer(&key, Ok(Value::Null));
    desk.serve();
    assert_eq!(desk.client.toasts(), toasts);
    desk.client.click("Dismiss");
    assert!(!desk.mentions("The answer was lost"));
    assert_eq!(desk.writes(), []);
}

#[test]
fn a_connection_that_drops_leaves_it_unknown() {
    let mut desk = closing();
    desk.client.click_named("Add a comment");
    desk.client.type_text("Kept");
    desk.lose_connection();
    assert!(desk.mentions(LOST), "{:?}", desk.client.texts());
    assert!(desk.mentions("The page is read again once the server is back."));
    assert!(desk.shows("Kept"));
    desk.slow.clear();
    desk.reconnect();
    let sent = desk.requests();
    assert!(!sent.iter().any(|one| one.0 == MOVE), "{sent:?}");
    let fresh = sent
        .iter()
        .any(|(method, payload)| *method == "issues.detail" && payload["refresh"] == true);
    assert!(fresh, "{sent:?}");
    // It was not: the reader may do it over, once.
    desk.client.click("Dismiss");
    close(&mut desk);
    assert_eq!(desk.writes().len(), 1);
    assert!(desk.has("Issue state, Completed"));
}

/// What was read before may be old, and a text that is saved replaces the one that is there.
#[test]
fn a_text_changed_while_the_connection_was_gone_is_said_before_it_is_replaced() {
    let mut desk = Desk::new(SIZE);
    desk.open_issue(12, json!({"body": "Old words"}));
    desk.client.click_named("Edit description");
    desk.client.type_text(" mine");
    desk.lose_connection();
    let theirs = with(open_to_all(), json!({"body": "Their words"}));
    desk.details.insert("#12".into(), theirs);
    desk.slow = vec!["issues.detail"];
    desk.reconnect();
    let asked = desk.requests();
    let reads = asked.iter().filter(|one| one.0 == "issues.detail").count();
    assert_eq!(reads, 1, "{asked:?}");
    // Until then nobody knows what it would replace.
    desk.client.click("Save");
    assert_eq!(desk.writes(), []);
    assert!(desk.mentions("Old words mine"));
    desk.arrive(false);
    let changed = "The description was changed on the host since you began.";
    assert!(desk.mentions(changed), "{:?}", desk.client.texts());
    desk.client.click("Save");
    let mine = json!({"body": "Old words mine"});
    assert_eq!(desk.writes(), [("update", mine)]);
}

/// Out of sight, it is told where the reader is.
#[test]
fn what_came_of_it_is_told_away_from_its_page() {
    let mut desk = closing();
    desk.client.click("#13");
    desk.serve();
    desk.refuses.insert(MOVE, "GitHub refused it.".into());
    desk.arrive(false);
    assert_eq!(desk.client.toasts(), ["The state could not be changed"]);
    assert!(
        !desk.mentions("The state could not be changed. "),
        "on the wrong page"
    );
    desk.refuses.clear();
    desk.client.click("#12");
    desk.serve();
    assert!(desk.mentions("The state could not be changed. GitHub refused it."));
}

#[test]
fn another_server_gets_none_of_it() {
    let mut desk = Desk::new(SIZE);
    desk.open_issue(12, json!({}));
    desk.client.click_named("Add a comment");
    desk.client.type_text("Not now");
    desk.slow = vec!["issues.comment"];
    desk.client.click("Comment");
    assert_eq!(desk.writes().len(), 1);
    let (_, key, _) = desk.waiting.remove(0);
    // In the order of `App::forget_server`.
    let connect = desk.app().connect.server.clone();
    desk.app().connect.server = "http://127.0.0.1:9".into();
    desk.app().forget_issues();
    desk.client.steps(2);
    let toasts = desk.client.toasts();
    let [toast] = &toasts[..] else {
        panic!("{toasts:?}")
    };
    assert!(
        toast.contains("it is not known whether the comment was posted"),
        "{toast}"
    );
    desk.slow.clear();
    // The next one never hears of it, and what the last one answers is nobody's.
    desk.answer(&key, Ok(Value::Null));
    desk.open_issue(12, json!({}));
    assert_eq!(desk.writes(), []);
    assert_eq!(desk.client.toasts(), toasts);
    // The toast says it, and the page of this server's own number 12 does not.
    assert!(!desk.mentions("was posted. It was sent once"));
    assert_eq!(desk.typed("Add a comment"), "");
    // The words are still those of the server they were written for.
    desk.app().connect.server = connect;
    desk.client.steps(2);
    assert_eq!(desk.typed("Add a comment"), "Not now");
}

/// The tracker said that it is done: its page says apart that it cannot be read, and holds nothing.
#[test]
fn what_was_done_does_not_wait_for_a_page_that_cannot_be_read() {
    let mut desk = Desk::new(SIZE);
    desk.open_issue(12, json!({}));
    desk.client.click_named("Add a comment");
    desk.client.type_text("Fine");
    desk.refuses.insert("issues.detail", "HTTP 502".into());
    desk.client.click("Comment");
    assert_eq!(desk.writes().len(), 1);
    desk.client.steps(2);
    assert!(!desk.shows("Posting..."), "{:?}", desk.client.texts());
    assert_eq!(desk.client.toasts(), ["Comment posted"]);
    assert!(desk.mentions("Could not refresh this issue. HTTP 502"));
    assert!(desk.takes(STATE));
    desk.refuses.clear();
    desk.client.click("Retry");
    desk.serve();
    assert!(desk.shows("Comments (1)") && !desk.mentions("Could not refresh"));
}

/// Nobody knows what was done: that waits until the page was read, and says that it could not be.
#[test]
fn a_doubt_that_cannot_be_read_offers_to_try_again() {
    let mut desk = closing();
    desk.refuses.insert("issues.detail", "Rate limited".into());
    let (_, key, _) = desk.waiting.remove(0);
    desk.answer(&key, Err(NO_RECEIPT.into()));
    desk.serve();
    assert!(!desk.mentions("The page is being read again."));
    assert!(
        desk.mentions("The page could not be read again."),
        "{:?}",
        desk.client.texts()
    );
    assert!(!desk.takes(STATE));
    desk.refuses.clear();
    closed(&mut desk);
    desk.client.click("Refresh");
    desk.serve();
    assert!(desk.has("Issue state, Completed"));
    desk.client.click("Dismiss");
    assert!(!desk.mentions("The answer was lost"));
}

/// T3's tools say this of a request that they gave up on: that is no refusal.
#[test]
fn a_tracker_that_says_nothing_clear_leaves_a_doubt() {
    let mut desk = closing();
    desk.refuses
        .insert(MOVE, "The GitHub issue request failed.".into());
    desk.arrive(false);
    let words = "No clear answer came: it is not known whether the issue was closed.";
    assert!(desk.mentions(words), "{:?}", desk.client.texts());
    assert_eq!(desk.writes(), []);
}

/// The permission may be gone between two reads: what no longer can be done is not sent.
#[test]
fn what_is_no_longer_allowed_does_not_leave() {
    let mut desk = Desk::new(SIZE);
    desk.open_issue(12, json!({}));
    desk.client.click_named(STATE);
    desk.client.click("Completed");
    let mut locked = open_to_all();
    locked["viewerPermissions"]["setState"] = json!(false);
    desk.details.insert("#12".into(), locked);
    desk.app().issues.cache.written(
        &reference(ENGINE, 12),
        false,
        false,
        std::time::Instant::now(),
    );
    desk.client.steps(2);
    desk.serve();
    desk.client.steps(2);
    assert!(!desk.shows("Confirm close?") && !desk.has(STATE));
    assert_eq!(desk.writes(), []);
}
