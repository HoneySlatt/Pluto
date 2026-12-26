//! What a chat's memory, its instructions, a project's file and the versions hold survives a
//! change made elsewhere, a read that failed and a drop. A small server keeps the files.

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, SyncSender};

use eframe::egui::{self, Key, Modifiers};
use egui_kittest::kittest::Queryable as _;
use serde_json::{Value, json};

use crate::app::App;
use crate::protocol::{Action, Connection, Event, NO_RECEIPT, Route};
use crate::ui::chat_mode::fixture::{chat, chats};
use crate::ui::memory_settings::{MEMORY_PAGE, MemoryScope};
use crate::ui::settings::RowAction;

const MEMORIES: &str = "/x/chats/.pluto/memory.json";
const PROJECT_MEMORIES: &str = "/x/chat-projects/o/.pluto/memory.json";
const INSTRUCTIONS: &str = "/x/chats/.pluto/instructions.json";
const PROJECT_INSTRUCTIONS: &str = "/x/chat-projects/o/.pluto/instructions.json";
const PROJECT: &str = "/x/chat-projects/o/.pluto/project.json";
const VERSIONS: &str = "/x/chats/.pluto/versions.json";

const NONE: Modifiers = Modifiers::NONE;

#[derive(Clone, Copy, PartialEq)]
enum Reads {
    Answered,
    /// Too busy to answer within the 30 seconds that the client waits.
    Late,
}

struct Server {
    harness: egui_kittest::Harness<'static, App>,
    actions: Receiver<Action>,
    events: SyncSender<Event>,
    files: BTreeMap<String, String>,
    reads: Reads,
    /// A file whose writes are refused.
    locked: Option<&'static str>,
    /// No file can be added.
    full: bool,
    /// A file that is being written in place, as the older server does: the next reading finds it
    /// empty.
    emptied: Option<&'static str>,
}

impl Server {
    fn holding(files: &[(&str, Value)]) -> Self {
        Self::with_threads(files, &[])
    }

    fn with_threads(files: &[(&str, Value)], threads: &[Value]) -> Self {
        let (mut harness, actions, events) = chats(threads);
        harness.set_size(egui::vec2(1440.0, 1600.0));
        let files = files.iter();
        let files = files.map(|(path, held)| ((*path).to_owned(), held.to_string()));
        let mut server = Self {
            harness,
            actions,
            events,
            files: files.collect(),
            reads: Reads::Answered,
            locked: None,
            full: false,
            emptied: None,
        };
        server.harness.run_steps(3);
        server.serve();
        server
    }

    fn app(&mut self) -> &mut App {
        self.harness.state_mut()
    }

    /// The files read and written, and the chats started since the last look, answered; whether
    /// there was any.
    fn serve_once(&mut self) -> bool {
        let actions: Vec<Action> = self.actions.try_iter().collect();
        let mut any = false;
        for action in actions {
            let Action::Request {
                key,
                method,
                payload,
            } = action
            else {
                continue;
            };
            let answer = match method {
                "projects.readFile" => self.read_file(&payload),
                "projects.writeFile" => self.write_file(&payload),
                "orchestration.launchThread" => Ok(json!({})),
                _ => continue,
            };
            any = true;
            let route = Route::Rpc(key);
            let event = match answer {
                Ok(value) => Event::Data(route, value),
                Err(error) => Event::Failed(route, error),
            };
            self.events.send(event).expect("the client listens");
        }
        any
    }

    /// Answers until the client asks for no more.
    fn serve(&mut self) {
        while self.serve_once() {
            self.harness.run_steps(3);
        }
    }

    fn path(payload: &Value) -> String {
        let text = |field: &str| payload[field].as_str().expect("text");
        format!("{}/{}", text("cwd"), text("relativePath"))
    }

    fn read_file(&mut self, payload: &Value) -> Result<Value, String> {
        let name = &payload["relativePath"];
        if self.reads == Reads::Late {
            return Err(NO_RECEIPT.into());
        }
        let file = |contents: &str, exists: bool| {
            json!({"relativePath": name, "contents": contents, "byteLength": contents.len(),
                "truncated": false, "exists": exists})
        };
        let path = Self::path(payload);
        if self.emptied.take_if(|emptied| *emptied == path).is_some() {
            return Ok(file("", true));
        }
        match self.files.get(&path) {
            Some(contents) => Ok(file(contents, true)),
            None if payload["allowMissing"] == true => Ok(file("", false)),
            None => Err(format!("Failed to read workspace file {name}.")),
        }
    }

    fn write_file(&mut self, payload: &Value) -> Result<Value, String> {
        let path = Self::path(payload);
        let added = !self.files.contains_key(&path);
        if self.locked == Some(path.as_str()) || (self.full && added) {
            return Err("Failed to write workspace file: the disk is full.".into());
        }
        let contents = payload["contents"].as_str().expect("text");
        self.files.insert(path, contents.to_owned());
        Ok(json!({"relativePath": payload["relativePath"]}))
    }

    /// Does `act` while no read is answered in time.
    fn while_late(&mut self, act: impl FnOnce(&mut App)) {
        self.reads = Reads::Late;
        act(self.app());
        self.harness.run_steps(2);
        self.serve();
        self.harness.run_steps(3);
        self.reads = Reads::Answered;
    }

    /// Forgets what the client read, as when it starts.
    fn start_again(&mut self) {
        self.app().forget_chat_files();
    }

    /// What a file holds; nothing when there is none.
    fn holds(&self, path: &str) -> Value {
        let file = self.files.get(path);
        file.map_or(Value::Null, |held| {
            serde_json::from_str(held).expect("JSON")
        })
    }

    /// Another client, or the server itself, writes a file.
    fn put(&mut self, path: &str, held: Value) {
        self.files.insert(path.into(), held.to_string());
    }

    /// The same, with a text that may be no JSON.
    fn put_text(&mut self, path: &str, held: &str) {
        self.files.insert(path.into(), held.into());
    }

    /// The client starts, and finds this in the versions' file.
    fn read_versions_again(&mut self, held: &str) {
        self.start_again();
        self.put_text(VERSIONS, held);
        self.harness.run_steps(3);
        self.serve();
        self.harness.run_steps(3);
    }

    /// The files kept beside the damaged `path`, each with what it holds.
    fn copies(&self, path: &str) -> Vec<(&str, &str)> {
        let start = path.replace(".json", ".damaged-");
        let files = self.files.iter();
        files
            .filter(|(file, _)| file.starts_with(&start))
            .map(|(file, held)| (file.as_str(), held.as_str()))
            .collect()
    }

    fn open_project(&mut self) {
        self.app().open_project_page("open");
        self.serve();
        self.harness.run_steps(3);
        self.unfold("Instructions");
        self.unfold("Memory");
    }

    /// Opens a card of the project's page, unless it is.
    fn unfold(&mut self, card: &str) {
        let open = format!("Fold {card}");
        if self.harness.query_by_label(&open).is_none() {
            self.click(card);
            self.harness.run_steps(1);
        }
    }

    fn open_page(&mut self) {
        self.app().open_settings_page(MEMORY_PAGE);
        self.serve();
        self.harness.run_steps(3);
    }

    fn drop_connection(&mut self) {
        self.events
            .send(Event::Disconnected("gone".into()))
            .expect("the client listens");
        self.harness.run_steps(3);
    }

    fn come_back(&mut self) {
        let (connection, actions, events) = Connection::fake(crate::repaint(&self.harness.ctx));
        self.app().use_connection_for_tests(connection);
        (self.actions, self.events) = (actions, events);
        self.harness.run_steps(3);
    }

    fn texts(&self) -> Vec<(String, egui::Rect)> {
        crate::ui::changed_files::tests::shown_texts(&self.harness)
    }

    fn shows(&self, wanted: &str) -> bool {
        self.texts().iter().any(|(text, _)| text.contains(wanted))
    }

    #[track_caller]
    fn click(&mut self, label: &str) {
        let texts = self.texts();
        let shown = texts.iter().rev().find(|(text, _)| text == label);
        let pos = shown.expect("a button of that name").1.center();
        self.harness.event(egui::Event::PointerMoved(pos));
        self.harness.run_steps(1);
        for pressed in [true, false] {
            self.harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: NONE,
            });
        }
        self.harness.run_steps(2);
    }

    /// Puts the caret at the end of the field that shows `text`, and types.
    fn type_after(&mut self, text: &str, typed: &str) {
        self.click(text);
        self.harness
            .key_press_modifiers(Modifiers::COMMAND, Key::End);
        self.harness.run_steps(1);
        self.harness.event(egui::Event::Text(typed.into()));
        self.harness.run_steps(2);
    }
}

fn memory(texts: &[&str]) -> Value {
    let entries = texts.iter().map(|text| {
        json!({"id": text, "text": text, "createdAt": "2026-12-01T10:00:00.000Z",
            "updatedAt": "2026-12-01T10:00:00.000Z"})
    });
    json!({"version": 1, "memories": entries.collect::<Vec<_>>()})
}

fn remembered(held: &Value) -> Vec<&str> {
    let entries = held["memories"].as_array().expect("memories").iter();
    entries
        .map(|entry| entry["text"].as_str().expect("text"))
        .collect()
}

/// The server learns from a chat, or the phone saves a memory, while the page is open.
#[test]
fn what_was_learnt_since_the_page_opened_stays() {
    let mut server = Server::holding(&[(MEMORIES, memory(&["Nurse"]))]);
    server.open_page();
    server.put(MEMORIES, memory(&["Nurse", "Two children"]));
    server
        .app()
        .apply_memory("memory-auto", RowAction::Toggle(false));
    server.serve();
    let held = server.holds(MEMORIES);
    assert_eq!(held["auto"], false);
    assert_eq!(remembered(&held), ["Nurse", "Two children"]);
}

#[test]
fn a_project_keeps_what_its_chats_learnt_since_its_page_opened() {
    let mut server = Server::holding(&[(PROJECT_MEMORIES, memory(&["Paris"]))]);
    server.app().open_project_page("open");
    server.serve();
    server.put(PROJECT_MEMORIES, memory(&["Paris", "In June"]));
    server.app().edit_memory(
        MemoryScope::Project("open".into()),
        "Paris",
        "Paris, by train",
    );
    server.harness.run_steps(2);
    server.click("Save");
    server.serve();
    let held = server.holds(PROJECT_MEMORIES);
    assert_eq!(remembered(&held), ["Paris, by train", "In June"]);
}

/// The page says that it could not read, changes nothing, and reads again when asked.
#[test]
fn memories_that_could_not_be_read_are_left_as_they_are() {
    let mut server = Server::holding(&[
        (MEMORIES, memory(&["Nurse"])),
        (INSTRUCTIONS, json!({"version": 1, "about": "A nurse"})),
    ]);
    server.while_late(|app| app.open_settings_page(MEMORY_PAGE));
    let texts = server.texts();
    assert!(server.shows("Could not read the memories"), "{texts:?}");
    assert!(
        server.shows("Could not read your instructions"),
        "{texts:?}"
    );
    assert!(!server.shows("No saved memories"), "{texts:?}");
    server.click("Try again");
    server.serve();
    server.harness.run_steps(3);
    let texts = server.texts();
    assert!(server.shows("Nurse"), "{texts:?}");
    assert!(server.shows("A nurse"), "{texts:?}");
    assert_eq!(remembered(&server.holds(MEMORIES)), ["Nurse"]);
}

/// The page is open and read; the server answers no more when the change is made.
#[test]
fn a_change_after_a_read_that_failed_writes_nothing() {
    let held = memory(&["Nurse"]);
    let mut server = Server::holding(&[(MEMORIES, held.clone())]);
    server.open_page();
    server.put(MEMORIES, memory(&["Nurse", "Two children"]));
    server.while_late(|app| app.apply_memory("memory-auto", RowAction::Toggle(false)));
    let now = server.holds(MEMORIES);
    assert_eq!(remembered(&now), ["Nurse", "Two children"]);
    assert!(now["auto"].is_null(), "{now}");
    let texts = server.texts();
    assert!(server.shows("Nothing was changed"), "{texts:?}");
}

/// Writes a memory in the editor that is open, and saves it.
fn write_memory(server: &mut Server, text: &str) {
    server.harness.run_steps(3);
    server.harness.event(egui::Event::Text(text.into()));
    server.harness.run_steps(2);
    server.click("Save");
}

/// The user does something else by the time that the server refuses: the text waits on its page,
/// and stays there until it is saved or forgotten.
#[test]
fn a_memory_that_could_not_be_saved_waits_on_its_page() {
    let mut server = Server::holding(&[]);
    server.open_page();
    server.locked = Some(MEMORIES);
    server.app().apply_memory("memory-add", RowAction::Click);
    write_memory(&mut server, "Allergic to nuts");
    server.app().settings_page = None;
    server.harness.run_steps(2);
    server.serve();
    let texts = server.texts();
    assert!(server.app().memory.editing.is_none(), "{texts:?}");
    assert!(!server.shows("Add memory"), "{texts:?}");
    assert!(server.shows("Could not save the memories"), "{texts:?}");
    assert!(server.shows("Settings, Personalization"), "{texts:?}");

    server.open_page();
    let texts = server.texts();
    assert!(server.shows("Allergic to nuts"), "{texts:?}");
    assert!(server.shows("Not saved"), "{texts:?}");
    // Looked at, then left.
    server.click("Edit");
    assert!(server.app().memory.editing.is_some());
    server.harness.key_press(Key::Escape);
    server.harness.run_steps(3);
    assert!(server.app().memory.editing.is_none());
    let texts = server.texts();
    assert!(server.shows("Allergic to nuts"), "{texts:?}");

    server.locked = None;
    server.click("Edit");
    server.click("Save");
    server.serve();
    let texts = server.texts();
    assert_eq!(remembered(&server.holds(MEMORIES)), ["Allergic to nuts"]);
    assert!(!server.shows("Not saved"), "{texts:?}");
}

/// Its page is the project's, and no other shows it.
#[test]
fn a_projects_memory_that_could_not_be_saved_waits_on_the_projects_page() {
    let mut server = Server::holding(&[(PROJECT_MEMORIES, memory(&["Paris"]))]);
    server.open_project();
    server.locked = Some(PROJECT_MEMORIES);
    for text in ["Paris, by train", "Paris, by boat"] {
        let scope = MemoryScope::Project("open".into());
        server.app().edit_memory(scope, "Paris", text);
        server.harness.run_steps(2);
        server.click("Save");
        server.serve();
    }
    server.harness.run_steps(3);
    let texts = server.texts();
    assert!(server.app().memory.editing.is_none(), "{texts:?}");
    let written = |wanted: &str| texts.iter().filter(|(text, _)| text == wanted).count();
    let counted = [written("Paris, by boat"), written("Paris, by train")];
    assert_eq!(counted, [1, 0], "{texts:?}");
    assert!(server.shows("Not saved"), "{texts:?}");

    server.open_page();
    let texts = server.texts();
    assert!(!server.shows("Paris, by boat"), "{texts:?}");
}

/// Neither server has the file before the first memory: it is made then.
#[test]
fn the_first_memory_makes_the_file() {
    let mut server = Server::holding(&[]);
    server.open_page();
    let texts = server.texts();
    assert!(server.shows("No saved memories"), "{texts:?}");
    server.app().apply_memory("memory-add", RowAction::Click);
    server.harness.run_steps(3);
    server.harness.event(egui::Event::Text("Nurse".into()));
    server.harness.run_steps(2);
    server.click("Save");
    server.serve();
    assert_eq!(remembered(&server.holds(MEMORIES)), ["Nurse"]);
}

/// Several changes in a row, faster than the server answers.
#[test]
fn quick_changes_are_all_kept() {
    let mut server = Server::holding(&[(MEMORIES, memory(&["Nurse", "Tall"]))]);
    server.open_page();
    let app = server.app();
    app.apply_memory("memory-auto", RowAction::Toggle(false));
    app.edit_memory(MemoryScope::Main, "Tall", "Short");
    server.harness.run_steps(2);
    server.click("Save");
    server
        .app()
        .apply_memory("memory-enabled", RowAction::Toggle(false));
    server.serve();
    let held = server.holds(MEMORIES);
    assert_eq!(remembered(&held), ["Nurse", "Short"]);
    assert_eq!(
        (&held["auto"], &held["enabled"]),
        (&json!(false), &json!(false))
    );
}

/// The name alone was changed, on a page opened while the server was late.
#[test]
fn a_renamed_project_keeps_its_instructions() {
    let held = json!({"version": 1, "name": "open", "instructions": "Cite the files.",
        "colour": "teal"});
    let mut server = Server::holding(&[(PROJECT, held)]);
    server.while_late(|app| app.open_project_page("open"));
    server.app().rename_chat_project("open", "Notes");
    server.serve();
    let now = server.holds(PROJECT);
    assert_eq!(now["name"], "Notes");
    assert_eq!(now["instructions"], "Cite the files.", "{now}");
    assert_eq!(now["colour"], "teal", "{now}");
}

/// From the sidebar's menu: nothing of its page was read.
#[test]
fn a_rename_whose_read_failed_leaves_the_file_and_says_so() {
    let held = json!({"version": 1, "name": "open", "instructions": "Cite the files."});
    let mut server = Server::holding(&[(PROJECT, held.clone())]);
    server.while_late(|app| app.rename_chat_project("open", "Notes"));
    assert_eq!(server.holds(PROJECT), held);
    let texts = server.texts();
    assert!(server.shows("its chats still know it as"), "{texts:?}");
}

/// Written on the phone, or by hand, since the page opened.
#[test]
fn a_projects_instructions_are_saved_without_the_rest() {
    let held = json!({"version": 1, "name": "open", "instructions": "Cite."});
    let mut server = Server::holding(&[(PROJECT, held)]);
    server.open_project();
    server.type_after("Cite.", " In French.");
    server.put(
        PROJECT,
        json!({"version": 1, "name": "Notes", "instructions": "Cite.", "colour": "teal"}),
    );
    server.click("Save");
    server.serve();
    let now = server.holds(PROJECT);
    assert_eq!(now["instructions"], "Cite. In French.");
    assert_eq!(
        (&now["name"], &now["colour"]),
        (&json!("Notes"), &json!("teal"))
    );
}

#[test]
fn a_project_whose_file_could_not_be_read_says_so() {
    let held = json!({"version": 1, "name": "open", "instructions": "Cite the files."});
    let mut server = Server::holding(&[(PROJECT, held)]);
    server.while_late(|app| app.open_project_page("open"));
    let texts = server.texts();
    assert!(server.shows("Could not be read"), "{texts:?}");
    server.unfold("Instructions");
    let texts = server.texts();
    assert!(server.shows("Could not read"), "{texts:?}");
    server.click("Try again");
    server.serve();
    server.harness.run_steps(3);
    let texts = server.texts();
    assert!(server.shows("Cite the files."), "{texts:?}");
}

/// One field changed here, the other on the phone meanwhile.
#[test]
fn an_instruction_changed_elsewhere_stays() {
    let held = json!({"version": 1, "about": "A nurse", "style": "Short", "later": "kept"});
    let mut server = Server::holding(&[(INSTRUCTIONS, held.clone()), (PROJECT_INSTRUCTIONS, held)]);
    server.open_page();
    let texts = server.texts();
    assert!(server.shows("A nurse"), "{texts:?}");
    let elsewhere = json!({"version": 1, "about": "A nurse", "style": "Long", "later": "kept"});
    server.put(INSTRUCTIONS, elsewhere.clone());
    server.put(PROJECT_INSTRUCTIONS, elsewhere);
    server.type_after("A nurse", ", in Lyon");
    server.click("Save");
    server.serve();
    for path in [INSTRUCTIONS, PROJECT_INSTRUCTIONS] {
        let now = server.holds(path);
        assert_eq!(now["about"], "A nurse, in Lyon", "{path}: {now}");
        assert_eq!(now["style"], "Long", "{path}: {now}");
        assert_eq!(now["later"], "kept", "{path}: {now}");
    }
}

/// A new project's folder, while the server is late: its chats get the instructions once the
/// page could read them.
#[test]
fn a_new_space_waits_for_the_instructions() {
    let held = json!({"version": 1, "about": "A nurse"});
    let mut server = Server::holding(&[(INSTRUCTIONS, held)]);
    server.while_late(|app| app.share_instructions("/x/chat-projects/o"));
    assert!(!server.files.contains_key(PROJECT_INSTRUCTIONS));
    let texts = server.texts();
    assert!(
        server.shows("do not have your custom instructions yet"),
        "{texts:?}"
    );
    server.open_page();
    let shared = json!({"version": 1, "about": "A nurse"});
    assert_eq!(server.holds(PROJECT_INSTRUCTIONS), shared);
}

/// Without instructions, a new space gets no file.
#[test]
fn no_instructions_are_shared_when_there_are_none() {
    let mut server = Server::holding(&[]);
    server.app().share_instructions("/x/chat-projects/o");
    server.serve();
    assert!(server.files.is_empty(), "{:?}", server.files);
}

/// Refused in one of the chat spaces, the instructions stay to be saved again.
#[test]
fn instructions_refused_by_one_space_can_be_saved_again() {
    let mut server = Server::holding(&[(INSTRUCTIONS, json!({"version": 1, "about": "A nurse"}))]);
    server.open_page();
    server.type_after("A nurse", ", in Lyon");
    server.locked = Some(PROJECT_INSTRUCTIONS);
    server.click("Save");
    server.serve();
    assert!(!server.files.contains_key(PROJECT_INSTRUCTIONS));
    server.locked = None;
    server.click("Save");
    server.serve();
    assert_eq!(
        server.holds(PROJECT_INSTRUCTIONS)["about"],
        "A nurse, in Lyon"
    );
}

/// The page reads its files each time it opens.
#[test]
fn instructions_being_written_survive_another_reading() {
    let mut server = Server::holding(&[(INSTRUCTIONS, json!({"version": 1, "about": "A nurse"}))]);
    server.open_page();
    server.type_after("A nurse", ", in Lyon");
    server.app().settings_page = None;
    server.harness.run_steps(2);
    server.open_page();
    let texts = server.texts();
    assert!(server.shows("A nurse, in Lyon"), "{texts:?}");
}

/// The connection drops while a page reads, and while a change is made.
#[test]
fn a_drop_leaves_no_page_waiting() {
    let mut server = Server::holding(&[(MEMORIES, memory(&["Nurse"]))]);
    server.app().open_settings_page(MEMORY_PAGE);
    server.harness.run_steps(2);
    server.drop_connection();
    server.come_back();
    let texts = server.texts();
    assert!(server.shows("Could not read the memories"), "{texts:?}");
    server.click("Try again");
    server.serve();
    server.harness.run_steps(2);
    assert!(server.shows("Nurse"));

    server
        .app()
        .apply_memory("memory-auto", RowAction::Toggle(false));
    server.drop_connection();
    server.come_back();
    let texts = server.texts();
    assert!(server.shows("Nothing was changed"), "{texts:?}");
    // And the next change goes.
    server.click("Try again");
    server.serve();
    server
        .app()
        .apply_memory("memory-auto", RowAction::Toggle(false));
    server.serve();
    assert_eq!(server.holds(MEMORIES)["auto"], false);
}

/// Another server's page is not this one's: what was read or typed there goes nowhere else.
#[test]
fn another_server_starts_with_its_own_files() {
    let mut server = Server::holding(&[(MEMORIES, memory(&["Nurse"]))]);
    server.open_page();
    server
        .app()
        .edit_memory(MemoryScope::Main, "Nurse", "Doctor");
    server.app().forget_server();
    server.come_back();
    assert!(server.app().memory.editing.is_none());
    assert!(!server.shows("Nurse"));
}

/// Opens a chat whose first message can be written again.
fn open_talk(server: &mut Server) {
    let snapshot = json!({"kind": "snapshot", "snapshotSequence": 1, "projection": {
        "thread": {"id": "talk", "projectId": "chats"},
        "visibleTurnItems": [{"sourceThreadId": "talk", "item": {"id": "u", "threadId": "talk",
            "runId": "r", "ordinal": 1, "type": "user_message", "status": "completed",
            "messageId": "m", "text": "Hello", "updatedAt": "2026-12-01T10:00:00.000Z"}}]}});
    let app = server.app();
    app.select_thread(Some("talk".into()));
    server
        .events
        .send(Event::Data(Route::Thread("talk".into()), snapshot))
        .expect("the client listens");
    server.harness.run_steps(3);
}

/// Writes the first message of that chat again.
fn first_message(server: &mut Server) {
    open_talk(server);
    server.app().allow_turn_starts();
    server.app().branch_message("m", "Good morning");
    server.harness.run_steps(1);
    server.serve();
    server.harness.run_steps(3);
}

/// Another client linked two chats since this one read the file.
#[test]
fn a_version_made_elsewhere_stays_linked() {
    let threads = [
        chat("talk", "chats", json!({})),
        chat("one", "chats", json!({})),
        chat("two", "chats", json!({})),
    ];
    let mut server = Server::with_threads(&[], &threads);
    server.put(
        VERSIONS,
        json!({"version": 1, "roots": {"two": "one"}, "later": "kept"}),
    );
    first_message(&mut server);
    let now = server.holds(VERSIONS);
    assert_eq!(now["roots"]["two"], "one", "{now}");
    assert_eq!(now["later"], "kept", "{now}");
    let roots = now["roots"].as_object().expect("roots");
    assert!(roots.values().any(|root| root == "talk"), "{now}");
}

/// Late when the client started, the server answers when a first message is written again.
#[test]
fn versions_that_could_not_be_read_are_left_as_they_are() {
    let threads = [
        chat("talk", "chats", json!({})),
        chat("one", "chats", json!({})),
        chat("two", "chats", json!({})),
    ];
    let mut server = Server::with_threads(&[], &threads);
    server.start_again();
    server.put(VERSIONS, json!({"version": 1, "roots": {"two": "one"}}));
    server.while_late(|_| ());
    first_message(&mut server);
    let now = server.holds(VERSIONS);
    assert_eq!(now["roots"]["two"], "one", "{now}");
    // The first try had them read again.
    server.app().branch_message("m", "Good morning");
    server.harness.run_steps(3);
    server.serve();
    let now = server.holds(VERSIONS);
    let roots = now["roots"].as_object().expect("roots");
    assert_eq!(roots["two"], "one", "{now}");
    assert!(roots.values().any(|root| root == "talk"), "{now}");
}

/// The server lists no archived chat: its link is not a chat's that is gone.
#[test]
fn an_archived_chat_stays_a_version() {
    let threads = [chat("talk", "chats", json!({}))];
    let held = json!({"version": 1, "roots": {"archived": "talk"}});
    let mut server = Server::with_threads(&[(VERSIONS, held)], &threads);
    first_message(&mut server);
    let now = server.holds(VERSIONS);
    let roots = now["roots"].as_object().expect("roots");
    let archived = roots.get("archived");
    assert_eq!((roots.len(), archived), (2, Some(&json!("talk"))), "{now}");
}

/// Its thread may not start, here in a run that starts none.
#[test]
fn a_rewritten_message_that_cannot_leave_stays_in_its_editor() {
    let mut server = Server::with_threads(&[], &[chat("talk", "chats", json!({}))]);
    open_talk(&mut server);
    server.app().chat_versions.editing = Some(("m".into(), "Good evening".into()));
    server.app().branch_message("m", "Good evening");
    server.harness.run_steps(1);
    server.serve();
    let app = server.app();
    let editing = app.chat_versions.editing.clone();
    assert_eq!(editing, Some(("m".into(), "Good evening".into())));
    assert_eq!(app.selected.as_deref(), Some("talk"));
    assert!(!server.files.contains_key(VERSIONS));
}

/// A link that the server would not write is not forgotten.
#[test]
fn a_version_that_could_not_be_saved_is_saved_with_the_next() {
    let mut server = Server::with_threads(&[], &[chat("talk", "chats", json!({}))]);
    server.locked = Some(VERSIONS);
    first_message(&mut server);
    assert!(!server.files.contains_key(VERSIONS));
    assert!(server.shows("Could not save the chat versions"));
    server.locked = None;
    first_message(&mut server);
    let now = server.holds(VERSIONS);
    let roots = now["roots"].as_object().expect("roots");
    assert_eq!(roots.len(), 2, "{now}");
}

/// The connection drops during their only read.
#[test]
fn versions_are_read_again_after_a_drop() {
    let mut server = Server::with_threads(&[], &[chat("talk", "chats", json!({}))]);
    server.start_again();
    server.harness.run_steps(2);
    server.drop_connection();
    server.come_back();
    server.serve();
    first_message(&mut server);
    let texts = server.texts();
    assert!(!server.shows("still loading"), "{texts:?}");
    assert!(server.files.contains_key(VERSIONS), "{texts:?}");
}

/// The first was refused, or lost with the second: the user wrote the second last.
#[test]
fn the_last_of_two_instructions_that_were_lost_comes_back() {
    // Both wait for the file to be read, or the first is being written.
    for answered in [0, 1] {
        let mut server =
            Server::holding(&[(INSTRUCTIONS, json!({"version": 1, "about": "A nurse"}))]);
        server.open_page();
        server.type_after("A nurse", ", in Lyon");
        server.click("Save");
        for _ in 0..answered {
            assert!(server.serve_once());
            server.harness.run_steps(2);
        }
        server.type_after("A nurse, in Lyon", " and Paris");
        server.click("Save");
        server.drop_connection();
        server.come_back();
        server.open_page();
        let texts = server.texts();
        assert!(server.shows("A nurse, in Lyon and Paris"), "{texts:?}");
        server.click("Save");
        server.serve();
        let held = server.holds(INSTRUCTIONS);
        assert_eq!(held["about"], "A nurse, in Lyon and Paris");
    }
}

/// The second is saved: the first is no text that waits.
#[test]
fn instructions_refused_before_newer_ones_are_forgotten() {
    let mut server = Server::holding(&[(INSTRUCTIONS, json!({"version": 1, "about": "A nurse"}))]);
    server.open_page();
    server.type_after("A nurse", ", in Lyon");
    server.click("Save");
    assert!(server.serve_once());
    server.harness.run_steps(2);
    server.type_after("A nurse, in Lyon", " and Paris");
    server.click("Save");
    server.locked = Some(INSTRUCTIONS);
    assert!(server.serve_once());
    server.locked = None;
    server.harness.run_steps(2);
    server.serve();
    server.harness.run_steps(3);
    let held = server.holds(INSTRUCTIONS);
    assert_eq!(held["about"], "A nurse, in Lyon and Paris");
    let texts = server.texts();
    assert!(server.shows("A nurse, in Lyon and Paris"), "{texts:?}");
}

#[test]
fn the_last_of_two_project_instructions_that_were_lost_comes_back() {
    let held = json!({"version": 1, "name": "open", "instructions": "Cite."});
    let mut server = Server::holding(&[(PROJECT, held)]);
    server.open_project();
    server.type_after("Cite.", " In French.");
    server.click("Save");
    server.type_after("Cite. In French.", " Briefly.");
    server.click("Save");
    server.while_late(|_| ());
    server.open_project();
    let texts = server.texts();
    assert!(server.shows("Cite. In French. Briefly."), "{texts:?}");
}

/// What a file cut short, or written by something else, may hold.
const DAMAGED: [&str; 3] = [
    "{\"version\": 1, \"mem",
    "[1]",
    "{\"version\": 1, \"memories\": 3, \"roots\": 3}",
];

/// Only links are lost: the file starts over by itself, once what it held is kept.
#[test]
fn damaged_versions_start_over_beside_a_copy() {
    for damaged in DAMAGED {
        let mut server = Server::with_threads(&[], &[chat("talk", "chats", json!({}))]);
        server.read_versions_again(damaged);
        let texts = server.texts();
        assert!(server.shows("The chat versions were damaged"), "{texts:?}");
        let copies = server.copies(VERSIONS);
        assert_eq!(copies.len(), 1, "{:?}", server.files);
        assert_eq!(copies[0].1, damaged);
        let copy = copies[0].0.to_owned();
        assert!(server.shows(&copy), "{texts:?}");

        first_message(&mut server);
        assert_ne!(server.app().selected.as_deref(), Some("talk"));
        let now = server.holds(VERSIONS);
        let roots = now["roots"].as_object().expect("roots");
        assert!(roots.values().any(|root| root == "talk"), "{now}");
        let said = server.app().toasts.titles();
        let said = said.iter().filter(|title| title.contains("start over"));
        assert_eq!(said.count(), 1);
        assert_eq!(server.copies(VERSIONS).len(), 1);
    }
}

/// Damaged since it was read: what this client knows of it is not lost.
#[test]
fn versions_damaged_meanwhile_keep_the_links_that_are_known() {
    let threads = [
        chat("talk", "chats", json!({})),
        chat("one", "chats", json!({})),
        chat("two", "chats", json!({})),
    ];
    let held = json!({"version": 1, "roots": {"two": "one"}});
    let mut server = Server::with_threads(&[(VERSIONS, held)], &threads);
    server.put_text(VERSIONS, DAMAGED[0]);
    // Refused a first time.
    server.full = true;
    first_message(&mut server);
    assert_eq!(server.files[VERSIONS], DAMAGED[0]);
    server.full = false;
    first_message(&mut server);
    assert_ne!(server.app().selected.as_deref(), Some("talk"));
    let now = server.holds(VERSIONS);
    assert_eq!(now["roots"]["two"], "one", "{now}");
    let roots = now["roots"].as_object().expect("roots");
    assert!(roots.values().any(|root| root == "talk"), "{now}");
    assert_eq!(server.copies(VERSIONS).len(), 1);
}

/// Without the copy, what the file holds would be gone.
#[test]
fn versions_that_cannot_be_kept_in_a_copy_are_not_replaced() {
    let mut server = Server::with_threads(&[], &[chat("talk", "chats", json!({}))]);
    server.full = true;
    server.read_versions_again(DAMAGED[0]);
    first_message(&mut server);
    assert_eq!(server.app().selected.as_deref(), Some("talk"));
    assert_eq!(server.files[VERSIONS], DAMAGED[0]);
    let texts = server.texts();
    assert!(server.shows("could not keep a copy"), "{texts:?}");
    let said = server.app().toasts.titles();
    assert!(said.contains(&"Your message was not sent"), "{said:?}");
    // There is room again: this try has them read, and the next one goes.
    server.full = false;
    first_message(&mut server);
    first_message(&mut server);
    assert_ne!(server.app().selected.as_deref(), Some("talk"));
    assert_eq!(server.copies(VERSIONS).len(), 1);
}

#[test]
fn versions_of_a_later_pluto_are_left_and_say_to_update() {
    let mut server = Server::with_threads(&[], &[chat("talk", "chats", json!({}))]);
    let later = json!({"version": 2, "roots": ["another shape"]});
    server.read_versions_again(&later.to_string());
    first_message(&mut server);
    assert_eq!(server.app().selected.as_deref(), Some("talk"));
    let texts = server.texts();
    assert!(server.shows("Update Pluto"), "{texts:?}");
    assert!(!server.shows("send it once more"), "{texts:?}");
    assert_eq!(server.holds(VERSIONS), later);
    assert!(server.copies(VERSIONS).is_empty());
}

/// Memories, instructions and a project's file, damaged: each page offers to start over.
#[test]
fn a_damaged_file_starts_over_when_asked() {
    for (path, fresh) in [
        (MEMORIES, json!({"version": 1, "memories": []})),
        (PROJECT_MEMORIES, json!({"version": 1, "memories": []})),
        (INSTRUCTIONS, json!({"version": 1})),
        // The server reads no file without a name.
        (PROJECT, json!({"version": 1, "name": "open"})),
    ] {
        let mut server = Server::holding(&[]);
        let open = |server: &mut Server| match path {
            PROJECT | PROJECT_MEMORIES => server.open_project(),
            _ => server.open_page(),
        };
        server.put_text(path, "{\"version\": 1, \"mem");
        open(&mut server);
        let texts = server.texts();
        assert!(server.shows("is damaged"), "{path}: {texts:?}");
        // Nothing by itself, nor when it is read again.
        server.click("Try again");
        server.serve();
        server.harness.run_steps(2);
        assert_eq!(server.files[path], "{\"version\": 1, \"mem", "{path}");
        assert!(server.copies(path).is_empty());

        // The copy cannot be written.
        server.full = true;
        server.click("Start over");
        server.serve();
        server.harness.run_steps(2);
        let texts = server.texts();
        assert!(server.shows("could not keep a copy"), "{path}: {texts:?}");
        assert_eq!(server.files[path], "{\"version\": 1, \"mem", "{path}");

        server.full = false;
        server.click("Start over");
        server.serve();
        server.harness.run_steps(2);
        assert_eq!(server.holds(path), fresh, "{path}");
        let copies = server.copies(path);
        assert_eq!(copies.len(), 1, "{path}");
        assert_eq!(copies[0].1, "{\"version\": 1, \"mem", "{path}");
        let copy = copies[0].0.to_owned();
        let texts = server.texts();
        assert!(server.shows(&copy), "{path}: {texts:?}");
        assert!(!server.shows("is damaged"), "{path}: {texts:?}");
    }
}

/// Only an update reads them.
#[test]
fn a_page_of_a_later_pluto_does_not_offer_to_start_over() {
    let later = json!({"version": 2, "memories": [], "about": "A nurse"});
    let mut server = Server::holding(&[(MEMORIES, later.clone()), (INSTRUCTIONS, later.clone())]);
    server.open_page();
    let texts = server.texts();
    let said = |wanted: &str| {
        texts
            .iter()
            .filter(|(text, _)| text.contains(wanted))
            .count()
    };
    assert_eq!(said("Update Pluto"), 2, "{texts:?}");
    assert_eq!(said("Start over"), 0, "{texts:?}");
    server
        .app()
        .apply_memory("memory-auto", RowAction::Toggle(false));
    server.serve();
    assert_eq!(server.holds(MEMORIES), later);
}

/// Repaired elsewhere since the page said that it was damaged.
#[test]
fn a_file_repaired_meanwhile_does_not_start_over() {
    let mut server = Server::holding(&[]);
    server.put_text(MEMORIES, DAMAGED[0]);
    server.open_page();
    server.put(MEMORIES, memory(&["Nurse"]));
    server.click("Start over");
    server.serve();
    server.harness.run_steps(2);
    assert_eq!(remembered(&server.holds(MEMORIES)), ["Nurse"]);
    assert!(server.copies(MEMORIES).is_empty());
    assert!(server.shows("Nurse"));
}

/// The instructions are read, but a project's copy of them is damaged.
#[test]
fn a_space_whose_instructions_are_damaged_is_given_them_all() {
    let held = json!({"version": 1, "about": "A nurse", "style": "Short"});
    let mut server = Server::holding(&[(INSTRUCTIONS, held)]);
    server.put_text(PROJECT_INSTRUCTIONS, DAMAGED[0]);
    server.open_page();
    server.type_after("A nurse", ", in Lyon");
    server.click("Save");
    server.serve();
    server.harness.run_steps(3);
    let texts = server.texts();
    assert!(server.shows("is damaged"), "{texts:?}");
    assert_eq!(server.files[PROJECT_INSTRUCTIONS], DAMAGED[0]);
    server.click("Start over");
    server.serve();
    server.harness.run_steps(3);
    let now = server.holds(PROJECT_INSTRUCTIONS);
    let given = (&now["about"], &now["style"]);
    assert_eq!(given, (&json!("A nurse, in Lyon"), &json!("Short")));
    assert_eq!(server.copies(PROJECT_INSTRUCTIONS).len(), 1);
    let texts = server.texts();
    assert!(!server.shows("is damaged"), "{texts:?}");
}

/// The drop comes while the instructions that a new space waits for are read.
#[test]
fn a_new_space_gets_the_instructions_once_the_connection_is_back() {
    let held = json!({"version": 1, "about": "A nurse"});
    let mut server = Server::holding(&[(INSTRUCTIONS, held.clone())]);
    server.app().share_instructions("/x/chat-projects/o");
    server.drop_connection();
    let texts = server.texts();
    assert!(
        server.shows("do not have your custom instructions yet"),
        "{texts:?}"
    );
    server.come_back();
    server.serve();
    assert_eq!(server.holds(PROJECT_INSTRUCTIONS), held);
}

/// Nothing says that the server renamed it.
#[test]
fn a_rename_lost_with_the_connection_is_not_told_as_done() {
    let held = json!({"version": 1, "name": "open"});
    let mut server = Server::holding(&[(PROJECT, held)]);
    server.app().rename_chat_project("open", "Notes");
    server.drop_connection();
    let texts = server.texts();
    assert!(!server.shows("was renamed"), "{texts:?}");
    assert!(!server.shows("Nothing was changed"), "{texts:?}");
    assert!(server.shows("its chats still know it as"), "{texts:?}");
}

/// The server renamed it, then answered no more.
#[test]
fn a_rename_that_was_made_is_told_as_done() {
    let held = json!({"version": 1, "name": "open"});
    let mut server = Server::holding(&[(PROJECT, held)]);
    server.app().rename_chat_project("open", "Notes");
    let renamed = json!({"kind": "project.updated", "sequence": 9, "project": {"id": "open",
        "title": "Notes", "workspaceRoot": "/x/chat-projects/o"}});
    let event = Event::Data(Route::Shell, renamed);
    server.events.send(event).expect("the client listens");
    server.harness.run_steps(2);
    server.drop_connection();
    let texts = server.texts();
    assert!(server.shows("The project was renamed"), "{texts:?}");
}

/// The older server empties a file before it writes it.
#[test]
fn a_file_met_while_it_is_written_is_not_new() {
    let mut server = Server::holding(&[(MEMORIES, memory(&["Nurse"]))]);
    server.open_page();
    server.emptied = Some(MEMORIES);
    server
        .app()
        .apply_memory("memory-auto", RowAction::Toggle(false));
    server.serve();
    let held = server.holds(MEMORIES);
    assert_eq!(remembered(&held), ["Nurse"]);
    assert_eq!(held["auto"], false);
}

/// Nothing is there to keep, but nobody knows what is gone.
#[test]
fn a_file_that_stays_empty_is_damaged() {
    let mut server = Server::holding(&[]);
    server.put_text(MEMORIES, "");
    server.open_page();
    let texts = server.texts();
    assert!(!server.shows("No saved memories"), "{texts:?}");
    assert!(server.shows("is empty"), "{texts:?}");
    server
        .app()
        .apply_memory("memory-auto", RowAction::Toggle(false));
    server.serve();
    assert_eq!(server.files[MEMORIES], "");
    server.harness.run_steps(2);
    server.click("Start over");
    server.serve();
    let fresh = json!({"version": 1, "memories": []});
    assert_eq!(server.holds(MEMORIES), fresh);
    assert!(server.copies(MEMORIES).is_empty());

    // The versions do not wait to be asked.
    let mut server = Server::with_threads(&[], &[chat("talk", "chats", json!({}))]);
    server.read_versions_again("");
    first_message(&mut server);
    assert_ne!(server.app().selected.as_deref(), Some("talk"));
    assert!(server.shows("The chat versions were damaged"));
    assert!(server.copies(VERSIONS).is_empty());
}
