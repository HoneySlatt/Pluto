//! A thread whose folder holds several repositories: the file an answer names is looked for in
//! each, and the panel that opens by itself reads one the turn changed (inventory 1.8).
use super::*;
use crate::app::Page;

const STAND: &str = "filesystem.getMetadata";

/// The thread's folder, then `lib`, changed last, `api` and `tools`.
fn paths(file: &str) -> Value {
    json!({"paths": [format!("{CWD}/{file}"), format!("/work/lib/{file}"),
        format!("/work/shop/api/{file}"), format!("{CWD}/tools/{file}")]})
}

/// What stands at each path: `f` a file, `d` a folder, anything else nothing.
fn stand(what: &str) -> Value {
    let entry = |kind: char| match kind {
        'f' => json!({"kind": "file", "sizeBytes": 3}),
        'd' => json!({"kind": "directory"}),
        _ => Value::Null,
    };
    json!({"entries": what.chars().map(entry).collect::<Vec<_>>()})
}

/// The file that the panel shows.
fn shown(client: &mut Client) -> Option<String> {
    let panel = client.app().panel();
    match panel.open.then(|| panel.active_tab().cloned()).flatten() {
        Some(PanelTab::Files { file }) => file,
        _ => None,
    }
}

/// The thread, whose answer names `src/a.rs`, and an editor for the files outside its folder.
fn answered() -> Client {
    let item = json!({"id": "i", "threadId": "t", "runId": "r", "ordinal": 1,
        "status": "completed", "startedAt": AT, "updatedAt": AT, "type": "assistant_message",
        "messageId": "m", "text": "See [the parser](src/a.rs).", "streaming": false});
    let mut client = Client::of(
        json!({}),
        merged(
            repositories(),
            json!({"runs": [{"id": "r", "threadId": "t", "ordinal": 1, "status": "completed"}],
                "messages": [{"id": "m", "runId": "r", "role": "assistant"}],
                "visibleTurnItems": [{"position": 0, "visibility": "local", "sourceThreadId": "t",
                    "sourceItemId": "i", "item": item}]}),
        ),
    );
    client.app().state.config["availableEditors"] = json!(["zed"]);
    client
}

fn opened_outside(client: &mut Client) -> Vec<Value> {
    let sent = client.requests("shell.openInEditor");
    sent.into_iter()
        .map(|(_, sent)| sent["cwd"].clone())
        .collect()
}

#[test]
fn a_file_of_an_answer_opens_from_the_repository_that_holds_it() {
    let mut client = answered();
    // The middle of the line is the file's chip.
    client.click("See a.rs\u{a0}.");
    assert_eq!(shown(&mut client), None, "nothing says yet where it is");
    let asked = client.reply(STAND, stand("---f"));
    assert_eq!(asked, paths("src/a.rs"));
    assert_eq!(shown(&mut client).as_deref(), Some("tools/src/a.rs"));

    // Outside the thread's folder, as any file of the rest of the machine.
    client.app().open_answer_file("lib.rs");
    client.reply(STAND, stand("-f--"));
    assert_eq!(opened_outside(&mut client), ["/work/lib/lib.rs"]);
    assert!(!client.shows_part("Several repositories"));
}

#[test]
fn of_two_repositories_with_the_same_path_the_last_changed_is_taken_and_said() {
    let mut client = answered();
    client.app().open_answer_file("src/a.rs");
    client.reply(STAND, stand("-ff-"));
    assert_eq!(opened_outside(&mut client), ["/work/lib/src/a.rs"]);
    assert!(client.shows_part(
        "This is the file of lib, the repository this thread changed last. Also in: api."
    ));
}

#[test]
fn a_path_that_leads_somewhere_as_written_is_kept() {
    let mut client = answered();
    // The thread's own file wins, and a folder of that name is what was written too.
    for own in ["ff-f", "df--"] {
        client.app().open_answer_file("src/a.rs");
        client.reply(STAND, stand(own));
        assert_eq!(shown(&mut client).as_deref(), Some("src/a.rs"), "{own}");
        client.app().open_file("other.rs".into());
    }
    // Nowhere, a kind of entry this version does not know, and answers that say nothing.
    let link = json!({"entries": [null, {"kind": "socket"}, {}, 4]});
    for answer in [stand("----"), link, json!({"entries": []}), json!(null)] {
        client.app().open_answer_file("src/a.rs");
        client.reply(STAND, answer);
        assert_eq!(shown(&mut client).as_deref(), Some("src/a.rs"));
        client.app().open_file("other.rs".into());
    }
    // A refusal.
    client.app().open_answer_file("src/a.rs");
    let (key, _) = client.request(STAND);
    client.answer(&key, Err("Not allowed".into()));
    assert_eq!(shown(&mut client).as_deref(), Some("src/a.rs"));
    assert!(opened_outside(&mut client).is_empty());
}

#[test]
fn an_exact_path_and_a_thread_of_one_folder_wait_for_nothing() {
    let mut client = answered();
    for (written, opened) in [
        ("./src/a.rs", "src/a.rs"),
        ("/fixture/demo/b.rs", "b.rs"),
        ("tools/../c.rs", "tools/../c.rs"),
    ] {
        client.app().open_answer_file(written);
        assert_eq!(shown(&mut client).as_deref(), Some(opened));
    }
    client.steps(2);
    assert!(client.requests(STAND).is_empty());

    let mut client = Client::new();
    client.app().open_answer_file("src/a.rs");
    assert_eq!(shown(&mut client).as_deref(), Some("src/a.rs"));
    client.steps(2);
    assert!(client.requests(STAND).is_empty());
    // A name that starts with a dot is one like any other.
    let mut client = answered();
    client.app().open_answer_file(".github/ci.yml");
    client.steps(1);
    assert_eq!(client.request(STAND).1, paths(".github/ci.yml"));
}

#[test]
fn the_folders_a_project_tracks_are_asked_before_the_file() {
    let mut client = tracks_lib(json!({}));
    client.requests(FOLDERS);
    client.app().open_answer_file("lib.rs");
    client.steps(1);
    let asked = client.reply(FOLDERS, folders());
    assert_eq!(asked, json!({"projectId": "p"}));
    let asked = client.reply(STAND, stand("-f"));
    assert_eq!(
        asked,
        json!({"paths": ["/fixture/demo/lib.rs", "/work/lib/lib.rs"]})
    );
    // No turn changed them: the first one is taken as such.
    client.app().state.config["availableEditors"] = json!(["zed"]);
    client.app().toasts = Default::default();
    let mut two = folders();
    let api = json!({"name": "api", "path": "/work/shop/api", "state": "git"});
    two["folders"].as_array_mut().expect("a list").push(api);
    client.app().open_answer_file("a.rs");
    client.steps(1);
    client.reply(FOLDERS, two);
    client.reply(STAND, stand("-ff"));
    assert!(client.shows_part(
        "This is the file of lib, the first of the project's repositories. Also in: api."
    ));
    // An older server has no such list.
    client.app().open_answer_file("b.rs");
    client.steps(1);
    let (key, _) = client.request(FOLDERS);
    client.answer(&key, Err("unknown method".into()));
    assert_eq!(
        client.reply(STAND, stand("-"))["paths"],
        json!(["/fixture/demo/b.rs"])
    );
    assert_eq!(shown(&mut client).as_deref(), Some("b.rs"));
}

/// What was opened since wins over a file still looked for.
#[test]
fn a_late_answer_opens_nothing_over_what_was_opened_since() {
    type Change = fn(&mut App);
    let changes: [Change; 5] = [
        |app| app.open_file("other.rs".into()),
        |app| app.panel_mut().unwrap().open = false,
        |app| app.select_thread(Some("u".into())),
        |app| app.page = Some(Page::Usage),
        |app| app.open_answer_file("newer.rs"),
    ];
    for (index, change) in changes.into_iter().enumerate() {
        let mut client = answered();
        client.app().open_answer_file("src/a.rs");
        client.steps(1);
        let (key, _) = client.request(STAND);
        change(client.app());
        client.steps(2);
        let before = shown(&mut client);
        client.answer(&key, Ok(stand("-f-f")));
        assert_eq!(shown(&mut client), before, "change {index}");
        assert!(opened_outside(&mut client).is_empty(), "change {index}");
    }
    // Another server took its place: its answers are not for this file.
    let mut client = answered();
    client.app().open_answer_file("src/a.rs");
    client.steps(1);
    let old = client.request(STAND).0;
    client.app().forget_server();
    client.steps(1);
    client.answer(&old, Ok(stand("-f--")));
    assert!(opened_outside(&mut client).is_empty());
}

/// The thread's run `r`, watched while it runs, then ended with `checkpoints`.
fn ended(folder_is_repository: bool, checkpoints: Value) -> Client {
    ended_in(json!({}), folder_is_repository, checkpoints)
}

fn ended_in(project: Value, folder_is_repository: bool, checkpoints: Value) -> Client {
    let run = |status: &str| json!({"runs": [{"id": "r", "threadId": "t", "ordinal": 1, "status": status}]});
    let mut client = Client::of(project, run("running"));
    let app = client.app();
    app.client_settings["proactivePanelsEnabled"] = json!(true);
    app.panel_mut().unwrap().open = false;
    app.panel_mut().unwrap().tabs.clear();
    app.vcs = Some((CWD.into(), json!({"isRepo": folder_is_repository})));
    client.steps(2);
    let mut detail = merged(repositories(), run("completed"));
    detail["checkpoints"] = checkpoints;
    client.load(3, detail);
    client.steps(2);
    client
}

fn captured(scope: &str, status: &str, files: usize) -> Value {
    let file = |n: usize| json!({"path": format!("{n}.rs"), "additions": 1, "deletions": 0});
    json!({"id": scope, "scopeId": scope, "runId": "r", "status": status, "capturedAt": AT,
        "ordinalWithinScope": 1, "appRunOrdinal": (scope == "s").then_some(1),
        "files": (0..files).map(file).collect::<Vec<_>>()})
}

fn reads(client: &mut Client) -> Option<Value> {
    let panel = client.app().panel();
    let open = panel.open && panel.active_tab() == Some(&PanelTab::Diff);
    open.then(|| {
        let (_, asked) = client
            .requests(PREVIEW)
            .pop()
            .expect("the panel reads its diff");
        asked["cwd"].clone()
    })
}

#[test]
fn a_turn_that_changed_repositories_opens_the_panel_on_one_of_them() {
    // The thread's folder changed nothing: three files over two repositories are enough.
    let mut client = ended(
        true,
        json!([
            captured("lib", "ready", 1),
            captured("api", "ready", 2),
            captured("s", "ready", 0)
        ]),
    );
    assert_eq!(reads(&mut client), Some(json!("/work/shop/api")));
    // Its own folder changed too: it is the one read.
    let mut client = ended(
        true,
        json!([captured("lib", "ready", 2), captured("s", "ready", 1)]),
    );
    assert_eq!(reads(&mut client), Some(json!(CWD)));
    // A plain folder, whose own checkpoint is always missing.
    let mut client = ended(
        false,
        json!([captured("s", "missing", 0), captured("lib", "ready", 3)]),
    );
    assert_eq!(reads(&mut client), Some(json!("/work/lib")));
}

/// A turn that changed no repository leaves the checkpoint of a plain folder missing until the
/// next one. The thread's checkpoints are gone over when they change, not at each frame.
#[test]
fn a_missing_checkpoint_is_not_looked_for_at_each_frame() {
    let missing = captured("s", "missing", 0);
    let project = json!({"trackedFolders": [{"path": "/work/lib"}]});
    let mut client = ended_in(project, false, json!([missing]));
    assert_eq!(reads(&mut client), None);
    // Changed behind the client's back: only a frame that looks again would see it.
    let late = captured("lib", "ready", 3);
    let mut detail = (**client.app().state.detail.as_ref().expect("the thread")).clone();
    detail
        .checkpoints
        .push(serde_json::from_value(late.clone()).expect("a checkpoint"));
    client.app().state.detail = Some(std::sync::Arc::new(detail));
    client.steps(2);
    assert_eq!(reads(&mut client), None);
    let runs = json!({"runs": [{"id": "r", "threadId": "t", "ordinal": 1, "status": "completed"}],
        "checkpoints": [missing, late]});
    client.load(4, merged(repositories(), runs));
    client.steps(2);
    assert_eq!(reads(&mut client), Some(json!("/work/lib")));
}

#[test]
fn a_small_turn_or_a_folder_without_history_opens_nothing() {
    let mut client = ended(
        true,
        json!([captured("lib", "ready", 1), captured("s", "ready", 1)]),
    );
    assert_eq!(reads(&mut client), None);
    let mut client = ended(false, json!([captured("s", "ready", 3)]));
    assert_eq!(reads(&mut client), None);
    let mut client = ended(true, json!([captured("s", "error", 3)]));
    assert_eq!(reads(&mut client), None);
}

#[test]
fn a_repository_captured_late_still_opens_the_panel() {
    let mut client = ended(true, json!([]));
    assert_eq!(reads(&mut client), None);
    let mut detail = repositories();
    detail["runs"] = json!([{"id": "r", "threadId": "t", "ordinal": 1, "status": "completed"}]);
    detail["checkpoints"] = json!([captured("s", "ready", 0), captured("lib", "ready", 3)]);
    client.load(4, detail);
    client.steps(2);
    assert_eq!(reads(&mut client), Some(json!("/work/lib")));
}
