//! Side chats (`useSideChat.ts`, `useRightPanelSurfaceClose.ts`): a question asked beside a thread,
//! without adding to it. A side chat is a fork of the thread's last stable point, shown in a tab of
//! its panel with a composer of its own (`thread_pane.rs`). `/side` and `/btw` in the composer start
//! one, and so do the panel's list of surfaces and the words selected in an answer.
//!
//! A start goes one step after the other, each on the server's answer: the fork, its thread in the
//! list, its first message when one was typed, and only then its tab. What stops it gives the words
//! back to the composer they were typed in, and takes away the fork if nobody used it.
//!
//! An answer that does not come is asked for again, with the same command: the server does once what
//! has the same id. A start that the client leaves unfinished, as it quits or goes to another server,
//! is saved with the drafts (`Interrupted`): the words are found again once, in the composer or in
//! the side chat.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::{Value, json};

use crate::app::{App, PanelTab, not_done};
use crate::model::{ModelSelection, Thread, command};
use crate::protocol::NO_RECEIPT;
use crate::requests::Question;
use crate::ui::composer::{TurnSend, message_dispatch, prompt_length_message, title_seed};
use crate::ui::drafts::{ComposerDraft, read_draft, stored_entry};
use crate::ui::thread_menu::Confirm;
use crate::ui::toasts::{Action as ToastAction, Kind, Toast};

/// How long the list has to show a fork that was made (`waitForThreadShell`).
const LISTED_WITHIN: Duration = Duration::from_secs(5);
/// A `Confirm` that deletes a side chat, once answered.
pub(crate) const DELETE_COMMAND: &str = "side-chat.delete";
const NOT_STARTED: &str = "Side chat not started";

#[derive(Default)]
pub(crate) struct SideChats {
    /// One starts at a time.
    starting: Option<Start>,
    /// The user typed or pressed something since: the keyboard stays where it is.
    went_on: bool,
    /// The deletions on their way, by command.
    deleting: HashMap<String, Deletion>,
}

#[derive(Clone)]
struct Fork {
    chat: String,
    command: String,
}

impl Fork {
    fn new() -> Self {
        let id = || uuid::Uuid::new_v4().to_string();
        Fork {
            chat: id(),
            command: id(),
        }
    }
}

/// A start that the client left unfinished, by the scope of its parent (`App::draft_scope`).
pub(crate) struct Interrupted {
    /// It may have been made: the next start asks for the same one.
    fork: Fork,
    /// What its first message held, when that one was leaving: the list tells whether it arrived.
    /// One that was not is in the parent's draft.
    sent: Option<ComposerDraft>,
}

impl Interrupted {
    pub(crate) fn entry(&self, encoded: &mut HashMap<String, String>) -> Value {
        let sent = self.sent.as_ref();
        json!({
            "chat": self.fork.chat,
            "command": self.fork.command,
            "sent": sent.map(|words| stored_entry(words, encoded)),
        })
    }

    pub(crate) fn read(entry: &Value) -> Option<Self> {
        let text = |key: &str| entry[key].as_str().map(str::to_owned);
        Some(Interrupted {
            fork: Fork {
                chat: text("chat")?,
                command: text("command")?,
            },
            sent: entry["sent"]
                .is_object()
                .then(|| read_draft(&entry["sent"])),
        })
    }
}

struct Start {
    parent: String,
    /// The parent's project: it can go while the side chat starts, and leave the words behind.
    project: String,
    fork: Fork,
    /// The fork was asked for once before, and may have been made then.
    again: bool,
    /// The connection dropped with the answer to this step.
    lost: bool,
    /// The server let an answer wait too long, and it was said.
    slow: bool,
    /// It waits, or waited, for the connection, and it was said.
    offline: bool,
    step: Step,
    /// What the parent's composer had chosen.
    model: ModelSelection,
    runtime: String,
    opening: Opening,
}

impl Start {
    /// Its first message's `TurnSend::send_key`.
    fn send_key(&self) -> Option<String> {
        match &self.opening {
            Opening::Message(send) => Some(send.send_key()),
            _ => None,
        }
    }
}

enum Step {
    /// The server owes the fork.
    Fork,
    /// It is made: the list has until then to show it.
    Listed(Instant),
    /// Its first message is leaving.
    Sent,
}

/// What a side chat starts with.
pub(crate) enum Opening {
    Nothing,
    /// Text in its composer, for the user to go on from.
    Draft(String),
    /// Its first message, held for the parent's composer until the server has it, and as far as it
    /// went: its images may be there already.
    Message(Box<TurnSend>),
}

enum Deletion {
    /// Of one that nobody used: the server decides, and nothing is said.
    Unused,
    /// The user's own, of this side chat.
    Asked(String),
}

/// `sideChatHasStarted`: it has a conversation of its own.
fn has_started(chat: &Thread) -> bool {
    chat.latest_run.is_some() || chat.latest_user_message_at.is_some()
}

/// `parseSideChatCommand`: what `/side` or `/btw` asks, empty when it is alone.
pub(crate) fn side_prompt(text: &str) -> Option<&str> {
    let text = text.trim();
    let rest = ["/side", "/btw"].into_iter().find_map(|name| {
        let typed = text.get(..name.len())?;
        typed
            .eq_ignore_ascii_case(name)
            .then(|| &text[name.len()..])
    })?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

/// `thread.fork`: `target` starts from what `source` was at `point`.
pub(crate) fn fork_command(source: &str, target: &str, point: Value, title: &str) -> Value {
    json!({
        "type": "thread.fork",
        "commandId": uuid::Uuid::new_v4().to_string(),
        "createdBy": "user",
        "creationSource": "web",
        "sourceThreadId": source,
        "targetThreadId": target,
        "sourcePoint": point,
        "title": title,
    })
}

impl SideChats {
    /// The composer that a command about `thread` was written in: a side chat being started is not
    /// on screen yet, its parent's composer is where its first message comes from.
    pub(crate) fn written_from<'a>(&'a self, thread: &'a str) -> &'a str {
        let starting = self.starting.as_ref();
        starting
            .filter(|start| start.fork.chat == thread)
            .map_or(thread, |start| &start.parent)
    }

    /// The first message of the side chat being started, by its `TurnSend::send_key`.
    pub(crate) fn first_message_key(&self) -> Option<String> {
        self.starting.as_ref()?.send_key()
    }

    /// `send` goes on: should its answer be lost, it is asked again from there.
    pub(crate) fn follow_first_message(&mut self, send: &TurnSend) {
        if let Some(start) = &mut self.starting
            && let Opening::Message(kept) = &mut start.opening
            && kept.send_key() == send.send_key()
        {
            **kept = send.clone();
        }
    }

    /// Changes with what a start leaves behind if the client quits: the drafts are saved then.
    pub(crate) fn stage(&self) -> Option<(&str, bool)> {
        let start = self.starting.as_ref()?;
        Some((&start.fork.chat, matches!(start.step, Step::Sent)))
    }

    pub(crate) fn being_deleted(&self, chat: &str) -> bool {
        let mut deletions = self.deleting.values();
        deletions.any(|deletion| matches!(deletion, Deletion::Asked(id) if id == chat))
    }

    /// The list's time to show the fork is over, without waiting for it.
    #[cfg(test)]
    pub(crate) fn expire_for_tests(&mut self) {
        if let Some(start) = &mut self.starting
            && matches!(start.step, Step::Listed(_))
        {
            start.step = Step::Listed(Instant::now());
        }
    }
}

impl App {
    /// Whether the thread being drawn is one that has side chats: what starts them is shown.
    pub(crate) fn side_chat_offered(&self) -> bool {
        let thread = self.current_thread();
        !self.in_panel()
            && self.capability("sideChats")
            && thread.is_some_and(|thread| !thread.is_side_chat() && !is_delegated(&thread))
    }

    /// Why no side chat of the thread being drawn can start now (`sideChatDisabledReason`).
    pub(crate) fn side_chat_blocked(&self) -> Option<&'static str> {
        let thread = self.current_thread();
        let thread = thread.as_deref();
        Some(if thread.is_some_and(Thread::is_side_chat) {
            "Side chats cannot start side chats."
        } else if thread.is_some_and(is_delegated) {
            "Subagent threads cannot start side chats."
        } else if self.state.config.is_null() {
            "Side chats are not ready yet. Try again in a moment."
        } else if !self.capability("sideChats") {
            "Update this environment's server to use side chats."
        } else if self.in_panel() {
            "Open this thread in the main view to start a side chat."
        } else if self.selected.is_none() {
            "Side chats start after the first message."
        } else if thread.is_none() {
            "Side chats are not ready yet. Try again in a moment."
        } else if self.worktree_send_block().is_some() {
            "Available once the thread's worktree is set up."
        } else {
            return self.move_send_block();
        })
    }

    fn side_chat_not_started(&mut self, reason: &str) {
        let toast = Toast::new(Kind::Warning, NOT_STARTED).description(reason);
        self.toasts.add(toast);
    }

    /// Whether a side chat can start now, and says why when none can.
    fn may_start_aside(&mut self) -> bool {
        let blocked = self.side_chat_blocked();
        let blocked = blocked.or_else(|| {
            let starting = self.side_chats.starting.is_some();
            starting.then_some("Another side chat is starting.")
        });
        if let Some(reason) = blocked {
            self.side_chat_not_started(reason);
        }
        blocked.is_none()
    }

    /// Starts a side chat of the thread being drawn. False, and why is said, when none can start;
    /// what stops it later is said then.
    pub(crate) fn start_side_chat(&mut self, opening: Opening) -> bool {
        if !self.may_start_aside() {
            return false;
        }
        let Some(thread) = self.current_thread() else {
            return false;
        };
        let parent = thread.id.clone();
        let scope = self.draft_scope(&parent);
        // One whose words are not found yet stays, for the list to tell (`settle_interrupted`).
        let before = self.drafts.interrupted.get(&scope);
        let before = before.filter(|before| before.sent.is_none());
        let before = before.map(|before| before.fork.clone());
        if before.is_some() {
            self.drafts.interrupted.remove(&scope);
        }
        self.side_chats.went_on = false;
        let start = Start {
            again: before.is_some(),
            lost: false,
            slow: false,
            offline: false,
            fork: before.unwrap_or_else(Fork::new),
            parent,
            project: thread.project_id.clone(),
            step: Step::Fork,
            model: self.composer_model_selection(false),
            runtime: self.composer_runtime_mode(false),
            opening,
        };
        self.ask_for_fork(start);
        true
    }

    /// "Ask in side chat": the quote goes in the side chat's own composer, unsent, and nothing
    /// changes in this one.
    pub(crate) fn ask_in_side_chat(&mut self, quote: &str) -> bool {
        self.start_side_chat(Opening::Draft(format!("{quote} ")))
    }

    fn ask_for_fork(&mut self, mut start: Start) {
        let chat = &start.fork.chat;
        if let Opening::Message(send) = &mut start.opening {
            send.thread_id = chat.clone();
            send.message["threadId"] = json!(chat);
        }
        let latest = json!({"type": "latest_stable"});
        // The server keeps it as the thread's title.
        let mut fork = fork_command(&start.parent, chat, latest, "Side chat");
        fork["commandId"] = json!(start.fork.command);
        fork["sideChat"] = json!(true);
        let parent = start.parent.clone();
        self.side_chats.starting = Some(start);
        self.on_behalf_of(Some(parent), |app| app.dispatch(fork));
    }

    /// `/side` or `/btw` in the composer: a side chat starts, with what follows as its first
    /// message. Whether the text was one: when no side chat can start, it stays there.
    pub(crate) fn send_aside(&mut self) -> bool {
        let Some(prompt) = side_prompt(&self.composer).map(str::to_owned) else {
            return false;
        };
        if !self.may_start_aside() {
            return true;
        }
        let attached = !self.composer_images.is_empty() || !self.composer_files.is_empty();
        if prompt.is_empty() && !attached {
            self.composer.clear();
            self.start_side_chat(Opening::Nothing);
        } else if let Some(send) = self.first_message(&prompt, false) {
            let held = self.take_composer();
            self.send_first_message(send, held);
        }
        true
    }

    /// The same in the answer to `question`, which stays open: only the words go. Where no side
    /// chat can start, `/side` is an answer like any other.
    pub(crate) fn answer_aside(&mut self, question: &Question) -> bool {
        let answer = self.question_draft(question).custom;
        let Some(prompt) = side_prompt(&answer).filter(|_| self.side_chat_blocked().is_none())
        else {
            return false;
        };
        // From here on it is no answer: what cannot leave stays in the field.
        if !self.may_start_aside() {
            return true;
        }
        if prompt.is_empty() {
            self.type_question(question, String::new());
            self.start_side_chat(Opening::Nothing);
        } else if let Some(send) = self.first_message(prompt, true) {
            let held = ComposerDraft {
                text: answer.trim().to_owned(),
                ..ComposerDraft::default()
            };
            self.type_question(question, String::new());
            self.send_first_message(send, held);
        }
        true
    }

    fn send_first_message(&mut self, send: TurnSend, held: ComposerDraft) {
        self.typing_guard.idle();
        let composer = self.composer_key(false);
        self.hold_sent(send.send_key(), composer, held);
        self.start_side_chat(Opening::Message(Box::new(send)));
    }

    /// The first message of a side chat, whose thread is not known yet: `prompt`, with what the
    /// composer holds besides unless it is the answer to a question. None when it cannot go, which
    /// is said.
    fn first_message(&mut self, prompt: &str, answer: bool) -> Option<TurnSend> {
        if let Some(error) = prompt_length_message(prompt) {
            self.prompt_length_error = Some(error);
            return None;
        }
        let files = if answer {
            Vec::new()
        } else {
            match self.file_attachments() {
                Ok(files) => files,
                Err(reason) => {
                    self.notify(Kind::Warning, reason);
                    return None;
                }
            }
        };
        let (images, attached, contexts): (&[_], &[_], &[_]) = if answer {
            (&[], &[], &[])
        } else {
            (
                &self.composer_images,
                &self.composer_files,
                &self.composer_contexts,
            )
        };
        let title = title_seed(prompt, images, attached);
        let model = self.composer_model_json(false);
        let mut message = message_dispatch("", prompt, &model, "auto");
        message["titleSeed"] = json!(title);
        let inline = self.inline_message_context();
        crate::ui::composer_context::apply(&mut message, prompt, contexts, inline);
        let mut send = TurnSend {
            thread_id: String::new(),
            before: Vec::new(),
            message,
            launch: false,
            uploads: crate::ui::attachments::upload_payload(images),
            redirect: None,
        };
        send.set_attachments(json!(files));
        Some(send)
    }

    /// The receipt, or with `refusal` the refusal, of the command `id`: a side chat's fork, its
    /// first message or its deletion. Whether nothing is left to do about it.
    pub(crate) fn side_chat_settled(&mut self, id: &str, refusal: Option<&str>) -> bool {
        if let Some(deletion) = self.side_chats.deleting.remove(id) {
            if let Deletion::Asked(chat) = deletion {
                self.deletion_settled(id, refusal);
                self.side_chat_deleted(&chat, refusal);
            }
            return true;
        }
        let Some(start) = &mut self.side_chats.starting else {
            return false;
        };
        let its_own = match start.step {
            Step::Fork => start.fork.command == id,
            Step::Listed(_) => false,
            Step::Sent => start.send_key() == Some(format!("command:{id}")),
        };
        if !its_own {
            return false;
        }
        if refusal == Some(NO_RECEIPT) {
            self.side_chat_unanswered();
            return true;
        }
        match (&start.step, refusal) {
            (Step::Sent, None) => {
                if let Some(start) = self.side_chats.starting.take() {
                    let follows = !self.side_chats.went_on;
                    self.show_side_chat(&start.parent, &start.fork.chat, follows);
                }
                // The message is a message like any other for the rest.
                return false;
            }
            (Step::Sent, Some(_)) => {
                let (parent, project) = (start.parent.clone(), start.project.clone());
                self.keep_a_home(&parent, project);
                return false;
            }
            (_, None) => {
                start.step = Step::Listed(Instant::now() + LISTED_WITHIN);
                self.poll_side_chat();
            }
            (_, Some(error)) => {
                if let Some(start) = self.side_chats.starting.take() {
                    self.side_chat_failed(start, not_done("Could not start a side chat", error));
                }
            }
        }
        true
    }

    /// The connection holds, and no answer came in its time: the server is asked again, which does
    /// not do twice what has the same id. It is said once.
    fn side_chat_unanswered(&mut self) {
        let start = self.side_chats.starting.as_mut();
        if start.is_some_and(|start| !std::mem::replace(&mut start.slow, true)) {
            let toast = Toast::new(Kind::Info, "The side chat is still starting");
            let why = "The server has not confirmed it yet, and is asked again until it does.";
            self.toasts.add(toast.description(why));
        }
        self.ask_side_chat_again();
    }

    /// Asks for the answer that did not come: the same commands leave again.
    fn ask_side_chat_again(&mut self) {
        let Some(mut start) = self.side_chats.starting.take() else {
            return;
        };
        start.lost = false;
        if matches!(start.step, Step::Sent) {
            self.side_chats.starting = Some(start);
            self.send_first_of_side_chat();
        } else {
            start.again = true;
            start.step = Step::Fork;
            self.ask_for_fork(start);
        }
    }

    fn send_first_of_side_chat(&mut self) {
        let Some(start) = &self.side_chats.starting else {
            return;
        };
        let Opening::Message(send) = &start.opening else {
            return;
        };
        let (parent, send) = (start.parent.clone(), send.clone());
        let key = send.send_key();
        self.on_behalf_of(Some(parent), |app| {
            if !app.start_turn(*send) {
                app.give_back(&key);
            }
        });
    }

    /// The words typed in `parent` come back: a thread that left the list meanwhile, unseen, has a
    /// new draft of its `project` take them.
    fn keep_a_home(&mut self, parent: &str, project: String) {
        if self.rehoused(parent).is_none() {
            self.rehouse_messages_of(parent, project);
        }
    }

    /// Says why `start` stopped, its words back where they were typed.
    fn side_chat_failed(&mut self, start: Start, why: String) {
        let given_back = start.send_key().is_some_and(|key| {
            self.keep_a_home(&start.parent, start.project);
            self.give_back(&key)
        });
        self.on_behalf_of(Some(start.parent), |app| app.refused(why, given_back));
    }

    /// Before each frame's events: whether the user went on with something else than the side chat
    /// that is starting.
    pub(crate) fn watch_side_chat_start(&mut self, ctx: &egui::Context) {
        if self.side_chats.starting.is_none() || ctx.current_pass_index() > 0 {
            return;
        }
        let acts = |event: &egui::Event| match event {
            egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Ime(_) => true,
            egui::Event::Key {
                pressed, repeat, ..
            } => *pressed && !repeat,
            egui::Event::PointerButton { pressed, .. } => *pressed,
            egui::Event::AccessKitActionRequest(_) => true,
            _ => false,
        };
        self.side_chats.went_on |= ctx.input(|i| i.events.iter().any(acts));
    }

    /// Goes on with the side chat being started, once the list has it or the connection is back.
    /// Called when the events of a frame are in.
    pub(crate) fn poll_side_chat(&mut self) {
        self.settle_interrupted();
        let Some(start) = &self.side_chats.starting else {
            return;
        };
        if start.lost {
            if self.connected() {
                self.ask_side_chat_again();
            }
            return;
        }
        let Step::Listed(until) = start.step else {
            return;
        };
        let listed = self.listed_thread(&start.fork.chat).cloned();
        let left = until.saturating_duration_since(Instant::now());
        if listed.is_none() && !left.is_zero() {
            if let Some(ctx) = &self.egui_ctx {
                ctx.request_repaint_after(left);
            }
            return;
        }
        let Some(mut start) = self.side_chats.starting.take() else {
            return;
        };
        match listed {
            Some(chat) if !(start.again && has_started(&chat)) => {
                self.side_chat_listed(start, &chat);
            }
            // The one asked for again was deleted since, or has a conversation of its own.
            listed if start.again => {
                if listed.is_none() {
                    self.delete_if_unused(&start.fork.chat);
                }
                start.fork = Fork::new();
                start.again = false;
                start.step = Step::Fork;
                self.ask_for_fork(start);
            }
            _ => {
                self.delete_if_unused(&start.fork.chat);
                let why = "The side chat was created, but it did not reach this client.";
                self.side_chat_failed(start, why.into());
            }
        }
    }

    fn side_chat_listed(&mut self, mut start: Start, chat: &Thread) {
        match std::mem::replace(&mut start.opening, Opening::Nothing) {
            // It goes before the tab opens: closed at once, a tab without a message would take its
            // side chat away.
            Opening::Message(mut send) => {
                send.before = self.mode_commands(chat, &start.runtime, "default");
                start.opening = Opening::Message(send);
                start.step = Step::Sent;
                self.side_chats.starting = Some(start);
                // Written now: stopped after it left, the client would find the words in the
                // composer too.
                self.save_drafts();
                self.send_first_of_side_chat();
            }
            opening => {
                if chat.model_selection != start.model {
                    self.composer_selection
                        .insert(chat.id.clone(), start.model.clone());
                }
                if chat.runtime_mode != start.runtime {
                    self.composer_runtime
                        .insert(chat.id.clone(), start.runtime.clone());
                }
                if let Opening::Draft(text) = opening {
                    let draft = ComposerDraft {
                        text,
                        ..ComposerDraft::default()
                    };
                    self.return_to_composer(&chat.id, draft);
                }
                let follows = !self.side_chats.went_on;
                self.show_side_chat(&start.parent, &chat.id, follows);
            }
        }
    }

    /// Opens the tab of a side chat that started, on its parent whichever thread is open by now. Only
    /// when it is that one, and the user did nothing else since, does the keyboard follow (`follows`).
    fn show_side_chat(&mut self, parent: &str, chat: &str, follows: bool) {
        let main = self.main_thread_id().is_some_and(|main| main == parent);
        if !main && self.listed_thread(parent).is_none() {
            self.delete_if_unused(chat);
            return;
        }
        // Not over what the user went on with, whose keyboard it would take.
        let waits = main && !follows && self.panel_in_the_way();
        let panel = self.panels.entry(parent.to_owned()).or_default();
        let tab = PanelTab::Thread { id: chat.into() };
        if waits {
            if !panel.tabs.contains(&tab) {
                panel.tabs.push(tab);
            }
            let mut toast = Toast::new(Kind::Success, "Side chat ready");
            toast.action = Some(("Open".into(), ToastAction::OpenThread(chat.into())));
            self.toasts.add(toast);
            return;
        }
        panel.show(tab.clone(), |shown| *shown == tab);
        panel.open = true;
        if main && follows {
            self.write_in_panel(chat);
        }
    }

    /// What a start leaves behind should the client stop, or go to another server, now: under its
    /// parent's scope, and the words that are for the parent's draft.
    pub(crate) fn unfinished_side_chat(
        &self,
    ) -> Option<(&str, Interrupted, Option<ComposerDraft>)> {
        let start = self.side_chats.starting.as_ref()?;
        let held = start.send_key();
        let held = held.and_then(|key| self.drafts.held(&key));
        let held = held.map(|held| (**held).clone());
        let (sent, unsent) = match start.step {
            Step::Sent => (held, None),
            _ => (None, held),
        };
        let fork = start.fork.clone();
        Some((&start.parent, Interrupted { fork, sent }, unsent))
    }

    /// The starts left unfinished whose first message was leaving, by an earlier run or for another
    /// server: the list tells whether it arrived. Its words are in the side chat then, whose tab
    /// opens, else back in the composer.
    fn settle_interrupted(&mut self) {
        let leaving = |interrupted: &&Interrupted| interrupted.sent.is_some();
        if !self.drafts.interrupted.values().any(|it| leaving(&it))
            || !self.connected()
            || !self.state.has_list()
        {
            return;
        }
        let server = self.draft_scope("");
        let here = self.drafts.interrupted.iter();
        let here = here.filter(|(_, interrupted)| leaving(interrupted));
        let here = here.filter_map(|(scope, _)| scope.strip_prefix(&server));
        let parents: Vec<String> = here.map(str::to_owned).collect();
        for parent in parents {
            let scope = self.draft_scope(&parent);
            let Some(mut interrupted) = self.drafts.interrupted.remove(&scope) else {
                continue;
            };
            let words = interrupted.sent.take().unwrap_or_default();
            let chat = interrupted.fork.chat.clone();
            if self.listed_thread(&chat).is_some_and(|it| has_started(it)) {
                self.show_side_chat(&parent, &chat, false);
            } else {
                self.drafts.interrupted.insert(scope, interrupted);
                self.return_to_composer(&parent, words);
            }
            self.attachment_changed();
        }
    }

    /// The message `send_key` came back to its composer: as the first one of a side chat, there is
    /// nothing to show.
    pub(crate) fn side_chat_unsent(&mut self, send_key: &str) {
        let starting = &mut self.side_chats.starting;
        let unsent = |start: &mut Start| {
            matches!(start.step, Step::Sent) && start.send_key().as_deref() == Some(send_key)
        };
        if let Some(start) = starting.take_if(unsent) {
            self.delete_if_unused(&start.fork.chat);
        }
    }

    /// The connection dropped, and the answers to come with it: the start goes on once it is back.
    pub(crate) fn side_chats_lost(&mut self) {
        self.side_chats.deleting.clear();
        // Its message is the link's to send again.
        let first = self.side_chats.first_message_key();
        let goes_on = first.is_some_and(|key| self.message_goes_on(&key));
        let Some(start) = &mut self.side_chats.starting else {
            return;
        };
        start.lost = !(goes_on && matches!(start.step, Step::Sent));
        // Nothing else shows that it waits: the composer is empty, and there is no tab yet.
        if !std::mem::replace(&mut start.offline, true) {
            let toast = Toast::new(Kind::Info, "The side chat waits for the connection");
            let why = "It goes on once the connection is back. Nothing you typed is lost.";
            self.toasts.add(toast.description(why));
        }
    }

    /// Another server, while `draft_scope` is still the last one's: what was typed for a side chat
    /// there waits there.
    pub(crate) fn forget_side_chats(&mut self) {
        if let Some((parent, interrupted, unsent)) = self.unfinished_side_chat() {
            let parent = parent.to_owned();
            self.leave_side_chat(&parent, interrupted, unsent);
        }
        if let Some(key) = self.side_chats.first_message_key() {
            self.sent_done(&key);
        }
        self.side_chats = SideChats::default();
    }

    /// `thread.delete` with `onlyIfUnused`: the server alone knows whether another client wrote in
    /// it, so it decides, and an empty side chat that stays is no harm: nothing is said. So for a
    /// chat's version (`chat_versions`).
    pub(crate) fn delete_if_unused(&mut self, chat: &str) {
        // An older server would not read the condition, and delete it in any case.
        if !self.capability("sideChats") {
            return;
        }
        let mut delete = command("thread.delete", chat);
        delete["onlyIfUnused"] = json!(true);
        self.dispatch_deletion(delete, Deletion::Unused);
    }

    fn dispatch_deletion(&mut self, delete: Value, deletion: Deletion) {
        let id = delete["commandId"].as_str().unwrap_or_default().to_owned();
        self.side_chats.deleting.insert(id, deletion);
        self.dispatch(delete);
    }

    /// The tab of the thread `id` was closed (`useRightPanelSurfaceClose`): a side chat that was
    /// never used goes with it. One that holds words, written or spoken, or whose message is on its
    /// way, stays: Pluto loses nothing, where T3 looks at the messages alone.
    pub(crate) fn side_chat_closed(&mut self, id: &str) {
        let chat = self.listed_thread(id);
        if !chat.is_some_and(|chat| chat.is_side_chat() && !has_started(chat)) {
            return;
        }
        // Opened by hand before its first message, which is held for its parent, was taken.
        let starting = self.side_chats.starting.as_ref();
        if starting.is_some_and(|start| start.fork.chat == id) {
            return;
        }
        if self.message_on_its_way(id) || self.wrote_in(id) || self.voice.holds_words_for(id) {
            return;
        }
        self.forget_draft(id);
        self.delete_if_unused(id);
    }

    /// The side chat's own Delete: asks first, unless that was turned off.
    pub(crate) fn ask_delete_side_chat(&mut self, chat: &Thread) {
        let ask = json!({"type": DELETE_COMMAND, "threadId": chat.id});
        if self.client_settings["confirmThreadDelete"] == false {
            self.delete_side_chat(&ask, false);
            return;
        }
        self.confirm = Some(Confirm {
            title: format!("Delete side chat \"{}\"?", chat.title),
            message: "This permanently clears its conversation history.".into(),
            confirm_label: "Delete",
            command: ask,
            more: Vec::new(),
        });
    }

    /// Does what `ask_delete_side_chat` asked, which the user `confirmed` or wants done without a
    /// question.
    pub(crate) fn delete_side_chat(&mut self, asked: &Value, confirmed: bool) {
        let chat = asked["threadId"].as_str().unwrap_or_default().to_owned();
        let delete = command("thread.delete", &chat);
        if confirmed {
            self.deletion_confirmed(&delete);
        }
        self.dispatch_deletion(delete, Deletion::Asked(chat));
    }

    fn side_chat_deleted(&mut self, chat: &str, refusal: Option<&str>) {
        if let Some(error) = refusal {
            let toast = Toast::new(Kind::Error, "Could not delete the side chat");
            self.toasts.add(toast.description(error));
            return;
        }
        let of_it = |tab: &PanelTab| matches!(tab, PanelTab::Thread { id } if id == chat);
        for panel in self.panels.values_mut() {
            if let Some(index) = panel.tabs.iter().position(of_it) {
                panel.close(index);
                panel.open &= !panel.tabs.is_empty();
            }
        }
        self.closed_views.retain(|(_, tab, _)| !of_it(tab));
    }

    /// `Add to chat`: the parent's next message takes the side chat along, as a thread dropped on
    /// its composer does.
    pub(crate) fn add_to_parent(&mut self, chat: &Thread) {
        let Some(parent) = chat.lineage.parent_thread_id.clone() else {
            return;
        };
        let added = self.in_composer(&parent, |app| app.add_thread_context(chat));
        if added.is_none() {
            self.add_thread_to_draft(&parent, chat);
        }
        let covered = added.is_some() && self.main_composer_covered();
        if added.is_none() || covered {
            let text = "Added to the main thread's next message";
            self.toasts.add(Toast::new(Kind::Success, text));
        }
    }
}

/// `isSubagentThread`: launched by another thread's agent.
fn is_delegated(thread: &Thread) -> bool {
    thread.is_subagent() || thread.delegated_from.as_ref().is_some_and(|v| !v.is_null())
}

#[cfg(test)]
mod tests {
    use super::side_prompt;

    /// `parseSideChatCommand`: the two words alone or before a space, in any case.
    #[test]
    fn what_is_asked_aside() {
        for (typed, asked) in [
            ("/side", Some("")),
            ("  /btw  ", Some("")),
            ("/side why?", Some("why?")),
            ("/BTW\n why\nnot? ", Some("why\nnot?")),
            ("/Side\u{a0}why?", Some("why?")),
            ("/side /side", Some("/side")),
            ("/sidebar", None),
            ("/side-chat", None),
            ("/bt", None),
            ("look /side", None),
            ("/s\u{ef}de", None),
            ("/bt\u{17b}", None),
            ("", None),
        ] {
            assert_eq!(side_prompt(typed), asked, "{typed:?}");
        }
    }
}
