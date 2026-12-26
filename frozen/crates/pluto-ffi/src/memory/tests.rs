use std::collections::BTreeMap;
use std::sync::Arc;

use pluto_core::protocol::{Event, NO_SUCH_FILE, Route};
use serde_json::{Value, json};

use super::*;
use crate::session::fake_server::{self, Server};

const MEMORIES: &str = "/x/chats/.pluto/memory.json";
const INSTRUCTIONS: &str = "/x/chats/.pluto/instructions.json";
const NOVELS: &str = "/x/chat-projects/novel/.pluto/instructions.json";

/// The phone, and a server that keeps files.
struct Phone {
    core: Arc<Core>,
    server: Server,
    files: BTreeMap<String, String>,
    /// Why no file can be read, and which one cannot be written.
    unreadable: Option<&'static str>,
    locked: Option<&'static str>,
}

impl Phone {
    fn holding(files: &[(&str, Value)]) -> Self {
        let core = fake_server::core();
        let server = connected(&core);
        let files = files.iter();
        let files = files.map(|(path, held)| ((*path).to_owned(), held.to_string()));
        Self {
            core,
            server,
            files: files.collect(),
            unreadable: None,
            locked: None,
        }
    }

    /// Opens the page, whose files are read.
    fn open_page(&mut self) {
        self.core.personalization_load();
        self.serve();
    }

    /// Answers until the phone asks for no more.
    fn serve(&mut self) {
        while self.serve_once() {}
    }

    /// Answers what the phone asked so far; whether it asked anything.
    fn serve_once(&mut self) -> bool {
        let requests = self.server.requests();
        let any = !requests.is_empty();
        for (key, method, payload) in requests {
            let answer = match method {
                "projects.readFile" => self.read_file(&payload),
                "projects.writeFile" => self.write_file(&payload),
                _ => continue,
            };
            let answer = answer.as_ref().map_err(String::as_str).cloned();
            self.server.replies(&self.core, &key, answer);
        }
        any
    }

    fn path(payload: &Value) -> String {
        let text = |field: &str| payload[field].as_str().expect("text");
        format!("{}/{}", text("cwd"), text("relativePath"))
    }

    fn read_file(&self, payload: &Value) -> Result<Value, String> {
        if let Some(why) = self.unreadable {
            return Err(why.into());
        }
        let Some(contents) = self.files.get(&Self::path(payload)) else {
            return Err(NO_SUCH_FILE.into());
        };
        Ok(json!({"contents": contents, "byteLength": contents.len(), "truncated": false}))
    }

    fn write_file(&mut self, payload: &Value) -> Result<Value, String> {
        let path = Self::path(payload);
        if self.locked == Some(path.as_str()) {
            return Err("The disk is full.".into());
        }
        let contents = payload["contents"].as_str().expect("text");
        self.files.insert(path, contents.to_owned());
        Ok(json!({}))
    }

    fn holds(&self, path: &str) -> Value {
        let file = self.files.get(path);
        file.map_or(Value::Null, |held| {
            serde_json::from_str(held).expect("JSON")
        })
    }

    fn put(&mut self, path: &str, held: Value) {
        self.files.insert(path.into(), held.to_string());
    }

    fn page(&self) -> PersonalizationView {
        self.core.personalization()
    }

    fn listed(&self) -> Vec<String> {
        let entries = self.page().entries.into_iter();
        entries.map(|entry| entry.text).collect()
    }

    fn toast(&self) -> String {
        let app = self.core.hub.lock();
        app.session
            .toast
            .clone()
            .map(|(text, _)| text)
            .unwrap_or_default()
    }
}

fn connected(core: &Arc<Core>) -> Server {
    let server = fake_server::online_with(
        core,
        json!({"settings": {}, "scratchWorkspaceRoot": "/x/scratch"}),
    );
    let project = |id: &str, root: &str| json!({"id": id, "title": id, "workspaceRoot": root});
    let list = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1, "threads": [],
        "projects": [project("chats", "/x/chats"), project("novel", "/x/chat-projects/novel"),
            project("code", "/x/code")]}});
    server.says(core, Event::Data(Route::Shell, list));
    server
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

/// The server's words for a file that is there and that it could not read.
#[test]
fn memories_that_could_not_be_read_are_not_an_empty_list() {
    let mut phone = Phone::holding(&[(MEMORIES, memory(&["Nurse"]))]);
    let why = "Failed to read workspace file '.pluto/memory.json' in '/x/chats'.";
    phone.unreadable = Some(why);
    phone.open_page();
    assert_eq!(phone.page().memory_error.as_deref(), Some(why));
    phone.unreadable = None;
    phone.open_page();
    assert_eq!(phone.listed(), ["Nurse"]);

    // The same, just before a change.
    phone.unreadable = Some(why);
    phone.core.change_memory(MemoryChange::Learn { on: false });
    phone.serve();
    assert_eq!(phone.holds(MEMORIES), memory(&["Nurse"]));
    assert!(
        phone.toast().starts_with("Nothing changed: Failed"),
        "{}",
        phone.toast()
    );
    assert_eq!(phone.page().memory_error.as_deref(), Some(why));
}

#[test]
fn a_memory_that_could_not_be_saved_stays_to_be_saved_again() {
    let mut phone = Phone::holding(&[(MEMORIES, memory(&["Nurse", "Tall"]))]);
    phone.open_page();
    phone.locked = Some(MEMORIES);
    let text = "Allergic to nuts".to_owned();
    phone.core.change_memory(MemoryChange::Add { text });
    phone.serve();
    let (id, text) = ("Tall".to_owned(), "Short".to_owned());
    phone.core.change_memory(MemoryChange::Edit { id, text });
    phone.serve();
    assert_eq!(phone.listed(), ["Short", "Allergic to nuts", "Nurse"]);
    assert!(phone.page().entries[1].when.starts_with("Not saved"));
    assert!(
        phone.toast().contains("The disk is full."),
        "{}",
        phone.toast()
    );

    // Saved again from its menu, once.
    phone.locked = None;
    for entry in &phone.page().entries[..2] {
        let (id, text) = (entry.id.clone(), entry.text.clone());
        phone.core.change_memory(MemoryChange::Edit { id, text });
        phone.serve();
    }
    let held = phone.holds(MEMORIES);
    assert_eq!(remembered(&held), ["Nurse", "Short", "Allergic to nuts"]);
    assert_eq!(phone.listed(), ["Allergic to nuts", "Short", "Nurse"]);
}

/// Both wait for the file to be read when the server stops answering.
#[test]
fn two_refused_edits_of_a_memory_wait_once_with_the_last_text() {
    let mut phone = Phone::holding(&[(MEMORIES, memory(&["Nurse", "Tall"]))]);
    phone.open_page();
    phone.unreadable = Some("Too late.");
    for text in ["Short", "Shorter"] {
        let (id, text) = ("Tall".to_owned(), text.to_owned());
        phone.core.change_memory(MemoryChange::Edit { id, text });
    }
    phone.serve();
    phone.unreadable = None;
    phone.open_page();
    assert_eq!(phone.listed(), ["Shorter", "Nurse"]);
    let (id, text) = ("Tall".to_owned(), "Tiny".to_owned());
    phone.core.change_memory(MemoryChange::Edit { id, text });
    phone.serve();
    assert_eq!(phone.listed(), ["Tiny", "Nurse"]);
}

/// The second is saved: the first is no text that waits.
#[test]
fn an_edit_refused_before_a_newer_one_is_forgotten() {
    let mut phone = Phone::holding(&[(MEMORIES, memory(&["Nurse", "Tall"]))]);
    phone.open_page();
    let edit = |phone: &Phone, text: &str| {
        let (id, text) = ("Tall".to_owned(), text.to_owned());
        phone.core.change_memory(MemoryChange::Edit { id, text });
    };
    edit(&phone, "Short");
    // The file is read; the writing of the first edit is on its way.
    phone.serve_once();
    edit(&phone, "Shorter");
    phone.locked = Some(MEMORIES);
    phone.serve_once();
    phone.locked = None;
    phone.serve();
    assert_eq!(remembered(&phone.holds(MEMORIES)), ["Nurse", "Shorter"]);
    assert_eq!(phone.listed(), ["Shorter", "Nurse"]);
}

/// What waits is not out of sight because the file cannot be read.
#[test]
fn memories_that_wait_are_listed_without_the_file() {
    let mut phone = Phone::holding(&[(MEMORIES, memory(&["Nurse"]))]);
    phone.open_page();
    phone.unreadable = Some("Too late.");
    let text = "Tall".to_owned();
    phone.core.change_memory(MemoryChange::Add { text });
    phone.serve();
    assert!(phone.page().memory_error.is_some());
    assert_eq!(phone.listed(), ["Tall"]);
}

const TORN: &str = "{\"version\": 1, \"mem";

/// Nothing by itself: the button of the page, then where what the file held is.
#[test]
fn a_damaged_file_starts_over_when_asked() {
    for path in [MEMORIES, INSTRUCTIONS] {
        let mut phone = Phone::holding(&[]);
        phone.files.insert(path.into(), TORN.into());
        phone.open_page();
        let page = phone.page();
        let (error, damaged) = if path == MEMORIES {
            (page.memory_error, page.memory_damaged)
        } else {
            (page.instructions_error, page.instructions_damaged)
        };
        let error = error.expect("an error");
        assert!(damaged && error.contains("is damaged"), "{error}");
        assert_eq!(phone.files.len(), 1);
        if path == MEMORIES {
            phone.core.start_memories_over();
        } else {
            phone.core.start_instructions_over();
        }
        phone.serve();
        assert_eq!(phone.holds(path)["version"], 1);
        let start = path.replace(".json", ".damaged-");
        let mut copies = phone.files.iter();
        let copy = copies.find(|(file, _)| file.starts_with(&start));
        let (copy, held) = copy.expect("a copy");
        assert_eq!(held, TORN);
        assert!(phone.toast().contains(copy), "{}", phone.toast());
        let page = phone.page();
        assert_eq!((page.memory_error, page.instructions_error), (None, None));
    }
}

/// The instructions of the page are whole, but not the copy that a project has.
#[test]
fn a_space_whose_instructions_are_damaged_is_given_them_all() {
    let held = json!({"version": 1, "about": "A nurse", "style": "Short"});
    let mut phone = Phone::holding(&[(INSTRUCTIONS, held)]);
    phone.files.insert(NOVELS.into(), TORN.into());
    phone.open_page();
    assert_eq!(phone.page().spaces_error, None);
    phone
        .core
        .save_instructions("A doctor".into(), "Short".into());
    phone.serve();
    let error = phone.page().spaces_error.expect("an error");
    assert!(error.contains("is damaged"), "{error}");
    assert_eq!(phone.files[NOVELS], TORN);
    phone.core.start_instructions_over();
    phone.serve();
    let now = phone.holds(NOVELS);
    let given = (&now["about"], &now["style"]);
    assert_eq!(given, (&json!("A doctor"), &json!("Short")));
    let page = phone.page();
    assert_eq!((page.spaces_error, page.unsaved), (None, false));
}

#[test]
fn a_file_of_a_later_pluto_says_to_update() {
    let later = json!({"version": 2, "memories": []});
    let mut phone = Phone::holding(&[(MEMORIES, later.clone())]);
    phone.open_page();
    let page = phone.page();
    let error = page.memory_error.expect("an error");
    assert!(error.contains("Update Pluto"), "{error}");
    assert!(!page.memory_damaged);
    phone.core.start_memories_over();
    phone.serve();
    assert_eq!(phone.holds(MEMORIES), later);
    assert_eq!(phone.files.len(), 1);
}

/// Several changes in a row, faster than the server answers.
#[test]
fn quick_changes_are_all_kept() {
    let mut phone = Phone::holding(&[(MEMORIES, memory(&["Nurse", "Tall"]))]);
    phone.open_page();
    phone.put(MEMORIES, memory(&["Nurse", "Tall", "In Lyon"]));
    phone
        .core
        .change_memory(MemoryChange::Forget { id: "Nurse".into() });
    phone
        .core
        .change_memory(MemoryChange::Forget { id: "Tall".into() });
    phone.serve();
    assert_eq!(remembered(&phone.holds(MEMORIES)), ["In Lyon"]);
}

/// One field changed here, the other on the computer meanwhile.
#[test]
fn an_instruction_changed_elsewhere_stays() {
    let held =
        |style: &str| json!({"version": 1, "about": "A nurse", "style": style, "later": "kept"});
    let mut phone = Phone::holding(&[(INSTRUCTIONS, held("Short")), (NOVELS, held("Short"))]);
    phone.open_page();
    let before = phone.page().generation;
    phone.put(INSTRUCTIONS, held("Long"));
    phone.put(NOVELS, held("Long"));
    let about = "A nurse, in Lyon ".to_owned();
    phone.core.save_instructions(about, "Short".into());
    phone.serve();
    for path in [INSTRUCTIONS, NOVELS] {
        let now = phone.holds(path);
        assert_eq!(now["about"], "A nurse, in Lyon", "{path}: {now}");
        assert_eq!(now["style"], "Long", "{path}: {now}");
        assert_eq!(now["later"], "kept", "{path}: {now}");
    }
    // The field shows what the computer wrote.
    let page = phone.page();
    assert_ne!(page.generation, before);
    assert_eq!(page.instructions[1].text, "Long");
    assert!(!page.unsaved);
    assert_eq!(phone.toast(), "Instructions saved");
}

/// What was handed to Save stays to be saved again, and the page may be left meanwhile.
#[test]
fn instructions_that_could_not_be_saved_are_offered_again() {
    let mut phone = Phone::holding(&[(INSTRUCTIONS, json!({"version": 1, "about": "A nurse"}))]);
    phone.open_page();
    phone.locked = Some(INSTRUCTIONS);
    phone
        .core
        .save_instructions("A doctor".into(), String::new());
    phone.serve();
    phone.open_page();
    let page = phone.page();
    assert!(page.unsaved && !page.saving);
    assert_eq!(page.instructions[0].text, "A doctor");
    assert_eq!(page.instructions[0].saved, "A nurse");
    assert!(
        phone.toast().contains("were not saved"),
        "{}",
        phone.toast()
    );
    phone.locked = None;
    phone
        .core
        .save_instructions("A doctor".into(), String::new());
    phone.serve();
    assert_eq!(phone.holds(INSTRUCTIONS)["about"], "A doctor");
    assert!(!phone.page().unsaved);

    // Refused by a project alone.
    phone.locked = Some(NOVELS);
    phone
        .core
        .save_instructions("A dentist".into(), String::new());
    phone.serve();
    let page = phone.page();
    assert_eq!(
        (page.unsaved, page.instructions[0].saved.as_str()),
        (true, "A dentist")
    );
    phone.locked = None;
    phone
        .core
        .save_instructions("A dentist".into(), String::new());
    phone.serve();
    assert_eq!(phone.holds(NOVELS)["about"], "A dentist");
    assert!(!phone.page().unsaved);
}

#[test]
fn instructions_given_up_are_the_saved_ones_again() {
    let mut phone = Phone::holding(&[(INSTRUCTIONS, json!({"version": 1, "about": "A nurse"}))]);
    phone.open_page();
    phone.locked = Some(INSTRUCTIONS);
    phone
        .core
        .save_instructions("A doctor".into(), String::new());
    phone.serve();
    let before = phone.page().generation;
    phone.core.discard_instructions();
    let page = phone.page();
    assert_ne!(page.generation, before);
    assert_eq!(
        (page.unsaved, page.instructions[0].text.as_str()),
        (false, "A nurse")
    );
}

#[test]
fn a_drop_gives_back_what_was_on_its_way() {
    let mut phone = Phone::holding(&[(MEMORIES, memory(&["Nurse"]))]);
    phone.open_page();
    let text = "Tall".to_owned();
    phone.core.change_memory(MemoryChange::Add { text });
    phone
        .core
        .save_instructions("A nurse".into(), String::new());
    let Phone {
        core,
        server,
        files,
        ..
    } = phone;
    server.hangs_up(&core);
    let page = core.personalization();
    assert!(page.unsaved && !page.saving && !page.changing);
    assert!(page.memory_error.is_some());
    // Back on the page, with the connection.
    let server = connected(&core);
    let (unreadable, locked) = (None, None);
    let mut phone = Phone {
        core,
        server,
        files,
        unreadable,
        locked,
    };
    phone.open_page();
    assert_eq!(phone.listed(), ["Tall", "Nurse"]);
    assert_eq!(phone.page().instructions[0].text, "A nurse");
}

/// Without a connection, a change is not lost in silence either.
#[test]
fn a_change_without_a_connection_is_kept() {
    let mut phone = Phone::holding(&[]);
    phone.open_page();
    let Phone { core, server, .. } = phone;
    server.hangs_up(&core);
    let text = "Tall".to_owned();
    core.change_memory(MemoryChange::Add { text });
    let toast = core.hub.lock().session.toast.clone();
    let toast = toast.map(|(text, _)| text).unwrap_or_default();
    assert!(toast.contains("What you wrote is kept"), "{toast}");
}

#[test]
fn memory_times_read_like_the_desktop() {
    let now = chrono::Utc::now();
    let ago = |s: i64| (now - chrono::Duration::seconds(s)).to_rfc3339();
    assert_eq!(relative(&ago(10), now), "just now");
    assert_eq!(relative(&ago(300), now), "5m ago");
    assert_eq!(relative(&ago(3 * 86_400), now), "3d ago");
}
