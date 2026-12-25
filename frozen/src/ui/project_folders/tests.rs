//! A project's folders in its settings, before a server that answers what the tests say.

use std::time::Duration;

use eframe::egui::{Key, Vec2};
use pluto_core::repositories::{FOLDERS_MAX, Named};
use serde_json::{Value, json};

use super::testing::{
    HIGH, LIST, MAY, ROOT, SCAN, answer_page, folder, found, list_project, on_page, request,
    requests, sent, tracked,
};
use crate::protocol::{NO_RECEIPT, UNKNOWN_REQUEST};
use crate::ui::projects_page::PROJECT_PAGE;
use crate::ui::settings_parts::testing::Client;

const MUTATE: &str = "projects.mutate";
const BROWSE: &str = "filesystem.browse";

/// A repository in the project's folder, one beside it, a plain folder, and one that is gone.
fn several() -> Vec<Value> {
    vec![
        found("/w/shop/api"),
        folder("/w/web app", "git"),
        folder("/w/notes", "plain"),
        folder("/mnt/usb/old", "missing"),
    ]
}

/// The page of the project `p`, which has `folders`, once the server listed them.
fn page(folders: &[Value]) -> Client {
    let mut client = on_page(HIGH, MAY, folders);
    answer_page(&mut client, folders, json!([]));
    client
}

/// The only change of a project since the last look, without its command's own id.
#[track_caller]
fn change(client: &mut Client) -> (String, Value) {
    let (key, mut payload) = request(client, MUTATE);
    let command = payload.as_object_mut().expect("a command");
    assert!(command.remove("commandId").is_some());
    (key, payload)
}

fn tells(client: &Client, wanted: &[&str]) {
    for text in wanted {
        assert!(client.shows(text), "no {text}: {:?}", client.texts());
    }
}

#[test]
fn each_folder_shows_its_state_and_what_was_added_can_be_removed() {
    let client = page(&several());
    tells(
        &client,
        &[
            "Repositories",
            "Workshop",
            ROOT,
            "Git repository",
            "Folder",
            "Missing",
            "web app",
            "/w/web app",
            "Removing a folder takes it out of the project. Its files stay on the disk.",
        ],
    );
    assert!(client.has_named("Remove web app from the project"));
    assert!(client.has_named("Remove notes from the project"));
    assert!(client.has_named("Remove old from the project"));
    // It is there for as long as it is in the project's folder.
    assert!(!client.has_named("Remove api from the project"));
}

#[test]
fn a_project_of_one_folder_says_how_to_bring_in_another() {
    let mut client = page(&[]);
    assert!(client.mentions("Repositories inside this folder are part of the project"));
    assert!(!client.mentions("Its files stay on the disk"));
    // A folder that is no repository is a project like another.
    list_project(&mut client, json!({"trackedFolders": []}));
    assert!(client.shows("Add folder"));
}

#[test]
fn a_removal_sends_its_folder_alone_and_two_presses_send_it_once() {
    let mut client = page(&several());
    client.sent();
    let rect = client.named("Remove web app from the project").rect();
    // Two presses of the same frame.
    let egui = eframe::egui::PointerButton::Primary;
    client
        .harness
        .event(eframe::egui::Event::PointerMoved(rect.center()));
    client.steps(1);
    for pressed in [true, false, true, false] {
        client.harness.event(eframe::egui::Event::PointerButton {
            pos: rect.center(),
            button: egui,
            pressed,
            modifiers: eframe::egui::Modifiers::NONE,
        });
    }
    client.steps(3);
    let (key, command) = change(&mut client);
    assert_eq!(
        command,
        json!({"type": "project.update", "projectId": "p", "untrackFolders": ["/w/web app"]})
    );
    // Nothing else can be changed meanwhile, and the row says what goes on.
    tells(&client, &["Removing\u{2026}"]);
    client.click_named("Remove notes from the project");
    client.click("Add folder");
    let notes = Named {
        path: "/w/notes".into(),
        name: "notes".into(),
    };
    assert_eq!(client.app().change_folders("p", &notes, false), None);
    client.steps(1);
    assert_eq!(sent(&mut client), []);

    client.answer(&key, Ok(json!({"sequence": 2})));
    let (_, asked) = request(&mut client, LIST);
    assert_eq!(asked, json!({"projectId": "p"}));
    assert_eq!(client.toasts(), Vec::<String>::new());
}

#[test]
fn a_refused_removal_says_why_and_the_folder_stays() {
    for refusal in ["The project has no such folder.", NO_RECEIPT] {
        let mut client = page(&several());
        client.sent();
        client.click_named("Remove notes from the project");
        let (key, _) = change(&mut client);
        client.answer(&key, Err(refusal));
        assert_eq!(client.toasts(), ["Failed to remove folder"]);
        assert!(client.mentions(refusal), "{:?}", client.texts());
        // What became of it is read, not guessed.
        request(&mut client, LIST);
        tells(&client, &["notes", "/w/notes"]);
    }
}

/// Opens the step that adds a folder and answers its first listing.
fn choosing(client: &mut Client) {
    client.sent();
    client.click("Add folder");
    let (key, asked) = request(client, BROWSE);
    assert_eq!(asked, json!({"partialPath": "/w/"}));
    let entry = |name: &str| json!({"name": name, "fullPath": format!("/w/{name}")});
    let list = json!({"parentPath": "/w", "entries": [entry("web app"), entry("shop")]});
    client.answer(&key, Ok(list));
    assert!(client.shows("Add folder to Shop"), "{:?}", client.texts());
}

/// Types the folder `web app`, and answers what the server has there.
fn chosen(client: &mut Client) {
    choosing(client);
    client.type_text("web app/");
    for (key, asked) in requests(&client.sent(), BROWSE) {
        assert_eq!(asked, json!({"partialPath": "/w/web app/"}));
        let entry = json!({"name": "src", "fullPath": "/w/web app/src"});
        client.answer(
            &key,
            Ok(json!({"parentPath": "/w/web app", "entries": [entry]})),
        );
    }
}

#[test]
fn a_folder_is_added_from_the_browser_by_one_command() {
    let mut client = page(&[]);
    chosen(&mut client);
    // Held down, the key is one press.
    for _ in 0..2 {
        client.harness.event(eframe::egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: eframe::egui::Modifiers::NONE,
        });
    }
    client.steps(3);
    let (key, command) = change(&mut client);
    assert_eq!(
        command,
        json!({"type": "project.update", "projectId": "p",
            "trackFolders": [{"path": "/w/web app", "name": "web app"}]})
    );
    client.answer(&key, Ok(json!({"sequence": 2})));
    assert!(!client.shows("Add folder to Shop"), "{:?}", client.texts());
    request(&mut client, LIST);
}

#[test]
fn the_step_that_adds_says_why_the_server_refused() {
    let mut client = page(&[]);
    chosen(&mut client);
    client.press(Key::Enter);
    let (key, _) = change(&mut client);
    client.answer(&key, Err("The folder is the project's own."));
    tells(
        &client,
        &["Add folder to Shop", "The folder is the project's own."],
    );
    assert_eq!(client.toasts(), Vec::<String>::new());
}

#[test]
fn the_connection_lost_while_a_folder_is_added_leaves_the_step_open() {
    let mut client = page(&[]);
    chosen(&mut client);
    client.press(Key::Enter);
    change(&mut client);
    client.lose_connection();
    assert!(client.shows("Add folder to Shop"), "{:?}", client.texts());
    client.reconnect();
    // What the server did meanwhile is read, and the folder is not sent a second time.
    let sent = client.sent();
    assert_eq!(requests(&sent, LIST).len(), 1, "{sent:?}");
    assert_eq!(requests(&sent, MUTATE), [], "{sent:?}");
}

#[test]
fn what_the_workspace_file_names_can_be_added() {
    let mut client = on_page(HIGH, MAY, &[folder("/w/api", "git")]);
    let sent = client.sent();
    let (list, _) = &requests(&sent, LIST)[0];
    client.answer(list, Ok(json!({"folders": [folder("/w/api", "git")]})));
    let (scan, asked) = &requests(&sent, SCAN)[0];
    assert_eq!(*asked, json!({"workspaceRoot": ROOT}));
    let entry = |path: &str, source: &str| {
        let folder = folder(path, "git");
        json!({"path": path, "name": folder["name"], "isGitRepository": true, "source": source})
    };
    client.answer(
        scan,
        Ok(json!({"workspaceRoot": ROOT, "isGitRepository": true,
            "codeWorkspaceFile": "/w/shop/shop.code-workspace",
            "folders": [entry("/w/api", "code-workspace"), entry("/w/docs", "code-workspace"),
                entry("/w/shop/child", "child")]})),
    );
    tells(&client, &["docs", "In workspace file"]);
    assert!(!client.has_named("Add api to the project"));
    assert!(!client.has_named("Add child to the project"));
    client.sent();
    client.click_named("Add docs to the project");
    let (key, command) = change(&mut client);
    assert_eq!(
        command,
        json!({"type": "project.update", "projectId": "p",
            "trackFolders": [{"path": "/w/docs", "name": "docs"}]})
    );
    client.answer(&key, Err("Gone."));
    assert_eq!(client.toasts(), ["Failed to add folder"]);
}

#[test]
fn a_full_project_takes_no_more() {
    let folders = |count: usize| -> Vec<Value> {
        let each = (0..count).map(|i| folder(&format!("/w/repo-{i}"), "git"));
        each.collect()
    };
    let mut client = on_page(Vec2::new(1440.0, 9000.0), MAY, &folders(FOLDERS_MAX));
    answer_page(&mut client, &folders(FOLDERS_MAX), json!([]));
    assert!(client.shows("repo-127"), "{:?}", client.texts());
    assert!(client.shows("A project has at most 128 folders beside its own."));
    client.sent();
    client.click("Add folder");
    assert_eq!(sent(&mut client), []);
    // One less, and there is room again.
    client.click_named("Remove repo-0 from the project");
    change(&mut client);
}

#[test]
fn names_and_paths_show_their_hidden_characters_and_stay_whole_in_the_command() {
    let path = "/w/we ird\u{202E}txt/\u{200B}\u{5E9}\u{5DC}\u{5D5}\u{5DD}";
    let folders = [
        folder(path, "git"),
        folder("/a/same", "git"),
        folder("/b/same", "git"),
    ];
    let mut client = page(&folders);
    tells(&client, &["/a/same", "/b/same"]);
    let name = "U+200B\u{5E9}\u{5DC}\u{5D5}\u{5DD}";
    assert!(client.shows(name), "{:?}", client.texts());
    assert!(client.mentions("we irdU+202Etxt/"), "{:?}", client.texts());
    client.sent();
    client.click_named(&format!("Remove {name} from the project"));
    let (_, command) = change(&mut client);
    assert_eq!(command["untrackFolders"], json!([path]));
}

#[test]
fn a_change_by_another_client_is_read_while_the_page_is_open() {
    let mut client = page(&several());
    assert_eq!(sent(&mut client), []);
    let after = [folder("/w/new", "git")];
    list_project(&mut client, json!({"trackedFolders": tracked(&after)}));
    let (key, _) = request(&mut client, LIST);
    // The last list known stands until then.
    assert!(client.shows("web app"));
    client.answer(&key, Ok(json!({"folders": after})));
    assert!(client.shows("new") && !client.shows("web app"));
    // A project that changed otherwise has the same folders.
    let fields = json!({"title": "Shop 2", "trackedFolders": tracked(&after)});
    list_project(&mut client, fields);
    assert_eq!(sent(&mut client), []);
}

#[test]
fn a_folder_gone_from_the_disk_shows_once_the_user_is_back() {
    let mut client = page(&[folder("/w/api", "git")]);
    client.sent();
    for focused in [false, true] {
        client.harness.input_mut().focused = focused;
        client.steps(2);
    }
    let (key, _) = request(&mut client, LIST);
    client.answer(&key, Ok(json!({"folders": [folder("/w/api", "missing")]})));
    assert!(client.shows("Missing"), "{:?}", client.texts());
}

#[test]
fn a_list_that_fails_or_cannot_be_read_says_so_and_can_be_asked_again() {
    let malformed = json!({"folders": {"path": "/w/api"}});
    for answer in [Err("The disk does not answer."), Ok(malformed)] {
        let mut client = on_page(HIGH, MAY, &several());
        let (key, _) = request(&mut client, LIST);
        client.answer(&key, answer);
        assert!(
            client.mentions("Could not read the project's folders."),
            "{:?}",
            client.texts()
        );
        // Those that the project came with, without a state that nobody read.
        assert!(client.shows("web app") && !client.shows("Git repository"));
        client.click("Try again");
        let (key, _) = request(&mut client, LIST);
        client.answer(&key, Ok(json!({"folders": several()})));
        assert!(!client.mentions("Could not read"), "{:?}", client.texts());
        assert!(client.shows("Missing"));
    }
}

#[test]
fn a_state_that_this_version_does_not_know_is_shown_as_unknown() {
    let client = page(&[folder("/w/api", "submodule")]);
    assert!(
        client.shows("Unknown state: submodule"),
        "{:?}",
        client.texts()
    );
    assert!(client.has_named("Remove api from the project"));
}

#[test]
fn an_older_server_shows_nothing_and_is_asked_once() {
    let mut client = Client::new("", HIGH, Some(MAY));
    list_project(&mut client, json!({}));
    client.app().settings_scope.project = Some("p".into());
    client.sent();
    client.open(PROJECT_PAGE);
    let sent = client.sent();
    for (key, _) in requests(&sent, LIST) {
        client.answer(&key, Err(UNKNOWN_REQUEST));
    }
    for (key, _) in requests(&sent, "workspace.layoutCommands") {
        client.answer(&key, Err(UNKNOWN_REQUEST));
    }
    assert!(!client.shows("Repositories") && !client.shows("Worktree layout"));
    assert_eq!(client.toasts(), Vec::<String>::new());
    // Nor is it asked at each opening.
    client.app().settings_page = None;
    client.steps(3);
    client.open(PROJECT_PAGE);
    let sent = client.sent();
    assert_eq!(requests(&sent, LIST), [], "{sent:?}");
    assert!(!client.shows("Repositories"));
}

#[test]
fn a_connection_that_may_not_read_or_change_says_so() {
    let mut client = on_page(HIGH, &["filesystem:read"], &several());
    answer_page(&mut client, &several(), json!([]));
    assert!(client.mentions("This connection cannot change projects"));
    client.click("Add folder");
    client.click_named("Remove notes from the project");
    assert_eq!(sent(&mut client), []);

    let mut client = on_page(HIGH, &["orchestration:operate"], &several());
    let sent = client.sent();
    assert_eq!(requests(&sent, LIST), [], "{sent:?}");
    assert!(client.shows("web app"), "{:?}", client.texts());
}

#[test]
fn an_answer_of_the_last_server_changes_nothing_of_the_next_one() {
    let mut client = on_page(HIGH, MAY, &several());
    let (old, _) = request(&mut client, LIST);
    client.app().forget_server();
    let next = [folder("/n/next", "git")];
    list_project(&mut client, json!({"trackedFolders": tracked(&next)}));
    client.app().settings_scope.project = Some("p".into());
    client.steps(3);
    client.answer(&old, Ok(json!({"folders": several()})));
    assert!(!client.shows("web app"), "{:?}", client.texts());
}

#[test]
fn a_project_removed_while_its_page_is_open_is_not_asked_about_any_more() {
    let mut client = page(&several());
    client.sent();
    client.click_named("Remove notes from the project");
    let (key, _) = change(&mut client);
    let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 2,
        "projects": [], "threads": []}});
    let app = client.app();
    app.state.shell(&shell).expect("the projects load");
    client.steps(3);
    assert!(!client.shows("Repositories"), "{:?}", client.texts());
    client.answer(&key, Err("The project was removed."));
    assert_eq!(client.toasts(), ["Failed to remove folder"]);
    let sent = client.sent();
    assert_eq!(requests(&sent, LIST), [], "{sent:?}");
}

#[test]
fn a_page_at_rest_asks_and_draws_nothing() {
    let mut client = page(&several());
    client.sent();
    let rest = client.rest();
    assert!(rest > Duration::from_secs(1), "{rest:?}");
    client.pass(600.0);
    let sent = client.sent();
    assert_eq!(requests(&sent, LIST), [], "{sent:?}");
}

#[test]
fn every_control_is_reached_by_the_keyboard() {
    let mut client = page(&several());
    let mut reached = Vec::new();
    for _ in 0..40 {
        client.press(Key::Tab);
        reached.extend(client.focused());
    }
    for name in ["Add folder", "Remove web app from the project"] {
        assert!(reached.iter().any(|r| r == name), "{name}: {reached:?}");
    }
}

/// The section at the widths of a phone, a small window and a wide one.
#[test]
fn the_section_is_whole_at_every_width() {
    for width in [360.0, 720.0, 1440.0] {
        let mut client = on_page(Vec2::new(width, 1500.0), MAY, &several());
        let long = "/w/a-very-long-folder/that-goes-on/and-on/until/the-line-ends/repository";
        let mut folders = several();
        folders.push(folder(long, "git"));
        let create = json!({"kind": "create", "command": "./new.sh \u{202E}\n  --all",
            "approved": false});
        let remove = json!({"kind": "remove", "command": "./gone.sh", "approved": true});
        answer_page(&mut client, &folders, json!([create, remove]));
        client.picture("project-repositories");
        assert!(client.shows("Repositories") && client.shows("Worktree layout"));
    }
}
