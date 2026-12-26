//! Adding, moving and keeping projects, against a server that answers what the tests say.

use std::sync::mpsc::{Receiver, SyncSender};

use eframe::egui::{self, Key, Modifiers, Pos2, Rect, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use crate::app::App;
use crate::protocol::{Action, Connection, Event, Route};
use crate::ui::composer::{TurnSend, message_dispatch};
use crate::ui::palette::{Source, View};

const NEW: &str = "projects.createNew";
const LIST: &str = "filesystem.browse";
const STAND: &str = "filesystem.getMetadata";
const LOOKUP: &str = "sourceControl.lookupRepository";
const CLONE: &str = "projectClone.start";
const MOVE: &str = "threads.moveWorkspace";
const PROMOTE: &str = "projects.createFromThread";
const MUTATE: &str = "projects.mutate";
const METHODS: [&str; 8] = [NEW, LIST, STAND, LOOKUP, CLONE, MOVE, PROMOTE, MUTATE];
const AT: &str = "2026-12-01T10:00:00.000Z";
const SECRET: &str = "hunter2-Token";

/// A server of T3's v0.1.17.
fn config() -> Value {
    json!({"settings": {}, "providers": [], "newProjectsRoot": "/srv/new",
        "scratchWorkspaceRoot": "/srv/scratch",
        "environment": {"environmentId": "e", "label": "Workshop", "capabilities": {
            "projectCloneTracking": true, "projectOrganization": true,
            "threadProjectFromScratch": true, "threadWorkspaceMoves": true}}})
}

/// The server in daily use, which knows neither moves, nor pins, nor archives.
fn older() -> Value {
    let mut config = config();
    config["environment"]["capabilities"] = json!({"projectCloneTracking": true});
    config
}

fn thread(id: &str, project: &str, fields: Value) -> Value {
    let mut thread = json!({"id": id, "projectId": project, "title": format!("Thread {id}"),
        "createdAt": AT, "updatedAt": AT,
        "modelSelection": {"instanceId": "codex", "model": "gpt-5"}});
    for (key, value) in fields.as_object().expect("the thread's fields") {
        thread[key] = value.clone();
    }
    thread
}

fn missing(path: &str) -> Value {
    let error =
        format!("This thread's workspace folder no longer exists or is not a directory: {path}");
    json!({"latestRunId": "run", "status": "failed", "lastError": error})
}

fn shell() -> Value {
    let mut lost_worktree = missing("/w/demo-2");
    lost_worktree["worktreePath"] = "/w/demo-2".into();
    let mut put_away = missing("/w/demo");
    put_away["archivedAt"] = AT.into();
    json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
        "projects": [
            {"id": "demo", "title": "Demo", "workspaceRoot": "/w/demo"},
            {"id": "docs", "title": "Docs", "workspaceRoot": "/w/docs", "pinnedAt": AT},
            {"id": "old", "title": "Old site", "workspaceRoot": "/w/old", "archivedAt": AT},
            {"id": "scratch", "title": "Scratch", "workspaceRoot": "/srv/scratch"},
            {"id": "chats", "title": "Chats", "workspaceRoot": "/srv/chats"},
            {"id": "novel", "title": "Novel", "workspaceRoot": "/srv/chat-projects/novel"}],
        "threads": [
            thread("t", "demo", json!({})),
            thread("tree", "demo", json!({"worktreePath": "/w/demo-1"})),
            thread("loose", "scratch", json!({"worktreePath": "/srv/scratch/loose"})),
            thread("agent", "demo", json!({"lineage": {"parentThreadId": "t",
                "relationshipToParent": "subagent"}})),
            thread("lost", "demo", missing("/w/demo")),
            thread("lost-tree", "demo", lost_worktree),
            thread("moved", "docs", missing("/w/demo")),
            thread("put-away", "demo", put_away),
            thread("chat", "chats", json!({})),
            thread("chapter", "novel", json!({})),
            thread("loose-agent", "scratch", json!({"worktreePath": "/srv/scratch/loose",
                "lineage": {"parentThreadId": "loose", "relationshipToParent": "subagent"}})),
            thread("busy", "demo", json!({"latestRunId": "run", "activeRunId": "run",
                "status": "running", "activityRunStatus": "running"}))]}})
}

/// The client, before a server that answers what the test says.
struct Client {
    harness: Harness<'static, App>,
    actions: Receiver<Action>,
    events: SyncSender<Event>,
}

impl Client {
    fn new() -> Self {
        Self::with(Vec2::new(1440.0, 900.0), config())
    }

    fn with(size: Vec2, config: Value) -> Self {
        let mut harness = crate::app::offline_harness();
        harness.set_size(size);
        let config = json!({"type": "snapshot", "config": config});
        let app = harness.state_mut();
        app.load_offline(&config, &shell())
            .expect("the shell loads");
        let (connection, actions, events) = Connection::fake(crate::repaint(&harness.ctx));
        harness.state_mut().use_connection_for_tests(connection);
        harness.run_steps(4);
        Self {
            harness,
            actions,
            events,
        }
    }

    /// The client with a step of the palette open.
    fn at(view: View) -> Self {
        let mut client = Self::new();
        client.open(view);
        client
    }

    fn app(&mut self) -> &mut App {
        self.harness.state_mut()
    }

    fn open(&mut self, view: View) {
        self.app().toggle_palette(view);
        self.harness.run_steps(3);
    }

    /// The requests about projects since the last look: method, key and payload.
    fn requests(&mut self) -> Vec<(&'static str, String, Value)> {
        let sent = self.actions.try_iter().filter_map(|action| match action {
            Action::Request {
                key,
                method,
                payload,
            } if METHODS.contains(&method) => Some((method, key, payload)),
            _ => None,
        });
        sent.collect()
    }

    /// The only one, of `method`: its key and payload.
    #[track_caller]
    fn request(&mut self, method: &str) -> (String, Value) {
        let mut sent = self.requests();
        assert_eq!(sent.len(), 1, "{method}: {sent:?}");
        let (sent_method, key, payload) = sent.remove(0);
        assert_eq!(sent_method, method);
        (key, payload)
    }

    /// What left for the open thread since the last look.
    fn sent_to_thread(&mut self) -> Vec<String> {
        self.harness.run_steps(2);
        let sent = self.actions.try_iter().filter_map(|action| match action {
            Action::Dispatch(command) => command["type"].as_str().map(str::to_owned),
            _ => None,
        });
        sent.collect()
    }

    /// The only command to a project, without its own id: its key and payload.
    #[track_caller]
    fn command(&mut self) -> (String, Value) {
        let (key, mut payload) = self.request(MUTATE);
        let id = payload.as_object_mut().and_then(|p| p.remove("commandId"));
        let id = id.expect("the command's id");
        assert_eq!(
            key,
            format!("project-mutation:{}", id.as_str().unwrap_or(""))
        );
        (key, payload)
    }

    fn answer(&mut self, key: &str, result: Result<Value, &str>) {
        let route = Route::Rpc(key.to_owned());
        self.receive(match result {
            Ok(value) => Event::Data(route, value),
            Err(error) => Event::Failed(route, error.to_owned()),
        });
    }

    fn receive(&mut self, event: Event) {
        self.events.send(event).expect("the client listens");
        self.harness.run_steps(3);
    }

    /// Answers the only request, a listing of `folder`, which the server knows as `whole`.
    #[track_caller]
    fn list(&mut self, folder: &str, whole: &str, names: &[&str]) {
        let (key, payload) = self.request(LIST);
        assert_eq!(payload, json!({"partialPath": folder}));
        self.answer(&key, Ok(folders(whole, names)));
        if names.is_empty() {
            self.look(folder, json!({"kind": "directory"}));
        }
    }

    /// Answers the only request, a listing of the folder `path` which the last one did not name:
    /// it fails, and the server says that `what` stands there.
    #[track_caller]
    fn stands(&mut self, path: &str, what: Value) {
        let (key, payload) = self.request(LIST);
        assert_eq!(payload, json!({"partialPath": path}));
        self.answer(&key, Err("Failed to browse."));
        self.look(path, what);
    }

    /// Answers that nothing stands at the path typed, if it is asked.
    fn settle(&mut self) {
        for (_, key, payload) in self.requests() {
            assert!(payload["partialPath"].is_string(), "{payload}");
            self.answer(&key, Err("Failed to browse."));
        }
        for (_, key, payload) in self.requests() {
            assert!(payload["paths"].is_array(), "{payload}");
            self.answer(&key, Ok(nothing()));
        }
    }

    /// Answers the only request, about what stands at `path`.
    #[track_caller]
    fn look(&mut self, path: &str, what: Value) {
        let (key, payload) = self.request(STAND);
        assert_eq!(payload, json!({"paths": [path]}));
        self.answer(&key, Ok(json!({"entries": [what]})));
    }

    fn lose_connection(&mut self) {
        self.receive(Event::Disconnected("The server closed".into()));
        assert!(!self.harness.state().connected());
    }

    fn reconnect(&mut self) {
        let (connection, actions, events) = Connection::fake(crate::repaint(&self.harness.ctx));
        self.app().use_connection_for_tests(connection);
        (self.actions, self.events) = (actions, events);
        self.harness.run_steps(3);
    }

    /// The text on screen, from the top down.
    fn texts(&self) -> Vec<(String, Rect)> {
        let shapes = &self.harness.output().shapes;
        let texts = shapes.iter().filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => {
                // Not what is cut.
                let rows = text.galley.rows.iter();
                let drawn = rows.map(|row| match row.ends_with_newline {
                    true => row.text() + "\n",
                    false => row.text(),
                });
                let rect = text.galley.rect.translate(text.pos.to_vec2());
                Some((drawn.collect::<String>(), rect))
            }
            _ => None,
        });
        texts.filter(|(text, _)| !text.is_empty()).collect()
    }

    fn shows(&self, wanted: &str) -> bool {
        self.texts().iter().any(|(text, _)| text == wanted)
    }

    fn mentions(&self, part: &str) -> bool {
        self.texts().iter().any(|(text, _)| text.contains(part))
    }

    #[track_caller]
    fn assert_shows(&self, wanted: &[&str]) {
        for text in wanted {
            assert!(self.shows(text), "no {text}: {:?}", self.texts());
        }
    }

    fn click_at(&mut self, pos: Pos2) {
        self.harness.event(egui::Event::PointerMoved(pos));
        self.harness.run_steps(1);
        for pressed in [true, false] {
            self.harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
        self.harness.run_steps(3);
    }

    /// Clicks the words `label`, the last drawn: a dialog's come after the page's.
    #[track_caller]
    fn click(&mut self, label: &str) {
        let texts = self.texts();
        let found = texts.iter().rfind(|(text, _)| text == label);
        let (_, rect) = found.unwrap_or_else(|| panic!("no {label}: {texts:?}"));
        self.click_at(rect.center());
    }

    /// Clicks what a screen reader calls `name`.
    fn click_icon(&mut self, name: &str) {
        self.harness.get_by_label(name).click();
        self.harness.run_steps(3);
    }

    fn has_icon(&self, name: &str) -> bool {
        self.harness.query_by_label(name).is_some()
    }

    fn press(&mut self, key: Key) {
        self.harness.key_press(key);
        self.harness.run_steps(3);
    }

    /// Presses `key` without letting it go. Again, it is the system that repeats it.
    fn hold(&mut self, key: Key) {
        self.key(key, true);
    }

    fn let_go(&mut self, key: Key) {
        self.key(key, false);
    }

    fn key(&mut self, key: Key, pressed: bool) {
        self.harness.event(egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        self.harness.run_steps(3);
    }

    /// Goes with Tab to the control under the words `label`, the last drawn.
    #[track_caller]
    fn tab_to(&mut self, label: &str) {
        for _ in 0..100 {
            self.press(Key::Tab);
            let texts = self.texts();
            let found = texts.iter().rfind(|(text, _)| text == label);
            let Some((_, words)) = found else {
                continue;
            };
            let ctx = &self.harness.ctx;
            let focused = ctx.memory(|memory| memory.focused());
            let control = focused.and_then(|id| ctx.read_response(id));
            if control.is_some_and(|control| control.rect.contains(words.center())) {
                return;
            }
        }
        panic!("Tab does not reach {label}: {:?}", self.texts());
    }

    /// Types `text` in the field that has the keyboard, in place of what it holds.
    fn fill(&mut self, text: &str) {
        self.harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
        self.harness.run_steps(1);
        self.harness.event(egui::Event::Text(text.to_owned()));
        self.harness.run_steps(3);
    }

    fn query(&self) -> &str {
        &self.harness.state().palette.query
    }

    fn toasts(&self) -> Vec<&str> {
        self.harness.state().toasts.titles()
    }

    /// The project of the draft on screen.
    fn draft(&self) -> Option<&str> {
        self.harness.state().draft_project_id.as_deref()
    }

    fn select(&mut self, thread: &str) {
        self.app().select_thread(Some(thread.to_owned()));
        self.harness.run_steps(3);
    }

    /// Opens the menu of `thread` and clicks `label` in it.
    fn choose(&mut self, thread: &str, label: &str) {
        self.menu(thread);
        self.click(label);
    }

    fn menu(&mut self, thread: &str) {
        let at = Pos2::new(300.0, 100.0);
        self.app().open_thread_menu(thread, at);
        self.harness.run_steps(3);
    }
}

fn folders(whole: &str, names: &[&str]) -> Value {
    let entries: Vec<Value> = names
        .iter()
        .map(|name| json!({"name": name, "fullPath": format!("{whole}/{name}")}))
        .collect();
    json!({"parentPath": whole, "entries": entries})
}

#[test]
fn a_new_project_is_made_from_its_name() {
    let mut client = Client::at(View::Root);
    client.click("New project");
    client.assert_shows(&["Project name", "Goes in /srv/new", "Add existing project"]);
    client.press(Key::Enter);
    assert!(client.requests().is_empty(), "it has no name");
    client.fill(" My App ");
    client.assert_shows(&["My App", "Creates /srv/new/my-app", "Create"]);
    client.press(Key::Enter);
    let (key, payload) = client.request(NEW);
    assert_eq!(payload, json!({"name": "My App"}));
    client.assert_shows(&["Creating"]);
    client.press(Key::Enter);
    assert!(client.requests().is_empty(), "it is being made");

    client.answer(&key, Err("The folder cannot be written."));
    assert_eq!(client.toasts(), ["Could not create the project"]);
    assert!(client.mentions("The folder cannot be written."));
    // It stays, to try again.
    client.click("Create");
    let (key, _) = client.request(NEW);
    client.answer(
        &key,
        Ok(json!({"projectId": "docs", "workspaceRoot": "/srv/new/my-app"})),
    );
    assert_eq!(client.toasts()[1..], ["Created My App"]);
    assert!(client.mentions("/srv/new/my-app"));
    assert_eq!(client.draft(), Some("docs"));
    assert!(!client.harness.state().palette.open);

    // From the settings, which it leaves.
    client.app().open_project_settings("demo");
    client.open(View::NewProject);
    client.fill("Notes");
    client.press(Key::Enter);
    let (key, _) = client.request(NEW);
    client.answer(&key, Ok(json!({"projectId": "docs"})));
    assert_eq!(client.app().settings_page, None);
}

#[test]
fn a_new_project_says_what_went_wrong_and_opens_only_where_it_was_asked_for() {
    let mut client = Client::at(View::NewProject);
    client.fill("app");
    client.press(Key::Enter);
    let (key, _) = client.request(NEW);
    client.press(Key::Escape);
    client.select("t");
    let made = json!({"projectId": "docs", "workspaceRoot": "/srv/new/app",
        "commitError": "No name to commit with."});
    client.answer(&key, Ok(made));
    assert_eq!(client.toasts(), ["Created app without a first commit"]);
    assert!(client.mentions("No name to commit with. The project is in /srv/new/app."));
    assert_eq!(client.app().selected_thread_id(), Some("t"));
    assert_eq!(client.draft(), None);

    client.open(View::NewProject);
    client.fill("app");
    client.press(Key::Enter);
    let (key, _) = client.request(NEW);
    client.answer(&key, Ok(json!({"project": 4})));
    assert!(client.mentions("The server's answer could not be read."));

    // Leaving the step and coming back to it: the first answer is not the second's.
    client.press(Key::Enter);
    let (first, _) = client.request(NEW);
    client.press(Key::Escape);
    client.open(View::NewProject);
    client.fill("other");
    client.press(Key::Enter);
    client.answer(&first, Err("Too late."));
    client.assert_shows(&["Creating"]);
}

#[test]
fn a_held_backspace_does_not_leave_the_step_it_empties() {
    let mut client = Client::at(View::AddProject);
    client.click("New project");
    client.fill("ab");
    for _ in 0..4 {
        client.hold(Key::Backspace);
    }
    assert_eq!(client.query(), "");
    client.assert_shows(&["Project name"]);
    client.let_go(Key::Backspace);
    client.hold(Key::Backspace);
    client.assert_shows(&["Sources"]);
}

#[test]
fn a_folder_of_the_server_is_walked_then_added() {
    let mut client = Client::at(View::AddProject);
    client.click("Local folder");
    client.assert_shows(&["Loading folders...", "Add"]);
    client.list("~/", "/home/me", &["Desktop", "work", ".hidden"]);
    client.assert_shows(&["Desktop", "work"]);
    assert!(!client.shows(".hidden") && !client.shows(".."));
    client.click("work");
    assert_eq!(client.query(), "~/work/");
    client.list("~/work/", "/home/me/work", &["app-one", "app-two", "bank"]);
    client.assert_shows(&["..", "app-one", "bank"]);
    // What is typed narrows the list, which is not asked for again.
    client.fill("~/work/ap");
    client.stands("~/work/ap/", Value::Null);
    assert!(client.shows("app-two") && !client.shows("bank") && !client.shows(".."));
    client.assert_shows(&["Create & Add"]);
    client.fill("~/work/b");
    client.requests();
    client.press(Key::Tab);
    assert_eq!(client.query(), "~/work/bank/");
    client.list("~/work/bank/", "/home/me/work/bank", &[]);
    client.assert_shows(&["Add"]);
    client.click("..");
    assert_eq!(client.query(), "~/work/");
    // Enter opens the folder that the arrows are on, and adds the one typed otherwise.
    client.fill("~/work/app");
    client.press(Key::ArrowDown);
    client.press(Key::ArrowDown);
    client.requests();
    client.press(Key::Enter);
    assert_eq!(client.query(), "~/work/app-two/");
    client.list("~/work/app-two/", "/home/me/work/app-two", &[]);
    client.fill("~/work/a");
    client.press(Key::Tab);
    assert_eq!(client.query(), "~/work/app-");
    client.requests();
    client.fill("~/work/app-one");
    client.press(Key::Enter);
    let (key, payload) = client.command();
    let id = payload["projectId"].as_str().expect("an id").to_owned();
    assert_eq!(
        payload,
        json!({"type": "project.create", "projectId": id, "title": "app-one",
            "workspaceRoot": "/home/me/work/app-one", "createWorkspaceRootIfMissing": false,
            "defaultModelSelection": null})
    );
    assert_eq!(client.draft(), Some(id.as_str()));
    client.answer(&key, Err("This folder cannot be read."));
    assert_eq!(client.toasts(), ["Failed to add project"]);
    assert!(client.app().pending_commands.is_empty());
}

#[test]
fn a_folder_typed_is_made_when_it_is_missing() {
    let mut client = Client::at(View::Browse);
    client.requests();
    client.fill("/w/none/app");
    let (key, _) = client.request(LIST);
    client.answer(&key, Err("Failed to browse filesystem path '/w/none/'."));
    // The error does not say why: the server is asked what stands there.
    let (key, payload) = client.request(STAND);
    assert_eq!(payload, json!({"paths": ["/w/none/"]}));
    client.answer(&key, Ok(json!({"entries": [null]})));
    client.assert_shows(&[
        "Create & Add",
        "Press Enter to create this folder and add it as a project.",
    ]);
    client.press(Key::Enter);
    let (_, payload) = client.command();
    assert_eq!(payload["workspaceRoot"], "/w/none/app");

    // One that cannot be read is not said to be missing.
    client.open(View::Browse);
    client.requests();
    client.fill("/root/app");
    let (key, _) = client.request(LIST);
    client.answer(&key, Err("Failed to browse filesystem path '/root/'."));
    let (key, _) = client.request(STAND);
    client.answer(&key, Ok(json!({"entries": [{"kind": "directory"}]})));
    client.assert_shows(&["Could not read this folder", "Add"]);
    client.click("Could not read this folder");
    assert_eq!(client.request(LIST).1, json!({"partialPath": "/root/"}));

    client.fill("projects/app");
    client.assert_shows(&["Enter a folder's path, such as ~/projects/my-app."]);
    client.press(Key::Enter);
    assert!(client.requests().is_empty());
    // A relative one starts at the open project.
    client.fill("./app");
    client.list("/w/demo/", "/w/demo", &["app"]);
    client.press(Key::Enter);
    let (_, payload) = client.command();
    assert_eq!(payload["workspaceRoot"], "/w/demo/app");
}

#[test]
fn a_folder_that_is_a_project_opens_it() {
    let mut client = Client::at(View::Browse);
    client.list("~/", "/w", &["docs"]);
    client.fill("~/docs");
    client.press(Key::Enter);
    assert!(client.requests().is_empty(), "it is a project already");
    assert_eq!(client.draft(), Some("docs"));
}

/// Opens the last step of a clone of `address`, whose base folder has `names`. Nothing stands at
/// the clone's own otherwise.
fn cloning(address: &str, names: &[&str]) -> Client {
    let mut client = Client::at(View::Repository(Source::Url));
    client.fill(address);
    client.press(Key::Enter);
    client.list("~/", "/home/me", names);
    client.settle();
    client
}

#[test]
fn a_repository_is_cloned_where_it_is_told() {
    let mut client = Client::at(View::AddProject);
    client.click("Git URL");
    client.assert_shows(&[
        "Enter Git clone URL",
        "Enter a Git clone URL and press Enter to continue.",
    ]);
    client.fill("https://git.example.com/team/tool.git");
    client.click("Continue");
    assert_eq!(client.query(), "~/tool");
    client.list("~/", "/home/me", &["src", "tool"]);
    client.assert_shows(&[
        "https://git.example.com/team/tool.git",
        "Select where to clone",
        "This folder exists already: the clone starts only if it is empty.",
        "Cancelling the clone deletes what it has downloaded.",
        "Clone",
    ]);
    // The clone's own folder stays at the end of the path.
    client.click("src");
    assert_eq!(client.query(), "~/src/tool");
    client.list("~/src/", "/home/me/src", &[]);
    client.stands("~/src/tool/", Value::Null);
    client.assert_shows(&["Create & Clone"]);
    client.click("..");
    assert_eq!(client.query(), "~/tool");
    client.click("src");
    client.press(Key::Enter);
    let (key, mut payload) = client.request(CLONE);
    let id = payload["projectId"].take();
    assert_eq!(id.as_str().map(str::len), Some(36));
    assert!(payload["createdAt"].take().is_string());
    assert_eq!(
        payload,
        json!({"projectId": null, "createdAt": null, "title": "tool",
            "remoteUrl": "https://git.example.com/team/tool.git",
            "destinationPath": "~/src/tool"})
    );
    client.assert_shows(&["Cloning"]);
    let refusal = "Destination path already exists and is not empty.";
    client.answer(&key, Err(refusal));
    assert_eq!(client.toasts(), ["Clone failed"]);
    assert!(client.mentions(refusal));
    client.press(Key::Enter);
    let (key, _) = client.request(CLONE);
    // The project that had this folder already.
    client.answer(
        &key,
        Ok(json!({"projectId": "docs", "cwd": "/home/me/src/tool"})),
    );
    assert_eq!(client.draft(), Some("docs"));
}

#[test]
fn an_address_never_shows_the_password_it_holds() {
    let address = format!("https://me:{SECRET}@git.example.com/team/tool.git");
    let mut client = cloning(&address, &[]);
    let hidden = |client: &mut Client, when: &str| {
        let shown = client.mentions(SECRET);
        assert!(!shown, "{when}: {:?}", client.texts());
        let app = client.app();
        assert!(!app.palette.query.contains(SECRET), "{when}");
        assert!(!app.browse.keys().any(|key| key.contains(SECRET)), "{when}");
        assert!(
            !app.toasts
                .titles()
                .iter()
                .any(|title| title.contains(SECRET))
        );
    };
    hidden(&mut client, "where to clone");
    client.assert_shows(&["https://git.example.com/team/tool.git"]);
    assert!(client.mentions("may hold a password or a token"));
    // Neither by undoing, nor by going back.
    client
        .harness
        .key_press_modifiers(Modifiers::COMMAND, Key::Z);
    client.harness.run_steps(2);
    hidden(&mut client, "undone");
    client.fill("~/tool");
    client.press(Key::Enter);
    let (key, payload) = client.request(CLONE);
    assert_eq!(payload["remoteUrl"], address.as_str());
    assert_eq!(payload["destinationPath"], "~/tool");
    let refusal = format!("fatal: could not read from '{address}/' ({SECRET})");
    client.answer(&key, Err(&refusal));
    assert_eq!(client.toasts(), ["Clone failed"]);
    assert!(
        client.mentions("could not read from"),
        "{:?}",
        client.texts()
    );
    hidden(&mut client, "refused");
    client.press(Key::Enter);
    let (key, _) = client.request(CLONE);
    client
        .harness
        .key_press_modifiers(Modifiers::COMMAND, Key::A);
    client.press(Key::Backspace);
    assert_eq!(client.query(), "");
    client.press(Key::Backspace);
    // The clone goes on, and this step does not wait for it.
    client.assert_shows(&["Enter Git clone URL", "Continue"]);
    client.answer(&key, Ok(json!({"projectId": "docs"})));
    client.assert_shows(&["Enter Git clone URL"]);
    hidden(&mut client, "back");
    client
        .harness
        .key_press_modifiers(Modifiers::COMMAND, Key::Z);
    client.harness.run_steps(2);
    hidden(&mut client, "back, undone");

    // The progress of a clone, from a server that would not clean it.
    let failed = json!([{"projectId": "docs", "phase": "failed", "remoteUrl": address,
        "error": refusal}]);
    client.answer("project-clones", Ok(failed));
    let clones = format!("{:?}", client.app().clones);
    assert!(clones.contains("could not read"), "{clones}");
    assert!(!clones.contains(&format!("me:{SECRET}")), "{clones}");
    client.answer("clone-action:retry", Err(&format!("No {address}")));
    assert!(client.mentions("No https://git.example.com/team/tool.git"));
    hidden(&mut client, "retried");
}

#[test]
fn a_badly_written_address_hides_its_password_too() {
    for address in [
        "git clone https://me:SECRET@h.example/a/b.git",
        "https://mirror.example/https://me:SECRET@h.example/a/b.git",
        "https:/me:SECRET@h.example/a/b.git",
        "url=https://me:SECRET@h.example/a/b.git",
        "https://me:12/SECRET@h.example/a/b.git",
        "https://h.example/a/b.git#access_token=SECRET",
        "git@h.example:a/b.git?token=SECRET",
    ] {
        let mut client = cloning(&address.replace("SECRET", SECRET), &[]);
        assert_eq!(client.query(), "~/b", "{address}");
        assert!(
            client.mentions("may hold a password or a token"),
            "{address}"
        );
        assert!(
            client.mentions("h.example"),
            "{address}: {:?}",
            client.texts()
        );
        assert!(!client.mentions(SECRET), "{address}: {:?}", client.texts());
        client.press(Key::Enter);
        let (key, payload) = client.request(CLONE);
        // The server gets it whole: git says what is wrong with it.
        let sent = payload["remoteUrl"].as_str().expect("an address");
        assert!(address.ends_with(&sent.replace(SECRET, "SECRET")), "{sent}");
        client.answer(&key, Err(&format!("fatal: '{sent}' does not exist")));
        assert_eq!(client.toasts(), ["Clone failed"]);
        assert!(!client.mentions(SECRET), "{address}: {:?}", client.texts());
    }
    // An ordinary one is shown whole, without a warning.
    let client = cloning("git@github.com:me/x.git", &[]);
    client.assert_shows(&["git@github.com:me/x.git"]);
    assert!(!client.mentions("may hold"));
}

#[test]
fn what_is_typed_of_an_address_cannot_be_undone_to() {
    let mut client = Client::at(View::Repository(Source::Url));
    client.fill(&format!("https://me:{SECRET}@git.example.com/a"));
    client.fill("https://git.example.com/a");
    client
        .harness
        .key_press_modifiers(Modifiers::COMMAND, Key::Z);
    client.harness.run_steps(2);
    assert_eq!(client.query(), "https://git.example.com/a");
}

#[test]
fn a_repository_of_github_is_looked_up_first() {
    let mut client = Client::at(View::Repository(Source::GitHub));
    client.assert_shows(&["Enter GitHub repository (owner/repo)"]);
    client.fill("owner/");
    client.press(Key::Enter);
    assert!(client.requests().is_empty());
    assert_eq!(client.toasts(), ["Repository name incomplete"]);
    client.fill(" owner/tool ");
    client.click("Lookup");
    let (key, payload) = client.request(LOOKUP);
    assert_eq!(
        payload,
        json!({"provider": "github", "repository": "owner/tool"})
    );
    client.assert_shows(&["Working"]);
    client.answer(&key, Err("Not found."));
    assert_eq!(client.toasts()[1..], ["Repository lookup failed"]);
    client.press(Key::Enter);
    let (key, _) = client.request(LOOKUP);
    client.answer(&key, Ok(json!({"nameWithOwner": "owner/tool"})));
    assert!(client.mentions("The server's answer could not be read."));
    // An address typed there may hold a token too.
    client.fill(&format!("https://{SECRET}@github.com/owner/tool"));
    client.press(Key::Enter);
    let (key, _) = client.request(LOOKUP);
    client.answer(&key, Err(&format!("Nothing for {SECRET}.")));
    assert!(client.mentions("Nothing for"));
    let shown = client.texts().into_iter().map(|(text, _)| text);
    // The field is the only place that has it, for as long as it is typed there.
    assert_eq!(shown.filter(|text| text.contains(SECRET)).count(), 1);
    client.fill("owner/tool");
    client.press(Key::Enter);
    let (key, _) = client.request(LOOKUP);
    let found = json!({"provider": "github", "nameWithOwner": "Owner/Tool",
        "url": "https://github.com/Owner/Tool", "sshUrl": "git@github.com:Owner/Tool.git"});
    client.answer(&key, Ok(found.clone()));
    assert_eq!(client.query(), "~/Tool");
    client.assert_shows(&["Owner/Tool", "https://github.com/Owner/Tool"]);
    client.list("~/", "/home/me", &["Tool"]);
    client.press(Key::Enter);
    let (_, payload) = client.request(CLONE);
    assert_eq!(payload["remoteUrl"], "https://github.com/Owner/Tool");

    // An answer that comes once the step is left opens nothing.
    client.press(Key::Escape);
    client.open(View::Repository(Source::GitHub));
    client.fill("owner/tool");
    client.press(Key::Enter);
    let (key, _) = client.request(LOOKUP);
    client.press(Key::Escape);
    client.open(View::NewProject);
    client.answer(&key, Ok(found));
    client.assert_shows(&["Project name"]);
}

#[test]
fn the_sources_are_those_the_server_has() {
    let sources = |config: Value, found: Option<Result<Value, String>>| {
        let mut client = Client::with(Vec2::new(1440.0, 900.0), config);
        client.app().discovery.result = found;
        client.open(View::AddProject);
        client
    };
    let ready = json!({"sourceControlProviders": [{"kind": "github", "label": "GitHub",
        "status": "available", "auth": {"status": "authenticated"}}]});
    let client = sources(config(), Some(Ok(ready)));
    client.assert_shows(&[
        "New project",
        "Local folder",
        "Git URL",
        "GitHub repository",
        "Clone GitHub owner/repo",
    ]);

    let mut client = sources(config(), Some(Ok(json!({"sourceControlProviders": []}))));
    client.assert_shows(&["Setup Required"]);
    client.click("GitHub repository");
    let page = client.app().settings_page;
    assert_eq!(page, Some(crate::ui::settings::SOURCE_CONTROL_PAGE));

    let mut hidden = config();
    hidden["settings"] = json!({"offeredSourceControlProviders": {"github": false}});
    let client = sources(hidden, None);
    assert!(client.shows("Git URL") && !client.shows("GitHub repository"));

    // A server that cannot do it is not asked to.
    let mut oldest = older();
    oldest["environment"]["capabilities"] = json!({});
    oldest["newProjectsRoot"] = Value::Null;
    let mut client = sources(oldest, None);
    client.assert_shows(&["Local folder"]);
    for absent in ["New project", "Git URL", "GitHub repository"] {
        assert!(!client.shows(absent), "{absent}");
    }
    client.press(Key::Escape);
    client.open(View::Root);
    assert!(client.shows("Add project") && !client.shows("New project"));
}

#[test]
fn a_connection_that_drops_ends_what_was_asked() {
    let mut client = Client::at(View::NewProject);
    client.fill("app");
    client.press(Key::Enter);
    client.lose_connection();
    assert!(client.toasts().contains(&"Could not create the project"));
    assert!(client.mentions("Look at your projects before trying again."));
    client.assert_shows(&["The server is not connected."]);
    let before = client.toasts().len();
    client.press(Key::Enter);
    client.assert_shows(&["Create"]);
    assert_eq!(client.toasts().len(), before, "nothing is asked");
    client.reconnect();
    client.press(Key::Enter);
    client.request(NEW);

    // Folders are read again once there is a connection.
    client.press(Key::Escape);
    client.open(View::Browse);
    client.request(LIST);
    client.lose_connection();
    assert!(!client.shows("Loading folders..."));
    client.reconnect();
    client.list("~/", "/home/me", &["work"]);
    client.assert_shows(&["work"]);
}

#[test]
fn another_server_gets_nothing_of_the_first() {
    let mut client = cloning(&format!("https://me:{SECRET}@git.example.com/a/tool"), &[]);
    client.press(Key::Enter);
    let (key, _) = client.request(CLONE);
    let running = json!([{"projectId": "docs", "phase": "running"}]);
    client.answer("project-clones", Ok(running));
    assert!(!client.app().clones.is_empty());
    client.app().ask_to_move("t", false);
    let app = client.app();
    app.forget_server();
    assert!(!app.palette.open && app.projects.moving.is_none() && app.browse.is_empty());
    assert!(app.clones.is_empty() && !app.clones_streaming);
    let config = json!({"type": "snapshot", "config": config()});
    app.load_offline(&config, &shell()).expect("the next one");
    client.harness.run_steps(3);
    let draft = client.draft().map(str::to_owned);
    assert_ne!(draft.as_deref(), Some("docs"));
    // An answer of the first server, still on its way.
    client.answer(&key, Ok(json!({"projectId": "docs"})));
    assert_eq!(client.draft().map(str::to_owned), draft);
    client.open(View::NewProject);
    client.fill("app");
    client.press(Key::Enter);
    let (next, _) = client.request(NEW);
    assert_ne!(next, key, "its number is not given twice");
}

#[test]
fn a_thread_moves_to_another_project() {
    let mut client = Client::new();
    client.choose("t", "Move to project…");
    client.assert_shows(&[
        "Move thread to project",
        "The conversation stays with the thread. Files stay in their current folder.",
        "Current folder",
        "/w/demo",
        "Docs",
        "/w/docs",
        "No project",
        "Another folder…",
        "Move thread",
    ]);
    for absent in [
        "Old site",
        "/srv/scratch",
        "/srv/chats",
        "/srv/chat-projects/novel",
    ] {
        assert!(!client.shows(absent), "{absent}");
    }
    // It is in this project already.
    let texts = client.texts();
    assert_eq!(
        texts.iter().filter(|(text, _)| text == "/w/demo").count(),
        1
    );
    client.press(Key::Enter);
    client.click("Move thread");
    assert!(client.requests().is_empty(), "no place is chosen");
    client.fill("DOC");
    assert!(client.shows("Docs") && !client.shows("No project"));
    client.fill("nowhere");
    client.assert_shows(&["No matching projects."]);
    client.press(Key::Escape);
    client.click("Docs");
    client.click("Move thread");
    let (key, payload) = client.request(MOVE);
    assert_eq!(
        payload,
        json!({"threadId": "t", "target": {"type": "project", "projectId": "docs"}})
    );
    client.assert_shows(&["Saving…"]);
    client.press(Key::Escape);
    client.press(Key::Enter);
    assert!(client.requests().is_empty(), "it is moving");
    client.answer(&key, Err("The thread is still working."));
    client.assert_shows(&["The thread is still working.", "Move thread"]);
    assert!(client.toasts().is_empty());
    client.press(Key::Enter);
    let (key, _) = client.request(MOVE);
    client.answer(&key, Err(" "));
    client.assert_shows(&["Could not change the workspace."]);
    client.press(Key::Enter);
    let (key, _) = client.request(MOVE);
    client.answer(&key, Ok(json!({})));
    assert_eq!(client.toasts(), ["Thread workspace updated"]);
    assert!(!client.shows("Move thread to project"));
}

#[test]
fn a_thread_moves_to_no_project_or_to_a_folder() {
    let mut client = Client::new();
    client.choose("t", "Move to project…");
    // The keyboard goes through the places; no project comes just before the folders.
    client.press(Key::ArrowUp);
    client.press(Key::ArrowUp);
    client.press(Key::Enter);
    let (key, payload) = client.request(MOVE);
    assert_eq!(
        payload,
        json!({"threadId": "t", "target": {"type": "scratch"}})
    );
    client.lose_connection();
    assert!(client.mentions("Look at your projects before trying again."));
    client.reconnect();
    client.requests();
    client.answer(&key, Ok(json!({})));
    assert!(!client.toasts().contains(&"Thread workspace updated"));

    client.click("Another folder…");
    assert!(client.app().projects.moving.is_none());
    client.list("~/", "/home/me", &["work"]);
    client.assert_shows(&[
        "Use folder",
        "This thread will work in the folder you choose. No file is moved.",
    ]);
    client.fill("~/none");
    client.stands("~/none/", Value::Null);
    client.assert_shows(&["This folder does not exist."]);
    client.press(Key::Enter);
    assert!(client.requests().is_empty());
    client.fill("~/work");
    client.press(Key::Enter);
    let (key, payload) = client.request(MOVE);
    assert_eq!(
        payload,
        json!({"threadId": "t", "target": {"type": "directory", "path": "/home/me/work"}})
    );
    client.answer(&key, Err("This folder is another thread's."));
    client.assert_shows(&["This folder is another thread's.", "Use folder"]);
    client.press(Key::Enter);
    let (key, _) = client.request(MOVE);
    client.press(Key::Escape);
    assert!(!client.harness.state().palette.open);
    client.answer(&key, Err(" "));
    assert!(client.toasts().contains(&"Could not change the workspace."));

    // Back in its own project, from a worktree of it.
    client.choose("tree", "Move to project…");
    client.click("Demo");
    client.click("Move thread");
    let (_, payload) = client.request(MOVE);
    assert_eq!(
        payload["target"],
        json!({"type": "project", "projectId": "demo"})
    );
}

#[test]
fn only_a_thread_that_can_move_is_offered_to() {
    let items = |config: Value, thread: &str| {
        let mut client = Client::with(Vec2::new(1440.0, 900.0), config);
        client.menu(thread);
        assert!(client.shows("Rename thread"), "{:?}", client.texts());
        (
            client.shows("Move to project…"),
            client.shows("Turn into project"),
        )
    };
    assert_eq!(items(config(), "t"), (true, false));
    assert_eq!(items(config(), "tree"), (true, false));
    assert_eq!(items(config(), "loose"), (true, true));
    assert_eq!(items(config(), "agent"), (false, false));
    assert_eq!(items(config(), "loose-agent"), (false, false));
    // A chat stays in its space, that of its project included.
    assert_eq!(items(config(), "chat"), (false, false));
    assert_eq!(items(config(), "chapter"), (false, false));
    assert_eq!(items(older(), "loose"), (false, false));

    let mut client = Client::new();
    client.choose("busy", "Move to project…");
    assert!(client.app().projects.moving.is_none(), "it is working");

    let mut client = Client::new();
    client.choose("loose", "Move to project…");
    client.assert_shows(&["Move thread to project", "/w/docs"]);
    assert!(!client.shows("No project"), "it has none");
    // Deleted meanwhile, from another client.
    let removed = json!({"kind": "thread.removed", "sequence": 2, "threadId": "loose"});
    client.app().load_offline_shell(&removed).expect("the item");
    client.harness.run_steps(3);
    assert!(!client.shows("Move thread to project"));
    assert!(client.app().projects.moving.is_none());
}

#[test]
fn a_thread_without_a_project_becomes_one() {
    let mut client = Client::new();
    client.choose("loose", "Turn into project");
    let (key, payload) = client.request(PROMOTE);
    assert_eq!(payload, json!({"threadId": "loose"}));
    client.answer(&key, Err("Finish or stop it first."));
    assert_eq!(client.toasts(), ["Could not turn thread into a project"]);
    assert!(client.mentions("Finish or stop it first."));
    client.choose("loose", "Turn into project");
    let (key, _) = client.request(PROMOTE);
    client.answer(&key, Ok(json!({"projectId": "new"})));
    assert_eq!(client.toasts()[1..], ["Project created"]);
}

#[test]
fn a_thread_whose_folder_is_gone_gets_another() {
    let mut client = Client::new();
    client.select("lost");
    client.assert_shows(&[
        "Workspace folder missing",
        "/w/demo",
        "Change project folder",
        "Continue without project",
        "Checking…",
    ]);
    let (key, payload) = client.request(STAND);
    assert_eq!(payload, json!({"paths": ["/w/demo"]}));
    client.answer(&key, Ok(json!({"entries": [null]})));
    assert!(client.requests().is_empty(), "it is asked once");
    client.click("Change project folder");
    client.requests();
    client.assert_shows(&["This project will use the folder you choose. No file is moved."]);
    client.fill("/w/found/");
    client.list("/w/found/", "/w/found", &[]);
    client.press(Key::Enter);
    let (key, payload) = client.request(MOVE);
    assert_eq!(
        payload,
        json!({"threadId": "lost", "target": {"type": "project-directory", "path": "/w/found"}})
    );
    client.answer(&key, Ok(json!({})));
    assert_eq!(client.toasts(), ["Project folder updated"]);

    client.click("Continue without project");
    client.assert_shows(&[
        "This thread will continue in an empty folder. Its conversation stays here.",
    ]);
    client.click("Continue");
    let (key, payload) = client.request(MOVE);
    assert_eq!(payload["target"], json!({"type": "scratch"}));
    client.answer(&key, Ok(json!({})));

    // The user made it again.
    client.click("Check again");
    let (key, _) = client.request(STAND);
    client.answer(&key, Ok(json!({"entries": [{"kind": "directory"}]})));
    assert!(!client.shows("Workspace folder missing"));

    // A worktree of the thread alone.
    client.select("lost-tree");
    let (key, _) = client.request(STAND);
    client.assert_shows(&["Choose folder"]);
    // Nobody can tell: the run's own error shows.
    client.answer(&key, Err("Not allowed."));
    assert!(!client.shows("Workspace folder missing"));
    assert!(client.mentions("no longer exists or is not a directory"));
    // Its thread has another folder since.
    client.select("moved");
    assert!(!client.shows("Workspace folder missing"));
    assert!(client.requests().is_empty());

    let mut client = Client::with(Vec2::new(1440.0, 900.0), older());
    client.select("lost");
    client.assert_shows(&["Workspace folder missing", "Checking…"]);
    assert!(!client.shows("Change project folder"));
    assert!(!client.shows("Continue without project"));
}

#[test]
fn a_project_is_pinned_and_archived_on_its_page() {
    let mut client = Client::new();
    client.app().open_project_settings("demo");
    client.harness.run_steps(3);
    client.assert_shows(&[
        "Pinned projects come first in project pickers.",
        "Hides the project from project pickers. Threads and files are kept.",
    ]);
    let pin = client.texts().into_iter().find(|(text, _)| text == "Pin");
    let line = pin.expect("the row").1.center().y;
    // The switch at the end of its row.
    client.click_at(Pos2::new(256.0 + 592.0 + 424.0 - 31.0, line + 10.0));
    let (key, payload) = client.command();
    let pin = json!({"type": "project.update", "projectId": "demo", "pinned": true});
    assert_eq!(payload, pin);
    client.answer(&key, Err("No."));
    assert_eq!(client.toasts(), ["Failed to pin project"]);
    let words = client.texts().into_iter();
    let archive = words.filter(|(text, _)| text == "Archive");
    let archive = archive.map(|(_, rect)| rect.center());
    let button = archive.max_by(|a, b| a.x.total_cmp(&b.x));
    client.click_at(button.expect("the button, after its label and the menu's page"));
    let (key, payload) = client.command();
    let archive = json!({"type": "project.update", "projectId": "demo", "archived": true});
    assert_eq!(payload, archive);
    client.answer(&key, Err("No."));
    assert_eq!(client.toasts()[1..], ["Failed to archive project"]);

    // It is found again among the projects, then brought back.
    client.app().settings_scope.project = None;
    client.harness.run_steps(3);
    client.assert_shows(&["Choose a project", "Your projects", "Docs"]);
    for absent in ["Scratch", "Chats", "Novel"] {
        assert!(!client.shows(absent), "{absent}: {:?}", client.texts());
    }
    client.assert_shows(&["Archived · /w/old"]);
    client.click("Old site");
    client.assert_shows(&["Hidden from project pickers. Threads and files are kept."]);
    client.click("Unarchive");
    let (key, payload) = client.command();
    let back = json!({"type": "project.update", "projectId": "old", "archived": false});
    assert_eq!(payload, back);
    client.answer(&key, Err("No."));
    let last = client.toasts().last().copied();
    assert_eq!(last, Some("Failed to unarchive project"));

    client.app().settings_scope.project = None;
    client.harness.run_steps(3);
    client.click("Add project");
    client.click("Local folder");
    client.list("~/", "/w", &["docs"]);
    client.fill("~/docs");
    client.press(Key::Enter);
    assert_eq!(client.app().settings_page, None, "the project opens");
    assert_eq!(client.draft(), Some("docs"));

    let mut client = Client::with(Vec2::new(1440.0, 900.0), older());
    client.app().open_project_settings("demo");
    client.harness.run_steps(3);
    assert!(client.shows("Project icon") && !client.shows("Pin"));
    assert!(!client.mentions("Hides the project"));
}

#[test]
fn a_project_is_pinned_from_the_sidebars_list() {
    let mut client = Client::new();
    client.app().toggle_project_scope_menu();
    client.harness.run_steps(3);
    client.click_icon("Unpin Docs");
    let (key, payload) = client.command();
    let unpin = json!({"type": "project.update", "projectId": "docs", "pinned": false});
    assert_eq!(payload, unpin);
    client.answer(&key, Err("No."));
    assert_eq!(client.toasts(), ["Failed to unpin project"]);
    // The list stays open, in its order, whatever is pinned meanwhile.
    let rows = |client: &Client| {
        let texts = client.texts().into_iter().map(|(text, _)| text);
        let rows = texts.filter(|text| text == "Docs" || text == "Demo");
        rows.collect::<Vec<_>>()
    };
    let before = rows(&client);
    let pinned = json!({"kind": "project.updated", "sequence": 2, "project": {"id": "demo",
        "title": "Demo", "workspaceRoot": "/w/demo", "pinnedAt": "2026-12-02T10:00:00.000Z"}});
    client.app().load_offline_shell(&pinned).expect("the item");
    client.harness.run_steps(3);
    assert!(client.has_icon("Unpin Demo"));
    assert_eq!(rows(&client), before);

    let mut client = Client::with(Vec2::new(1440.0, 900.0), older());
    client.app().toggle_project_scope_menu();
    client.harness.run_steps(3);
    assert!(client.has_icon("Project settings for Docs"));
    assert!(!client.has_icon("Unpin Docs"));
}

#[test]
fn a_projects_pin_and_settings_are_reached_from_the_highlighted_row() {
    let mut config = config();
    config["environment"]["capabilities"]["threadPinning"] = json!(true);
    config["keybindings"] = json!([{"command": "thread.pin",
        "shortcut": {"key": "p", "modKey": true, "shiftKey": true}}]);
    let mut client = Client::with(Vec2::new(1440.0, 900.0), config);
    client.app().toggle_project_scope_menu();
    client.harness.run_steps(3);
    let pin = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT;
    let chord = |client: &mut Client, modifiers, key| {
        client.harness.key_press_modifiers(modifiers, key);
        client.harness.run_steps(3);
    };
    // "All projects" has neither.
    chord(&mut client, pin, Key::P);
    chord(&mut client, Modifiers::SHIFT, Key::F10);
    assert!(client.requests().is_empty());
    assert_eq!(client.app().settings_page, None);

    client.press(Key::ArrowDown);
    chord(&mut client, pin, Key::P);
    let (_, payload) = client.command();
    let unpin = json!({"type": "project.update", "projectId": "docs", "pinned": false});
    assert_eq!(payload, unpin);
    // The highlight is on the project: another that comes first does not take the next key.
    client.app().scope_menu.order.insert(0, "demo".into());
    client.harness.run_steps(2);
    chord(&mut client, pin, Key::P);
    assert_eq!(client.command().1, unpin);
    chord(&mut client, Modifiers::SHIFT, Key::F10);
    assert!(client.app().open_menu.is_none());
    assert!(
        client.shows("Project icon"),
        "its settings: {:?}",
        client.texts()
    );

    // A server that keeps no pins is not asked for one.
    client.app().settings_page = None;
    let known = client.app().state.config["environment"]["capabilities"].take();
    client.app().state.config["environment"]["capabilities"] = json!({"threadPinning": true});
    client.app().toggle_project_scope_menu();
    client.harness.run_steps(3);
    client.press(Key::ArrowDown);
    client.requests();
    chord(&mut client, pin, Key::P);
    assert!(client.requests().is_empty());
    client.app().state.config["environment"]["capabilities"] = known;
    client.app().open_menu = None;

    // Once the list is closed, the key is the thread's again.
    client.app().settings_page = None;
    client.select("tree");
    client.requests();
    chord(&mut client, pin, Key::P);
    assert!(
        client
            .sent_to_thread()
            .iter()
            .any(|sent| sent == "thread.pin")
    );
}

/// A server's answer that nothing stands at the path it was asked about.
fn nothing() -> Value {
    json!({"entries": [null]})
}

/// The client on a thread whose folder is gone, which the server confirmed.
fn lost(thread: &str) -> Client {
    let mut client = Client::new();
    client.select(thread);
    let (key, _) = client.request(STAND);
    client.answer(&key, Ok(nothing()));
    client
}

#[test]
fn the_key_that_opens_a_step_does_not_answer_it() {
    for (thread, button) in [
        ("lost", "Change project folder"),
        ("lost-tree", "Choose folder"),
    ] {
        let mut client = lost(thread);
        client.tab_to(button);
        client.hold(Key::Enter);
        client.assert_shows(&["Use folder"]);
        client.list("~/", "/home/me", &["work"]);
        client.hold(Key::Enter);
        assert!(client.requests().is_empty(), "{button}, held");
        client.let_go(Key::Enter);
        client.press(Key::Enter);
        let (_, payload) = client.request(MOVE);
        assert_eq!(payload["target"]["path"], "/home/me");
    }

    let mut client = lost("lost");
    client.tab_to("Continue without project");
    client.hold(Key::Enter);
    client.hold(Key::Enter);
    assert!(client.requests().is_empty(), "nothing is asked yet");
    client.assert_shows(&["Continue"]);
    client.let_go(Key::Enter);
    client.hold(Key::Enter);
    let (key, _) = client.request(MOVE);
    // Nor is what was refused sent again by the same press.
    client.answer(&key, Err("It is still working."));
    client.hold(Key::Enter);
    assert!(client.requests().is_empty(), "refused, held");
}

#[test]
fn a_held_enter_opens_one_step_of_the_palette() {
    let mut client = Client::new();
    client.open(View::Root);
    client.fill("Add project");
    client.hold(Key::Enter);
    client.hold(Key::Enter);
    assert!(client.app().palette.stack == [View::AddProject], "held");
    client.let_go(Key::Enter);
    client.press(Key::ArrowDown);
    client.press(Key::ArrowDown);
    client.hold(Key::Enter);
    client.list("~/", "/home/me", &["work"]);
    for _ in 0..3 {
        client.hold(Key::Enter);
    }
    assert!(client.requests().is_empty());
    client.assert_shows(&["work", "Add"]);
    // One that walks into a folder does not add it too.
    client.let_go(Key::Enter);
    client.press(Key::ArrowDown);
    client.hold(Key::Enter);
    client.list("~/work/", "/home/me/work", &["tool"]);
    client.hold(Key::Enter);
    assert!(client.requests().is_empty(), "walked, held");
    client.let_go(Key::Enter);
    client.press(Key::Enter);
    assert_eq!(client.command().1["workspaceRoot"], "/home/me/work");
}

#[test]
fn a_held_enter_does_not_repeat_what_was_refused() {
    let mut client = Client::at(View::Repository(Source::GitHub));
    client.fill("me/tool");
    client.hold(Key::Enter);
    let (key, _) = client.request(LOOKUP);
    client.answer(&key, Err("Not signed in."));
    client.hold(Key::Enter);
    assert!(client.requests().is_empty());
    client.let_go(Key::Enter);
    client.press(Key::Enter);
    client.request(LOOKUP);
}

#[test]
fn the_key_that_closes_the_palette_sends_nothing() {
    let mut client = Client::new();
    client.app().allow_turn_starts();
    client.select("tree");
    client.app().composer = "Half a thought".into();
    client.select("t");
    client.open(View::Root);
    client.fill("Thread tree");
    client.press(Key::ArrowUp);
    client.press(Key::ArrowUp);
    client.sent_to_thread();
    for _ in 0..4 {
        client.hold(Key::Enter);
    }
    assert_eq!(client.app().selected_thread_id(), Some("tree"));
    assert_eq!(client.app().composer, "Half a thought");
    assert!(client.sent_to_thread().is_empty(), "it is not finished");
    client.let_go(Key::Enter);
    client.press(Key::Enter);
    assert!(!client.sent_to_thread().is_empty());
}

#[test]
fn the_key_that_opens_the_sidebars_list_chooses_nothing_in_it() {
    let mut client = Client::new();
    client.tab_to("All projects");
    client.hold(Key::Enter);
    client.hold(Key::Enter);
    assert!(client.has_icon("Project settings for Docs"), "it is open");
    client.let_go(Key::Enter);
    client.press(Key::ArrowDown);
    client.press(Key::Enter);
    assert_eq!(client.app().project_scope.as_deref(), Some("docs"));
}

#[test]
fn the_key_that_asks_to_remove_a_project_does_not_confirm_it() {
    let mut client = Client::new();
    client.app().open_project_settings("docs");
    client.harness.run_steps(3);
    client.tab_to("Remove project");
    client.hold(Key::Enter);
    client.hold(Key::Enter);
    assert!(client.requests().is_empty(), "nothing is removed yet");
    client.assert_shows(&["Remove"]);
    // Nor when it asks again.
    client.let_go(Key::Enter);
    client.press(Key::Escape);
    client.tab_to("Remove project");
    client.press(Key::Enter);
    assert!(client.requests().is_empty(), "nothing is removed yet");
    client.press(Key::Enter);
    assert_eq!(client.command().1["type"], "project.delete");
}

/// What the server says when a thread joined the project since the question.
const GAINED: &str =
    "The project has new threads since removal was confirmed. Review them and try again.";

/// Asks to remove `project` from its page, and says yes.
fn remove(client: &mut Client, project: &str) {
    client.app().open_project_settings(project);
    client.harness.run_steps(3);
    client.tab_to("Remove project");
    client.press(Key::Enter);
    client.press(Key::Enter);
}

/// A thread joins `project` on the server.
fn thread_joins(client: &mut Client, id: &str, project: &str, sequence: u64) {
    let joined = json!({"kind": "thread.updated", "sequence": sequence, "location": "active",
        "thread": thread(id, project, json!({}))});
    client.receive(Event::Data(Route::Shell, joined));
}

/// T3's `planProjectRemoval`: the server refuses when the project gained a thread since.
#[test]
fn a_removal_names_the_threads_it_counted() {
    let mut client = Client::new();
    remove(&mut client, "docs");
    let (_, sent) = client.command();
    let wanted = json!({"type": "project.delete", "projectId": "docs", "force": true,
        "expectedThreadIds": ["moved"], "snapshotSequence": 1});
    assert_eq!(sent, wanted);
}

/// The server's list goes on between the question and the click: the answer is about what the
/// question said.
#[test]
fn a_thread_that_joins_while_the_question_is_open_was_not_agreed_to() {
    let mut client = Client::new();
    client.app().open_project_settings("docs");
    client.harness.run_steps(3);
    client.tab_to("Remove project");
    client.press(Key::Enter);
    thread_joins(&mut client, "late", "docs", 2);
    client.press(Key::Enter);
    let (_, sent) = client.command();
    assert_eq!(sent["expectedThreadIds"], json!(["moved"]));
    assert_eq!(sent["snapshotSequence"], 1);
}

#[test]
fn a_removal_refused_for_a_new_thread_asks_again_with_the_new_count() {
    // The list learns of the thread before the refusal, or after it.
    for early in [true, false] {
        let mut client = Client::new();
        remove(&mut client, "docs");
        let (key, _) = client.command();
        if early {
            thread_joins(&mut client, "late", "docs", 2);
        }
        client.answer(&key, Err(GAINED));
        let toasts = client.toasts();
        assert_eq!(toasts, ["Failed to remove project"], "{early}");
        if !early {
            assert!(!client.shows("Remove"), "the old count is not asked again");
            thread_joins(&mut client, "late", "docs", 2);
        }
        let asked = "Remove project \"Docs\" and delete its 2 threads?";
        client.assert_shows(&[asked, "Remove"]);
        client.press(Key::Enter);
        let (_, sent) = client.command();
        assert_eq!(sent["expectedThreadIds"], json!(["moved", "late"]));
        assert_eq!(sent["snapshotSequence"], 2);
    }
}

/// Any other refusal is said, and asks nothing.
#[test]
fn a_removal_that_failed_says_so_and_asks_nothing() {
    let mut client = Client::new();
    remove(&mut client, "docs");
    let (key, _) = client.command();
    client.answer(&key, Err("The disk is full."));
    assert_eq!(client.toasts(), ["Failed to remove project"]);
    thread_joins(&mut client, "late", "docs", 2);
    assert!(!client.shows("Remove"));
}

/// A chat project's removal follows the same rule.
#[test]
fn a_chat_project_gone_names_its_chats_too() {
    let mut client = Client::new();
    client.app().confirm_delete_chat_project("novel");
    client.harness.run_steps(3);
    client.press(Key::Enter);
    let (key, sent) = client.command();
    assert_eq!(sent["expectedThreadIds"], json!(["chapter"]));
    assert_eq!(sent["snapshotSequence"], 1);
    thread_joins(&mut client, "epilogue", "novel", 2);
    client.answer(&key, Err(GAINED));
    client.assert_shows(&["Delete project \"Novel\"?", "Delete"]);
    client.press(Key::Enter);
    let (_, sent) = client.command();
    assert_eq!(sent["expectedThreadIds"], json!(["chapter", "epilogue"]));
}

#[test]
fn no_folder_is_taken_while_the_server_looks() {
    // Added: nothing is sent, and the button says what comes.
    let mut client = Client::at(View::Browse);
    client.press(Key::Enter);
    client.list("~/", "/home/me", &["work"]);
    client.fill("~/typo/new-dir");
    client.press(Key::Enter);
    client.click("Add");
    let (key, _) = client.request(LIST);
    client.answer(&key, Err("Failed to browse."));
    client.press(Key::Enter);
    client.look("~/typo/", Value::Null);
    client.assert_shows(&["Create & Add"]);
    client.press(Key::Enter);
    let (_, payload) = client.command();
    assert_eq!(payload["workspaceRoot"], "~/typo/new-dir");
    assert_eq!(payload["createWorkspaceRootIfMissing"], true);

    // Cloned into.
    let mut client = Client::at(View::Repository(Source::Url));
    client.fill("https://git.example.com/team/tool.git");
    client.press(Key::Enter);
    client.press(Key::Enter);
    client.list("~/", "/home/me", &["src"]);
    client.press(Key::Enter);
    client.stands("~/tool/", Value::Null);
    client.assert_shows(&["Create & Clone"]);
    client.press(Key::Enter);
    client.request(CLONE);

    // Given to a thread, or to a project.
    for whole_project in [false, true] {
        let mut client = Client::new();
        client.app().choose_thread_folder("t", whole_project);
        client.harness.run_steps(3);
        client.press(Key::Enter);
        client.request(LIST);
        client.lose_connection();
        client.reconnect();
        client.press(Key::Enter);
        client.list("~/", "/home/me", &["work"]);
        client.press(Key::Enter);
        client.request(MOVE);
    }
}

#[test]
fn a_folder_is_never_made_unless_the_button_says_so() {
    let mut client = Client::at(View::Browse);
    client.list("~/", "/home/me", &["work"]);
    client.fill("~/work");
    client.assert_shows(&["Add"]);
    client.press(Key::Enter);
    // It went meanwhile: the server refuses rather than make another.
    let (_, payload) = client.command();
    assert_eq!(payload["createWorkspaceRootIfMissing"], false);

    // Nor when nobody can tell.
    client.open(View::Browse);
    client.requests();
    client.fill("/root/");
    client.list("/root/", "/root", &[]);
    client.fill("/root/app");
    client.assert_shows(&["Create & Add"]);
    let (key, _) = client.request(LIST);
    // The server's answer for a folder it may not read.
    client.answer(&key, Ok(folders("/root/app", &[])));
    client.look("/root/app/", Value::Null);
    client.assert_shows(&["Add", "The server cannot tell whether this folder exists."]);
    client.press(Key::Enter);
    let (_, payload) = client.command();
    assert_eq!(payload["createWorkspaceRootIfMissing"], false);

    // A clone makes its folder in any case.
    let mut client = Client::at(View::Repository(Source::Url));
    client.fill("https://git.example.com/team/tool.git");
    client.press(Key::Enter);
    client.requests();
    client.fill("/root/tool");
    client.list("/root/", "/root", &[]);
    let (key, _) = client.request(LIST);
    client.answer(&key, Ok(folders("/root/tool", &[])));
    client.look("/root/tool/", Value::Null);
    client.assert_shows(&["Create & Clone"]);
}

#[test]
fn a_folder_that_its_parent_does_not_list_is_found() {
    let open = || {
        let mut client = Client::at(View::Browse);
        client.requests();
        client.fill("/srv/closed/app");
        client.list("/srv/closed/", "/srv/closed", &[]);
        client
    };
    let mut client = open();
    let (key, _) = client.request(LIST);
    client.answer(&key, Ok(folders("/srv/closed/app", &["src"])));
    client.assert_shows(&["Add"]);
    assert!(!client.mentions("create this folder"));
    client.press(Key::Enter);
    assert_eq!(client.command().1["workspaceRoot"], "/srv/closed/app");

    // An empty one, which the server is asked about.
    let mut client = open();
    let (key, _) = client.request(LIST);
    client.answer(&key, Ok(folders("/srv/closed/app", &[])));
    client.look("/srv/closed/app/", json!({"kind": "directory"}));
    client.assert_shows(&["Add"]);
}

#[test]
fn a_file_is_not_taken_for_a_folder() {
    let file = || json!({"kind": "file"});
    let mut client = Client::at(View::Browse);
    client.list("~/", "/home/me", &["work"]);
    client.fill("~/notes.txt");
    client.stands("~/notes.txt/", file());
    client.assert_shows(&["This is not a folder.", "Add"]);
    client.press(Key::Enter);
    assert!(client.requests().is_empty());
    // Nor is anything in it.
    client.fill("~/notes.txt/app");
    client.assert_shows(&["This is not a folder."]);
    client.press(Key::Enter);
    assert!(client.requests().is_empty());

    let mut client = Client::new();
    client.app().choose_thread_folder("t", false);
    client.harness.run_steps(3);
    client.list("~/", "/home/me", &["work"]);
    client.fill("~/notes.txt");
    client.stands("~/notes.txt/", file());
    client.assert_shows(&["This is not a folder."]);
    assert!(!client.shows("This folder does not exist."));
    client.press(Key::Enter);
    assert!(client.requests().is_empty());
}

#[test]
fn the_root_of_the_server_can_be_added() {
    let mut client = Client::at(View::Browse);
    client.requests();
    client.fill("/");
    client.list("/", "/", &["home", "srv"]);
    client.press(Key::Enter);
    assert_eq!(client.command().1["workspaceRoot"], "/");
}

#[test]
fn a_late_answer_leaves_the_page_that_is_open() {
    type Go = fn(&mut App);
    let pages: [(&str, Go); 6] = [
        ("settings", App::open_settings),
        ("usage", App::open_usage),
        ("pull requests", App::open_pull_requests),
        ("issues", App::open_issues),
        ("design", App::open_design_home),
        ("workflows", App::open_workflows),
    ];
    let on = |app: &App| (app.settings_page, app.page);
    for (name, go) in pages {
        let mut client = Client::at(View::NewProject);
        client.fill("app");
        client.press(Key::Enter);
        let (key, _) = client.request(NEW);
        client.press(Key::Escape);
        go(client.app());
        client.harness.run_steps(3);
        let before = on(client.app());
        assert_ne!(before, (None, None), "{name}");
        client.answer(&key, Ok(json!({"projectId": "docs"})));
        assert_eq!(client.toasts(), ["Created app"]);
        assert_eq!(on(client.app()), before, "{name}");
        assert_ne!(client.draft(), Some("docs"), "{name}");
    }
}

#[test]
fn an_archived_project_comes_back_when_it_is_added_again() {
    let back = json!({"type": "project.update", "projectId": "old", "archived": false});
    // By a clone into its folder.
    let mut client = cloning("https://git.example.com/team/tool.git", &["tool"]);
    client.press(Key::Enter);
    let (key, _) = client.request(CLONE);
    client.answer(&key, Ok(json!({"projectId": "old"})));
    let (key, payload) = client.command();
    assert_eq!(payload, back);
    assert_eq!(client.draft(), Some("old"));
    client.answer(&key, Err("No."));
    assert_eq!(client.toasts(), ["Failed to unarchive project"]);

    // By its path.
    client.open(View::Browse);
    client.list("~/", "/w", &["old"]);
    client.fill("~/old");
    client.press(Key::Enter);
    assert_eq!(client.command().1, back);
}

#[test]
fn a_thread_is_turned_into_a_project_once() {
    let mut client = Client::new();
    client.choose("loose", "Turn into project");
    let (key, _) = client.request(PROMOTE);
    client.choose("loose", "Turn into project");
    assert!(client.requests().is_empty(), "it is being made");
    client.answer(&key, Err("Finish or stop it first."));
    client.choose("loose", "Turn into project");
    client.request(PROMOTE);
}

#[test]
fn the_keyboard_reaches_every_place_a_thread_can_go() {
    let open = || {
        let mut client = Client::new();
        client.choose("t", "Move to project…");
        client
    };
    let folders = "This thread will work in the folder you choose. No file is moved.";
    let mut client = open();
    client.press(Key::ArrowUp);
    client.assert_shows(&["Choose folder"]);
    client.press(Key::Enter);
    client.assert_shows(&[folders]);

    let mut client = open();
    client.tab_to("Another folder…");
    client.press(Key::Enter);
    client.assert_shows(&[folders]);

    // From row to button; Enter presses what has the keyboard, and nothing else.
    let mut client = open();
    client.tab_to("Docs");
    client.press(Key::Enter);
    assert!(client.requests().is_empty());
    client.tab_to("Move thread");
    client.press(Key::Enter);
    let (key, payload) = client.request(MOVE);
    assert_eq!(payload["target"]["projectId"], "docs");
    client.answer(&key, Err("It is still working."));
    client.tab_to("Cancel");
    client.press(Key::Enter);
    assert!(client.requests().is_empty());
    assert!(!client.shows("Move thread to project"));

    // What is typed goes to the search, after a click too.
    let mut client = open();
    client.click("Current folder");
    client.fill("doc");
    assert!(client.shows("Docs") && !client.shows("No project"));

    let mut client = Client::new();
    client.app().ask_to_move("t", true);
    client.harness.run_steps(3);
    client.tab_to("Cancel");
    client.press(Key::Enter);
    assert!(client.requests().is_empty());
    assert!(!client.shows("Continue without project"));
}

/// The open thread `id` as the server tells it: its run failed, and a message waits after it.
fn with_a_held_message(client: &mut Client, id: &str) {
    let run = |run: &str, ordinal: u32, status: &str| {
        json!({"id": run, "threadId": id, "ordinal": ordinal, "status": status,
            "providerInstanceId": "codex", "userMessageId": format!("m{ordinal}"),
            "requestedAt": AT, "queueHeld": status == "queued",
            "modelSelection": {"instanceId": "codex", "model": "gpt-5"}})
    };
    let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
        "thread": {"id": id, "projectId": "demo", "title": format!("Thread {id}"),
            "modelSelection": {"instanceId": "codex", "model": "gpt-5"}},
        "providerThreads": [], "visibleTurnItems": [], "updatedAt": AT,
        "runs": [run("run", 1, "failed"), run("next", 2, "queued")]}});
    let app = client.app();
    app.load_offline_thread(&detail).expect("the thread loads");
    app.allow_turn_starts();
    client.harness.run_steps(3);
}

#[test]
fn nothing_is_sent_to_a_thread_whose_folder_is_gone() {
    const WHY: &str = "This thread's folder is missing: choose what to do at the top of the chat.";
    let mut client = lost("lost");
    with_a_held_message(&mut client, "lost");
    client.sent_to_thread();
    // The prompt says why, and Enter says it again once something is typed.
    client.assert_shows(&[WHY]);
    let editor = client.app().composer_rect.expect("the composer").min + Vec2::splat(40.0);
    client.click_at(editor);
    client.fill("Go on");
    client.press(Key::Enter);
    assert_eq!(client.app().composer, "Go on", "the message is lost");
    assert_eq!(client.toasts(), [WHY]);
    assert!(client.sent_to_thread().is_empty());
    // Nor what a plan, a notice or an app sends.
    let send = |client: &mut Client| {
        let model = client.app().composer_model_json(false);
        client.app().start_turn(TurnSend {
            thread_id: "lost".into(),
            before: Vec::new(),
            message: message_dispatch("lost", "/compact", &model, "auto"),
            launch: false,
            uploads: Vec::new(),
            redirect: None,
        })
    };
    assert!(!send(&mut client));
    assert!(client.sent_to_thread().is_empty());
    // Neither is the queue let go, by any way.
    assert!(!client.app().can_resume());
    client.app().resume_thread();
    assert!(client.sent_to_thread().is_empty());

    // The folder is back.
    client.click("Check again");
    client.look("/w/demo", json!({"kind": "directory"}));
    assert!(client.app().can_resume());
    client.click_at(editor);
    client.press(Key::Enter);
    assert!(!client.sent_to_thread().is_empty());
    assert_eq!(client.app().composer, "");
    assert!(send(&mut client));
    client.sent_to_thread();
    client.app().resume_thread();
    assert_eq!(client.sent_to_thread(), ["queue.resume"]);
}

#[test]
fn a_thread_whose_folder_is_not_checked_yet_waits() {
    let mut client = Client::new();
    client.select("lost");
    with_a_held_message(&mut client, "lost");
    assert!(!client.app().can_resume());
    let (key, _) = client.request(STAND);
    // Nobody can tell: the server is left to say it.
    client.answer(&key, Err("Not allowed."));
    assert!(client.app().can_resume());
}

#[test]
fn what_deletes_a_download_says_so() {
    let mut client = Client::new();
    client.select("t");
    let mut tell = |clone: Value| {
        let mut clone = clone;
        clone["projectId"] = "docs".into();
        clone["destinationPath"] = "/w/docs".into();
        client.answer("project-clones", Ok(json!([clone])));
        let texts = client.texts();
        let at = |part: &str| texts.iter().position(|(text, _)| text.contains(part));
        (
            at("deletes what was downloaded"),
            at("delete what the clone left"),
            at("fatal:"),
        )
    };
    let (cancel, left, _) = tell(json!({"phase": "running", "stage": "receiving"}));
    assert!(cancel.is_some() && left.is_none());
    let (_, left, _) = tell(json!({"phase": "failed", "error": "fatal: denied"}));
    assert!(left.is_some());
    // A long error, which is cut, does not hide it.
    let long = format!("fatal: {}", "no ".repeat(90));
    let (_, left, error) = tell(json!({"phase": "failed", "error": long}));
    assert!(left.is_some() && error.is_some());
    let (cancel, left, _) = tell(json!({"phase": "cancelled"}));
    assert!(cancel.is_none() && left.is_none());

    // Where the project is open, it is on the buttons too.
    client.app().start_draft(Some("docs".into()));
    let failed = json!([{"projectId": "docs", "destinationPath": "/w/docs", "phase": "failed",
        "error": "fatal: denied"}]);
    client.answer("project-clones", Ok(failed));
    client.assert_shows(&["Failed to clone docs"]);
    let texts = client.texts();
    let button = texts.iter().rfind(|(text, _)| text == "Remove project");
    let button = button.expect("the button").1.center();
    client.harness.event(egui::Event::PointerMoved(button));
    client.harness.run_steps(80);
    assert!(client.mentions("Removes the project and deletes what the clone left in its folder."));
}

#[test]
fn the_settings_mark_the_archived_projects_they_list() {
    let mut client = Client::new();
    client.app().open_project_settings("demo");
    client.harness.run_steps(3);
    let texts = client.texts();
    let (_, header) = texts
        .iter()
        .find(|(text, _)| text == "Applying settings for")
        .expect("the header");
    let menu = texts
        .iter()
        .find(|(text, rect)| text == "Demo" && rect.top() == header.top());
    client.click_at(menu.expect("the project").1.center());
    let texts = client.texts();
    let line = |wanted: &str| {
        let found = texts.iter().rfind(|(text, _)| text == wanted);
        found.unwrap_or_else(|| panic!("no {wanted}")).1
    };
    let mark = line("Archived");
    assert_eq!(mark.center().y, line("Old site").center().y);
    assert!(mark.left() > line("Old site").right());
    assert_eq!(
        texts.iter().filter(|(text, _)| text == "Archived").count(),
        1
    );
}

#[test]
fn an_archived_thread_says_its_folder_is_gone_and_moves_nowhere() {
    let client = lost("put-away");
    client.assert_shows(&["Workspace folder missing", "Check again"]);
    for absent in [
        "Change project folder",
        "Choose folder",
        "Continue without project",
    ] {
        assert!(!client.shows(absent), "{absent}");
    }
}

#[test]
fn a_step_at_rest_is_not_redrawn() {
    let views = [
        View::NewProject,
        View::Browse,
        View::Repository(Source::Url),
        View::Repository(Source::GitHub),
        View::ThreadFolder,
    ];
    let mut clients: Vec<Client> = views.into_iter().map(Client::at).collect();
    let mut client = Client::new();
    client.app().choose_project_folder("demo");
    clients.push(client);
    clients.push(cloning("https://git.example.com/team/tool.git", &["src"]));
    for leaves in [false, true] {
        let mut client = Client::new();
        client.app().ask_to_move("t", leaves);
        clients.push(client);
    }
    for client in &mut clients {
        // Kittest stills every cursor; on a screen they blink unless told otherwise.
        let blinks = |style: &mut egui::Style| style.visuals.text_cursor.blink = true;
        client.harness.ctx.all_styles_mut(blinks);
        // A thread at work moves in the sidebar.
        let removed = json!({"kind": "thread.removed", "sequence": 2, "threadId": "busy"});
        client.app().load_offline_shell(&removed).expect("the item");
        // What appears fades in.
        client.harness.run_steps(60);
    }
    // The drafts are saved a moment later, of the real time.
    std::thread::sleep(std::time::Duration::from_millis(900));
    for client in &mut clients {
        client.harness.run_steps(3);
        let root = &client.harness.output().viewport_output[&egui::ViewportId::ROOT];
        let rest = root.repaint_delay > std::time::Duration::from_secs(5);
        let causes = client.harness.ctx.repaint_causes();
        assert!(rest, "{causes:?}: {:?}", client.texts());
    }
}

#[test]
fn a_missing_folder_is_looked_for_again_on_another_connection() {
    let mut client = lost("lost");
    client.lose_connection();
    client.reconnect();
    client.look("/w/demo", json!({"kind": "directory"}));
    assert!(!client.shows("Workspace folder missing"));
    // It may have gone since.
    client.lose_connection();
    client.reconnect();
    client.look("/w/demo", Value::Null);
    client.assert_shows(&["Workspace folder missing"]);
}

#[test]
fn tab_keeps_the_folder_of_a_clone() {
    let mut client = cloning(
        "https://git.example.com/team/tool.git",
        &["work-one", "work-two", "tool"],
    );
    client.fill("~/work");
    client.settle();
    // It would leave `~/work-`, where the clone's own folder has no place.
    client.press(Key::Tab);
    assert_eq!(client.query(), "~/work");
    client.fill("~/work-o");
    client.settle();
    client.press(Key::Tab);
    assert_eq!(client.query(), "~/work-one/tool");
}

#[test]
fn a_name_goes_no_further_than_the_server_takes() {
    let mut client = Client::at(View::NewProject);
    client.fill(&"\u{e9}".repeat(250));
    client.press(Key::Enter);
    let (_, payload) = client.request(NEW);
    assert_eq!(payload["name"], "\u{e9}".repeat(200));
}

/// The pictures of each step, for whoever wants to look at them.
#[test]
fn every_step_is_drawn_at_every_width() {
    let folder = std::env::var("PLUTO_PROJECTS_SNAPSHOT_DIR").ok();
    for width in [1440.0, 720.0, 360.0] {
        let save = |client: &mut Client, name: &str| {
            // egui paints a warning over two widgets of one id: they would take each other's clicks.
            assert!(
                !client.mentions("widget ID"),
                "{name}: {:?}",
                client.texts()
            );
            let Some(folder) = &folder else {
                return;
            };
            client.harness.event(egui::Event::PointerGone);
            client.harness.run_steps(2);
            let picture = client.harness.render().expect("the picture");
            let file = std::path::Path::new(folder).join(format!("{name}-{width}.png"));
            picture.save(file).expect("the file");
        };
        let open = || Client::with(Vec2::new(width, 800.0), config());
        let mut client = open();
        client.open(View::AddProject);
        client.app().discovery.result = Some(Ok(json!({"sourceControlProviders": []})));
        client.harness.run_steps(2);
        save(&mut client, "sources");
        client.click("New project");
        client.fill("My App");
        save(&mut client, "new-project");

        let mut client = open();
        client.open(View::Browse);
        client.list("~/", "/home/me", &["Desktop", "Documents", "Music", "work"]);
        save(&mut client, "folders");
        client.fill("~/new-app");
        client.settle();
        save(&mut client, "folder-to-create");

        let mut client = open();
        client.open(View::Repository(Source::Url));
        save(&mut client, "repository");
        client.fill(&format!(
            "https://me:{SECRET}@git.example.com/team/tool.git"
        ));
        client.press(Key::Enter);
        client.list("~/", "/home/me", &["src", "tool"]);
        save(&mut client, "clone-into");

        let mut client = open();
        client.app().ask_to_move("tree", false);
        client.harness.run_steps(3);
        client.press(Key::ArrowUp);
        save(&mut client, "move-to-a-folder");
        client.press(Key::ArrowDown);
        save(&mut client, "move");
        client.press(Key::Enter);
        let (key, _) = client.request(MOVE);
        client.answer(
            &key,
            Err("\"Thread tree\" is still working. Finish or stop it first."),
        );
        save(&mut client, "move-refused");

        let mut client = open();
        client.select("lost");
        save(&mut client, "missing-folder");
        client.app().ask_to_move("lost", true);
        client.harness.run_steps(3);
        save(&mut client, "without-project");
        client.press(Key::Escape);
        client.app().choose_thread_folder("lost", true);
        client.harness.run_steps(3);
        save(&mut client, "choose-folder");

        let mut client = open();
        client.app().choose_project_folder("demo");
        client.harness.run_steps(3);
        client.list("/w/", "/w", &["api", "demo", "web"]);
        save(&mut client, "project-folder");

        let mut client = open();
        client.app().open_project_settings("demo");
        client.harness.run_steps(3);
        save(&mut client, "project-page");
        client.app().settings_scope.project = None;
        client.harness.run_steps(3);
        save(&mut client, "projects-page");

        let mut client = open();
        client.app().toggle_project_scope_menu();
        client.harness.run_steps(3);
        save(&mut client, "sidebar-projects");

        let mut client = open();
        let clone = |phase: &str| {
            json!([{"projectId": "docs", "destinationPath": "/w/docs", "phase": phase,
                "stage": "receiving", "percent": 45, "error": "fatal: Authentication failed."}])
        };
        client.answer("project-clones", Ok(clone("running")));
        save(&mut client, "clone-running");
        client.answer("project-clones", Ok(clone("failed")));
        save(&mut client, "clone-failed");
        client.app().start_draft(Some("docs".into()));
        client.harness.run_steps(3);
        save(&mut client, "clone-failed-draft");
    }
}
