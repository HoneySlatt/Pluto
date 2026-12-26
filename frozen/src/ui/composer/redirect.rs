//! A message written while an approval waits answers it (`useComposerSend.ts`, `threadRequests.ts`).
//!
//! An agent that takes a word with a refusal (`supportsFeedback`) gets the message as that word:
//! the approval shown is declined, the turn goes on, and the other approvals still wait. Any other
//! agent is redirected: every approval that waits is declined, one after another, then the message
//! steers the turn. A refusal cannot be taken back, so the approvals are declined last, once
//! everything else about the message is ready, and none that the reader had not seen.

use crate::app::App;
use crate::requests::{PendingApproval, approval_answer, derive};
use crate::timeline::WorkEntry;
use crate::ui::toasts::{Kind, Toast};

const BEING_ANSWERED: &str = "An approval is already being answered, so your message wasn't sent.";
const ANOTHER_ARRIVED: &str = "Another approval arrived, so your message wasn't sent.";
const WORDS_ALONE: &str = "Send approval feedback without attachments or added context.";

/// The approvals that a message declines on its way.
#[derive(Clone)]
pub(crate) struct Redirect {
    /// Those still to decline: they were shown when the message was sent.
    left: Vec<String>,
    /// All those that waited then. Any other would block the agent, and the message with it.
    known: Vec<String>,
}

/// What a message on its way does next about the approvals it declines.
pub(super) enum Step {
    /// This request is declined first.
    Decline(String),
    /// Nothing is left to decline.
    Go,
    /// The message comes back, and why.
    Stop(&'static str),
}

impl App {
    /// The approvals waiting in the thread being drawn, but those that wait for the end of the
    /// typing (`typing_guard.rs`), which nobody has seen.
    pub(in crate::ui) fn shown_approvals(&self) -> Vec<PendingApproval> {
        let Some(detail) = self.current_detail() else {
            return Vec::new();
        };
        let mut approvals = derive(&detail).approvals;
        approvals.retain(|approval| !self.typing_guard.holds(&approval.request_id));
        approvals
    }

    /// The title of the approval that the banner shows, when `entry` is its row in the timeline.
    /// The others that wait keep what they ask: a message may decline them too.
    pub(crate) fn approval_title(&self, entry: &WorkEntry) -> Option<&'static str> {
        let item = entry.item.as_ref();
        let item = item.filter(|item| item.kind == "approval_request")?;
        // A provider's own subagent has no composer, nor its banner.
        let native = self.current_thread()?.is_provider_native_subagent();
        let approvals = self.shown_approvals();
        let shown = approvals.first().filter(|_| !native)?;
        (item.str("requestId") == Some(&shown.request_id)).then(|| shown.label())
    }

    /// What a message would do to the `approvals` that wait, the first being the one shown: none
    /// when nobody is left to tell. The banner shows one of them at a time: how many go is said.
    pub(super) fn redirect_words(approvals: &[PendingApproval]) -> Option<String> {
        if approvals.first()?.supports_feedback {
            return Some("Send feedback to decline this request".into());
        }
        match approvals.iter().filter(|a| a.resumable).count() {
            0 => None,
            1 => Some("Send a message to decline and redirect the agent".into()),
            count => Some(format!(
                "Send a message to decline all {count} requests and redirect the agent"
            )),
        }
    }

    /// Whether the answer to one of `approvals` is on its way: the message then stays where it is,
    /// and it is said.
    pub(super) fn approvals_being_answered(&mut self, approvals: &[PendingApproval]) -> bool {
        let answered = approvals
            .iter()
            .any(|approval| self.responding.contains(&approval.request_id));
        if answered {
            let toast = Toast::new(Kind::Info, BEING_ANSWERED);
            self.toasts
                .add(toast.description("Send again when it's ready."));
        }
        answered
    }

    /// `sendApprovalFeedback`: the composer's words decline `approval`. They come back if the
    /// server refuses them.
    pub(super) fn send_approval_feedback(&mut self, approval: &PendingApproval, text: &str) {
        if !self.nothing_attached(None) || !self.composer_contexts.is_empty() {
            self.notify(Kind::Warning, WORDS_ALONE);
            return;
        }
        let Some(thread) = self.selected.clone() else {
            return;
        };
        let command = approval_answer(&thread, &approval.request_id, "decline", Some(text));
        let id = command["commandId"].as_str().unwrap_or_default();
        let key = format!("command:{id}");
        let composer = self.composer_key(false);
        let held = self.take_composer();
        self.hold_sent(key, composer, held);
        self.dispatch_reply(command, &approval.request_id);
        self.timeline_view.sent();
    }

    /// What a message declines when `shown` wait: those whose agent can still be told.
    pub(super) fn redirect(&self, shown: &[PendingApproval]) -> Option<Redirect> {
        let live = shown.iter().filter(|approval| approval.resumable);
        let left: Vec<String> = live.map(|approval| approval.request_id.clone()).collect();
        let detail = self.current_detail()?;
        let waiting = derive(&detail).approvals;
        (!left.is_empty()).then(|| Redirect {
            left,
            known: waiting.into_iter().map(|a| a.request_id).collect(),
        })
    }

    /// `declinePendingApprovals`, a step further each time: an approval answered elsewhere since
    /// is left alone, and one that arrived stops the message. A thread that is no longer on screen
    /// tells nothing of the kind: what was shown when the message was sent is declined.
    pub(super) fn next_decline(&self, thread: &str, redirect: &mut Redirect) -> Step {
        let waiting = self.open_detail(thread).map(|d| derive(&d).approvals);
        if let Some(waiting) = &waiting {
            let waits = |id: &String| waiting.iter().any(|a| a.request_id == *id && a.resumable);
            redirect.left.retain(waits);
        }
        if redirect.left.iter().any(|id| self.responding.contains(id)) {
            return Step::Stop(BEING_ANSWERED);
        }
        if !redirect.left.is_empty() {
            return Step::Decline(redirect.left.remove(0));
        }
        let new = |approval: &PendingApproval| !redirect.known.contains(&approval.request_id);
        if waiting.is_some_and(|waiting| waiting.iter().any(new)) {
            return Step::Stop(ANOTHER_ARRIVED);
        }
        Step::Go
    }
}
