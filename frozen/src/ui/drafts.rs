//! Composer drafts (`composerDraftStore.ts`): each thread's composer, and the
//! new-thread draft's, keeps its text, images, files and context records
//! while another thread is open, and finds them again at the next run
//! (`drafts.json` beside the client settings, upstream's local storage),
//! by server. A message on its way keeps its draft until the server took
//! it: refused, or lost with the connection, it comes back to its composer.
//! The same file keeps the answers to the agents' questions
//! (`ui/question_answers.rs`), and the reasons and the files written on the
//! workflows' page (`ui/workflows.rs`).
//!
//! New-thread drafts are sessions (`DraftSessionState`): starting a new
//! thread leaves a draft with content behind under its own key, with its
//! project, start and workspace, and the sidebar lists it (`draft_rows`).
//!
//! Not ported: files whose upload had not finished when the app closed
//! (dropped, but for the copy of a sent file, which the server has; upstream
//! keeps a reattach row), and the drafts' model and mode picks (kept for the
//! run only).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use serde_json::{Value, json};

use crate::app::App;
use crate::protocol::Route;
use crate::ui::attachments::{self, Attached, ComposerFile, ComposerImage, FileSource, Incoming};
use crate::ui::cite::{self, Chip, CommentEditor};
use crate::ui::composer::caret_at_end;
use crate::ui::side_chat::Interrupted;
use crate::ui::worktree_setup::Resent;

/// The pause in typing before the drafts are written.
const SAVE_DELAY: Duration = Duration::from_millis(800);

/// Why a file of a message that was sent did not come back with the last run's draft.
const NOT_COPIED: &str = "Pluto closed before it was copied.";

/// What a composer holds.
#[derive(Clone, Default)]
pub(crate) struct ComposerDraft {
    pub(crate) text: String,
    pub(crate) images: Vec<ComposerImage>,
    pub(crate) files: Vec<ComposerFile>,
    pub(crate) contexts: Vec<Value>,
    /// The comment open on one of its citations (`App::keep_comment`). For the run only.
    pub(crate) comment: Option<CommentEditor>,
}

impl ComposerDraft {
    /// `composerDraftHasUserContent`.
    pub(crate) fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
            && self.images.is_empty()
            && self.files.is_empty()
            && self.contexts.is_empty()
    }

    /// Takes in what was read for it.
    pub(crate) fn attach(&mut self, read: Attached) {
        match read {
            Attached::Image(image) => self.images.push(image),
            Attached::File(file) => self.files.push(file),
            Attached::Folder(path) => attachments::add_folder_link(&mut self.text, &path),
        }
    }

    pub(crate) fn attached(&self) -> usize {
        self.images.len() + self.files.len()
    }

    /// Takes in a message that did not go: in place of an empty draft, else after its text, its
    /// images, files and contexts joining the others.
    pub(crate) fn take_back(&mut self, mut message: ComposerDraft) {
        message.text = crate::ui::cite::confirm_last_chip(message.text);
        if self.is_empty() {
            *self = message;
            return;
        }
        if self.comment.is_none() {
            let text = &self.text;
            self.comment = message.comment.map(|comment| comment.moved_after(text));
        }
        if !message.text.trim().is_empty() {
            if !self.text.trim().is_empty() {
                self.text.push_str("\n\n");
            }
            self.text.push_str(&message.text);
        }
        self.images.extend(message.images);
        self.files.extend(message.files);
        self.contexts.extend(message.contexts);
    }
}

/// A [`ComposerDraft`] borrowed from wherever a thread on screen has its own.
pub(crate) struct OpenDraft<'a> {
    text: Cow<'a, str>,
    images: &'a [ComposerImage],
    files: &'a [ComposerFile],
    contexts: Cow<'a, [Value]>,
}

impl<'a> From<&'a ComposerDraft> for OpenDraft<'a> {
    fn from(draft: &'a ComposerDraft) -> Self {
        OpenDraft {
            text: Cow::Borrowed(&draft.text),
            images: &draft.images,
            files: &draft.files,
            contexts: Cow::Borrowed(&draft.contexts),
        }
    }
}

impl<'a> OpenDraft<'a> {
    /// The draft of a composer that holds these. While a queued message is open in it, that is what
    /// it held before, then what the user wrote in the message.
    pub(crate) fn of(
        editing: Option<&'a crate::ui::queue::QueuedEdit>,
        text: &'a str,
        images: &'a [ComposerImage],
        files: &'a [ComposerFile],
        contexts: &'a [Value],
    ) -> Self {
        let Some(edit) = editing else {
            return OpenDraft {
                text: Cow::Borrowed(text),
                images,
                files,
                contexts: Cow::Borrowed(contexts),
            };
        };
        let mut draft = OpenDraft::from(&edit.saved);
        if let Some(unsaved) = edit.unsaved(text, contexts) {
            let mut joined = ComposerDraft {
                text: draft.text.into_owned(),
                contexts: draft.contexts.into_owned(),
                ..Default::default()
            };
            joined.take_back(unsaved);
            draft.text = Cow::Owned(joined.text);
            draft.contexts = Cow::Owned(joined.contexts);
        }
        draft
    }

    /// `composerDraftHasUserContent`.
    fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
            && self.images.is_empty()
            && self.files.is_empty()
            && self.contexts.is_empty()
    }

    /// Whether the user wrote in it: a quote that was put there, without a comment, is not enough.
    fn is_written(&self) -> bool {
        let text = cite::collapse(&self.text);
        let typed = |c: char| !c.is_whitespace() && cite::placeholder_index(c).is_none();
        let bare = |chip: &Chip| matches!(chip, Chip::Citation(quote) if quote.comment.is_none());
        text.display.chars().any(typed)
            || text.tokens.iter().any(|(chip, _)| !bare(chip))
            || !self.images.is_empty()
            || !self.files.is_empty()
    }

    fn fingerprint(&self, hasher: &mut impl Hasher) {
        self.text.hash(hasher);
        for image in self.images {
            image.id.hash(hasher);
        }
        for file in self.files {
            file.id.hash(hasher);
            matches!(file.upload, Some(Ok(_))).hash(hasher);
        }
        for context in self.contexts.iter() {
            context.to_string().hash(hasher);
        }
    }

    fn entry(&self, encoded: &mut HashMap<String, String>) -> Value {
        draft_entry(&self.text, self.images, self.files, &self.contexts, encoded)
    }

    fn to_draft(&self) -> ComposerDraft {
        ComposerDraft {
            text: self.text.clone().into_owned(),
            images: self.images.to_vec(),
            files: self.files.to_vec(),
            contexts: self.contexts.clone().into_owned(),
            comment: None,
        }
    }
}

/// A new-thread draft's session: where it starts, and since when.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct DraftSession {
    pub(crate) project_id: Option<String>,
    pub(crate) created_at: String,
    /// `local` or `worktree`, when picked.
    pub(crate) env_mode: Option<String>,
    pub(crate) branch: Option<String>,
    pub(crate) worktree: Option<String>,
    /// Those chosen for its new worktree, by their paths.
    pub(crate) repositories: Option<Vec<String>>,
}

impl DraftSession {
    fn entry(&self) -> Value {
        json!({
            "projectId": self.project_id,
            "createdAt": self.created_at,
            "envMode": self.env_mode,
            "branch": self.branch,
            "worktreePath": self.worktree,
            "worktreeRepositories": self.repositories,
        })
    }

    fn read(entry: &Value) -> Self {
        let text = |key: &str| entry[key].as_str().map(str::to_owned);
        let paths = entry["worktreeRepositories"].as_array();
        DraftSession {
            project_id: text("projectId"),
            created_at: text("createdAt").unwrap_or_default(),
            env_mode: text("envMode"),
            branch: text("branch"),
            worktree: text("worktreePath"),
            repositories: paths.map(|paths| {
                let paths = paths.iter().filter_map(Value::as_str);
                paths.map(str::to_owned).collect()
            }),
        }
    }
}

/// A sidebar row for a draft (`SidebarDraftRow`).
pub(crate) struct DraftRow {
    pub(crate) key: String,
    pub(crate) session: DraftSession,
    pub(crate) preview: String,
}

/// The drafts of the threads not open, sends in flight and the saving state.
#[derive(Default)]
pub(crate) struct Drafts {
    /// By server and composer key (`server\nkey`).
    stored: HashMap<String, ComposerDraft>,
    /// New-thread draft sessions, by the same scoped key.
    sessions: HashMap<String, DraftSession>,
    /// Messages on their way, by send key (`launch:<thread>`,
    /// `command:<id>`): their composer key and what it held. The launches of
    /// one message to several models share that, until it goes back for one
    /// of them: the others then hold nothing.
    sent: HashMap<String, (String, Option<Arc<ComposerDraft>>)>,
    /// Threads that left the list with something on its way: the new draft it comes back to, and
    /// that draft's project.
    rehoused: HashMap<String, (String, String)>,
    /// Attachments still being read for composers left meanwhile, by the same
    /// scoped key.
    incoming: HashMap<String, Incoming>,
    /// The side chats whose start was left unfinished, by their parents' scoped key.
    pub(crate) interrupted: HashMap<String, Interrupted>,
    /// Bumped by every change outside the open composer.
    revision: u64,
    /// The fingerprint last seen, when it changed, and the one written.
    seen: u64,
    /// On the window's own clock, in seconds.
    changed_at: Option<f64>,
    written: u64,
    /// Encoded images, by id, so a write does not encode them again.
    encoded: HashMap<String, String>,
    /// The answers to the agents' questions, saved with the drafts.
    pub(crate) questions: crate::ui::question_answers::Questions,
}

/// `drafts.json` beside the client settings file.
fn drafts_path(settings: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    Some(settings?.with_file_name("drafts.json"))
}

fn image_entry(image: &ComposerImage, encoded: &mut HashMap<String, String>) -> Value {
    let data = encoded
        .entry(image.id.clone())
        .or_insert_with(|| base64::engine::general_purpose::STANDARD.encode(&*image.bytes));
    json!({"id": image.id, "name": image.name, "mimeType": image.mime_type, "data": data})
}

/// A composer's persisted form.
pub(crate) fn draft_entry(
    text: &str,
    images: &[ComposerImage],
    files: &[ComposerFile],
    contexts: &[Value],
    encoded: &mut HashMap<String, String>,
) -> Value {
    // A file goes once uploaded: one still uploading cannot come back, unless the server has it.
    let files: Vec<Value> = files
        .iter()
        .filter_map(|file| {
            let id = file.upload.as_ref().and_then(|upload| upload.as_ref().ok());
            let copy = file.source.saved_copy();
            let mut entry = json!({
                "id": file.id,
                "name": file.name,
                "mimeType": file.mime_type,
                "size": file.size,
                "attachmentId": id,
            });
            let is_copy = copy.is_object();
            if is_copy {
                entry["copyOf"] = copy;
            }
            (id.is_some() || is_copy).then_some(entry)
        })
        .collect();
    json!({
        "prompt": text,
        "images": images.iter().map(|i| image_entry(i, encoded)).collect::<Vec<_>>(),
        "files": files,
        "contexts": contexts,
    })
}

pub(crate) fn stored_entry(draft: &ComposerDraft, encoded: &mut HashMap<String, String>) -> Value {
    draft_entry(
        &draft.text,
        &draft.images,
        &draft.files,
        &draft.contexts,
        encoded,
    )
}

pub(crate) fn read_draft(entry: &Value) -> ComposerDraft {
    let images = entry["images"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|image| {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(image["data"].as_str()?)
                .ok()?;
            let preview = crate::ui::attachments::decode(&bytes)?;
            Some(ComposerImage {
                id: image["id"].as_str()?.to_owned(),
                name: image["name"].as_str().unwrap_or("image").to_owned(),
                mime_type: image["mimeType"].as_str().unwrap_or("image/png").to_owned(),
                bytes: Arc::new(bytes),
                preview: Arc::new(preview),
            })
        })
        .collect();
    let files = entry["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let copy = FileSource::read_copy(&file["copyOf"]);
            let upload = match file["attachmentId"].as_str() {
                Some(id) => Ok(id.to_owned()),
                None => Err(copy.as_ref().map(|_| NOT_COPIED.to_owned())?),
            };
            Some(ComposerFile {
                id: file["id"].as_str()?.to_owned(),
                name: file["name"].as_str().unwrap_or("file").to_owned(),
                mime_type: file["mimeType"].as_str().unwrap_or_default().to_owned(),
                size: file["size"].as_u64().unwrap_or(0),
                source: copy.unwrap_or(FileSource::Disk(std::path::PathBuf::new())),
                upload: Some(upload),
            })
        })
        .collect();
    ComposerDraft {
        text: entry["prompt"].as_str().unwrap_or_default().to_owned(),
        images,
        files,
        contexts: entry["contexts"].as_array().cloned().unwrap_or_default(),
        comment: None,
    }
}

/// The file as the last run wrote it, null without one.
pub(crate) fn saved(settings: Option<&std::path::Path>) -> Value {
    drafts_path(settings)
        .and_then(|path| crate::persist::read_json(&path))
        .unwrap_or_default()
}

impl Drafts {
    /// The composers' drafts and the answers of the file. What was written for the workflows is
    /// read by `ui/workflows.rs`.
    pub(crate) fn read(saved: &Value) -> Self {
        let stored = saved["drafts"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, entry)| (key.clone(), read_draft(entry)))
            .filter(|(_, draft)| !draft.is_empty())
            .collect();
        let sessions = saved["sessions"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, entry)| (key.clone(), DraftSession::read(entry)))
            .collect();
        let interrupted = saved["sideChats"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(key, entry)| Some((key.clone(), Interrupted::read(entry)?)))
            .collect();
        Self {
            stored,
            sessions,
            interrupted,
            questions: crate::ui::question_answers::Questions::read(&saved["answers"]),
            ..Default::default()
        }
    }

    /// The messages on their way: their `TurnSend::send_key`, and the composer of each.
    pub(crate) fn sent(&self) -> impl Iterator<Item = (&str, &str)> {
        let sent = self.sent.iter();
        sent.map(|(key, (composer, _))| (key.as_str(), composer.as_str()))
    }

    /// What the message `send_key`, on its way, will give back if it does not arrive.
    pub(crate) fn held(&self, send_key: &str) -> Option<&Arc<ComposerDraft>> {
        self.sent.get(send_key)?.1.as_ref()
    }

    /// The messages on their way that hold what `send_key` does, itself among them: the launches
    /// of one message to several models.
    pub(crate) fn sharing(&self, send_key: &str) -> Vec<String> {
        let held = self.held(send_key);
        let same = |other: &Arc<ComposerDraft>| held.is_some_and(|held| Arc::ptr_eq(held, other));
        let sent = self.sent.iter();
        let shared =
            sent.filter(|(key, (_, other))| *key == send_key || other.as_ref().is_some_and(same));
        shared.map(|(key, _)| key.clone()).collect()
    }

    /// Takes the message `send_key` from those on their way: its composer, and what goes back
    /// there. No other message gives that back.
    fn take_sent(&mut self, send_key: &str) -> Option<(String, Option<ComposerDraft>)> {
        let (composer, held) = self.sent.remove(send_key)?;
        if let Some(held) = &held {
            for (_, other) in self.sent.values_mut() {
                other.take_if(|other| Arc::ptr_eq(other, held));
            }
        }
        Some((composer, held.map(Arc::unwrap_or_clone)))
    }
}

/// What a draft that holds nothing but pasted keys is listed as.
const KEYS_ALONE: &str = "API key";

/// `draftPreviewText`: the prompt's first line, its references read as
/// their labels; else how many attachments it holds.
pub(crate) fn draft_preview(draft: &ComposerDraft) -> String {
    preview_text(
        &draft.text,
        draft.images.len() + draft.files.len() + draft.contexts.len(),
    )
}

fn preview_text(prompt: &str, attachments: usize) -> String {
    let line = prompt
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    let mut out = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        match after.find("](").and_then(|close| {
            after[close + 2..]
                .find(')')
                .map(|end| (close, close + 2 + end + 1))
        }) {
            Some((close, end)) => {
                out.push_str(&rest[..open]);
                out.push_str(&super::mentions::label_text(&after[..close]));
                rest = &after[end..];
            }
            None => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    let text = out.trim();
    if !text.is_empty() {
        return text.to_owned();
    }
    format!(
        "{attachments} attachment{}",
        if attachments == 1 { "" } else { "s" }
    )
}

impl App {
    pub(crate) fn draft_scope(&self, key: &str) -> String {
        format!("{}\n{key}", self.connect.server.trim())
    }

    /// Empties the composer into a draft.
    pub(crate) fn take_composer(&mut self) -> ComposerDraft {
        ComposerDraft {
            text: std::mem::take(&mut self.composer),
            images: std::mem::take(&mut self.composer_images),
            files: std::mem::take(&mut self.composer_files),
            contexts: std::mem::take(&mut self.composer_contexts),
            comment: self.cite.comment.take(),
        }
    }

    pub(crate) fn put_composer(&mut self, draft: ComposerDraft) {
        self.composer = draft.text;
        self.composer_images = draft.images;
        self.composer_files = draft.files;
        self.composer_contexts = draft.contexts;
        self.cite.comment = draft.comment;
    }

    pub(crate) fn composer_is_empty(&self) -> bool {
        self.composer.trim().is_empty()
            && self.composer_images.is_empty()
            && self.composer_files.is_empty()
            && self.composer_contexts.is_empty()
            && !self.keys_wait_in(&self.composer_key(false))
    }

    /// The open draft's session as the composer has it now.
    fn open_session(&self) -> DraftSession {
        let scope = self.draft_scope(&self.draft_key);
        let workspace = self.draft_workspace.clone();
        DraftSession {
            project_id: self
                .draft_project_id
                .clone()
                .or_else(|| self.draft_project().map(|p| p.id)),
            created_at: self
                .drafts
                .sessions
                .get(&scope)
                .map(|s| s.created_at.clone())
                .filter(|at| !at.is_empty())
                .unwrap_or_else(crate::model::now_iso),
            env_mode: self.draft_env_mode.as_ref().map(|(_, mode)| mode.clone()),
            branch: workspace.as_ref().and_then(|w| w.branch.clone()),
            repositories: workspace.as_ref().and_then(|w| w.repositories.clone()),
            worktree: workspace.and_then(|w| w.worktree),
        }
    }

    /// Leaving the new-thread draft: one with content, read or about to be,
    /// keeps its session.
    pub(crate) fn note_draft_session(&mut self) {
        let empty = self.composer_is_empty() && !attachments::expected(&self.incoming_images);
        if self.selected.is_none() && !empty {
            let session = self.open_session();
            let scope = self.draft_scope(&self.draft_key);
            self.drafts.sessions.insert(scope, session);
            self.drafts.revision += 1;
        }
    }

    /// A new-thread surface leaves a draft with content behind and opens a
    /// fresh one (`Sidebar.tsx`'s new DraftId).
    pub(crate) fn leave_draft(&mut self) {
        let open = self.selected.is_none();
        let has_content = if open {
            !self.composer_is_empty()
        } else {
            self.drafts
                .stored
                .get(&self.draft_scope(&self.draft_key))
                .is_some_and(|d| !d.is_empty())
                || self.keys_wait_in(&self.draft_key)
        };
        if !has_content {
            return;
        }
        self.note_draft_session();
        let old = self.draft_key.clone();
        self.draft_key = format!("draft:{}", uuid::Uuid::new_v4());
        if open {
            self.swap_drafts(&old, &self.draft_key.clone());
        }
        self.draft_listed = false;
    }

    /// Opens a listed draft, where it started.
    pub(crate) fn open_draft_session(&mut self, key: &str) {
        if self.selected.is_none() && self.draft_key == key {
            return;
        }
        self.note_draft_session();
        let scope = self.draft_scope(key);
        let session = self
            .drafts
            .sessions
            .get(&scope)
            .cloned()
            .unwrap_or_default();
        if self.selected.is_none() {
            let old = self.draft_key.clone();
            self.swap_drafts(&old, key);
            self.draft_key = key.to_owned();
        } else {
            self.draft_key = key.to_owned();
            self.select_thread(None);
        }
        self.selection.clear();
        self.draft_project_id = session.project_id.clone();
        self.draft_env_mode = session
            .env_mode
            .clone()
            .zip(session.project_id.clone())
            .map(|(mode, project)| (project, mode));
        self.draft_workspace = session.project_id.clone().and_then(|project| {
            let picked = session.branch.is_some() || session.worktree.is_some();
            (picked || session.repositories.is_some()).then(|| {
                crate::ui::branch_picker::DraftWorkspace {
                    project,
                    branch: session.branch.clone(),
                    worktree: session.worktree.clone(),
                    from_origin: None,
                    repositories: session.repositories.clone(),
                }
            })
        });
        self.draft_listed = true;
    }

    /// Discards a draft; the open one leaves an empty composer.
    pub(crate) fn discard_draft_session(&mut self, key: &str) {
        let scope = self.draft_scope(key);
        self.drafts.stored.remove(&scope);
        self.drafts.sessions.remove(&scope);
        self.drafts.incoming.remove(&scope);
        self.pasted_keys.forget(&scope);
        if self.selected.is_none() && self.draft_key == key {
            let _ = self.take_composer();
            self.draft_listed = false;
        }
        self.drafts.revision += 1;
    }

    /// `SidebarDraftBlock`'s rows: new-thread drafts with content in
    /// `scope`'s project (any without one), newest first. The open draft
    /// shows only when it was opened from the list.
    pub(crate) fn draft_rows(&self, scope: Option<&str>) -> Vec<DraftRow> {
        let prefix = self.draft_scope("draft");
        let open_key = self.selected.is_none().then_some(self.draft_key.as_str());
        let mut rows: Vec<DraftRow> = Vec::new();
        for (scoped, draft) in &self.drafts.stored {
            let Some(key) = scoped
                .strip_prefix(&prefix[..prefix.len() - "draft".len()])
                .filter(|k| k.starts_with("draft"))
            else {
                continue;
            };
            if Some(key) == open_key || draft.is_empty() {
                continue;
            }
            let session = self
                .drafts
                .sessions
                .get(scoped)
                .cloned()
                .unwrap_or_default();
            rows.push(DraftRow {
                key: key.to_owned(),
                preview: draft_preview(draft),
                session,
            });
        }
        if let Some(key) = open_key.filter(|_| self.draft_listed && !self.composer_is_empty()) {
            let attached = self.composer_images.len()
                + self.composer_files.len()
                + self.composer_contexts.len();
            let keys_alone = self.composer.trim().is_empty() && attached == 0;
            rows.push(DraftRow {
                key: key.to_owned(),
                preview: if keys_alone {
                    KEYS_ALONE.to_owned()
                } else {
                    preview_text(&self.composer, attached)
                },
                session: self.open_session(),
            });
        }
        // Those that hold nothing but pasted keys, which are in no draft.
        let server = self.draft_scope("");
        for scoped in self.pasted_keys.scopes() {
            let key = scoped.strip_prefix(&server);
            let Some(key) = key.filter(|key| key.starts_with("draft") && Some(*key) != open_key)
            else {
                continue;
            };
            if rows.iter().any(|row| row.key == key) {
                continue;
            }
            let session = self.drafts.sessions.get(scoped).cloned();
            rows.push(DraftRow {
                key: key.to_owned(),
                preview: KEYS_ALONE.to_owned(),
                session: session.unwrap_or_default(),
            });
        }
        rows.retain(|row| {
            scope.is_none_or(|scope| row.session.project_id.as_deref().is_none_or(|p| p == scope))
        });
        rows.sort_by(|a, b| b.session.created_at.cmp(&a.session.created_at));
        rows
    }

    /// `useThreadHasUnsentDraft`: a thread that is not the main one keeps a draft, in the panel's
    /// composer while it is shown there.
    pub(crate) fn has_draft(&self, thread_id: &str) -> bool {
        if self.keys_wait_in(thread_id) {
            return true;
        }
        let beside = self.composer_beside().filter(|(key, _)| *key == thread_id);
        if let Some((_, draft)) = beside {
            return !draft.is_empty();
        }
        self.drafts
            .stored
            .get(&self.draft_scope(thread_id))
            .is_some_and(|draft| !draft.is_empty())
    }

    /// The open composer goes to `from`'s draft and `to`'s comes back.
    pub(crate) fn swap_drafts(&mut self, from: &str, to: &str) {
        if from == to {
            return;
        }
        self.put_away_composer();
        // The thread that the panel shows takes the main view, with what is written in it there.
        self.in_composer(to, Self::put_away_composer);
        self.take_up_composer(to.to_owned());
    }

    /// What the composer holds becomes its owner's draft. It is nobody's until `take_up_composer`.
    pub(crate) fn put_away_composer(&mut self) {
        self.keep_comment();
        // A queued message open in the composer is not the thread's draft: the edit ends first.
        let edited = self.join_queued_edit();
        let draft = self.take_composer();
        let owner = std::mem::take(&mut self.composer_owner);
        // Said once the composer is nobody's: the thread is not on screen any more.
        if let Some(thread) = edited {
            self.say_edit_joined(&thread);
        }
        let scope = self.draft_scope(&owner);
        let incoming = std::mem::take(&mut self.incoming_images);
        if attachments::expected(&incoming) {
            self.drafts.incoming.insert(scope.clone(), incoming);
        }
        if draft.is_empty() {
            self.drafts.stored.remove(&scope);
        } else {
            self.drafts.stored.insert(scope, draft);
        }
        self.drafts.revision += 1;
    }

    /// The composer becomes `owner`'s, with its draft and what is still being read for it.
    pub(crate) fn take_up_composer(&mut self, owner: String) {
        let scope = self.draft_scope(&owner);
        self.composer_owner = owner;
        if let Some(incoming) = self.drafts.incoming.remove(&scope) {
            self.incoming_images = incoming;
        }
        if let Some(draft) = self.drafts.stored.remove(&scope) {
            self.put_composer(draft);
        }
        self.drafts.revision += 1;
    }

    /// The open composer's saved draft, once connected (the last run's).
    pub(crate) fn restore_open_draft(&mut self) {
        let key = self.draft_scope(&self.composer_key(false));
        if self.composer.trim().is_empty()
            && self.composer_images.is_empty()
            && let Some(draft) = self.drafts.stored.remove(&key)
        {
            self.put_composer(draft);
            self.drafts.revision += 1;
        }
    }

    /// Keeps a message's draft until the server took it.
    pub(crate) fn hold_sent(
        &mut self,
        send_key: String,
        composer: String,
        draft: impl Into<Arc<ComposerDraft>>,
    ) {
        let held = Some(draft.into());
        self.drafts.sent.insert(send_key, (composer, held));
    }

    /// The server took the message.
    pub(crate) fn sent_done(&mut self, send_key: &str) {
        self.drafts.sent.remove(send_key);
    }

    /// The message did not go: its draft comes back to its composer, unless
    /// something new was written there meanwhile. Returns whether it held one.
    pub(crate) fn give_back(&mut self, send_key: &str) -> bool {
        let Some((composer, Some(draft))) = self.drafts.take_sent(send_key) else {
            return false;
        };
        self.return_to_composer(&composer, draft);
        self.side_chat_unsent(send_key);
        true
    }

    /// `thread`, of `project`, changed, and left the list if it was deleted or archived: nobody
    /// could read what would come back to its composer. A message, a rewound prompt or a transcript
    /// on its way will come back to a new draft of its project instead.
    pub(crate) fn rehouse_messages_of(&mut self, thread: &str, project: String) {
        let mut sent = self.drafts.sent.values();
        let on_its_way = sent.any(|(composer, _)| composer == thread)
            || self.rewind_on_its_way(thread)
            || self.voice.awaited_in(thread);
        if on_its_way && !self.is_listed(thread) {
            let draft = format!("draft:{}", uuid::Uuid::new_v4());
            let home = (draft, project);
            self.drafts.rehoused.insert(thread.to_owned(), home);
        }
        // Nothing would show that Pluto still holds them.
        if !self.is_listed(thread) {
            self.pasted_keys.forget(&self.draft_scope(thread));
        }
    }

    fn is_listed(&self, thread: &str) -> bool {
        self.state.threads.iter().any(|listed| listed.id == thread)
    }

    /// The draft that what comes back to `composer` goes to, and its project, when it is a thread
    /// that left the list and is not back.
    pub(crate) fn rehoused(&self, composer: &str) -> Option<&(String, String)> {
        let home = self.drafts.rehoused.get(composer)?;
        (!self.is_listed(composer)).then_some(home)
    }

    /// Another server: its threads left with it.
    pub(crate) fn forget_rehoused(&mut self) {
        self.drafts.rehoused.clear();
    }

    /// The composer that takes what comes back to `composer`: itself, or the new draft that stands
    /// for a thread that is gone, with its session.
    fn home_of(&self, composer: &str) -> (String, Option<DraftSession>) {
        let Some((home, project)) = self.rehoused(composer) else {
            return (composer.to_owned(), None);
        };
        let session = DraftSession {
            project_id: Some(project.clone()),
            created_at: crate::model::now_iso(),
            ..Default::default()
        };
        (home.clone(), Some(session))
    }

    /// Puts a message back in the composer it came from, open or not, after what is there now.
    pub(crate) fn return_to_composer(&mut self, composer: &str, draft: ComposerDraft) {
        let (home, session) = self.home_of(composer);
        if self.composer_on_screen(&home) {
            self.in_composer(&home, |app| {
                let empty = app.composer.is_empty();
                app.take_back(draft);
                // What is typed next goes on from there. After words, the caret stays among them.
                if empty && let (Some(ctx), Some(field)) = (&app.egui_ctx, app.cite.prompt_field())
                {
                    caret_at_end(ctx, field, &app.composer);
                }
            });
            self.drafts.revision += 1;
        } else {
            self.store_back(&home, session, draft);
        }
    }

    fn store_back(&mut self, home: &str, session: Option<DraftSession>, draft: ComposerDraft) {
        let scope = self.draft_scope(home);
        if let Some(session) = session {
            let sessions = &mut self.drafts.sessions;
            sessions.entry(scope.clone()).or_insert(session);
        }
        let stored = &mut self.drafts.stored;
        stored.entry(scope).or_default().take_back(draft);
        self.drafts.revision += 1;
    }

    /// The side chat of `parent` stays unfinished, its server left behind: what was not sent joins
    /// the draft that `parent` has there.
    pub(crate) fn leave_side_chat(
        &mut self,
        parent: &str,
        interrupted: Interrupted,
        unsent: Option<ComposerDraft>,
    ) {
        if let Some(unsent) = unsent {
            let (home, session) = self.home_of(parent);
            self.store_back(&home, session, unsent);
        }
        let scope = self.draft_scope(parent);
        self.drafts.interrupted.insert(scope, interrupted);
        self.drafts.revision += 1;
    }

    pub(crate) fn take_back(&mut self, draft: ComposerDraft) {
        if let Some(edit) = self.queue.editing.as_mut() {
            // A queued message holds the composer: the thread's own draft waits in the edit,
            // and the composer takes it back when the edit ends.
            edit.saved.take_back(draft);
        } else {
            let mut held = self.take_composer();
            held.take_back(draft);
            self.put_composer(held);
        }
    }

    /// A linked prompt takes the open thread's draft's place (the toast's "Replace draft").
    pub(crate) fn replace_draft(&mut self, prompt: String) {
        // A queued message open in the composer ends first, or the prompt would be taken for
        // its text, and lost when the edit ended. What the user wrote in it is no draft: it
        // follows the prompt.
        let edit = self.queue.editing.as_ref();
        let edited = edit.and_then(|edit| edit.unsaved(&self.composer, &self.composer_contexts));
        self.close_queued_edit();
        self.composer = prompt;
        if let Some(edited) = edited {
            self.take_back(edited);
        }
    }

    /// `text` joins the open thread's draft, after what it already holds: the composer, or the
    /// draft a queued message open in it set aside.
    pub(crate) fn add_to_draft(&mut self, text: String) {
        let composer = self.composer_key(false);
        let draft = ComposerDraft {
            text,
            ..Default::default()
        };
        self.return_to_composer(&composer, draft);
    }

    /// Whether a message written in `composer` is on its way.
    pub(crate) fn message_on_its_way(&self, composer: &str) -> bool {
        let mut sent = self.drafts.sent.values();
        sent.any(|(from, _)| from == composer)
    }

    /// Whether the user wrote, in `thread`'s composer, what was not sent yet.
    pub(crate) fn wrote_in(&mut self, thread: &str) -> bool {
        let unfinished = self.in_composer(thread, |app| {
            // A comment being written on a quote is part of the text.
            app.keep_comment();
            app.cite.comment.is_some() || attachments::expected(&app.incoming_images)
        });
        let scope = self.draft_scope(thread);
        if unfinished.unwrap_or_else(|| self.drafts.incoming.contains_key(&scope))
            || self.pasted_keys.wait_in(&scope)
        {
            return true;
        }
        let draft = self.draft_of(thread);
        draft.is_some_and(|draft| draft.is_written())
    }

    /// The draft of `composer`, on screen or not.
    fn draft_of(&self, composer: &str) -> Option<OpenDraft<'_>> {
        let open = self.open_drafts().find(|(key, _)| *key == composer);
        let stored = || self.drafts.stored.get(&self.draft_scope(composer));
        open.map(|(_, draft)| draft)
            .or_else(|| stored().map(OpenDraft::from))
    }

    /// How many attachments the draft of `composer` holds.
    pub(crate) fn attachments_held(&self, composer: &str) -> usize {
        let draft = self.draft_of(composer);
        draft.map_or(0, |draft| draft.images.len() + draft.files.len())
    }

    /// The composer whose draft holds the attached file `id`.
    pub(crate) fn composer_of_file(&self, id: &str) -> Option<String> {
        let holds = |files: &[ComposerFile]| files.iter().any(|file| file.id == id);
        let mut open = self.open_drafts();
        if let Some((key, _)) = open.find(|(_, draft)| holds(draft.files)) {
            return Some(key.to_owned());
        }
        let server = self.draft_scope("");
        let mut stored = self.drafts.stored.iter();
        let found = stored.find(|(_, draft)| holds(&draft.files));
        found.and_then(|(scope, _)| scope.strip_prefix(&server).map(str::to_owned))
    }

    /// Empties `thread`'s composer: the thread goes, and its draft with it.
    pub(crate) fn forget_draft(&mut self, thread: &str) {
        self.take_draft(thread);
    }

    /// Empties `thread`'s composer, on screen or not, and gives what it held.
    pub(crate) fn take_draft(&mut self, thread: &str) -> ComposerDraft {
        let open = self.in_composer(thread, |app| {
            app.keep_comment();
            app.join_queued_edit();
            app.incoming_images = Incoming::default();
            app.take_composer()
        });
        let scope = self.draft_scope(thread);
        let stored = self.drafts.stored.remove(&scope);
        self.drafts.incoming.remove(&scope);
        self.pasted_keys.forget(&scope);
        self.drafts.revision += 1;
        open.or(stored).unwrap_or_default()
    }

    /// The threads of this server that keep a draft.
    pub(crate) fn threads_with_drafts(&self) -> impl Iterator<Item = &str> {
        let server = self.draft_scope("");
        let scopes = self.drafts.stored.keys();
        let stored = scopes.filter_map(move |scope| scope.strip_prefix(&server));
        let open = self.open_drafts().filter(|(_, draft)| !draft.is_empty());
        let keys = stored.chain(open.map(|(key, _)| key));
        keys.filter(|key| !key.starts_with("draft"))
    }

    /// What is being read for `thread`'s composer, on screen or not.
    pub(crate) fn take_incoming(&mut self, thread: &str) -> Option<Incoming> {
        let open = self.in_composer(thread, |app| std::mem::take(&mut app.incoming_images));
        let scope = self.draft_scope(thread);
        let incoming = open.or_else(|| self.drafts.incoming.remove(&scope));
        incoming.filter(attachments::expected)
    }

    /// A new draft holds `draft`, in no project, and waits for what is being read for it: the
    /// sidebar lists it.
    pub(crate) fn keep_as_new_draft(&mut self, draft: ComposerDraft, incoming: Option<Incoming>) {
        let session = DraftSession {
            created_at: crate::model::now_iso(),
            ..Default::default()
        };
        let home = format!("draft:{}", uuid::Uuid::new_v4());
        if let Some(incoming) = incoming {
            let scope = self.draft_scope(&home);
            self.drafts.incoming.insert(scope, incoming);
        }
        self.store_back(&home, Some(session), draft);
    }

    /// Writes in the draft of a composer that is not open, whose text `change` is given. A new
    /// thread's is listed from then on, in `project`.
    pub(crate) fn rewrite_draft(
        &mut self,
        composer: &str,
        project: Option<String>,
        change: impl FnOnce(&str) -> Option<String>,
    ) {
        let scope = self.draft_scope(composer);
        let held = self.drafts.stored.get(&scope);
        let Some(text) = change(held.map_or("", |draft| &draft.text)) else {
            return;
        };
        if composer.starts_with("draft") {
            let session = || DraftSession {
                project_id: project,
                created_at: crate::model::now_iso(),
                ..Default::default()
            };
            let sessions = &mut self.drafts.sessions;
            sessions.entry(scope.clone()).or_insert_with(session);
        }
        self.drafts.stored.entry(scope).or_default().text = text;
        self.drafts.revision += 1;
    }

    /// Every message still on its way comes back, but the first one of a side chat, which is asked
    /// again. Gives their composers.
    pub(crate) fn give_back_all(&mut self) -> BTreeSet<String> {
        self.give_back_but(|_, _| false)
    }

    /// The connection dropped: the same for those that nothing sends again.
    pub(crate) fn give_back_lost(&mut self) -> BTreeSet<String> {
        self.give_back_but(Self::message_goes_on)
    }

    fn give_back_but(&mut self, stays: impl Fn(&Self, &str) -> bool) -> BTreeSet<String> {
        let first = self.side_chats.first_message_key();
        let sent = self.drafts.sent.keys();
        let back = sent.filter(|key| Some(*key) != first.as_ref() && !stays(self, key));
        let back: Vec<String> = back.cloned().collect();
        let mut composers = BTreeSet::new();
        for key in back {
            let Some((composer, draft)) = self.drafts.take_sent(&key) else {
                continue;
            };
            if let Some(draft) = draft {
                self.return_to_composer(&composer, draft);
            }
            composers.insert(composer);
        }
        composers
    }

    /// The new thread `thread` will not exist: what was written in it since its
    /// message `send_key` left goes back with that message.
    pub(crate) fn give_back_launch(&mut self, send_key: &str, thread: &str) -> bool {
        let sent = self.drafts.sent.get(send_key);
        let Some(composer) = sent.map(|(composer, _)| composer.clone()) else {
            return false;
        };
        let given_back = self.give_back(send_key);
        let scope = self.draft_scope(thread);
        let home = self.draft_scope(&self.home_of(&composer).0);
        self.pasted_keys.move_to(&scope, &home);
        let written = self.drafts.stored.remove(&scope);
        if let Some(written) = written {
            self.return_to_composer(&composer, written);
        }
        given_back
    }

    /// The attached file `id`, whichever composer holds it: one on screen, the
    /// draft a queued message set aside there, or another's; or the message that leaves with it.
    pub(crate) fn attached_file(&mut self, id: &str) -> Option<&mut ComposerFile> {
        let edits = self.queue.editing.iter_mut();
        let set_aside = edits.flat_map(|edit| &mut edit.saved.files);
        let beside = self.panes.files_beside();
        let stored = self.drafts.stored.values_mut();
        let stored = stored.flat_map(|draft| &mut draft.files);
        let leaving = self.resent.values_mut().filter_map(Resent::file);
        let open = self.composer_files.iter_mut().chain(set_aside);
        let mut files = open.chain(beside).chain(stored).chain(leaving);
        files.find(|file| file.id == id)
    }

    /// An attachment changed, whichever composer holds it: the drafts are saved.
    pub(crate) fn attachment_changed(&mut self) {
        self.drafts.revision += 1;
    }

    /// What was read for a composer after it was left joins its draft. That of
    /// another server waits for it.
    pub(crate) fn take_incoming_elsewhere(&mut self) {
        if self.drafts.incoming.is_empty() {
            return;
        }
        let server = self.draft_scope("");
        let mut arrived = Vec::new();
        self.drafts.incoming.retain(|scope, incoming| {
            // Asked first: what is read in between is taken the next time.
            let expected = attachments::expected(incoming);
            if let Some(composer) = scope.strip_prefix(&server) {
                let read = attachments::read_so_far(incoming).into_iter();
                arrived.extend(read.map(|attached| (composer.to_owned(), attached)));
            }
            expected
        });
        for (composer, attached) in arrived {
            let scope = self.draft_scope(&composer);
            let draft = self.drafts.stored.get(&scope);
            let held = draft.map_or(0, ComposerDraft::attached);
            let accepted = self.on_behalf_of(Some(composer), |app| app.accept(attached, held));
            let Some(attached) = accepted else {
                continue;
            };
            let stored = &mut self.drafts.stored;
            stored.entry(scope).or_default().attach(attached);
            self.attachment_changed();
        }
    }

    /// The drafts of the composers on screen, by key: the open thread's, then the other's.
    fn open_drafts(&self) -> impl Iterator<Item = (&str, OpenDraft<'_>)> {
        let open = OpenDraft::of(
            self.queue.editing.as_ref(),
            &self.composer,
            &self.composer_images,
            &self.composer_files,
            &self.composer_contexts,
        );
        std::iter::once((self.composer_owner.as_str(), open)).chain(self.composer_beside())
    }

    pub(crate) fn drafts_fingerprint(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for (key, draft) in self.open_drafts() {
            key.hash(&mut hasher);
            draft.fingerprint(&mut hasher);
        }
        self.side_chats.stage().hash(&mut hasher);
        for route in self.link.waiting() {
            if let Route::Command(id) | Route::Rpc(id) = route {
                id.hash(&mut hasher);
            }
        }
        self.drafts.revision.hash(&mut hasher);
        self.drafts.questions.revision.hash(&mut hasher);
        self.workflows.revision.hash(&mut hasher);
        hasher.finish()
    }

    /// Writes the drafts a moment after the last change (every frame).
    pub(crate) fn save_drafts_when_idle(&mut self, ctx: &eframe::egui::Context) {
        let now = ctx.input(|i| i.time);
        let print = self.drafts_fingerprint();
        if print != self.drafts.seen {
            self.drafts.seen = print;
            self.drafts.changed_at = Some(now);
        }
        if print == self.drafts.written {
            return;
        }
        match self.drafts.changed_at {
            Some(at) if now - at >= SAVE_DELAY.as_secs_f64() => self.save_drafts(),
            Some(at) => {
                let left = SAVE_DELAY.as_secs_f64() - (now - at);
                super::widgets::draw_again_in(ctx, left as f32);
            }
            None => {}
        }
    }

    /// Writes the drafts, off the UI thread ([`crate::persist`]).
    pub(crate) fn save_drafts(&mut self) {
        if self.note_kept_threads(false) {
            crate::app::save_ui_state(self);
        }
        if let Some((path, text)) = self.drafts_text() {
            self.file_writer
                .write(crate::persist::File::Drafts, path, text);
        }
    }

    /// A write of the drafts failed: they count as not written, and the next change writes
    /// them again, rather than a retry every moment while the disk refuses.
    pub(crate) fn drafts_not_written(&mut self) {
        self.drafts.written = 0;
        self.drafts.changed_at = None;
    }

    /// The drafts file's path and contents, marking them written.
    pub(crate) fn drafts_text(&mut self) -> Option<(std::path::PathBuf, String)> {
        let path = drafts_path(self.client_settings_path.as_deref())?;
        self.drafts.written = self.drafts_fingerprint();
        let mut entries = serde_json::Map::new();
        let mut encoded = std::mem::take(&mut self.drafts.encoded);
        for (key, draft) in self.open_drafts().filter(|(_, draft)| !draft.is_empty()) {
            entries.insert(self.draft_scope(key), draft.entry(&mut encoded));
        }
        for (key, draft) in &self.drafts.stored {
            if !draft.is_empty() {
                entries.insert(key.clone(), stored_entry(draft, &mut encoded));
            }
        }
        // The side chat being started has the words typed for it: they are the composer's until its
        // message leaves.
        let mut interrupted: serde_json::Map<String, Value> = self
            .drafts
            .interrupted
            .iter()
            .map(|(key, interrupted)| (key.clone(), interrupted.entry(&mut encoded)))
            .collect();
        // Nor would anything else keep the words that wait for the server.
        let mut unsent = self.waiting_drafts();
        if let Some((parent, unfinished, words)) = self.unfinished_side_chat() {
            let entry = unfinished.entry(&mut encoded);
            interrupted.insert(self.draft_scope(parent), entry);
            unsent.extend(words.map(|words| (parent.to_owned(), words)));
        }
        let mut rejoined = BTreeMap::<String, (ComposerDraft, Option<DraftSession>)>::new();
        for (composer, words) in unsent {
            let (home, session) = self.home_of(&composer);
            let scope = self.draft_scope(&home);
            let (draft, _) = rejoined.entry(scope.clone()).or_insert_with(|| {
                let open = self.open_drafts().find(|(key, _)| **key == home);
                let open = open.map(|(_, draft)| draft.to_draft());
                let there = open.or_else(|| self.drafts.stored.get(&scope).cloned());
                (there.unwrap_or_default(), session)
            });
            draft.take_back(words);
        }
        let mut new_homes = Vec::new();
        for (scope, (draft, session)) in rejoined {
            entries.insert(scope.clone(), stored_entry(&draft, &mut encoded));
            new_homes.extend(session.map(|session| (scope, session.entry())));
        }
        // The encodings of images no draft holds anymore go.
        let held: std::collections::HashSet<String> = entries
            .values()
            .chain(interrupted.values().map(|entry| &entry["sent"]))
            .flat_map(|e| e["images"].as_array().cloned().unwrap_or_default())
            .filter_map(|i| i["id"].as_str().map(str::to_owned))
            .collect();
        encoded.retain(|id, _| held.contains(id));
        self.drafts.encoded = encoded;
        // Sessions go with their drafts.
        let sessions: serde_json::Map<String, Value> = self
            .drafts
            .sessions
            .iter()
            .filter(|(key, _)| entries.contains_key(*key))
            .map(|(key, session)| (key.clone(), session.entry()))
            .collect();
        let open_scope = self.draft_scope(&self.draft_key);
        let mut sessions = sessions;
        for (scope, session) in new_homes {
            sessions.entry(scope).or_insert(session);
        }
        if self.selected.is_none() && entries.contains_key(&open_scope) {
            sessions.insert(open_scope, self.open_session().entry());
        }
        let answers = self.drafts.questions.saved();
        let text = json!({"version": 1, "drafts": entries, "sessions": sessions,
            "sideChats": interrupted, "answers": answers, "workflows": self.workflows.saved()})
        .to_string();
        Some((path, text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_thread_drafts_stay_behind_as_rows() {
        use crate::app::{App, Options};
        let mut harness = egui_kittest::Harness::builder().build_eframe(|cc| {
            App::new(
                cc,
                Options {
                    server: None,
                    token: None,
                    client_settings_path: None,
                    block_turn_starts: true,
                },
            )
        });
        let config = json!({"type": "snapshot", "config": {"providers": []}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Plain", "workspaceRoot": "/fixture/plain"}],
            "threads": []}});
        let app = harness.state_mut();
        app.load_offline(&config, &shell).unwrap();
        app.start_draft(Some("p".into()));
        app.composer = "First idea".into();
        // A new thread leaves the draft behind, listed.
        app.start_draft(Some("p".into()));
        assert!(app.composer.is_empty());
        let rows = app.draft_rows(None);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].preview, "First idea");
        assert_eq!(rows[0].session.project_id.as_deref(), Some("p"));
        // Opening it brings its text back; it stays listed while open.
        let key = rows[0].key.clone();
        app.composer = "Second".into();
        app.open_draft_session(&key);
        assert_eq!(app.composer, "First idea");
        let keys: Vec<String> = app.draft_rows(None).into_iter().map(|r| r.key).collect();
        assert_eq!(keys.len(), 2);
        assert!(keys.contains(&key));
        app.discard_draft_session(&key);
        assert!(app.composer.is_empty());
        assert_eq!(app.draft_rows(None).len(), 1);
    }

    /// An app offline, with threads `a` and `b`; `a` is open, its draft in the composer.
    fn app_with_a_draft_on_a(
        harness: &mut egui_kittest::Harness<'_, App>,
    ) -> eframe::egui::Context {
        let ctx = harness.ctx.clone();
        let app = harness.state_mut();
        app.select_thread(Some("b".into()));
        app.composer = "b's draft".into();
        app.select_thread(Some("a".into()));
        app.composer = "a's draft".into();
        ctx
    }

    fn queued(text: &str) -> crate::ui::queue::QueuedRun {
        crate::ui::queue::QueuedRun {
            run_id: "r".into(),
            text: text.into(),
            attachments: Vec::new(),
        }
    }

    /// Leaving a thread while one of its queued messages is open in the composer: each
    /// thread keeps its own draft, and the queued text becomes neither.
    #[test]
    fn switching_threads_during_a_queued_edit_keeps_both_drafts() {
        let mut harness = crate::app::offline_harness();
        let ctx = app_with_a_draft_on_a(&mut harness);
        let app = harness.state_mut();
        app.begin_queued_edit(&ctx, "a", &queued("queued text"));
        assert_eq!(app.composer, "queued text");
        app.select_thread(Some("b".into()));
        // The next frame notices the edit's thread is gone.
        app.check_queued_edit(&ctx);
        assert_eq!(app.composer, "b's draft");
        app.select_thread(Some("a".into()));
        assert_eq!(app.composer, "a's draft");
    }

    /// A message that did not go comes back while a queued message is open in the composer:
    /// it joins the thread's own draft, which the composer takes back when the edit ends.
    #[test]
    fn a_message_given_back_during_a_queued_edit_survives_the_edit() {
        let mut harness = crate::app::offline_harness();
        let ctx = app_with_a_draft_on_a(&mut harness);
        let app = harness.state_mut();
        // The message went from `a`'s composer, which held only it.
        app.composer.clear();
        let composer = app.composer_key(false);
        let sent = ComposerDraft {
            text: "the message".into(),
            ..ComposerDraft::default()
        };
        app.hold_sent("k".into(), composer, sent);
        app.begin_queued_edit(&ctx, "a", &queued("queued text"));
        assert!(app.give_back("k"));
        assert_eq!(app.composer, "queued text", "the edit keeps the composer");
        app.end_queued_edit(&ctx);
        assert_eq!(app.composer, "the message");
    }

    /// A rewind that ends while a queued message is open in the composer: its prompt joins the
    /// thread's own draft, which the composer takes back when the edit ends.
    #[test]
    fn a_rewinds_prompt_during_a_queued_edit_survives_the_edit() {
        let mut harness = crate::app::offline_harness();
        let ctx = app_with_a_draft_on_a(&mut harness);
        let app = harness.state_mut();
        app.rewind = Some(crate::ui::rewind::Rewind::Pending {
            command: "c".into(),
            thread: "a".into(),
            witness: "r".into(),
            prompt: "Fix the bug".into(),
        });
        app.begin_queued_edit(&ctx, "a", &queued("queued text"));
        app.rewind_done("c", None);
        // The thread's content, without the run that followed: it is over.
        let projection = json!({"thread": {"id": "a"}});
        let content = json!({"kind": "snapshot", "snapshotSequence": 3, "projection": projection});
        app.load_offline_thread(&content).unwrap();
        app.follow_rewinds(&ctx);
        assert_eq!(app.composer, "queued text", "the edit keeps the composer");
        app.end_queued_edit(&ctx);
        assert_eq!(app.composer, "a's draft\n\nFix the bug");
    }

    /// Replacing the draft with a linked prompt while a queued message is open: the edit ends
    /// first, so the prompt becomes the thread's draft rather than the queued message's text.
    #[test]
    fn a_linked_prompt_replacing_the_draft_ends_a_queued_edit() {
        let mut harness = crate::app::offline_harness();
        let ctx = app_with_a_draft_on_a(&mut harness);
        let app = harness.state_mut();
        app.begin_queued_edit(&ctx, "a", &queued("queued text"));
        app.replace_draft("the linked prompt".into());
        assert!(app.queue.editing.is_none());
        assert_eq!(app.composer, "the linked prompt");
    }

    /// The drafts written while a queued message is open hold the thread's draft, so that
    /// quitting or a crash during the edit keeps it.
    #[test]
    fn drafts_written_during_a_queued_edit_hold_the_threads_draft() {
        let mut harness = crate::app::offline_harness();
        let ctx = app_with_a_draft_on_a(&mut harness);
        let app = harness.state_mut();
        app.client_settings_path = Some(std::path::PathBuf::from("/nonexistent/settings.json"));
        app.begin_queued_edit(&ctx, "a", &queued("queued text"));
        let (_, text) = app.drafts_text().unwrap();
        let written: Value = serde_json::from_str(&text).unwrap();
        let prompts: Vec<&str> = written["drafts"]
            .as_object()
            .unwrap()
            .values()
            .filter_map(|draft| draft["prompt"].as_str())
            .collect();
        assert!(prompts.contains(&"a's draft"), "{prompts:?}");
        assert!(!prompts.contains(&"queued text"), "{prompts:?}");
    }

    #[test]
    fn draft_rows_preview_their_first_line() {
        assert_eq!(
            preview_text("\n  Look at [main.rs](file:///a/main.rs) now\nmore", 0),
            "Look at main.rs now"
        );
        // What the "@" menu escapes in a name.
        let link = crate::ui::command_menu::file_link;
        for name in ["my_file.rs", "[id].ts", "[id](a).md", "R&D*~`<.md"] {
            let prompt = format!("Fix ({}), see [the docs](https://e.test/a)", link(name));
            let read = format!("Fix ({name}), see the docs");
            assert_eq!(preview_text(&prompt, 0), read);
        }
        assert_eq!(
            preview_text(r"see [my\_page](https://e.test)", 0),
            "see my_page"
        );
        assert_eq!(preview_text("  ", 1), "1 attachment");
        assert_eq!(preview_text("", 3), "3 attachments");
        let session = DraftSession {
            project_id: Some("p".into()),
            created_at: "2026-10-29T10:00:00.000Z".into(),
            env_mode: Some("worktree".into()),
            branch: Some("main".into()),
            worktree: None,
            repositories: Some(vec!["/w/api".into(), "/w/web app".into()]),
        };
        assert_eq!(DraftSession::read(&session.entry()), session);
        // None chosen is a choice too, and no choice is none.
        for repositories in [Some(Vec::new()), None] {
            let session = DraftSession {
                repositories,
                ..session.clone()
            };
            assert_eq!(DraftSession::read(&session.entry()), session);
        }
    }

    #[test]
    fn drafts_round_trip_without_unfinished_uploads() {
        let draft = ComposerDraft {
            text: "half a thought".into(),
            files: vec![
                ComposerFile {
                    id: "a".into(),
                    name: "done.txt".into(),
                    mime_type: "text/plain".into(),
                    size: 3,
                    source: FileSource::Disk(std::path::PathBuf::new()),
                    upload: Some(Ok("stored".into())),
                },
                ComposerFile {
                    id: "b".into(),
                    name: "uploading.txt".into(),
                    mime_type: "text/plain".into(),
                    size: 3,
                    source: FileSource::Disk(std::path::PathBuf::new()),
                    upload: None,
                },
            ],
            contexts: vec![json!({"contextId": "terminal_1"})],
            ..Default::default()
        };
        let read = read_draft(&stored_entry(&draft, &mut HashMap::new()));
        assert_eq!(read.text, "half a thought");
        assert_eq!(read.files.len(), 1);
        assert_eq!(read.files[0].upload, Some(Ok("stored".into())));
        assert_eq!(read.contexts.len(), 1);
        assert!(ComposerDraft::default().is_empty());
    }
}
