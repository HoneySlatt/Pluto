//! The worktree setup card (`WorktreeSetupCard.tsx`, ChatView's
//! `subscribeWorktreeSetup`): while a new worktree is made, its stages
//! (fetch, checkout, submodules, setup script, agent) with their times, the
//! script's last lines, Details (branch, base, path, script), Open terminal
//! and Cancel; failed or cancelled, it stays under the send, and Work locally
//! sends the message again in a new thread, without the worktree and with
//! files of its own. The working row reads "Setting up worktree…" meanwhile,
//! and a send waits.
//!
//! Upstream offers Work locally while the setup runs, to a draft that it
//! cancels and sends again as another thread. Here it is offered once the
//! setup is over, and the thread it leaves is kept as it is.
//!
//! Not ported: the background chip with its popover once the agent took over.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use serde_json::json;

use crate::app::{App, not_done};
use crate::commands::rename_attachment;
use crate::model::{Detail, Run, Thread};
use crate::protocol::{NO_RECEIPT, THREAD_ID_TAKEN};
use crate::theme::{self, Weight, font};
use crate::timeline::{self, Row};
use crate::ui::attachments::{ComposerFile, FileSource, sent_file};
use crate::ui::composer::TurnSend;
use crate::ui::settings_parts::show_focus;
use crate::ui::toasts::Kind;
use crate::ui::{request_wait, widgets};
use crate::worktree_setup::{WorktreeSetup, local_thread, stage_label, unsent, visible};

const STAGE: f32 = 28.0;
const TAIL_LINE: f32 = 17.875;
const TAIL: f32 = 4.0 * TAIL_LINE + 12.0 + 2.0;
const DESTRUCTIVE_FOREGROUND: Color32 = Color32::from_rgb(255, 100, 103);
const GONE: &str = "This thread is no longer available";

/// The message of a run whose worktree could not be made, once the owner chose what becomes of it.
#[derive(Default)]
pub(crate) struct Resent {
    /// The thread that it was written in.
    from: String,
    /// How many times the server refused it in a thread without a worktree.
    attempt: u32,
    state: ResentState,
}

impl Resent {
    /// The file on its way is uploaded: the message names `upload` in its place.
    fn uploaded(&mut self, upload: &str) {
        let ResentState::Leaving(leaving) = &mut self.state else {
            return;
        };
        let file = leaving.files.pop_front();
        if let Some(file) = file
            && let FileSource::Sent { attachment, .. } = &file.source
            && let Some(launch) = &mut leaving.launch
        {
            let message = &mut launch.message["initialMessage"];
            rename_attachment(message, attachment, upload, file.kind());
        }
        leaving.uploads.push(upload.to_owned());
    }

    /// The file that is being uploaded again for it.
    pub(crate) fn file(&mut self) -> Option<&mut ComposerFile> {
        match &mut self.state {
            ResentState::Leaving(leaving) => leaving.files.front_mut(),
            _ => None,
        }
    }
}

/// A message on its way: its files first, then itself.
struct Leaving {
    /// None once it left.
    launch: Option<TurnSend>,
    /// The files that it still waits for, uploaded one after another: no two are in memory.
    files: VecDeque<ComposerFile>,
    /// The uploads that it names. The server copies them for the new thread.
    uploads: Vec<String>,
}

#[derive(Default)]
enum ResentState {
    /// Nothing is on its way, or it may not have arrived.
    #[default]
    Here,
    /// On its way to its new thread.
    Leaving(Box<Leaving>),
    WentOn,
    /// The setup is tried again, by this command. Until the run that ended at `ended` says so, it
    /// looks as before.
    Retried {
        command: String,
        ended: Option<String>,
    },
}

/// What can be done of such a message: its setup tried again, or sent without a worktree.
#[derive(Debug, PartialEq)]
pub(crate) enum Stranded {
    Free,
    /// Its setup is tried again.
    Waits,
    /// It is on its way to its new thread.
    Leaves,
    /// It went on in this thread.
    WentOn(String),
}

fn ended_badly(setup: &WorktreeSetup) -> bool {
    matches!(setup.phase.as_str(), "failed" | "cancelled")
}

fn tail_shown(setup: &WorktreeSetup, stage: &crate::worktree_setup::Stage) -> bool {
    stage.id == "setup-script"
        && ((stage.status == "running" && !stage.tail.is_empty()) || stage.status == "failed")
        && setup.phase != "cancelled"
}

/// The card's height, for the timeline's estimate.
pub(crate) fn card_height(setup: &WorktreeSetup, embedded: bool, details: bool) -> f32 {
    let running = setup.phase == "running";
    if embedded && !running {
        return STAGE + 8.0;
    }
    let header = if !running && setup.phase != "done" {
        37.0 + 6.0
    } else {
        0.0
    };
    let stages: f32 = setup
        .stages
        .iter()
        .map(|s| {
            STAGE
                + if tail_shown(setup, s) {
                    TAIL + 4.0
                } else {
                    0.0
                }
        })
        .sum();
    let error = if setup.phase == "failed" && setup.error.is_some() {
        4.0 + 16.0
    } else {
        0.0
    };
    let rows = [
        setup.branch.is_some(),
        setup.base_ref.is_some(),
        setup.worktree_path.is_some(),
        setup.setup_script.is_some(),
    ]
    .iter()
    .filter(|v| **v)
    .count() as f32;
    let details = if details {
        4.0 + rows * 18.0 + 6.0
    } else {
        0.0
    };
    header + stages + error + details + 2.0 + 24.0 + 8.0
}

fn elapsed(
    start: Option<&str>,
    end: Option<&str>,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<String> {
    let start = timeline::parse_time(start?)?;
    let end = end.and_then(timeline::parse_time).unwrap_or(now);
    let ms = (end - start).num_milliseconds().max(0);
    Some(timeline::format_duration((ms / 1000) * 1000))
}

impl App {
    /// `subscribeWorktreeSetup` for each thread on screen, the main one and
    /// the panel's, when it works in a worktree or prepares one.
    pub(crate) fn watch_worktree_setups(&mut self) {
        let main = self.current_thread();
        let beside = self.thread_beside();
        for thread in main.into_iter().chain(beside) {
            self.watch_worktree_setup(&thread);
        }
    }

    fn watch_worktree_setup(&mut self, thread: &Thread) {
        if !self.connected() || self.worktree_streams.contains(&thread.id) {
            return;
        }
        let preparing = thread
            .latest_run
            .as_ref()
            .is_some_and(|r| r.status == "preparing");
        if thread.worktree_path.is_none() && !preparing {
            return;
        }
        self.worktree_streams.insert(thread.id.clone());
        self.send(crate::protocol::Action::Stream {
            key: format!("worktree-setup:{}", thread.id),
            method: "subscribeWorktreeSetup",
            payload: json!({"threadId": thread.id}),
        });
    }

    /// A snapshot (held through a later `null`, the newer sequence wins).
    pub(crate) fn worktree_setup_result(
        &mut self,
        key: &str,
        result: &Result<serde_json::Value, String>,
    ) -> bool {
        if key == "worktree-cancel" {
            return true;
        }
        let Some(thread) = key.strip_prefix("worktree-setup:") else {
            return false;
        };
        match result {
            Ok(value) if !value.is_null() => {
                if let Ok(snapshot) = serde_json::from_value::<WorktreeSetup>(value.clone())
                    && self
                        .worktree_setups
                        .get(thread)
                        .is_none_or(|held| snapshot.sequence >= held.sequence)
                {
                    self.worktree_setups.insert(thread.to_owned(), snapshot);
                }
            }
            Ok(_) => {}
            Err(_) => {
                self.worktree_streams.remove(thread);
            }
        }
        true
    }

    /// `resolveVisibleWorktreeSetup` for `thread`. The card of a message that went on elsewhere
    /// stays to say so, whatever was sent since, and though the server forgets a setup soon after
    /// its end.
    fn visible_worktree_setup(
        &self,
        thread: &Thread,
        detail: &Detail,
    ) -> Option<Cow<'_, WorktreeSetup>> {
        let held = self.worktree_setups.get(&thread.id);
        if let Some(left) = unsent(detail)
            && matches!(self.stranded(left.run), Stranded::WentOn(_))
        {
            let ended = held.filter(|setup| ended_badly(setup));
            return Some(ended.map_or_else(|| Cow::Owned(left.setup()), Cow::Borrowed));
        }
        let turn_started = thread
            .latest_run
            .as_ref()
            .is_some_and(|r| r.started_at.is_some());
        let users = detail
            .visible
            .iter()
            .filter(|v| v.item.kind == "user_message")
            .count();
        let shown = held.filter(|setup| visible(setup, turn_started, users > 1));
        shown.map(Cow::Borrowed)
    }

    /// `isPreparingWorktree`: the run prepares, or the setup runs before
    /// the agent started.
    pub(crate) fn preparing_worktree(&self) -> bool {
        let Some(thread) = self.current_thread() else {
            return false;
        };
        thread
            .latest_run
            .as_ref()
            .is_some_and(|r| r.status == "preparing")
            || self
                .worktree_setups
                .get(&thread.id)
                .is_some_and(|s| s.phase == "running" && !s.agent_started())
    }

    /// The send waits while the setup runs and the agent has not started.
    pub(crate) fn worktree_send_block(&self) -> Option<&'static str> {
        let thread = self.current_thread()?;
        self.worktree_setups
            .get(&thread.id)
            .filter(|s| s.phase == "running" && !s.agent_started())
            .map(|_| "Preparing worktree")
    }

    /// What can be done of the message of `run`, whose worktree could not be made. The list of
    /// threads says that it went on, after a restart and from another client too.
    pub(crate) fn stranded(&self, run: &Run) -> Stranded {
        let there = local_thread(&run.id);
        let listed = self.listed_thread(&there).is_some();
        match self.resent.get(&run.id).map(|resent| &resent.state) {
            Some(ResentState::WentOn) => Stranded::WentOn(there),
            _ if listed => Stranded::WentOn(there),
            Some(ResentState::Leaving(_)) => Stranded::Leaves,
            Some(ResentState::Retried { ended, .. }) if *ended == run.completed_at => {
                Stranded::Waits
            }
            _ => Stranded::Free,
        }
    }

    /// What the card of `setup` can say of its message, if one was left behind.
    fn left_by(&self, setup: &WorktreeSetup) -> Option<Stranded> {
        if !ended_badly(setup) {
            return None;
        }
        self.listed_thread(&setup.thread_id)?;
        let detail = self.open_detail(&setup.thread_id)?;
        unsent(&detail).map(|left| self.stranded(left.run))
    }

    /// Sends the message of the thread `id` again, in a new thread without a worktree, which gets
    /// files of its own: the server deletes a file with any thread that names it. What is in the
    /// composer stays there.
    fn work_locally(&mut self, id: &str) {
        let (Some(thread), Some(detail)) = (self.listed_thread(id).cloned(), self.open_detail(id))
        else {
            return;
        };
        let Some(left) = unsent(&detail) else {
            return;
        };
        if self.stranded(left.run) != Stranded::Free || !self.may_send_to(id) {
            return;
        }
        let attempt = self.resent.get(&left.run.id).map_or(0, |r| r.attempt);
        let send = TurnSend {
            thread_id: local_thread(&left.run.id),
            before: Vec::new(),
            message: left.launch(&thread, attempt),
            launch: true,
            uploads: Vec::new(),
            redirect: None,
        };
        // Before its files go up for nothing.
        if !self.may_leave(&send) {
            return;
        }
        let attachments = send.message["initialMessage"]["attachments"].as_array();
        let files = attachments.into_iter().flatten().filter_map(sent_file);
        let files = match files.collect::<Result<_, _>>() {
            Ok(files) => files,
            Err(refusal) => {
                self.refused(not_done("Message not sent", &refusal), false);
                return;
            }
        };
        let leaving = Leaving {
            launch: Some(send),
            files,
            uploads: Vec::new(),
        };
        let resent = Resent {
            from: id.to_owned(),
            attempt,
            state: ResentState::Leaving(Box::new(leaving)),
        };
        self.resent.insert(left.run.id.clone(), resent);
        self.go_on(&left.run.id);
    }

    /// The next step of the message of `run` that leaves: its next file goes up, or itself.
    fn go_on(&mut self, run: &str) {
        // It arrived before the connection dropped, or another client sent it meanwhile.
        if self.listed_thread(&local_thread(run)).is_some() {
            self.stays(run);
            self.went_on(run, true);
            return;
        }
        let state = self.resent.get_mut(run).map(|resent| &mut resent.state);
        let Some(ResentState::Leaving(leaving)) = state else {
            return;
        };
        if let Some(file) = leaving.files.front() {
            let (key, method, payload) = file.next_request();
            self.send_request(key, method, payload);
        } else if let Some(send) = leaving.launch.take()
            && !self.start_turn(send)
        {
            self.stays(run);
        }
    }

    /// The file `id` was uploaded again, or why it was not: the message that leaves with it goes
    /// on, or stays. False for a file that is a composer's.
    pub(crate) fn leaving_file_uploaded(
        &mut self,
        id: &str,
        result: &Result<String, String>,
    ) -> bool {
        let mut resent = self.resent.iter_mut();
        let found = resent.find_map(|(run, resent)| {
            let holds = resent.file()?.id == id;
            holds.then(|| (run.clone(), resent))
        });
        let Some((run, resent)) = found else {
            return false;
        };
        let from = Some(resent.from.clone());
        match result {
            Ok(upload) => {
                resent.uploaded(upload);
                self.on_behalf_of(from, |app| app.go_on(&run));
            }
            Err(why) => self.on_behalf_of(from, |app| app.not_copied(&run, why)),
        }
        true
    }

    /// The message of `run` stays, for want of the file that was being uploaded.
    fn not_copied(&mut self, run: &str, why: &str) {
        let file = self.resent.get_mut(run).and_then(Resent::file);
        let Some(name) = file.map(|file| file.name.clone()) else {
            return;
        };
        self.stays(run);
        // `NO_RECEIPT` speaks of a message that may have arrived. This one did not leave.
        let why = match why {
            NO_RECEIPT => "The server did not answer in time.",
            why => why,
        };
        let refusal = format!("'{name}' could not be copied: {why}");
        self.refused(not_done("Message not sent", &refusal), false);
    }

    /// The message of `run` can be sent again, and what was uploaded for it is of no use.
    fn stays(&mut self, run: &str) {
        let Some(resent) = self.resent.get_mut(run) else {
            return;
        };
        if let ResentState::Leaving(leaving) = std::mem::take(&mut resent.state) {
            for upload in &leaving.uploads {
                self.delete_upload(upload);
            }
        }
    }

    /// The answer to a message sent again without its worktree: its new thread opens in place of
    /// its own, or the button is back. False for another key.
    pub(crate) fn work_locally_result(
        &mut self,
        key: &str,
        result: &Result<serde_json::Value, String>,
    ) -> bool {
        let Some(to) = key.strip_prefix("launch:") else {
            return false;
        };
        let mut runs = self.resent.keys();
        let Some(run) = runs.find(|run| local_thread(run) == to).cloned() else {
            return false;
        };
        let refusal = result.as_ref().err().map(String::as_str);
        if refusal.is_some() {
            self.stays(&run);
        }
        match refusal {
            Some(refusal) if refusal != THREAD_ID_TAKEN => {
                // Without an answer the server may have it: the same command again.
                if refusal != NO_RECEIPT
                    && let Some(resent) = self.resent.get_mut(&run)
                {
                    resent.attempt += 1;
                }
                self.refused(not_done("Message not sent", refusal), false);
            }
            taken => self.went_on(&run, taken.is_some()),
        }
        true
    }

    /// The message of `run` is in its new thread, which opens in place of its own. If it was there
    /// `before`, it may have been deleted since.
    fn went_on(&mut self, run: &str, before: bool) {
        let Some(resent) = self.resent.get_mut(run) else {
            return;
        };
        resent.state = ResentState::WentOn;
        let from = resent.from.clone();
        let to = local_thread(run);
        let to = to.as_str();
        if before && self.listed_thread(to).is_none() {
            self.notify(Kind::Info, GONE);
            return;
        }
        let main = self.selected.as_deref();
        let beside = self.panel_thread();
        if main == Some(to) || beside.as_deref() == Some(to) {
            return;
        }
        let covered = self.page.is_some() || self.settings_page.is_some();
        if beside.as_deref() == Some(from.as_str()) {
            self.show_thread_tab(to);
        } else if main == Some(from.as_str()) && !covered {
            self.select_thread(Some(to.to_owned()));
        } else {
            self.started_in_background(to);
        }
    }

    /// Opens the thread `to` where the one being drawn is.
    fn open_in_place(&mut self, to: &str) {
        if self.listed_thread(to).is_none() {
            self.notify(Kind::Info, GONE);
        } else if self.in_panel() && self.main_thread_id().is_some_and(|main| main != to) {
            self.show_thread_tab(to);
        } else {
            self.select_thread(Some(to.to_owned()));
        }
    }

    /// The setup of `run` is tried again by `command`.
    pub(crate) fn setup_retried(&mut self, run: &Run, command: String) {
        let resent = self.resent.entry(run.id.clone()).or_default();
        resent.state = ResentState::Retried {
            command,
            ended: run.completed_at.clone(),
        };
    }

    /// The server refused the command `id`: a setup that it was to try again is as it was.
    pub(crate) fn setup_retry_refused(&mut self, id: &str) {
        for resent in self.resent.values_mut() {
            if matches!(&resent.state, ResentState::Retried { command, .. } if command == id) {
                resent.state = ResentState::Here;
            }
        }
    }

    /// The connection dropped. A message whose files were on their way stays, and says so. One
    /// that left goes again by itself.
    pub(crate) fn work_locally_lost(&mut self) {
        let resent = self.resent.iter();
        let resent = resent.filter(|(run, resent)| {
            !matches!(resent.state, ResentState::WentOn)
                && !self.message_goes_on(&format!("launch:{}", local_thread(run)))
        });
        let runs: Vec<_> = resent
            .map(|(run, resent)| (run.clone(), resent.from.clone()))
            .collect();
        for (run, from) in runs {
            self.on_behalf_of(Some(from), |app| {
                app.not_copied(&run, "The connection dropped.");
                app.stays(&run);
            });
        }
    }

    /// The rows with the setup card in its place.
    pub(crate) fn with_worktree_setup(
        &self,
        rows: Arc<Vec<Row>>,
        thread: &Thread,
        detail: &Detail,
    ) -> Arc<Vec<Row>> {
        let Some(setup) = self.visible_worktree_setup(thread, detail) else {
            return rows;
        };
        let mut rows = (*rows).clone();
        let run_started = thread
            .latest_run
            .as_ref()
            .is_some_and(|r| r.started_at.is_some());
        crate::worktree_setup::insert_row(&mut rows, &setup, run_started);
        Arc::new(rows)
    }

    /// Opens `thread`'s drawer on the terminal `id` (`storeEnsureTerminal`).
    fn open_terminal_by_id(&mut self, thread: &str, id: &str) {
        self.open_terminal_drawer(thread);
        if let Some(drawer) = self.drawers.get_mut(thread) {
            if !drawer.groups.iter().any(|g| g.ids.iter().any(|t| t == id)) {
                drawer.groups.push(crate::ui::terminal_drawer::Group {
                    ids: vec![id.to_owned()],
                    vertical: false,
                });
            }
            drawer.active = id.to_owned();
        }
        self.focus_drawer(thread);
    }

    /// The card.
    pub(crate) fn worktree_setup_row(
        &mut self,
        ui: &mut Ui,
        setup: &WorktreeSetup,
        embedded: bool,
        width: f32,
    ) {
        let running = setup.phase == "running";
        let failed_stage = setup.any_failed();
        let header = match setup.phase.as_str() {
            "running" => "Setting up worktree…".to_owned(),
            "done" if failed_stage => "Worktree ready, setup script failed".into(),
            "done" => "Worktree ready".into(),
            "failed" => "Worktree setup failed".into(),
            _ => "Worktree setup cancelled".into(),
        };
        let total = elapsed(Some(&setup.started_at), setup.ended_at.as_deref(), self.now);
        if running {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        }
        let muted = theme::muted_foreground();
        let small = font(12.0, Weight::Regular);
        // Collapsed once the agent took over: one row.
        if embedded && !running {
            let failed = ended_badly(setup)
                || setup
                    .stages
                    .iter()
                    .any(|s| s.id == "setup-script" && s.status == "failed");
            let (row, _) = ui.allocate_exact_size(Vec2::new(width, STAGE), Sense::hover());
            self.stage_line(
                ui,
                row,
                if failed { "x" } else { "check" },
                &header,
                theme::secondary_label(),
                total.as_deref(),
                false,
            );
            ui.add_space(8.0);
            return;
        }
        if !running && setup.phase != "done" {
            let (row, _) = ui.allocate_exact_size(Vec2::new(width, 37.0), Sense::hover());
            ui.painter().rect_filled(
                Rect::from_min_max(Pos2::new(row.left(), row.bottom() - 1.0), row.max),
                0.0,
                theme::alpha(theme::border(), 0.6),
            );
            let tone = if setup.phase == "failed" {
                DESTRUCTIVE_FOREGROUND
            } else {
                muted
            };
            let line =
                Rect::from_min_size(row.min + Vec2::new(4.0, 4.0), Vec2::new(width - 8.0, 24.0));
            let mut right = line.right();
            if let Some(total) = &total {
                let w = widgets::tabular_width(ui, total, small.clone());
                widgets::tabular_text(
                    ui,
                    Pos2::new(right - w, line.center().y - 8.0),
                    total,
                    small.clone(),
                    muted,
                    16.0,
                );
                right -= w + 8.0;
            }
            widgets::text_in(
                ui,
                Rect::from_min_max(line.min, Pos2::new(right, line.bottom())),
                &header,
                font(14.0, Weight::Regular),
                tone,
            );
            ui.add_space(6.0);
        }
        for stage in &setup.stages {
            let label = match (&setup.setup_script, stage.id.as_str()) {
                (Some(script), "setup-script") if !script.name.trim().is_empty() => {
                    script.name.clone()
                }
                _ => stage_label(&stage.id).to_owned(),
            };
            let (icon, tone) = match stage.status.as_str() {
                "done" => ("check", theme::secondary_label()),
                "running" => ("spinner", theme::secondary_label()),
                "failed" => ("x", DESTRUCTIVE_FOREGROUND),
                "warning" => ("circle-alert", theme::warning_foreground()),
                "skipped" => ("minus", theme::secondary_label()),
                _ => ("circle", theme::alpha(theme::secondary_label(), 0.4)),
            };
            let mut trailing: Vec<String> = Vec::new();
            match stage.status.as_str() {
                "pending" => {}
                "skipped" => {
                    trailing.push(stage.detail.clone().unwrap_or_else(|| "skipped".into()))
                }
                _ => {
                    if stage.id == "checkout"
                        && stage.status == "running"
                        && let Some(percent) = stage.percent
                    {
                        trailing.push(format!("{}%", percent.round()));
                    } else if let Some(detail) = stage.detail.clone().filter(|d| !d.is_empty()) {
                        trailing.push(detail);
                    }
                    if let Some(time) = elapsed(
                        stage.started_at.as_deref(),
                        stage.ended_at.as_deref(),
                        self.now,
                    ) {
                        trailing.push(time);
                    }
                }
            }
            let (row, _) = ui.allocate_exact_size(Vec2::new(width, STAGE), Sense::hover());
            let trailing = (!trailing.is_empty()).then(|| trailing.join(" · "));
            self.stage_line(
                ui,
                row,
                icon,
                &label,
                tone,
                trailing.as_deref(),
                stage.status == "running",
            );
            if tail_shown(setup, stage) {
                let failed = stage.status == "failed";
                let (box_rect, _) =
                    ui.allocate_exact_size(Vec2::new(width, TAIL + 4.0), Sense::hover());
                let frame = Rect::from_min_size(
                    Pos2::new(box_rect.left() + 32.0, box_rect.top()),
                    Vec2::new(width - 32.0, TAIL),
                );
                let (fill, stroke, text) = if failed {
                    (
                        theme::alpha(theme::error(), 0.08),
                        theme::alpha(theme::error(), 0.2),
                        DESTRUCTIVE_FOREGROUND,
                    )
                } else {
                    (theme::overlay(0.012), theme::border(), muted)
                };
                ui.painter().rect(
                    frame,
                    CornerRadius::same(8),
                    fill,
                    Stroke::new(1.0, stroke),
                    StrokeKind::Inside,
                );
                // The last four lines, newest last, never wrapped.
                let lines: Vec<&String> = stage.tail.iter().rev().take(4).rev().collect();
                for (index, line) in lines.iter().enumerate() {
                    widgets::text_in(
                        ui,
                        Rect::from_min_size(
                            Pos2::new(
                                frame.left() + 10.0,
                                frame.top() + 7.0 + index as f32 * TAIL_LINE,
                            ),
                            Vec2::new(frame.width() - 20.0, TAIL_LINE),
                        ),
                        line,
                        theme::mono(11.0),
                        text,
                    );
                }
            }
        }
        let note = |ui: &mut Ui, text: &str, color: Color32| {
            ui.add_space(4.0);
            let (row, _) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::hover());
            widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(row.left() + 32.0, row.top()), row.max),
                text,
                small.clone(),
                color,
            );
        };
        if setup.phase == "failed"
            && let Some(error) = setup.error.as_deref().filter(|e| !e.is_empty())
        {
            note(ui, error, muted);
        }
        let left = self.left_by(setup);
        let words = match left {
            Some(Stranded::WentOn(_)) => Some("The message went on in another thread."),
            Some(Stranded::Leaves) => Some("Sending the message to a new thread\u{2026}"),
            _ => None,
        };
        if let Some(words) = words {
            note(ui, words, theme::secondary_label());
        }
        let details_key = egui::Id::new(("worktree-setup-details", &setup.thread_id));
        let details_open = ui
            .data(|d| d.get_temp::<bool>(details_key))
            .unwrap_or(false);
        let terms: Vec<(&str, String)> = [
            ("Branch", setup.branch.clone()),
            ("Base", setup.base_ref.clone()),
            ("Path", setup.worktree_path.clone()),
            (
                "Setup",
                setup.setup_script.as_ref().map(|s| s.command.clone()),
            ),
        ]
        .into_iter()
        .filter_map(|(term, value)| value.map(|v| (term, v)))
        .collect();
        if details_open {
            ui.add_space(4.0);
            let term_width = terms
                .iter()
                .map(|(t, _)| widgets::text_width(ui, t, small.clone()))
                .fold(0.0, f32::max);
            for (term, value) in &terms {
                let (row, _) = ui.allocate_exact_size(Vec2::new(width, 18.0), Sense::hover());
                let x = row.left() + 32.0;
                widgets::text_in(
                    ui,
                    Rect::from_min_size(Pos2::new(x, row.top()), Vec2::new(term_width, 16.0)),
                    term,
                    small.clone(),
                    theme::alpha(theme::foreground(), 0.8),
                );
                widgets::text_in(
                    ui,
                    Rect::from_min_max(
                        Pos2::new(x + term_width + 12.0, row.top()),
                        Pos2::new(row.right(), row.top() + 16.0),
                    ),
                    value,
                    theme::mono(12.0),
                    muted,
                );
            }
            ui.add_space(6.0);
        }
        // Details, Open terminal, Work locally or its thread, Cancel (`xs ghost-muted`).
        ui.add_space(2.0);
        let (bar, _) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
        let mut x = bar.left() + 19.0;
        let mut button = |ui: &mut Ui, id: &str, icon: &str, label: &str, enabled: bool| {
            let w = 7.0 + 14.0 + 4.0 + widgets::text_width(ui, label, small.clone()) + 7.0;
            let rect = Rect::from_min_size(Pos2::new(x, bar.top()), Vec2::new(w, 24.0));
            x += w + 2.0;
            let response = ui.interact(rect, ui.id().with(("worktree-setup", id)), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label)
            });
            show_focus(ui, &response, rect, 8);
            let hovered = response.hovered() && enabled;
            if hovered {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(8), theme::accent());
            }
            let color = if hovered { theme::foreground() } else { muted };
            let color = theme::alpha(color, if enabled { 1.0 } else { 0.64 });
            theme::paint_icon(
                ui,
                icon,
                Rect::from_center_size(
                    Pos2::new(rect.left() + 7.0 + 7.0, rect.center().y),
                    Vec2::splat(14.0),
                ),
                14.0,
                color,
            );
            widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(rect.left() + 25.0, rect.top()), rect.max),
                label,
                small.clone(),
                color,
            );
            response.clicked() && enabled
        };
        let chevron = if details_open {
            "chevron-down"
        } else {
            "chevron-right"
        };
        if !terms.is_empty() && button(ui, "details", chevron, "Details", true) {
            ui.data_mut(|d| d.insert_temp(details_key, !details_open));
        }
        let terminal: Option<String> = setup
            .setup_script
            .as_ref()
            .and_then(|s| s.terminal_id.clone());
        let script_started = setup
            .stages
            .iter()
            .any(|s| s.id == "setup-script" && s.status != "pending");
        // The terminals are in the drawer of the main view's thread: a thread beside it has none.
        if let Some(terminal) = terminal.filter(|_| script_started && !self.in_panel())
            && self.selected.as_deref() == Some(setup.thread_id.as_str())
            && button(ui, "terminal", "terminal", "Open terminal", true)
        {
            let thread = setup.thread_id.clone();
            self.open_terminal_by_id(&thread, &terminal);
        }
        match left {
            Some(Stranded::WentOn(to)) => {
                if button(ui, "gone", "arrow-right", "Open thread", true) {
                    self.open_in_place(&to);
                }
            }
            Some(left) => {
                // It comes by itself, where "Cancel" was.
                let place = ("work-locally", &setup.thread_id);
                let read = request_wait::takes_presses(ui.ctx(), place, ());
                let ready = read && left == Stranded::Free && self.connected();
                if button(ui, "local", "laptop", "Work locally", ready) {
                    self.work_locally(&setup.thread_id);
                }
            }
            None => {}
        }
        if running && !embedded && button(ui, "cancel", "x", "Cancel", true) {
            self.send_request(
                "worktree-cancel".into(),
                "worktreeSetup.cancel",
                json!({"threadId": setup.thread_id}),
            );
        }
        ui.add_space(8.0);
    }

    /// A `WorkLogRow`: the icon column, the label, and trailing text.
    #[allow(clippy::too_many_arguments)]
    fn stage_line(
        &self,
        ui: &Ui,
        row: Rect,
        icon: &str,
        label: &str,
        tone: Color32,
        trailing: Option<&str>,
        shimmer: bool,
    ) {
        let line = row.shrink(2.0);
        let icon_rect = Rect::from_min_size(line.min, Vec2::new(24.0, line.height()));
        if icon == "spinner" {
            crate::ui::content_search::paint_spinner(ui, icon_rect.center(), 16.0);
        } else {
            theme::paint_icon(
                ui,
                icon,
                icon_rect,
                16.0,
                theme::alpha(theme::muted_foreground(), 0.8),
            );
        }
        let mut right = line.right();
        let small = font(12.0, Weight::Regular);
        if let Some(text) = trailing {
            let w = widgets::tabular_width(ui, text, small.clone()).min(line.width() * 0.5);
            widgets::text_in(
                ui,
                Rect::from_min_size(
                    Pos2::new(right - w, line.top()),
                    Vec2::new(w, line.height()),
                ),
                text,
                small,
                theme::muted_foreground(),
            );
            right -= w + 8.0;
        }
        let text_rect = Rect::from_min_max(
            Pos2::new(icon_rect.right() + 6.0, line.top()),
            Pos2::new(right, line.bottom()),
        );
        crate::ui::live_activity::sweep_label(
            ui,
            text_rect,
            label,
            font(14.0, Weight::Regular),
            20.0,
            tone,
            theme::foreground(),
            shimmer,
        );
    }
}
