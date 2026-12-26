//! Chat versions (Pluto, not upstream), after ChatGPT: editing a message or
//! asking any answer again keeps the conversation as it was and continues a
//! new version of it, and "‹ 2/3 ›" under a message switches between the
//! versions that branch there. The chat sidebar lists one entry per
//! conversation.
//!
//! A version is a thread. Past the first message it is a `thread.fork` of
//! the thread that owns the run before the message, at that run: the server
//! shows the shared history and hands the agent its context. A first
//! message has no run to fork from, so its versions are new chats linked to
//! the first one in the chat space's `.pluto/versions.json`.
//!
//! The reader stays in the conversation, and what they edited in its editor,
//! until the server has the new version's message: a version refused leaves
//! nothing behind.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{self, CornerRadius, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use pluto_core::chat_files::{Change, ChatFile, FileKind, Unreadable};
use serde_json::{Value, json};

use crate::app::App;
use crate::model::{Detail, Thread, TurnItem};
use crate::protocol::NO_RECEIPT;
use crate::theme::{self, Weight, font};
use crate::timeline::Message;
use crate::timeline::notices::sent_to_user;
use crate::ui::chat_image::asks_for_image;
use crate::ui::composer::{TurnSend, launch_input, message_dispatch};
use crate::ui::toasts::{Action, Kind, Toast};
use crate::ui::widgets;

/// The id of the message that `item` shows as the agent's own words: its reply, or what it sent
/// with a tool.
fn said_as(item: &TurnItem) -> Option<&str> {
    match item.kind.as_str() {
        "assistant_message" => item.str("messageId"),
        _ => sent_to_user(item).map(|_| item.id.as_str()),
    }
}

#[derive(Default)]
pub(crate) struct ChatVersions {
    /// The user message being edited, and its text.
    pub(crate) editing: Option<(String, String)>,
    /// The editor takes the focus when it opens.
    pub(crate) focus_editor: bool,
    /// First-message versions: thread → the conversation's first chat.
    /// `None` until read.
    roots: Option<HashMap<String, String>>,
    /// Those of `roots` that the file does not have yet, each with its first
    /// chat.
    unsaved: Vec<(String, String)>,
    /// The server was asked for the file, or handed the links above: not
    /// again on its own, whatever came of it, before the connection is back.
    asked: bool,
    /// A version that waits for the messages before the ones loaded, which
    /// say where it branches.
    waiting: Option<Waiting>,
    /// The version whose message the server does not have yet.
    leaving: Option<Leaving>,
    /// Versions made without their message, deleted once the server lists
    /// them; and whether that message is known not to have arrived.
    empty: Vec<(String, bool)>,
}

impl ChatVersions {
    /// Has the file link `version` to the conversation that `first` started.
    fn link(&mut self, version: String, first: String) {
        let roots = self.roots.get_or_insert_default();
        roots.insert(version.clone(), first.clone());
        self.unsaved.push((version, first));
        self.asked = false;
    }
}

/// `text` in place of the user message `message_id` of the chat `thread_id`.
struct Waiting {
    thread_id: String,
    message_id: String,
    text: String,
}

/// A new version of the message `message_id` of the chat `thread_id`, on its
/// way.
struct Leaving {
    thread_id: String,
    message_id: String,
    /// What was sent, for its editor.
    text: String,
    version: String,
    /// The conversation's first chat, for a version of its first message: the
    /// file links them once the server may have the version.
    first: Option<String>,
    /// Where the answer about the fork lands, until it was made: its message
    /// waits for it. A first message has none.
    fork: Option<String>,
    /// Where the answer about the message lands (`TurnSend::send_key`).
    message: String,
    /// It had no answer in time, there or about its fork: its reader no longer expects it to open.
    waited: bool,
}

/// Where versions of a message branch off.
#[derive(Clone, Debug, PartialEq)]
enum BranchPoint {
    /// Before the first message of the conversation started by this chat.
    Start(String),
    /// After `run`, owned by `thread`.
    After { thread: String, run: String },
}

/// The `messageId` of a visible user message, with its row index.
fn user_message_index(detail: &Detail, message_id: &str) -> Option<usize> {
    detail.visible.iter().position(|row| {
        row.item.kind == "user_message" && row.item.str("messageId") == Some(message_id)
    })
}

/// The thread a visible row belongs to: its source for inherited rows.
fn owner(detail: &Detail, index: usize) -> String {
    let row = &detail.visible[index];
    if row.source_thread_id.is_empty() {
        detail.id().to_owned()
    } else {
        row.source_thread_id.clone()
    }
}

/// The run before the message at `index`, with its owner: that of the message
/// before, since what an older run leaves in the background may come later.
fn run_before(detail: &Detail, index: usize) -> Option<(String, String)> {
    let run = detail.visible[index].item.run_id.as_deref();
    detail.visible[..index]
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, row)| matches!(row.item.kind.as_str(), "user_message" | "assistant_message"))
        .find_map(|(at, row)| {
            let other = row.item.run_id.as_deref()?;
            (Some(other) != run).then(|| (owner(detail, at), other.to_owned()))
        })
}

impl App {
    /// The listed thread `id`, unless it is deleted.
    pub(crate) fn live_thread(&self, id: &str) -> Option<&Arc<Thread>> {
        let thread = self.listed_thread(id);
        thread.filter(|t| t.deleted_at.is_none())
    }

    /// The threads of every chat project but the deleted ones.
    fn live_chats(&self) -> impl Iterator<Item = &Arc<Thread>> {
        self.chat_threads().filter(|t| t.deleted_at.is_none())
    }

    /// Follows `parent` up from `thread_id`, as far as it leads to a known
    /// thread.
    fn climb(&self, thread_id: &str, parent: impl Fn(&Thread) -> Option<String>) -> String {
        let mut id = thread_id.to_owned();
        // Threads never loop; the bound only guards against bad data.
        for _ in 0..256 {
            match self.live_thread(&id).and_then(|t| parent(t)) {
                Some(parent) if self.live_thread(&parent).is_some() => id = parent,
                _ => break,
            }
        }
        id
    }

    /// The thread `thread` was made from, and the run it was forked at; no
    /// run for a new first message.
    fn source<'a>(&'a self, thread: &'a Thread) -> Option<(&'a str, Option<&'a str>)> {
        match &thread.forked_from {
            Some(from) if from["type"] == "run" => {
                Some((from["threadId"].as_str()?, from["runId"].as_str()))
            }
            _ => {
                let root = self.chat_versions.roots.as_ref()?.get(&thread.id)?;
                Some((root, None))
            }
        }
    }

    /// The chat `thread` is a version of, if any: one the version switcher
    /// leads back to (`versions_at`), since the lists show one of them. So
    /// neither a side chat nor a fork of one is a version, nor a fork from
    /// the last run of its source, which it goes on from.
    fn version_parent(&self, thread: &Thread) -> Option<String> {
        let (source, run) = self.source(thread)?;
        let parent = self.live_thread(source)?;
        let branches = run.is_none_or(|run| parent.latest_run_id.as_deref() != Some(run));
        (branches && !thread.is_aside() && !parent.is_aside()).then(|| source.to_owned())
    }

    /// The first chat of the conversation `thread_id` is a version of.
    fn version_root(&self, thread_id: &str) -> String {
        self.climb(thread_id, |t| self.version_parent(t))
    }

    /// The first chat that `thread_id` came from, for the temporary chats,
    /// which are kept and left together. The server deletes side chats and
    /// subagents with the chat above them, so unlike `version_root` this
    /// climbs through them, by their parent: a side chat opened during its
    /// parent's first turn has no run it was forked at.
    pub(crate) fn first_chat(&self, thread_id: &str) -> String {
        self.climb(thread_id, |t| {
            if t.is_subagent() || t.is_side_chat() {
                t.lineage.parent_thread_id.clone()
            } else {
                self.source(t).map(|(source, _)| source.to_owned())
            }
        })
    }

    /// Every chat's first version.
    pub(crate) fn version_roots(&self) -> HashMap<String, String> {
        self.live_chats()
            .map(|t| (t.id.clone(), self.version_root(&t.id)))
            .collect()
    }

    /// Whether `thread` is a version of a chat: a side chat is forked from
    /// one too, but it is another conversation.
    fn is_chat_version(&self, thread: &Thread) -> bool {
        !thread.is_aside() && self.is_chat_thread(thread)
    }

    /// Every version of `thread_id`'s conversation, itself included; a
    /// thread that is not a chat's version stands alone.
    pub(crate) fn chat_family(&self, thread_id: &str) -> Vec<String> {
        let is_version = self
            .live_thread(thread_id)
            .is_some_and(|t| self.is_chat_version(t));
        if !is_version {
            return vec![thread_id.to_owned()];
        }
        let root = self.version_root(thread_id);
        self.live_chats()
            .filter(|t| self.is_chat_version(t) && self.version_root(&t.id) == root)
            .map(|t| t.id.clone())
            .collect()
    }

    /// Whether any version of the chat `thread_id` is pinned.
    pub(crate) fn chat_pinned(&self, thread_id: &str) -> bool {
        let family = self.chat_family(thread_id);
        self.state
            .threads
            .iter()
            .any(|t| t.pinned_at.is_some() && family.contains(&t.id))
    }

    /// One thread per conversation among `chats`: the open one, else the
    /// one used last; and whether any version of it is pinned.
    pub(crate) fn chat_conversations(&self, chats: Vec<Arc<Thread>>) -> Vec<(Arc<Thread>, bool)> {
        let pinned: std::collections::HashSet<String> = self
            .live_chats()
            .filter(|t| t.pinned_at.is_some())
            .map(|t| self.version_root(&t.id))
            .collect();
        let last = |t: &Thread| {
            t.latest_user_message_at
                .clone()
                .unwrap_or_else(|| t.updated_at.clone())
        };
        let mut shown: HashMap<String, Arc<Thread>> = HashMap::new();
        for thread in chats {
            let root = self.version_root(&thread.id);
            let keep = match shown.get(&root) {
                None => true,
                Some(kept) => {
                    let open = |t: &Thread| self.selected.as_deref() == Some(t.id.as_str());
                    !open(kept) && (open(&thread) || last(&thread) > last(kept))
                }
            };
            if keep {
                shown.insert(root, thread);
            }
        }
        shown
            .into_iter()
            .map(|(root, thread)| (thread, pinned.contains(&root)))
            .collect()
    }

    /// Where the open chat's message `message_id` can branch, and the
    /// version it shows there. None while older messages are not loaded
    /// that may come right before it.
    fn branch_point(&self, detail: &Detail, message_id: &str) -> Option<(BranchPoint, String)> {
        let index = user_message_index(detail, message_id)?;
        let shown = owner(detail, index);
        let point = match run_before(detail, index) {
            Some((thread, run)) => BranchPoint::After { thread, run },
            None if detail.history.has_more => return None,
            None => BranchPoint::Start(self.version_root(&shown)),
        };
        Some((point, shown))
    }

    /// The versions that branch at `point`, oldest first.
    fn versions_at(&self, point: &BranchPoint, shown: &str) -> Vec<String> {
        let mut versions: Vec<&Arc<Thread>> = self
            .state
            .threads
            .iter()
            .filter(|t| t.deleted_at.is_none() && self.is_chat_version(t))
            .filter(|t| match point {
                BranchPoint::Start(root) => {
                    &t.id == root
                        || self
                            .chat_versions
                            .roots
                            .as_ref()
                            .is_some_and(|roots| roots.get(&t.id) == Some(root))
                }
                BranchPoint::After { thread, run } => {
                    let forked = t.forked_from.as_ref().is_some_and(|from| {
                        from["type"] == "run"
                            && from["threadId"] == *thread
                            && from["runId"] == *run
                    });
                    // The thread the run belongs to is a version when it
                    // went on after it.
                    let original = &t.id == thread
                        && (t.id == shown || t.latest_run_id.as_deref() != Some(run.as_str()));
                    forked || original
                }
            })
            .collect();
        versions.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
        versions.into_iter().map(|t| t.id.clone()).collect()
    }

    /// The versions of the open chat's message `message_id` and the one
    /// shown, when there are several.
    pub(crate) fn message_versions(
        &self,
        message_id: &str,
    ) -> Option<(Vec<String>, usize, Option<String>)> {
        if !self
            .current_thread()
            .is_some_and(|t| self.is_chat_thread(&t))
        {
            return None;
        }
        let detail = self.current_detail()?;
        let (point, shown) = self.branch_point(&detail, message_id)?;
        let versions = self.versions_at(&point, &shown);
        let at = versions.iter().position(|id| *id == shown)?;
        // The thread that owns the run before the message goes on past it
        // itself; its later forks branch elsewhere.
        let original = match point {
            BranchPoint::After { thread, .. } => Some(thread),
            BranchPoint::Start(_) => None,
        };
        (versions.len() > 1).then_some((versions, at, original))
    }

    /// Whether the open chat's message `message_id` can be edited or
    /// regenerated now.
    pub(crate) fn can_branch(&self, message_id: &str) -> bool {
        let Some(thread) = self.current_thread() else {
            return false;
        };
        // A message sent into a running answer is part of that turn.
        let starts_turn = |detail: &Detail| {
            user_message_index(detail, message_id).is_some_and(|index| {
                !matches!(
                    detail.visible[index].item.str("inputIntent"),
                    Some("steer" | "promoted_queued_to_steer")
                )
            })
        };
        !thread.is_running()
            && self.chat_versions.leaving.is_none()
            && self.is_chat_thread(&thread)
            && self
                .current_detail()
                .is_some_and(|detail| starts_turn(&detail))
    }

    /// The thread to open for `version`: the version itself when it is the
    /// original, else the one used last among it and the versions forked
    /// from it, as ChatGPT opens a branch where it was left.
    fn latest_in_branch(&self, version: &str, original: Option<&str>) -> String {
        if original == Some(version) {
            return version.to_owned();
        }
        let descends = |id: &str| {
            let mut current = id.to_owned();
            for _ in 0..256 {
                if current == version {
                    return true;
                }
                match self
                    .live_thread(&current)
                    .and_then(|t| self.version_parent(t))
                {
                    Some(parent) => current = parent,
                    None => return false,
                }
            }
            false
        };
        let last = |t: &Thread| {
            t.latest_user_message_at
                .clone()
                .unwrap_or_else(|| t.updated_at.clone())
        };
        self.live_chats()
            .filter(|t| self.is_chat_version(t) && descends(&t.id))
            .max_by(|a, b| last(a).cmp(&last(b)))
            .map_or_else(|| version.to_owned(), |t| t.id.clone())
    }

    /// The user message that `message_id`, the last thing its run said in the
    /// open chat, is to: the first of the run. What was sent into the run is
    /// not asked again; and an answer whose question is gone, or shown with the
    /// agent's own (`async-answer:`), cannot be.
    pub(crate) fn regenerable_prompt(&self, message_id: &str) -> Option<(String, String)> {
        let detail = self.current_detail()?;
        let rows = detail.visible.iter().map(|row| &row.item);
        let said = rows.clone().filter(|item| said_as(item).is_some());
        let answer = said
            .clone()
            .find(|item| said_as(item) == Some(message_id))?;
        let run = answer.run_id.as_deref()?;
        let mut of_run = rows.filter(|item| item.run_id.as_deref() == Some(run));
        // A reply that ended without a word is not drawn below what its run said.
        let unseen = |item: &Arc<TurnItem>| {
            item.kind == "assistant_message" && item.text().trim().is_empty()
        };
        let after = said.skip_while(|item| said_as(item) != Some(message_id));
        let mut after = after.skip(1).filter(|item| item.run_id == answer.run_id);
        if !after.all(unseen) {
            return None;
        }
        let prompt = of_run.find(|item| item.kind == "user_message")?;
        let id = prompt.str("messageId")?;
        (!id.starts_with("async-answer:")).then(|| (id.to_owned(), prompt.text().to_owned()))
    }

    /// Continues a new version of the open chat with `text` in place of
    /// the user message `message_id`, and opens it once the server has it.
    /// With nothing loaded before the message, it first loads what is.
    pub(crate) fn branch_message(&mut self, message_id: &str, text: &str) {
        if self.another_leaves() {
            return;
        }
        if let Some(why) = self.send_block() {
            self.notify(Kind::Warning, why);
            return;
        }
        let text = text.trim();
        let (Some(thread), Some(detail)) = (self.current_thread(), self.current_detail()) else {
            return;
        };
        let Some(original) = user_message_index(&detail, message_id) else {
            return;
        };
        // The new version carries the message's files and context records:
        // the server takes attachments a thread already holds as they are.
        let original = &detail.visible[original].item;
        let attachments = original.get("attachments").clone();
        let context = original.get("context").clone();
        // Files alone are a question too.
        let asks = !text.is_empty() || attachments.as_array().is_some_and(|a| !a.is_empty());
        if !asks || thread.is_running() {
            return;
        }
        let Some((point, _)) = self.branch_point(&detail, message_id) else {
            self.load_earlier_history();
            let detail = self.current_detail().filter(|d| {
                // Asked for, or refused at once.
                d.history.loading || d.history.error.is_some()
            });
            self.chat_versions.waiting = detail.map(|detail| Waiting {
                thread_id: detail.id().to_owned(),
                message_id: message_id.to_owned(),
                text: text.to_owned(),
            });
            return;
        };
        let image = asks_for_image(&context);
        let Some(model) = self.question_model(false, image) else {
            return;
        };
        let version = uuid::Uuid::new_v4().to_string();
        let mut first = None;
        let mut send = match point {
            BranchPoint::After { thread: owner, run } => TurnSend {
                thread_id: version.clone(),
                before: vec![json!({
                    "type": "thread.fork",
                    "commandId": uuid::Uuid::new_v4().to_string(),
                    "createdBy": "user",
                    "creationSource": "web",
                    "sourceThreadId": owner,
                    "targetThreadId": version,
                    "sourcePoint": {"type": "run", "runId": run},
                    "title": thread.title,
                })],
                message: message_dispatch(&version, text, &model, "auto"),
                launch: false,
                uploads: Vec::new(),
                redirect: None,
            },
            BranchPoint::Start(root) => {
                // Without the file, this chat may itself be a version of
                // another, which the new one would not be linked to.
                if self.chat_versions.roots.is_none() {
                    self.versions_unread();
                    return;
                }
                first = Some(root);
                let mut message = launch_input(
                    &version,
                    &thread.project_id,
                    &thread.title,
                    text,
                    &model,
                    &self.composer_runtime_mode(false),
                    &thread.interaction_mode,
                );
                // The conversation keeps its title.
                message["generateTitle"] = json!(false);
                TurnSend {
                    thread_id: version.clone(),
                    before: Vec::new(),
                    message,
                    launch: true,
                    uploads: Vec::new(),
                    redirect: None,
                }
            }
        };
        send.set_attachments(attachments);
        if context.is_object() {
            if send.launch {
                send.message["initialMessage"]["context"] = context;
            } else {
                send.message["context"] = context;
            }
        }
        if !self.may_leave(&send) {
            // It said why. What was written stays in its editor.
            return;
        }
        if image {
            self.leaves_for_image(&send, false);
        }
        if let Some((first, roots)) = first.clone().zip(self.chat_versions.roots.as_mut()) {
            // The server may list it before it answers.
            roots.insert(version.clone(), first);
        }
        let fork = send.before.first().and_then(|it| it["commandId"].as_str());
        self.chat_versions.leaving = Some(Leaving {
            thread_id: thread.id.clone(),
            message_id: message_id.to_owned(),
            text: text.to_owned(),
            version,
            first,
            fork: fork.map(|id| format!("command:{id}")),
            message: send.send_key(),
            waited: false,
        });
        self.start_turn(send);
    }

    /// Opens the editor of the message `message_id`, which reads `text`. That of a version on its
    /// way holds what was sent, and no other opens meanwhile: it may come back.
    pub(crate) fn edit_message(&mut self, message_id: &str, text: &str) {
        let leaving = self.chat_versions.leaving.as_ref();
        let sent = leaving.filter(|leaving| leaving.message_id == message_id);
        let text = sent.map_or(text, |leaving| &leaving.text).to_owned();
        if sent.is_none() && self.another_leaves() {
            return;
        }
        self.chat_versions.editing = Some((message_id.to_owned(), text));
        self.chat_versions.focus_editor = true;
    }

    /// Whether a version is on its way, which is said: they are made one at a time.
    fn another_leaves(&mut self) -> bool {
        let leaves = self.chat_versions.leaving.is_some();
        if leaves {
            self.notify(Kind::Info, "Another new version is still being sent");
        }
        leaves
    }

    /// The version that waits for the server goes no more: its text is in its editor.
    fn take_back_version(&mut self) {
        let leaving = &mut self.chat_versions.leaving;
        let Some(leaving) = leaving.take() else {
            return;
        };
        if !self.stop_sending(&leaving.message) {
            self.chat_versions.leaving = Some(leaving);
            return;
        }
        self.version_gone(leaving, false, "");
        self.taken_back("its editor");
    }

    /// Whether a new version of the message `message_id` is on its way.
    fn version_leaves(&self, message_id: &str) -> bool {
        let leaving = self.chat_versions.leaving.as_ref();
        leaving.is_some_and(|leaving| leaving.message_id == message_id)
    }

    /// The server did what `key` asked (`TurnSend::send_key`): the version
    /// whose message that was opens, unless its reader left the chat. One
    /// that waited does not take them from what they write meanwhile either.
    pub(crate) fn version_taken(&mut self, key: &str) {
        let Some(leaving) = &mut self.chat_versions.leaving else {
            return;
        };
        if leaving.fork.as_deref() == Some(key) {
            leaving.fork = None;
        }
        let Some(taken) = self.chat_versions.leaving.take_if(|it| it.message == key) else {
            return;
        };
        let versions = &mut self.chat_versions;
        let editing = &mut versions.editing;
        editing.take_if(|(message, _)| *message == taken.message_id);
        if let Some(first) = taken.first {
            versions.link(taken.version.clone(), first);
        }
        if self.selected.as_deref() != Some(taken.thread_id.as_str()) {
            return;
        }
        if taken.waited && self.wrote_in(&taken.thread_id) {
            let mut toast = Toast::new(Kind::Success, "The new version is ready");
            toast.action = Some(("Open".into(), Action::OpenThread(taken.version)));
            self.toasts.add(toast);
        } else {
            self.select_thread(Some(taken.version));
        }
    }

    /// The server refused what `key` asked, for the reason `error`. Whether
    /// that was a version on its way: its reader stays where they are, with
    /// the text they edited.
    pub(crate) fn version_refused(&mut self, key: &str, error: &str) -> bool {
        let leaving = self
            .chat_versions
            .leaving
            .take_if(|leaving| leaving.fork.as_deref() == Some(key) || leaving.message == key);
        let Some(leaving) = leaving else {
            return false;
        };
        let why = crate::app::not_done("The chat has no new version", error);
        self.version_gone(leaving, error != NO_RECEIPT, &why);
        true
    }

    /// The message of a version could not leave once its fork was made, for a
    /// reason that was said; `key` is where its answer would land.
    pub(crate) fn version_unsent(&mut self, key: &str) {
        let leaving = self.chat_versions.leaving.take_if(|it| it.message == key);
        if let Some(leaving) = leaving {
            self.version_gone(leaving, true, "");
        }
    }

    /// The connection is gone, with the answers to come. A version goes on: the link sends its fork
    /// again, then its message.
    pub(crate) fn chat_versions_lost(&mut self) {
        self.chat_versions.asked = false;
    }

    /// `leaving` has not its message, for sure or not: what was made of it is
    /// taken away, and the reader told `why`, if there is still something to say.
    fn version_gone(&mut self, leaving: Leaving, sure: bool, why: &str) {
        // Its message leaves only once the fork is made.
        let held = leaving
            .fork
            .as_deref()
            .and_then(|it| it.strip_prefix("command:"));
        if let Some(fork) = held {
            self.turn_sends.remove(&format!("after:{fork}"));
        }
        let versions = &mut self.chat_versions;
        match leaving.first {
            None => {
                let empty = (leaving.version, sure || held.is_some());
                versions.empty.push(empty);
            }
            Some(first) if !sure => versions.link(leaving.version, first),
            Some(_) => {
                let roots = versions.roots.as_mut();
                roots.and_then(|roots| roots.remove(&leaving.version));
            }
        }
        // Its editor takes the keyboard again.
        let editing = versions.editing.as_ref();
        versions.focus_editor |= editing.is_some_and(|(id, _)| *id == leaving.message_id);
        if !why.is_empty() {
            let why = why.to_owned();
            self.on_behalf_of(Some(leaving.thread_id), |app| app.refused(why, false));
        }
    }

    /// Deletes the versions made without their message, which would show the
    /// chat cut short in the lists. The server that knows how checks that they
    /// are empty.
    fn delete_empty_versions(&mut self) {
        if self.chat_versions.empty.is_empty() || !self.connected() {
            return;
        }
        let empty = std::mem::take(&mut self.chat_versions.empty);
        let (listed, awaited): (Vec<_>, Vec<_>) = empty
            .into_iter()
            .partition(|(version, _)| self.live_thread(version).is_some());
        self.chat_versions.empty = awaited;
        for (version, sure) in listed {
            if self.capability("sideChats") {
                self.delete_if_unused(&version);
            } else if sure {
                self.dispatch(crate::model::command("thread.delete", &version));
            }
        }
    }

    /// Makes the version that waited for older messages, once they are
    /// there. The reader who opened another thread meanwhile gave it up.
    fn continue_version(&mut self) {
        let Some(waiting) = &self.chat_versions.waiting else {
            return;
        };
        let detail = self
            .current_detail()
            .filter(|d| d.id() == waiting.thread_id);
        if detail.as_ref().is_some_and(|d| d.history.loading) {
            return;
        }
        let waiting = self.chat_versions.waiting.take();
        let (Some(waiting), Some(detail)) = (waiting, detail) else {
            return;
        };
        if let Some(error) = &detail.history.error {
            self.toasts.add(
                Toast::new(Kind::Error, "Could not load earlier messages")
                    .description(format!("The chat has no new version. {error}")),
            );
        } else {
            self.branch_message(&waiting.message_id, &waiting.text);
        }
    }

    /// Makes the version that waits, reads the first-message versions once the
    /// chat space exists, and saves the new ones.
    pub(crate) fn poll_chat_versions(&mut self) {
        let leaving = self.chat_versions.leaving.as_ref();
        if leaving.is_some_and(|leaving| self.message_waits(&leaving.message))
            && let Some(leaving) = &mut self.chat_versions.leaving
        {
            leaving.waited = true;
        }
        self.continue_version();
        self.delete_empty_versions();
        let versions = &self.chat_versions;
        let nothing = versions.roots.is_some() && versions.unsaved.is_empty();
        if versions.asked || nothing || !self.connected() {
            return;
        }
        let Some(chats) = self.chats_project() else {
            return;
        };
        self.chat_versions.asked = true;
        let unsaved = std::mem::take(&mut self.chat_versions.unsaved);
        if unsaved.is_empty() {
            self.read_chat_file(&ChatFile::new(FileKind::Versions, chats.workspace_root));
        } else {
            self.change_chat_file(&chats.workspace_root, Change::Versions(unsaved));
        }
    }

    /// The versions' `file` was read or written, or could not be.
    pub(crate) fn chat_versions_read(&mut self, file: &ChatFile) {
        match self.chat_files.shown(file) {
            Some(Ok(held)) => {
                let versions = &mut self.chat_versions;
                let mut roots = parse_roots(&held);
                roots.extend(versions.unsaved.iter().cloned());
                let leaving = versions.leaving.iter();
                roots
                    .extend(leaving.filter_map(|it| Some((it.version.clone(), it.first.clone()?))));
                versions.roots = Some(roots);
            }
            // The links it had when it was read last stay.
            Some(Err(error)) if self.chat_versions.roots.is_none() => {
                let title = "Could not read the chat versions";
                let shows = "Until they are, each version of a first message shows as a chat.";
                let toast = Toast::new(Kind::Warning, title);
                self.toasts
                    .add_once(toast.description(format!("{} {shows}", error.reason())));
            }
            _ => {}
        }
    }

    /// The versions' `file` was damaged, and starts over: the links that were
    /// read before are written again.
    pub(crate) fn chat_versions_started_over(&mut self, file: &ChatFile) {
        let Some(Ok(held)) = self.chat_files.shown(file) else {
            return;
        };
        let held = parse_roots(&held);
        let versions = &mut self.chat_versions;
        let known = versions.roots.iter().flatten();
        let lost = known.filter(|(chat, _)| !held.contains_key(*chat));
        let lost: Vec<(String, String)> = lost.map(|(a, b)| (a.clone(), b.clone())).collect();
        if !lost.is_empty() {
            // Those that waited already are among them.
            versions.unsaved = lost;
            versions.asked = false;
        }
    }

    /// Versions that could not be saved: they show here, and are saved with
    /// the next one, or once the connection is back.
    pub(crate) fn chat_versions_unsaved(&mut self, linked: Vec<(String, String)>) {
        self.chat_versions.unsaved.splice(0..0, linked);
    }

    /// A first message was written again before the versions could be read:
    /// says why, and reads them.
    fn versions_unread(&mut self) {
        let chats = self.chats_project();
        let file = chats.map(|chats| ChatFile::new(FileKind::Versions, chats.workspace_root));
        let how = match file.and_then(|file| self.chat_files.shown(&file)?.err()) {
            // Reading it again would not do.
            Some(Unreadable::Later(why)) => why.clone(),
            Some(error) => format!(
                "Could not read the chat versions: {} They are being read again: send it once \
                 more.",
                error.reason()
            ),
            None => {
                self.notify(Kind::Warning, "Chat versions are still loading; try again");
                return;
            }
        };
        self.chat_versions.asked = false;
        let toast = Toast::new(Kind::Error, "Your message was not sent");
        self.toasts.add_once(toast.description(how));
    }
}

impl App {
    /// "‹ 2/3 ›" ending at `right`: the versions of a message, the arrows
    /// opening the one before or after. Returns its left edge.
    pub(crate) fn version_switcher(
        &mut self,
        ui: &mut Ui,
        right: f32,
        top: f32,
        message_id: &str,
        (versions, at): (&[String], usize),
        original: Option<&str>,
    ) -> f32 {
        let label = format!("{}/{}", at + 1, versions.len());
        let label_font = font(12.0, Weight::Medium);
        let label_width = widgets::text_width(ui, &label, label_font.clone()).ceil();
        let next = Rect::from_min_size(Pos2::new(right - 24.0, top), Vec2::splat(24.0));
        let text = Rect::from_min_size(
            Pos2::new(next.left() - label_width - 2.0, top),
            Vec2::new(label_width + 2.0, 24.0),
        );
        let previous = Rect::from_min_size(Pos2::new(text.left() - 24.0, top), Vec2::splat(24.0));
        widgets::text_in(ui, text, &label, label_font, theme::muted_foreground());
        let mut open = None;
        for (rect, icon, tip, target) in [
            (
                previous,
                "chevron-left",
                "Previous version",
                at.checked_sub(1),
            ),
            (next, "chevron-right", "Next version", Some(at + 1)),
        ] {
            let target = target.filter(|i| *i < versions.len());
            let color = if target.is_some() {
                theme::muted_foreground()
            } else {
                theme::alpha(theme::muted_foreground(), 0.4)
            };
            let clicked = widgets::icon_button(
                ui,
                rect,
                ("version", message_id, icon),
                icon,
                14.0,
                color,
                tip,
            )
            .clicked();
            if clicked && let Some(target) = target {
                open = Some(versions[target].clone());
            }
        }
        if let Some(version) = open {
            // What is on its way may come back to its editor.
            if self.chat_versions.leaving.is_none() {
                self.chat_versions.editing = None;
            }
            let thread = self.latest_in_branch(&version, original);
            self.select_thread(Some(thread));
        }
        previous.left()
    }

    /// A chat message being edited: its text in an editor, Cancel, and
    /// Send, which continues a new version with it.
    pub(crate) fn edit_user_row(&mut self, ui: &mut Ui, message: &Message, width: f32) {
        let Some((id, mut text)) = self.chat_versions.editing.clone() else {
            return;
        };
        let body = font(14.0, Weight::Regular);
        let inner = width - 32.0;
        let measured = widgets::galley(
            ui,
            if text.is_empty() { " " } else { &text },
            body.clone(),
            theme::foreground(),
            22.0,
            inner,
        )
        .size()
        .y;
        let text_height = measured.clamp(22.0, 320.0);
        let height = 14.0 + text_height + 14.0 + 32.0 + 12.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height + 16.0), Sense::hover());
        let frame = Rect::from_min_size(rect.min, Vec2::new(width, height));
        ui.painter()
            .rect_filled(frame, CornerRadius::same(18), theme::message_surface());

        let edit_id = ui.id().with(("edit-message", &message.id));
        // On its way, it stays as it was sent until the server took it.
        let leaves = self.version_leaves(&message.id);
        let leaving = self.chat_versions.leaving.as_ref().filter(|_| leaves);
        let waits = leaving.is_some_and(|leaving| self.message_waits(&leaving.message));
        let focused = !leaves && ui.memory(|m| m.has_focus(edit_id));
        let submit = focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
        let cancel = focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        let edit_rect = Rect::from_min_size(
            frame.min + Vec2::new(16.0, 14.0),
            Vec2::new(inner, text_height),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect));
        child.set_clip_rect(edit_rect.intersect(ui.clip_rect()));
        egui::ScrollArea::vertical()
            .id_salt(("edit-message-scroll", &message.id))
            .max_height(text_height)
            .auto_shrink([false, true])
            .show(&mut child, |ui| {
                let response = ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .id(edit_id)
                        .interactive(!leaves)
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .font(body)
                        .text_color(theme::foreground())
                        .desired_width(inner)
                        .desired_rows(1),
                );
                if std::mem::take(&mut self.chat_versions.focus_editor) {
                    response.request_focus();
                }
            });

        // `Button size="sm"`: Send (primary), then Cancel (outline) left of it.
        let button_font = font(14.0, Weight::Medium);
        let mut right = frame.right() - 12.0;
        let mut clicked = |ui: &mut Ui, label: &str, primary: bool, enabled: bool| {
            let label_width = widgets::text_width(ui, label, button_font.clone()).ceil();
            let button = Rect::from_min_size(
                Pos2::new(right - label_width - 24.0, frame.bottom() - 12.0 - 32.0),
                Vec2::new(label_width + 24.0, 32.0),
            );
            right = button.left() - 8.0;
            let sense = if enabled {
                Sense::click()
            } else {
                Sense::hover()
            };
            let response = ui.interact(button, ui.id().with(("edit-button", label)), sense);
            let (fill, text_color) = if primary {
                let fill = if response.hovered() {
                    theme::alpha(theme::primary(), 0.9)
                } else {
                    theme::primary()
                };
                (fill, theme::primary_foreground())
            } else {
                let fill = if response.hovered() {
                    theme::overlay(0.06)
                } else {
                    theme::control_surface()
                };
                (fill, theme::foreground())
            };
            let dimmed =
                |color: egui::Color32| color.gamma_multiply(if enabled { 1.0 } else { 0.5 });
            let (fill, text_color) = (dimmed(fill), dimmed(text_color));
            let stroke = if primary {
                Stroke::NONE
            } else {
                Stroke::new(1.0, theme::input())
            };
            ui.painter().rect(
                button,
                CornerRadius::same(8),
                fill,
                stroke,
                StrokeKind::Inside,
            );
            widgets::text_in(
                ui,
                Rect::from_min_max(button.min + Vec2::new(12.0, 0.0), button.max),
                label,
                button_font.clone(),
                text_color,
            );
            response.clicked()
        };
        let sending = match (leaves, waits) {
            (false, _) => "Send",
            (true, false) => "Sending…",
            (true, true) => "Waits for the server",
        };
        let send = clicked(ui, sending, true, !leaves) || submit;
        let taken_back = waits && clicked(ui, "Take back", false, true);
        let dismissed = !waits && clicked(ui, "Cancel", false, !leaves) || cancel;
        if taken_back {
            self.take_back_version();
        } else if send && !text.trim().is_empty() {
            self.branch_message(&id, &text);
        } else if dismissed {
            self.chat_versions.editing = None;
            self.chat_versions.waiting = None;
        } else {
            self.chat_versions.editing = Some((id, text));
        }
    }
}

fn parse_roots(file: &Value) -> HashMap<String, String> {
    file["roots"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(id, root)| Some((id.clone(), root.as_str()?.to_owned())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::VisibleItem;
    use crate::ui::chat_mode::fixture::{chat, chats, fork, side};

    fn row(kind: &str, message: &str, run: &str, source: &str) -> VisibleItem {
        let item: TurnItem = serde_json::from_value(json!({
            "id": format!("{kind}-{message}"), "threadId": source, "runId": run, "ordinal": 0,
            "status": "completed", "updatedAt": "2026-10-27T00:00:00Z", "type": kind,
            "messageId": message, "text": message,
        }))
        .unwrap();
        VisibleItem {
            visibility: "local".into(),
            source_thread_id: source.into(),
            source_item_id: item.id.clone(),
            item: Arc::new(item),
            ..Default::default()
        }
    }

    #[test]
    fn a_message_branches_after_the_run_before_it() {
        let detail = Detail {
            thread: json!({"id": "fork"}),
            visible: vec![
                row("user_message", "u1", "r1", "chat"),
                row("assistant_message", "a1", "r1", "chat"),
                row("user_message", "u2", "r2", "fork"),
                row("assistant_message", "a2", "r2", "fork"),
            ],
            ..Default::default()
        };
        assert_eq!(run_before(&detail, 0), None);
        assert_eq!(
            run_before(&detail, 2),
            Some(("chat".to_owned(), "r1".to_owned()))
        );
        assert_eq!(owner(&detail, 2), "fork");
        assert_eq!(user_message_index(&detail, "u2"), Some(2));
        assert_eq!(user_message_index(&detail, "a2"), None);
    }

    #[test]
    fn an_empty_reply_leaves_the_answer_before_it_to_regenerate() {
        let shown = |last: Value| {
            let mut rows = vec![
                json!({"id": "i1", "type": "user_message", "messageId": "u", "text": "Go on"}),
                json!({"id": "i2", "type": "assistant_message", "messageId": "a", "text": "Yes"}),
                json!({"id": "i3", "type": "assistant_message", "messageId": "b"}),
            ];
            for (key, value) in last.as_object().unwrap() {
                rows[2][key] = value.clone();
            }
            let rows = rows.into_iter().map(|mut item| {
                item["threadId"] = json!("a");
                item["runId"] = json!("r");
                json!({"visibility": "local", "sourceThreadId": "a", "sourceItemId": item["id"],
                    "item": item})
            });
            let rows: Vec<Value> = rows.collect();
            crate::ui::changed_files::tests::open_thread(json!({"visibleTurnItems": rows}))
        };
        let prompt = Some(("u".to_owned(), "Go on".to_owned()));
        for status in ["cancelled", "completed"] {
            let harness = shown(json!({"status": status, "text": ""}));
            let offered = harness.state().regenerable_prompt("a");
            assert_eq!(offered, prompt, "{status}");
        }
        let harness = shown(json!({"status": "completed", "text": "No"}));
        assert_eq!(harness.state().regenerable_prompt("a"), None);
        assert_eq!(harness.state().regenerable_prompt("b"), prompt);
    }

    /// The last thing said in each turn, an answer or a text sent with a tool.
    #[test]
    fn the_last_word_of_each_turn_is_offered_again() {
        let said = |rows: &[Value]| {
            let mut all = vec![
                json!({"id": "i1", "runId": "r1", "type": "user_message", "messageId": "u1",
                    "text": "First"}),
                json!({"id": "a1", "runId": "r1", "type": "assistant_message",
                    "messageId": "a1", "text": "Yes"}),
                json!({"id": "i3", "runId": "r2", "type": "user_message", "messageId": "u2",
                    "text": "Second"}),
            ];
            all.extend_from_slice(rows);
            let rows = all.into_iter().map(|mut item| {
                item["threadId"] = json!("a");
                json!({"visibility": "local", "sourceThreadId": "a", "sourceItemId": item["id"],
                    "item": item})
            });
            let rows: Vec<Value> = rows.collect();
            let harness =
                crate::ui::changed_files::tests::open_thread(json!({"visibleTurnItems": rows}));
            ["a1", "s", "b"].map(|id| {
                let prompt = harness.state().regenerable_prompt(id);
                prompt.map(|(id, _)| id)
            })
        };
        let sent = json!({"id": "s", "runId": "r2", "type": "dynamic_tool", "status": "completed",
            "toolName": "mcp__t3-code__send_to_user", "output": {"sentMessage": "Here"}});
        let reply = |status: &str, text: &str| {
            json!({"id": "b", "runId": "r2", "type": "assistant_message", "messageId": "b",
                "status": status, "text": text})
        };
        let [first, second] = ["u1", "u2"].map(|id| || Some(id.to_owned()));
        for status in ["completed", "cancelled"] {
            // The later turn has no answer: that of the turn before is asked with its own question.
            assert_eq!(said(&[reply(status, "")])[0], first(), "{status}");
            let offered = said(&[sent.clone(), reply(status, "")]);
            assert_eq!(offered[..2], [first(), second()], "{status}");
        }
        assert_eq!(said(std::slice::from_ref(&sent)), [first(), second(), None]);
        let then = said(&[sent, reply("completed", "Done")]);
        assert_eq!(then, [first(), None, second()]);
    }

    /// The chats the sidebar lists, in name order.
    fn listed(app: &App) -> Vec<String> {
        let chats = app.state.threads.iter().filter(|t| t.is_listed());
        let mut ids: Vec<String> = app
            .chat_conversations(chats.cloned().collect())
            .into_iter()
            .map(|(chat, _)| chat.id.clone())
            .collect();
        ids.sort();
        ids
    }

    fn family(app: &App, id: &str) -> Vec<String> {
        let mut family = app.chat_family(id);
        family.sort();
        family
    }

    #[test]
    fn a_fork_of_a_side_chat_is_a_conversation_of_its_own() {
        let agent = json!({"lineage": {"parentThreadId": "C", "relationshipToParent": "subagent",
            "rootThreadId": "C"}});
        let step = json!({"lineage": {"rootThreadId": "step", "workflowStep": true}});
        let threads = [
            chat("C", "chats", json!({})),
            chat("S", "chats", side("C", Some("c1"))),
            chat("agent", "chats", agent),
            chat("step", "chats", step),
            // Forked from one of them, at the same run or not.
            chat("F", "chats", fork("S", "s1")),
            chat("F2", "chats", fork("S", "s2")),
            chat("G", "chats", fork("agent", "a1")),
            chat("H", "chats", fork("step", "w1")),
            chat("H2", "chats", fork("step", "w1")),
            // The first message of the side chat, asked again.
            chat("first", "chats", json!({})),
            // A version of the chat, and one of the fork.
            chat("V", "chats", fork("C", "c1")),
            chat("W", "chats", fork("F", "f1")),
        ];
        let (mut harness, _actions, _events) = chats(&threads);
        let app = harness.state_mut();
        app.chat_versions.roots = Some(HashMap::from([("first".into(), "S".into())]));
        for id in ["C", "V"] {
            assert_eq!(family(app, id), ["C", "V"]);
        }
        for id in ["F", "W"] {
            assert_eq!(family(app, id), ["F", "W"]);
        }
        for alone in ["S", "agent", "step", "F2", "G", "H", "H2", "first"] {
            assert_eq!(family(app, alone), [alone]);
        }
        // Each conversation shows, whichever chat is open.
        for open in ["C", "S", "F2"] {
            app.select_thread(Some(open.into()));
            let listed = listed(app);
            let shows = |ids: &[&str]| ids.iter().any(|id| listed.iter().any(|l| l == id));
            assert!(shows(&["C", "V"]) && shows(&["F", "W"]), "{listed:?}");
            for alone in ["F2", "G", "H", "H2", "first"] {
                assert!(shows(&[alone]), "{alone} is not in {listed:?}");
            }
            assert_eq!(listed.len(), 7);
        }
        // Going back to the chat opens one of its versions, not the fork.
        assert!(["C", "V"].contains(&app.latest_in_branch("C", None).as_str()));
    }

    #[test]
    fn a_fork_from_the_end_of_a_chat_hides_neither() {
        let (mut harness, _actions, _events) = chats(&[
            chat("C", "chats", json!({"latestRunId": "c1"})),
            // Its first message was edited: a fork of the chat, at its end.
            chat("S", "chats", side("C", Some("c1"))),
            chat("F", "chats", fork("C", "c1")),
        ]);
        let app = harness.state_mut();
        // The switcher does not offer the chat, which stops there.
        let point = BranchPoint::After {
            thread: "C".into(),
            run: "c1".into(),
        };
        assert_eq!(app.versions_at(&point, "F"), ["F"]);
        assert_eq!(listed(app), ["C", "F"]);
        assert_eq!(family(app, "F"), ["F"]);
        assert_eq!(family(app, "C"), ["C"]);
    }

    #[test]
    fn reads_first_message_versions() {
        let roots = parse_roots(&json!({"version": 1, "roots": {"b": "a", "c": 3}}));
        assert_eq!(roots.len(), 1);
        assert_eq!(roots["b"], "a");
    }
}
