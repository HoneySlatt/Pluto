//! What the tests about a project of several repositories share: a client whose server has the
//! project `p`, and the answers about its folders.

use eframe::egui::Vec2;
use serde_json::{Value, json};

use crate::ui::dialog_parts::testing::with;
use crate::ui::projects_page::PROJECT_PAGE;
use crate::ui::settings_parts::testing::{Client, Sent};

pub const LIST: &str = "workspace.listFolders";
pub const SCAN: &str = "workspace.scanFolders";
pub const LAYOUT: &str = "workspace.layoutCommands";
pub const LAUNCH: &str = "orchestration.launchThread";
pub const ROOT: &str = "/w/shop";
/// Whole pages at once: nothing under test scrolls out of sight.
pub const HIGH: Vec2 = Vec2::new(1440.0, 2400.0);
/// The permissions of a connection that can do all that is asked here.
pub const MAY: &[&str] = &[
    "orchestration:read",
    "orchestration:operate",
    "filesystem:read",
    "terminal:operate",
];

/// A folder as `workspace.listFolders` has it.
pub fn folder(path: &str, state: &str) -> Value {
    let name = path.rsplit('/').next().unwrap_or(path);
    json!({"path": path, "name": name, "state": state})
}

/// One that the server found by itself in the project's folder.
pub fn found(path: &str) -> Value {
    with(folder(path, "git"), json!({"discovered": true}))
}

/// `trackedFolders`, for what `folders` lists.
pub fn tracked(folders: &[Value]) -> Value {
    let tracked = folders
        .iter()
        .map(|folder| json!({"path": folder["path"], "name": folder["name"]}));
    tracked.collect()
}

/// The server's list of projects has `p` with `fields` over its own, and no thread.
pub fn list_project(client: &mut Client, fields: Value) {
    let project = json!({"id": "p", "title": "Shop", "workspaceRoot": ROOT});
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
        "projects": [with(project, fields),
            {"id": "other", "title": "Other", "workspaceRoot": "/w/other"}],
        "threads": []}});
    let app = client.app();
    app.state.shell(&shell).expect("the projects load");
    client.steps(3);
}

/// The client on the settings of the project `p`, which has `folders`, before any answer.
pub fn on_page(size: Vec2, permissions: &[&str], folders: &[Value]) -> Client {
    let mut client = Client::new("", size, Some(permissions));
    let config = &mut client.app().state.config;
    config["environment"]["capabilities"]["projectOrganization"] = json!(true);
    list_project(&mut client, json!({"trackedFolders": tracked(folders)}));
    // The new thread's draft, on screen before the page, may have asked for the folders already.
    client.app().settings_scope.project = Some("p".into());
    client.open(PROJECT_PAGE);
    client
}

/// Opens a new thread's draft in the project `p`, with `fields` over its own, in worktree mode and
/// with an agent. Its folder is a repository with a branch `main`, or a plain one. Returns what was
/// sent meanwhile.
pub fn open_draft(client: &mut Client, fields: Value, is_repo: bool) -> Vec<Sent> {
    let config = &mut client.app().state.config;
    config["providers"] = json!([{"instanceId": "codex", "driver": "codex",
        "displayName": "Codex", "enabled": true, "status": "ready",
        "models": [{"slug": "gpt", "name": "GPT"}]}]);
    list_project(client, fields);
    let app = client.app();
    app.allow_turn_starts();
    app.start_draft(Some("p".into()));
    app.set_draft_mode("worktree");
    let branch = is_repo.then_some("main");
    let status = json!({"isRepo": is_repo, "refName": branch});
    app.vcs = Some((ROOT.into(), status));
    client.steps(3);
    let sent = client.sent();
    for (key, _) in requests(&sent, "vcs.listRefs") {
        let main = json!({"name": "main", "isDefault": true, "current": true});
        let refs = json!({"refs": [main], "totalCount": 1});
        let answer = if is_repo {
            Ok(refs)
        } else {
            Err("Not a repository.")
        };
        client.answer(&key, answer);
    }
    sent
}

/// What was sent since the last look, but for the projects' icons: the whole process shares what is
/// known of those, so another test may have them asked for at any time.
pub fn sent(client: &mut Client) -> Vec<Sent> {
    let mut sent = client.sent();
    sent.retain(|sent| !matches!(sent, Sent::Request("assets.createUrl", ..)));
    sent
}

/// What the launches sent since the last look ask for.
pub fn launches(client: &mut Client) -> Vec<Value> {
    let sent = requests(&client.sent(), LAUNCH);
    sent.into_iter().map(|(_, payload)| payload).collect()
}

/// The requests of `method` among `sent`: key and payload.
pub fn requests(sent: &[Sent], method: &str) -> Vec<(String, Value)> {
    let requests = sent.iter().filter_map(|sent| match sent {
        Sent::Request(name, key, payload) if *name == method => {
            Some((key.clone(), payload.clone()))
        }
        _ => None,
    });
    requests.collect()
}

/// The only request of `method` since the last look, and nothing else is kept of it.
#[track_caller]
pub fn request(client: &mut Client, method: &str) -> (String, Value) {
    let sent = client.sent();
    let mut found = requests(&sent, method);
    assert_eq!(found.len(), 1, "{method}: {sent:?}");
    found.remove(0)
}

/// Answers all that the page asked as it opened: its `folders`, and the `commands` that make its
/// worktrees.
pub fn answer_page(client: &mut Client, folders: &[Value], commands: Value) {
    let sent = client.sent();
    for (key, payload) in requests(&sent, LIST) {
        assert_eq!(payload, json!({"projectId": "p"}));
        client.answer(&key, Ok(json!({"folders": folders})));
    }
    for (key, _) in requests(&sent, SCAN) {
        let none = json!({"workspaceRoot": ROOT, "isGitRepository": true,
            "codeWorkspaceFile": null, "folders": []});
        client.answer(&key, Ok(none));
    }
    for (key, payload) in requests(&sent, LAYOUT) {
        assert_eq!(payload, json!({"projectId": "p"}));
        client.answer(&key, Ok(json!({"commands": commands})));
    }
}
