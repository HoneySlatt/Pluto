//! What the page says of each state a pull request, its forge or its server may be in.

use super::fake::*;
use super::*;
use eframe::egui::Vec2;
use pluto_core::protocol::remote_error;

const SIZE: Vec2 = Vec2::new(1440.0, 900.0);

/// What the server's refusal says, as the protocol gives it to the page.
fn refusal(tag: &str, more: Value) -> String {
    let error = with(json!({"_tag": tag}), more);
    remote_error(&json!({"_tag": "Failure", "cause": [{"_tag": "Fail", "error": error}]}))
}

/// Opens number 12, of which the forge says `changes` besides its own.
fn opened(kind: Kind, changes: Value) -> Forge {
    let mut forge = Forge::new(kind, SIZE);
    let (detail, _) = forge.held.get_mut(&12).unwrap();
    *detail = with(detail.take(), changes);
    forge.open(12);
    forge
}

#[test]
fn it_waits_and_says_so() {
    let mut forge = Forge::new(Kind::GitLab, SIZE);
    forge.slow = vec!["pullRequests.detail", "pullRequests.activity"];
    forge.open(12);
    assert!(forge.client.has_named("Loading merge request…"));
    // Its number and its page are known already.
    assert!(forge.shows("#12") && forge.shows("ada/engine"));
    forge.client.click_named("Open merge request #12 on GitLab");
    assert_eq!(forge.browsed(), [Kind::GitLab.url(12)]);
    // The detail comes first: the comments are still to come.
    let (method, key, asked) = forge.waiting.remove(0);
    forge.reply(method, &key, &asked);
    assert!(forge.mentions("What it does, for 12."));
    assert!(forge.shows("Comments"));
    forge.arrive(false);
    assert!(forge.shows("Comments (2)"));
}

#[test]
fn a_refusal_says_why_and_what_to_do() {
    let unavailable = |reason: &str| {
        refusal(
            "PullRequestUnavailableError",
            json!({"reason": reason, "requirement": "Run `gh auth login` and retry."}),
        )
    };
    let not_found = refusal(
        "PullRequestOperationError",
        json!({"reason": "not-found", "operation": "detail", "detail": "Could not resolve"}),
    );
    let failed = refusal(
        "PullRequestOperationError",
        json!({"operation": "detail", "detail": "HTTP 502"}),
    );
    for (said, title, part, settings, retry) in [
        (
            not_found,
            "Pull request #12 not found",
            "It may be an issue rather than a pull request, or this account can't see it.",
            false,
            true,
        ),
        (
            unavailable("cli-missing"),
            "Could not load pull requests",
            "is not installed or set up",
            true,
            true,
        ),
        (
            unavailable("cli-unauthenticated"),
            "Could not load pull requests",
            "gh auth login",
            true,
            true,
        ),
        (
            unavailable("provider-unsupported"),
            "Not read here yet",
            "cannot be read for this project's host yet",
            false,
            false,
        ),
        (
            failed,
            "Could not load pull requests",
            "HTTP 502",
            false,
            true,
        ),
    ] {
        let mut forge = Forge::new(Kind::GitHub, SIZE);
        forge.refuses.insert("pullRequests.detail", said.clone());
        forge.refuses.insert("pullRequests.activity", said.clone());
        forge.open(12);
        assert!(forge.shows(title), "{said}: {:?}", forge.client.texts());
        assert!(forge.mentions(part), "{said}: {:?}", forge.client.texts());
        assert_eq!(forge.shows("Open settings"), settings, "{said}");
        assert_eq!(forge.shows("Retry"), retry, "{said}");
        // It is not asked again by itself.
        forge.asked();
        forge.client.steps(30);
        assert_eq!(forge.asked(), []);
        forge.client.click("Open on GitHub");
        assert_eq!(forge.browsed(), [Kind::GitHub.url(12)]);
        if retry {
            forge.refuses.clear();
            forge.client.click("Retry");
            forge.serve();
            assert!(forge.mentions("What it does, for 12."), "{said}");
        }
        if settings {
            forge.refuses.insert("pullRequests.detail", said.clone());
            forge.client.click_named("Pull request actions");
            forge.client.click("Refresh");
            forge.serve();
            // What was read before the tool signed out stays.
            assert!(forge.mentions("What it does, for 12."));
            assert!(forge.mentions("Could not refresh, so this may be old."));
            forge.client.click("Open settings");
            let page = forge.app().settings_page;
            assert_eq!(page, Some(crate::ui::settings::SOURCE_CONTROL_PAGE));
        }
    }
}

#[test]
fn a_method_the_server_lacks_is_no_error_at_each_opening() {
    let unknown = remote_error(&json!({"cause": [{"_tag": "Die",
        "defect": "Unknown request tag: pullRequests.activity"}]}));
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.refuses.insert("pullRequests.activity", unknown);
    forge.open(12);
    assert!(forge.mentions("What it does, for 12."));
    assert!(
        forge.mentions("This server is older and cannot read it."),
        "{:?}",
        forge.client.texts()
    );
    assert_eq!(forge.reads(), [("detail", 12), ("activity", 12)]);
    // It is not asked for what it does not know.
    forge.open(13);
    assert_eq!(forge.reads(), [("detail", 13)]);
    assert!(forge.client.toasts().is_empty());
}

#[test]
fn where_it_stands_is_said_in_words() {
    for (changes, words) in [
        (json!({}), vec!["Open"]),
        (json!({"isDraft": true}), vec!["Draft"]),
        (
            json!({"state": "closed", "closedAt": "2026-12-03T10:00:00Z"}),
            vec!["Closed"],
        ),
        (
            json!({"state": "merged", "mergedAt": "2026-12-03T10:00:00Z"}),
            vec!["Merged"],
        ),
        // A forge of tomorrow.
        (json!({"state": "awaiting_moon"}), vec!["Awaiting moon"]),
        (
            json!({"mergeability": "conflicting"}),
            vec!["Open", "Conflicts with main"],
        ),
        (
            json!({"mergeQueue": {"state": "awaiting-checks", "position": 2}}),
            vec!["Open", "Queued (#2, awaiting checks)"],
        ),
    ] {
        let forge = opened(Kind::GitHub, changes.clone());
        for word in words {
            assert!(
                forge.shows(word),
                "{changes}: {word}: {:?}",
                forge.client.texts()
            );
        }
    }
}

#[test]
fn a_forge_is_spoken_of_in_its_words() {
    for (kind, title, term, forge_name) in [
        (Kind::GitHub, "Pull request", "pull request", "GitHub"),
        (Kind::GitLab, "Merge request", "merge request", "GitLab"),
        (Kind::Forgejo, "Pull request", "pull request", "Forgejo"),
    ] {
        let mut forge = opened(kind, json!({}));
        assert!(
            forge
                .client
                .has_named(&format!("Open {term} #12 on {forge_name}"))
        );
        forge.client.click_named(&format!("{title} actions"));
        assert!(forge.shows(&format!("Open on {forge_name}")));
        forge.client.click(&format!("Open on {forge_name}"));
        assert_eq!(forge.browsed(), [kind.url(12)]);
        forge.client.click_named(&format!("{title} actions"));
        let copied = forge.client.click("Copy link");
        assert_eq!(copied, Some(kind.url(12)));
        forge.client.click_named(&format!("{title} actions"));
        assert_eq!(forge.client.click("Copy number"), Some("#12".into()));
        forge.client.click("Timeline");
        assert!(
            forge.shows(&format!("{title} opened")),
            "{:?}",
            forge.client.texts()
        );
    }
}

/// Whatever is absent or odd, the page draws, and what it cannot name it shows as it was said.
#[test]
fn a_poor_or_odd_answer_still_draws() {
    let mut forge = Forge::new(Kind::Forgejo, SIZE);
    let bare = json!({"number": 12, "state": "open", "repository": "ada/engine"});
    let odd = json!({"number": 13, "state": "open", "repository": "ada/engine",
        "provider": "forgejo", "url": Kind::Forgejo.url(13), "title": "Odd",
        "reviewDecision": "ask-the-moon", "mergeability": "perhaps", "labels": "none",
        "checks": [{"name": "tides", "status": "ebbing"}, 7, {"status": "success"}],
        "author": 5, "additions": -3, "later": {"a": 1}});
    let activity = json!({"comments": [null, {"id": "x", "kind": "haiku", "body": 5},
            comment("fine", "bob", "08:00", "This one reads")],
        "reviewThreads": "none", "commits": [{}], "reactions": [{"content": "moon", "count": 1}]});
    forge.held.insert(12, (bare, json!({})));
    forge.held.insert(13, (odd, activity));
    forge.open(12);
    assert!(forge.shows("Open"), "{:?}", forge.client.texts());
    assert!(forge.shows("No description provided."));
    forge.client.click("Timeline");
    forge.open(13);
    assert!(forge.shows("Ask the moon"), "{:?}", forge.client.texts());
    assert!(forge.mentions("This one reads"));
    forge.client.click("Checks");
    assert!(forge.shows("Ebbing"), "{:?}", forge.client.texts());
    // What is no answer at all is said to be so.
    let mut forge = Forge::new(Kind::Forgejo, SIZE);
    forge.held.insert(12, (json!("pull request"), json!([])));
    forge.open(12);
    assert!(
        forge.shows("Could not load pull requests"),
        "{:?}",
        forge.client.texts()
    );
}

#[test]
fn the_list_says_what_became_of_it() {
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.refuses.insert("pullRequests.list", "HTTP 502".into());
    forge.app().open_pull_requests();
    forge.client.steps(3);
    forge.serve();
    assert!(forge.shows("Could not load pull requests"));
    forge.refuses.clear();
    forge.client.click("Retry");
    forge.serve();
    assert!(
        forge.shows("Turn the mill 12"),
        "{:?}",
        forge.client.texts()
    );
    forge.refuses.insert("pullRequests.list", "HTTP 502".into());
    forge.client.click_named("Refresh pull requests");
    forge.serve();
    assert!(forge.shows("Turn the mill 12"));
    assert!(forge.mentions("Could not refresh, so this may be old. HTTP 502"));
    forge.client.lose_connection();
    assert!(forge.shows("Turn the mill 12"));
    assert!(forge.mentions("Not connected. This list may be old."));
}
