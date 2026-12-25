//! What is written on a pull request: comments, a review, answers, its texts, its people and its
//! labels; and what was typed, which nothing loses.

use super::fake::*;
use super::reading::busy;
use super::*;
use crate::ui::settings_parts::testing::Client;
use eframe::egui::{Key, Modifiers, Vec2};

const SIZE: Vec2 = Vec2::new(1440.0, 2200.0);

fn opened(changes: Value) -> Forge {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    forge.change(changes);
    forge.open(12);
    forge.writes();
    forge
}

/// With the conversations of `busy`.
fn discussed() -> Forge {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    let own = Kind::GitHub.own(12);
    forge.held.insert(12, (own, busy(Kind::GitHub).1));
    forge.open(12);
    forge.writes();
    forge
}

fn shown(forge: &Forge) -> Vec<String> {
    let texts = forge.client.texts();
    texts.into_iter().map(|(text, _)| text).collect()
}

/// Types `text` in the field that is called `name`.
fn write(forge: &mut Forge, name: &str, text: &str) {
    forge.client.click_named(name);
    forge.client.type_text(text);
}

fn send(client: &mut Client) {
    let modifiers = Modifiers::COMMAND | Modifiers::CTRL;
    client.harness.key_press_modifiers(modifiers, Key::Enter);
    client.steps(2);
}

const COMMENT: &str = "Comment on this pull request";

#[test]
fn a_comment_is_posted_and_read_back() {
    let mut forge = opened(json!({}));
    forge.client.click("Comment");
    assert_eq!(forge.writes(), [], "there is nothing to say");
    write(&mut forge, COMMENT, "  Fine by me  ");
    forge.slow = vec!["pullRequests.comment"];
    send(&mut forge.client);
    // The blank lines around it go; the spaces at its start are Markdown's.
    assert_eq!(
        forge.writes(),
        [("comment", json!({"body": "  Fine by me"}))]
    );
    assert!(forge.shows("Posting...") && forge.shows("  Fine by me  "));
    send(&mut forge.client);
    assert_eq!(forge.writes(), []);
    forge.arrive(false);
    forge.serve();
    assert_eq!(forge.client.toasts(), ["Comment posted"]);
    assert!(forge.shows("Comments (3)"), "{:?}", shown(&forge));
    assert!(!forge.shows("  Fine by me  "), "the field is empty again");
}

#[test]
fn a_comment_that_is_refused_stays_in_its_field() {
    let mut forge = opened(json!({}));
    write(&mut forge, COMMENT, "Fine by me");
    forge
        .refuses
        .insert("pullRequests.comment", "The conversation is locked".into());
    forge.client.click("Comment");
    assert_eq!(forge.writes().len(), 1);
    assert!(forge.mentions("Could not post the comment. The conversation is locked"));
    assert!(forge.shows("Fine by me"));
    // Words that are added while one is on its way are not taken away with it.
    forge.refuses.clear();
    forge.slow = vec!["pullRequests.comment"];
    forge.client.click("Comment");
    forge.serve();
    write(&mut forge, COMMENT, ", and more");
    forge.arrive(false);
    forge.serve();
    assert!(forge.mentions(", and more"), "{:?}", shown(&forge));
}

#[test]
fn a_comment_closes_and_opens_again() {
    let mut forge = opened(json!({}));
    write(&mut forge, COMMENT, "Not now");
    forge.client.click("Close with comment");
    assert_eq!(forge.writes(), []);
    forge.confirm("Confirm close?");
    let sent = [
        ("comment", json!({"body": "Not now"})),
        ("runAction", json!({"action": "close"})),
    ];
    assert_eq!(forge.writes(), sent);
    assert_eq!(
        forge.client.toasts(),
        ["Comment posted, pull request closed"]
    );
    write(&mut forge, COMMENT, "After all");
    forge.client.click("Reopen with comment");
    let sent = [
        ("comment", json!({"body": "After all"})),
        ("runAction", json!({"action": "reopen"})),
    ];
    assert_eq!(forge.writes(), sent);
}

#[test]
fn a_comment_posted_before_a_refused_close_is_not_posted_again() {
    let mut forge = opened(json!({}));
    write(&mut forge, COMMENT, "Not now");
    forge
        .refuses
        .insert("pullRequests.runAction", "Must have admin rights".into());
    forge.client.click("Close with comment");
    forge.confirm("Confirm close?");
    assert_eq!(forge.writes().len(), 2);
    let words = "The comment was posted, but the host did not close this pull request. Must have \
                 admin rights";
    assert!(forge.shows(words), "{:?}", shown(&forge));
    assert!(
        forge.shows("Leave a comment"),
        "the words are on the forge: the field is empty"
    );
    assert!(forge.shows("Open") && forge.shows("Comments (3)"));
}

#[test]
fn a_review_is_for_the_commit_that_was_read() {
    let mut forge = opened(json!({}));
    forge.client.click("Your review");
    forge.client.click("Submit review");
    assert_eq!(forge.writes(), [], "a comment has words");
    forge.client.click("Request changes");
    forge.client.click("Submit review");
    assert_eq!(forge.writes(), [], "and so has a demand");
    write(&mut forge, "Review summary", "The sails turn the wrong way");
    send(&mut forge.client);
    let sent = |verdict: &str, body: &str| {
        let sent = json!({"verdict": verdict, "body": body, "comments": [],
            "expectedHeadSha": SHA});
        ("submitReview", sent)
    };
    let words = "The sails turn the wrong way";
    assert_eq!(forge.writes(), [sent("request-changes", words)]);
    assert_eq!(forge.client.toasts(), ["Changes requested"]);

    // An approval needs no words, and a second press.
    forge.client.click("Approve");
    forge.client.click("Submit review");
    assert_eq!(forge.writes(), []);
    // It was for this approval: another verdict takes it back, by the keyboard as by a click.
    for verdict in ["Request changes", "Approve"] {
        forge.client.named(verdict).focus();
        forge.client.steps(1);
        forge.client.press(Key::Enter);
    }
    assert!(forge.shows("Submit review"), "{:?}", shown(&forge));
    forge.client.click("Submit review");
    assert_eq!(forge.writes(), []);
    forge.confirm("Confirm approve?");
    assert_eq!(forge.writes(), [sent("approve", "")]);
}

/// Bitbucket posts the summary, then gives the verdict: a refusal of the second leaves the first.
#[test]
fn a_verdict_refused_after_its_summary_is_not_sent_blindly_again() {
    let mut forge = opened(json!({"provider": "bitbucket"}));
    forge.client.click("Your review");
    forge.client.click("Approve");
    write(&mut forge, "Review summary", "Well greased");
    let refusal = "Bitbucket returned HTTP 400.";
    forge
        .refuses
        .insert("pullRequests.submitReview", refusal.into());
    // The forge has the summary all the same.
    let (_, activity) = forge.held.get_mut(&12).unwrap();
    let comments = activity["comments"].as_array_mut().unwrap();
    comments.push(comment("posted", "ada", "12:00", "Well greased"));
    activity["commentCount"] = json!(3);
    forge.slow = vec!["pullRequests.activity"];
    forge.client.click("Submit review");
    forge.confirm("Confirm approve?");
    assert_eq!(forge.writes().len(), 1);
    let words = "The review was not submitted, but its summary may already be posted as a comment. \
                 Bitbucket returned HTTP 400. Look at the comments before you send it again.";
    assert!(forge.shows(words), "{:?}", shown(&forge));
    assert!(forge.shows("Well greased"), "the words are kept");
    // Nothing leaves before the comments were read.
    forge.client.click("Submit review");
    forge.confirm("Submit review");
    assert_eq!(forge.writes(), []);
    forge.arrive(false);
    forge.serve();
    assert!(forge.shows("Comments (3)"), "{:?}", shown(&forge));
    forge.client.click("Dismiss");
    assert!(!forge.shows(words));
}

#[test]
fn an_approval_that_does_not_count_says_so() {
    let mut own = Kind::GitHub.own(12);
    own["viewerPermissions"]["approvalAdvisory"] = json!(true);
    let mut forge = opened(own);
    forge.client.click("Your review");
    let note = "Without write access, your approval is visible but doesn't count toward required \
                reviews.";
    assert!(!forge.shows(note));
    forge.client.click("Approve");
    assert!(forge.shows(note));
}

#[test]
fn a_review_waits_for_commits_that_were_not_read() {
    let mut forge = opened(json!({}));
    forge.client.click("Your review");
    write(&mut forge, "Review summary", "Good");
    forge.change(json!({"headSha": "aaaaaaaaaaaa"}));
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.serve();
    assert!(forge.mentions("still applies to 0123456"));
    send(&mut forge.client);
    forge.client.click("Submit review");
    assert_eq!(forge.writes(), []);
    forge.client.click("Load new commits");
    forge.serve();
    forge.client.click("Submit review");
    let sent = forge.writes();
    assert_eq!(sent[0].1["expectedHeadSha"], "aaaaaaaaaaaa", "{sent:?}");
}

#[test]
fn a_thread_is_answered_and_settled() {
    let mut forge = discussed();
    // Each has its own.
    forge.client.click("Reply");
    forge.client.type_text("The left one");
    forge.client.click("Reply");
    let answer = json!({"threadId": "T1", "body": "The left one"});
    assert_eq!(forge.writes(), [("replyToThread", answer)]);
    assert!(forge.shows("The left one"), "{:?}", shown(&forge));
    forge.client.click("Resolve");
    let settled = json!({"threadId": "T1", "resolved": true});
    assert_eq!(forge.writes(), [("setThreadResolution", settled)]);
    // The filter hides what is settled, as in T3.
    assert!(!forge.shows("The left one"));
    forge.client.click("4 hidden");
    forge.client.click("Resolved or dismissed");
    forge
        .client
        .click_named("src/mill.rs:42 Resolved, Outdated");
    forge.client.click("Unresolve");
    let opened = json!({"threadId": "T1", "resolved": false});
    assert_eq!(forge.writes(), [("setThreadResolution", opened)]);
}

#[test]
fn a_thread_that_its_forge_cannot_settle_is_only_answered() {
    let mut forge = discussed();
    assert!(forge.shows("Resolve") && forge.shows("Reply"));
    let (_, activity) = forge.held.get_mut(&12).unwrap();
    for thread in activity["reviewThreads"].as_array_mut().unwrap() {
        thread["canResolve"] = json!(false);
    }
    forge.read_again();
    assert!(!forge.shows("Resolve"), "{:?}", shown(&forge));
    assert!(forge.shows("Reply"));
}

#[test]
fn an_answer_given_up_leaves_no_field() {
    let mut forge = discussed();
    forge.client.click("Reply");
    assert!(forge.shows("Leave a reply"));
    forge.client.press(Key::Escape);
    assert!(!forge.shows("Leave a reply"));
    forge.client.click("Reply");
    forge.client.type_text("Hm");
    // Words are not lost by one key.
    forge.client.press(Key::Escape);
    assert!(forge.shows("Hm"));
    forge.client.click("Cancel");
    assert!(!forge.shows("Hm"));
    assert_eq!(forge.writes(), []);
}

#[test]
fn the_title_and_the_description_are_edited_as_they_were_written() {
    let written = json!({"title": "Turn  the `mill`", "body": "One **way**\r\nonly"});
    let mut forge = opened(written);
    forge.client.click_named("Edit title");
    assert!(forge.shows("Turn  the `mill`"));
    // Saved as it is, there is nothing to send.
    forge.client.press(Key::Enter);
    assert_eq!(forge.writes(), []);
    forge.client.click_named("Edit title");
    forge.client.press(Key::End);
    forge.client.type_text(" back");
    forge.client.press(Key::Enter);
    let title = json!({"title": "Turn  the `mill` back"});
    assert_eq!(forge.writes(), [("update", title)]);
    assert!(!forge.shows("Save"));
    forge.client.click_named("Edit title");
    forge.client.type_text("nothing");
    forge.client.press(Key::Escape);
    assert!(!forge.shows("Save"));
    assert_eq!(forge.writes(), []);

    forge.client.click_named("Edit description");
    assert!(forge.shows("One **way**\nonly"), "{:?}", shown(&forge));
    assert_eq!(forge.focused(), "Description");
    let modifiers = Modifiers::COMMAND | Modifiers::CTRL;
    forge
        .client
        .harness
        .key_press_modifiers(modifiers, Key::End);
    forge.client.steps(2);
    forge.client.type_text(".");
    assert!(forge.shows("One **way**\nonly."), "{:?}", shown(&forge));
    // Somebody else writes it meanwhile.
    forge.change(json!({"body": "Two ways"}));
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.serve();
    assert!(forge.mentions("The description was changed on the host since you began."));
    forge.client.click("Save");
    let body = json!({"body": "One **way**\nonly."});
    assert_eq!(forge.writes(), [("update", body)]);
    assert!(!forge.shows("Save"));
}

#[test]
fn a_title_that_somebody_else_changed_says_so() {
    const WORDS: &str = "The title was changed on the host since you began. Saving yours replaces \
                         it.";
    let mut forge = opened(json!({}));
    forge.client.click_named("Edit title");
    forge.client.press(Key::End);
    forge.client.type_text(" back");
    forge.read_again();
    assert!(!forge.shows(WORDS), "nobody did");
    forge.change(json!({"title": "A title of somebody else"}));
    forge.read_again();
    assert!(forge.shows(WORDS), "{:?}", shown(&forge));
    assert!(forge.shows("Turn the mill 12 back"), "the words are kept");
    // Given up, the next edition starts from what is there.
    forge.client.click("Cancel");
    forge.client.click_named("Edit title");
    assert!(!forge.shows(WORDS));
    forge.client.press(Key::End);
    forge.client.type_text("s ");
    // What is added while the first words are on their way starts from those.
    forge.slow = vec!["pullRequests.update"];
    forge.client.press(Key::Enter);
    forge.serve();
    forge.client.click_named("Title");
    forge.client.press(Key::End);
    forge.client.type_text("!");
    forge.arrive(false);
    forge.serve();
    assert_eq!(forge.writes().len(), 1);
    assert!(
        forge.shows("A title of somebody elses !"),
        "{:?}",
        shown(&forge)
    );
    assert!(!forge.shows(WORDS), "it is the reader's own");
}

#[test]
fn a_text_too_long_for_the_server_is_not_sent() {
    let mut forge = opened(json!({}));
    write(&mut forge, COMMENT, &"é".repeat(65_537));
    assert!(forge.shows("1 character over what the host takes."));
    send(&mut forge.client);
    forge.client.click("Comment");
    assert_eq!(forge.writes(), []);
}

#[test]
fn reviewers_are_picked_and_sent_when_the_list_closes() {
    let mut forge = opened(json!({}));
    forge.client.click_named("Request a review");
    forge.serve();
    assert!(forge.shows("zoe") && forge.shows("millers"));
    forge.client.click("bob");
    forge.client.click("millers");
    forge.client.click("zoe");
    // Changed one's mind.
    forge.client.click("bob");
    forge.client.click("bob");
    assert_eq!(forge.writes(), []);
    forge.client.press(Key::Escape);
    let of = |id: &str, kind: &str| json!({"id": id, "kind": kind});
    let sent = [
        (
            "requestReviewers",
            json!({"reviewers": [of("u-zoe", "user")], "requested": false}),
        ),
        (
            "requestReviewers",
            json!({"requested": true,
            "reviewers": [of("t-mill", "team"), of("u-bob", "user")]}),
        ),
    ];
    assert_eq!(forge.writes(), sent);
    // The keyboard is back where it was.
    assert_eq!(forge.focused(), "Request a review");

    // Closed with nothing changed, there is nothing to send. The forge looks past its first ones.
    forge.client.press(Key::Enter);
    forge.serve();
    forge.client.type_text("fara");
    forge.client.pass(0.3);
    forge.serve();
    assert!(forge.shows("faraday"), "{:?}", shown(&forge));
    forge.client.press(Key::Escape);
    assert_eq!(forge.writes(), []);
}

#[test]
fn labels_are_picked_by_the_keyboard() {
    let mut forge = opened(json!({}));
    forge.enter_on("Change labels");
    forge.serve();
    forge.client.steps(2);
    forge.client.type_text("wi");
    forge.client.press(Key::Enter);
    forge.client.press(Key::Escape);
    let sent = json!({"labels": ["wind"], "applied": true});
    assert_eq!(forge.writes(), [("setLabels", sent)]);
    assert_eq!(forge.client.toasts(), ["Labels updated"]);
}

/// A comment that was sent, its answer still on its way, and a label picked meanwhile.
fn picked_meanwhile() -> Forge {
    let mut forge = opened(json!({}));
    write(&mut forge, COMMENT, "Fine");
    forge.slow = vec!["pullRequests.comment"];
    forge.client.click("Comment");
    forge.serve();
    forge.client.click_named("Change labels");
    forge.serve();
    forge.client.click("wind");
    forge.client.press(Key::Escape);
    assert_eq!(forge.writes().len(), 1, "the comment alone");
    forge
}

#[test]
fn what_is_picked_while_something_is_on_its_way_is_sent_after_it() {
    let mut forge = picked_meanwhile();
    let words = "The labels you picked are sent once the last change is over.";
    assert!(forge.shows(words), "{:?}", shown(&forge));
    // The list would show it without them: it opens again once they are sent.
    forge.client.click_named("Change labels");
    assert!(!forge.shows("wind"));
    // The people are picked apart.
    forge.client.click_named("Request a review");
    forge.serve();
    forge.client.click("bob");
    forge.client.press(Key::Escape);
    let both = "The labels and reviewers you picked are sent once the last change is over.";
    assert!(forge.shows(both), "{:?}", shown(&forge));
    assert_eq!(forge.writes(), []);
    forge.arrive(false);
    let sent = [
        ("setLabels", json!({"labels": ["wind"], "applied": true})),
        (
            "requestReviewers",
            json!({"reviewers": [{"id": "u-bob", "kind": "user"}], "requested": true}),
        ),
    ];
    assert_eq!(forge.writes(), sent);
    assert!(!forge.mentions("you picked"));
    // Nothing is left to send.
    forge.client.pass(5.0);
    assert_eq!(forge.writes(), []);
}

#[test]
fn picks_that_wait_hide_no_refusal_and_can_be_given_up() {
    let mut forge = picked_meanwhile();
    forge
        .refuses
        .insert("pullRequests.comment", "It is locked".into());
    forge.arrive(false);
    // The next write would take the place of what is said of this one.
    assert!(forge.mentions("Could not post the comment. It is locked"));
    let words = "The labels you picked are sent once you dismiss what came of the last change.";
    assert!(forge.shows(words), "{:?}", shown(&forge));
    assert_eq!(forge.writes(), []);
    forge.client.click("Dismiss");
    let sent = json!({"labels": ["wind"], "applied": true});
    assert_eq!(forge.writes(), [("setLabels", sent)]);

    let mut forge = picked_meanwhile();
    forge.client.click("Cancel");
    assert!(!forge.mentions("you picked"));
    forge.arrive(false);
    assert_eq!(forge.writes(), []);

    // Offline, they wait for the server.
    let mut forge = picked_meanwhile();
    forge.client.lose_connection();
    assert!(forge.shows("The labels you picked are sent once the server is back."));
    forge.waiting.clear();
    forge.slow.clear();
    forge.client.reconnect();
    assert_eq!(
        forge.writes(),
        [],
        "the comment is in doubt: that is read first"
    );
    forge.client.click("Dismiss");
    assert_eq!(forge.writes().len(), 1);
}

#[test]
fn a_reaction_is_given_and_taken_back() {
    let mut forge = opened(json!({}));
    let (_, activity) = forge.held.get_mut(&12).unwrap();
    activity["reactions"] = json!([{"content": "heart", "count": 2, "viewerHasReacted": true}]);
    activity["comments"][1]["reactions"] = json!([{"content": "rocket", "count": 1}]);
    forge.client.click_named("Pull request actions");
    forge.client.click("Refresh");
    forge.serve();
    forge.writes();
    forge.client.click_named("heart, 2");
    assert_eq!(
        forge.writes(),
        [("setReaction", json!({"content": "heart", "reacted": false}))]
    );
    forge.client.click_named("rocket, 1");
    let sent = json!({"content": "rocket", "reacted": true, "subjectId": "second"});
    assert_eq!(forge.writes(), [("setReaction", sent)]);
    // Any other from the list of them.
    forge.client.click_named("Add a reaction");
    forge.client.click_named("eyes");
    let sent = json!({"content": "eyes", "reacted": true, "subjectId": "first"});
    assert_eq!(forge.writes(), [("setReaction", sent)]);
    assert_eq!(forge.client.toasts(), [""; 0], "the page shows it");
}

/// Each pull request keeps its own words, for its own server, across a restart too.
#[test]
fn what_was_typed_is_kept_for_its_own_page() {
    let folder = std::env::temp_dir().join(format!("pluto-forge-words-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let settings = folder.join("settings.json");
    let mut forge = opened(json!({}));
    forge.app().client_settings_path = Some(settings.clone());
    forge
        .held
        .insert(13, (Kind::GitHub.own(13), Kind::GitHub.activity(13)));
    write(&mut forge, COMMENT, "For twelve");
    forge.open(13);
    assert!(!forge.shows("For twelve"));
    write(&mut forge, COMMENT, "For thirteen");
    forge.open(12);
    assert!(forge.shows("For twelve") && !forge.shows("For thirteen"));
    // Saved once the typing pauses.
    std::thread::sleep(std::time::Duration::from_millis(900));
    forge.client.steps(2);
    forge.app().file_writer.wait_idle();
    let saved = std::fs::read_to_string(folder.join("ui-state.json")).unwrap();
    let saved: Value = serde_json::from_str(&saved).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(
        saved["pullRequestWords"].as_array().map(Vec::len),
        Some(2),
        "{saved}"
    );

    let mut again = Forge::acting(Kind::GitHub, SIZE);
    again.app().prs = PullRequestsState::read(&saved);
    let server = forge.app().connect.server.clone();
    again.app().connect.server = "http://127.0.0.1:9".into();
    again.open(12);
    assert!(
        !again.shows("For twelve"),
        "another server has its own number 12"
    );
    again.app().connect.server = server;
    again.client.steps(2);
    assert!(again.shows("For twelve"));
    assert_eq!(again.writes(), []);
}

/// Two forges may have the same repository, each with its own number 12.
#[test]
fn the_words_of_two_forges_are_apart() {
    let mut forge = opened(json!({}));
    let app = forge.app();
    let of = |app: &App, host: &str| {
        app.words_of(&Reference::new(PROJECT, Some(host), "ada/engine", 12))
    };
    assert_ne!(of(app, "github.com"), of(app, "git.example"));
    // The forge takes any case for the same one.
    let shouted = Reference::new(PROJECT, Some("github.com"), "Ada/Engine", 12);
    assert_eq!(of(app, "github.com"), app.words_of(&shouted));
}

/// The fields keep the keys that scroll the page, and Tab leaves them.
#[test]
fn a_field_has_its_own_keys() {
    let mut forge = opened(json!({}));
    forge.client.click_named(COMMENT);
    for text in ["a", " ", "b"] {
        forge.client.type_text(text);
    }
    let at = |forge: &Forge| forge.client.named(COMMENT).rect().top();
    let before = at(&forge);
    for key in [
        Key::Home,
        Key::End,
        Key::PageDown,
        Key::Space,
        Key::ArrowDown,
    ] {
        forge.client.press(key);
    }
    assert_eq!(at(&forge), before);
    assert_eq!(forge.focused(), COMMENT);
    assert!(forge.shows("a b"), "{:?}", shown(&forge));
}
