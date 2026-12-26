//! Personalization (`#memory`, after the desktop's `memory_settings.rs`):
//! the custom instructions every chat gets ("About you", "How chats should
//! respond", in each chat space's `.pluto/instructions.json`, the temporary
//! one included), and what Chat remembers about the user (the chat space's
//! `.pluto/memory.json`): Use memory, Learn from chats, Add a memory, Delete
//! all memories, then the saved memories with Edit and Forget. Every change
//! is made to the file as it is then (the core's `chat_files`).
//!
//! The instructions being typed stay in the interface until Save. What was
//! saved and that the server did not take stays in the session: the page
//! offers it again.

use pluto_core::chat_files::{
    self, Change, ChatFile, ChatFiles, FileKind, LaggingSpaces, Request, Settled, StartedOver,
    Unreadable, Unsaved,
};
use pluto_core::spaces::Space;
use serde_json::Value;

use crate::session::Session;
use crate::{App, Core};

/// `INSTRUCTION_FIELDS`: key, title, description.
const FIELDS: [(&str, &str, &str); 2] = [
    (
        "about",
        "About you",
        "What chats should know about you: your name, your work, what you're into.",
    ),
    (
        "style",
        "How chats should respond",
        "Tone, length, format, language: how you like answers.",
    ),
];

/// What the page shows, and what it could not save.
#[derive(Default)]
pub struct Personalization {
    files: ChatFiles,
    lagging: LaggingSpaces,
    /// The instructions handed to Save, until the chat space has them.
    sent: Option<[String; 2]>,
    /// The first failure of the instructions on their way.
    refusal: Option<String>,
    /// What the fields of the instructions hold, but for what is being typed.
    fields: [String; 2],
    /// Counts the times that the fields start over.
    generation: u64,
    /// Memories that could not be saved: their id and text, the newest last.
    unsaved: Vec<(String, String)>,
}

/// A change of the memory file, applied to its latest contents.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum MemoryChange {
    Add { text: String },
    Edit { id: String, text: String },
    Forget { id: String },
    Clear,
    Enabled { on: bool },
    Learn { on: bool },
}

impl From<MemoryChange> for chat_files::MemoryChange {
    fn from(change: MemoryChange) -> Self {
        match change {
            MemoryChange::Add { text } => Self::Set {
                id: chat_files::new_memory_id(),
                text,
            },
            MemoryChange::Edit { id, text } => Self::Set { id, text },
            MemoryChange::Forget { id } => Self::Forget { id },
            MemoryChange::Clear => Self::Clear,
            MemoryChange::Enabled { on } => Self::Enabled(on),
            MemoryChange::Learn { on } => Self::Learn(on),
        }
    }
}

/// What the toast says once `change` is written in `memory`.
fn done(change: &chat_files::MemoryChange, memory: &Value) -> Option<&'static str> {
    use chat_files::MemoryChange;
    match change {
        MemoryChange::Set { id, .. } => {
            let mut entries = memory["memories"].as_array().into_iter().flatten();
            let entry = entries.find(|entry| entry["id"] == id.as_str())?;
            let new = entry["createdAt"] == entry["updatedAt"];
            Some(if new { "Memory added" } else { "Memory saved" })
        }
        MemoryChange::Forget { .. } => Some("Memory forgotten"),
        MemoryChange::Clear => Some("All memories deleted"),
        MemoryChange::Enabled(_) | MemoryChange::Learn(_) => None,
    }
}

/// An instructions file's fields; empty when it lacks them.
fn instructions(file: &Value) -> [String; 2] {
    FIELDS.map(|(key, ..)| file[key].as_str().unwrap_or_default().to_owned())
}

/// `relative_time_label`.
fn relative(iso: &str, now: chrono::DateTime<chrono::Utc>) -> String {
    let Some(date) = pluto_core::timeline::parse_time(iso) else {
        return String::new();
    };
    let seconds = (now - date).num_seconds();
    match seconds {
        ..60 => "just now".into(),
        60..3600 => format!("{}m ago", seconds / 60),
        3600..86_400 => format!("{}h ago", seconds / 3600),
        _ => format!("{}d ago", seconds / 86_400),
    }
}

/// The chat space's file of `kind`, once the space exists.
fn chats_file(session: &Session, kind: FileKind) -> Option<ChatFile> {
    let chats = session.space_project(Space::Chats)?;
    Some(ChatFile::new(kind, &chats.workspace_root))
}

/// The folders of the chat spaces, which all have the instructions.
fn chat_roots(session: &Session) -> Vec<String> {
    let projects = session.state.projects.iter();
    let chats = projects.filter(|project| session.project_space(project).is_chat());
    chats
        .map(|project| project.workspace_root.clone())
        .collect()
}

/// Whether a chat space is being given the instructions.
fn saving(session: &Session) -> bool {
    let files = &session.personalization.files;
    let mut roots = chat_roots(session).into_iter();
    roots.any(|root| files.changing(&ChatFile::new(FileKind::Instructions, root)))
}

fn ask(session: &mut Session, request: Option<Request>) {
    let Some(request) = request else {
        return;
    };
    let key = request.key.clone();
    session.request(request.key, request.method, request.payload);
    // Without a connection, the answer is there already.
    if let Some(answer) = session.replies.remove(&key) {
        answered(session, &key, &answer);
    }
}

/// Takes the answer to a request about the chat spaces' files. False when
/// `key` is another's.
pub fn answered(session: &mut Session, key: &str, answer: &Result<Value, String>) -> bool {
    if !ChatFiles::asked(key) {
        return false;
    }
    if let Some(answered) = session.personalization.files.answered(key, answer) {
        if let Some(over) = answered.started_over {
            started_over(session, &answered.file, &over);
        }
        if let Some(changes) = answered.settled {
            settled(session, changes);
        }
        follow_fields(session);
        ask(session, answered.next);
    }
    true
}

/// A damaged file was replaced: says so, and where what it held is.
fn started_over(session: &mut Session, file: &ChatFile, over: &StartedOver) {
    let title = match file.kind {
        FileKind::Memory => "The memories start over",
        _ => "The instructions start over",
    };
    session.show_toast(format!("{title}. {}", over.kept(file)));
}

/// The chat spaces that could not take the instructions because their copy is
/// damaged.
fn damaged_spaces(page: &Personalization) -> Vec<ChatFile> {
    let lagging = page.lagging.roots();
    lagging
        .map(|root| ChatFile::new(FileKind::Instructions, root))
        .filter(|file| page.files.damaged(file))
        .collect()
}

/// The connection is gone: the page says so, and offers again what was on
/// its way.
pub fn lost(session: &mut Session) {
    for changes in session.personalization.files.lost() {
        settled(session, changes);
    }
}

/// The fields start over when the file holds something else than they do.
fn follow_fields(session: &mut Session) {
    let Some(file) = chats_file(session, FileKind::Instructions) else {
        return;
    };
    let page = &mut session.personalization;
    let held = page.files.shown(&file).and_then(Result::ok);
    let held = held.map(|held| instructions(&held));
    if let Some(now) = page.sent.clone().or(held)
        && now != page.fields
    {
        page.fields = now;
        page.generation += 1;
    }
}

/// Changes were saved, or come back.
fn settled(session: &mut Session, settled: Settled) {
    let toast = match settled.file.kind {
        FileKind::Memory => memories_settled(&mut session.personalization, settled),
        FileKind::Instructions => instructions_settled(session, settled),
        // The phone changes neither.
        FileKind::Project | FileKind::Versions => None,
    };
    if let Some(toast) = toast {
        session.show_toast(toast);
    }
}

fn memories_settled(page: &mut Personalization, settled: Settled) -> Option<String> {
    let changes = settled
        .changes
        .into_iter()
        .filter_map(|change| match change {
            Change::Memory(change) => Some(change),
            _ => None,
        });
    let why = match settled.result {
        Ok(()) => {
            let memory = page.files.shown(&settled.file)?.ok()?;
            let said = changes
                .filter_map(|change| done(&change, &memory))
                .next_back()?;
            return Some(said.into());
        }
        Err(Unsaved::Unread(reason)) => format!("Nothing changed: {reason}"),
        Err(Unsaved::Unwritten(reason)) => format!("The memories were not saved: {reason}"),
    };
    let before = page.unsaved.len();
    for change in changes {
        if let chat_files::MemoryChange::Set { id, text } = change {
            page.unsaved.push((id, text));
        }
    }
    let kept = page.unsaved.len() > before;
    Some(if kept {
        format!("{why} What you wrote is kept in the list.")
    } else {
        why
    })
}

fn instructions_settled(session: &mut Session, settled: Settled) -> Option<String> {
    let main = chats_file(session, FileKind::Instructions).as_ref() == Some(&settled.file);
    let page = &mut session.personalization;
    match settled.result {
        Ok(()) if main => page.sent = None,
        Ok(()) => {}
        Err(why) => {
            page.refusal.get_or_insert(why.reason().to_owned());
            for change in settled.changes {
                if let Change::Instructions { about, style } = change
                    && !main
                {
                    page.lagging.refused(&settled.file.root, [about, style]);
                }
            }
        }
    }
    if saving(session) {
        return None;
    }
    let page = &mut session.personalization;
    Some(match page.refusal.take() {
        None => "Instructions saved".into(),
        Some(error) if page.sent.is_some() => format!("The instructions were not saved: {error}"),
        Some(error) => format!("Some chats do not have the new instructions yet: {error}"),
    })
}

/// One custom instruction: its title, help and saved text.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Instruction {
    pub title: String,
    pub description: String,
    pub saved: String,
    /// What its field starts with: the saved text, or the one that is not
    /// saved yet.
    pub text: String,
}

/// A saved memory, with when it was saved or updated.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MemoryEntry {
    pub id: String,
    pub text: String,
    pub when: String,
}

/// The Personalization page.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PersonalizationView {
    /// Chat was opened once on the computer (its space exists).
    pub has_chats: bool,
    pub instructions_loading: bool,
    pub instructions_error: Option<String>,
    /// They can start over: what the file holds is kept in a copy beside it.
    pub instructions_damaged: bool,
    /// Why some chats cannot take the instructions, until their copy starts
    /// over.
    pub spaces_error: Option<String>,
    pub instructions: Vec<Instruction>,
    /// The fields start over each time this changes.
    pub generation: u64,
    pub saving: bool,
    /// Save has something to try again, whatever the fields hold.
    pub unsaved: bool,
    pub memory_loading: bool,
    pub memory_error: Option<String>,
    /// The memories can start over, like the instructions.
    pub memory_damaged: bool,
    pub enabled: bool,
    pub learn: bool,
    /// The newest first. Those that are not saved yet are there even when the
    /// others cannot be read.
    pub entries: Vec<MemoryEntry>,
    /// A change is on its way.
    pub changing: bool,
}

fn view(app: &App) -> PersonalizationView {
    let session = &app.session;
    let page = &session.personalization;
    let memory_file = chats_file(session, FileKind::Memory);
    let instructions_file = chats_file(session, FileKind::Instructions);
    let shown = |file: &Option<ChatFile>| page.files.shown(file.as_ref()?);
    let (memory, held) = (shown(&memory_file), shown(&instructions_file));
    let saving = saving(session);
    let saved = match &held {
        Some(Ok(held)) => instructions(held),
        _ => Default::default(),
    };
    let texts = page.sent.clone().unwrap_or_else(|| saved.clone());
    let fields = FIELDS.iter().zip(saved.into_iter().zip(texts));
    let known = match &memory {
        Some(Ok(memory)) => Some(memory),
        _ => None,
    };
    let is_on = |key: &str| known.is_none_or(|memory| memory[key] != false);
    let is_damaged = |file: &Option<ChatFile>| {
        let file = file.as_ref();
        file.is_some_and(|file| page.files.damaged(file))
    };
    let spaces = damaged_spaces(page);
    let spaces = spaces
        .first()
        .and_then(|file| page.files.shown(file)?.err());
    let words = |error: &Unreadable| error.reason().to_owned();
    PersonalizationView {
        has_chats: memory_file.is_some(),
        instructions_loading: held.is_none(),
        instructions_error: held.and_then(Result::err).map(words),
        instructions_damaged: is_damaged(&instructions_file),
        spaces_error: spaces.map(words),
        instructions: fields
            .map(|((_, title, description), (saved, text))| Instruction {
                title: (*title).into(),
                description: (*description).into(),
                saved,
                text,
            })
            .collect(),
        generation: page.generation,
        saving,
        unsaved: !saving && (page.sent.is_some() || !page.lagging.is_empty()),
        memory_loading: memory.is_none(),
        enabled: is_on("enabled"),
        learn: is_on("auto"),
        entries: entries(known.map_or(&Value::Null, |memory| memory), &page.unsaved),
        memory_damaged: is_damaged(&memory_file),
        changing: memory_file.is_some_and(|file| page.files.changing(&file)),
        memory_error: memory.and_then(Result::err).map(words),
    }
}

/// The memories, the newest first; before them, with their text as written,
/// those that could not be saved.
fn entries(memory: &Value, unsaved: &[(String, String)]) -> Vec<MemoryEntry> {
    let now = chrono::Utc::now();
    let saved = memory["memories"].as_array().into_iter().flatten().rev();
    let saved = saved.filter(|entry| !unsaved.iter().any(|(id, _)| entry["id"] == id.as_str()));
    let not_saved = unsaved.iter().rev().map(|(id, text)| MemoryEntry {
        id: id.clone(),
        text: text.clone(),
        when: "Not saved. Edit it to try again.".into(),
    });
    let saved = saved.map(|entry| {
        let created = entry["createdAt"].as_str().unwrap_or_default();
        let updated = entry["updatedAt"].as_str().unwrap_or(created);
        let verb = if updated == created {
            "Saved"
        } else {
            "Updated"
        };
        MemoryEntry {
            id: entry["id"].as_str().unwrap_or_default().to_owned(),
            text: entry["text"].as_str().unwrap_or_default().to_owned(),
            when: format!("{verb} {}", relative(updated, now)),
        }
    });
    not_saved.chain(saved).collect()
}

#[uniffi::export]
impl Core {
    /// Reads the chat space's memories and instructions (the page opened,
    /// or Retry).
    pub fn personalization_load(&self) {
        self.update(|app, _| {
            for kind in [FileKind::Memory, FileKind::Instructions] {
                if let Some(file) = chats_file(&app.session, kind) {
                    let request = app.session.personalization.files.read(&file);
                    ask(&mut app.session, request);
                }
            }
            for file in damaged_spaces(&app.session.personalization) {
                let request = app.session.personalization.files.read(&file);
                ask(&mut app.session, request);
            }
        });
    }

    /// Replaces the damaged memory file by a new one, once what it holds is
    /// kept in a copy beside it.
    pub fn start_memories_over(&self) {
        self.update(|app, _| {
            if let Some(file) = chats_file(&app.session, FileKind::Memory) {
                let request = app.session.personalization.files.start_over(&file, None);
                ask(&mut app.session, request);
            }
        });
    }

    /// The same for the instructions, or for the copies of them that the other
    /// chat spaces have, which are given the saved ones.
    pub fn start_instructions_over(&self) {
        self.update(|app, _| {
            let session = &mut app.session;
            let Some(file) = chats_file(session, FileKind::Instructions) else {
                return;
            };
            let page = &mut session.personalization;
            if page.files.damaged(&file) {
                let request = page.files.start_over(&file, None);
                return ask(session, request);
            }
            let Some(Ok(held)) = page.files.shown(&file) else {
                return;
            };
            let [about, style] = instructions(&held).map(Some);
            for file in damaged_spaces(page) {
                let page = &mut session.personalization;
                page.lagging.caught_up(&file.root);
                let (about, style) = (about.clone(), style.clone());
                let given = Change::Instructions { about, style };
                let request = page.files.start_over(&file, Some(given));
                ask(session, request);
            }
        });
    }

    pub fn personalization(&self) -> PersonalizationView {
        self.read(view)
    }

    /// Saves the instructions that differ from the saved ones in every chat
    /// space, and in those that refused the last ones what they lack.
    pub fn save_instructions(&self, about: String, style: String) {
        self.update(|app, _| {
            let session = &mut app.session;
            let roots = chat_roots(session);
            let Some(file) = chats_file(session, FileKind::Instructions) else {
                return;
            };
            let page = &mut session.personalization;
            let Some(Ok(held)) = page.files.shown(&file) else {
                return;
            };
            let mut texts = [about, style].map(|text| text.trim().to_owned());
            let mut edited = [None, None];
            for ((text, saved), edited) in
                texts.iter_mut().zip(instructions(&held)).zip(&mut edited)
            {
                if *text == saved.trim() {
                    *text = saved;
                } else {
                    *edited = Some(text.clone());
                }
            }
            if edited.iter().any(Option::is_some) {
                page.sent = Some(texts.clone());
            }
            page.fields = texts;
            for (root, change) in page.lagging.changes(roots, edited) {
                let request = session.personalization.files.change(&root, change);
                ask(session, request);
            }
        });
    }

    /// Cancel: the fields hold the saved instructions again.
    pub fn discard_instructions(&self) {
        self.update(|app, _| {
            let page = &mut app.session.personalization;
            page.sent = None;
            page.lagging = Default::default();
            page.generation += 1;
            follow_fields(&mut app.session);
        });
    }

    /// Makes `change` to the memory file. A text that cannot be saved stays
    /// in the list.
    pub fn change_memory(&self, change: MemoryChange) {
        self.update(|app, _| {
            let Some(file) = chats_file(&app.session, FileKind::Memory) else {
                return;
            };
            let page = &mut app.session.personalization;
            match &change {
                MemoryChange::Edit { id, .. } | MemoryChange::Forget { id } => {
                    page.unsaved.retain(|(unsaved, _)| unsaved != id);
                }
                MemoryChange::Clear => page.unsaved.clear(),
                _ => {}
            }
            let change = Change::Memory(change.into());
            let request = page.files.change(&file.root, change);
            ask(&mut app.session, request);
        });
    }
}

#[cfg(test)]
mod tests;
