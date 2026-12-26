//! Git on the thread's own folder: what was asked of one thread is done there, whichever is in
//! sight when the answer comes.

use eframe::egui::{Key, Modifiers};

use super::*;

const COMMIT: &str = "Commit changes";
const PUSH: &str = "Commit & push";
const MESSAGE: &str = "Empty the cart";

fn on_main(status: Value) -> Value {
    with(
        status,
        json!({"refName": "main", "isDefaultRef": true, "hasUpstream": true}),
    )
}

/// The thread `t` in a worktree of its own, whose repository is as `status` says. Its card is
/// closed.
fn in_own_worktree(status: Value) -> Client {
    in_folder(&Shop::new(&[]).in_worktree(), Value::Null, status)
}

/// The thread `t` of `shop`, whose task folder is `task_folder`, in a repository as `status` says.
fn in_folder(shop: &Shop, task_folder: Value, status: Value) -> Client {
    let mut client = shop.open();
    let (key, _) = request(&mut client, FOLDER);
    client.answer(&key, Ok(json!({"taskFolder": task_folder})));
    card(&mut client, false);
    client.app().vcs = Some((WORKTREE.into(), status));
    client.steps(2);
    client.sent();
    client
}

/// As the keys of the threads do, which work under a dialog.
fn switch(client: &mut Client) {
    client.app().select_thread(Some("other".into()));
    client.steps(2);
    client.sent();
}

/// Opens the menu beside the header's button called `action`.
fn open_menu(client: &mut Client, action: &str) {
    let chevron = client.named(action).rect().right_center() + Vec2::new(13.0, 0.0);
    client.click_at(chevron);
}

fn open_commit(client: &mut Client, action: &str) {
    open_menu(client, action);
    client.click("Commit");
    assert!(client.shows(COMMIT), "{:?}", client.texts());
}

fn write(client: &mut Client) {
    client.click("Leave empty to auto-generate");
    client.type_text(MESSAGE);
    assert!(client.shows(MESSAGE), "{:?}", client.texts());
}

fn two_files() -> Value {
    let two = json!({"files": [{"path": "a.rs"}, {"path": "b.rs"}]});
    with(dirty("topic"), json!({"workingTree": two}))
}

/// Takes `file` out of the commit.
fn leave_out(client: &mut Client, file: &str) {
    client.click("Edit");
    let texts = client.texts();
    let line = texts.iter().rfind(|(text, _)| text == file);
    let (_, line) = line.expect("its line");
    client.click_at(line.left_center() - Vec2::new(16.0, 0.0));
    client.click("Done");
    assert!(client.shows("(1 of 2)"), "{:?}", client.texts());
}

/// The commit `id` of the stream `key` ends well, and offers to push.
fn committed(client: &mut Client, key: &str, id: &str, branch: Value) {
    let result = json!({"branch": branch, "toast": {"title": "Committed abc",
        "cta": {"kind": "run_action", "label": "Push", "action": {"kind": "push"}}}});
    let end = json!({"actionId": id, "kind": "action_finished", "result": result});
    client.answer(key, Ok(end));
}

#[test]
fn a_question_about_the_default_branch_keeps_to_the_folder_it_named() {
    let mut client = in_own_worktree(on_main(dirty("main")));
    client.click(PUSH);
    assert!(client.shows("Commit & push to default ref?"));
    switch(&mut client);
    assert!(client.mentions("Thread t · "), "{:?}", client.texts());
    client.click("Commit & push to main");
    let (_, _, payload) = run(&mut client);
    let asked = json!({"cwd": WORKTREE, "action": "commit_push", "threadId": "t",
        "expectedBranch": "main"});
    assert_eq!(payload, asked);
}

#[test]
fn a_commit_keeps_to_the_folder_it_was_opened_on() {
    let mut client = in_own_worktree(dirty("topic"));
    open_commit(&mut client, "Commit, push & PR");
    client.app().select_thread(Some("other".into()));
    client.steps(2);
    // Its folder is followed for as long as the dialog is open.
    assert_eq!(followed(&mut client), ["+/trees/task remote"]);
    assert!(client.shows("Thread t") && client.shows("src/cart.rs"));
    says(&mut client, WORKTREE, two_files());
    assert!(client.shows("a.rs"), "{:?}", client.texts());
    client.click("Commit");
    let (_, _, payload) = run(&mut client);
    let asked = json!({"cwd": WORKTREE, "action": "commit", "threadId": "t",
        "expectedBranch": "topic"});
    assert_eq!(payload, asked);
    client.steps(2);
    assert_eq!(client.app().thread_repositories.statuses.len(), 0);
}

#[test]
fn the_button_of_a_threads_toast_acts_where_that_thread_works() {
    let mut client = in_own_worktree(on_main(dirty("main")));
    open_commit(&mut client, PUSH);
    client.click("Commit");
    let (key, id, _) = run(&mut client);
    switch(&mut client);
    committed(
        &mut client,
        &key,
        &id,
        json!({"status": "skipped_not_requested"}),
    );
    client.read();
    client.click("Push");
    // Nothing follows that folder any more: its branch is the one that the commit was made on.
    assert_eq!(runs(&mut client), []);
    assert!(client.shows("Push to default ref?"), "{:?}", client.texts());
    client.click("Push to main");
    let (_, _, payload) = run(&mut client);
    let asked = json!({"cwd": WORKTREE, "action": "push", "threadId": "t",
        "expectedBranch": "main"});
    assert_eq!(payload, asked);
}

#[test]
fn a_new_branch_is_given_to_the_thread_whose_folder_it_is_in() {
    let mut client = in_own_worktree(on_main(dirty("main")));
    client.click(PUSH);
    client.click("Check out feature branch & continue");
    let (key, id, _) = run(&mut client);
    switch(&mut client);
    client.commands();
    let branch = json!({"status": "created", "name": "next"});
    committed(&mut client, &key, &id, branch.clone());
    let commands = client.commands();
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert_eq!(
        (&commands[0]["threadId"], &commands[0]["branch"]),
        (&json!("t"), &json!("next"))
    );
    // It is not the default one: pushing it asks nothing.
    client.read();
    client.click("Push");
    let (_, _, payload) = run(&mut client);
    let asked = json!({"cwd": WORKTREE, "action": "push", "threadId": "t",
        "expectedBranch": "next"});
    assert_eq!(payload, asked);
}

#[test]
fn a_thread_that_works_elsewhere_since_is_left_alone() {
    let moved = Shop {
        worktree: Some("/trees/moved"),
        ..Shop::new(&[])
    };
    // The question, then the commit.
    for commits in [false, true] {
        let mut client = in_own_worktree(on_main(dirty("main")));
        if commits {
            open_commit(&mut client, PUSH);
            write(&mut client);
        } else {
            client.click(PUSH);
        }
        client.commands();
        moved.list(&mut client);
        assert!(
            client.mentions("This thread works in another folder now."),
            "{:?}",
            client.texts()
        );
        client.click(if commits {
            "Commit"
        } else {
            "Commit & push to main"
        });
        assert_eq!(runs(&mut client), []);
        assert!(!commits || client.shows(MESSAGE));
    }
    // A toast's button, which was pressed too late.
    let mut client = in_own_worktree(dirty("topic"));
    open_commit(&mut client, "Commit, push & PR");
    client.click("Commit");
    let (key, id, _) = run(&mut client);
    moved.list(&mut client);
    client.commands();
    let branch = json!({"status": "created", "name": "next"});
    committed(&mut client, &key, &id, branch);
    assert_eq!(client.commands(), Vec::<Value>::new());
    client.read();
    client.click("Push");
    assert_eq!(runs(&mut client), []);
    assert!(client.mentions("This thread works in another folder now."));
}

#[test]
fn a_menu_goes_with_the_thread_it_was_opened_on() {
    let mut client = in_own_worktree(dirty("topic"));
    open_menu(&mut client, "Commit, push & PR");
    assert!(client.shows("Create PR"));
    switch(&mut client);
    client.app().vcs = Some((ROOT.into(), dirty("main")));
    client.steps(2);
    assert!(!client.shows("Create PR"), "{:?}", client.texts());
    // Nor does it come back with its thread.
    client.app().select_thread(Some("t".into()));
    client.app().vcs = Some((WORKTREE.into(), dirty("topic")));
    client.steps(2);
    assert!(client.has_named("Commit, push & PR"));
    assert!(!client.shows("Create PR"), "{:?}", client.texts());
}

#[test]
fn a_repository_is_published_from_the_folder_the_dialog_named() {
    let local = with(clean("topic"), json!({"hasPrimaryRemote": false}));
    let mut client = in_own_worktree(local);
    client.click("Publish repository");
    assert!(client.shows("Publish repository"));
    switch(&mut client);
    assert!(client.shows("Publish Thread t"), "{:?}", client.texts());
    client.press(Key::Escape);
}

#[test]
fn a_commit_offline_waits_with_its_words_and_its_files() {
    let mut client = in_own_worktree(two_files());
    open_commit(&mut client, "Commit, push & PR");
    write(&mut client);
    leave_out(&mut client, "b.rs");
    client.lose_connection();
    assert!(
        client.shows("Not connected to the server."),
        "{:?}",
        client.texts()
    );
    for button in ["Commit", "Commit on new branch"] {
        client.click(button);
        assert_eq!(runs(&mut client), []);
        assert!(client.shows(COMMIT) && client.shows(MESSAGE), "{button}");
    }
    client.reconnect();
    client.click("Commit");
    let (_, _, payload) = run(&mut client);
    assert_eq!(payload["commitMessage"], MESSAGE);
    assert_eq!(payload["filePaths"], json!(["a.rs"]));
}

#[test]
fn a_commit_that_waits_for_the_server_is_whole_in_the_least_window() {
    // The first is the least window.
    for size in [(720.0, 480.0), (1440.0, 900.0)] {
        let mut client = in_own_worktree(two_files());
        open_commit(&mut client, "Commit, push & PR");
        write(&mut client);
        switch(&mut client);
        client.lose_connection();
        client.harness.set_size(size.into());
        client.picture("thread-commit-offline");
        let window = client.harness.ctx.content_rect();
        let texts = client.texts();
        for told in [
            COMMIT,
            "Thread t",
            "a.rs",
            MESSAGE,
            "Not connected to the server.",
            "Cancel",
            "Commit on new branch",
            "Commit",
        ] {
            let found = texts.iter().rfind(|(text, _)| text == told);
            let whole = found.is_some_and(|(_, rect)| window.contains_rect(*rect));
            assert!(whole, "{size:?}: {told}: {texts:?}");
        }
    }
}

#[test]
fn a_commit_that_fails_leaves_its_words_and_its_files_to_the_next_one() {
    for lost in [false, true] {
        let mut client = in_own_worktree(two_files());
        open_commit(&mut client, "Commit, push & PR");
        write(&mut client);
        leave_out(&mut client, "b.rs");
        client.click("Commit");
        let (key, id, _) = run(&mut client);
        if lost {
            client.lose_connection();
            client.reconnect();
        } else {
            let end = json!({"actionId": id, "kind": "action_failed", "message": "A hook failed."});
            client.answer(&key, Ok(end));
        }
        assert!(!client.shows(COMMIT), "nothing opens by itself");
        open_commit(&mut client, "Commit, push & PR");
        assert!(client.shows(MESSAGE), "{:?}", client.texts());
        assert!(client.shows("(1 of 2)"), "{:?}", client.texts());
        // Given up by hand, they are gone.
        client.click("Cancel");
        open_commit(&mut client, "Commit, push & PR");
        assert!(!client.shows(MESSAGE) && !client.shows("(1 of 2)"));
    }
}

#[test]
fn the_repository_around_a_plain_task_folder_is_not_the_threads_to_change() {
    /// Whether the thread's header, card or composer names the branch: the list of the threads does.
    fn told(client: &Client) -> bool {
        let texts = client.texts();
        let mut beside = texts.iter().filter(|(_, rect)| rect.left() > 256.0);
        beside.any(|(text, _)| text == "someone-elses")
    }
    /// The menu that the keys of the branches open.
    fn by_its_keys(client: &mut Client) -> Option<String> {
        client.app().state.config["keybindings"] = json!([{"command": "composer.branch",
            "shortcut": {"key": "g", "modKey": true, "shiftKey": true}}]);
        let keys = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT;
        client.harness.key_press_modifiers(keys, Key::G);
        client.steps(2);
        client.app().open_menu.take()
    }
    let api = "/w/shop/api";
    let around = with(dirty("someone-elses"), json!({"hasUpstream": true}));
    let mut shop = Shop::new(&[folder(api, "git")]).in_worktree();
    shop.branch = Some("someone-elses");
    let mut client = in_folder(&shop, task_folder(&[worktree(api)]), around.clone());
    for name in ["Commit, push & PR", "Commit", "Initialize Git"] {
        assert!(!client.has_named(name), "{name}: {:?}", client.texts());
    }
    // Nor is its branch to change, in the composer, by its keys, or in the card.
    assert_eq!(by_its_keys(&mut client), None);
    card(&mut client, true);
    assert!(client.shows("Repositories"), "{:?}", client.texts());
    assert!(!told(&client), "{:?}", client.texts());

    // The same folder, once it is the project's own worktree.
    let own = with(
        task_folder(&[worktree(api)]),
        json!({"projectIsWorktree": true}),
    );
    let mut client = in_folder(&shop, own, around);
    assert!(client.has_named("Commit, push & PR"));
    let menu = by_its_keys(&mut client);
    assert_eq!(menu.as_deref(), Some(crate::ui::branch_picker::MENU));
    card(&mut client, true);
    assert!(told(&client), "{:?}", client.texts());
}

#[test]
fn a_worktree_is_not_acted_on_before_the_server_said_whose_it_is() {
    let shop = Shop::new(&[]).in_worktree();
    let mut client = shop.open();
    card(&mut client, false);
    client.app().vcs = Some((WORKTREE.into(), dirty("topic")));
    client.steps(2);
    client.click("Commit");
    assert_eq!(runs(&mut client), []);
    assert!(client.shows("Git status is unavailable."));

    // An answer that will not come leaves it as T3 does.
    let mut client = shop.open();
    let (key, _) = request(&mut client, FOLDER);
    client.answer(&key, Err("The disk is gone."));
    card(&mut client, false);
    client.app().vcs = Some((WORKTREE.into(), dirty("topic")));
    client.steps(2);
    assert!(client.has_named("Commit, push & PR"));
}

#[test]
fn a_task_folder_is_not_asked_to_become_a_repository() {
    let shop = Shop::new(&[]).in_worktree();
    let plain = json!({"isRepo": false});
    let client = in_folder(&shop, task_folder(&[]), plain.clone());
    assert!(!client.has_named("Initialize Git"), "{:?}", client.texts());
    let client = in_folder(&shop, Value::Null, plain);
    assert!(client.has_named("Initialize Git"), "{:?}", client.texts());
}
