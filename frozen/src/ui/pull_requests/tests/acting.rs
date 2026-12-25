//! What is done to a pull request as a whole: its merge, its life, and what each asks first.

use super::fake::*;
use super::*;
use eframe::egui::{Event, Key, Modifiers, Vec2};

const SIZE: Vec2 = Vec2::new(1440.0, 1400.0);

/// Number 12 open, with `changes` on what the forge holds of it.
fn opened(kind: Kind, changes: Value) -> Forge {
    let mut forge = Forge::acting(kind, SIZE);
    forge.change(changes);
    forge.open(12);
    forge.writes();
    forge
}

/// Chooses an item of the page's menu.
fn choose(forge: &mut Forge, item: &str) {
    forge.client.click_named("Pull request actions");
    forge.client.click(item);
}

/// The items of the page's menu, which is left closed.
fn menu(forge: &mut Forge) -> Vec<String> {
    let before: Vec<String> = texts(forge);
    forge.client.click_named("Pull request actions");
    let after = texts(forge);
    forge.client.press(Key::Escape);
    let mut items = after;
    for text in before {
        if let Some(place) = items.iter().position(|item| *item == text) {
            items.remove(place);
        }
    }
    items
}

fn texts(forge: &Forge) -> Vec<String> {
    let texts = forge.client.texts();
    texts.into_iter().map(|(text, _)| text).collect()
}

fn action(name: &str, more: Value) -> (&'static str, Value) {
    ("runAction", with(more, json!({"action": name})))
}

fn merge(method: &str) -> (&'static str, Value) {
    action(
        "merge",
        json!({"mergeMethod": method, "expectedHeadSha": SHA}),
    )
}

const RUNNING: &str = r#"[{"name": "build", "status": "pending"}]"#;

fn running() -> Value {
    serde_json::from_str(RUNNING).expect("the checks")
}

#[test]
fn a_merge_says_what_it_does_and_is_sent_once_it_is_answered() {
    let mut forge = opened(Kind::GitHub, json!({}));
    forge.client.click("Merge");
    assert_eq!(forge.writes(), [], "it asks first");
    for wanted in [
        "Merge this pull request?",
        "Turn the mill 12 #12",
        "0123456, the last of mill-12",
        "main of ada/engine",
        "mill-12 is kept, unless the repository itself deletes merged branches.",
        "Squash and merge",
        "Rebase and merge",
    ] {
        assert!(forge.shows(wanted), "{wanted}: {:?}", texts(&forge));
    }
    assert!(!forge.shows("Fast-forward merge"), "GitHub has none");
    forge.client.click("Squash and merge");
    assert_eq!(forge.writes(), []);
    // The words of the button are the method's: the last drawn is the button.
    forge.client.click("Squash and merge");
    assert_eq!(forge.writes(), [merge("squash")]);
    assert_eq!(forge.client.toasts(), ["Merge requested"]);
    assert!(forge.shows("Merged"), "{:?}", texts(&forge));
    assert!(!forge.shows("Merge this pull request?"));

    // The next one starts from the same method.
    forge.change(json!({"state": "open"}));
    choose(&mut forge, "Refresh");
    forge.serve();
    assert!(forge.shows("Squash and merge"));
}

#[test]
fn a_merge_that_is_not_wanted_sends_nothing() {
    let mut forge = opened(Kind::GitHub, json!({}));
    for close in ["Cancel", "Escape"] {
        forge.client.click("Merge");
        assert!(forge.shows("Merge this pull request?"));
        match close {
            "Escape" => forge.client.press(Key::Escape),
            _ => {
                forge.client.click(close);
            }
        }
        assert!(!forge.shows("Merge this pull request?"), "{close}");
    }
    // Another page than the one it is about.
    forge.client.click("Merge");
    forge.open(13);
    forge.client.steps(3);
    forge.open(12);
    assert!(!forge.shows("Merge this pull request?"));
    assert_eq!(forge.writes(), []);
}

/// Where the repository lets one way only, there is nothing to choose, and it is said all the same.
#[test]
fn the_only_way_to_merge_is_named() {
    let only = json!({"mergeCapabilities": {"merge": false, "squash": true, "rebase": false}});
    let mut forge = opened(Kind::GitHub, only);
    forge.client.click("Squash and merge");
    assert!(forge.shows("Merge this pull request?"));
    let words = "Squash and merge. All the commits as a single one.";
    assert!(forge.shows(words), "{:?}", texts(&forge));
    assert!(!forge.shows("Rebase and merge"));
    assert_eq!(forge.writes(), []);
    forge.client.click("Squash and merge");
    assert_eq!(forge.writes(), [merge("squash")]);
}

/// Forgejo deletes the branch by the repository's default, and says so nowhere else.
#[test]
fn a_merge_says_what_becomes_of_the_branch() {
    let mut forge = opened(
        Kind::Forgejo,
        json!({"headRepositoryNameWithOwner": "bob/engine"}),
    );
    forge.client.click("Merge");
    let words = "If this repository deletes merged branches by default, mill-12 is deleted with \
                 the merge, without another question.";
    assert!(forge.shows(words), "{:?}", texts(&forge));
    assert!(forge.shows("0123456, the last of mill-12 (bob/engine)"));
    assert!(forge.shows("Fast-forward merge"));

    // A merge request of GitLab's may say it itself, and the server does not pass that on.
    let mut forge = opened(Kind::GitLab, json!({}));
    forge.client.click("Merge");
    let words = "mill-12 is deleted with the merge if this merge request or its repository is set \
                 to do it, which the server does not tell. It is kept otherwise.";
    assert!(forge.shows(words), "{:?}", texts(&forge));
}

#[test]
fn the_project_says_how_it_merges() {
    let mut forge = Forge::acting(Kind::GitHub, SIZE);
    let settings = &mut forge.app().state.config["settings"];
    settings["pullRequestMergeMethod"] = json!("squash");
    forge.open(12);
    assert!(forge.shows("Squash and merge"));
    let own = json!({PROJECT: {"pullRequestMergeMethod": "rebase"}});
    forge.app().state.config["settings"]["projectSettingsOverrides"] = own;
    forge.client.steps(2);
    assert!(forge.shows("Rebase and merge"));
    // One that the repository does not allow is not proposed.
    let own = json!({PROJECT: {"pullRequestMergeMethod": "fast-forward"}});
    forge.app().state.config["settings"]["projectSettingsOverrides"] = own;
    forge.client.steps(2);
    assert!(forge.shows("Merge"));
}

#[test]
fn a_merge_by_itself_is_armed_and_called_off() {
    let mut forge = opened(Kind::GitHub, json!({"checks": running()}));
    assert!(!forge.shows("Merge"), "its checks are running");
    forge.client.click("Auto-merge");
    assert!(forge.shows("By itself, as soon as its checks and its reviews let it."));
    assert_eq!(forge.writes(), []);
    forge.client.click("Enable auto-merge");
    let sent = json!({"mergeMethod": "merge", "expectedHeadSha": SHA});
    assert_eq!(forge.writes(), [action("enable-auto-merge", sent)]);
    let items = menu(&mut forge);
    assert!(items.contains(&"Merge now".to_owned()), "{items:?}");
    assert!(
        !items.contains(&"Enable auto-merge".to_owned()),
        "{items:?}"
    );
    choose(&mut forge, "Disable auto-merge");
    assert_eq!(forge.writes(), [action("disable-auto-merge", json!({}))]);

    // In the queue, it is taken out of it, and there is no merge past it.
    let queue = json!({"mergeQueue": {"state": "queued", "position": 1}});
    let mut forge = opened(Kind::GitHub, queue);
    assert!(forge.shows("Queued"));
    let items = menu(&mut forge);
    assert!(!items.contains(&"Merge now".to_owned()), "{items:?}");
    choose(&mut forge, "Remove from queue");
    assert_eq!(forge.writes(), [action("disable-auto-merge", json!({}))]);
}

#[test]
fn a_merge_past_the_checks_is_in_the_menu() {
    let mut forge = opened(Kind::GitHub, json!({"checks": running()}));
    choose(&mut forge, "Merge now");
    assert!(forge.shows("Merge this pull request?"));
    assert_eq!(forge.writes(), []);
    // The last one drawn is the button of the dialog.
    forge.client.click("Merge");
    assert_eq!(forge.writes(), [merge("merge")]);
}

#[test]
fn a_stack_is_merged_on_its_forge() {
    let mut forge = opened(
        Kind::GitHub,
        json!({"stack": {"layers": [{"number": 11}, {"number": 12}]}}),
    );
    forge.slow = vec!["pullRequests.stack"];
    forge.client.click("Merge");
    forge.serve();
    assert!(forge.shows("Checking stack membership…"));
    forge.client.click("Merge");
    forge.arrive(false);
    let words = "It is in a stack of 2, which are merged together. Merge it on GitHub.";
    assert!(forge.shows(words), "{:?}", texts(&forge));
    forge.client.click("Merge");
    assert_eq!(forge.writes(), []);

    let mut forge = opened(Kind::GitHub, json!({}));
    forge
        .refuses
        .insert("pullRequests.stack", "No answer".into());
    forge.client.click("Merge");
    forge.serve();
    assert!(forge.shows("Couldn't check stack membership."));
    forge.client.click("Merge");
    assert_eq!(forge.writes(), []);
}

#[test]
fn commits_pushed_since_are_said_and_nothing_is_sent_for_them() {
    let mut forge = opened(Kind::GitHub, json!({}));
    forge.client.click("Merge");
    forge.client.steps(2);
    forge.serve();
    // They come while the dialog is open.
    forge.change(json!({"headSha": "aaaaaaaaaaaa", "updatedAt": "2026-12-02T11:00:00Z"}));
    let reference = forge.app().prs.asking.as_ref().unwrap().reference.clone();
    forge.app().prs.cache.written(&reference);
    forge.client.steps(2);
    forge.serve();
    assert!(forge.shows("New commits were pushed since. Load them before you merge."));
    forge.client.click("Merge");
    assert_eq!(forge.writes(), []);
    forge.client.click("Cancel");
    let words = "New commits were pushed. A merge or a review still applies to 0123456.";
    assert!(forge.shows(words), "{:?}", texts(&forge));
    forge.client.click("Merge");
    assert!(!forge.shows("Merge this pull request?"));
    assert_eq!(forge.writes(), []);
    // Loaded, they are what is merged.
    forge.client.click("Load new commits");
    let reads = forge.reads();
    assert!(reads.contains(&("invalidate", 0)), "{reads:?}");
    assert!(!forge.shows(words));
    forge.client.click("Merge");
    forge.serve();
    assert!(forge.shows("aaaaaaa, the last of mill-12"));
    forge.client.click("Merge");
    let sent = json!({"mergeMethod": "merge", "expectedHeadSha": "aaaaaaaaaaaa"});
    assert_eq!(forge.writes(), [action("merge", sent)]);
}

/// The one in daily use does not know `expectedHeadSha`: it would merge whatever is there.
#[test]
fn an_older_server_offers_nothing_that_is_tied_to_a_commit() {
    const WHY: &str = "This server can't tie a merge or a review to the commits you read, so \
                       they are not offered here. Update it to 0.1.13 or later.";
    for version in ["0.0.45", "0.1.12", ""] {
        let mut forge = opened(Kind::GitHub, json!({"workflowApprovalsRequired": 1}));
        forge.serves(version);
        assert!(forge.shows(WHY), "{version}");
        for hidden in ["Merge", "Your review", "Approve workflows to run"] {
            assert!(!forge.shows(hidden), "{version}: {hidden}");
        }
        let items = menu(&mut forge);
        assert!(
            !items.iter().any(|item| item.contains("merge")),
            "{items:?}"
        );
        // What needs no commit is there.
        choose(&mut forge, "Convert to draft");
        assert_eq!(forge.writes(), [action("draft", json!({}))]);
    }
    // An account that may do none of it is told nothing.
    let mut forge = Forge::new(Kind::GitHub, SIZE);
    forge.serves("0.0.45");
    forge.open(12);
    assert!(!forge.shows(WHY));
}

#[test]
fn a_branch_is_brought_up_to_date() {
    let behind = json!({"baseComparison": "behind", "behindBy": 2});
    let mut forge = opened(Kind::GitHub, behind.clone());
    forge.client.click("Update branch");
    let sent = json!({"updateMethod": "merge"});
    assert_eq!(forge.writes(), [action("update-branch", sent)]);
    // Its new commit is the one that was asked for: it is no news.
    assert!(
        !forge.client.mentions("New commits were pushed"),
        "{:?}",
        texts(&forge)
    );
    assert!(!forge.shows("Update branch"));
    forge.client.click("Merge");
    forge.serve();
    assert!(forge.shows("fedcba9, the last of mill-12"));

    // A rebase writes the branch again: it asks.
    let mut forge = opened(Kind::GitHub, behind);
    forge.client.click("Update with rebase");
    assert_eq!(forge.writes(), []);
    let words = "The commits of mill-12 are written again on top of main, and the branch is \
                 replaced. Whoever has it checked out has to fetch it again.";
    assert!(forge.shows(words));
    forge.client.click("Update with rebase");
    let sent = json!({"updateMethod": "rebase", "expectedHeadSha": SHA});
    assert_eq!(forge.writes(), [action("update-branch", sent)]);
}

/// The dialog keeps the branch that it named, and what is read since can only hold it back.
#[test]
fn a_question_is_for_the_target_that_it_named() {
    let words = "The pull request goes into release now, no longer into main. Close this and look \
                 again.";
    let behind = json!({"baseComparison": "behind", "behindBy": 2});
    for (button, answer, changes, named) in [
        ("Merge", "Merge", json!({}), "main of ada/engine"),
        (
            "Auto-merge",
            "Enable auto-merge",
            json!({"checks": running()}),
            "main of ada/engine",
        ),
        (
            "Update with rebase",
            "Update with rebase",
            behind,
            "The commits of mill-12 are written again on top of main, and the branch is replaced. \
             Whoever has it checked out has to fetch it again.",
        ),
    ] {
        let mut forge = opened(Kind::GitHub, changes);
        forge.client.click(button);
        forge.serve();
        assert!(forge.shows(named), "{button}: {:?}", texts(&forge));
        assert!(!forge.shows(words));
        forge.change(json!({"baseBranch": "release", "updatedAt": "2026-12-02T11:00:00Z"}));
        forge.read_again();
        assert!(forge.shows(words), "{button}: {:?}", texts(&forge));
        assert!(forge.shows(named), "it says what was asked: {button}");
        forge.client.click(answer);
        assert_eq!(forge.writes(), [], "{button}");
        // Asked again, it is for the new one.
        forge.client.click("Cancel");
        forge.client.click(button);
        forge.serve();
        assert!(!forge.shows(words) && !forge.shows(named), "{button}");
        forge.client.click(answer);
        assert_eq!(forge.writes().len(), 1, "{button}");
    }
}

/// The base that changed on the forge since the page was read: the dialog has it read once more.
#[test]
fn a_question_has_the_page_read_again() {
    let mut forge = opened(Kind::GitHub, json!({"baseComparison": "behind"}));
    forge.change(json!({"baseBranch": "release"}));
    for (button, once) in [("Merge", true), ("Update with rebase", false)] {
        forge.reads();
        forge.client.click(button);
        let reads = forge.reads();
        assert!(reads.contains(&("invalidate", 0)), "{button}: {reads:?}");
        assert!(reads.contains(&("detail", 12)), "{button}: {reads:?}");
        let said = forge.mentions("goes into release now, no longer into main");
        assert_eq!(said, once, "{button}: {:?}", texts(&forge));
        forge.client.click("Cancel");
    }
    // The button does not wait for it.
    let mut forge = opened(Kind::GitLab, json!({}));
    forge.slow = vec!["pullRequests.invalidate", "pullRequests.detail"];
    forge.client.click("Merge");
    forge.serve();
    forge.client.click("Merge");
    assert_eq!(forge.writes(), [merge("merge")]);
}

#[test]
fn a_rebase_is_for_the_commits_that_were_read() {
    let behind = json!({"baseComparison": "behind", "behindBy": 2});
    // One that ties nothing to a commit still has the page to look at what it names.
    for version in ["0.1.17", "0.0.45"] {
        let mut forge = opened(Kind::GitHub, behind.clone());
        forge.serves(version);
        forge.client.click("Update with rebase");
        forge.serve();
        forge.change(json!({"headSha": "aaaaaaaaaaaa", "updatedAt": "2026-12-02T11:00:00Z"}));
        forge.read_again();
        let words = "New commits were pushed since. Close this and look again.";
        assert!(forge.shows(words), "{version}: {:?}", texts(&forge));
        forge.client.click("Update with rebase");
        assert_eq!(forge.writes(), [], "{version}");
        forge.client.click("Cancel");
        if version == "0.1.17" {
            forge.client.click("Update with rebase");
            assert!(!forge.shows("Update with rebase?"), "they are not loaded");
            forge.client.click("Load new commits");
            forge.serve();
        }
        forge.client.click("Update with rebase");
        forge.serve();
        forge.client.click("Update with rebase");
        let sent = json!({"updateMethod": "rebase", "expectedHeadSha": "aaaaaaaaaaaa"});
        assert_eq!(forge.writes(), [action("update-branch", sent)], "{version}");
    }
}

#[test]
fn a_draft_and_a_conflict_come_before_the_merge() {
    let mut forge = opened(Kind::GitHub, json!({"isDraft": true, "checks": running()}));
    assert!(!forge.shows("Merge") && !forge.shows("Auto-merge"));
    let items = menu(&mut forge);
    assert!(
        !items.contains(&"Ready for review".to_owned()),
        "it is the button"
    );
    forge.client.click("Ready for review");
    assert_eq!(forge.writes(), [action("ready", json!({}))]);
    assert_eq!(forge.client.toasts(), ["Marked ready for review"]);
    choose(&mut forge, "Convert to draft");
    assert_eq!(forge.writes(), [action("draft", json!({}))]);

    let mut forge = opened(
        Kind::GitHub,
        json!({"mergeability": "conflicting", "isDraft": true}),
    );
    forge.client.click("Resolve conflicts");
    assert_eq!(forge.writes(), []);
    let words = "Resolve the conflicts of this pull request with its base branch.";
    assert!(forge.app().composer.contains(words));
}

#[test]
fn what_ends_it_is_pressed_twice_within_three_seconds() {
    let mut forge = opened(Kind::GitHub, json!({}));
    choose(&mut forge, "Close pull request");
    assert_eq!(forge.writes(), []);
    assert!(forge.shows("Confirm close?"), "{:?}", texts(&forge));
    forge.client.pass(3.1);
    assert!(forge.shows("Close pull request"), "{:?}", texts(&forge));
    // Once more, then at once.
    forge.client.click("Close pull request");
    assert_eq!(forge.writes(), []);
    forge.confirm("Confirm close?");
    assert_eq!(forge.writes(), [action("close", json!({}))]);
    assert!(forge.shows("Closed"));
    assert_eq!(forge.client.toasts(), ["Pull request closed"]);

    choose(&mut forge, "Reopen pull request");
    assert_eq!(forge.writes(), [action("reopen", json!({}))]);

    let mut forge = opened(Kind::GitHub, json!({"state": "merged"}));
    choose(&mut forge, "Revert changes");
    forge.client.press(Key::Escape);
    choose(&mut forge, "Revert changes");
    assert_eq!(forge.writes(), [], "closed since the first press");
    forge.confirm("Confirm revert?");
    assert_eq!(forge.writes(), [action("revert", json!({}))]);
}

/// The second click of a double click is on its way before the first one's question can be read.
#[test]
fn a_double_click_is_one_press() {
    let quick = |forge: &mut Forge, first: &str, then: &str, write: (&'static str, Value)| {
        let drawn = forge.client.texts();
        let button = drawn.iter().rfind(|(text, _)| text == first);
        let at = button.expect("what takes two presses").1.center();
        forge.client.click_at(at);
        // The third of three clicks is no answer either.
        for _ in 0..2 {
            forge.client.click_at(at);
            assert_eq!(forge.writes(), [], "{first}");
            assert!(forge.shows(then), "{first}: {:?}", texts(forge));
        }
        forge.confirm(then);
        assert_eq!(forge.writes().last(), Some(&write), "{first}");
    };
    let mut forge = opened(Kind::GitHub, json!({}));
    forge.client.click_named("Pull request actions");
    let close = || action("close", json!({}));
    quick(&mut forge, "Close pull request", "Confirm close?", close());

    let mut forge = opened(Kind::GitHub, json!({"state": "merged"}));
    forge.client.click_named("Pull request actions");
    let revert = action("revert", json!({}));
    quick(&mut forge, "Revert changes", "Confirm revert?", revert);

    let mut forge = opened(Kind::GitHub, json!({"workflowApprovalsRequired": 2}));
    let sent = action("approve-workflows", json!({"expectedHeadSha": SHA}));
    let button = "Approve workflows to run";
    quick(&mut forge, button, "Confirm approve?", sent);

    let mut forge = opened(Kind::GitHub, json!({}));
    forge.client.click("Your review");
    forge.client.click("Approve");
    let sent = json!({"verdict": "approve", "body": "", "comments": [], "expectedHeadSha": SHA});
    let sent = ("submitReview", sent);
    quick(&mut forge, "Submit review", "Confirm approve?", sent);

    let mut forge = opened(Kind::GitHub, json!({}));
    forge.client.click_named("Comment on this pull request");
    forge.client.type_text("Not now");
    quick(&mut forge, "Close with comment", "Confirm close?", close());
}

/// Nor does it answer a dialog that its first click opened under the pointer.
#[test]
fn a_double_click_answers_no_dialog() {
    let mut forge = opened(Kind::GitHub, json!({}));
    forge.client.click("Merge");
    forge.serve();
    let texts = forge.client.texts();
    let button = texts.iter().rfind(|(text, _)| text == "Merge");
    let at = button.expect("the button of the dialog").1.center();
    let asking = forge.app().prs.asking.take();
    forge.client.steps(2);
    forge.client.click_at(at);
    forge.app().prs.asking = asking;
    forge.client.steps(1);
    forge.client.click_at(at);
    assert_eq!(forge.writes(), []);
    assert!(forge.shows("Merge this pull request?"));
    forge.client.pass(0.4);
    forge.client.click_at(at);
    assert_eq!(forge.writes(), [merge("merge")]);
}

/// The first press is taken back by one anywhere else, as by Escape.
#[test]
fn a_press_elsewhere_gives_up_the_first_one() {
    let mut forge = opened(Kind::GitHub, json!({"workflowApprovalsRequired": 2}));
    let button = "Approve workflows to run";
    for leave in ["a press", "Escape"] {
        forge.client.click(button);
        assert!(forge.shows("Confirm approve?") && !forge.shows(button));
        match leave {
            "Escape" => forge.client.press(Key::Escape),
            _ => {
                forge.client.click("Turn the mill 12");
            }
        }
        assert!(forge.shows(button), "{leave}: {:?}", texts(&forge));
        forge.client.pass(0.4);
    }
    assert_eq!(forge.writes(), []);
}

#[test]
fn a_branch_is_deleted_from_a_dialog() {
    let merged = json!({"state": "merged", "headRepositoryNameWithOwner": "bob/engine"});
    let mut forge = opened(Kind::GitHub, merged);
    choose(&mut forge, "Delete branch");
    assert_eq!(forge.writes(), []);
    assert!(forge.shows("Delete branch mill-12?"));
    let words = "This deletes mill-12 from bob/engine. Local branches and worktrees are not \
                 changed.";
    assert!(forge.shows(words), "{:?}", texts(&forge));
    forge.client.click("Delete branch");
    assert_eq!(forge.writes(), [action("delete-branch", json!({}))]);
}

#[test]
fn the_maintainers_and_the_workflows_are_let_in() {
    let mut forge = opened(Kind::GitHub, json!({"workflowApprovalsRequired": 2}));
    choose(&mut forge, "Allow edits from maintainers");
    assert_eq!(
        forge.writes(),
        [("update", json!({"maintainerCanModify": true}))]
    );
    choose(&mut forge, "Allow edits from maintainers");
    assert_eq!(
        forge.writes(),
        [("update", json!({"maintainerCanModify": false}))]
    );
    // It runs a stranger's code with the repository's own rights: it is asked twice, as in T3.
    forge.client.click("Approve workflows to run");
    assert_eq!(forge.writes(), []);
    forge.confirm("Confirm approve?");
    let sent = json!({"expectedHeadSha": SHA});
    assert_eq!(forge.writes(), [action("approve-workflows", sent)]);
    assert!(!forge.shows("Approve workflows to run"));
}

/// What the forge cannot do, or the account may not, does not show; a word that this version does
/// not know does nothing.
#[test]
fn nothing_shows_that_may_not_be_done() {
    let acts = [
        "Merge",
        "Convert to draft",
        "Close pull request",
        "Comment",
        "Your review",
        "Allow edits from maintainers",
        "Edit title",
        "Edit description",
        "Request a review",
        "Change labels",
        "Add a reaction",
    ];
    let shown = |forge: &mut Forge| {
        let mut all = menu(forge);
        all.extend(texts(forge));
        let named = acts.iter().filter(|name| {
            use egui_kittest::kittest::Queryable;
            forge
                .client
                .harness
                .query_all_by_label(name)
                .next()
                .is_some()
        });
        all.extend(named.map(|name| name.to_string()));
        acts.into_iter()
            .filter(|act| all.iter().any(|text| text == act))
            .collect::<Vec<_>>()
    };
    let mut forge = opened(Kind::GitHub, json!({}));
    assert_eq!(shown(&mut forge), acts);
    let none = json!({"actions": [], "comment": false, "resolve": false, "verdicts": [],
        "requestReviewers": false, "labels": false, "updateMethods": [],
        "maintainerEdits": false, "editChangeRequest": false});
    let mut forge = opened(Kind::GitHub, json!({"viewerPermissions": none}));
    // Whoever reads may react: the contract has no permission for it.
    assert_eq!(shown(&mut forge), ["Add a reaction"]);
    let mut forge = opened(Kind::GitHub, json!({"viewerPermissions": null}));
    assert_eq!(shown(&mut forge), [""; 0]);
    let mut forge = opened(Kind::GitHub, json!({"capabilities": {"labels": true}}));
    assert_eq!(shown(&mut forge), ["Change labels"]);
    let later = json!({"actions": ["launch", "close"], "comment": false});
    let changes =
        json!({"viewerPermissions": later, "capabilities": {"actions": ["launch", "close"]}});
    let mut forge = opened(Kind::GitHub, changes);
    assert_eq!(shown(&mut forge), ["Close pull request"]);
    assert!(!forge.mentions("aunch"));

    // A connection that may only read is told so.
    let mut forge = opened(Kind::GitHub, json!({}));
    let session = json!({"authenticated": true, "permissions": ["orchestration:read"]});
    forge.app().prs.set_session(&Ok(session));
    forge.client.steps(2);
    assert_eq!(shown(&mut forge), [""; 0]);
    assert!(forge.mentions("This connection may only read."));
    // Told nothing, it may try: the server refuses by itself.
    forge.app().prs.set_session(&Err("offline".into()));
    forge.client.steps(2);
    assert_eq!(shown(&mut forge), acts);
}

fn enter(pressed: bool, repeat: bool) -> Event {
    Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed,
        repeat,
        modifiers: Modifiers::NONE,
    }
}

/// Presses Enter and holds it, as a keyboard repeats it, then lets it go.
fn hold_enter(forge: &mut Forge) {
    let held = std::iter::repeat_n(enter(true, true), 6);
    let events = [enter(true, false)].into_iter().chain(held);
    for event in events.chain([enter(false, false)]) {
        forge.client.harness.input_mut().events.push(event);
        forge.client.steps(1);
    }
}

/// What is asked twice is not answered by the press that asked for it, however long the key is held.
#[test]
fn a_held_key_is_one_press() {
    let mut forge = opened(Kind::GitHub, json!({}));
    forge.enter_on("Pull request actions");
    forge.client.press(Key::ArrowUp);
    hold_enter(&mut forge);
    assert!(forge.shows("Confirm close?"), "{:?}", texts(&forge));
    assert_eq!(forge.writes(), []);
    forge.client.press(Key::Escape);

    forge.client.click_named("Comment on this pull request");
    forge.client.type_text("Not now");
    forge.reach("Close with comment");
    hold_enter(&mut forge);
    assert!(forge.shows("Confirm close?"), "{:?}", texts(&forge));
    assert_eq!(forge.writes(), []);
    forge.client.press(Key::Enter);
    let sent = [
        ("comment", json!({"body": "Not now"})),
        action("close", json!({})),
    ];
    assert_eq!(forge.writes(), sent);
}

/// Enter opens the dialog, and held it does not answer it; Tab and Space go through it.
#[test]
fn a_merge_is_made_by_the_keyboard_alone() {
    let mut forge = opened(Kind::GitHub, json!({}));
    forge.reach("Merge");
    let events = &mut forge.client.harness.input_mut().events;
    events.extend([enter(true, false), enter(true, true)]);
    forge.client.steps(2);
    forge.serve();
    for _ in 0..5 {
        let events = &mut forge.client.harness.input_mut().events;
        events.push(enter(true, true));
        forge.client.steps(1);
    }
    assert!(forge.shows("Merge this pull request?"));
    assert_eq!(forge.writes(), []);
    forge
        .client
        .harness
        .input_mut()
        .events
        .push(enter(false, false));
    forge.client.steps(2);
    // The way that is chosen has the keyboard.
    assert_eq!(forge.focused(), "Merge");
    forge.enter_on("Squash and merge");
    assert_eq!(forge.writes(), []);
    let tabs = forge.client.tabs(6);
    assert!(
        tabs.iter().all(|name| {
            [
                "Merge",
                "Squash and merge",
                "Rebase and merge",
                "Cancel",
                "Close",
            ]
            .contains(&name.as_str())
        }),
        "the page behind is out of reach: {tabs:?}"
    );
    while forge.focused() != "Close" {
        forge.client.press(Key::Tab);
    }
    // The button comes right before the cross.
    let harness = &mut forge.client.harness;
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    forge.client.steps(2);
    forge.client.press(Key::Enter);
    assert_eq!(forge.writes(), [merge("squash")]);
}

/// The menu goes by the arrows, and the key that opened it chooses nothing.
#[test]
fn the_menu_goes_by_the_keyboard() {
    let mut forge = opened(Kind::GitHub, json!({}));
    forge.enter_on("Pull request actions");
    assert!(forge.shows("Convert to draft"));
    assert_eq!(forge.writes(), []);
    // From the last one up: what ends it is the last.
    forge.client.press(Key::ArrowUp);
    forge.client.press(Key::Enter);
    assert!(forge.shows("Confirm close?"));
    assert_eq!(forge.writes(), []);
    forge.client.press(Key::Enter);
    assert_eq!(forge.writes(), [action("close", json!({}))]);
}

#[test]
fn gitlab_has_its_own_words() {
    let mut forge = opened(Kind::GitLab, json!({}));
    forge.client.click_named("Merge request actions");
    assert!(forge.shows("Close merge request"), "{:?}", texts(&forge));
    assert!(!forge.mentions("ull request"), "{:?}", texts(&forge));
    forge.client.press(Key::Escape);
    forge.client.click("Merge");
    forge.serve();
    assert!(forge.shows("Merge this merge request?"));
    forge.client.click("Merge");
    assert_eq!(forge.writes(), [merge("merge")]);
}

/// What the merge does to the branch can be read in a window too low for all of it, and its buttons
/// are in sight.
#[test]
fn the_dialog_fits_a_low_window() {
    let mut forge = Forge::acting(Kind::Forgejo, Vec2::new(360.0, 420.0));
    forge.open(12);
    forge.client.click("Merge");
    forge.serve();
    let texts = forge.client.texts();
    let place = |wanted: &str| {
        let found = texts.iter().rfind(|(text, _)| text.contains(wanted));
        found.map(|(_, rect)| rect.bottom()).expect("it is drawn")
    };
    assert!(place("Cancel") < 420.0);
    let words = "deletes merged branches by default";
    assert!(place(words) > 420.0 - 100.0, "it is below");
    let scroll = eframe::egui::Event::MouseWheel {
        unit: eframe::egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, -600.0),
        phase: eframe::egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    };
    let middle = eframe::egui::pos2(180.0, 230.0);
    forge.client.harness.event(Event::PointerMoved(middle));
    forge.client.harness.event(scroll);
    forge.client.steps(30);
    let texts = forge.client.texts();
    let (_, words) = texts
        .iter()
        .rfind(|(text, _)| text.contains(words))
        .unwrap();
    let (_, cancel) = texts.iter().rfind(|(text, _)| text == "Cancel").unwrap();
    assert!(words.bottom() < cancel.top(), "{words:?} {cancel:?}");
}

/// The two clicks of a double click as a fast hand, or a slow frame, gives them: in one frame, or
/// the second one's release alone in the next.
#[test]
fn a_double_click_within_a_frame_is_one_press() {
    for split in [4, 3, 2, 1] {
        let mut forge = opened(Kind::GitHub, json!({}));
        forge.client.click_named("Pull request actions");
        let drawn = forge.client.texts();
        let button = drawn.iter().rfind(|(text, _)| text == "Close pull request");
        let at = button.expect("the menu's row").1.center();
        forge.client.harness.event(egui::Event::PointerMoved(at));
        forge.client.harness.run_steps(2);
        for (index, pressed) in [true, false, true, false].into_iter().enumerate() {
            if index == split {
                forge.client.harness.run_steps(1);
            }
            forge.client.harness.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        forge.client.harness.run_steps(3);
        assert_eq!(forge.writes(), [], "cut before event {split}");
        assert!(forge.shows("Confirm close?"), "cut before event {split}");
    }
}
