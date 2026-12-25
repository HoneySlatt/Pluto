//! Edit from here (`MessagesTimeline.tsx`'s `RevertUserMessageButton`,
//! `ChatView.tsx`'s `onRevertToTurnCount` and its "Edit from here?" dialog,
//! `deriveRevertTurnCountByUserMessageId`): a user message that started a
//! turn rewinds the thread to before it (`checkpoint.rollback`), keeping the
//! workspace's changes or, where the server restores files, undoing them
//! too, those of a task folder's repositories included
//! (`rewind/repositories.rs`). What it said and its files return to the
//! composer once the thread says that the rewind is over (`rewind/prompt.rs`),
//! and what became of it is told.

use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, Ui};
use serde_json::{Value, json};

use crate::app::App;
use crate::model::Detail;
use crate::protocol::NO_RECEIPT;
use crate::timeline::Message;
use crate::ui::toasts::{Kind, Toast};

mod dialog;
mod prompt;
mod repositories;
mod targets;

use dialog::{Choice, Found};
pub(crate) use prompt::Prompt;
use repositories::Restore;

const FOLDER: &str = "rewind-folder:";
/// How long the server may take to rewind (`waitForRevertedMessage`).
const PATIENCE: Duration = Duration::from_secs(120);

/// Why the prompt is back although the rewind may go on: nothing holds the composer any more.
const LATE: &str = "Timed out waiting for the thread to rewind. It may still be rewinding: check it before sending anything.";
pub(crate) const UNCONFIRMED: &str =
    "No receipt received. The thread may still be rewinding: check it before sending anything.";

/// A rewind asked for, on its way, then taken by the server.
pub(crate) enum Rewind {
    Confirm {
        thread: String,
        checkpoint: String,
        scope: String,
        folder: TaskFolder,
        prompt: Prompt,
    },
    Pending {
        command: String,
        thread: String,
        /// The run whose end tells that of the rewind (`last_settled`).
        witness: String,
        prompt: Prompt,
    },
    /// The server took it and writes the outcome on the thread, which it names by the command.
    Settling {
        command: String,
        thread: String,
        witness: String,
        since: Instant,
        /// Held until the rewind is over: before that, the message still stands in the thread.
        prompt: Option<Prompt>,
    },
}

/// Whether the thread works in a task folder, whose repositories a rewind restores.
pub(crate) enum TaskFolder {
    /// The key of the question on its way.
    Asked(String),
    /// The task folder, none for any other folder, or why the answer did not come.
    Known(Result<Option<pluto_core::repositories::TaskFolder>, String>),
}

/// What became of a rewind.
enum Outcome {
    /// Its thread was rewound, but for these repositories.
    Rewound(Vec<String>),
    Failed(String),
    /// Its thread did not say in time.
    Late,
    /// Its thread is gone.
    Gone,
}

impl Rewind {
    fn thread(&self) -> &str {
        match self {
            Rewind::Confirm { thread, .. }
            | Rewind::Pending { thread, .. }
            | Rewind::Settling { thread, .. } => thread,
        }
    }

    /// The server took it: its thread is to say what became of it.
    fn taken(&mut self) {
        if let Rewind::Pending {
            command,
            thread,
            witness,
            prompt,
        } = self
        {
            *self = Rewind::Settling {
                command: std::mem::take(command),
                thread: std::mem::take(thread),
                witness: std::mem::take(witness),
                since: Instant::now(),
                prompt: Some(std::mem::take(prompt)),
            };
        }
    }

    /// Whether its prompt is still to come back.
    fn holds_prompt(&self) -> bool {
        match self {
            Rewind::Confirm { .. } => false,
            Rewind::Pending { .. } => true,
            Rewind::Settling { prompt, .. } => prompt.is_some(),
        }
    }

    /// Nothing more will say whether it is over: gives the prompt back.
    fn give_up(&mut self) -> Option<Prompt> {
        self.taken();
        match self {
            Rewind::Settling { prompt, .. } => prompt.take(),
            Rewind::Confirm { .. } | Rewind::Pending { .. } => None,
        }
    }
}

/// `waitForRevertedMessage`'s witness: the last run that ended after the turn `turn`. The server
/// takes back every one of them at once, and the window of runs it sends always holds the last.
fn last_settled(detail: &Detail, turn: u64) -> Option<String> {
    let ended =
        |status: &str| matches!(status, "completed" | "interrupted" | "failed" | "cancelled");
    let runs = detail.runs.iter();
    runs.filter(|run| run.ordinal > turn && ended(&run.status))
        .max_by_key(|run| run.ordinal)
        .map(|run| run.id.clone())
}

/// What `detail` says of the rewind `command`, once it is over or refused.
fn outcome(detail: &Detail, command: &str, witness: &str) -> Option<Outcome> {
    let told =
        |field: &str| Some(&detail.thread[field]).filter(|outcome| outcome["requestId"] == command);
    if let Some(failure) = told("rollbackFailure") {
        let message = failure["message"].as_str();
        let message = message.unwrap_or("Could not rewind this thread.");
        return Some(Outcome::Failed(message.to_owned()));
    }
    // A run that is no longer sent left with what followed the turn kept.
    let run = detail.run(witness);
    run.is_none_or(|run| run.status == "rolled_back").then(|| {
        let unrestored = told("rollbackUnrestored").map(|told| &told["repositories"]);
        let names = unrestored.and_then(Value::as_array).into_iter().flatten();
        Outcome::Rewound(names.filter_map(Value::as_str).map(str::to_owned).collect())
    })
}

fn some_kept(repositories: &[String]) -> Toast {
    let keep = if repositories.len() == 1 {
        "it keeps"
    } else {
        "they keep"
    };
    Toast::new(Kind::Warning, "Some repositories were not rewound").description(format!(
        "{} had no snapshot from before these turns, so {keep} the changes. \
         Check the uncommitted changes there.",
        repositories.join(", ")
    ))
}

impl App {
    /// The checkpoint a user message rewinds to, when the thread's provider can
    /// roll its conversation back: the one of the run before the one it
    /// started, or the thread's start (`deriveRevertTurnCountByUserMessageId`).
    /// The server keeps a checkpoint's own run, so the message's would leave it.
    pub(crate) fn rewind_checkpoint(&self, message: &Message) -> Option<(String, String)> {
        if !matches!(
            message.input_intent.as_deref(),
            Some("turn_start" | "queued_turn")
        ) {
            return None;
        }
        let thread = self.current_thread()?;
        let supported = self
            .providers()
            .iter()
            .find(|p| p["instanceId"] == thread.model_selection.instance_id.as_str())
            .is_none_or(|p| p["supportsConversationRollback"] != false);
        if !supported {
            return None;
        }
        let detail = self.current_detail()?;
        targets::target(&detail, message.run_id.as_deref()?)
            .map(|c| (c.id.clone(), c.scope_id.clone()))
    }

    /// The Edit from here button: the dialog, unless a turn is under way.
    pub(crate) fn request_rewind(&mut self, message: &Message) {
        let Some(thread) = self.current_thread() else {
            return;
        };
        if thread.is_running() {
            self.notify(
                crate::ui::toasts::Kind::Warning,
                "Interrupt the current turn before reverting checkpoints.",
            );
            return;
        }
        if !self.connected() {
            self.notify(
                crate::ui::toasts::Kind::Warning,
                "Reconnect the server before reverting checkpoints.",
            );
            return;
        }
        let Some((checkpoint, scope)) = self.rewind_checkpoint(message) else {
            return;
        };
        // Another thread's goes on beside this one.
        if let Some(under_way) = self.rewind.take()
            && !matches!(under_way, Rewind::Confirm { .. })
        {
            self.other_rewinds
                .retain(|other| other.thread() != under_way.thread());
            self.other_rewinds.push(under_way);
        }
        let folder = self.ask_task_folder(thread.worktree_path.as_deref());
        self.rewind = Some(Rewind::Confirm {
            thread: thread.id.clone(),
            checkpoint,
            scope,
            folder,
            prompt: message.into(),
        });
    }

    /// Asks whether the open thread's `worktree` is a task folder, when a run changed a repository
    /// that a rewind could restore there.
    fn ask_task_folder(&mut self, worktree: Option<&str>) -> TaskFolder {
        let detail = self.current_detail();
        let changed = detail.is_some_and(|detail| repositories::has_repositories(&detail));
        let Some(worktree) = worktree.filter(|_| changed) else {
            return TaskFolder::Known(Ok(None));
        };
        let key = format!("{FOLDER}{}", uuid::Uuid::new_v4());
        let payload = json!({"worktreePath": worktree});
        self.send_request(key.clone(), "workspace.taskFolder", payload);
        TaskFolder::Asked(key)
    }

    /// True when `key` asked for a task folder.
    pub(crate) fn rewind_folder_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        if let Some(Rewind::Confirm { folder, .. }) = &mut self.rewind
            && matches!(folder, TaskFolder::Asked(asked) if asked == key)
        {
            let answer = result
                .as_ref()
                .map(pluto_core::repositories::TaskFolder::of);
            *folder = TaskFolder::Known(answer.map_err(Clone::clone));
        }
        key.starts_with(FOLDER)
    }

    /// What the rewind being confirmed can restore.
    fn restorable(&self) -> Option<Found> {
        let Some(Rewind::Confirm {
            thread,
            checkpoint,
            scope,
            folder,
            ..
        }) = &self.rewind
        else {
            return None;
        };
        let folder = match folder {
            TaskFolder::Asked(_) => return Some(Found::Looking),
            TaskFolder::Known(Ok(folder)) => folder,
            TaskFolder::Known(Err(why)) => {
                let what = "Could not tell which repositories would go back";
                return Some(Found::Unknown(format!("{what}: {why}")));
            }
        };
        let restore = self.open_detail(thread).and_then(|detail| {
            // The server refuses it in a folder that other threads share.
            let isolated = match self.listed_thread(thread) {
                Some(listed) => listed.worktree_path.is_some(),
                None => detail.thread["worktreePath"].is_string(),
            };
            let mut checkpoints = detail.checkpoints.iter().filter(|_| isolated);
            let target = checkpoints.find(|c| c.id == *checkpoint && c.scope_id == *scope)?;
            Some(Restore::of(&detail, target, folder.as_ref()))
        });
        Some(Found::Known(restore.unwrap_or_default()))
    }

    fn rewinds(&self) -> impl Iterator<Item = &Rewind> {
        self.rewind.iter().chain(&self.other_rewinds)
    }

    /// The server took a command, refused it, or did not say in time. One that it took goes on
    /// until its thread says so; the message of one that it refused still stands. Whether the
    /// prompt is back, for want of an answer (`UNCONFIRMED`).
    pub(crate) fn rewind_done(&mut self, command: &str, error: Option<&str>) -> bool {
        let mut rewinds = self.rewind.iter_mut().chain(&mut self.other_rewinds);
        let Some(rewind) = rewinds.find(
            |rewind| matches!(rewind, Rewind::Pending { command: sent, .. } if sent == command),
        ) else {
            return false;
        };
        let thread = rewind.thread().to_owned();
        match error {
            None => rewind.taken(),
            // It may have been taken: the prompt returns, and the thread still tells.
            Some(NO_RECEIPT) => {
                let prompt = rewind.give_up();
                return prompt.is_some_and(|prompt| self.return_rewound_prompt(&thread, prompt));
            }
            Some(_) => {
                rewind.taken();
                self.end_rewind(command);
            }
        }
        false
    }

    /// The connection dropped, or the client closes: nobody will say when the rewinds on their way
    /// are over. Each prompt returns, its files to be asked for again, and the thread tells whether
    /// the server took it. Gives their threads.
    pub(crate) fn rewinds_lost(&mut self) -> Vec<String> {
        if let Some(Rewind::Confirm { folder, .. }) = &mut self.rewind
            && matches!(folder, TaskFolder::Asked(_))
        {
            *folder = TaskFolder::Known(Err("The connection dropped.".into()));
        }
        let rewinds = self.rewind.iter_mut().chain(&mut self.other_rewinds);
        let lost: Vec<_> = rewinds
            .filter_map(|rewind| Some((rewind.give_up()?, rewind.thread().to_owned())))
            .collect();
        lost.into_iter()
            .map(|(prompt, thread)| {
                self.return_prompt_offline(&thread, prompt);
                thread
            })
            .collect()
    }

    /// Another server: its threads were not rewound.
    pub(crate) fn forget_rewinds(&mut self) {
        self.rewind = None;
        self.other_rewinds.clear();
    }

    /// Nothing more is expected of the rewind `command`, which the server took. Gives the prompt
    /// it still held.
    fn end_rewind(&mut self, command: &str) -> Option<Prompt> {
        let ends = |rewind: &mut Rewind| matches!(rewind, Rewind::Settling { command: sent, .. } if sent == command);
        let ended = self.rewind.take_if(ends);
        let ended = ended.or_else(|| self.other_rewinds.extract_if(.., ends).last());
        ended.and_then(|mut rewind| rewind.give_up())
    }

    /// Whether a rewind of the open thread is on its way (its buttons wait).
    pub(crate) fn rewinding(&self) -> bool {
        let open = self.selected.as_deref();
        open.is_some_and(|open| self.rewind_on_its_way(open))
    }

    pub(crate) fn rewind_on_its_way(&self, thread: &str) -> bool {
        self.rewinding_threads()
            .any(|rewinding| rewinding == thread)
    }

    /// Whether a message may go to `thread`, and says why when it is being rewound. T3 leaves its
    /// composer inert meanwhile: here what is written stays, but would go to a conversation that
    /// is being cut.
    pub(crate) fn may_write_to(&mut self, thread: &str) -> bool {
        let rewinds = self.rewind_on_its_way(thread);
        if rewinds {
            self.notify(
                crate::ui::toasts::Kind::Warning,
                "Rewinding conversation. Send this once it is done.",
            );
        }
        !rewinds
    }

    /// The threads that are to say when their rewind is over, on screen or not.
    pub(crate) fn rewinding_threads(&self) -> impl Iterator<Item = &str> {
        let on_their_way = self.rewinds().filter(|rewind| rewind.holds_prompt());
        on_their_way.map(Rewind::thread)
    }

    /// Ends each rewind whose thread says what became of it (`waitForRevertedMessage`), wherever
    /// the user is by then.
    pub(crate) fn follow_rewinds(&mut self, ctx: &egui::Context) {
        let mut over = Vec::new();
        for rewind in self.rewinds() {
            let Rewind::Settling {
                command,
                thread,
                witness,
                since,
                prompt,
            } = rewind
            else {
                continue;
            };
            let told = self.open_detail(thread);
            let told = told.and_then(|detail| outcome(&detail, command, witness));
            let outcome = match told {
                Some(outcome) => outcome,
                None if prompt.is_none() => continue,
                None if self.rehoused(thread).is_some() => Outcome::Gone,
                None => match PATIENCE.checked_sub(since.elapsed()) {
                    Some(left) if !left.is_zero() => {
                        ctx.request_repaint_after(left);
                        continue;
                    }
                    _ => Outcome::Late,
                },
            };
            over.push((command.clone(), thread.clone(), outcome));
        }
        for (command, thread, outcome) in over {
            let prompt = self.end_rewind(&command);
            self.rewind_over(thread, prompt, outcome);
        }
    }

    fn rewind_over(&mut self, thread: String, prompt: Option<Prompt>, outcome: Outcome) {
        let failure = match outcome {
            // The message still stands in the thread.
            Outcome::Failed(why) => {
                self.on_behalf_of(Some(thread), |app| app.refused(why, false));
                return;
            }
            Outcome::Rewound(kept) => {
                if !kept.is_empty() {
                    let toast = self.placed(some_kept(&kept), &thread);
                    self.toasts.add(toast);
                }
                None
            }
            Outcome::Late => Some(LATE),
            Outcome::Gone => Some("The thread left the list while it was being rewound."),
        };
        let given = prompt.is_some_and(|prompt| self.return_rewound_prompt(&thread, prompt));
        if let Some(failure) = failure {
            self.on_behalf_of(Some(thread), |app| app.refused(failure.into(), given));
        }
    }

    /// "Edit from here?": Cancel, Revert files or repositories too, Revert and keep changes.
    pub(crate) fn rewind_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        let Some(found) = self.restorable() else {
            return;
        };
        let Some(choice) = dialog::show(ui, screen, &found) else {
            return;
        };
        let Some(Rewind::Confirm {
            thread,
            checkpoint,
            scope,
            prompt,
            ..
        }) = self.rewind.take()
        else {
            return;
        };
        if choice == Choice::Cancel {
            return;
        }
        if !self.has_room_for(&thread, &prompt) {
            self.notify(
                Kind::Warning,
                "Make room for this message's attachments in the composer before rewinding.",
            );
            return;
        }
        let witness = self.open_detail(&thread).and_then(|detail| {
            let target = detail.checkpoints.iter().find(|c| c.id == checkpoint)?;
            // The thread's start, and the places that later runs marked, name no turn.
            let turn = target
                .app_run_ordinal
                .unwrap_or(target.ordinal_within_scope);
            last_settled(&detail, turn)
        });
        let Some(witness) = witness else {
            self.notify(
                Kind::Warning,
                "The thread has changed. Select a message to rewind again.",
            );
            return;
        };
        let command_id = uuid::Uuid::new_v4().to_string();
        self.dispatch(json!({
            "type": "checkpoint.rollback",
            "commandId": command_id,
            "threadId": thread,
            "scopeId": scope,
            "checkpointId": checkpoint,
            "restoreFiles": choice == Choice::Restore,
        }));
        self.rewind = Some(Rewind::Pending {
            command: command_id,
            thread,
            witness,
            prompt,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Options;
    use crate::ui::changed_files::tests::{click_text, open_thread};

    const AT: &str = "2026-10-01T00:00:00.000Z";

    #[test]
    fn a_message_rewinds_to_the_turn_before_it_and_its_prompt_returns() {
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
        let ctx = harness.ctx.clone();
        let app = harness.state_mut();
        let at = "2026-10-01T00:00:00.000Z";
        let config = json!({"type": "snapshot", "config": {"providers": [], "settings": {}}});
        let shell = json!({"kind": "snapshot", "snapshot": {"snapshotSequence": 1,
            "projects": [{"id": "p", "title": "Demo", "workspaceRoot": "/fixture/demo"}],
            "threads": [{"id": "a", "projectId": "p", "title": "T", "createdAt": at,
                "updatedAt": at, "modelSelection": {"instanceId": "codex", "model": "gpt"}}]}});
        app.load_offline(&config, &shell).unwrap();
        app.select_thread(Some("a".into()));
        let run = |id: &str, ordinal: u64, status: &str| json!({"id": id, "threadId": "a", "ordinal": ordinal, "status": status, "startedAt": at});
        let checkpoint = |id: &str, scope: &str, run: Option<&str>, ordinal: u64| {
            json!({"id": id, "scopeId": scope, "runId": run, "nodeId": "n",
                "ordinalWithinScope": ordinal, "appRunOrdinal": ordinal, "ref": "x",
                "status": "ready", "files": [], "capturedAt": at})
        };
        let detail = json!({"kind": "snapshot", "snapshotSequence": 2, "projection": {
            "thread": {"id": "a", "projectId": "p", "title": "T"},
            "runs": [run("r1", 1, "completed"), run("undone", 2, "rolled_back"),
                run("r3", 3, "completed"), run("r4", 4, "completed")],
            "checkpointScopes": [{"id": "s"}, {"id": "lib", "repositoryPath": "/fixture/lib"}],
            "checkpoints": [checkpoint("start", "s", None, 0), checkpoint("c1", "s", Some("r1"), 1),
                checkpoint("lib1", "lib", Some("r1"), 1),
                checkpoint("c2", "s", Some("undone"), 2)],
            "visibleTurnItems": [], "updatedAt": at}});
        app.load_offline_thread(&detail).unwrap();
        let message = Message {
            id: "u".into(),
            role: "user".into(),
            text: "Fix the bug".into(),
            run_id: Some("r3".into()),
            input_intent: Some("turn_start".into()),
            ..Default::default()
        };
        assert_eq!(
            app.rewind_checkpoint(&message),
            Some(("c1".into(), "s".into()))
        );
        // The first message goes back to the thread's start, and a turn whose
        // predecessor has no checkpoint goes nowhere.
        let of = |run: &str| Message {
            run_id: Some(run.into()),
            ..message.clone()
        };
        assert_eq!(
            app.rewind_checkpoint(&of("r1")),
            Some(("start".into(), "s".into()))
        );
        assert_eq!(app.rewind_checkpoint(&of("r4")), None);
        let steer = Message {
            input_intent: Some("steer".into()),
            ..message.clone()
        };
        assert_eq!(app.rewind_checkpoint(&steer), None);
        // Offline the rollback cannot go.
        app.request_rewind(&message);
        assert!(app.rewind.is_none());
        // Once it is over, the prompt comes back after the composer's text.
        app.composer = "Draft".into();
        app.rewind = Some(pending("r4", "Fix the bug"));
        app.rewind_done("cmd", None);
        app.follow_rewinds(&ctx);
        assert_eq!(app.composer, "Draft", "the turns still stand");
        app.load_offline_thread(&event(3, "run.updated", run("r4", 4, "rolled_back")))
            .unwrap();
        app.follow_rewinds(&ctx);
        assert_eq!(app.composer, "Draft\n\nFix the bug");
        assert!(app.rewind.is_none());
    }

    /// The rewind `cmd` of the thread `a`, just sent.
    fn pending(witness: &str, prompt: &str) -> Rewind {
        Rewind::Pending {
            command: "cmd".into(),
            thread: "a".into(),
            witness: witness.into(),
            prompt: prompt.into(),
        }
    }

    fn event(sequence: u64, kind: &str, payload: Value) -> Value {
        json!({"kind": "event", "sequence": sequence, "event": {"id": "e", "threadId": "a",
            "type": kind, "occurredAt": AT, "payload": payload}})
    }

    /// The message that started a run.
    fn prompt(run: &str) -> Message {
        Message {
            id: format!("prompt-{run}"),
            role: "user".into(),
            text: "Fix the bug".into(),
            run_id: Some(run.into()),
            input_intent: Some("turn_start".into()),
            ..Default::default()
        }
    }

    /// A thread as the server sends it, three turns in, on the provider thread `live`. The first
    /// turn's checkpoint is missing, as in a folder without Git; the second's snapshot failed.
    fn three_turns() -> serde_json::Value {
        let run = |n: u64| {
            json!({"id": format!("r{n}"), "threadId": "a", "ordinal": n,
            "status": "completed", "startedAt": AT, "activeAttemptId": format!("try{n}"),
            "providerThreadId": "live"})
        };
        let attempt = |n: u64| json!({"id": format!("try{n}"), "runId": format!("r{n}")});
        let turn = |n: u64| {
            json!({"id": format!("turn{n}"), "providerThreadId": "live",
            "runAttemptId": format!("try{n}"), "ordinal": n})
        };
        json!({
            "thread": {"activeProviderThreadId": "live", "worktreePath": "/work/tree",
                "modelSelection": {"instanceId": "codex", "model": "gpt"}},
            "runs": [run(1), run(2), run(3)],
            "attempts": [attempt(1), attempt(2), attempt(3)],
            "providerThreads": [{"id": "live", "providerSessionId": "session",
                "providerInstanceId": "codex", "firstRunOrdinal": 1}],
            "providerTurns": [turn(1), turn(2), turn(3)],
            "checkpointScopes": [{"id": "s", "cwd": "/work/tree"}],
            "checkpoints": [
                {"id": "start", "scopeId": "s", "runId": null, "ordinalWithinScope": 0,
                    "appRunOrdinal": null, "status": "missing", "files": []},
                {"id": "c1", "scopeId": "s", "runId": "r1", "ordinalWithinScope": 1,
                    "appRunOrdinal": 1, "status": "missing", "files": []},
                {"id": "c2", "scopeId": "s", "runId": "r2", "ordinalWithinScope": 2,
                    "appRunOrdinal": 2, "status": "error", "files": []}]})
    }

    fn target(projection: serde_json::Value, run: &str) -> Option<String> {
        let harness = open_thread(projection);
        let target = harness.state().rewind_checkpoint(&prompt(run));
        target.map(|(checkpoint, _)| checkpoint)
    }

    /// Inventory 1.6: the conversation goes back without a snapshot of the files.
    #[test]
    fn the_conversation_rewinds_without_a_ready_checkpoint() {
        assert_eq!(target(three_turns(), "r1").as_deref(), Some("start"));
        assert_eq!(target(three_turns(), "r2").as_deref(), Some("c1"));
        assert_eq!(target(three_turns(), "r3").as_deref(), Some("c2"));
        let mut discarded = three_turns();
        discarded["checkpoints"][1]["status"] = json!("stale");
        assert_eq!(target(discarded, "r2"), None);
    }

    /// Inventory 1.6: files are restored only where the server restores them.
    #[test]
    fn a_rewind_offers_the_files_only_where_the_server_restores_them() {
        let restores = |projection: serde_json::Value| {
            let mut harness = open_thread(projection);
            harness.state_mut().rewind = Some(Rewind::Confirm {
                thread: "a".into(),
                checkpoint: "c1".into(),
                scope: "s".into(),
                folder: TaskFolder::Known(Ok(None)),
                prompt: "Fix the bug".into(),
            });
            // egui measures a new area for a frame before it draws it.
            harness.run_steps(2);
            click_text(&mut harness, "Revert files too");
            matches!(harness.state().rewind, Some(Rewind::Pending { .. }))
        };
        let mut ready = three_turns();
        ready["checkpoints"][1]["status"] = json!("ready");
        assert!(restores(ready.clone()));
        assert!(!restores(three_turns()), "nothing was recorded");
        let mut conversation = ready.clone();
        conversation["checkpoints"][1]["conversationOnly"] = json!(true);
        assert!(!restores(conversation), "a place in the conversation alone");
        let mut shared = ready;
        shared["thread"]["worktreePath"] = json!(null);
        assert!(!restores(shared), "the project's own folder");
    }

    /// Inventory 1.6: the server says on the thread what became of the rewind it took.
    #[test]
    fn a_rewind_names_the_repositories_it_left_as_they_were() {
        let after = |outcome: serde_json::Value| {
            let mut harness = open_thread(three_turns());
            let app = harness.state_mut();
            app.rewind = Some(pending("r3", ""));
            app.rewind_done("cmd", None);
            let mut thread = three_turns()["thread"].clone();
            thread["id"] = json!("a");
            for (field, value) in outcome.as_object().unwrap() {
                thread[field] = value.clone();
            }
            app.load_offline_thread(&event(3, "thread.metadata-updated", thread))
                .unwrap();
            // Its last write, unless it failed.
            if outcome["rollbackFailure"].is_null() {
                let mut run = three_turns()["runs"][2].take();
                run["status"] = json!("rolled_back");
                app.load_offline_thread(&event(4, "run.updated", run))
                    .unwrap();
            }
            harness.run_steps(3);
            let texts = crate::ui::changed_files::tests::shown_texts(&harness);
            let texts: Vec<String> = texts.into_iter().map(|(text, _)| text).collect();
            texts.join("\n")
        };
        let title = "Some repositories were not rewound";
        let one = after(json!({"rollbackUnrestored":
            {"requestId": "cmd", "repositories": ["api"]}}));
        assert!(one.contains(title), "{one}");
        assert!(
            one.contains("api had no snapshot from before these turns, so it keeps the changes."),
            "{one}"
        );
        let two = after(json!({"rollbackUnrestored":
            {"requestId": "cmd", "repositories": ["api", "web"]}}));
        assert!(
            two.contains(
                "api, web had no snapshot from before these turns, so they keep the changes."
            ),
            "{two}"
        );
        let failed = after(json!({"rollbackFailure":
            {"requestId": "cmd", "message": "Could not rewind this thread."}}));
        assert!(failed.contains("Could not rewind this thread."), "{failed}");
        // Another client's rewind, nothing left behind, or nothing that can be read.
        for silent in [
            json!({"rollbackUnrestored": {"requestId": "other", "repositories": ["api"]}}),
            json!({"rollbackUnrestored": {"requestId": "cmd", "repositories": []}}),
            json!({"rollbackUnrestored": {"requestId": "cmd", "repositories": "api"}}),
            json!({"rollbackUnrestored": null, "rollbackFailure": null}),
            json!({}),
        ] {
            assert!(!after(silent.clone()).contains(title), "{silent}");
        }
    }

    /// The server sends the runs of a window of rows, and its older pages bring rows without
    /// their runs: once every page is loaded, a run that is not listed still came before.
    #[test]
    fn a_turn_after_runs_that_were_never_sent_does_not_rewind_the_whole_thread() {
        let mut late = three_turns();
        late["runs"] = json!([late["runs"][2]]);
        late["attempts"] = json!([late["attempts"][2]]);
        late["providerTurns"] = json!([late["providerTurns"][2]]);
        // The server always sends the thread's start when it is ready.
        late["checkpoints"] = json!([late["checkpoints"][0]]);
        late["checkpoints"][0]["status"] = json!("ready");
        let mut harness = open_thread(late.clone());
        let app = harness.state_mut();
        late["thread"]["id"] = json!("a");
        late["thread"]["projectId"] = json!("p");
        late["updatedAt"] = json!(AT);
        let window = json!({"kind": "snapshot", "snapshotSequence": 3, "historyCursor": "older",
            "hasMoreHistory": true, "projection": late});
        app.load_offline_thread(&window).unwrap();
        assert_eq!(app.rewind_checkpoint(&prompt("r3")), None, "still partial");
        let row = |n: u64| {
            json!({"position": n, "visibility": "local", "sourceThreadId": "a",
            "sourceItemId": format!("i{n}"), "item": {"id": format!("i{n}"), "threadId": "a",
                "runId": format!("r{n}"), "ordinal": n, "status": "completed",
                "type": "user_message", "messageId": format!("prompt-r{n}"), "text": "earlier",
                "inputIntent": "turn_start"}})
        };
        let page = json!({"items": [row(1), row(2)], "nextCursor": null, "hasMoreHistory": false});
        app.state.history_page("a", "older", &page, true).unwrap();
        let detail = app.current_detail().unwrap();
        assert!(!detail.history.partial());
        assert_eq!((detail.visible.len(), detail.runs.len()), (2, 1));
        let target = app.rewind_checkpoint(&prompt("r3"));
        assert_eq!(target, None, "turns 1 and 2 would be lost");
    }
}
