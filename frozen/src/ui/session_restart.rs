//! "Restart agent session" in the palette (`CommandPalette.tsx`): the agent's sessions leave the
//! thread, and the next message starts one again, with the skills, plugins and MCP servers as they
//! are then. No message is sent.
//!
//! Pluto asks first when that takes something away: the server ends the turn under way, cancels what
//! the agent asks, and may go on with the queue by itself. T3 does it without a word.

use std::collections::VecDeque;

use serde_json::json;

use crate::app::App;
use crate::model::{Detail, Thread};
use crate::ui::park::Continuation;
use crate::ui::queue;
use crate::ui::thread_menu::Confirm;
use crate::ui::toasts::{Kind, Toast};

/// A `Confirm` that restarts a session, once answered.
pub(crate) const COMMAND: &str = "session.restart";

/// The key of the request that has the agent's skills read again.
pub(crate) const REFRESH: &str = "session-restart-refresh";
const FAILED: &str = "Unable to run command";

/// A restart on its way: the server takes the sessions out one after the other (`stopThreadSession`).
pub(crate) struct Restart {
    thread: String,
    sessions: VecDeque<String>,
    /// What to read again once they are out: the agent, in the thread's folder.
    refresh: Option<serde_json::Value>,
    /// What starts the agent again, told at the end: the server may have gone on with the queue then.
    next: &'static str,
}

/// What a restart does beside the restart.
struct Effects {
    /// What it takes away, for the question asked first; empty when nothing is.
    message: String,
    next: &'static str,
}

fn effects(thread: &Thread, detail: &Detail) -> Effects {
    let running = queue::active_run(detail).is_some() || thread.is_running();
    let mut message = Vec::new();
    if running {
        message.push("The turn under way is stopped.");
    }
    // A question that only a message answers outlives the session.
    let asked = detail.runtime_requests.iter().filter(|request| {
        request.status == "pending" && request.response_capability["type"] == "live"
    });
    let (questions, approvals): (Vec<_>, Vec<_>) =
        asked.partition(|request| request.kind == "user_input");
    message.extend(match questions.len() {
        0 => None,
        1 => Some("The agent's question is cancelled."),
        _ => Some("The agent's questions are cancelled."),
    });
    message.extend(match approvals.len() {
        0 => None,
        1 => Some("The approval it waits for is cancelled."),
        _ => Some("The approvals it waits for are cancelled."),
    });
    if !thread.pending_background_tasks.is_empty() {
        message.push("Its background work may stop.");
    }
    let waiting = queue::workflow(detail);
    // A turn whose agent has a process of its own ends as a failure, which holds the queue
    // (`startNextQueuedRun`); one whose agent serves several threads is interrupted.
    let fails = running
        && queue::provider_session(detail).is_some_and(|session| {
            session["capabilities"]["sessions"]["supportsMultipleProviderThreadsPerSession"]
                == false
        });
    let held = waiting.held || fails;
    message.extend(match (waiting.queued.len(), held) {
        (0, _) => None,
        (1, true) => Some("The queued message then waits for you to resume the thread."),
        (_, true) => Some("The queued messages then wait for you to resume the thread."),
        (1, false) => Some("The queued message then starts by itself."),
        (_, false) => Some("The next queued message then starts by itself."),
    });
    Effects {
        message: message.join(" "),
        next: match (waiting.queued.is_empty(), held) {
            (true, _) => "Your next message restarts the agent. This conversation is kept.",
            (_, true) => "Resuming the thread restarts the agent. This conversation is kept.",
            (_, false) => "The queued message restarts the agent. This conversation is kept.",
        },
    }
}

impl App {
    /// Whether the open thread's sessions are known, for them to be restarted.
    pub(crate) fn can_restart_session(&self) -> bool {
        self.current_detail().is_some()
    }

    /// Restarts the open thread's session, or asks first when that takes something away.
    pub(crate) fn restart_session(&mut self) {
        let (Some(thread), Some(detail)) = (self.current_thread(), self.current_detail()) else {
            return;
        };
        let Effects { message, next } = effects(&thread, &detail);
        if message.is_empty() {
            self.start_restart(&thread, &detail, next);
            return;
        }
        self.confirm = Some(Confirm {
            title: "Restart agent session?".into(),
            message,
            confirm_label: "Restart",
            command: json!({"type": COMMAND, "threadId": thread.id}),
            more: Vec::new(),
        });
    }

    /// The restart that `asked` was about, if it still does what was read there: a turn that ended or
    /// a message queued since is another question.
    pub(crate) fn restart_confirmed(&mut self, asked: &Confirm) {
        let (Some(thread), Some(detail)) = (self.current_thread(), self.current_detail()) else {
            return;
        };
        if asked.command["threadId"] != thread.id.as_str() {
            return;
        }
        let Effects { message, next } = effects(&thread, &detail);
        if message.is_empty() || message == asked.message {
            self.start_restart(&thread, &detail, next);
        } else {
            self.restart_session();
        }
    }

    fn start_restart(&mut self, thread: &Thread, detail: &Detail, next: &'static str) {
        let sessions = detail.provider_sessions.iter();
        let sessions = sessions.filter_map(|session| session["id"].as_str().map(str::to_owned));
        let runtime = thread.runtime.as_ref();
        let instance = runtime
            .map(|runtime| &runtime.provider_instance_id)
            .filter(|id| !id.is_empty())
            .unwrap_or(&thread.model_selection.instance_id);
        let refresh = self.state.project(&thread.project_id).map(|project| {
            let folder = thread.worktree_path.as_ref();
            let folder = folder.unwrap_or(&project.workspace_root);
            json!({"instanceId": instance, "cwd": folder, "fresh": true})
        });
        self.continue_restart(Restart {
            thread: thread.id.clone(),
            // One that never ran has nothing to stop.
            sessions: runtime.map(|_| sessions.collect()).unwrap_or_default(),
            refresh,
            next,
        });
    }

    /// The connection dropped: whether the server took a session out is not known, and its answer
    /// will not come.
    pub(crate) fn session_restarts_lost(&mut self) {
        let known = self.pending_commands.len();
        self.pending_commands
            .retain(|_, waiting| waiting.restart.is_none());
        if self.pending_commands.len() < known {
            self.toasts.add(Toast::new(Kind::Error, FAILED).description(
                "The connection dropped while the agent's session was restarting. Restart it again once it is back.",
            ));
        }
    }

    /// The server took out the last session it was asked to: the next one, or the end.
    pub(crate) fn continue_restart(&mut self, mut restart: Restart) {
        if let Some(session) = restart.sessions.pop_front() {
            let command = json!({
                "type": "provider-session.detach",
                "commandId": format!("{}:detach:{session}", uuid::Uuid::new_v4()),
                "threadId": restart.thread,
                "providerSessionId": session,
                "reason": "client-requested",
            });
            let continuation = Continuation {
                failure: FAILED,
                restart: Some(restart),
                ..Continuation::default()
            };
            self.dispatch_with(command, continuation);
            return;
        }
        self.toasts
            .add(Toast::new(Kind::Success, "Agent session will restart").description(restart.next));
        if let Some(refresh) = restart.refresh {
            self.send_request(REFRESH.into(), "server.refreshProviders", refresh);
        }
    }

    /// The agent's skills were read again, or not.
    pub(crate) fn restart_refreshed(&mut self, result: Result<serde_json::Value, String>) {
        if let Err(reason) = result {
            self.toasts
                .add(Toast::new(Kind::Error, FAILED).description(reason));
        }
    }
}

#[cfg(test)]
mod tests;
