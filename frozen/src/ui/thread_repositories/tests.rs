//! The repositories in a thread's details, before a server that answers what the tests say.

mod own_folder;

use std::time::Duration;

use eframe::egui::{Key, Vec2};
use serde_json::{Value, json};

use super::GIT_WRITE;
use crate::protocol::UNKNOWN_REQUEST;
use crate::ui::dialog_parts::testing::with;
use crate::ui::project_folders::testing::{LIST, MAY, ROOT, folder, request, requests, tracked};
use crate::ui::settings_parts::testing::{Client, Sent};
use crate::ui::thread_details::MENU;

const WIDE: Vec2 = Vec2::new(1440.0, 1000.0);
const AT: &str = "2026-12-24T10:00:00.000Z";
const STATUS: &str = "subscribeVcsStatus";
const FOLDER: &str = "workspace.taskFolder";
const ADD: &str = "workspace.addTaskFolderRepository";
const RUN: &str = "git.runStackedAction";
const WORKTREE: &str = "/trees/task";
const OTHER: &str = "Other repositories...";

/// What the server says of a clean repository on `branch`.
fn clean(branch: &str) -> Value {
    json!({"isRepo": true, "hasPrimaryRemote": true, "isDefaultRef": false, "refName": branch,
        "hasWorkingTreeChanges": false,
        "workingTree": {"files": [], "insertions": 0, "deletions": 0}})
}

/// The same, with a file changed.
fn dirty(branch: &str) -> Value {
    let files = json!([{"path": "src/cart.rs", "insertions": 12, "deletions": 3}]);
    let tree = json!({"files": files, "insertions": 12, "deletions": 3});
    with(
        clean(branch),
        json!({"hasWorkingTreeChanges": true, "workingTree": tree}),
    )
}

/// A thread's project and its details, as the server has them.
struct Shop {
    size: Vec2,
    may: Vec<&'static str>,
    project: Value,
    /// Those that the thread changed: where the project has each, and where the thread does.
    changed: Vec<(String, String)>,
    worktree: Option<&'static str>,
    /// The one that the thread last ran on.
    branch: Option<&'static str>,
    is_repo: bool,
}

impl Shop {
    fn new(folders: &[Value]) -> Self {
        Self {
            size: WIDE,
            may: MAY.iter().copied().chain([GIT_WRITE]).collect(),
            project: json!({"trackedFolders": tracked(folders)}),
            changed: Vec::new(),
            worktree: None,
            branch: None,
            is_repo: false,
        }
    }

    fn changed(mut self, paths: &[&str]) -> Self {
        let each = paths.iter().map(|path| ((*path).into(), (*path).into()));
        self.changed = each.collect();
        self
    }

    fn in_worktree(self) -> Self {
        Self {
            worktree: Some(WORKTREE),
            ..self
        }
    }

    fn list(&self, client: &mut Client) {
        let project = json!({"id": "p", "title": "Shop", "workspaceRoot": ROOT});
        let row = |id: &str, worktree: Option<&str>| {
            json!({"id": id, "projectId": "p", "title": format!("Thread {id}"), "createdAt": AT,
                "updatedAt": AT, "modelSelection": {"instanceId": "codex", "model": "gpt"},
                "worktreePath": worktree, "branch": worktree.and(self.branch)})
        };
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [with(project, self.project.clone())],
            "threads": [row("t", self.worktree), row("other", None)]}});
        client.app().state.shell(&shell).expect("the list loads");
        client.steps(2);
    }

    fn detail(&self, id: &str) -> Value {
        let scope = |(index, (path, cwd)): (usize, &(String, String))| {
            json!({"id": format!("scope-{index}"), "cwd": cwd, "repositoryPath": path,
                "label": path.rsplit('/').next()})
        };
        // The first one is the last changed.
        let checkpoint = |(index, _): (usize, &(String, String))| {
            json!({"id": format!("point-{index}"), "scopeId": format!("scope-{index}"),
                "runId": "run-1", "ordinalWithinScope": self.changed.len() - index,
                "status": "ready", "files": []})
        };
        let changed = || self.changed.iter().enumerate();
        json!({"kind": "snapshot", "snapshotSequence": 1, "projection": {
            "thread": {"id": id}, "turnItems": [], "visibleTurnItems": [],
            "runtimeRequests": [],
            "checkpointScopes": changed().map(scope).collect::<Vec<_>>(),
            "checkpoints": changed().map(checkpoint).collect::<Vec<_>>()}})
    }

    /// The thread `t`, its details open, before any answer.
    fn open(&self) -> Client {
        let mut client = Client::new("", self.size, Some(&self.may));
        self.list(&mut client);
        client.app().select_thread(Some("t".into()));
        let detail = self.detail("t");
        client.app().state.thread("t", &detail).expect("it loads");
        let cwd = self.worktree.unwrap_or(ROOT);
        let status = json!({"isRepo": self.is_repo});
        client.app().vcs = Some((cwd.into(), status));
        client.steps(3);
        client.sent();
        card(&mut client, true);
        client
    }

    /// The same, once the server told its task folder.
    fn open_with(&self, repositories: &[Value]) -> Client {
        let mut client = self.open();
        let (key, asked) = request(&mut client, FOLDER);
        assert_eq!(asked, json!({"worktreePath": WORKTREE}));
        client.answer(&key, Ok(json!({"taskFolder": task_folder(repositories)})));
        client
    }
}

fn card(client: &mut Client, open: bool) {
    client.app().open_menu = open.then(|| MENU.to_owned());
    client.steps(2);
}

fn task_folder(repositories: &[Value]) -> Value {
    json!({"root": WORKTREE, "projectRoot": ROOT, "projectIsWorktree": false,
        "repositories": repositories})
}

/// The worktree of the repository at `path`, as a task folder has it.
fn worktree(path: &str) -> Value {
    let name = path.rsplit('/').next().expect("a name");
    json!({"repositoryPath": path, "name": name, "worktreePath": format!("{WORKTREE}/{name}")})
}

/// What began (`+`) and ended (`-`) to be followed since the last look, `remote` for those whose
/// remote is read.
fn followed(client: &mut Client) -> Vec<String> {
    let sent = client.sent().into_iter().filter_map(|sent| match sent {
        Sent::Stream(STATUS, _, payload) => {
            let cwd = payload["cwd"].as_str().expect("a folder").to_owned();
            let local = json!({"cwd": cwd, "includeRemote": false, "omitWorkingTreeFiles": true});
            if payload == local {
                return Some(format!("+{cwd}"));
            }
            assert_eq!(payload, json!({"cwd": cwd}));
            Some(format!("+{cwd} remote"))
        }
        Sent::Stop(key) => {
            let (reads, cwd) = key.strip_prefix(super::STATUS)?.split_once(':')?;
            let remote = if reads == "remote" { " remote" } else { "" };
            Some(format!("-{cwd}{remote}"))
        }
        _ => None,
    });
    let mut sent: Vec<String> = sent.collect();
    sent.sort();
    sent
}

/// The server says how the folder `cwd` is, to whoever follows it.
fn says(client: &mut Client, cwd: &str, status: Value) {
    let event = json!({"_tag": "snapshot", "local": status, "remote": null});
    for remote in [false, true] {
        client.answer(&super::stream_key(cwd, remote), Ok(event.clone()));
    }
}

/// The streams of Git actions started since the last look: key and payload.
fn runs(client: &mut Client) -> Vec<(String, Value)> {
    let sent = client.sent().into_iter().filter_map(|sent| match sent {
        Sent::Stream(RUN, key, payload) => Some((key, payload)),
        _ => None,
    });
    sent.collect()
}

/// The only one, without its id, which is given apart.
#[track_caller]
fn run(client: &mut Client) -> (String, String, Value) {
    let mut runs = runs(client);
    assert_eq!(runs.len(), 1, "{runs:?}, {:?}", client.texts());
    let (key, mut payload) = runs.remove(0);
    let id = payload["actionId"].as_str().expect("an id").to_owned();
    payload.as_object_mut().expect("fields").remove("actionId");
    (key, id, payload)
}

/// Clicks the line of the repository called `name`, whatever its state.
fn click_repository(client: &mut Client, name: &str) {
    client.click(name);
}

fn rows(client: &Client) -> Vec<String> {
    use egui_kittest::kittest::{NodeT, Queryable};
    let rows = client.harness.query_all_by(|node| {
        let label = node.label().unwrap_or_default();
        label.starts_with("Repository ")
    });
    let labels = rows.filter_map(|row| row.accesskit_node().label());
    labels.collect()
}

#[test]
fn the_lines_in_sight_are_followed_and_the_opened_one_alone_reads_its_remote() {
    let paths: Vec<String> = (1..=5).map(|i| format!("{ROOT}/r{i}")).collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let shop = Shop::new(&[folder("/w/shop/r1", "git")]).changed(&paths);
    let mut client = shop.open();
    let four = ["+/w/shop/r1", "+/w/shop/r2", "+/w/shop/r3", "+/w/shop/r4"];
    assert_eq!(followed(&mut client), four);
    assert_eq!(rows(&client).len(), 4, "the fifth is folded away");
    client.steps(5);
    assert_eq!(followed(&mut client), [""; 0]);

    client.click("Show 1 more");
    assert_eq!(followed(&mut client), ["+/w/shop/r5"]);
    client.click("Show fewer");
    assert_eq!(followed(&mut client), ["-/w/shop/r5"]);

    says(&mut client, paths[0], clean("topic"));
    click_repository(&mut client, "r1");
    let opened = ["+/w/shop/r1 remote", "-/w/shop/r1"];
    assert_eq!(followed(&mut client), opened);
    assert!(client.shows("topic"), "what was known stays meanwhile");
    // Another one takes its place.
    click_repository(&mut client, "r2");
    let next = [
        "+/w/shop/r1",
        "+/w/shop/r2 remote",
        "-/w/shop/r1 remote",
        "-/w/shop/r2",
    ];
    assert_eq!(followed(&mut client), next);

    card(&mut client, false);
    let ended = [
        "-/w/shop/r1",
        "-/w/shop/r2 remote",
        "-/w/shop/r3",
        "-/w/shop/r4",
    ];
    assert_eq!(followed(&mut client), ended);
    // It opens again as it was at first.
    card(&mut client, true);
    assert_eq!(followed(&mut client), four);
}

#[test]
fn a_repository_changed_while_the_card_is_open_joins_it() {
    let (api, web) = ("/w/shop/api", "/w/shop/web");
    let mut client = Shop::new(&[]).changed(&[api]).open();
    assert_eq!(rows(&client).len(), 1);
    let detail = Shop::new(&[]).changed(&[web, api]).detail("t");
    client.app().state.thread("t", &detail).expect("it loads");
    client.steps(2);
    assert_eq!(rows(&client).len(), 2, "{:?}", client.texts());
}

#[test]
fn what_a_stopped_stream_still_says_is_left_aside() {
    let path = "/w/shop/api";
    let mut client = Shop::new(&[]).changed(&[path]).open();
    let say = |client: &mut Client, remote: bool, branch: &str| {
        let event = json!({"_tag": "snapshot", "local": clean(branch), "remote": null});
        client.answer(&super::stream_key(path, remote), Ok(event));
    };
    say(&mut client, false, "topic");
    // Opened, the line has its remote read by another stream.
    click_repository(&mut client, "api");
    say(&mut client, true, "newer");
    assert!(client.shows("newer"), "{:?}", client.texts());
    say(&mut client, false, "older");
    assert!(client.shows("newer") && !client.shows("older"));
    client.answer(&super::stream_key(path, false), Err("It ended."));
    assert!(client.shows("newer") && !client.mentions("It ended."));
}

#[test]
fn a_line_says_the_branch_the_changes_and_the_pull_request() {
    let paths = ["/w/shop/api", "/w/shop/web", "/w/shop/docs", "/w/shop/lib"];
    let shop = Shop::new(&[folder(paths[0], "git")]).changed(&paths);
    let mut client = shop.open();
    assert_eq!(rows(&client)[0], "Repository api", "nothing is known yet");
    says(&mut client, paths[0], dirty("feature/cart"));
    let request = json!({"number": 42, "title": "Cart", "url": "u", "state": "open"});
    let remote = json!({"_tag": "remoteUpdated", "remote": {"pr": request}});
    client.answer(&super::stream_key(paths[0], false), Ok(remote));
    says(
        &mut client,
        paths[1],
        with(clean("x"), json!({"refName": null})),
    );
    says(&mut client, paths[2], json!({"isRepo": false}));
    client.answer(
        &super::stream_key(paths[3], false),
        Err("The disk is gone."),
    );
    assert_eq!(
        rows(&client),
        [
            "Repository api, feature/cart, #42, +12, -3",
            "Repository web, Detached HEAD",
            "Repository docs, Not a Git repository",
            "Repository lib, The disk is gone.",
        ]
    );
    for text in ["#42", "+12", "-3", "Detached HEAD", "Not a Git repository"] {
        assert!(client.shows(text), "{text}: {:?}", client.texts());
    }
    // One that is no repository has no Git action.
    click_repository(&mut client, "docs");
    assert!(!client.has_named("Git action options for docs"));
}

#[test]
fn a_folder_without_a_repository_is_made_one_from_its_line() {
    let path = "/w/shop/notes";
    let init = |client: &mut Client| requests(&client.sent(), "vcs.init");
    // The header's own folder is a repository: it does not offer the same.
    let mut shop = Shop::new(&[]).changed(&[path]);
    shop.is_repo = true;
    let mut client = shop.open();
    says(&mut client, path, json!({"isRepo": false}));
    assert!(!client.shows("Initialize Git"));
    click_repository(&mut client, "notes");
    client.sent();
    client.click("Initialize Git");
    let asked = init(&mut client);
    assert_eq!(asked.len(), 1, "{:?}", client.texts());
    assert_eq!(asked[0].1, json!({"cwd": path}));
    client.click("Initializing...");
    assert_eq!(init(&mut client), []);
    client.answer(&asked[0].0, Err("The disk is full."));
    assert!(client.toasts()[0].contains("The disk is full."));
    client.click("Initialize Git");
    assert_eq!(init(&mut client).len(), 1);
    // Cut off, it can be asked again: the server says meanwhile what came of it.
    client.lose_connection();
    client.reconnect();
    client.click("Initialize Git");
    assert_eq!(init(&mut client).len(), 1);
    says(&mut client, path, clean("main"));
    assert!(!client.shows("Initializing...") && client.shows("main"));

    shop.may.retain(|right| *right != GIT_WRITE);
    let mut client = shop.open();
    says(&mut client, path, json!({"isRepo": false}));
    click_repository(&mut client, "notes");
    client.click("Initialize Git");
    assert_eq!(init(&mut client), []);
}

#[test]
fn two_of_one_name_are_told_apart_and_nothing_hides_in_a_name() {
    let odd = "/w/other/a b\u{202E}c\u{7}";
    let paths = ["/w/shop/api", "/w/far/api", odd];
    let mut client = Shop::new(&[]).changed(&paths).open();
    says(&mut client, odd, clean("to\u{200B}pic"));
    assert_eq!(
        rows(&client),
        [
            "Repository api",
            "Repository /w/far/api",
            "Repository a bU+202EcU+0007, toU+200Bpic",
        ]
    );
}

#[test]
fn an_action_runs_in_the_folder_of_the_opened_repository() {
    let paths = ["/w/shop/api", "/w/shop/web"];
    let mut client = Shop::new(&[folder(paths[0], "git")]).changed(&paths).open();
    says(&mut client, paths[0], dirty("topic"));
    click_repository(&mut client, "api");
    client.sent();
    client.click("Commit, push & PR");
    let (key, id, payload) = run(&mut client);
    assert_eq!(
        payload,
        json!({"cwd": paths[0], "action": "commit_push_pr", "threadId": "t"})
    );
    client.commands();
    let result = json!({"branch": {"status": "created", "name": "next"},
        "toast": {"title": "Committed abc", "description": "Cart", "cta": {"kind": "run_action",
            "label": "Push", "action": {"kind": "push"}}}});
    let end = json!({"actionId": id, "kind": "action_finished", "result": result});
    client.answer(&key, Ok(end));
    assert!(client.toasts().contains(&"Committed abc".to_owned()));
    assert!(client.shows("api · Cart"), "{:?}", client.texts());
    // Its branch is not the thread's, and its next action is in the card, which knows its state.
    assert_eq!(client.commands(), Vec::<Value>::new());
    assert!(!client.shows("Push"), "{:?}", client.texts());

    // One at a time, which the line says.
    client.click("Commit, push & PR");
    run(&mut client);
    client.click("Commit");
    assert_eq!(runs(&mut client), []);
    assert!(client.mentions("api · Git action in progress."));
}

#[test]
fn the_threads_own_folder_still_gives_the_thread_its_new_branch() {
    let mut client = Shop::new(&[]).open();
    client.app().vcs = Some((ROOT.into(), dirty("topic")));
    client.steps(2);
    client.click("Commit, push & PR");
    let (key, id, payload) = run(&mut client);
    assert_eq!(payload["cwd"], ROOT);
    let result = json!({"branch": {"status": "created", "name": "next"},
        "toast": {"title": "Committed", "cta": {"kind": "none"}}});
    let end = json!({"actionId": id, "kind": "action_finished", "result": result});
    client.answer(&key, Ok(end));
    let commands = client.commands();
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert_eq!(commands[0]["type"], "thread.metadata.update");
    assert_eq!(commands[0]["branch"], "next");
}

#[test]
fn what_a_lost_connection_interrupts_is_told_and_never_done_twice() {
    let path = "/w/shop/api";
    for pulls in [false, true] {
        let mut client = Shop::new(&[]).changed(&[path]).open();
        let status = if pulls {
            with(
                clean("topic"),
                json!({"hasUpstream": true, "behindCount": 2}),
            )
        } else {
            dirty("topic")
        };
        says(&mut client, path, status);
        click_repository(&mut client, "api");
        client.sent();
        client.click(if pulls { "Pull" } else { "Commit, push & PR" });
        if pulls {
            let (_, payload) = request(&mut client, "vcs.pull");
            assert_eq!(payload, json!({"cwd": path}));
        } else {
            run(&mut client);
        }
        client.lose_connection();
        assert!(client.mentions("api · The connection dropped."));
        client.click(if pulls { "Pull" } else { "Commit, push & PR" });
        // Not "Running" until the server is back.
        let refused = client.toasts().last().cloned();
        let failed = if pulls {
            "Pull failed"
        } else {
            "Action failed"
        };
        assert_eq!(refused.as_deref(), Some(failed), "{:?}", client.toasts());
        assert!(
            client.mentions("api · Not connected"),
            "{:?}",
            client.texts()
        );
        client.reconnect();
        client.app().reconnected();
        client.steps(2);
        let sent = client.sent();
        let again = |sent: &Sent| match sent {
            Sent::Stream(method, ..) => *method == RUN,
            Sent::Request(method, ..) => *method == "vcs.pull",
            _ => false,
        };
        assert!(!sent.iter().any(again), "{sent:?}");
        // What is on screen is followed again, once.
        let status = |sent: &&Sent| matches!(sent, Sent::Stream(STATUS, ..));
        assert_eq!(sent.iter().filter(status).count(), 1, "{sent:?}");
    }
}

#[test]
fn a_commit_lists_the_files_of_its_repository_and_leaves_the_card_open() {
    let path = "/w/shop/api";
    let mut client = Shop::new(&[]).changed(&[path]).open();
    says(&mut client, path, dirty("topic"));
    click_repository(&mut client, "api");
    client.click_named("Git action options for api");
    assert!(client.shows("Create PR"), "{:?}", client.texts());
    client.sent();
    client.click("Commit");
    assert!(client.shows("Commit changes") && client.shows("Folder"));
    assert!(client.shows("src/cart.rs"), "{:?}", client.texts());
    client.picture("thread-repository-commit");
    // Escape is for the dialog.
    client.press(Key::Escape);
    assert!(!client.shows("Commit changes"));
    assert!(client.shows(OTHER) || client.shows("Repositories"));

    client.click_named("Git action options for api");
    client.click("Commit");
    // Without the card, the dialog still follows what it is about to commit.
    client.sent();
    card(&mut client, false);
    assert_eq!(followed(&mut client), [""; 0]);
    says(
        &mut client,
        path,
        with(dirty("topic"), json!({"refName": "moved"})),
    );
    // It commits on the branch it named, and on no other.
    assert!(client.shows("topic"), "{:?}", client.texts());
    assert!(client.mentions("This folder was on topic, and is on moved now."));
    client.click("Commit");
    assert_eq!(runs(&mut client), []);
    says(&mut client, path, dirty("topic"));
    client.click("Commit");
    let (_, _, payload) = run(&mut client);
    let asked = json!({"cwd": path, "action": "commit", "threadId": "t",
        "expectedBranch": "topic"});
    assert_eq!(payload, asked);
    client.steps(2);
    assert_eq!(client.app().thread_repositories.statuses.len(), 0);
}

#[test]
fn a_dialog_of_another_thread_keeps_to_its_own() {
    let path = "/w/shop/api";
    let shop = Shop::new(&[]).changed(&[path]);
    let mut client = shop.open();
    says(&mut client, path, dirty("topic"));
    click_repository(&mut client, "api");
    client.click_named("Git action options for api");
    client.click("Commit");
    client.app().select_thread(Some("other".into()));
    client.steps(2);
    client.sent();
    client.click("Commit");
    let (_, _, payload) = run(&mut client);
    assert_eq!(
        (&payload["cwd"], &payload["threadId"]),
        (&json!(path), &json!("t"))
    );
}

#[test]
fn the_default_branch_of_a_repository_asks_first() {
    let path = "/w/shop/api";
    let mut client = Shop::new(&[]).changed(&[path]).open();
    says(
        &mut client,
        path,
        with(dirty("main"), json!({"isDefaultRef": true})),
    );
    click_repository(&mut client, "api");
    client.sent();
    client.click("Commit & push");
    assert_eq!(runs(&mut client), []);
    assert!(client.shows("Commit & push to default ref?"));
    assert!(client.mentions("api · This action will commit and push changes"));
    client.click("Commit & push to main");
    let (_, _, payload) = run(&mut client);
    let asked = json!({"cwd": path, "action": "commit_push", "threadId": "t",
        "expectedBranch": "main"});
    assert_eq!(payload, asked);
}

#[test]
fn a_repository_without_a_remote_is_published_from_its_own_folder() {
    let path = "/w/shop/api";
    let mut client = Shop::new(&[]).changed(&[path]).open();
    says(
        &mut client,
        path,
        with(clean("topic"), json!({"hasPrimaryRemote": false})),
    );
    click_repository(&mut client, "api");
    client.click("Publish repository");
    assert!(client.shows("Publish api"), "{:?}", client.texts());
    client.press(Key::Escape);
    assert!(client.shows("Repositories"), "the card stays");

    client.click("Publish repository");
    let (_, payload) = publish(&mut client);
    let asked = json!({"cwd": path, "provider": "github", "repository": "me/cart",
        "visibility": "private", "remoteName": "origin", "protocol": "ssh"});
    assert_eq!(payload, asked);
}

/// The line `api`, published from its dialog, before any answer: the request's key.
fn publishing() -> (Client, String) {
    let path = "/w/shop/api";
    let mut client = Shop::new(&[]).changed(&[path]).open();
    let local = with(clean("topic"), json!({"hasPrimaryRemote": false}));
    says(&mut client, path, local);
    click_repository(&mut client, "api");
    client.click("Publish repository");
    let (key, _) = publish(&mut client);
    (client, key)
}

#[test]
fn a_publication_cut_off_says_that_nobody_knows_and_closes() {
    let unknown = "It is not known whether it was published";
    let (mut client, key) = publishing();
    client.press(Key::Escape);
    assert!(client.shows("Publish api"), "it is on its way");
    client.lose_connection();
    client.reconnect();
    assert!(client.mentions(unknown), "{:?}", client.texts());
    // The answer of another connection says nothing of this one.
    client.answer(&key, Err("Refused."));
    assert!(client.mentions(unknown) && !client.mentions("Refused."));
    client.press(Key::Escape);
    assert!(!client.shows("Publish api"), "{:?}", client.texts());

    let (mut client, key) = publishing();
    client.answer(&key, Err(crate::protocol::NO_RECEIPT));
    assert!(client.mentions(unknown), "{:?}", client.texts());

    // The server did say no: it is known.
    let (mut client, key) = publishing();
    client.answer(&key, Err("The name is taken."));
    assert!(client.shows("Publish failed") && client.mentions("The name is taken."));
    assert!(!client.mentions(unknown));
}

/// Fills the open dialog in and publishes: the request's key and payload.
fn publish(client: &mut Client) -> (String, Value) {
    let account = json!({"_tag": "Some", "value": "me"});
    let github = json!({"kind": "github", "label": "GitHub", "status": "available",
        "auth": {"status": "authenticated", "account": account}});
    client.answer(
        "source-control-discovery",
        Ok(json!({"sourceControlProviders": [github]})),
    );
    client.click("Next");
    client.click("me/");
    client.press(Key::End);
    client.type_text("cart");
    client.click("Publish");
    request(client, "sourceControl.publishRepository")
}

#[test]
fn one_asked_for_is_shown_first_until_it_is_taken_away() {
    let folders = [
        folder("/w/shop/api", "git"),
        folder("/w/far/api", "git"),
        folder("/w/shop/web", "git"),
        folder("/w/shop/notes", "plain"),
    ];
    let mut client = Shop::new(&folders).changed(&["/w/shop/web"]).open();
    client.sent();
    client.click(OTHER);
    assert!(
        client.shows("Loading repositories..."),
        "{:?}",
        client.texts()
    );
    let (key, asked) = request(&mut client, LIST);
    assert_eq!(asked, json!({"projectId": "p"}));
    client.answer(&key, Ok(json!({"folders": folders})));
    // Neither what the thread shows already, nor what is no repository.
    assert!(client.shows("api") && client.shows("/w/far/api"));
    assert!(!client.shows("notes"));
    client.click("/w/far/api");
    let sent = followed(&mut client);
    assert_eq!(sent, ["+/w/far/api remote"], "opened at once");
    // Alone of its name now.
    assert_eq!(rows(&client), ["Repository api", "Repository web"]);
    assert!(!client.shows("/w/far/api"), "the list is folded");

    // Kept with the thread, and only there.
    card(&mut client, false);
    client.app().select_thread(Some("other".into()));
    let other = Shop::new(&folders).detail("other");
    client
        .app()
        .state
        .thread("other", &other)
        .expect("it loads");
    card(&mut client, true);
    assert_eq!(rows(&client), [""; 0]);
    client.app().select_thread(Some("t".into()));
    card(&mut client, true);
    assert_eq!(rows(&client), ["Repository api", "Repository web"]);

    click_repository(&mut client, "api");
    client.click("Remove from this thread");
    assert_eq!(rows(&client), ["Repository web"]);
    // One that the thread changed cannot be taken away.
    click_repository(&mut client, "web");
    assert!(!client.shows("Remove from this thread"));
}

#[test]
fn one_still_to_add_is_told_from_the_one_of_its_name_that_the_thread_has() {
    let (near, far) = ("/w/shop/api", "/w/shop/old/api");
    let folders = [folder(near, "git"), folder(far, "git")];
    for (has, row, other) in [(near, "api", "old/api"), (far, "old/api", "api")] {
        let mut client = Shop::new(&folders).changed(&[has]).open();
        assert_eq!(rows(&client), ["Repository api"], "alone of its name");
        client.sent();
        client.click(OTHER);
        let (key, _) = request(&mut client, LIST);
        client.answer(&key, Ok(json!({"folders": folders})));
        assert_eq!(rows(&client), [format!("Repository {row}")]);
        assert!(client.shows(other), "{:?}", client.texts());
        client.click(OTHER);
        assert_eq!(rows(&client), ["Repository api"]);
    }
}

#[test]
fn the_list_of_the_others_says_why_it_has_none() {
    let folders = [folder("/w/shop/api", "git")];
    let mut client = Shop::new(&folders).changed(&["/w/shop/api"]).open();
    client.sent();
    client.click(OTHER);
    let (key, _) = request(&mut client, LIST);
    client.answer(&key, Err("The disk is gone."));
    assert!(client.shows("The disk is gone."));
    // Asked again as it opens again.
    client.click(OTHER);
    client.click(OTHER);
    let (key, _) = request(&mut client, LIST);
    client.answer(&key, Ok(json!({"folders": folders})));
    assert!(
        client.shows("No other repositories"),
        "{:?}",
        client.texts()
    );
}

#[test]
fn a_worktree_thread_shows_its_own_worktrees_and_adds_one_at_a_time() {
    let folders = [
        folder("/w/shop/api", "git"),
        folder("/w/shop/web", "git"),
        folder("/w/shop/docs", "git"),
    ];
    let mut client = Shop::new(&folders)
        .in_worktree()
        .open_with(&[worktree("/w/shop/web")]);
    assert_eq!(rows(&client), ["Repository web"]);
    assert_eq!(followed(&mut client), ["+/trees/task/web"]);

    client.click(OTHER);
    let (key, _) = request(&mut client, LIST);
    client.answer(&key, Ok(json!({"folders": folders})));
    client.click("api");
    let (key, payload) = request(&mut client, ADD);
    let wanted = json!({"threadId": "t", "repositoryPath": "/w/shop/api"});
    assert_eq!(payload, wanted);
    // It takes no other one meanwhile.
    assert!(!client.shows(OTHER) && !client.shows("docs"));
    client.click("Adding a worktree of api...");
    assert_eq!(requests(&client.sent(), ADD), []);

    let both = [worktree("/w/shop/web"), worktree("/w/shop/api")];
    client.answer(&key, Ok(task_folder(&both)));
    assert_eq!(rows(&client), ["Repository web", "Repository api"]);
    assert_eq!(followed(&mut client), ["+/trees/task/api remote"], "opened");
    assert!(client.shows(OTHER));
    assert!(!client.shows("Remove from this thread"), "it is no pin");
}

#[test]
fn a_worktree_refused_or_lost_is_told_and_the_folder_read_again() {
    let folders = [folder("/w/shop/api", "git")];
    let shop = Shop::new(&folders).in_worktree();
    let add = |client: &mut Client| {
        client.click(OTHER);
        let (key, _) = request(client, LIST);
        client.answer(&key, Ok(json!({"folders": folders})));
        client.click("api");
        request(client, ADD).0
    };
    let mut client = shop.open_with(&[]);
    assert!(client.shows("This thread has no repository worktrees yet."));
    let key = add(&mut client);
    client.answer(&key, Err("The branch is taken."));
    assert!(client.toasts().contains(&"Could not add api".to_owned()));
    assert!(client.shows("The branch is taken."));
    // It may have been made all the same.
    let (key, _) = request(&mut client, FOLDER);
    let one = task_folder(&[worktree("/w/shop/api")]);
    client.answer(&key, Ok(json!({"taskFolder": one})));
    assert_eq!(rows(&client), ["Repository api"]);

    let mut client = shop.open_with(&[]);
    let late = add(&mut client);
    client.lose_connection();
    assert!(client.toasts().contains(&"Could not add api".to_owned()));
    client.reconnect();
    let sent = client.sent();
    assert_eq!(requests(&sent, FOLDER).len(), 1, "{sent:?}");
    assert_eq!(requests(&sent, ADD), []);
    client.answer(&late, Ok(task_folder(&[worktree("/w/shop/api")])));
    assert_eq!(rows(&client), [""; 0], "that answer is of nothing asked");
}

#[test]
fn a_worktree_that_comes_late_opens_nothing_in_another_thread() {
    let folders = [folder("/w/shop/api", "git")];
    let mut client = Shop::new(&folders).in_worktree().open_with(&[]);
    client.click(OTHER);
    let (key, _) = request(&mut client, LIST);
    client.answer(&key, Ok(json!({"folders": folders})));
    client.click("api");
    let (key, _) = request(&mut client, ADD);
    client.app().select_thread(Some("other".into()));
    let other = Shop::new(&folders).detail("other");
    client
        .app()
        .state
        .thread("other", &other)
        .expect("it loads");
    card(&mut client, true);
    client.answer(&key, Ok(task_folder(&[worktree("/w/shop/api")])));
    assert_eq!(rows(&client), [""; 0]);
    assert!(client.app().thread_repositories.card.opened.is_none());
    assert_eq!(client.toasts(), [""; 0]);
}

#[test]
fn an_older_server_is_asked_nothing_and_shows_nothing() {
    for worktree in [false, true] {
        let mut shop = Shop::new(&[]);
        shop.project = json!({});
        if worktree {
            shop = shop.in_worktree();
        }
        let mut client = shop.open();
        let sent = client.sent();
        assert!(requests(&sent, FOLDER).is_empty() && requests(&sent, LIST).is_empty());
        assert!(!client.shows("Repositories") && !client.shows(OTHER));
        assert_eq!(client.toasts(), [""; 0]);
    }
    // One that knows folders and not task folders.
    let shop = Shop::new(&[folder("/w/shop/api", "git")]).in_worktree();
    let mut client = shop.open();
    let (key, _) = request(&mut client, FOLDER);
    client.answer(&key, Err(UNKNOWN_REQUEST));
    assert!(!client.shows("Repositories"), "{:?}", client.texts());
    assert_eq!(client.toasts(), [""; 0]);
}

#[test]
fn a_task_folder_that_cannot_be_read_says_so() {
    let shop = Shop::new(&[folder("/w/shop/api", "git")]).in_worktree();
    let mut client = shop.open();
    let (key, _) = request(&mut client, FOLDER);
    client.answer(&key, Err("The disk is gone."));
    let words = "Could not read this thread's repositories: The disk is gone.";
    assert!(client.mentions(words), "{:?}", client.texts());
}

#[test]
fn a_project_without_folders_shows_only_what_its_threads_changed() {
    let mut client = Shop::new(&[]).open();
    assert!(!client.shows("Repositories"), "nothing to say");
    client = Shop::new(&[]).changed(&["/w/shop/vendor/lib"]).open();
    assert_eq!(rows(&client), ["Repository lib"]);
    assert!(!client.shows(OTHER));
}

#[test]
fn a_plain_folder_says_where_its_repositories_will_be() {
    let folders = [folder("/w/shop/api", "git")];
    let words = "Repositories appear here once this thread changes them.";
    let mut client = Shop::new(&folders).open();
    assert!(client.mentions(words), "{:?}", client.texts());
    assert!(!client.shows("Initialize Git"), "it holds repositories");
    client.app().vcs = Some((ROOT.into(), clean("main")));
    client.steps(2);
    assert!(
        !client.mentions(words),
        "its own controls are in the header"
    );
    assert!(client.shows(OTHER));
    // One that holds none may become one.
    let mut client = Shop::new(&[]).open();
    client.steps(1);
    assert!(client.shows("Initialize Git"));
}

#[test]
fn what_the_connection_may_not_do_is_not_offered() {
    let folders = [folder("/w/shop/api", "git")];
    let without = |scope: &str| {
        let mut shop = Shop::new(&folders).changed(&["/w/shop/api"]);
        shop.may.retain(|one| *one != scope);
        shop
    };
    let client = without("filesystem:read").open();
    assert!(client.shows("api") && !client.shows(OTHER));
    let mut client = without("filesystem:read").in_worktree().open();
    assert_eq!(requests(&client.sent(), FOLDER), []);
    assert!(client.shows("api"));
    assert!(
        without(GIT_WRITE).open().shows(OTHER),
        "a pin writes nothing"
    );
    let web = [worktree("/w/shop/web")];
    let client = without(GIT_WRITE).in_worktree().open_with(&web);
    assert!(client.shows("web") && !client.shows(OTHER));
}

#[test]
fn another_server_has_nothing_of_the_last_ones() {
    let path = "/w/shop/api";
    let folders = [folder(path, "git")];
    let shop = Shop::new(&folders).changed(&[path]);
    let mut client = shop.open();
    says(&mut client, path, dirty("topic"));
    click_repository(&mut client, "api");
    client.click_named("Git action options for api");
    client.click("Commit");
    client.sent();
    client.app().connect.server = "http://elsewhere:3773".into();
    client.app().forget_server();
    client.steps(3);
    assert!(!client.shows("Commit changes"));
    assert!(client.app().repository_status(path).is_none());
    assert_eq!(runs(&mut client), []);
    // An answer of the last one's says nothing of the folder that this one has at the same path.
    shop.list(&mut client);
    client.app().select_thread(Some("t".into()));
    let detail = shop.detail("t");
    client.app().state.thread("t", &detail).expect("it loads");
    card(&mut client, true);
    assert_eq!(rows(&client), ["Repository api"]);
}

#[test]
fn a_worktree_asked_of_the_last_server_is_not_awaited_from_the_next_one() {
    let folders = [folder("/w/shop/api", "git")];
    let shop = Shop::new(&folders).in_worktree();
    let mut client = shop.open_with(&[]);
    client.click(OTHER);
    let (key, _) = request(&mut client, LIST);
    client.answer(&key, Ok(json!({"folders": folders})));
    client.click("api");
    let (late, _) = request(&mut client, ADD);
    client.app().connect.server = "http://elsewhere:3773".into();
    client.app().forget_server();
    client.steps(3);

    shop.list(&mut client);
    client.app().select_thread(Some("t".into()));
    let detail = shop.detail("t");
    client.app().state.thread("t", &detail).expect("it loads");
    client.sent();
    card(&mut client, true);
    let (key, _) = request(&mut client, FOLDER);
    client.answer(&key, Ok(json!({"taskFolder": task_folder(&[])})));
    assert!(client.shows(OTHER), "{:?}", client.texts());
    client.answer(&late, Ok(task_folder(&[worktree("/w/shop/api")])));
    assert_eq!(rows(&client), [""; 0]);
}

#[test]
fn a_project_removed_meanwhile_takes_its_section_with_it() {
    let path = "/w/shop/api";
    let mut client = Shop::new(&[folder(path, "git")]).changed(&[path]).open();
    client.sent();
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 2,
        "projects": [], "threads": []}});
    client.app().state.shell(&shell).expect("it loads");
    client.steps(3);
    assert!(!client.shows("Repositories"));
    assert_eq!(followed(&mut client), ["-/w/shop/api"]);
}

#[test]
fn one_hidden_in_the_settings_is_not_followed() {
    let path = "/w/shop/api";
    let mut client = Shop::new(&[folder(path, "git")]).changed(&[path]).open();
    client.sent();
    let hidden = json!({"repositories": false});
    client.app().client_settings[crate::ui::shown_items::DETAILS] = hidden;
    client.steps(3);
    assert!(!client.shows("Repositories"));
    assert_eq!(followed(&mut client), ["-/w/shop/api"]);
}

#[test]
fn the_keyboard_reaches_everything_and_one_press_does_one_thing() {
    let folders = [folder("/w/shop/api", "git"), folder("/w/shop/web", "git")];
    let mut client = Shop::new(&folders).changed(&["/w/shop/api"]).open();
    says(&mut client, "/w/shop/api", dirty("topic"));
    client
        .app()
        .egui_ctx
        .clone()
        .expect("a context")
        .memory_mut(|memory| {
            memory.request_focus(super::section::repository_id("/w/shop/api"));
        });
    client.steps(1);
    client.press(Key::Enter);
    assert_eq!(
        client.tabs(2),
        ["Commit, push & PR in api", "Git action options for api"]
    );
    client.press(Key::Enter);
    client.sent();
    assert_eq!(client.tabs(1), ["Commit"]);
    client.press(Key::Enter);
    assert!(client.shows("Commit changes"), "{:?}", client.texts());
    assert_eq!(runs(&mut client), [], "that press only opened the dialog");
    client.press(Key::Escape);
    assert!(!client.shows("Commit changes") && client.shows("Repositories"));

    // What is added takes the keyboard, and what takes it away gives it back to the list.
    client
        .app()
        .egui_ctx
        .clone()
        .expect("a context")
        .memory_mut(|memory| {
            memory.request_focus(super::section::other_id());
        });
    client.steps(1);
    client.press(Key::Enter);
    let (key, _) = request(&mut client, LIST);
    client.answer(&key, Ok(json!({"folders": folders})));
    assert_eq!(client.tabs(1), ["web"]);
    client.press(Key::Enter);
    client.steps(2);
    assert_eq!(client.focused().as_deref(), Some("Repository web"));
    let reached = client.tabs(3);
    assert_eq!(reached[2], "Remove from this thread", "{reached:?}");
    client.press(Key::Enter);
    client.steps(2);
    assert_eq!(client.focused().as_deref(), Some(OTHER));
}

#[test]
fn nothing_is_drawn_again_while_nothing_happens() {
    let path = "/w/shop/api";
    let mut client = Shop::new(&[folder(path, "git")]).changed(&[path]).open();
    says(&mut client, path, dirty("topic"));
    click_repository(&mut client, "api");
    says(&mut client, path, dirty("topic"));
    client.pass(600.0);
    let rest = client.rest();
    assert!(rest > Duration::from_secs(1), "{rest:?}");
}

#[test]
fn a_hundred_repositories_fold_and_unfold() {
    let paths: Vec<String> = (0..128).map(|i| format!("{ROOT}/r{i:03}")).collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let mut client = Shop::new(&[]).changed(&paths).open();
    assert_eq!(followed(&mut client).len(), 4);
    client.click("Show 124 more");
    assert_eq!(followed(&mut client).len(), 124);
    card(&mut client, false);
    assert_eq!(followed(&mut client).len(), 128);
}

#[test]
fn pictures_of_a_threads_repositories() {
    let folders = [
        folder("/w/shop/api", "git"),
        folder("/w/shop/web", "git"),
        folder("/w/shop/docs", "git"),
        folder("/w/shop/a-library-with-a-rather-long-name", "git"),
    ];
    let paths = [
        "/w/shop/api",
        "/w/shop/web",
        "/w/shop/a-library-with-a-rather-long-name",
        "/w/shop/gone",
        "/w/shop/five",
    ];
    for width in [360.0, 720.0, 1440.0] {
        let mut shop = Shop::new(&folders).changed(&paths);
        shop.size = Vec2::new(width, 800.0);
        let mut client = shop.open();
        says(&mut client, paths[0], dirty("feature/cart"));
        let request = json!({"number": 42, "title": "Cart", "url": "u", "state": "open"});
        let remote = json!({"_tag": "remoteUpdated", "remote": {"pr": request}});
        client.answer(&super::stream_key(paths[0], false), Ok(remote));
        says(&mut client, paths[1], clean("main"));
        says(
            &mut client,
            paths[2],
            dirty("feature/a-branch-of-some-length"),
        );
        says(&mut client, paths[3], json!({"isRepo": false}));
        client.sent();
        client.picture("thread-repositories");
        client.click(OTHER);
        let (key, _) = crate::ui::project_folders::testing::request(&mut client, LIST);
        client.answer(&key, Ok(json!({"folders": folders})));
        client.click("api");
        client.click_named("Git action options for api");
        client.picture("thread-repositories-open");
    }
    let mut shop = Shop::new(&folders);
    shop.size = Vec2::new(1440.0, 800.0);
    shop.open().picture("thread-repositories-none");
}
