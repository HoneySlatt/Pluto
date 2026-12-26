//! The files of a chat space that its clients write: what its chats remember, the custom
//! instructions, a chat project's name and instructions, and which chats are versions of one
//! another.
//!
//! The server writes some of them too, and so do the user's other clients. So a client never
//! writes the copy it shows. It hands its change to [`ChatFiles`], which reads the file again,
//! applies the change to what it read, and writes that. A read that failed writes nothing: the
//! change is given back, and whoever shows the file says so. What a file holds beside what the
//! clients know stays.
//!
//! A file that a later version wrote is never replaced. One that is damaged starts over only once
//! what it holds is kept in a copy beside it: by itself for the versions, which hold links alone,
//! and when the user asks for the others ([`ChatFiles::start_over`]).

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use serde_json::{Value, json};

use crate::protocol::{NO_SUCH_FILE, NOT_TEXT};

/// Which file of the space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileKind {
    Memory,
    Instructions,
    Project,
    Versions,
}

impl FileKind {
    const ALL: [FileKind; 4] = [
        FileKind::Memory,
        FileKind::Instructions,
        FileKind::Project,
        FileKind::Versions,
    ];

    /// From the space's folder.
    pub fn path(self) -> &'static str {
        match self {
            FileKind::Memory => ".pluto/memory.json",
            FileKind::Instructions => ".pluto/instructions.json",
            FileKind::Project => ".pluto/project.json",
            FileKind::Versions => ".pluto/versions.json",
        }
    }

    fn name(self) -> &'static str {
        match self {
            FileKind::Memory => "memory",
            FileKind::Instructions => "instructions",
            FileKind::Project => "project",
            FileKind::Versions => "versions",
        }
    }

    /// What a file that nobody wrote yet holds.
    fn fresh(self) -> Value {
        match self {
            FileKind::Memory => json!({"version": 1, "memories": []}),
            FileKind::Versions => json!({"version": 1, "roots": {}}),
            FileKind::Instructions | FileKind::Project => json!({"version": 1}),
        }
    }

    /// Whether `held` is such a file, of the version the clients and the server know.
    fn knows(self, held: &Value) -> bool {
        held["version"] == 1
            && match self {
                FileKind::Memory => held["memories"].is_array(),
                FileKind::Versions => held["roots"].is_object() || held["roots"].is_null(),
                FileKind::Instructions | FileKind::Project => true,
            }
    }
}

/// Why a file shows nothing: the words say it to the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// The server did not give it, or not whole. Asking again may do.
    Refused(String),
    /// It is no JSON, or not what Pluto writes there. It can start over.
    Damaged(String),
    /// A later version of Pluto wrote it.
    Later(String),
}

impl Unreadable {
    pub fn reason(&self) -> &str {
        match self {
            Unreadable::Refused(reason)
            | Unreadable::Damaged(reason)
            | Unreadable::Later(reason) => reason,
        }
    }
}

/// What a file that was read holds.
enum Held {
    Whole(Value),
    /// Nothing, not even a space. The older server empties a file before it writes it: this may be
    /// the middle of a writing.
    Empty,
    /// This text, byte for byte, which is not what Pluto writes there.
    Damaged(String),
    Unreadable(Unreadable),
}

/// A file of the chat space whose folder is `root`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChatFile {
    pub root: String,
    pub kind: FileKind,
}

impl ChatFile {
    pub fn new(kind: FileKind, root: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            kind,
        }
    }

    /// What the answer to its reading says that the file holds.
    fn held(&self, answer: &Result<Value, String>) -> Held {
        let path = self.kind.path();
        let refused = |why: String| Held::Unreadable(Unreadable::Refused(why));
        // Without its bytes there is no copy, and without a copy it is not replaced.
        let no_text = || {
            refused(format!(
                "{path} is damaged, and Pluto cannot read all of its bytes: it can keep no copy of \
                 them, so it replaces nothing. Move the file away on the server's computer."
            ))
        };
        let read = match answer {
            Ok(read) => read,
            // The older server's word for it.
            Err(error) if error == NO_SUCH_FILE => return Held::Whole(self.kind.fresh()),
            Err(error) if error == NOT_TEXT => return no_text(),
            Err(error) => return refused(error.clone()),
        };
        if read["exists"] == false {
            return Held::Whole(self.kind.fresh());
        }
        let Some(contents) = read["contents"].as_str() else {
            return refused(format!("The server did not say what {path} holds."));
        };
        if read["truncated"] == true {
            return refused(format!("{path} is too large to be read from here."));
        }
        if contents.is_empty() {
            return Held::Empty;
        }
        if let Ok(held) = serde_json::from_str::<Value>(contents) {
            if self.kind.knows(&held) {
                return Held::Whole(held);
            }
            if held["version"]
                .as_f64()
                .is_some_and(|version| version > 1.0)
            {
                return Held::Unreadable(Unreadable::Later(format!(
                    "{path} was written by a later version of Pluto. Update Pluto to read and \
                     change it."
                )));
            }
        }
        // The server drops the mark that some editors put first, and the older one writes this
        // character in place of the bytes that are no text.
        let lost = read["byteLength"].as_u64();
        let lost = lost.and_then(|bytes| bytes.checked_sub(contents.len() as u64));
        match lost {
            _ if contents.contains(char::REPLACEMENT_CHARACTER) => no_text(),
            Some(0) => Held::Damaged(contents.to_owned()),
            Some(3) => Held::Damaged(format!("{BYTE_ORDER_MARK}{contents}")),
            _ => no_text(),
        }
    }

    /// Where the copy of `text`, which the file holds, is kept. Another text has another copy, so
    /// that none is written over; the same one, tried again, has the same.
    fn copy_path(&self, text: &str) -> String {
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        let name = self.kind.name();
        format!(".pluto/{name}.damaged-{:016x}.json", hasher.finish())
    }

    fn request(&self, step: &Step) -> Request {
        let written = match step {
            Step::Read | Step::ReadAgain | Step::ReadKept(_) => None,
            Step::Keep { copy, text } => Some((copy.as_str(), text.clone())),
            Step::Write(contents, _) => {
                let text = serde_json::to_string_pretty(contents).unwrap_or_default();
                Some((self.kind.path(), format!("{text}\n")))
            }
        };
        let (method, payload) = match written {
            Some((path, contents)) => (
                "projects.writeFile",
                json!({"cwd": self.root, "relativePath": path, "contents": contents}),
            ),
            // The server then tells a missing file from one that it could not read. The older one
            // ignores it.
            None => (
                "projects.readFile",
                json!({"cwd": self.root, "relativePath": self.kind.path(), "allowMissing": true}),
            ),
        };
        Request {
            key: format!("{KEY}{}:{}:{}", step.name(), self.kind.name(), self.root),
            method,
            payload,
        }
    }
}

const BYTE_ORDER_MARK: char = '\u{feff}';

/// How the keys of the requests start.
const KEY: &str = "chat-file:";

/// What the server is asked. Its answer goes to [`ChatFiles::answered`], with its key.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub key: String,
    pub method: &'static str,
    pub payload: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MemoryChange {
    /// The text of a memory, new when no entry has its id. One that was forgotten elsewhere while
    /// the user wrote is kept, with what they wrote.
    Set {
        id: String,
        text: String,
    },
    Forget {
        id: String,
    },
    Clear,
    Enabled(bool),
    Learn(bool),
}

/// The id of a memory about to be added.
pub fn new_memory_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..8].to_owned()
}

/// What the user changed in a file: nothing else of it is touched.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Memory(MemoryChange),
    /// The fields that changed.
    Instructions {
        about: Option<String>,
        style: Option<String>,
    },
    /// What changed, and the project's title, for a file that names it nowhere.
    Project {
        name: Option<String>,
        instructions: Option<String>,
        title: String,
    },
    /// Chats, each with the first chat of its conversation. A link is never taken away: a chat
    /// that the server does not list may be archived.
    Versions(Vec<(String, String)>),
}

impl Change {
    fn kind(&self) -> FileKind {
        match self {
            Change::Memory(_) => FileKind::Memory,
            Change::Instructions { .. } => FileKind::Instructions,
            Change::Project { .. } => FileKind::Project,
            Change::Versions(_) => FileKind::Versions,
        }
    }

    /// What is left of the change once a later one is made: nothing when that one says it all again.
    fn without(self, later: &Change) -> Option<Change> {
        let left = |text: Option<String>, later: &Option<String>| text.filter(|_| later.is_none());
        match (self, later) {
            (Change::Memory(change), Change::Memory(later)) => {
                (!later.replaces(&change)).then_some(Change::Memory(change))
            }
            (
                Change::Instructions { about, style },
                Change::Instructions {
                    about: later_about,
                    style: later_style,
                },
            ) => {
                let (about, style) = (left(about, later_about), left(style, later_style));
                let any = about.is_some() || style.is_some();
                any.then_some(Change::Instructions { about, style })
            }
            (
                Change::Project {
                    name,
                    instructions,
                    title,
                },
                Change::Project {
                    name: later_name,
                    instructions: later_instructions,
                    ..
                },
            ) => {
                let name = left(name, later_name);
                let instructions = left(instructions, later_instructions);
                let any = name.is_some() || instructions.is_some();
                any.then_some(Change::Project {
                    name,
                    instructions,
                    title,
                })
            }
            (change, _) => Some(change),
        }
    }

    fn apply(&self, held: &mut Value) {
        match self {
            Change::Memory(change) => change.apply(held),
            Change::Instructions { about, style } => {
                for (field, text) in [("about", about), ("style", style)] {
                    if let Some(text) = text {
                        held[field] = json!(text);
                    }
                }
            }
            Change::Project {
                name,
                instructions,
                title,
            } => {
                if let Some(name) = name {
                    held["name"] = json!(name);
                } else if !held["name"].is_string() {
                    held["name"] = json!(title);
                }
                if let Some(instructions) = instructions {
                    held["instructions"] = json!(instructions);
                }
            }
            Change::Versions(linked) => {
                for (chat, first) in linked {
                    held["roots"][chat] = json!(first);
                }
            }
        }
    }
}

/// What is given back of `changes` that were not saved, while `later` ones still go: of each text,
/// the last one that the user wrote.
fn given_back(changes: Vec<Change>, later: &[Change]) -> Vec<Change> {
    let mut kept: Vec<Change> = Vec::new();
    for change in changes.into_iter().rev() {
        let mut newer = kept.iter().chain(later);
        if let Some(change) = newer.try_fold(change, Change::without) {
            kept.push(change);
        }
    }
    kept.reverse();
    kept
}

impl MemoryChange {
    /// Whether nothing is left of `earlier` once this one is made.
    fn replaces(&self, earlier: &MemoryChange) -> bool {
        use MemoryChange::{Clear, Enabled, Forget, Learn, Set};
        match (earlier, self) {
            (Set { id, .. } | Forget { id }, Set { id: later, .. } | Forget { id: later }) => {
                id == later
            }
            (Set { .. } | Forget { .. } | Clear, Clear)
            | (Enabled(_), Enabled(_))
            | (Learn(_), Learn(_)) => true,
            _ => false,
        }
    }

    fn apply(&self, memory: &mut Value) {
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let entries = memory["memories"].as_array_mut();
        match (self, entries) {
            (MemoryChange::Set { id, text }, Some(entries)) => {
                match entries.iter_mut().find(|entry| entry["id"] == id.as_str()) {
                    Some(entry) => {
                        entry["text"] = json!(text);
                        entry["updatedAt"] = json!(now);
                    }
                    None => entries.push(json!({"id": id, "text": text, "createdAt": now,
                        "updatedAt": now})),
                }
            }
            (MemoryChange::Forget { id }, Some(entries)) => {
                entries.retain(|entry| entry["id"] != id.as_str());
            }
            (MemoryChange::Clear, Some(entries)) => entries.clear(),
            (MemoryChange::Enabled(on), _) => memory["enabled"] = json!(on),
            (MemoryChange::Learn(on), _) => memory["auto"] = json!(on),
            // `FileKind::knows` lets in no memory file without its list.
            (_, None) => {}
        }
    }
}

/// Why changes were not saved.
#[derive(Clone, Debug, PartialEq)]
pub enum Unsaved {
    /// The file could not be read before: nothing was written.
    Unread(String),
    /// The server did not say that it wrote it.
    Unwritten(String),
}

impl Unsaved {
    /// The end of a sentence about what was to be saved, such as "Instructions not saved".
    pub fn reason(&self) -> &str {
        match self {
            Unsaved::Unread(reason) | Unsaved::Unwritten(reason) => reason,
        }
    }
}

/// How changes ended. They are given back when they were not saved, but for what a later one
/// replaces.
#[derive(Clone, Debug, PartialEq)]
pub struct Settled {
    pub file: ChatFile,
    pub changes: Vec<Change>,
    pub result: Result<(), Unsaved>,
}

/// A damaged file was replaced by a new one.
#[derive(Clone, Debug, PartialEq)]
pub struct StartedOver {
    /// Where what it held is kept, from the space's folder. Nothing was kept of an empty file.
    pub copy: Option<String>,
}

impl StartedOver {
    /// What became of what `file` held, to say to the user.
    pub fn kept(&self, file: &ChatFile) -> String {
        let path = file.kind.path();
        match &self.copy {
            Some(copy) => format!("What {path} held is kept in {}/{copy}.", file.root),
            None => format!("{path} was empty."),
        }
    }
}

/// What an answer of the server leads to.
#[derive(Clone, Debug, PartialEq)]
pub struct Answered {
    pub file: ChatFile,
    pub settled: Option<Settled>,
    pub started_over: Option<StartedOver>,
    /// What to ask next.
    pub next: Option<Request>,
}

/// The request under way about a file.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Read,
    /// It was empty: it is read once more.
    ReadAgain,
    /// The text that it holds, damaged, goes to a copy beside it.
    Keep {
        copy: String,
        text: String,
    },
    /// It is kept in this copy. The file is read again, for it may have been repaired meanwhile.
    ReadKept(String),
    /// The file is given these contents. They may start it over.
    Write(Value, Option<StartedOver>),
}

impl Step {
    fn name(&self) -> &'static str {
        match self {
            Step::Read | Step::ReadAgain | Step::ReadKept(_) => "read",
            Step::Keep { .. } => "keep",
            Step::Write(..) => "write",
        }
    }
}

#[derive(Debug, Default)]
struct Entry {
    /// What the server said last that it holds.
    copy: Option<Result<Value, Unreadable>>,
    /// The request under way.
    step: Option<Step>,
    /// The changes being written.
    going: Vec<Change>,
    /// Those that wait for the file to be read again.
    waiting: Vec<Change>,
    /// The user asked that it starts over if it is damaged.
    start_over: bool,
}

impl Entry {
    /// Every change that is not saved yet, in order.
    fn unsaved(&self) -> impl Iterator<Item = &Change> {
        self.going.iter().chain(&self.waiting)
    }

    /// Reads the file, unless a request about it is under way already.
    fn read(&mut self, file: &ChatFile) -> Option<Request> {
        if self.step.is_some() {
            return None;
        }
        Some(self.ask(file, Step::Read))
    }

    fn ask(&mut self, file: &ChatFile, step: Step) -> Request {
        let request = file.request(&step);
        self.step = Some(step);
        request
    }

    /// The file shows nothing, and no change of it can be saved.
    fn unreadable(&mut self, why: Unreadable) -> Unsaved {
        let unsaved = Unsaved::Unread(why.reason().to_owned());
        self.copy = Some(Err(why));
        unsaved
    }

    /// `file` was read, as `step` asked, and holds `held`: what to ask next, or why the changes
    /// that wait are not saved.
    fn held(&mut self, file: &ChatFile, step: Step, held: Held) -> Result<Option<Step>, Unsaved> {
        let path = file.kind.path();
        // Links alone are lost with the versions, and without them no first message can be written
        // again: nobody is asked.
        let start_over = self.start_over || file.kind == FileKind::Versions;
        let damaged = |why: &str| Err(Unreadable::Damaged(format!("{path} is damaged: {why}.")));
        let base = match (held, step) {
            (Held::Whole(held), _) => Ok((held, None)),
            (Held::Unreadable(why), _) => Err(why),
            (Held::Empty, Step::Read) => return Ok(Some(Step::ReadAgain)),
            (Held::Damaged(text), Step::ReadKept(copy)) if copy == file.copy_path(&text) => {
                Ok((file.kind.fresh(), Some(StartedOver { copy: Some(copy) })))
            }
            (Held::Empty | Held::Damaged(_), Step::ReadKept(_)) => {
                damaged("it changed while Pluto kept a copy of it, so nothing was replaced")
            }
            (Held::Empty, _) if start_over => {
                Ok((file.kind.fresh(), Some(StartedOver { copy: None })))
            }
            (Held::Empty, _) => damaged("it is empty"),
            (Held::Damaged(text), _) if start_over => {
                let copy = file.copy_path(&text);
                return Ok(Some(Step::Keep { copy, text }));
            }
            (Held::Damaged(_), _) => {
                damaged("it holds something else than what Pluto writes there")
            }
        };
        self.going = std::mem::take(&mut self.waiting);
        let (held, over) = base.map_err(|why| self.unreadable(why))?;
        let mut changed = held.clone();
        self.going.iter().for_each(|c| c.apply(&mut changed));
        if over.is_none() {
            let same = changed == held;
            self.copy = Some(Ok(held));
            // Nothing to change, or another client did.
            if same {
                return Ok(None);
            }
        }
        Ok(Some(Step::Write(changed, over)))
    }
}

/// The files that a client shows or changes, one request at a time for each.
#[derive(Debug, Default)]
pub struct ChatFiles {
    files: HashMap<ChatFile, Entry>,
}

impl ChatFiles {
    /// What `file` holds, with the changes on their way: none until it is read, an error when it
    /// could not be.
    pub fn shown(&self, file: &ChatFile) -> Option<Result<Cow<'_, Value>, &Unreadable>> {
        let entry = self.files.get(file)?;
        Some(match entry.copy.as_ref()? {
            Err(error) => Err(error),
            Ok(copy) if entry.unsaved().next().is_none() => Ok(Cow::Borrowed(copy)),
            Ok(copy) => {
                let mut copy = copy.clone();
                entry.unsaved().for_each(|change| change.apply(&mut copy));
                Ok(Cow::Owned(copy))
            }
        })
    }

    /// Whether a change of `file` is not saved yet.
    pub fn changing(&self, file: &ChatFile) -> bool {
        let entry = self.files.get(file);
        entry.is_some_and(|entry| entry.unsaved().next().is_some())
    }

    /// Whether `file` is damaged, and [`ChatFiles::start_over`] may replace it.
    pub fn damaged(&self, file: &ChatFile) -> bool {
        let entry = self.files.get(file);
        entry.is_some_and(|entry| matches!(entry.copy, Some(Err(Unreadable::Damaged(_)))))
    }

    /// Reads `file`, unless a request about it is under way already: a page shows it. The copy that
    /// could be read stays in sight meanwhile.
    pub fn read(&mut self, file: &ChatFile) -> Option<Request> {
        let entry = self.files.entry(file.clone()).or_default();
        if entry.step.is_none() && matches!(entry.copy, Some(Err(_))) {
            entry.copy = None;
        }
        entry.read(file)
    }

    /// Changes `file`, once it is read again. A change made while another is on its way waits for
    /// it.
    pub fn change(&mut self, root: &str, change: Change) -> Option<Request> {
        let file = ChatFile::new(change.kind(), root);
        let entry = self.files.entry(file.clone()).or_default();
        entry.waiting.push(change);
        entry.read(&file)
    }

    /// Replaces `file` by a new one if it is still damaged, once what it holds is kept in a copy
    /// beside it; without that copy, nothing is replaced. `with` is a change of the file, made at
    /// once to the new one.
    pub fn start_over(&mut self, file: &ChatFile, with: Option<Change>) -> Option<Request> {
        let entry = self.files.entry(file.clone()).or_default();
        entry.start_over = true;
        entry.waiting.extend(with);
        self.read(file)
    }

    /// Whether the request `key` is about these files, whatever became of it.
    pub fn asked(key: &str) -> bool {
        key.starts_with(KEY)
    }

    /// Takes the answer to the request `key`; none when it is about nothing that is waited for,
    /// such as one that comes after the connection was given up.
    pub fn answered(&mut self, key: &str, answer: &Result<Value, String>) -> Option<Answered> {
        let (step, rest) = key.strip_prefix(KEY)?.split_once(':')?;
        let (kind, root) = rest.split_once(':')?;
        let kind = FileKind::ALL
            .into_iter()
            .find(|known| known.name() == kind)?;
        let file = ChatFile::new(kind, root);
        let entry = self.files.get_mut(&file)?;
        if entry.step.as_ref()?.name() != step {
            return None;
        }
        let path = kind.path();
        let mut started_over = None;
        let result = match entry.step.take()? {
            Step::Keep { copy, .. } => match answer {
                Ok(_) => Ok(Some(Step::ReadKept(copy))),
                Err(error) => {
                    entry.going = std::mem::take(&mut entry.waiting);
                    Err(entry.unreadable(Unreadable::Damaged(format!(
                        "{path} is damaged, and Pluto could not keep a copy of it, so it replaced \
                         nothing: {}.",
                        error.trim_end_matches('.')
                    ))))
                }
            },
            Step::Write(contents, over) => match (answer, over) {
                (Ok(_), over) => {
                    entry.copy = Some(Ok(contents));
                    started_over = over;
                    Ok(None)
                }
                (Err(error), Some(over)) => {
                    let kept = over.kept(&file);
                    entry.unreadable(Unreadable::Damaged(format!(
                        "{path} is damaged. {kept} Pluto could not replace it: {}.",
                        error.trim_end_matches('.')
                    )));
                    Err(Unsaved::Unwritten(error.clone()))
                }
                (Err(error), None) => Err(Unsaved::Unwritten(error.clone())),
            },
            step => entry.held(&file, step, file.held(answer)),
        };
        let result = match result {
            Ok(Some(step)) => {
                let next = Some(entry.ask(&file, step));
                return Some(Answered {
                    file,
                    settled: None,
                    started_over,
                    next,
                });
            }
            Ok(None) => Ok(()),
            Err(why) => Err(why),
        };
        entry.start_over = false;
        let mut changes = std::mem::take(&mut entry.going);
        if result.is_err() {
            changes = given_back(changes, &entry.waiting);
        }
        let next = (!entry.waiting.is_empty()).then(|| entry.read(&file));
        let settled = (!changes.is_empty()).then(|| Settled {
            file: file.clone(),
            changes,
            result,
        });
        Some(Answered {
            file,
            settled,
            started_over,
            next: next.flatten(),
        })
    }

    /// The connection is gone: what was asked gets no answer. A file that was being read counts as
    /// one that could not be, and the changes are given back.
    pub fn lost(&mut self) -> Vec<Settled> {
        const LOST: &str = "The connection dropped before the server answered.";
        let mut settled = Vec::new();
        for (file, entry) in &mut self.files {
            let Some(step) = entry.step.take() else {
                continue;
            };
            if !matches!(step, Step::Write(_, None)) {
                entry.copy = Some(Err(Unreadable::Refused(LOST.into())));
            }
            entry.start_over = false;
            let kept = given_back(std::mem::take(&mut entry.waiting), &[]);
            let sent = std::mem::take(&mut entry.going);
            let was_sent = !sent.is_empty();
            let sent = given_back(sent, &kept);
            // Of a text that was sent and then written again, nobody knows what the file holds.
            let kept_why = if was_sent && sent.is_empty() {
                Unsaved::Unwritten(LOST.into())
            } else {
                Unsaved::Unread(LOST.into())
            };
            for (changes, why) in [(sent, Unsaved::Unwritten(LOST.into())), (kept, kept_why)] {
                if !changes.is_empty() {
                    settled.push(Settled {
                        file: file.clone(),
                        changes,
                        result: Err(why),
                    });
                }
            }
        }
        settled
    }
}

/// The chat spaces that could not take the instructions, each with what it lacks (`about`,
/// `style`): every space has a copy of them.
#[derive(Debug, Default)]
pub struct LaggingSpaces(HashMap<String, [Option<String>; 2]>);

impl LaggingSpaces {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The folders of those spaces.
    pub fn roots(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    /// The space whose folder is `root` is given all of the instructions.
    pub fn caught_up(&mut self, root: &str) {
        self.0.remove(root);
    }

    /// The space whose folder is `root` could not take these.
    pub fn refused(&mut self, root: &str, texts: [Option<String>; 2]) {
        let lacks = self.0.entry(root.to_owned()).or_default();
        for (lacks, text) in lacks.iter_mut().zip(texts) {
            *lacks = text.or(lacks.take());
        }
    }

    /// What to change in the spaces at `roots` for each to have the texts that were `edited`, and
    /// what it lacked. None lags any more, until it refuses again.
    pub fn changes(
        &mut self,
        roots: Vec<String>,
        edited: [Option<String>; 2],
    ) -> Vec<(String, Change)> {
        let mut lagging = std::mem::take(&mut self.0);
        let mut changes = Vec::new();
        for root in roots {
            let [about, style] = lagging.remove(&root).unwrap_or_default();
            let about = edited[0].clone().or(about);
            let style = edited[1].clone().or(style);
            if about.is_some() || style.is_some() {
                changes.push((root, Change::Instructions { about, style }));
            }
        }
        changes
    }
}

#[cfg(test)]
mod tests;
