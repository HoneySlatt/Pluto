//! The thread details card (`ThreadDetailsPanel.tsx`, `ThreadDetailsCard.tsx`
//! as its popover, `ThreadRelationshipsControl.tsx`,
//! `client-runtime/state/threadRelationships.ts`): the header's "Toggle
//! thread details" button opens a 280px card holding the thread's workspace
//! (its checkout and branch), its lineage: the parent thread, forks,
//! subagents and context transfers, each opening its thread, settled
//! subagents folded under "Previous agents", six rows at a time; and its side
//! chats, in a section of their own. A fork pairs its parent's row with "Merge
//! back" (`thread.merge_back` from its latest finished run). A task sent to a
//! linked machine has no thread here: its row says where it runs and how it
//! goes.
//!
//! The thread's repositories (`thread_repositories.rs`), its local servers
//! (`thread_servers.rs`), then the automations bound to it
//! (`ThreadAutomationsPanel.tsx`) come first: each scheduled task's
//! schedule and next run, Edit (Settings), Run now and its pause switch.
//!
//! Settings → Appearance chooses which of these the card has (`ui::shown_items`). One that is
//! hidden is not worked out either, nor followed on the server.
//!
//! Not ported: the workspace section's pickers, scripts, editor and git
//! controls (the header keeps them), the inline card beside a wide canvas,
//! the subagent hover cards, a workflow row's phases, and
//! "Disconnect agent session"; nor, for want of a connection to that machine,
//! opening a remote task's thread there and the work that began again in it.
//! A working subagent's row stops it on hover
//! (`subagent.stop`, or its thread's run), a running workflow's stops the
//! workflow (`orchestration.stopWorkflow`).

use std::collections::{HashMap, HashSet};

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Pos2, Rect, Sense, Ui, Vec2, WidgetInfo, WidgetType,
};
use pluto_core::forge::one_line;
use pluto_core::scheduled_tasks::reported_run_status;
#[cfg(test)]
use serde_json::Value;
use serde_json::json;

use crate::app::App;
use crate::model::{Detail, Subagent, Thread};
use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::show_focus;
use crate::ui::thread_pane::{OpenIntent, open_intent};
use crate::ui::thread_repositories::Pick as RepositoryPick;
use crate::ui::thread_servers::Pick as ServerPick;
use crate::ui::widgets;

pub(crate) const MENU: &str = "thread-details";
/// `THREAD_DETAILS_CARD_WIDTH`.
const WIDTH: f32 = 280.0;
/// `THREAD_DETAILS_CARD_GAP`.
const GAP: f32 = 12.0;
const ROW: f32 = 32.0;
/// `THREAD_LINEAGE_INITIAL_COUNT` and `THREAD_LINEAGE_PAGE_COUNT`.
const INITIAL: usize = 6;
const PAGE: usize = 12;
/// The lineage list's bound (`max-h-[13.5rem]`).
const LIST_MAX: f32 = 216.0;
/// A section's rule and its title.
const HEADING: f32 = 1.0 + 8.0 + 32.0 + 4.0;
/// The group of the side chats.
const SIDE_CHATS: &str = "side-chats";

/// `ThreadRelationshipKind`.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Fork,
    Subagent,
    Transfer,
}

/// `ThreadRelationshipEdge`.
#[derive(Clone, Debug, PartialEq)]
struct Edge {
    source: String,
    target: String,
    kind: Kind,
    status: Option<String>,
}

/// A related thread as its row shows it.
#[derive(Clone, Debug, PartialEq)]
struct Related {
    thread_id: String,
    edge: Edge,
    /// The thread's shell, when this client has it.
    shell: Option<(String, String)>,
    /// How the row's working child stops, when it can.
    stop: Option<Stop>,
    /// It is a side chat of this one.
    side_chat: bool,
}

/// A row of the lineage (`LineageRow`).
#[derive(Clone, Copy)]
enum Row<'a> {
    Thread(&'a Related),
    /// A task that a linked machine runs.
    Remote(&'a Subagent),
}

impl Row<'_> {
    fn status(&self) -> Option<&str> {
        match self {
            Row::Thread(row) => row.edge.status.as_deref(),
            Row::Remote(task) => Some(task.display_status()),
        }
    }

    /// `isFinishedAgentStatus`.
    fn settled(&self) -> bool {
        matches!(
            self.status(),
            Some("completed" | "failed" | "error" | "cancelled" | "interrupted" | "idle")
        )
    }
}

/// `canStop` and `canStopWorkflow`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Stop {
    /// A provider's own child (`subagent.stop`).
    Native {
        thread_id: String,
        run_id: String,
        subagent_id: String,
    },
    /// An app-owned child: its thread's active run.
    Thread { run_id: String },
    /// A running workflow (`orchestration.stopWorkflow`).
    Workflow { subagent_id: String },
}

fn active(status: &str) -> bool {
    matches!(status, "pending" | "running" | "waiting")
}

/// How a child subagent row stops (`canStop`, `canStopWorkflow`).
fn stop_of(detail: &Detail, child: &str, threads: &HashMap<&str, &Thread>) -> Option<Stop> {
    let agent = detail
        .subagents
        .iter()
        .find(|a| a.child_thread_id.as_deref() == Some(child))?;
    stop_of_agent(detail, agent, threads.get(child).copied())
}

/// How `agent`, of the thread `detail`, stops; `shell` is its own thread's.
pub(crate) fn stop_of_agent(
    detail: &Detail,
    agent: &Subagent,
    shell: Option<&Thread>,
) -> Option<Stop> {
    if agent.workflow.is_some() {
        let running = agent
            .workflow
            .as_ref()
            .is_some_and(|w| w["status"] == "running")
            || agent.status == "running";
        return (running && agent.origin == "provider_native" && agent.driver == "claudeAgent")
            .then(|| Stop::Workflow {
                subagent_id: agent.id.clone(),
            });
    }
    // The child's own thread tells whether newer work runs there.
    let status = shell
        .and_then(|t| t.activity_run_status.clone().flatten())
        .unwrap_or_else(|| agent.status.clone());
    if agent.started_at.is_none() || !active(&status) {
        return None;
    }
    let reference = agent.native_task_ref.as_ref();
    match agent.origin.as_str() {
        "app_owned" => shell
            .and_then(|t| t.active_run_id.clone())
            .map(|run_id| Stop::Thread { run_id }),
        "provider_native"
            if agent.driver == "claudeAgent"
                && active(&agent.status)
                && reference
                    .is_some_and(|r| r["strength"] == "strong" && !r["nativeId"].is_null()) =>
        {
            Some(Stop::Native {
                thread_id: detail.id().to_owned(),
                run_id: agent.run_id.clone()?,
                subagent_id: agent.id.clone(),
            })
        }
        _ => None,
    }
}

pub(crate) fn shell_status(thread: &Thread) -> String {
    thread
        .activity_run_status
        .clone()
        .flatten()
        .unwrap_or_else(|| thread.status.clone())
}

/// `deriveThreadRelationshipGraph`'s edges touching `current`, one per
/// related thread (`immediateThreadRelationships`).
fn relationships(
    threads: &[std::sync::Arc<Thread>],
    detail: &Detail,
    current: &str,
) -> Vec<Related> {
    let by_id: HashMap<&str, &Thread> = threads
        .iter()
        .map(|t| (t.id.as_str(), t.as_ref()))
        .collect();
    let mut edges: Vec<Edge> = Vec::new();
    let mut add = |edge: Edge| {
        let status = match (&edge.kind, edge.status.as_deref()) {
            (Kind::Subagent, Some("rolled_back")) => Some("interrupted".to_owned()),
            _ => edge.status.clone(),
        };
        let edge = Edge { status, ..edge };
        match edges
            .iter_mut()
            .find(|e| e.source == edge.source && e.target == edge.target && e.kind == edge.kind)
        {
            Some(existing) => *existing = edge,
            None => edges.push(edge),
        }
    };
    for thread in threads {
        let parent = match &thread.forked_from {
            Some(from) if from["type"] == "run" => from["threadId"].as_str().map(str::to_owned),
            _ => thread.lineage.parent_thread_id.clone(),
        };
        let Some(parent) = parent else {
            continue;
        };
        add(Edge {
            source: parent,
            target: thread.id.clone(),
            kind: if thread.lineage.relationship_to_parent.as_deref() == Some("subagent") {
                Kind::Subagent
            } else {
                Kind::Fork
            },
            status: Some(shell_status(thread)),
        });
    }
    if detail.id() == current {
        for agent in &detail.subagents {
            let Some(child) = &agent.child_thread_id else {
                continue;
            };
            let status = match by_id.get(child.as_str()) {
                Some(t) if t.activity_run_status.clone().flatten().is_some() => shell_status(t),
                // A parked child waits, whatever its last run says.
                Some(t) if t.latest_run_id.is_some() && agent.display_status() == agent.status => {
                    t.status.clone()
                }
                _ => agent.display_status().to_owned(),
            };
            add(Edge {
                source: current.to_owned(),
                target: child.clone(),
                kind: Kind::Subagent,
                status: Some(status),
            });
        }
        for transfer in &detail.context_transfers {
            let (Some(source), Some(target)) = (
                transfer["sourceThreadId"].as_str(),
                transfer["targetThreadId"].as_str(),
            ) else {
                continue;
            };
            if source == target {
                continue;
            }
            add(Edge {
                source: source.to_owned(),
                target: target.to_owned(),
                kind: Kind::Transfer,
                status: transfer["status"].as_str().map(str::to_owned),
            });
        }
    }
    let mut seen = HashSet::new();
    edges
        .into_iter()
        .filter_map(|edge| {
            let other = if edge.source == current {
                edge.target.clone()
            } else if edge.target == current {
                edge.source.clone()
            } else {
                return None;
            };
            if !seen.insert(other.clone()) {
                return None;
            }
            let shell = by_id
                .get(other.as_str())
                .map(|t| (t.title.clone(), t.created_at.clone()));
            let child = edge.kind == Kind::Subagent && edge.source == current;
            let stop = child.then(|| stop_of(detail, &other, &by_id)).flatten();
            let listed = by_id.get(other.as_str());
            let side_chat = listed.is_some_and(|it| it.is_side_chat());
            Some(Related {
                side_chat: side_chat && !is_parent(&edge, current),
                thread_id: other,
                edge,
                shell,
                stop,
            })
        })
        .collect()
}

/// `isParentThreadRelationship`.
fn is_parent(edge: &Edge, current: &str) -> bool {
    edge.kind != Kind::Transfer && edge.target == current
}

/// `threadRelationshipRowStatus`: a parent row shows its own activity.
fn row_status(threads: &[std::sync::Arc<Thread>], row: &Related) -> Option<String> {
    if row.edge.kind == Kind::Transfer || row.thread_id == row.edge.target {
        return row.edge.status.clone();
    }
    threads
        .iter()
        .find(|t| t.id == row.thread_id)
        .map(|t| shell_status(t))
}

/// `threadRelationshipStatusLabel`.
pub(crate) fn status_label(status: Option<&str>) -> &'static str {
    match status {
        Some("preparing" | "starting") => "Starting",
        Some("running" | "in_progress") => "Running",
        Some("pending" | "queued") => "Queued",
        Some("waiting" | "blocked") => "Waiting",
        Some("completed") => "Done",
        Some("failed" | "error") => "Failed",
        Some("cancelled" | "interrupted") => "Stopped",
        Some("rolled_back") => "Reverted",
        Some("resolved_native") => "Resolved (native)",
        Some("resolved_portable") => "Resolved (portable)",
        Some("consumed") => "Consumed",
        Some("superseded") => "Superseded",
        Some("idle") => "Idle",
        _ => "Unknown",
    }
}

fn status_dot(status: Option<&str>) -> Color32 {
    match status {
        Some("running" | "in_progress" | "pending" | "waiting") => theme::BLUE_500,
        Some("failed" | "error") => Color32::from_rgb(251, 65, 74),
        Some("completed") => Color32::from_rgb(0, 188, 125),
        _ => theme::alpha(theme::muted_foreground(), 0.45),
    }
}

/// `resolveMergeBackTargetThreadId`.
fn merge_target(detail: &Detail) -> Option<String> {
    let thread = &detail.thread;
    if thread["lineage"]["relationshipToParent"] != "fork" {
        return None;
    }
    if thread["forkedFrom"]["type"] == "run" {
        return thread["forkedFrom"]["threadId"].as_str().map(str::to_owned);
    }
    thread["lineage"]["parentThreadId"]
        .as_str()
        .map(str::to_owned)
}

/// `resolveLatestMergeBackRun`: the latest run that finished, unless a newer
/// one still works.
fn merge_back_run(detail: &Detail) -> Option<&crate::model::Run> {
    let latest = detail
        .runs
        .iter()
        .filter(|r| matches!(r.status.as_str(), "waiting" | "completed"))
        .max_by_key(|r| r.ordinal)?;
    let newer_active = detail.runs.iter().any(|r| {
        r.ordinal > latest.ordinal
            && matches!(r.status.as_str(), "preparing" | "starting" | "running")
    });
    (!newer_active).then_some(latest)
}

/// `orderWebThreadLineageRows`: the parent first, the merge target next,
/// then the newest; threads without a shell sink.
fn order(rows: &mut [Related], current: &str, merge: Option<&str>) {
    let rank = |row: &Related| {
        if is_parent(&row.edge, current) {
            0
        } else if Some(row.thread_id.as_str()) == merge {
            1
        } else {
            2
        }
    };
    rows.sort_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            .then_with(|| {
                let at = |r: &Related| r.shell.as_ref().map(|(_, at)| at.clone());
                match (at(a), at(b)) {
                    (Some(x), Some(y)) => y.cmp(&x),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                }
            })
            .then_with(|| a.thread_id.cmp(&b.thread_id))
    });
}

/// The card's state across frames.
#[derive(Default)]
pub(crate) struct DetailsState {
    /// Rows shown per lineage group, by group.
    visible: HashMap<&'static str, usize>,
    previous_open: bool,
    /// Local servers shown, until the card closes.
    servers: Option<usize>,
}

/// One drawn lineage row's action.
enum Pick {
    Open(String, OpenIntent),
    ManageTasks,
    EditTask(String),
    RunTask(String),
    ToggleTask(String, bool),
    Stop(String, Stop),
    Merge(String),
    More(&'static str),
    TogglePrevious,
    Repository(RepositoryPick),
    Server(ServerPick),
    ChooseItems,
}

impl App {
    /// Whether the header offers the card: an open, non-chat thread.
    pub(crate) fn thread_details_available(&self) -> bool {
        self.current_thread()
            .is_some_and(|thread| !self.is_chat_thread(&thread))
    }

    /// The card under the header's toggle at `anchor`.
    pub(crate) fn thread_details_card(&mut self, ui: &mut Ui, anchor: Rect) {
        if self.open_menu.as_deref() != Some(MENU) {
            self.thread_details.servers = None;
            self.thread_repositories.close();
            return;
        }
        let (Some(thread), Some(detail)) = (self.current_thread(), self.current_detail()) else {
            self.open_menu = None;
            return;
        };
        let (lineage_shown, side_chats_shown) =
            (self.detail_shows("lineage"), self.detail_shows("sideChats"));
        let mut rows = if lineage_shown || side_chats_shown {
            relationships(&self.state.threads, &detail, &thread.id)
        } else {
            Vec::new()
        };
        rows.retain(|row| {
            if row.side_chat {
                side_chats_shown
            } else {
                lineage_shown
            }
        });
        let merge = merge_target(&detail);
        let merge_run = merge_back_run(&detail).map(|r| r.id.clone());
        order(&mut rows, &thread.id, merge.as_deref());
        // `groupBy`: related threads, working subagents, settled ones.
        let child_agent =
            |row: &Related| row.edge.kind == Kind::Subagent && !is_parent(&row.edge, &thread.id);
        let (aside, others): (Vec<&Related>, Vec<&Related>) =
            rows.iter().partition(|row| row.side_chat);
        let (agents, related): (Vec<&Related>, Vec<&Related>) =
            others.into_iter().partition(|row| child_agent(row));
        let side_chats: Vec<Row> = aside.into_iter().map(Row::Thread).collect();
        let related: Vec<Row> = related.into_iter().map(Row::Thread).collect();
        let mut agents: Vec<Row> = agents.into_iter().map(Row::Thread).collect();
        if lineage_shown {
            agents.extend(remote_tasks(&detail).into_iter().map(Row::Remote));
        }
        let (previous, active): (Vec<Row>, Vec<Row>) = agents.into_iter().partition(Row::settled);
        let works = |row: &&Row| row.status() == Some("running");
        let running = detail
            .subagents
            .iter()
            .filter(|a| lineage_shown && a.child_thread_id.is_none() && a.remote_child.is_none())
            .filter(|a| a.status == "running")
            .count()
            + active.iter().filter(works).count();
        let running_aside = side_chats.iter().filter(works).count();
        let shown = |state: &DetailsState, group: &'static str, len: usize| {
            state
                .visible
                .get(group)
                .copied()
                .unwrap_or(INITIAL)
                .min(len)
        };
        // `ThreadAutomationsPanel`: the tasks bound to this thread.
        let automations_followed = self.detail_shows("automations");
        if automations_followed {
            self.watch_scheduled_tasks();
        }
        let tasks = self.scheduled_task_list();
        let (automations, automation_error): (Vec<serde_json::Value>, Option<String>) =
            match tasks.filter(|_| automations_followed) {
                Some(Ok(tasks)) => (
                    tasks
                        .iter()
                        .filter(|t| t["threadId"] == thread.id.as_str())
                        .cloned()
                        .collect(),
                    None,
                ),
                Some(Err(error)) => (Vec::new(), Some(error.clone())),
                None => (Vec::new(), None),
            };
        let repositories = if self.detail_shows("repositories") {
            self.thread_repositories(ui, &thread, &detail)
        } else {
            None
        };
        let servers = if self.detail_shows("servers") {
            self.thread_servers(&thread.id, self.thread_details.servers)
        } else {
            None
        };
        let automations_shown = !automations.is_empty() || automation_error.is_some();
        let listed = related.len() + active.len() + previous.len();
        let lineage = listed > 0 || running > 0;
        // Heights: the workspace rows, then the lineage heading, its groups
        // and their "Show more" rows.
        let group_height = |len: usize, visible: usize| {
            (visible as f32 * ROW).min(LIST_MAX) + if len > visible { ROW } else { 0.0 }
        };
        // Where the thread runs, and its branch.
        let workspace = self.detail_shows("workspace");
        let branch = (thread.branch.clone())
            .filter(|_| self.detail_shows("branch") && self.own_folder_is_repo());
        let first_rows = usize::from(workspace) + usize::from(branch.is_some());
        let mut height = if first_rows > 0 {
            8.0 + first_rows as f32 * ROW + 10.0
        } else {
            0.0
        };
        // So that an emptied card can be filled again.
        let relatives = lineage || !side_chats.is_empty();
        let own = first_rows > 0 || repositories.is_some() || servers.is_some();
        let empty = !own && !automations_shown && !relatives;
        if empty {
            height = 8.0 + ROW + 8.0;
        }
        height += repositories
            .as_ref()
            .map_or(0.0, |section| section.height());
        height += servers.as_ref().map_or(0.0, |servers| servers.height());
        if automations_shown {
            height += 1.0 + 8.0 + 32.0 + 4.0 + automations.len() as f32 * AUTOMATION_ROW + 10.0;
            if automation_error.is_some() {
                height += 24.0;
            }
        }
        if lineage {
            height += HEADING;
            for (group, list) in [("related", &related), ("active", &active)] {
                height += group_height(list.len(), shown(&self.thread_details, group, list.len()));
            }
            if !previous.is_empty() {
                height += ROW;
                if self.thread_details.previous_open {
                    height += group_height(
                        previous.len(),
                        shown(&self.thread_details, "previous", previous.len()),
                    );
                }
            }
            height += 10.0;
        }
        if !side_chats.is_empty() {
            let visible = shown(&self.thread_details, SIDE_CHATS, side_chats.len());
            height += HEADING + group_height(side_chats.len(), visible) + 10.0;
        }
        let screen = ui.ctx().content_rect();
        // The 1px outline around the scrolled content.
        let height = (height + 2.0).min(screen.height() - 104.0).max(ROW);
        let rect = Rect::from_min_size(
            Pos2::new(
                (anchor.right() + GAP - 8.0 - WIDTH).max(screen.left() + 8.0),
                anchor.bottom() + 8.0,
            ),
            Vec2::new(WIDTH, height),
        );
        let mut open = self.open_menu.take();
        let mut pick: Option<Pick> = None;
        let current = thread.id.clone();
        let threads = self.state.threads.clone();
        let now = self.now;
        let worktree = thread.worktree_path.clone();
        let mark_of = |instance: &str| {
            self.provider_driver(instance)
                .and_then(|d| crate::ui::pickers::provider_icon(&d))
        };
        let marks: HashMap<String, Option<(&'static str, Color32)>> = rows
            .iter()
            .map(|r| {
                let instance = threads
                    .iter()
                    .find(|t| t.id == r.thread_id)
                    .map(|t| t.model_selection.instance_id.clone())
                    .unwrap_or_default();
                (r.thread_id.clone(), mark_of(&instance))
            })
            .collect();
        let state = &self.thread_details;
        // `PopoverPopup variant="panel"`: the card is its own rounded surface.
        let area = egui::Area::new(ui.id().with(("popup", MENU)))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ui.ctx(), |ui| {
                let (rect, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
                ui.painter().rect(
                    rect,
                    CornerRadius::same(24),
                    widgets::menu_surface(),
                    egui::Stroke::new(1.0, widgets::menu_outline()),
                    egui::StrokeKind::Inside,
                );
                let clip = rect.shrink(1.0);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(clip));
                child.set_clip_rect(clip.intersect(ui.clip_rect()));
                egui::ScrollArea::vertical()
                    .id_salt("thread-details-card")
                    .auto_shrink([false, false])
                    .show(&mut child, |ui| {
                        let left = clip.left() + 8.0;
                        let width = clip.width() - 16.0;
                        let top = ui.max_rect().top();
                        let mut y = top;
                        if first_rows > 0 || empty {
                            y += 8.0;
                        }
                        if empty {
                            let row =
                                Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, ROW));
                            if choose_items(ui, row) {
                                pick = Some(Pick::ChooseItems);
                            }
                            y += ROW + 8.0;
                        }
                        if workspace {
                            let (icon, label) = match &worktree {
                                Some(path) => (
                                    "folder-git-2",
                                    path.rsplit('/')
                                        .find(|s| !s.is_empty())
                                        .unwrap_or(path)
                                        .to_owned(),
                                ),
                                None => ("folder", "Local checkout".to_owned()),
                            };
                            info_row(
                                ui,
                                Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, ROW)),
                                icon,
                                &label,
                            );
                            y += ROW;
                        }
                        if let Some(branch) = &branch {
                            info_row(
                                ui,
                                Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, ROW)),
                                "git-branch",
                                branch,
                            );
                            y += ROW;
                        }
                        if first_rows > 0 {
                            y += 10.0;
                        }
                        // Nothing is above the first section.
                        let rule = |ui: &Ui, y: f32| {
                            if y > top {
                                section_rule(ui, clip, y);
                            }
                        };
                        if let Some(repositories) = &repositories {
                            rule(ui, y);
                            let picked = repositories.show(ui, left, width, y);
                            pick = picked.map(Pick::Repository).or(pick.take());
                            y += repositories.height();
                        }
                        if let Some(servers) = &servers {
                            rule(ui, y);
                            let picked = servers.show(ui, left, width, y).map(Pick::Server);
                            pick = picked.or(pick.take());
                            y += servers.height();
                        }
                        if automations_shown {
                            rule(ui, y);
                            y += 1.0 + 8.0;
                            let heading =
                                Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, 32.0));
                            widgets::text_in(
                                ui,
                                Rect::from_min_max(
                                    Pos2::new(left + 6.0, y),
                                    Pos2::new(heading.right() - 32.0, heading.bottom()),
                                ),
                                "Automations",
                                font(11.0, Weight::Medium),
                                theme::muted_foreground(),
                            );
                            let manage = Rect::from_center_size(
                                Pos2::new(heading.right() - 6.0 - 12.0, heading.center().y),
                                Vec2::splat(24.0),
                            );
                            if widgets::icon_button(
                                ui,
                                manage,
                                "automations-manage",
                                "settings-2",
                                14.0,
                                theme::muted_foreground(),
                                "Manage scheduled tasks",
                            )
                            .clicked()
                            {
                                pick = Some(Pick::ManageTasks);
                            }
                            y += 32.0 + 4.0;
                            if let Some(error) = &automation_error {
                                widgets::text_in(
                                    ui,
                                    Rect::from_min_size(
                                        Pos2::new(left + 10.0, y),
                                        Vec2::new(width - 20.0, 24.0),
                                    ),
                                    &format!("Could not load automations: {error}"),
                                    font(11.0, Weight::Regular),
                                    Color32::from_rgb(251, 65, 74),
                                );
                                y += 24.0;
                            }
                            for task in &automations {
                                let rect = Rect::from_min_size(
                                    Pos2::new(left, y),
                                    Vec2::new(width, AUTOMATION_ROW),
                                );
                                if let Some(p) = automation_row(ui, rect, task, now) {
                                    pick = Some(p);
                                }
                                y += AUTOMATION_ROW;
                            }
                            y += 10.0;
                        }
                        // `ThreadDetailsSection`: `border-t`, then the heading.
                        let section = |ui: &Ui, y: &mut f32, title: &str, running: usize| {
                            rule(ui, *y);
                            let title = match running {
                                0 => title.to_owned(),
                                running => format!("{title} · {running} running"),
                            };
                            widgets::text_in(
                                ui,
                                Rect::from_min_size(
                                    Pos2::new(left + 6.0, *y + 1.0 + 8.0),
                                    Vec2::new(width - 12.0, 32.0),
                                ),
                                &title,
                                font(11.0, Weight::Medium),
                                theme::muted_foreground(),
                            );
                            *y += HEADING;
                        };
                        let draw_group = |ui: &mut Ui,
                                          y: &mut f32,
                                          group: &'static str,
                                          list: &[Row]| {
                            let mut pick = None;
                            let count = shown(state, group, list.len());
                            for row in list.iter().take(count) {
                                let rect =
                                    Rect::from_min_size(Pos2::new(left, *y), Vec2::new(width, ROW));
                                let row = match row {
                                    Row::Thread(row) => row,
                                    Row::Remote(task) => {
                                        let mark = mark_of(&task.provider_instance_id);
                                        remote_row(ui, rect, task, mark);
                                        *y += ROW;
                                        continue;
                                    }
                                };
                                let status = row_status(&threads, row);
                                let merging = merge.as_deref() == Some(row.thread_id.as_str());
                                if let Some(p) = lineage_row(
                                    ui,
                                    rect,
                                    row,
                                    &current,
                                    status.as_deref(),
                                    marks.get(&row.thread_id).copied().flatten(),
                                    merging.then_some(merge_run.is_some()),
                                ) {
                                    pick = Some(p);
                                }
                                *y += ROW;
                            }
                            if list.len() > count {
                                let rect =
                                    Rect::from_min_size(Pos2::new(left, *y), Vec2::new(width, ROW));
                                if show_more(ui, rect, group, (list.len() - count).min(PAGE)) {
                                    pick = Some(Pick::More(group));
                                }
                                *y += ROW;
                            }
                            pick
                        };
                        if lineage {
                            section(ui, &mut y, "Lineage", running);
                            pick = draw_group(ui, &mut y, "related", &related).or(pick.take());
                            pick = draw_group(ui, &mut y, "active", &active).or(pick.take());
                            if !previous.is_empty() {
                                let rect =
                                    Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, ROW));
                                let label = if state.previous_open {
                                    "Previous agents".to_owned()
                                } else {
                                    format!("Previous agents ({})", previous.len())
                                };
                                if section_toggle(ui, rect, &label, state.previous_open) {
                                    pick = Some(Pick::TogglePrevious);
                                }
                                y += ROW;
                                if state.previous_open {
                                    pick = draw_group(ui, &mut y, "previous", &previous)
                                        .or(pick.take());
                                }
                            }
                            y += 10.0;
                        }
                        if !side_chats.is_empty() {
                            section(ui, &mut y, "Side chats", running_aside);
                            pick = draw_group(ui, &mut y, SIDE_CHATS, &side_chats).or(pick.take());
                            y += 10.0;
                        }
                        ui.allocate_rect(
                            Rect::from_min_max(ui.max_rect().min, Pos2::new(clip.right(), y)),
                            Sense::hover(),
                        );
                    });
            });
        // A dialog opened from a repository is over the card: it takes the presses and the keys.
        let under = self.git.dialog_open() || self.publish.is_some();
        if !under
            && (widgets::pressed_outside(ui, &area.response, anchor)
                || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)))
        {
            open = None;
        }
        self.open_menu = open;
        match pick {
            Some(Pick::Open(id, intent)) => {
                self.open_menu = None;
                // A subagent or a side chat goes where the click asked; the others take the
                // place of the thread.
                let aside = self.is_side_thread(&id);
                self.open_related_thread(&id, aside.then_some(intent));
            }
            Some(Pick::Merge(target)) => {
                if let Some(run) = merge_run {
                    self.dispatch(json!({
                        "type": "thread.merge_back",
                        "commandId": uuid::Uuid::new_v4().to_string(),
                        "createdBy": "user",
                        "creationSource": "web",
                        "sourceThreadId": current,
                        "targetThreadId": target,
                        "sourcePoint": {"type": "run", "runId": run},
                    }));
                    self.open_menu = None;
                    self.select_thread(Some(target));
                }
            }
            Some(Pick::Stop(child, stop)) => {
                self.stop_subagent(&current, &child, stop);
            }
            Some(Pick::ManageTasks) => {
                self.open_menu = None;
                self.open_settings();
                self.open_settings_page(crate::ui::scheduled_tasks::SCHEDULED_TASKS_PAGE);
            }
            Some(Pick::ChooseItems) => {
                self.open_settings();
                self.open_settings_result(
                    crate::ui::typography::APPEARANCE_PAGE,
                    "thread-details-items".into(),
                );
            }
            Some(Pick::EditTask(id)) => {
                self.open_menu = None;
                self.open_settings();
                self.open_settings_page(crate::ui::scheduled_tasks::SCHEDULED_TASKS_PAGE);
                self.edit_scheduled_task(&id);
            }
            Some(Pick::RunTask(id)) => {
                self.scheduled_task_action(&id, "scheduledTasks.runNow", json!({}));
            }
            Some(Pick::ToggleTask(id, on)) => {
                self.scheduled_task_action(
                    &id,
                    "scheduledTasks.setEnabled",
                    json!({"enabled": on}),
                );
            }
            Some(Pick::More(group)) => {
                let visible = self.thread_details.visible.entry(group).or_insert(INITIAL);
                *visible += PAGE;
            }
            Some(Pick::TogglePrevious) => {
                self.thread_details.previous_open = !self.thread_details.previous_open;
            }
            Some(Pick::Repository(pick)) => self.repositories_picked(ui.ctx(), &thread, pick),
            Some(Pick::Server(ServerPick::Open(server, intent))) => {
                // The panel opens where the card is.
                if intent == OpenIntent::Primary {
                    self.open_menu = None;
                }
                self.open_local_server(ui.ctx(), &server, intent);
            }
            Some(Pick::Server(ServerPick::Stop(server))) => self.stop_local_server(server),
            Some(Pick::Server(ServerPick::Show(count))) => {
                self.thread_details.servers = Some(count);
            }
            None => {}
        }
    }
}

impl App {
    /// Stops the thread `child`, a subagent of `parent`, the way `stop` says. Gives what the reply
    /// to it answers (`App::awaits_reply`).
    pub(crate) fn stop_subagent(&mut self, parent: &str, child: &str, stop: Stop) -> String {
        const FAILURE: &str = "Could not stop subagent";
        match stop {
            Stop::Native {
                thread_id,
                run_id,
                subagent_id,
            } => {
                let mut command = crate::model::command("subagent.stop", &thread_id);
                command["runId"] = json!(run_id);
                command["subagentId"] = json!(subagent_id);
                let key = command["commandId"].as_str().unwrap_or_default().to_owned();
                self.dispatch_titled(command, FAILURE);
                key
            }
            Stop::Thread { run_id } => {
                let mut command = crate::model::command("run.interrupt", child);
                command["runId"] = json!(run_id);
                command["holdQueue"] = json!(true);
                let key = command["commandId"].as_str().unwrap_or_default().to_owned();
                self.dispatch_titled(command, FAILURE);
                key
            }
            Stop::Workflow { subagent_id } => {
                let key = format!("stop-workflow:{subagent_id}");
                self.send_request(
                    key.clone(),
                    "orchestration.stopWorkflow",
                    json!({"threadId": parent, "subagentId": subagent_id}),
                );
                key
            }
        }
    }
}

/// An automation row: `py-1.5` around a 14px title and an 11px schedule.
const AUTOMATION_ROW: f32 = 48.0;

/// The only row of a card whose items are all hidden, or have nothing to say.
fn choose_items(ui: &Ui, rect: Rect) -> bool {
    let label = "Choose what to show";
    let response = ui.interact(rect, ui.id().with("choose-items"), Sense::click());
    widgets::name_button(&response, label);
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme::accent());
    }
    show_focus(ui, &response, rect, 6);
    info_row(ui, rect, "sliders-horizontal", label);
    response.clicked()
}

/// `ThreadDetailsSection`'s `border-t`.
fn section_rule(ui: &Ui, clip: Rect, y: f32) {
    ui.painter().rect_filled(
        Rect::from_min_size(Pos2::new(clip.left(), y), Vec2::new(clip.width(), 1.0)),
        0.0,
        theme::alpha(theme::border(), 0.65),
    );
}

/// A bound task: its calendar icon with the last outcome's dot, title and
/// schedule, Edit, Run now (not for webhooks) and the pause switch.
fn automation_row(
    ui: &mut Ui,
    rect: Rect,
    task: &serde_json::Value,
    now: chrono::DateTime<chrono::Utc>,
) -> Option<Pick> {
    let id = task["id"].as_str().unwrap_or_default().to_owned();
    let muted = theme::muted_foreground();
    let icon_center = Pos2::new(rect.left() + 10.0 + 8.0, rect.center().y);
    theme::paint_icon(
        ui,
        "calendar-clock",
        Rect::from_center_size(icon_center, Vec2::splat(16.0)),
        16.0,
        muted,
    );
    // `STATUS_DOT_CLASS`.
    let dot = match reported_run_status(task) {
        Some("queued") => Color32::from_rgb(245, 158, 11),
        Some("running") => Color32::from_rgb(14, 165, 233),
        Some("succeeded") => Color32::from_rgb(16, 185, 129),
        Some("failed") => Color32::from_rgb(251, 65, 74),
        _ => theme::alpha(muted, 0.4),
    };
    ui.painter()
        .circle_filled(icon_center + Vec2::new(7.0, -7.0), 3.0, dot);
    let enabled = task["enabled"] == true;
    let mut right = rect.right() - 10.0;
    let mut pick = None;
    if crate::ui::settings::switch(
        ui,
        right,
        rect.center().y,
        enabled,
        &format!("automation-{id}"),
        task["title"].as_str().unwrap_or("Automation"),
    ) {
        pick = Some(Pick::ToggleTask(id.clone(), !enabled));
    }
    right -= 30.0 + 6.0;
    if task["schedule"]["type"] != "webhook" {
        let run =
            Rect::from_center_size(Pos2::new(right - 12.0, rect.center().y), Vec2::splat(24.0));
        let running = task["lastRunStatus"] == "running";
        let tint = theme::alpha(muted, if running { 0.64 } else { 1.0 });
        if widgets::icon_button(
            ui,
            run,
            ("automation-run", &id),
            "play",
            14.0,
            tint,
            "Run now",
        )
        .clicked()
            && !running
        {
            pick = Some(Pick::RunTask(id.clone()));
        }
        right = run.left() - 2.0;
    }
    let edit = Rect::from_center_size(Pos2::new(right - 12.0, rect.center().y), Vec2::splat(24.0));
    if widgets::icon_button(
        ui,
        edit,
        ("automation-edit", &id),
        "pencil",
        14.0,
        muted,
        "Edit automation",
    )
    .clicked()
    {
        pick = Some(Pick::EditTask(id.clone()));
    }
    right = edit.left() - 6.0;
    let text_left = rect.left() + 10.0 + 16.0 + 10.0;
    widgets::text_in(
        ui,
        Rect::from_min_max(
            Pos2::new(text_left, rect.top() + 6.0),
            Pos2::new(right, rect.top() + 26.0),
        ),
        task["title"].as_str().unwrap_or_default(),
        font(14.0, Weight::Medium),
        theme::alpha(theme::foreground(), 0.8),
    );
    let next = task["nextRunAt"].as_str();
    let detail = format!(
        "{}{}",
        crate::ui::scheduled_tasks::schedule_label(&task["schedule"]),
        match (enabled, next) {
            (true, Some(at)) => format!(
                " · next {}",
                crate::ui::scheduled_tasks::relative_label(Some(at), now)
            ),
            (true, None) => String::new(),
            (false, _) => " · paused".to_owned(),
        }
    );
    widgets::text_in(
        ui,
        Rect::from_min_max(
            Pos2::new(text_left, rect.top() + 26.0),
            Pos2::new(right, rect.top() + 42.0),
        ),
        &detail,
        font(11.0, Weight::Regular),
        muted,
    );
    pick
}

/// A workspace row: the icon, then the label (`THREAD_DETAILS_PANEL_LOCKED_ROW_CLASS`).
fn info_row(ui: &Ui, rect: Rect, icon: &str, label: &str) {
    let muted = theme::muted_foreground();
    theme::paint_icon(
        ui,
        icon,
        Rect::from_center_size(
            Pos2::new(rect.left() + 10.0 + 8.0, rect.center().y),
            Vec2::splat(16.0),
        ),
        16.0,
        muted,
    );
    widgets::text_in(
        ui,
        Rect::from_min_max(
            Pos2::new(rect.left() + 10.0 + 16.0 + 10.0, rect.top()),
            Pos2::new(rect.right() - 10.0, rect.bottom()),
        ),
        label,
        font(13.0, Weight::Medium),
        theme::alpha(theme::foreground(), 0.8),
    );
}

/// `ThreadRelationshipIcon`: what the row `rect` is of, and how it goes.
fn lineage_icon(ui: &Ui, rect: Rect, (icon, tint): (&str, Color32), status: Option<&str>) {
    let center = Pos2::new(rect.left() + 10.0 + 8.0, rect.center().y);
    let square = Rect::from_center_size(center, Vec2::splat(16.0));
    theme::paint_icon(ui, icon, square, 16.0, tint);
    let dot = center + Vec2::new(6.0, 6.0);
    let surface = widgets::menu_surface();
    ui.painter().circle_filled(dot, 5.0, surface);
    ui.painter().circle_filled(dot, 3.0, status_dot(status));
}

/// A lineage row (`ThreadDetailsControl` with `ThreadRelationshipIcon`); a
/// merge target pairs it with the merge button (`Some(can_merge)`).
fn lineage_row(
    ui: &Ui,
    rect: Rect,
    row: &Related,
    current: &str,
    status: Option<&str>,
    mark: Option<(&'static str, Color32)>,
    merge: Option<bool>,
) -> Option<Pick> {
    let parent = is_parent(&row.edge, current);
    let subagent = row.edge.kind == Kind::Subagent;
    let missing = row.shell.is_none();
    let open_rect = match merge {
        Some(_) => Rect::from_min_max(rect.min, Pos2::new(rect.right() - 32.0, rect.bottom())),
        None => rect,
    };
    let response = ui.interact(
        open_rect,
        ui.id().with(("lineage-row", &row.thread_id)),
        if missing {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    let hover_fill = theme::overlay(0.08);
    if response.hovered() && !missing {
        ui.painter()
            .rect_filled(open_rect, CornerRadius::same(8), hover_fill);
    }
    let muted = theme::muted_foreground();
    let kind = if parent {
        "corner-left-up"
    } else if row.side_chat {
        "messages-square"
    } else if subagent {
        "bot"
    } else {
        "git-fork"
    };
    let mark = mark.filter(|_| subagent && !parent);
    lineage_icon(ui, rect, mark.unwrap_or((kind, muted)), status);
    let failed = matches!(status, Some("failed" | "error"));
    let label = status_label(status);
    let label_font = font(11.0, Weight::Regular);
    let mut text_right = open_rect.right() - 10.0;
    // A working child's stop button takes the status's place on hover.
    let stopping = row.stop.is_some() && ui.rect_contains_pointer(rect);
    if stopping {
        let button = Rect::from_center_size(
            Pos2::new(rect.right() - 4.0 - 12.0, rect.center().y),
            Vec2::splat(24.0),
        );
        let tip = if matches!(row.stop, Some(Stop::Workflow { .. })) {
            "Stop workflow"
        } else {
            "Stop subagent"
        };
        let response = ui
            .interact(
                button,
                ui.id().with(("lineage-stop", &row.thread_id)),
                Sense::click(),
            )
            .on_hover_text(tip);
        if response.hovered() {
            ui.painter()
                .rect_filled(button, CornerRadius::same(6), hover_fill);
        }
        theme::paint_icon(
            ui,
            "stop-square",
            button,
            12.0,
            Color32::from_rgb(251, 65, 74),
        );
        if response.clicked()
            && let Some(stop) = &row.stop
        {
            return Some(Pick::Stop(row.thread_id.clone(), stop.clone()));
        }
        text_right = button.left() - 6.0;
    } else if merge.is_none() {
        let width = widgets::text_width(ui, label, label_font.clone());
        widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(text_right - width, rect.top()),
                Pos2::new(text_right + 1.0, rect.bottom()),
            ),
            label,
            label_font,
            if failed {
                Color32::from_rgb(251, 65, 74)
            } else {
                muted
            },
        );
        text_right -= width + 10.0;
    }
    let title = match &row.shell {
        Some((title, _)) if subagent => crate::model::subagent_display_title(title),
        Some((title, _)) => title.clone(),
        None => row.thread_id.clone(),
    };
    widgets::text_in(
        ui,
        Rect::from_min_max(
            Pos2::new(rect.left() + 10.0 + 16.0 + 10.0, rect.top()),
            Pos2::new(text_right, rect.bottom()),
        ),
        &title,
        font(13.0, Weight::Medium),
        theme::alpha(theme::foreground(), 0.85),
    );
    let relationship = match (row.edge.kind, parent) {
        (Kind::Transfer, _) => "context transfer",
        (Kind::Subagent, true) => "parent agent",
        (Kind::Subagent, false) => "subagent",
        (Kind::Fork, true) => "parent thread",
        (Kind::Fork, false) => "fork",
    };
    let hint = if missing {
        "This related thread is unavailable".to_owned()
    } else {
        format!("Open {relationship} in this chat")
    };
    let response = response
        .on_hover_cursor(if missing {
            CursorIcon::Default
        } else {
            CursorIcon::PointingHand
        })
        .on_hover_text(hint);
    if let Some(intent) = open_intent(ui, &response).filter(|_| !missing) {
        return Some(Pick::Open(row.thread_id.clone(), intent));
    }
    if let Some(can_merge) = merge {
        // `THREAD_DETAILS_PANEL_SPLIT_SEPARATOR_CLASS`, then the merge button.
        ui.painter().rect_filled(
            Rect::from_center_size(
                Pos2::new(open_rect.right(), rect.center().y),
                Vec2::new(1.0, 16.0),
            ),
            0.0,
            theme::alpha(theme::border(), 0.65),
        );
        let button = Rect::from_min_max(Pos2::new(rect.right() - 32.0, rect.top()), rect.max);
        let response = ui.interact(
            button,
            ui.id().with(("merge-back", &row.thread_id)),
            if can_merge {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        if response.hovered() && can_merge {
            ui.painter()
                .rect_filled(button, CornerRadius::same(8), hover_fill);
        }
        theme::paint_icon(
            ui,
            "git-merge",
            Rect::from_center_size(button.center(), Vec2::splat(12.0)),
            12.0,
            theme::alpha(muted, if can_merge { 1.0 } else { 0.64 }),
        );
        let tip = if !can_merge {
            "Complete a run in this fork before merging it back".to_owned()
        } else if missing {
            "Merge this conversation back into its source".to_owned()
        } else {
            format!("Merge this conversation back into {title}")
        };
        if response.on_hover_text(tip).clicked() && can_merge {
            return Some(Pick::Merge(row.thread_id.clone()));
        }
    }
    None
}

/// The tasks that linked machines run for `detail`. Each message sent to one is a task of its own:
/// its thread there has one row, with the one that says how it goes now
/// (`isPreferredRemoteSubagent`).
fn remote_tasks(detail: &Detail) -> Vec<&Subagent> {
    let at = |at: &str| crate::timeline::parse_time(at);
    let place = |task: &Subagent| {
        let working = match task.display_status() {
            "pending" => 1,
            status if active(status) => 2,
            _ => 0,
        };
        let updated = at(&task.updated_at);
        let started = task.started_at.as_deref().and_then(at).or(updated);
        (working, started, updated, task.id.clone())
    };
    let mut tasks: Vec<&Subagent> = Vec::new();
    let mut threads: HashMap<(&str, &str), usize> = HashMap::new();
    for task in &detail.subagents {
        let (None, Some(child)) = (&task.child_thread_id, &task.remote_child) else {
            continue;
        };
        // One whose thread cannot be read stands alone.
        let environment = child["environmentId"].as_str();
        let key = environment.zip(child["threadId"].as_str());
        match key.and_then(|key| threads.get(&key).copied()) {
            Some(shown) if place(task) >= place(tasks[shown]) => tasks[shown] = task,
            Some(_) => {}
            None => {
                threads.extend(key.map(|key| (key, tasks.len())));
                tasks.push(task);
            }
        }
    }
    tasks
}

/// `RemoteSubagentRow`: a task that a linked machine runs, whose thread is there.
fn remote_row(ui: &Ui, rect: Rect, task: &Subagent, mark: Option<(&'static str, Color32)>) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let muted = theme::muted_foreground();
    let status = task.display_status();
    let failed = matches!(status, "failed" | "error");
    lineage_icon(ui, rect, mark.unwrap_or(("bot", muted)), Some(status));
    // The other machine names itself.
    let machine = one_line(task.remote_label().unwrap_or("another machine"));
    let said = task
        .title
        .as_deref()
        .filter(|title| !title.trim().is_empty());
    let title = said.map_or("Subagent".into(), crate::model::subagent_display_title);
    let elapsed = crate::ui::lifecycle::elapsed(
        status,
        task.started_at.as_deref(),
        task.completed_at.as_deref(),
    );
    if elapsed.is_some() && active(status) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(1));
    }
    let state = elapsed.filter(|_| !failed);
    let state = state.unwrap_or_else(|| status_label(Some(status)).to_owned());
    // The machine's name gives way, in half of the row at most; how it goes stays whole.
    let small = font(11.0, Weight::Regular);
    let color = if failed {
        Color32::from_rgb(251, 65, 74)
    } else {
        muted
    };
    let ends = format!(" · {state}");
    let place = format!("on {machine}");
    let right = rect.right() - 10.0;
    let ends_width = widgets::text_width(ui, &ends, small.clone()).ceil();
    let place_width = widgets::text_width(ui, &place, small.clone()).ceil();
    let place_width = place_width.min(rect.width() / 2.0 - ends_width).max(0.0);
    let column = |left: f32, width: f32| {
        Rect::from_min_size(Pos2::new(left, rect.top()), Vec2::new(width, ROW))
    };
    let ends_left = right - ends_width;
    widgets::text_in(
        ui,
        column(ends_left, ends_width + 1.0),
        &ends,
        small.clone(),
        color,
    );
    let place_left = ends_left - place_width;
    widgets::text_in(ui, column(place_left, place_width), &place, small, color);
    let left = rect.left() + 10.0 + 16.0 + 10.0;
    widgets::text_in(
        ui,
        column(left, place_left - 10.0 - left),
        &title,
        font(13.0, Weight::Medium),
        theme::alpha(theme::foreground(), 0.85),
    );
    let response = ui.interact(rect, ui.id().with(("remote-row", &task.id)), Sense::hover());
    response.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Label,
            true,
            format!("{title}, {place}, {state}"),
        )
    });
    response.on_hover_text(format!(
        "{title}\nIts thread is on {machine}: open it there"
    ));
}

/// "Show N more" (`ThreadLineageRowList`).
fn show_more(ui: &Ui, rect: Rect, group: &str, count: usize) -> bool {
    let response = ui
        .interact(rect, ui.id().with(("lineage-more", group)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let color = if response.hovered() {
        theme::alpha(theme::foreground(), 0.8)
    } else {
        theme::alpha(theme::muted_foreground(), 0.7)
    };
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), theme::overlay(0.075));
    }
    theme::paint_icon(
        ui,
        "plus",
        Rect::from_center_size(
            Pos2::new(rect.left() + 10.0 + 8.0, rect.center().y),
            Vec2::splat(16.0),
        ),
        16.0,
        color,
    );
    widgets::text_in(
        ui,
        Rect::from_min_max(Pos2::new(rect.left() + 36.0, rect.top()), rect.max),
        &format!("Show {count} more"),
        font(14.0, Weight::Medium),
        color,
    );
    response.clicked()
}

/// `CollapsibleSectionHeader variant="panel"`.
fn section_toggle(ui: &Ui, rect: Rect, label: &str, open: bool) -> bool {
    let response = ui
        .interact(
            rect,
            ui.id().with(("lineage-previous", label)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    let muted = theme::muted_foreground();
    let width = widgets::text_in(
        ui,
        Rect::from_min_max(Pos2::new(rect.left() + 6.0, rect.top()), rect.max),
        label,
        font(11.0, Weight::Medium),
        if response.hovered() {
            theme::foreground()
        } else {
            muted
        },
    );
    theme::paint_icon(
        ui,
        if open {
            "chevron-down"
        } else {
            "chevron-right"
        },
        Rect::from_center_size(
            Pos2::new(rect.left() + 6.0 + width + 10.0, rect.center().y),
            Vec2::splat(12.0),
        ),
        12.0,
        muted,
    );
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(id: &str, parent: Option<(&str, &str)>, at: &str) -> std::sync::Arc<Thread> {
        let mut raw = json!({"id": id, "projectId": "p", "title": id, "createdAt": at,
            "updatedAt": at, "status": "completed", "modelSelection": {"instanceId": "codex", "model": "m"},
            "lineage": {"parentThreadId": null, "relationshipToParent": null, "rootThreadId": id}});
        if let Some((parent, kind)) = parent {
            raw["lineage"]["parentThreadId"] = json!(parent);
            raw["lineage"]["relationshipToParent"] = json!(kind);
        }
        std::sync::Arc::new(Thread::from_shell(&raw).unwrap())
    }

    #[test]
    fn lineage_lists_the_parent_first_then_the_newest() {
        let threads = vec![
            thread("root", None, "2026-01-01T00:00:00.000Z"),
            thread("me", Some(("root", "fork")), "2026-01-02T00:00:00.000Z"),
            thread("old", Some(("me", "fork")), "2026-01-03T00:00:00.000Z"),
            thread("new", Some(("me", "subagent")), "2026-01-04T00:00:00.000Z"),
        ];
        let detail = Detail::default();
        let mut rows = relationships(&threads, &detail, "me");
        order(&mut rows, "me", Some("root"));
        let ids: Vec<&str> = rows.iter().map(|r| r.thread_id.as_str()).collect();
        assert_eq!(ids, ["root", "new", "old"]);
        assert!(is_parent(&rows[0].edge, "me"));
        assert_eq!(rows[1].edge.kind, Kind::Subagent);
    }

    #[test]
    fn a_parked_child_waits_whatever_its_last_run_says() {
        let mut child =
            (*thread("c", Some(("me", "subagent")), "2026-01-01T00:00:00.000Z")).clone();
        child.latest_run_id = Some("r".into());
        let threads = [std::sync::Arc::new(child)];
        let status = |agent: Value| {
            let detail: Detail =
                serde_json::from_value(json!({"thread": {"id": "me"}, "subagents": [agent]}))
                    .unwrap();
            // With the child's thread at hand, and without.
            [&threads[..], &[]].map(|threads| {
                let rows = relationships(threads, &detail, "me");
                assert_eq!(rows.len(), 1);
                status_label(rows[0].edge.status.as_deref())
            })
        };
        let agent = json!({"id": "n", "childThreadId": "c", "status": "idle"});
        assert_eq!(status(agent.clone()), ["Done", "Idle"]);
        let mut parked = agent;
        parked["parked"] = json!(true);
        assert_eq!(status(parked), ["Waiting", "Waiting"]);
    }

    #[test]
    fn a_linked_machines_thread_has_one_row_that_says_how_it_goes_now() {
        let task = |id: &str, status: &str, minute: u32, child: Value| {
            json!({"id": id, "status": status, "remoteChild": child,
                "startedAt": format!("2026-01-01T00:{minute:02}:00Z"),
                "updatedAt": format!("2026-01-01T00:{minute:02}:30Z")})
        };
        let on = |thread: &str| json!({"environmentId": "e", "threadId": thread, "label": "S"});
        let shown = |tasks: Value| -> Vec<String> {
            let detail = json!({"thread": {"id": "me"}, "subagents": tasks});
            let detail: Detail = serde_json::from_value(detail).unwrap();
            remote_tasks(&detail)
                .iter()
                .map(|task| task.id.clone())
                .collect()
        };
        // The last message sent there, unless an earlier one is still worked on.
        assert_eq!(
            shown(json!([
                task("first", "completed", 1, on("a")),
                task("other", "running", 2, on("b")),
                task("last", "failed", 3, on("a")),
            ])),
            ["last", "other"]
        );
        let queued = task("queued", "pending", 3, on("a"));
        let works = task("works", "running", 1, on("a"));
        assert_eq!(shown(json!([queued, works])), ["works"]);
        assert_eq!(shown(json!([works, queued])), ["works"]);
        // The same thread id on another machine is another thread.
        let mut away = on("a");
        away["environmentId"] = json!("f");
        assert_eq!(
            shown(json!([works, task("away", "running", 1, away)])),
            ["works", "away"]
        );
        // What cannot be read stands alone; a child that is here is not remote.
        let mut here = task("here", "running", 1, on("a"));
        here["childThreadId"] = json!("c");
        assert_eq!(
            shown(json!([
                task("odd", "running", 1, json!(7)),
                task("odder", "from_the_future", 1, json!({"threadId": 4})),
                task("none", "running", 1, Value::Null),
                here,
            ])),
            ["odd", "odder"]
        );
        let unknown = Subagent {
            status: "from_the_future".into(),
            ..Default::default()
        };
        assert!(!Row::Remote(&unknown).settled());
        assert_eq!(status_label(Row::Remote(&unknown).status()), "Unknown");
    }

    #[test]
    fn working_children_stop_their_own_way() {
        let detail: Detail = serde_json::from_value(json!({"thread": {"id": "me"}, "subagents": [
            {"id": "n1", "runId": "r", "origin": "provider_native", "driver": "claudeAgent",
                "childThreadId": "c1", "status": "running", "startedAt": "2026-01-01T00:00:00Z",
                "nativeTaskRef": {"strength": "strong", "nativeId": "task"}},
            {"id": "n2", "runId": "r", "origin": "provider_native", "driver": "codex",
                "childThreadId": "c2", "status": "running", "startedAt": "2026-01-01T00:00:00Z"},
            {"id": "n3", "runId": "r", "origin": "app_owned", "driver": "codex",
                "childThreadId": "c3", "status": "completed", "startedAt": "2026-01-01T00:00:00Z"},
        ]}))
        .unwrap();
        let mut child =
            (*thread("c3", Some(("me", "subagent")), "2026-01-01T00:00:00.000Z")).clone();
        child.activity_run_status = Some(Some("running".into()));
        child.active_run_id = Some("cr".into());
        let shells: HashMap<&str, &Thread> = [("c3", &child)].into_iter().collect();
        assert_eq!(
            stop_of(&detail, "c1", &shells),
            Some(Stop::Native {
                thread_id: "me".into(),
                run_id: "r".into(),
                subagent_id: "n1".into(),
            })
        );
        // Codex's own children cannot be stopped one by one.
        assert_eq!(stop_of(&detail, "c2", &shells), None);
        // An app-owned child stops through the run its thread works on.
        assert_eq!(
            stop_of(&detail, "c3", &shells),
            Some(Stop::Thread {
                run_id: "cr".into()
            })
        );
    }

    #[test]
    fn merge_back_waits_for_a_finished_run() {
        let run = |ordinal: u64, status: &str| {
            json!({"id": format!("r{ordinal}"), "threadId": "me", "ordinal": ordinal,
                "status": status, "userMessageId": "m", "requestedAt": "1"})
        };
        let detail = |runs: Value| -> Detail {
            serde_json::from_value(json!({"thread": {"id": "me"}, "runs": runs})).unwrap()
        };
        assert_eq!(
            merge_back_run(&detail(json!([run(1, "completed"), run(2, "failed")])))
                .map(|r| r.id.as_str()),
            Some("r1")
        );
        assert!(merge_back_run(&detail(json!([run(1, "completed"), run(2, "running")]))).is_none());
    }
}
