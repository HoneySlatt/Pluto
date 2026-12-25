//! The commands that the client runs itself, picked in the `/` menu or sent alone
//! (`useComposerSend.ts`): `/clear`, `/fork` and `/usage-limits`; and when `/compact`, which is
//! the agent's own, is listed. Nothing new is behind them: a fork, the limits and a compaction are
//! those of the timeline, the context meter and an ordinary message.

use super::Mode;
use crate::app::App;
use crate::ui::command_menu::Trigger;
use crate::ui::toasts::{Kind, Toast};

/// `FORK_UNAVAILABLE`.
const FORK_UNAVAILABLE: &str = "Cannot fork from the last response.";
/// The context meter's panel, by its id in `App::open_menu`.
const METER: &str = "context-meter";

impl App {
    /// `canRunThreadCommand`: no request and no queued message has the composer, whose text would
    /// be theirs.
    pub(crate) fn takes_thread_commands(&self) -> bool {
        let Some(detail) = self.current_detail().filter(|_| !self.editing_queued()) else {
            return false;
        };
        let pending = crate::requests::derive(&detail);
        pending.approvals.is_empty() && pending.user_inputs.is_empty()
    }

    /// Whether the composer holds words alone (`draftHasNonPromptContent`).
    fn holds_only_text(&self) -> bool {
        self.composer_images.is_empty()
            && self.composer_files.is_empty()
            && self.composer_contexts.is_empty()
    }

    /// `latestForkTargetAtom`: the last completed answer's thread and run, where a fork can start
    /// from it. As for the timeline's button, not beside the main thread.
    fn latest_fork_point(&self) -> Option<(String, String)> {
        if self.in_panel() || !self.connected() || !self.takes_thread_commands() {
            return None;
        }
        let detail = self.current_detail()?;
        let mut rows = detail.visible.iter().rev();
        let row = rows
            .find(|row| row.item.kind == "assistant_message" && row.item.status == "completed")?;
        self.fork_point(&detail, row)
    }

    pub(crate) fn fork_offered(&self) -> bool {
        self.latest_fork_point().is_some()
    }

    /// `hasProviderUsageLimits`: the composer's agent reports limits, or waits for the owner's
    /// answer to report them.
    pub(crate) fn limits_offered(&self, draft: bool) -> bool {
        self.composer_provider(draft).is_some_and(|provider| {
            let agent = std::slice::from_ref(provider);
            let settings = &self.state.config["settings"];
            !crate::ui::context_meter::windows(provider).is_empty()
                || !crate::ui::usage_access::unanswered(None, agent, settings).is_empty()
        })
    }

    /// Shows the limits where this composer shows them: in its context meter, else on the Usage
    /// page.
    fn show_limits(&mut self, draft: bool) {
        let meter = self.client_setting("contextWindowMeterEnabled") == true
            && matches!(self.composer_mode(draft), Mode::Normal);
        if meter {
            self.open_menu = Some(METER.into());
            self.refresh_limits(true);
        } else {
            self.usage.metric = 2;
            self.open_usage();
        }
    }

    /// `compactSlashCommandAvailable`: `/compact` would be the whole message, and there is a
    /// conversation to compact.
    pub(crate) fn compact_offered(&self, trigger: &Trigger, draft: bool) -> bool {
        let after = crate::ui::cite::collapse(&self.composer).display;
        let detail = self.current_detail().filter(|_| !draft);
        let thread = self.current_thread();
        let (Some(detail), Some(thread)) = (detail, thread) else {
            return false;
        };
        self.holds_only_text()
            && after.chars().skip(trigger.end).all(char::is_whitespace)
            && self.connected()
            && self.composer_block(false).is_none()
            && self.worktree_send_block().is_none()
            && self.takes_thread_commands()
            && (has_conversation(&detail)
                || (detail.history.partial() && thread.latest_user_message_at.is_some()))
    }

    /// Runs a command of the client's, taken out of the composer: what else is written there stays
    /// the thread's draft.
    pub(crate) fn run_slash_command(&mut self, command: &str, draft: bool) {
        match command {
            "clear" => self.arm_fresh_session(),
            "usage-limits" => self.show_limits(draft),
            "fork" => match self.latest_fork_point() {
                Some(point) => self.fork_from_run(&point),
                None => self.cannot_fork(),
            },
            _ => {}
        }
    }

    fn cannot_fork(&mut self) {
        self.toasts.add(Toast::new(Kind::Info, FORK_UNAVAILABLE));
    }

    /// Runs the command that is all the composer holds. Whether it was one that can run here:
    /// anything else is a message, for an agent may have a command of that name.
    pub(crate) fn send_command(&mut self, draft: bool) -> bool {
        if !self.holds_only_text() {
            return false;
        }
        let text = self.composer.trim().to_lowercase();
        let command = match &*text {
            "/clear" if self.fresh_session_offered() => "clear",
            "/usage-limits" if self.limits_offered(draft) => "usage-limits",
            "/fork" => {
                // It is no message for any agent (`forkAvailable`): said, and left as it is.
                if !self.fork_offered() {
                    self.cannot_fork();
                    return true;
                }
                "fork"
            }
            _ => return false,
        };
        self.composer.clear();
        self.run_slash_command(command, draft);
        true
    }
}

/// `hasCompactableConversation`, over the rows that are loaded.
fn has_conversation(detail: &crate::model::Detail) -> bool {
    detail.visible.iter().any(|row| {
        let attached = row.item.get("attachments").as_array();
        row.item.kind == "user_message"
            && (!row.item.text().trim().eq_ignore_ascii_case("/compact")
                || attached.is_some_and(|attached| !attached.is_empty()))
    })
}
