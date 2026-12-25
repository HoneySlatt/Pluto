//! What becomes of a write whose answer is a refusal, late, or lost: it is never sent twice, and
//! what nobody knows is said and read again.

use super::fake::*;
use super::*;
use eframe::egui::Vec2;
use pluto_core::protocol::NO_RECEIPT;

const SIZE: Vec2 = Vec2::new(1440.0, 1400.0);
const RUN: &str = "pullRequests.runAction";

/// A merge of number 12 that was sent, its answer still on its way.
fn merging() -> Forge {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    forge.open(12);
    forge.slow = vec![RUN];
    forge.client.click("Merge");
    forge.serve();
    forge.client.click("Merge");
    assert_eq!(forge.writes().len(), 1);
    forge
}

fn shown(forge: &Forge) -> Vec<String> {
    let texts = forge.client.texts();
    texts.into_iter().map(|(text, _)| text).collect()
}

fn choose(forge: &mut Forge, item: &str) {
    forge.client.click_named("Pull request actions");
    forge.client.click(item);
}

#[test]
fn one_write_at_a_time_for_a_pull_request() {
    let mut forge = merging();
    assert!(forge.shows("Merging..."));
    forge.client.click("Merging...");
    choose(&mut forge, "Convert to draft");
    assert_eq!(forge.writes(), []);
    // Another one is not held by it.
    forge.client.press(eframe::egui::Key::Escape);
    forge
        .held
        .insert(13, (Kind::GitHub.own(13), Kind::GitHub.activity(13)));
    forge.open(13);
    choose(&mut forge, "Convert to draft");
    assert_eq!(forge.writes().len(), 1);
    // Done, it is read again before the next may leave: the page is from before.
    forge.open(12);
    forge.slow = vec!["pullRequests.detail"];
    let (method, key, asked) = forge.waiting.remove(0);
    forge.reply(method, &key, &asked);
    forge.serve();
    assert!(forge.shows("Merging..."), "{:?}", shown(&forge));
    forge.client.click("Merging...");
    assert_eq!(forge.writes(), []);
    assert!(!forge.shows("Merge this pull request?"));
    forge.arrive(false);
    forge.serve();
    assert!(forge.shows("Merged"));
}

#[test]
fn a_refusal_is_said_in_the_hosts_words_and_may_be_tried_again() {
    let mut forge = merging();
    let long = format!(
        "Required status check \"build\" is failing. {}",
        "x".repeat(5_000)
    );
    forge.refuses.insert(RUN, long);
    forge.arrive(false);
    let texts = shown(&forge);
    let said = texts
        .iter()
        .find(|text| text.contains("Required status check"));
    let said = said.expect("the host's words");
    assert!(
        said.starts_with("Could not merge this pull request. "),
        "{said}"
    );
    assert!(said.chars().count() < 400, "{}", said.len());
    assert_eq!(forge.client.toasts(), [""; 0], "the page says it");
    // A stranger's words are text: no link, no formatting.
    forge.refuses.insert(
        RUN,
        "See [here](file:///etc/passwd) **now** \u{202e}".into(),
    );
    forge.client.click("Merge");
    forge.serve();
    forge.client.click("Merge");
    assert_eq!(forge.writes().len(), 1, "the reader sent it again");
    assert!(
        forge.mentions("See [here](file:///etc/passwd) **now**"),
        "{:?}",
        shown(&forge)
    );
    forge.client.click("Dismiss");
    assert!(!forge.mentions("See [here]"));
}

#[test]
fn an_answer_that_never_comes_is_unknown_and_nothing_is_sent_again() {
    let mut forge = merging();
    let (_, key, asked) = forge.waiting.remove(0);
    forge.slow = vec!["pullRequests.detail"];
    forge.client.answer(&key, Err(NO_RECEIPT));
    let words = "The answer was lost: it is not known whether the pull request was merged.";
    assert!(forge.mentions(words), "{:?}", shown(&forge));
    assert!(forge.mentions("The page is being read again."));
    let sent = forge.asked();
    let sent: Vec<&str> = sent
        .iter()
        .filter_map(|one| match one {
            crate::ui::settings_parts::testing::Sent::Request(method, ..) => Some(*method),
            _ => None,
        })
        .collect();
    // The forge itself is asked, not only what the server kept.
    assert!(sent.contains(&"pullRequests.invalidate"), "{sent:?}");
    assert!(sent.contains(&"pullRequests.detail"), "{sent:?}");
    assert!(!sent.contains(&RUN), "{sent:?}");
    // Nothing can be done before that is read.
    forge.client.click("Merge");
    assert!(!forge.shows("Merge this pull request?"));
    // It was merged after all.
    forge.change(json!({"state": "merged"}));
    forge.arrive(false);
    assert!(forge.shows("Merged"));
    // The answer that comes too late does nothing.
    let toasts = forge.client.toasts();
    forge.reply(RUN, &key, &asked);
    forge.serve();
    assert_eq!(forge.client.toasts(), toasts);
}

#[test]
fn a_connection_that_drops_leaves_it_unknown() {
    let mut forge = merging();
    forge.client.lose_connection();
    assert!(forge.mentions("it is not known whether the pull request was merged"));
    assert!(forge.mentions("The page is read again once the server is back."));
    forge.waiting.clear();
    forge.slow.clear();
    forge.client.reconnect();
    let sent = forge.reads();
    assert!(!sent.contains(&("runAction", 12)), "{sent:?}");
    assert!(sent.contains(&("detail", 12)), "{sent:?}");
    assert!(sent.contains(&("invalidate", 0)), "{sent:?}");
    // It was not: the reader may do it over, once.
    forge.client.click("Merge");
    forge.serve();
    forge.client.click("Merge");
    assert_eq!(forge.writes().len(), 1);
    assert!(forge.shows("Merged"));
}

/// Out of sight, it is told where the reader is.
#[test]
fn what_came_of_it_is_told_away_from_its_page() {
    let mut forge = merging();
    forge.open(13);
    forge.refuses.insert(RUN, "Protected branch".into());
    forge.arrive(false);
    assert_eq!(forge.client.toasts(), ["Could not merge this pull request"]);
    assert!(
        !forge.mentions("Could not merge this pull request. "),
        "on the wrong page"
    );
    forge.refuses.clear();
    forge.open(12);
    assert!(forge.mentions("Could not merge this pull request. Protected branch"));
}

#[test]
fn another_server_gets_none_of_it() {
    let mut forge = merging();
    let (_, key, asked) = forge.waiting.remove(0);
    let connect = forge.app().connect.server.clone();
    forge.app().forget_pull_requests();
    forge.app().connect.server = "http://127.0.0.1:9".into();
    forge.client.steps(2);
    let toasts = forge.client.toasts();
    let [toast] = &toasts[..] else {
        panic!("{toasts:?}")
    };
    assert!(
        toast.contains("it is not known whether the pull request was merged"),
        "{toast}"
    );
    forge.slow.clear();
    forge.serve();
    // The next one never hears of it, and what the last one answers is nobody's.
    forge.reply(RUN, &key, &asked);
    assert_eq!(forge.writes(), []);
    assert_eq!(forge.client.toasts(), toasts);
    assert!(
        !forge.mentions("was merged. It was sent once"),
        "{:?}",
        shown(&forge)
    );
    forge.app().connect.server = connect;
}

/// The words that a write carried go from the server they were written for, which may no longer be
/// the application's when it is known what became of them.
#[test]
fn a_posted_comment_is_no_draft_on_the_server_that_sent_it() {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    forge.open(12);
    forge.client.click_named("Comment on this pull request");
    forge.client.type_text("Not now");
    forge.slow = vec![RUN];
    forge.client.click("Close with comment");
    forge.confirm("Confirm close?");
    assert_eq!(forge.writes().len(), 2, "the comment is on the forge");
    assert_ne!(forge.app().prs.unsent(), json!([]));
    // In the order of `App::forget_server`.
    forge.app().connect.server = "http://127.0.0.1:9".into();
    forge.app().forget_pull_requests();
    forge.client.steps(2);
    let toasts = forge.client.toasts();
    assert!(toasts[0].contains("The comment was posted."), "{toasts:?}");
    assert_eq!(forge.app().prs.unsent(), json!([]));
    assert!(forge.app().prs.sending.is_empty());
}

/// What the last server allowed says nothing of the next one.
#[test]
fn another_server_says_itself_what_it_allows() {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    let session = json!({"authenticated": true, "permissions": ["orchestration:read"]});
    forge.app().prs.set_session(&Ok(session));
    forge.open(12);
    assert!(forge.mentions("This connection may only read."));
    forge.app().forget_pull_requests();
    forge.open(12);
    assert!(!forge.mentions("This connection may only read."));
    assert!(forge.shows("Merge"), "{:?}", shown(&forge));
}

/// The forge said that it is done: its page says apart that it cannot be read, and holds nothing.
#[test]
fn what_was_done_does_not_wait_for_a_page_that_cannot_be_read() {
    let mut forge = Forge::acting(Kind::GitHub, Vec2::new(1440.0, 2200.0));
    forge.open(12);
    forge.client.click_named("Comment on this pull request");
    forge.client.type_text("Fine");
    let activity = "pullRequests.activity";
    forge.refuses.insert(activity, "HTTP 502".into());
    forge.client.click("Comment");
    assert_eq!(forge.writes().len(), 1);
    forge.client.steps(2);
    assert!(!forge.shows("Posting..."), "{:?}", shown(&forge));
    assert_eq!(forge.client.toasts(), ["Comment posted"]);
    let words = "Could not refresh the activity, so it may be old.";
    assert!(forge.mentions(words), "{:?}", shown(&forge));
    forge.client.click("Merge");
    forge.serve();
    assert!(forge.shows("Merge this pull request?"));
    forge.client.click("Cancel");
    forge.refuses.clear();
    forge.client.click("Retry");
    forge.serve();
    assert!(!forge.mentions(words) && forge.shows("Comments (3)"));
}

/// Nobody knows what was done: that waits until the page was read, and says that it could not be.
#[test]
fn a_doubt_that_cannot_be_read_offers_to_try_again() {
    let mut forge = merging();
    forge
        .refuses
        .insert("pullRequests.detail", "Rate limited".into());
    let (_, key, _) = forge.waiting.remove(0);
    forge.client.answer(&key, Err(NO_RECEIPT));
    forge.serve();
    assert!(!forge.mentions("The page is being read again."));
    assert!(
        forge.mentions("The page could not be read again."),
        "{:?}",
        shown(&forge)
    );
    forge.client.click("Merge");
    assert!(!forge.shows("Merge this pull request?"));
    forge.refuses.clear();
    forge.change(json!({"state": "merged"}));
    forge.client.click("Refresh");
    forge.serve();
    assert!(forge.shows("Merged"), "{:?}", shown(&forge));
    forge.client.click("Dismiss");
    assert!(!forge.mentions("The answer was lost"));
}

/// The server cuts what takes too long while the forge works: that is no refusal.
#[test]
fn a_forge_that_was_cut_leaves_a_doubt() {
    let mut forge = merging();
    forge
        .refuses
        .insert(RUN, "Could not reach GitHub at github.com.".into());
    forge.arrive(false);
    let words = "No clear answer came: it is not known whether the pull request was merged. Could \
                 not reach GitHub at github.com. It was sent once and is not sent again.";
    assert!(forge.mentions(words), "{:?}", shown(&forge));
    assert_eq!(forge.writes(), []);
}
