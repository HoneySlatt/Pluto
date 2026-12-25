//! `/clear` (`freshSessionArms.ts`, `ComposerFreshSession.tsx`): the next message of a thread
//! starts a fresh session of its agent, which sees none of the earlier ones. They stay in the
//! thread. A notice says so until that message leaves, and takes it back.
//!
//! An arm belongs to one thread of one server and goes with one message. Until the server has that
//! message the arm is kept: refused, or lost with the connection, the message comes back and the
//! next one is fresh again. A message lost with the connection may have arrived all the same: its
//! thread tells once it is back, so that no second session is started for it. Arms are kept for the
//! run only, as upstream's are.

use std::collections::HashMap;

use serde_json::json;

use super::TurnSend;
use crate::app::App;
use crate::ui::composer_notices::{Notice, Priority, Variant};

/// The threads whose next message starts a fresh session, by `App::draft_scope`.
#[derive(Default)]
pub(crate) struct FreshSessions(HashMap<String, Arm>);

#[derive(Default)]
struct Arm {
    left_with: Option<Message>,
}

/// The message that left with an arm.
struct Message {
    id: String,
    /// `TurnSend::send_key`.
    send_key: String,
}

/// The notice's id (`freshSessionBannerItem`).
pub(crate) const NOTICE: &str = "fresh-session";

impl App {
    /// `freshSessionAvailable`: the thread being drawn has messages to leave behind, on a server
    /// that knows the word. An older one would ignore it and go on with the same session.
    fn has_session_to_leave(&self) -> bool {
        self.capability("freshContext")
            && self.current_detail().is_some_and(|detail| {
                let mut rows = detail.visible.iter();
                rows.any(|row| matches!(&*row.item.kind, "user_message" | "assistant_message"))
            })
    }

    /// `freshSessionCommandAvailable`.
    pub(crate) fn fresh_session_offered(&self) -> bool {
        self.has_session_to_leave() && self.takes_thread_commands()
    }

    /// The next message of the thread being drawn starts a fresh session.
    pub(crate) fn arm_fresh_session(&mut self) {
        if let Some(thread) = &self.selected {
            let scope = self.draft_scope(thread);
            self.command_menu.fresh.0.insert(scope, Arm::default());
        }
    }

    /// Whether the next message of the thread being drawn starts a fresh session: a message that
    /// is on its way with the arm has taken it, unless it comes back.
    pub(crate) fn fresh_session_armed(&self) -> bool {
        let Some(thread) = &self.selected else {
            return false;
        };
        let arm = self.command_menu.fresh.0.get(&self.draft_scope(thread));
        arm.is_some_and(|arm| {
            let message = arm.left_with.as_ref();
            message.is_none_or(|message| self.drafts.held(&message.send_key).is_none())
        }) && self.has_session_to_leave()
    }

    /// "Keep the current session".
    pub(crate) fn keep_session(&mut self) {
        if let Some(thread) = &self.selected {
            let scope = self.draft_scope(thread);
            self.command_menu.fresh.0.remove(&scope);
        }
    }

    /// `send` leaves with the arm of the thread being drawn.
    pub(super) fn send_fresh(&mut self, send: &mut TurnSend) {
        send.message["freshContext"] = json!(true);
        let scope = self.draft_scope(&send.thread_id);
        if let Some(arm) = self.command_menu.fresh.0.get_mut(&scope) {
            arm.left_with = Some(Message {
                id: send.message_id(),
                send_key: send.send_key(),
            });
        }
    }

    /// The server took the command `id`: the arm that left with it is spent. One made since
    /// belongs to the next message.
    pub(super) fn fresh_session_started(&mut self, id: &str) {
        let key = format!("command:{id}");
        self.command_menu.fresh.0.retain(|_, arm| {
            let message = arm.left_with.as_ref();
            message.is_none_or(|message| message.send_key != key)
        });
    }

    /// The thread being drawn has the message that its arm left with, though no receipt said so: a
    /// message with an arm always has a run of its own, queued or not.
    pub(super) fn settle_fresh_session(&mut self) {
        let Some(thread) = &self.selected else {
            return;
        };
        let scope = self.draft_scope(thread);
        let arm = self.command_menu.fresh.0.get(&scope);
        let Some(message) = arm.and_then(|arm| arm.left_with.as_ref()) else {
            return;
        };
        let arrived = self.current_detail().is_some_and(|detail| {
            let mut runs = detail.runs.iter().rev();
            runs.any(|run| run.user_message_id == message.id)
        });
        if arrived {
            self.command_menu.fresh.0.remove(&scope);
        }
    }

    /// Says that the next message starts a fresh session. An approval's feedback goes to that
    /// approval: the notice waits with the arm.
    pub(crate) fn fresh_session_notice(&self) -> Option<Notice> {
        let thread = self.current_thread()?;
        if thread.has_pending_approvals || !self.fresh_session_armed() {
            return None;
        }
        let mut notice = Notice::new(
            NOTICE.into(),
            Variant::Info,
            Priority::Notice,
            "refresh-cw",
            "Your next message starts a fresh session".into(),
        );
        notice.description = Some("The agent won't see earlier messages in this thread.".into());
        notice.dismissable = true;
        notice.dismiss_label = "Keep the current session";
        Some(notice)
    }
}
