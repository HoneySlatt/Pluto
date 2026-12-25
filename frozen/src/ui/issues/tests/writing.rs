//! What is written on an issue: its comments, its texts, its labels and its people, the state it is
//! moved to; what may not be done, which does not show; and what was typed, which nothing loses.

use std::time::{Duration, Instant};

use eframe::egui::{Event, Key, Modifiers, Vec2};
use egui_kittest::kittest::Queryable;
use pluto_core::issues::writes::Write;
use serde_json::{Value, json};

use super::fake::*;
use crate::ui::forge::testing::{picture, site};
use crate::ui::issues::Opened;
use crate::ui::settings_parts::testing::Client;

const SIZE: Vec2 = Vec2::new(1440.0, 1600.0);
const COMMENT: &str = "Add a comment";
const STATE: &str = "Issue state, Open";

/// The page of number 12 beside the list, whose fields are `detail` besides its usual ones.
fn opened(detail: Value) -> Desk {
    let mut desk = Desk::new(SIZE);
    desk.open_issue(12, detail);
    desk
}

/// Types `text` in the field that is called `name`.
fn write(desk: &mut Desk, name: &str, text: &str) {
    desk.client.click_named(name);
    desk.client.type_text(text);
}

fn send(client: &mut Client) {
    let modifiers = Modifiers::COMMAND | Modifiers::CTRL;
    client.harness.key_press_modifiers(modifiers, Key::Enter);
    client.steps(2);
}

fn requests(desk: &mut Desk, method: &str) -> Vec<Value> {
    let asked = desk.requests().into_iter();
    asked
        .filter_map(|(of, payload)| (of == method).then_some(payload))
        .collect()
}

// Its comments.

#[test]
fn a_comment_is_posted_and_read_back() {
    let mut desk = opened(json!({}));
    assert!(desk.shows("No comments yet."), "{:?}", desk.client.texts());
    desk.client.click("Comment");
    assert_eq!(desk.writes(), [], "there is nothing to say");
    write(&mut desk, COMMENT, "\n  Fine by me  ");
    desk.slow = vec!["issues.comment"];
    send(&mut desk.client);
    // The blank lines around it go; the spaces at its start are Markdown's.
    assert_eq!(
        desk.writes(),
        [("comment", json!({"body": "  Fine by me"}))]
    );
    assert!(desk.shows("Posting...") && desk.mentions("  Fine by me  "));
    send(&mut desk.client);
    assert_eq!(desk.writes(), []);
    desk.arrive(false);
    assert_eq!(desk.client.toasts(), ["Comment posted"]);
    assert!(desk.shows("Comments (1)"), "{:?}", desk.client.texts());
    assert!(!desk.mentions("  Fine by me  "), "the field is empty again");
    assert!(desk.shows("Fine by me"));
}

#[test]
fn a_comment_that_is_refused_stays_in_its_field() {
    let mut desk = opened(json!({}));
    write(&mut desk, COMMENT, "Fine by me");
    let locked = "GitHub refused it: the conversation is locked.";
    desk.refuses.insert("issues.comment", locked.into());
    desk.client.click("Comment");
    assert_eq!(desk.writes().len(), 1);
    assert!(desk.mentions(&format!("The comment could not be posted. {locked}")));
    assert!(desk.shows("Fine by me"));
    assert_eq!(desk.client.toasts(), [""; 0], "the page says it");
    // Words that are added while it is on its way are not taken away with it.
    desk.refuses.clear();
    desk.slow = vec!["issues.comment"];
    desk.client.click("Comment");
    desk.serve();
    write(&mut desk, COMMENT, ", and more");
    desk.arrive(false);
    assert!(desk.mentions(", and more"), "{:?}", desk.client.texts());
}

/// GitHub and Forgejo give the newest first: the next pages come above.
#[test]
fn older_comments_are_read_page_after_page() {
    let first: Vec<Value> = (20..32)
        .map(|n| remark(&n.to_string(), n, &format!("Remark {n}")))
        .collect();
    let mut desk = opened(json!({"comments": first, "commentsCursor": "back"}));
    let older: Vec<Value> = (8..20)
        .map(|n| remark(&n.to_string(), n, &format!("Remark {n}")))
        .collect();
    desk.pages
        .insert("back", json!({"comments": older, "nextCursor": null}));
    // Those that are here come first.
    assert!(!desk.shows("Load older comments"));
    assert!(desk.shows("Remark 31") && !desk.shows("Remark 20"));
    desk.client.click("Show 2 older comments (2 hidden)");
    assert!(desk.shows("Remark 20"), "{:?}", desk.client.texts());
    desk.slow = vec!["issues.comments"];
    desk.client.click("Load older comments");
    let asked = requests(&mut desk, "issues.comments");
    let place = reference(ENGINE, 12).payload();
    assert_eq!(asked, [with(place, json!({"cursor": "back"}))]);
    desk.client.click("Loading\u{2026}");
    assert!(requests(&mut desk, "issues.comments").is_empty());
    desk.arrive(false);
    let order = |desk: &Desk| -> Vec<String> {
        let mut texts = desk.client.texts();
        texts.retain(|(text, _)| text.starts_with("Remark "));
        texts.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
        texts.into_iter().map(|(text, _)| text).collect()
    };
    let shown = order(&desk);
    let from_the_oldest: Vec<String> = (8..8 + shown.len())
        .map(|n| format!("Remark {n}"))
        .collect();
    assert_eq!(shown, from_the_oldest, "as many as the window holds");
    assert!(shown.len() > 12);
    assert!(!desk.shows("Load older comments"));
    // At rest, nothing is drawn.
    assert!(desk.rest() > Duration::from_secs(1));
}

/// GitLab gives the oldest first: the next ones come below, before the field.
#[test]
fn newer_comments_are_read_page_after_page() {
    let mut desk = Desk::new(SIZE);
    desk.pages.insert(
        "2",
        json!({"comments": [remark("b", 2, "The second"), {"no": "id"}], "nextCursor": "3"}),
    );
    let detail = json!({"comments": [remark("a", 1, "The first")], "commentsCursor": "2"});
    desk.open_issue(5, detail);
    desk.client.click("Load newer comments");
    let at = |desk: &Desk, words: &str| {
        let texts = desk.client.texts();
        let found = texts.iter().find(|one| one.0 == words);
        let (_, place) = found.unwrap_or_else(|| panic!("no {words}: {texts:?}"));
        place.top()
    };
    desk.serve();
    assert!(at(&desk, "The first") < at(&desk, "The second"));
    let more = at(&desk, "Load newer comments");
    assert!(at(&desk, "The second") < more && more < at(&desk, "Leave a comment"));
    // A page that is refused says so, and is asked again.
    desk.refuses.insert("issues.comments", "HTTP 502".into());
    desk.client.click("Load newer comments");
    desk.serve();
    assert!(desk.mentions("More comments could not be loaded. HTTP 502"));
    desk.refuses.clear();
    desk.pages.insert(
        "3",
        json!({"comments": [remark("c", 3, "The third")], "nextCursor": null}),
    );
    desk.client.click("Load newer comments");
    desk.serve();
    assert!(desk.shows("The third") && !desk.mentions("could not be loaded"));
    assert!(!desk.shows("Load newer comments"));
}

/// What was just posted is past the pages that were not loaded: it shows where it is, after what is
/// missing.
#[test]
fn a_comment_posted_past_the_unread_ones_shows_at_the_end() {
    let mut desk = Desk::new(SIZE);
    let last = json!({"comments": [remark("b", 2, "The second")], "nextCursor": null});
    desk.pages.insert("2", last);
    let detail = json!({"comments": [remark("a", 1, "The first")], "commentsCursor": "2"});
    desk.open_issue(5, detail);
    write(&mut desk, COMMENT, "Mine");
    desk.client.click("Comment");
    assert_eq!(desk.writes(), [("comment", json!({"body": "Mine"}))]);
    let gap = "Some comments before this one may not be loaded yet.";
    let mut texts = desk.client.texts();
    texts.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    let order = [
        "The first",
        "Load newer comments",
        gap,
        "Mine",
        "Leave a comment",
    ];
    let shown: Vec<_> = texts.iter().map(|one| &*one.0).collect();
    let shown: Vec<_> = shown
        .into_iter()
        .filter(|one| order.contains(one))
        .collect();
    assert_eq!(shown, order);
    assert!(desk.has("ada"), "{texts:?}");
    // The issue and the first comment: nothing names the posted one to its tracker.
    let reactions = |desk: &Desk| {
        let harness = &desk.client.harness;
        harness.query_all_by_label("Add a reaction").count()
    };
    assert_eq!(reactions(&desk), 2);
    // Read at last, it is there once.
    desk.client.click("Load newer comments");
    desk.serve();
    assert_eq!(reactions(&desk), 4);
    let texts = desk.client.texts();
    let own = texts.iter().filter(|one| one.0 == "Mine").count();
    assert_eq!(own, 1, "{texts:?}");
    assert!(desk.shows("The second") && !desk.shows(gap));
}

#[test]
fn comments_that_did_not_come_are_said_and_asked_again() {
    let mut desk = opened(json!({"commentsUnavailable": true}));
    assert!(desk.shows("Comments could not be loaded."));
    assert!(!desk.shows("No comments yet."));
    // One can still be written.
    assert!(desk.shows("Leave a comment"));
    desk.details.insert(
        "#12".into(),
        with(
            open_to_all(),
            json!({"comments": [remark("a", 1, "Mine turns")]}),
        ),
    );
    desk.client.click("Retry");
    desk.serve();
    assert!(desk.shows("Mine turns") && !desk.shows("Comments could not be loaded."));
    // A note of the team's own is marked: whoever answers knows who reads it.
    let note = with(remark("b", 2, "Between us"), json!({"internal": true}));
    desk.details.insert(
        "#12".into(),
        with(open_to_all(), json!({"comments": [note]})),
    );
    desk.client.click_named("Refresh issue");
    desk.serve();
    assert!(desk.shows("Internal note"));
}

#[test]
fn a_strangers_comment_opens_no_file_and_loads_no_image_by_itself() {
    let (elsewhere, heard) = site(|_| picture());
    let body = format!("[a](/etc/passwd)\n\n![one]({elsewhere}/1.png)");
    let mut desk = opened(json!({"comments": [remark("a", 1, &body)]}));
    desk.client.steps(20);
    assert!(heard.try_recv().is_err(), "nobody asked for the image");
    let texts = desk.client.texts();
    let link = texts.iter().find(|one| one.0 == "a").expect("its words");
    desk.client.click_at(link.1.center());
    assert_eq!(desk.browsed(), [""; 0]);
    assert!(desk.app().panel().tabs.is_empty(), "nor a tab");
    desk.client.click_named("Load image from 127.0.0.1 · one");
    let asked = heard.recv_timeout(Duration::from_secs(10));
    assert_eq!(asked.expect("the reader asked for it"), "/1.png");
}

// What was typed.

/// Each issue keeps its own words, for its own server, across a restart too.
#[test]
fn what_was_typed_is_kept_for_its_own_issue() {
    let folder = std::env::temp_dir().join(format!("pluto-issue-words-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let settings = folder.join("settings.json");
    let mut desk = opened(json!({}));
    desk.details.insert("#13".into(), open_to_all());
    desk.app().client_settings_path = Some(settings.clone());
    write(&mut desk, COMMENT, "For twelve");
    desk.client.click("#13");
    desk.serve();
    assert!(!desk.shows("For twelve"));
    write(&mut desk, COMMENT, "For thirteen");
    desk.client.click("#12");
    desk.client.steps(2);
    assert!(desk.shows("For twelve") && !desk.shows("For thirteen"));
    // Saved once the typing pauses.
    std::thread::sleep(Duration::from_millis(900));
    desk.client.steps(2);
    desk.app().client_settings_path = None;
    desk.app().file_writer.wait_idle();
    let saved = std::fs::read_to_string(folder.join("ui-state.json")).unwrap();
    let saved: Value = serde_json::from_str(&saved).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    let words = saved["issueWords"].to_string();
    assert!(
        words.contains("For twelve") && words.contains("For thirteen"),
        "{words}"
    );
    assert!(!desk.app().issues.unsaved());

    // Another run of the client reads them back; another server's issue does not show them.
    let mut later = Desk::new(SIZE);
    later.app().issues = super::super::IssuesState::read(&saved);
    let server = later.app().connect.server.clone();
    later.app().connect.server = "http://127.0.0.1:9".into();
    later.open_issue(12, json!({}));
    assert!(!later.shows("For twelve"));
    later.app().connect.server = server;
    later.client.steps(2);
    assert!(later.shows("For twelve"), "{:?}", later.client.texts());
}

/// Whoever closes the window just after typing, before the pause that saves, finds it back.
#[test]
fn what_was_just_typed_is_saved_as_the_client_leaves() {
    let folder = std::env::temp_dir().join(format!("pluto-issue-exit-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut desk = opened(json!({}));
    write(&mut desk, COMMENT, "Last words");
    desk.app().client_settings_path = Some(folder.join("settings.json"));
    eframe::App::on_exit(desk.app());
    desk.app().client_settings_path = None;
    let saved = std::fs::read_to_string(folder.join("ui-state.json"));
    std::fs::remove_dir_all(&folder).unwrap();
    let saved: Value = serde_json::from_str(&saved.expect("it is saved")).unwrap();
    assert!(
        saved["issueWords"].to_string().contains("Last words"),
        "{saved}"
    );
}

// Its texts.

#[test]
fn the_title_and_the_description_are_edited_as_they_were_written() {
    let body = "It stops.\r\n\r\n<!-- seen -->  ";
    let mut desk = opened(json!({"body": body}));
    desk.held[0]["title"] = json!("The  mill stops 12");
    desk.client.click_named("Refresh issue");
    desk.serve();
    desk.client.click_named("Edit title");
    // As it was written, with its two spaces.
    assert!(desk.shows("The  mill stops 12"));
    desk.client.type_text(" again");
    desk.client.press(Key::Enter);
    let sent = json!({"title": "The  mill stops 12 again"});
    assert_eq!(desk.writes(), [("update", sent)]);
    assert_eq!(desk.client.toasts(), [""; 0], "the page shows it");
    assert!(desk.has("Edit title"));

    desk.client.click_named("Edit description");
    assert!(desk.mentions("<!-- seen -->"));
    desk.client.type_text("!");
    desk.client.click("Save");
    let sent = json!({"body": "It stops.\n\n<!-- seen -->  !"});
    assert_eq!(desk.writes(), [("update", sent)]);
    assert!(desk.has("Edit description"), "{:?}", desk.client.texts());
}

#[test]
fn a_title_that_is_refused_stays_in_its_field() {
    let mut desk = opened(json!({}));
    desk.client.click_named("Edit title");
    desk.client.type_text(" again");
    desk.refuses.insert(
        "issues.update",
        "GitHub could not find the requested issue.".into(),
    );
    desk.client.press(Key::Enter);
    assert_eq!(desk.writes().len(), 1);
    assert!(desk.mentions("The issue could not be updated. GitHub could not find"));
    assert!(desk.shows("The mill stops 12 again"));
    // An empty one is not sent.
    let modifiers = Modifiers::COMMAND | Modifiers::CTRL;
    desk.client.click("The mill stops 12 again");
    desk.client.harness.key_press_modifiers(modifiers, Key::A);
    desk.client.press(Key::Backspace);
    desk.client.press(Key::Enter);
    assert_eq!(desk.writes(), []);
}

// Its state.

#[test]
fn closing_takes_two_presses_and_says_why() {
    let mut desk = opened(json!({}));
    desk.client.click_named(STATE);
    for state in ["Completed", "Not planned", "Duplicate"] {
        assert!(desk.shows(state), "{state}: {:?}", desk.client.texts());
    }
    desk.client.click("Not planned");
    assert_eq!(desk.writes(), []);
    desk.confirm("Confirm close?");
    assert_eq!(
        desk.writes(),
        [("setState", json!({"state": "Not planned"}))]
    );
    assert_eq!(desk.client.toasts(), ["Issue closed"]);
    // GitHub never changes why: it is opened again first, which takes one press.
    desk.client.click_named("Issue state, Not planned");
    assert!(!desk.shows("Completed") && !desk.shows("Duplicate"));
    desk.client.click("Open");
    assert_eq!(desk.writes(), [("setState", json!({"state": "Open"}))]);
    assert!(desk.has(STATE), "{:?}", desk.client.texts());
}

/// A double click is one press, a press on another state is the first of its own, and one that
/// waited too long is forgotten.
#[test]
fn a_double_click_closes_nothing() {
    let mut desk = opened(json!({}));
    desk.client.click_named(STATE);
    let texts = desk.client.texts();
    let place = texts.iter().find(|one| one.0 == "Completed").unwrap().1;
    for _ in 0..2 {
        desk.client.click_at(place.center());
    }
    assert!(desk.shows("Confirm close?"), "{:?}", desk.client.texts());
    assert_eq!(desk.writes(), []);
    desk.client.pass(1.0);
    desk.client.click("Duplicate");
    assert_eq!(desk.writes(), []);
    desk.client.pass(5.0);
    assert!(!desk.shows("Confirm close?"));
    desk.client.press(Key::Escape);
    assert!(!desk.shows("Duplicate"));
}

// Its labels and its people.

/// The labels and the people of the repository, and the issue with one of each.
fn labelled() -> Desk {
    let mut desk = Desk::new(SIZE);
    desk.held[0]["labels"] = json!([{"name": "bug"}, {"name": "gone since"}]);
    desk.held[0]["assignees"] = json!([{"login": "mary"}]);
    desk.candidates = json!({"truncated": false,
        "labels": [{"name": "bug"}, {"name": "wind"}, {"name": "night"}],
        "assignees": [{"id": "mary", "login": "mary"}, {"id": "zoe", "login": "zoe"}]});
    desk.open_issue(12, json!({}));
    desk
}

/// The tracker is sent all that the issue has: what somebody else gave it meanwhile stays.
#[test]
fn labels_and_people_are_picked_and_sent_whole_when_the_list_closes() {
    let mut desk = labelled();
    desk.held[0]["labels"] = json!([{"name": "bug"}, {"name": "gone since"}, {"name": "night"}]);
    desk.client.click_named("Change labels");
    let asked = desk.requests();
    let fresh = |method: &str| {
        let of = asked.iter().filter(|(one, _)| *one == method);
        of.filter(|(_, payload)| payload["refresh"] == true).count()
    };
    assert_eq!(
        fresh("issues.detail"),
        1,
        "it is read anew first: {asked:?}"
    );
    desk.client.click_named("wind");
    desk.client.click_named("bug");
    assert_eq!(desk.writes(), [], "the list is still open");
    desk.client.press(Key::Escape);
    let sent = json!({"labels": ["gone since", "night", "wind"]});
    assert_eq!(desk.writes(), [("update", sent)]);
    assert_eq!(desk.client.toasts(), ["Labels updated"]);
    assert_eq!(desk.focused().as_deref(), Some("Change labels"));

    desk.client.click_named("Change assignees");
    desk.serve();
    desk.client.click_named("zoe");
    desk.client.press(Key::Escape);
    let sent = json!({"assignees": ["mary", "zoe"]});
    assert_eq!(desk.writes(), [("update", sent)]);
    // Nothing picked, nothing sent.
    desk.client.click_named("Change assignees");
    desk.serve();
    desk.client.press(Key::Escape);
    assert_eq!(desk.writes(), []);
}

/// It is sent with all that the issue has: that must be known, not what it had before.
#[test]
fn what_is_picked_waits_until_the_issue_was_read_again() {
    let mut desk = labelled();
    desk.held[0]["labels"] = json!([{"name": "bug"}, {"name": "night"}]);
    desk.slow = vec!["issues.detail"];
    desk.client.click_named("Change labels");
    desk.serve();
    desk.client.click_named("wind");
    desk.client.press(Key::Escape);
    assert_eq!(desk.writes(), []);
    assert!(desk.shows("The labels you picked are sent once the page is read again."));
    desk.refuses.insert("issues.detail", "HTTP 502".into());
    desk.arrive(false);
    assert_eq!(desk.writes(), [], "it could not be read");
    desk.refuses.clear();
    desk.client.click("Retry");
    let sent = json!({"labels": ["bug", "night", "wind"]});
    assert_eq!(desk.writes(), [("update", sent)]);
}

/// Somebody else gave a label to number 12 and took one from it, and gave it to somebody.
fn changed_by_somebody(desk: &mut Desk) {
    desk.held[0]["labels"] = json!([{"name": "bug"}, {"name": "night"}]);
    desk.held[0]["assignees"] = json!([{"login": "ada"}]);
}

/// What was asked, after checking that the tracker itself was read before the change left; what
/// that one says.
fn sent_after_a_read(desk: &mut Desk) -> Value {
    let asked = desk.requests();
    let fresh = |(method, payload): &(&str, Value)| {
        *method == "issues.detail" && payload["refresh"] == true
    };
    let read = asked.iter().position(fresh);
    let sent = asked.iter().position(|one| one.0 == "issues.update");
    let sent = sent.unwrap_or_else(|| panic!("nothing left: {asked:?}"));
    assert!(read.is_some_and(|read| read < sent), "{asked:?}");
    let mut payload = asked[sent].1.clone();
    let own = payload.as_object_mut().expect("the fields");
    own.retain(|name, _| ["labels", "assignees"].contains(&name.as_str()));
    payload
}

/// The list may stay open for as long as the reader likes: the issue is read once it closes.
#[test]
fn what_somebody_else_changed_while_the_list_was_open_stays() {
    for (list, row, whole) in [
        (
            "Change labels",
            "wind",
            json!({"labels": ["bug", "night", "wind"]}),
        ),
        (
            "Change assignees",
            "zoe",
            json!({"assignees": ["ada", "zoe"]}),
        ),
    ] {
        let mut desk = labelled();
        desk.client.click_named(list);
        desk.serve();
        desk.client.click_named(row);
        desk.asked();
        changed_by_somebody(&mut desk);
        desk.client.press(Key::Escape);
        assert_eq!(sent_after_a_read(&mut desk), whole);
    }
}

#[test]
fn what_is_picked_without_a_connection_keeps_what_others_changed_meanwhile() {
    // The list was open when the connection went, or was opened after.
    for before in [true, false] {
        let mut desk = labelled();
        desk.client.click_named("Change labels");
        desk.serve();
        if !before {
            desk.client.press(Key::Escape);
        }
        desk.lose_connection();
        if !before {
            desk.client.click_named("Change labels");
        }
        desk.client.click_named("wind");
        desk.client.press(Key::Escape);
        assert!(desk.shows("The labels you picked are sent once the server is back."));
        desk.asked();
        changed_by_somebody(&mut desk);
        desk.reconnect();
        let whole = json!({"labels": ["bug", "night", "wind"]});
        assert_eq!(sent_after_a_read(&mut desk), whole, "{before}");
    }
}

#[test]
fn a_read_that_left_before_the_pick_does_not_send_it() {
    let mut desk = labelled();
    desk.slow = vec!["issues.detail"];
    desk.client.click_named("Change labels");
    desk.serve();
    let (method, key, asked) = desk.waiting.remove(0);
    let before = desk.answer_to(method, &asked);
    desk.client.click_named("wind");
    desk.client.press(Key::Escape);
    changed_by_somebody(&mut desk);
    desk.answer(&key, before);
    assert_eq!(desk.writes(), []);
    assert!(desk.shows("The labels you picked are sent once the page is read again."));
    desk.arrive(false);
    let sent = json!({"labels": ["bug", "night", "wind"]});
    assert_eq!(desk.writes(), [("update", sent)]);
}

/// The issue is as the reader wants it already: there is nothing left of the change.
#[test]
fn a_change_that_somebody_else_made_meanwhile_is_said_and_not_sent() {
    let mut desk = labelled();
    desk.client.click_named("Change labels");
    desk.serve();
    desk.client.click_named("night");
    desk.client.click_named("gone since");
    changed_by_somebody(&mut desk);
    desk.client.press(Key::Escape);
    assert_eq!(desk.writes(), []);
    assert_eq!(desk.client.toasts(), ["Nothing was sent"]);
    assert!(
        desk.mentions("The labels are already as you picked them."),
        "{:?}",
        desk.client.texts()
    );
    assert!(!desk.mentions("The labels you picked are sent"));
}

/// The reader is done with an issue as soon as its lists close.
#[test]
fn what_is_picked_leaves_after_its_page_closed() {
    let mut desk = labelled();
    desk.slow = vec!["issues.detail"];
    for (list, row) in [("Change labels", "wind"), ("Change assignees", "zoe")] {
        desk.client.click_named(list);
        desk.serve();
        desk.client.click_named(row);
        desk.client.press(Key::Escape);
    }
    desk.client.click("#13");
    desk.serve();
    assert_eq!(desk.writes(), []);
    changed_by_somebody(&mut desk);
    desk.arrive(false);
    let labels = json!({"labels": ["bug", "night", "wind"]});
    let people = json!({"assignees": ["ada", "zoe"]});
    assert_eq!(desk.writes(), [("update", labels), ("update", people)]);
    assert_eq!(
        desk.client.toasts(),
        ["Labels updated", "Assignees updated"]
    );
}

/// It would leave when the page opens again, long after the reader forgot it.
#[test]
fn what_is_picked_is_given_up_aloud_when_a_closed_page_cannot_be_read() {
    let mut desk = labelled();
    desk.client.click_named("Change labels");
    desk.serve();
    desk.client.click_named("wind");
    desk.slow = vec!["issues.detail"];
    desk.client.press(Key::Escape);
    desk.client.click("#13");
    desk.refuses.insert("issues.detail", "HTTP 502".into());
    desk.arrive(false);
    let said = "ada/engine #12 could not be read again: the labels you picked are given up.";
    assert_eq!(desk.client.toasts(), ["Nothing was sent"]);
    assert!(desk.mentions(said), "{:?}", desk.client.texts());
    desk.refuses.clear();
    desk.client.click("#12");
    desk.serve();
    assert_eq!(desk.writes(), []);
}

/// Without a connection, more issues are opened than the client keeps the pages of.
#[test]
fn what_is_picked_is_not_forgotten_with_its_page() {
    let mut desk = labelled();
    desk.client.click_named("Change labels");
    desk.serve();
    desk.lose_connection();
    desk.client.click_named("wind");
    desk.client.press(Key::Escape);
    for number in 100..140 {
        let reference = reference(ENGINE, number);
        let issues = &mut desk.app().issues;
        issues.cache.open(&reference, None, Instant::now());
        let url = String::new();
        issues.opened = Some(Opened { reference, url });
        desk.client.steps(1);
    }
    desk.app().issues.panel = false;
    desk.reconnect();
    let sent = json!({"labels": ["bug", "gone since", "wind"]});
    assert_eq!(desk.writes(), [("update", sent)]);
}

/// The reader sends a comment in the very frame where what was picked leaves: the words stay.
#[test]
fn a_comment_is_not_lost_to_what_was_picked_in_the_same_frame() {
    let mut desk = labelled();
    desk.client.click_named("Change labels");
    desk.serve();
    desk.client.click_named("wind");
    desk.slow = vec!["issues.detail"];
    desk.client.press(Key::Escape);
    write(&mut desk, COMMENT, "Look");
    assert_eq!(desk.writes(), []);
    assert_eq!(desk.waiting.len(), 1, "{:?}", desk.waiting);
    let modifiers = Modifiers::COMMAND | Modifiers::CTRL;
    let events = &mut desk.client.harness.input_mut().events;
    events.push(enter(true, false, modifiers));
    desk.arrive(false);
    let labels = json!({"labels": ["bug", "gone since", "wind"]});
    assert_eq!(desk.writes(), [("update", labels)]);
    assert_eq!(desk.typed(COMMENT), "Look");
    desk.client.click("Comment");
    assert_eq!(desk.writes(), [("comment", json!({"body": "Look"}))]);
}

fn enter(pressed: bool, repeat: bool, modifiers: Modifiers) -> Event {
    Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed,
        repeat,
        modifiers,
    }
}

#[test]
fn what_is_picked_while_something_is_on_its_way_is_sent_after_it() {
    let mut desk = labelled();
    desk.slow = vec!["issues.comment"];
    write(&mut desk, COMMENT, "Look");
    desk.client.click("Comment");
    assert_eq!(desk.writes().len(), 1);
    desk.client.click_named("Change labels");
    desk.serve();
    desk.client.click_named("wind");
    desk.client.press(Key::Escape);
    assert_eq!(desk.writes(), []);
    assert!(desk.mentions("labels"), "{:?}", desk.client.texts());
    // What was given meanwhile is in what is sent.
    desk.held[0]["labels"] = json!([{"name": "bug"}, {"name": "night"}]);
    desk.arrive(false);
    let sent = json!({"labels": ["bug", "night", "wind"]});
    assert_eq!(desk.writes(), [("update", sent)]);
}

#[test]
fn picks_that_wait_can_be_given_up() {
    let mut desk = labelled();
    desk.refuses.insert("issues.comment", "Locked".into());
    write(&mut desk, COMMENT, "Look");
    desk.client.click("Comment");
    desk.serve();
    assert!(desk.mentions("The comment could not be posted. Locked"));
    desk.client.click_named("Change labels");
    desk.serve();
    desk.client.click_named("wind");
    desk.client.press(Key::Escape);
    // It would take the place of what the reader has not read.
    assert_eq!(desk.writes().len(), 1, "the comment alone");
    desk.client.click("Cancel");
    desk.client.click("Dismiss");
    desk.serve();
    assert_eq!(desk.writes(), []);
}

/// The read that was asked for what was given up is not one for what is picked after.
#[test]
fn what_is_picked_after_some_were_given_up_waits_for_a_read_of_its_own() {
    let mut desk = labelled();
    desk.client.click_named("Change labels");
    desk.serve();
    desk.client.click_named("wind");
    desk.slow = vec!["issues.detail"];
    desk.client.press(Key::Escape);
    desk.client.click("Cancel");
    desk.arrive(false);
    desk.client.click_named("Change labels");
    desk.serve();
    desk.client.click_named("wind");
    assert_eq!(desk.writes(), []);
    changed_by_somebody(&mut desk);
    desk.client.press(Key::Escape);
    let whole = json!({"labels": ["bug", "night", "wind"]});
    assert_eq!(sent_after_a_read(&mut desk), whole);
}

// Its reactions.

#[test]
fn a_reaction_is_given_and_taken_back() {
    let heart = json!([{"content": "heart", "count": 2, "viewerHasReacted": true}]);
    let rocket = json!([{"content": "rocket", "count": 1}]);
    let said = with(remark("a", 1, "Mine turns"), json!({"reactions": rocket}));
    let mut desk = opened(json!({"reactions": heart, "comments": [said]}));
    desk.client.click_named("heart, 2");
    let sent = json!({"content": "heart", "reacted": false});
    assert_eq!(desk.writes(), [("react", sent)]);
    desk.client.click_named("rocket, 1");
    let sent = json!({"content": "rocket", "reacted": true, "subjectId": "a"});
    assert_eq!(desk.writes(), [("react", sent)]);
    assert_eq!(desk.client.toasts(), [""; 0], "the page shows it");
}

// What may not be done.

#[test]
fn what_the_tracker_or_the_account_cannot_do_does_not_show() {
    let controls = [
        ("comment", COMMENT),
        ("edit", "Edit title"),
        ("edit", "Edit description"),
        ("labels", "Change labels"),
        ("assignees", "Change assignees"),
        ("setState", STATE),
    ];
    for field in ["capabilities", "viewerPermissions"] {
        for (what, _) in controls {
            if (field, what) == ("capabilities", "setState") {
                continue;
            }
            let mut own = open_to_all()[field].clone();
            own[what] = json!(false);
            let desk = opened(json!({field: own}));
            for (of, name) in controls {
                assert_eq!(desk.has(name), of != what, "{name} without {field}.{what}");
            }
            assert_eq!(desk.shows("You cannot comment here."), what == "comment");
        }
    }
}

#[test]
fn an_issue_that_is_only_read_says_why() {
    let desk = opened(json!({"writable": false}));
    let words = "This issue is outside every project's own scope, so it is read-only here.";
    assert!(desk.shows("Read-only") && desk.shows(words));
    assert!(!desk.has(STATE) && !desk.has(COMMENT) && !desk.has("Edit title"));

    // A connection without the right to write: said once, on what this account may else act on.
    let only: &[&str] = &["orchestration:read", "source-control:read"];
    let mut desk = Desk::allowed(SIZE, capabilities(), json!({}), Some(only));
    desk.open_issue(12, json!({}));
    let words = "This connection may only read. Pair this device again to act on an issue from \
                 here.";
    assert!(desk.shows(words), "{:?}", desk.client.texts());
    assert!(!desk.has(STATE) && !desk.has(COMMENT) && !desk.has("New issue"));
}

/// The page may offer what this connection may no longer do: it is looked at once more as it leaves.
#[test]
fn a_connection_that_may_not_write_sends_nothing() {
    let only: &[&str] = &["orchestration:read", "source-control:read"];
    let mut desk = Desk::allowed(SIZE, capabilities(), json!({}), Some(only));
    desk.open_issue(12, json!({}));
    let write = Write::Comment("Hello".into());
    desk.app().write_to_issue(&reference(ENGINE, 12), write);
    desk.client.steps(2);
    assert_eq!(desk.writes(), []);
    assert_eq!(desk.client.toasts(), ["Nothing was sent"]);
}

// With the keyboard alone.

/// The key that was pressed elsewhere opens no list while it is held.
#[test]
fn a_key_that_is_held_opens_no_list() {
    let mut desk = labelled();
    let press = |desk: &mut Desk, pressed: bool| {
        // egui tells itself that a key which is down already is repeated.
        let events = &mut desk.client.harness.input_mut().events;
        events.push(enter(pressed, false, Modifiers::NONE));
        desk.client.steps(2);
        desk.serve();
    };
    for (button, row) in [
        (STATE, "Completed"),
        ("Change labels", "wind"),
        ("Change assignees", "zoe"),
    ] {
        // Nothing has the keyboard: the key is pressed on nothing.
        desk.client.harness.ctx.memory_mut(|memory| {
            let focused = memory.focused();
            focused
                .into_iter()
                .for_each(|id| memory.surrender_focus(id));
        });
        press(&mut desk, true);
        desk.reach(button);
        press(&mut desk, true);
        assert!(!desk.has(row) && !desk.shows(row), "{button}");
        press(&mut desk, false);
        press(&mut desk, true);
        assert!(desk.has(row) || desk.shows(row), "{button}");
        press(&mut desk, false);
        desk.client.press(Key::Escape);
    }
}

#[test]
fn all_that_is_done_is_reached_by_the_keyboard() {
    let mut desk = labelled();
    desk.enter_on(STATE);
    desk.client.press(Key::Escape);
    assert!(!desk.shows("Completed"));
    assert_eq!(desk.focused().as_deref(), Some(STATE), "given up");
    desk.client.press(Key::Enter);
    desk.client.steps(2);
    desk.client.press(Key::ArrowDown);
    // One press of Enter never both arms and confirms.
    desk.client.press(Key::Enter);
    assert_eq!(desk.writes(), []);
    assert!(desk.shows("Confirm close?"), "{:?}", desk.client.texts());
    desk.client.pass(1.0);
    desk.client.press(Key::Enter);
    assert_eq!(desk.writes().len(), 1);

    desk.enter_on("Change labels");
    desk.serve();
    desk.client.type_text("win");
    desk.client.press(Key::Enter);
    desk.client.press(Key::Escape);
    let sent = json!({"labels": ["bug", "gone since", "wind"]});
    assert_eq!(desk.writes(), [("update", sent)]);
    assert_eq!(desk.focused().as_deref(), Some("Change labels"));

    desk.enter_on("Edit title");
    desk.client.press(Key::Escape);
    assert_eq!(desk.focused().as_deref(), Some("Edit title"));
    desk.reach(COMMENT);
    desk.client.type_text("Done");
    desk.reach("Comment");
    desk.client.press(Key::Enter);
    assert_eq!(desk.writes(), [("comment", json!({"body": "Done"}))]);
}
