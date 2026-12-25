//! The commands by which a project makes and removes its threads' worktrees, and what the user
//! approves of them: Settings → Project → Worktree layout (`ProjectWorktreeLayoutSettings.tsx`),
//! and the question asked before a message that needs a new worktree (`worktreeLayoutApproval.ts`).
//!
//! They run on the server's machine with the user's permissions. So what is approved is always the
//! text that was on screen, to its end, by a press on that very text's button; the server compares
//! it with the project's file before it runs it. Nothing here approves by itself.

mod page;
mod review;
#[cfg(test)]
mod tests;
mod text;

use std::collections::BTreeMap;

use pluto_core::worktree_layout::{self as layout, Command, Kind};
use serde_json::{Value, json};

use crate::app::App;
use crate::model::Project;
use crate::protocol::UNKNOWN_REQUEST;
use crate::ui::composer::TurnSend;
use crate::ui::toasts::{self, Toast};

/// Begins the keys of the requests made here.
const KEY: &str = "worktree-layout:";
/// What an approval takes: it lets a command run on the server's machine.
const APPROVE: &str = "terminal:operate";
/// Where a search of the settings leads: the commands of a project.
pub(crate) const LAYOUT_TARGET: &str = "project-worktree-layout";

#[derive(Default)]
pub(crate) struct WorktreeLayout {
    /// Tells a request from an earlier one.
    serial: u64,
    /// The server is older than these commands: it is not asked again.
    unsupported: bool,
    /// Those of the project whose settings are open.
    shown: Option<Shown>,
    /// The approvals given or taken back in the settings, on their way, by their request.
    saves: BTreeMap<String, Save>,
    /// What a message, or a launch that the server refused, waits for.
    review: Option<review::Review>,
    /// The message being sent has its answer.
    cleared: bool,
    /// The project of each launch on its way that asks for a new worktree, by its thread.
    launches: BTreeMap<String, String>,
}

struct Shown {
    project: String,
    /// The last frame that showed them.
    frame: u64,
    /// To be asked for once the server can be.
    wanted: bool,
    /// The request on its way, by its key. Only its answer counts.
    asked: Option<String>,
    /// As the server last read them, kept while it reads them again.
    commands: Option<Vec<Command>>,
    failure: Option<String>,
}

struct Save {
    project: String,
    kind: Kind,
    /// The text approved, or none when an approval is taken back.
    approved: Option<String>,
}

impl WorktreeLayout {
    fn next_key(&mut self, what: &str) -> String {
        self.serial += 1;
        format!("{KEY}{what}:{}", self.serial)
    }

    /// Whether an approval of `project` is on its way.
    fn saving(&self, project: &str) -> bool {
        self.saves.values().any(|save| save.project == project)
    }

    /// `send` leaves for the server: refused for want of an approval, it says which project's.
    pub(crate) fn launched(&mut self, send: &TurnSend) {
        let project = send.message["projectId"].as_str();
        let new = send.message["workspaceStrategy"]["type"] == "worktree";
        if let Some(project) = project.filter(|_| new) {
            let (thread, project) = (send.thread_id.clone(), project.to_owned());
            self.launches.insert(thread, project);
        }
    }

    /// The launch of `thread` has its answer: the project that it asked a new worktree of.
    pub(crate) fn answered(&mut self, thread: &str) -> Option<String> {
        self.launches.remove(thread)
    }

    /// Another server has other projects. It does not take the keys of the last one's requests.
    pub(crate) fn forget_server(&mut self) {
        *self = Self {
            serial: self.serial,
            ..Self::default()
        };
    }
}

impl App {
    /// The connection dropped: no answer will come, and the server may come back in another
    /// version. What an approval on its way became, the commands say once they are read again.
    pub(crate) fn layout_connection_lost(&mut self) {
        let layout = &mut self.worktree_layout;
        layout.unsupported = false;
        layout.saves.clear();
        layout.launches.clear();
        if let Some(shown) = &mut layout.shown {
            shown.asked = None;
            shown.wanted = true;
        }
        self.review_connection_lost();
    }

    /// Has the commands of `project` read while its settings show them: as they open, and after
    /// each approval. Called at each frame that shows them.
    fn follow_layout(&mut self, project: &str) {
        let frame = self
            .egui_ctx
            .as_ref()
            .map_or(0, |c| c.cumulative_frame_nr());
        let connected = self.connected();
        let layout = &mut self.worktree_layout;
        if layout.unsupported {
            return;
        }
        let known = layout.shown.take();
        let known = known.filter(|shown| shown.project == project && shown.frame + 1 >= frame);
        let mut shown = known.unwrap_or_else(|| Shown {
            project: project.to_owned(),
            frame,
            wanted: true,
            asked: None,
            commands: None,
            failure: None,
        });
        shown.frame = frame;
        let key = (shown.wanted && connected).then(|| layout.next_key("read"));
        if key.is_some() {
            shown.wanted = false;
            shown.asked.clone_from(&key);
        }
        layout.shown = Some(shown);
        if let Some(key) = key {
            self.read_layout(key, project);
        }
    }

    /// Whether the settings of `project` had commands to show when they were last open.
    pub(crate) fn shows_layout(&self, project: &Project) -> bool {
        let shown = self.worktree_layout.shown.as_ref();
        let shown = shown.filter(|shown| shown.project == project.id);
        let commands = shown.and_then(|shown| shown.commands.as_ref());
        commands.is_some_and(|commands| !commands.is_empty())
    }

    fn read_layout(&mut self, key: String, project: &str) {
        let payload = json!({"projectId": project});
        self.send_request(key, "workspace.layoutCommands", payload);
    }

    /// The answers to the requests made here.
    pub(crate) fn layout_result(&mut self, key: &str, result: &Result<Value, String>) -> bool {
        if !key.starts_with(KEY) {
            return false;
        }
        if matches!(result, Err(error) if error == UNKNOWN_REQUEST) {
            self.worktree_layout.unsupported = true;
            self.worktree_layout.shown = None;
        }
        let answer = result.as_ref().map_err(String::clone);
        let answer = answer.and_then(|answer| layout::commands(answer).map_err(str::to_owned));
        if let Some(save) = self.worktree_layout.saves.remove(key) {
            self.layout_saved(save, answer);
        } else if !self.review_result(key, &answer) {
            let shown = self.worktree_layout.shown.as_mut();
            // One that is not waited for any more says nothing of what is shown now.
            if let Some(shown) = shown.filter(|shown| shown.asked.as_deref() == Some(key)) {
                shown.asked = None;
                match answer {
                    Ok(commands) => (shown.commands, shown.failure) = (Some(commands), None),
                    Err(error) => shown.failure = Some(error),
                }
            }
        }
        true
    }

    /// Approves the very text of `command` for `project`, or takes its approval back.
    fn save_approval(&mut self, project: &str, command: &Command, approves: bool) {
        if self.worktree_layout.saving(project) {
            return;
        }
        let payload = if approves {
            layout::approve(project, std::slice::from_ref(command))
        } else {
            layout::withdraw(project, &command.kind)
        };
        let save = Save {
            project: project.to_owned(),
            kind: command.kind.clone(),
            approved: approves.then(|| command.text.clone()),
        };
        let key = self.worktree_layout.next_key("save");
        self.worktree_layout.saves.insert(key.clone(), save);
        self.send_request(key, "workspace.approveLayoutCommands", payload);
    }

    /// An approval of the settings ended: what the server answers is what stands now.
    fn layout_saved(&mut self, save: Save, answer: Result<Vec<Command>, String>) {
        let shown = self.worktree_layout.shown.as_mut();
        let shown = shown.filter(|shown| shown.project == save.project);
        let error = match answer {
            Ok(commands) => {
                let now = commands.iter().find(|command| command.kind == save.kind);
                let changed = save.approved.is_some_and(|text| {
                    now.is_some_and(|command| command.text != text || !command.approved)
                });
                if let Some(shown) = shown {
                    (shown.commands, shown.failure) = (Some(commands), None);
                    // One asked before the approval may still say what stood then.
                    shown.asked = None;
                }
                if changed {
                    let toast = Toast::new(toasts::Kind::Warning, "The command changed");
                    self.toasts.add(toast.description(
                        "The project's file holds another text than the one you approved. Read \
                         it again: it does not run until it is approved.",
                    ));
                }
                return;
            }
            Err(error) => error,
        };
        if let Some(shown) = shown {
            shown.wanted = true;
        }
        let title = if save.approved.is_some() {
            "Could not approve the command"
        } else {
            "Could not revoke the approval"
        };
        self.toasts
            .add(Toast::new(toasts::Kind::Error, title).description(error));
    }
}
