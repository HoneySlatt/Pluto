//! The choice of a new worktree's repositories, in a draft before a server that answers what the
//! tests say.

use std::time::Duration;

use eframe::egui::{Key, Vec2};
use serde_json::{Value, json};

use super::{BASE_NEEDED, CHOICE_NEEDED, NewWorktrees, STILL_READ};
use crate::model::ModelSelection;
use crate::protocol::UNKNOWN_REQUEST;
use crate::ui::dialog_parts::testing::with;
use crate::ui::project_folders::testing::{
    LAUNCH, LAYOUT, LIST, MAY, folder, found, launches, list_project, open_draft, request,
    requests, tracked,
};
use crate::ui::settings_parts::testing::Client;

const WIDE: Vec2 = Vec2::new(1440.0, 1000.0);

fn repositories(count: usize) -> Vec<Value> {
    let each = (0..count).map(|i| folder(&format!("/w/repo-{i}"), "git"));
    each.collect()
}

/// A draft in worktree mode, whose project has `folders`, which the server has not listed yet.
fn unread(size: Vec2, folders: &[Value], is_repo: bool) -> (Client, String) {
    let mut client = Client::new("", size, Some(MAY));
    let fields = json!({"trackedFolders": tracked(folders)});
    let sent = open_draft(&mut client, fields, is_repo);
    let asked = requests(&sent, LIST);
    let [(key, asked)] = &asked[..] else {
        panic!("{asked:?}")
    };
    assert_eq!(*asked, json!({"projectId": "p"}));
    (client, key.clone())
}

fn draft_in(size: Vec2, folders: &[Value], is_repo: bool) -> Client {
    let (mut client, key) = unread(size, folders, is_repo);
    client.answer(&key, Ok(json!({"folders": folders})));
    client
}

fn draft(folders: &[Value]) -> Client {
    draft_in(WIDE, folders, true)
}

/// Sends "Fix it" with Enter. The server has nothing to have approved.
fn send(client: &mut Client) -> Vec<Value> {
    client.app().composer = "Fix it".into();
    client.steps(2);
    client.sent();
    client.press(Key::Enter);
    let sent = client.sent();
    let Some((key, _)) = requests(&sent, LAYOUT).pop() else {
        return requests(&sent, LAUNCH).into_iter().map(|r| r.1).collect();
    };
    client.answer(&key, Ok(json!({"commands": []})));
    launches(client)
}

/// How the only launch gets its worktree.
#[track_caller]
fn strategy(client: &mut Client) -> Value {
    let sent = send(client);
    assert_eq!(sent.len(), 1, "{:?}", client.texts());
    sent[0]["workspaceStrategy"].clone()
}

/// Opens the list of repositories, and answers that the server still has `folders`.
fn open_menu(client: &mut Client, folders: &[Value]) {
    client.sent();
    let texts = client.texts();
    let control = texts.iter().map(|(text, _)| text.as_str()).find(|text| {
        text.ends_with(" repositories")
            || text.ends_with(" repository") && *text != "Publish repository"
    });
    let control = control.unwrap_or_else(|| panic!("no control: {texts:?}"));
    client.click_named(&format!("Repositories in the new worktree: {control}"));
    let (key, _) = request(client, LIST);
    client.answer(&key, Ok(json!({"folders": folders})));
}

#[test]
fn up_to_eight_are_taken_without_a_choice() {
    for (count, label) in [(1, "1 repository"), (8, "All repositories")] {
        let mut client = draft(&repositories(count));
        assert!(client.shows(label), "{:?}", client.texts());
        // The server takes its own default, which is the same.
        assert_eq!(
            strategy(&mut client),
            json!({"type": "worktree", "baseRef": "main"})
        );
    }
}

#[test]
fn more_than_eight_ask_for_a_choice_before_the_message_goes() {
    let folders = repositories(9);
    let mut client = draft(&folders);
    assert!(client.shows("Choose repositories"), "{:?}", client.texts());
    assert_eq!(send(&mut client), Vec::<Value>::new());
    assert!(client.toasts().iter().any(|t| t == CHOICE_NEEDED));
    assert_eq!(client.app().composer, "Fix it");

    open_menu(&mut client, &folders);
    assert!(client.shows("Choose the repositories this thread works on"));
    client.click("repo-3");
    client.click("repo-1");
    // It stays open for the next one.
    assert!(client.shows("Each gets its own worktree on the thread's branch"));
    client.press(Key::Escape);
    assert!(client.shows("2 repositories"), "{:?}", client.texts());
    assert!(!client.shows("repo-3"));
    // The prompt has the keyboard back.
    client.type_text("!");
    assert_eq!(client.app().composer, "!Fix it");
    assert_eq!(
        strategy(&mut client),
        json!({"type": "worktree", "baseRef": "main",
            "repositories": [{"path": "/w/repo-1"}, {"path": "/w/repo-3"}]})
    );
}

#[test]
fn none_can_be_chosen_and_all_of_them_again() {
    let folders = repositories(3);
    let mut client = draft(&folders);
    open_menu(&mut client, &folders);
    client.click("Select none");
    client.press(Key::Escape);
    assert!(client.shows("No repositories"), "{:?}", client.texts());
    open_menu(&mut client, &folders);
    client.click("Select all");
    client.press(Key::Escape);
    assert!(client.shows("All repositories"));
    open_menu(&mut client, &folders);
    client.click("Select none");
    client.press(Key::Escape);
    let sent = strategy(&mut client);
    assert_eq!(sent["repositories"], json!([]));
}

#[test]
fn a_repository_without_a_commit_or_a_plain_folder_is_not_offered() {
    let folders = [
        folder("/w/api", "git"),
        with(folder("/w/empty", "git"), json!({"hasCommits": false})),
        folder("/w/notes", "plain"),
        folder("/w/gone", "missing"),
        found("/w/shop/lib"),
    ];
    let mut client = draft(&folders);
    open_menu(&mut client, &folders);
    assert!(
        client.shows("api") && client.shows("lib"),
        "{:?}",
        client.texts()
    );
    for left_out in ["empty", "notes", "gone"] {
        assert!(!client.shows(left_out), "{left_out}: {:?}", client.texts());
    }
}

#[test]
fn a_project_of_one_repository_has_no_such_control() {
    let mut client = Client::new("", WIDE, Some(MAY));
    let sent = open_draft(&mut client, json!({}), true);
    assert!(client.shows("New worktree") && !client.mentions("repositories"));
    assert_eq!(requests(&sent, LIST), []);
    assert_eq!(
        strategy(&mut client),
        json!({"type": "worktree", "baseRef": "main"})
    );
    // Nor one that works in its checkout.
    let mut client = draft(&repositories(3));
    client.app().set_draft_mode("local");
    client.steps(2);
    assert!(!client.shows("All repositories"), "{:?}", client.texts());
}

#[test]
fn a_plain_folder_starts_each_repository_where_it_is_told_to() {
    let folders = repositories(2);
    let mut client = draft_in(WIDE, &folders, false);
    assert!(client.shows("New worktree") && client.shows("All repositories"));
    assert!(client.shows("Each repository starts from its own default branch"));
    // `HEAD` is each repository's default branch.
    assert_eq!(
        strategy(&mut client),
        json!({"type": "worktree", "baseRef": "HEAD"})
    );

    let mut client = draft_in(WIDE, &folders, false);
    open_menu(&mut client, &folders);
    assert!(client.shows("Start from this branch where a repository has it"));
    client.click("Each repository's default branch");
    client.type_text("release ");
    client.press(Key::Escape);
    assert!(
        client.shows("Repositories start from release where they have it"),
        "{:?}",
        client.texts()
    );
    assert_eq!(
        strategy(&mut client),
        json!({"type": "worktree", "baseRef": "release"})
    );
}

#[test]
fn a_plain_folder_without_a_repository_has_no_worktree() {
    let mut client = draft_in(WIDE, &[folder("/w/notes", "plain")], false);
    assert!(!client.shows("New worktree"), "{:?}", client.texts());
    assert_ne!(strategy(&mut client)["type"], "worktree");
}

#[test]
fn a_folder_that_nobody_looked_at_yet_is_left_to_the_server() {
    let unknown = |capable: bool| {
        let mut client = draft_in(WIDE, &repositories(2), false);
        let app = client.app();
        app.vcs = None;
        app.state.config["environment"]["capabilities"]["worktreeLaunchWithoutBaseRef"] =
            json!(capable);
        client.steps(2);
        client
    };
    assert_eq!(strategy(&mut unknown(true)), json!({"type": "worktree"}));
    let mut client = unknown(true);
    let project = client.app().state.project("p").cloned();
    let project = project.expect("the project");
    client
        .app()
        .remember(&project, |known| known.branch = "release".into());
    assert_eq!(
        strategy(&mut client),
        json!({"type": "worktree", "plainProjectBaseRef": "release"})
    );
    // An older server needs a branch.
    let mut client = unknown(false);
    assert_eq!(send(&mut client), Vec::<Value>::new());
    assert!(client.toasts().iter().any(|t| t == BASE_NEEDED));
}

#[test]
fn the_last_choice_of_a_project_is_kept_and_a_draft_keeps_its_own() {
    let folders = repositories(3);
    let mut client = draft(&folders);
    open_menu(&mut client, &folders);
    client.click("repo-0");
    client.press(Key::Escape);
    assert!(client.shows("2 repositories"));
    // The next draft starts from it, whichever client drew the last one.
    let saved = client.app().new_worktrees.saved();
    client.app().composer = "First".into();
    client.app().start_draft(Some("p".into()));
    client.app().set_draft_mode("worktree");
    client.steps(3);
    assert!(client.shows("2 repositories"), "{:?}", client.texts());
    let again = NewWorktrees::from_saved(&saved);
    assert_eq!(again.remembered, client.app().new_worktrees.remembered);

    // Another choice there is not the first draft's.
    let first = client.app().draft_rows(Some("p"));
    open_menu(&mut client, &folders);
    client.click("repo-1");
    client.press(Key::Escape);
    assert!(client.shows("1 repository"), "{:?}", client.texts());
    client.app().open_draft_session(&first[0].key);
    client.steps(3);
    assert!(client.shows("2 repositories"), "{:?}", client.texts());
}

#[test]
fn a_saved_choice_that_cannot_be_read_is_none() {
    for saved in [
        Value::Null,
        json!([1]),
        json!({"k": 3}),
        json!({"k": {"repositories": "x"}}),
    ] {
        let read = NewWorktrees::from_saved(&saved);
        assert!(
            read.remembered.values().all(|r| r.repositories.is_none()),
            "{saved}"
        );
    }
}

#[test]
fn a_repository_that_left_the_project_leaves_the_choice() {
    let folders = repositories(3);
    let mut client = draft(&folders);
    open_menu(&mut client, &folders);
    client.click("repo-0");
    client.press(Key::Escape);
    client.sent();
    let after = &folders[2..];
    list_project(&mut client, json!({"trackedFolders": tracked(after)}));
    let (key, _) = request(&mut client, LIST);
    client.answer(&key, Ok(json!({"folders": after})));
    let sent = strategy(&mut client);
    assert_eq!(sent["repositories"], json!([{"path": "/w/repo-2"}]));
}

#[test]
fn a_list_not_read_yet_holds_the_message_only_when_a_choice_may_be_needed() {
    let (mut client, key) = unread(WIDE, &repositories(9), true);
    assert_eq!(send(&mut client), Vec::<Value>::new());
    assert!(client.toasts().iter().any(|t| t == STILL_READ));
    // It cannot be read: the server takes its default.
    client.answer(&key, Err("The disk does not answer."));
    assert_eq!(
        strategy(&mut client),
        json!({"type": "worktree", "baseRef": "main"})
    );

    let (mut client, _) = unread(WIDE, &repositories(8), true);
    strategy(&mut client);
}

#[test]
fn without_the_right_to_read_files_nothing_waits_and_the_server_takes_its_default() {
    let may_not = MAY.iter().filter(|right| **right != "filesystem:read");
    let may_not: Vec<&str> = may_not.copied().collect();
    let mut client = Client::new("", WIDE, Some(&may_not));
    let fields = json!({"trackedFolders": tracked(&repositories(9))});
    let sent = open_draft(&mut client, fields, true);
    assert_eq!(requests(&sent, LIST), []);
    assert_eq!(
        strategy(&mut client),
        json!({"type": "worktree", "baseRef": "main"})
    );
    assert!(!client.toasts().iter().any(|t| t == STILL_READ));
}

#[test]
fn an_older_server_is_not_asked_for_what_it_does_not_know() {
    let (mut client, key) = unread(WIDE, &repositories(2), true);
    client.answer(&key, Err(UNKNOWN_REQUEST));
    assert!(!client.mentions("repositories"), "{:?}", client.texts());
    assert_eq!(client.toasts(), Vec::<String>::new());
    assert_eq!(
        strategy(&mut client),
        json!({"type": "worktree", "baseRef": "main"})
    );
    // It would make no worktree of the repositories in a plain folder.
    let (mut client, key) = unread(WIDE, &repositories(2), false);
    client.answer(&key, Err(UNKNOWN_REQUEST));
    assert!(!client.shows("New worktree"), "{:?}", client.texts());
    assert_ne!(strategy(&mut client)["type"], "worktree");
}

#[test]
fn several_models_each_get_the_repositories_chosen() {
    let folders = repositories(2);
    let mut client = draft(&folders);
    open_menu(&mut client, &folders);
    client.click("repo-0");
    client.press(Key::Escape);
    let model = |model: &str| ModelSelection {
        instance_id: "codex".into(),
        model: model.into(),
        ..Default::default()
    };
    let key = client.app().composer_key(true);
    let models = vec![model("gpt"), model("gpt-mini")];
    client.app().fanout.insert(key, models);
    let sent = send(&mut client);
    assert_eq!(sent.len(), 2, "{:?}", client.texts());
    for launch in sent {
        assert_eq!(
            launch["workspaceStrategy"],
            json!({"type": "worktree", "baseRef": "main",
                "repositories": [{"path": "/w/repo-1"}]})
        );
    }
}

#[test]
fn the_list_is_filtered_and_reached_by_the_keyboard() {
    let mut folders = repositories(12);
    folders.push(folder("/w/Billing/API", "git"));
    let mut client = draft(&folders);
    let control = "Repositories in the new worktree: Choose repositories";
    for _ in 0..60 {
        if client.focused().as_deref() == Some(control) {
            break;
        }
        client.press(Key::Tab);
    }
    assert_eq!(client.focused().as_deref(), Some(control));
    client.press(Key::Enter);
    // The press that opened it chose nothing.
    assert!(client.shows("Choose the repositories this thread works on"));
    assert_eq!(client.focused().as_deref(), Some("Filter repositories"));
    client.type_text("BILLING/a");
    assert!(
        client.shows("API") && !client.shows("repo-1"),
        "{:?}",
        client.texts()
    );
    client.press(Key::Tab);
    assert_eq!(client.focused().as_deref(), Some("API"));
    client.press(Key::Space);
    client.press(Key::Escape);
    assert!(client.shows("1 repository"), "{:?}", client.texts());
    assert_eq!(client.app().composer, "");
    client.type_text("Go");
    assert_eq!(client.app().composer, "Go");
}

#[test]
fn names_alike_or_with_hidden_characters_are_told_apart() {
    let folders = [
        folder("/a/same", "git"),
        folder("/b/same", "git"),
        folder("/w/\u{202E}txt \u{5E9}\u{5DC}", "git"),
    ];
    let mut client = draft(&folders);
    open_menu(&mut client, &folders);
    assert!(client.shows("/a/same") && client.shows("/b/same"));
    let name = "U+202Etxt \u{5E9}\u{5DC}";
    assert!(client.shows(name), "{:?}", client.texts());
    client.click(name);
    client.press(Key::Escape);
    let sent = strategy(&mut client);
    assert_eq!(
        sent["repositories"],
        json!([{"path": "/a/same"}, {"path": "/b/same"}])
    );
}

#[test]
fn the_control_and_its_list_are_whole_at_every_width() {
    for width in [360.0, 720.0, 1440.0] {
        for is_repo in [true, false] {
            let mut folders = repositories(120);
            let long = "/w/a-very-long-folder/that-goes-on/a-repository-with-a-rather-long-name";
            folders.insert(0, folder(long, "git"));
            let size = Vec2::new(width, 800.0);
            let mut client = draft_in(size, &folders, is_repo);
            client.app().sidebar_open = width > 800.0;
            client.steps(20);
            let name = if is_repo { "repository" } else { "plain" };
            client.picture(&format!("new-worktree-{name}"));
            let label = "Repositories in the new worktree: Choose repositories";
            client.sent();
            client.click_named(label);
            client.picture(&format!("new-worktree-{name}-open"));
            let window = client.harness.ctx.content_rect();
            for (text, rect) in client.texts() {
                if ["Select all", "Select none"].contains(&text.as_str()) {
                    assert!(window.contains_rect(rect), "{width}: {text} at {rect:?}");
                }
            }
            assert!(client.shows("Select none"), "{width}: {:?}", client.texts());
        }
    }
}

#[test]
fn a_draft_at_rest_asks_and_draws_nothing() {
    let mut client = draft(&repositories(3));
    client.sent();
    // The text cursor blinks for a while.
    client.pass(600.0);
    let rest = client.rest();
    assert!(rest > Duration::from_secs(1), "{rest:?}");
    assert_eq!(requests(&client.sent(), LIST), []);
}
