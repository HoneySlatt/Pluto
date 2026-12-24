//! Edit from here (`MessagesTimeline.tsx`'s `RevertUserMessageButton`,
//! `ChatView.tsx`'s `onRevertToTurnCount` and its "Edit from here?" dialog,
//! `deriveRevertTurnCountByUserMessageId`): a user message that started a
//! turn rewinds the thread to before it (`checkpoint.rollback`), keeping the
//! workspace's changes or, where the server restores files, undoing them
//! too. Its prompt returns to the composer once the server took the
//! rollback, and the thread later says what became of it.
//!
//! Not ported: the message's attachments returning to the composer, and
//! "Revert repositories too", for a task folder whose project folder has no
//! snapshot.

use eframe::egui::{
    self, Color32, CornerRadius, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};
use serde_json::json;

use crate::app::App;
use crate::protocol::NO_RECEIPT;
use crate::theme::{self, Weight, font};
use crate::timeline::Message;
use crate::ui::toasts::{Kind, Toast};
use crate::ui::widgets;

mod targets;

/// Why "Revert files too" is out of reach (`restores_files`); T3 leaves it unsaid.
const FILES_STAY: &str = "The files stay as they are: they can go back only in a worktree of the \
                          thread's own, to a turn whose files were recorded.";

/// A rewind asked for, on its way, then taken by the server.
pub(crate) enum Rewind {
    Confirm {
        thread: String,
        checkpoint: String,
        scope: String,
        text: String,
    },
    Pending {
        command: String,
        thread: String,
        text: String,
    },
    /// The server took it and writes the outcome on the thread, which it names by the command.
    Settling { command: String, thread: String },
}

impl Rewind {
    fn thread(&self) -> &str {
        match self {
            Rewind::Confirm { thread, .. }
            | Rewind::Pending { thread, .. }
            | Rewind::Settling { thread, .. } => thread,
        }
    }

    /// The server answered, or never will: the thread says what became of it. Gives the prompt
    /// back.
    fn settle(&mut self) -> Option<String> {
        let Rewind::Pending {
            command,
            thread,
            text,
        } = self
        else {
            return None;
        };
        let text = std::mem::take(text);
        *self = Rewind::Settling {
            command: std::mem::take(command),
            thread: std::mem::take(thread),
        };
        Some(text)
    }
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

    /// Whether the open thread's files can go back to a checkpoint with its conversation. The
    /// server refuses it in a folder that other threads share.
    fn restores_files(&self, checkpoint: &str, scope: &str) -> bool {
        self.current_thread()
            .is_some_and(|thread| thread.worktree_path.is_some())
            && self.current_detail().is_some_and(|detail| {
                detail
                    .checkpoints
                    .iter()
                    .any(|c| c.id == checkpoint && c.scope_id == scope && targets::holds_files(c))
            })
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
        self.rewind = Some(Rewind::Confirm {
            thread: thread.id.clone(),
            checkpoint,
            scope,
            text: message.text.clone(),
        });
    }

    fn rewinds(&self) -> impl Iterator<Item = &Rewind> {
        self.rewind.iter().chain(&self.other_rewinds)
    }

    /// The server took a command, refused it, or did not say in time: a rewind on its way ends.
    /// Whether its prompt is back.
    pub(crate) fn rewind_done(&mut self, command: &str, error: Option<&str>) -> bool {
        let mut rewinds = self.rewind.iter_mut().chain(&mut self.other_rewinds);
        let Some(rewind) = rewinds.find(
            |rewind| matches!(rewind, Rewind::Pending { command: sent, .. } if sent == command),
        ) else {
            return false;
        };
        let Some(text) = rewind.settle() else {
            return false;
        };
        let thread = rewind.thread().to_owned();
        if error.is_some_and(|error| error != NO_RECEIPT) {
            self.forget_rewind_of(&thread);
            return false;
        }
        self.return_rewound_prompt(&thread, text)
    }

    /// Whether there was a prompt to return.
    fn return_rewound_prompt(&mut self, thread: &str, text: String) -> bool {
        if text.trim().is_empty() {
            return false;
        }
        let prompt = crate::ui::drafts::ComposerDraft {
            text,
            ..Default::default()
        };
        self.return_to_composer(thread, prompt);
        true
    }

    /// The connection dropped: no receipt will come for the rewinds on their way. Each prompt
    /// returns, and the thread tells whether the server took it. Gives their threads.
    pub(crate) fn rewinds_lost(&mut self) -> Vec<String> {
        let rewinds = self.rewind.iter_mut().chain(&mut self.other_rewinds);
        let lost: Vec<_> = rewinds
            .filter_map(|rewind| Some((rewind.settle()?, rewind.thread().to_owned())))
            .collect();
        lost.into_iter()
            .map(|(text, thread)| {
                self.return_rewound_prompt(&thread, text);
                thread
            })
            .collect()
    }

    /// Another server: its threads were not rewound.
    pub(crate) fn forget_rewinds(&mut self) {
        self.rewind = None;
        self.other_rewinds.clear();
    }

    /// Nothing more is expected of the rewind the server took in `thread`.
    fn forget_rewind_of(&mut self, thread: &str) {
        let ended =
            |rewind: &Rewind| matches!(rewind, Rewind::Settling { thread: of, .. } if of == thread);
        self.rewind.take_if(|rewind| ended(rewind));
        self.other_rewinds.retain(|rewind| !ended(rewind));
    }

    /// Whether a rewind of the open thread is on its way (its buttons wait).
    pub(crate) fn rewinding(&self) -> bool {
        let open = self.selected.as_deref();
        open.is_some_and(|open| self.rewind_on_its_way(open))
    }

    pub(crate) fn rewind_on_its_way(&self, thread: &str) -> bool {
        self.rewinds()
            .any(|rewind| matches!(rewind, Rewind::Pending { thread: of, .. } if of == thread))
    }

    /// Tells what became of the rewind the server took, once its thread says so
    /// (`waitForRevertedMessage`): it failed, or it left repositories as they were.
    fn rewind_outcome(&mut self, ctx: &egui::Context) {
        let open = self.selected.as_deref();
        let Some(command) = self.rewinds().find_map(|rewind| match rewind {
            Rewind::Settling { command, thread } if open == Some(thread.as_str()) => Some(command),
            _ => None,
        }) else {
            return;
        };
        let Some(detail) = self.current_detail() else {
            return;
        };
        let outcome = |field: &str| {
            Some(&detail.thread[field]).filter(|outcome| outcome["requestId"] == command.as_str())
        };
        let toast = if let Some(failure) = outcome("rollbackFailure") {
            let message = failure["message"].as_str();
            Toast::new(
                Kind::Error,
                message.unwrap_or("Could not rewind this thread."),
            )
        } else if let Some(unrestored) = outcome("rollbackUnrestored") {
            let repositories: Vec<&str> = unrestored["repositories"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|name| name.as_str())
                .collect();
            if repositories.is_empty() {
                self.forget_rewind_of(detail.id());
                return;
            }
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
        } else {
            return;
        };
        self.forget_rewind_of(detail.id());
        self.toasts.add(toast);
        // This frame's toasts are drawn already.
        ctx.request_repaint();
    }

    /// "Edit from here?": Cancel, Revert files too, Revert and keep changes.
    pub(crate) fn rewind_dialog(&mut self, ui: &mut Ui, screen: Rect) {
        self.rewind_outcome(ui.ctx());
        let Some(Rewind::Confirm {
            checkpoint, scope, ..
        }) = &self.rewind
        else {
            return;
        };
        let restores_files = self.restores_files(checkpoint, scope);
        let mut decision: Option<Option<bool>> = None;
        egui::Area::new(ui.id().with("rewind-dialog"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ui.ctx(), |ui| {
                let (backdrop, _) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter()
                    .rect_filled(backdrop, 0.0, Color32::from_black_alpha(140));
                let width = 460.0;
                let title = widgets::galley(
                    ui,
                    "Edit from here?",
                    font(16.0, Weight::SemiBold),
                    theme::foreground(),
                    24.0,
                    width - 48.0,
                );
                let message = widgets::galley(
                    ui,
                    "Rewind chat to before this message. Your prompt and attachments return to the \
                     composer. “Revert files too” also undoes your own edits.",
                    font(14.0, Weight::Regular),
                    theme::muted_foreground(),
                    20.0,
                    width - 48.0,
                );
                let height = 24.0 + title.size().y + 8.0 + message.size().y + 24.0 + 32.0 + 24.0;
                let dialog = Rect::from_center_size(backdrop.center(), Vec2::new(width, height));
                ui.painter().rect(
                    dialog,
                    CornerRadius::same(14),
                    theme::card(),
                    Stroke::new(1.0, theme::input()),
                    StrokeKind::Inside,
                );
                let title_height = title.size().y;
                ui.painter().galley(
                    dialog.min + Vec2::new(24.0, 24.0),
                    title,
                    theme::foreground(),
                );
                ui.painter().galley(
                    dialog.min + Vec2::new(24.0, 24.0 + title_height + 8.0),
                    message,
                    theme::muted_foreground(),
                );
                // From the right: the primary keep, the destructive revert,
                // then Cancel.
                let label_font = font(14.0, Weight::Medium);
                let mut right = dialog.right() - 24.0;
                let top = dialog.bottom() - 24.0 - 32.0;
                for (index, label) in ["Revert and keep changes", "Revert files too", "Cancel"]
                    .into_iter()
                    .enumerate()
                {
                    let button_width =
                        (widgets::text_width(ui, label, label_font.clone()) + 24.0).ceil();
                    let rect = Rect::from_min_size(
                        Pos2::new(right - button_width, top),
                        Vec2::new(button_width, 32.0),
                    );
                    let enabled = index != 1 || restores_files;
                    let sense = if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    };
                    let mut response = ui.interact(rect, ui.id().with(("rewind", index)), sense);
                    if !enabled {
                        response = response.on_hover_text(FILES_STAY);
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label)
                    });
                    let destructive = Color32::from_rgb(251, 65, 74);
                    let (fill, color, stroke) = match index {
                        0 => (
                            if response.hovered() {
                                theme::primary_hover()
                            } else {
                                theme::primary()
                            },
                            theme::primary_foreground(),
                            Stroke::NONE,
                        ),
                        1 if !enabled => (
                            theme::alpha(destructive, 0.9 * 0.64),
                            theme::alpha(Color32::WHITE, 0.64),
                            Stroke::NONE,
                        ),
                        1 => (
                            if response.hovered() {
                                destructive
                            } else {
                                theme::alpha(destructive, 0.9)
                            },
                            Color32::WHITE,
                            Stroke::NONE,
                        ),
                        _ => (
                            if response.hovered() {
                                theme::overlay(0.06)
                            } else {
                                theme::control_surface()
                            },
                            theme::foreground(),
                            Stroke::new(1.0, theme::input()),
                        ),
                    };
                    ui.painter().rect(
                        rect,
                        CornerRadius::same(8),
                        fill,
                        stroke,
                        StrokeKind::Inside,
                    );
                    widgets::text_in(
                        ui,
                        Rect::from_min_max(rect.min + Vec2::new(12.0, 0.0), rect.max),
                        label,
                        label_font.clone(),
                        color,
                    );
                    if response.clicked() {
                        decision = Some(match index {
                            0 => Some(false),
                            1 => Some(true),
                            _ => None,
                        });
                    }
                    right = rect.left() - 8.0;
                }
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    decision = Some(None);
                }
            });
        let Some(decision) = decision else {
            return;
        };
        let Some(Rewind::Confirm {
            thread,
            checkpoint,
            scope,
            text,
        }) = self.rewind.take()
        else {
            return;
        };
        let Some(restore_files) = decision else {
            return;
        };
        let command_id = uuid::Uuid::new_v4().to_string();
        self.dispatch(json!({
            "type": "checkpoint.rollback",
            "commandId": command_id,
            "threadId": thread,
            "scopeId": scope,
            "checkpointId": checkpoint,
            "restoreFiles": restore_files,
        }));
        self.rewind = Some(Rewind::Pending {
            command: command_id,
            thread,
            text,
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
        // The server took it: the prompt comes back after the composer's text.
        app.composer = "Draft".into();
        app.rewind = Some(Rewind::Pending {
            command: "cmd".into(),
            thread: "a".into(),
            text: "Fix the bug".into(),
        });
        app.rewind_done("cmd", None);
        assert_eq!(app.composer, "Draft\n\nFix the bug");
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
                text: "Fix the bug".into(),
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
            app.rewind = Some(Rewind::Pending {
                command: "cmd".into(),
                thread: "a".into(),
                text: String::new(),
            });
            app.rewind_done("cmd", None);
            let mut thread = three_turns()["thread"].clone();
            thread["id"] = json!("a");
            for (field, value) in outcome.as_object().unwrap() {
                thread[field] = value.clone();
            }
            let event = json!({"kind": "event", "sequence": 3, "event": {"id": "e", "threadId": "a",
                "type": "thread.metadata-updated", "occurredAt": AT, "payload": thread}});
            app.load_offline_thread(&event).unwrap();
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
        let files = target.as_ref().map(|(c, s)| app.restores_files(c, s));
        assert_eq!((target, files), (None, None), "turns 1 and 2 would be lost");
    }

    /// The prompt of a rewind belongs to its thread, wherever the user went meanwhile.
    #[test]
    fn a_prompt_returns_to_its_thread_while_another_is_open() {
        let mut harness = open_thread(three_turns());
        let app = harness.state_mut();
        app.composer = "a's draft".into();
        app.rewind = Some(Rewind::Pending {
            command: "cmd".into(),
            thread: "a".into(),
            text: "Fix the bug".into(),
        });
        app.select_thread(Some("b".into()));
        app.composer = "b's draft".into();
        app.rewind_done("cmd", None);
        assert_eq!(app.composer, "b's draft");
        app.select_thread(Some("a".into()));
        assert_eq!(app.composer, "a's draft\n\nFix the bug");
        app.select_thread(Some("b".into()));
        assert_eq!(app.composer, "b's draft");
    }
}
