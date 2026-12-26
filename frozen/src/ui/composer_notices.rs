//! The composer's notices (`ComposerBannerStack.tsx`, `ComposerBanner.tsx`,
//! `ChatView.tsx`'s `composerBannerItems`): the first notice attached above
//! the composer, the others behind it as a 12px peek that opens them on
//! hover. Ordered like upstream's `bannerPriority`: activity first, then
//! errors and warnings, then the other notices. Before them all, a server
//! that refused the key: nothing goes on until someone sees to it.
//!
//! Items: the server out of reach (`lost_server_notice`), a server older than
//! the one this client was built for (`PINNED_SERVER`: Pluto's server comes
//! from Nix, so there is no update button), subagents waiting on the user
//! (Open approval or Open question), a usage limit with its reset time
//! (Resume at reset, Snooze until reset, Resume with the fallback model), a
//! draft that starts on that model (`fallback_model`), a provider goal (Resume, Clear),
//! background work left running (Stop), what of it waits on the user, and a
//! local checkout whose branch changed since the thread ran there (Restore
//! branch, once the composer holds a draft), a project being cloned (Cancel;
//! failed or cancelled, Remove project and Retry), the thread's move to
//! another machine (`thread_handoff`), and the fresh session that the next
//! message starts (`composer/fresh_session.rs`). Not ported yet: the feedback
//! notices.

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use pluto_core::background_tasks::{self, KINDS};
use pluto_core::version::server_behind;
use serde_json::json;
use std::mem::{Discriminant, discriminant};

use crate::app::{App, LOST_OFFERS_ANOTHER, LOST_SHOWS, server_host};
use crate::model::{ModelSelection, PendingRequestSummary, Thread, needs_user_action};
use crate::theme::{self, Weight, font};
use crate::ui::composer::fresh_session;
use crate::ui::settings_parts::show_focus;
use crate::ui::thread_handoff::Act;
use crate::ui::thread_pane::{OpenIntent, open_intent};
use crate::ui::{request_wait, widgets};

/// `--chat-composer-drawer-inset`.
const INSET: f32 = 22.0;
/// The pluto-server version this client was built and checked against.
pub(crate) const PINNED_SERVER: &str = "0.1.0";

/// A notice's row (`density="comfortable"`: 24px at sm and 5px above and
/// below).
const ROW: f32 = 24.0;
const PAD: f32 = 5.0;
/// The least that the buttons leave to the title beside them.
const MIN_TITLE: f32 = 64.0;
/// The peek of the notices behind the front one.
const PEEK: f32 = 12.0;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Variant {
    Default,
    Info,
    Warning,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Priority {
    /// Nothing goes on until it is seen to.
    Blocking,
    Activity,
    Urgent,
    Notice,
}

#[derive(Clone)]
pub(crate) enum NoticeAction {
    ChangeServer,
    Reconnect,
    /// The messages that wait for the server are written again in the composer (`app/waiting.rs`).
    TakeBack,
    OpenThread(String),
    RestoreBranch(String),
    /// Sends a command as its own turn (`/goal resume`), leaving the draft.
    SendCommand(&'static str),
    StopBackground,
    /// Asks before it kills an agent that ignored Stop (`force_stop`).
    ForceStop,
    /// Turns the usage limit's auto-resume (`true`) or snooze on or off.
    LimitRecovery {
        auto_resume: bool,
    },
    /// Picks the model it holds for this composer.
    UseModel(ModelSelection),
    /// Resumes the thread its limit stopped, on the model it holds.
    ResumeWith(ModelSelection),
    /// A project clone's Cancel, Retry or Remove project.
    Clone {
        project: String,
        action: &'static str,
    },
    /// About the thread's move to another machine (`thread_handoff`).
    Move(Act),
}

/// What Cancel deletes.
const CANCEL_DELETES: &str = "Cancelling deletes what was downloaded.";
/// What Retry and Remove project do, once a clone failed: the server empties its folder first.
const LEFT_DELETED: &str = "Retry and Remove project delete what the clone left in its folder.";

impl NoticeAction {
    /// Tells the button from the others of its notice. Not by its label, which changes while what it
    /// asked is done: the keyboard would lose the button.
    fn key(&self) -> (Discriminant<Self>, Option<Discriminant<Act>>, &str) {
        let (act, word) = match self {
            Self::Move(act) => (Some(discriminant(act)), ""),
            Self::Clone { action, .. } => (None, *action),
            Self::SendCommand(text) => (None, *text),
            Self::LimitRecovery { auto_resume } => (None, if *auto_resume { "resume" } else { "" }),
            _ => (None, ""),
        };
        (discriminant(self), act, word)
    }

    /// What the button's label leaves out.
    fn about(&self) -> Option<&'static str> {
        let NoticeAction::Clone { action, .. } = self else {
            return None;
        };
        Some(match *action {
            "cancel" => CANCEL_DELETES,
            "retry" => "Deletes what the clone left in its folder, then starts again.",
            _ => "Removes the project and deletes what the clone left in its folder.",
        })
    }
}

#[derive(Clone)]
pub(crate) struct Notice {
    id: String,
    variant: Variant,
    priority: Priority,
    icon: &'static str,
    title: String,
    pub(super) description: Option<String>,
    /// The title's hover text.
    pub(super) tooltip: Option<String>,
    /// What it tells began then: how long ago shows beside its buttons.
    pub(super) since: Option<chrono::DateTime<chrono::Utc>>,
    pub(super) actions: Vec<(String, NoticeAction)>,
    pub(super) dismissable: bool,
    pub(super) dismiss_label: &'static str,
}

impl Notice {
    pub(super) fn new(
        id: String,
        variant: Variant,
        priority: Priority,
        icon: &'static str,
        title: String,
    ) -> Self {
        Self {
            id,
            variant,
            priority,
            icon,
            title,
            description: None,
            tooltip: None,
            since: None,
            actions: Vec::new(),
            dismissable: false,
            dismiss_label: "Dismiss warning",
        }
    }

    /// `bannerPriority`, after what blocks.
    fn rank(&self) -> u8 {
        match self.priority {
            Priority::Blocking => 0,
            Priority::Activity => 1,
            Priority::Urgent => 2,
            Priority::Notice if self.variant == Variant::Warning => 2,
            Priority::Notice => 3,
        }
    }
}

/// The line of a notice's title in what it covers.
fn title_row(notice: Rect) -> Rect {
    Rect::from_min_size(
        Pos2::new(notice.left() + 4.0, notice.top() + PAD),
        Vec2::new(notice.width() - 8.0, ROW),
    )
}

/// The room of a duration, the longest being "23h 59m".
const SINCE: f32 = 62.0;

/// Where the buttons of a notice go: beside its title, or on the lines under it where they would
/// leave it no room (`layout="wrap-actions"`).
fn action_rects(ui: &Ui, row: Rect, notice: &Notice) -> Vec<Rect> {
    let dismiss = if notice.dismissable { 26.0 } else { 0.0 };
    let medium = font(12.0, Weight::Medium);
    // What goes on for a while says so whole.
    let (since, title) = match notice.since {
        Some(_) => (
            SINCE,
            widgets::text_width(ui, &notice.title, medium.clone()),
        ),
        None => (0.0, MIN_TITLE),
    };
    let widths = notice
        .actions
        .iter()
        .map(|(label, _)| widgets::text_width(ui, label, medium.clone()) + 16.0);
    let widths: Vec<f32> = widths.collect();
    let of_line = |widths: &[f32]| widths.iter().map(|width| width + 2.0).sum::<f32>();
    let beside = row.width() - dismiss - since - of_line(&widths) - 28.0 - 8.0 >= title;
    let mut rects = Vec::with_capacity(widths.len());
    let mut left = &widths[..];
    let mut top = row.top() + 2.0;
    while !left.is_empty() {
        let mut count = left.len();
        if !beside {
            top += ROW;
            while count > 1 && of_line(&left[..count]) > row.width() {
                count -= 1;
            }
        }
        let (line, next) = left.split_at(count);
        let mut x = row.right() - of_line(line) + 2.0 - if beside { dismiss } else { 0.0 };
        for width in line {
            // One too long for its line is cut rather than out of the window.
            let width = width.min(row.width());
            x = x.max(row.left());
            rects.push(Rect::from_min_size(
                Pos2::new(x, top),
                Vec2::new(width, 24.0),
            ));
            x += width + 2.0;
        }
        left = next;
    }
    rects
}

/// The height of a notice `width` wide.
fn row_height(ui: &Ui, width: f32, notice: &Notice) -> f32 {
    let row = title_row(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 0.0)));
    let last = action_rects(ui, row, notice).pop();
    let lines = last.map_or(0.0, |button| button.top() - 2.0 - row.top());
    PAD + ROW + lines + PAD
}

/// `presentProviderGoal`: the title and, as description, the objective.
pub(crate) fn goal_title(goal: &serde_json::Value, working: bool) -> String {
    let status = match goal["status"].as_str().unwrap_or("active") {
        "active" if working => "Pursuing goal",
        "active" => "Goal set",
        "paused" => "Goal paused",
        "blocked" => "Goal blocked",
        "usage_limited" => "Goal hit a usage limit",
        "budget_limited" => "Goal reached its token budget",
        "complete" => "Goal complete",
        _ => "Pursuing goal",
    };
    let tokens = |n: u64| match n {
        0..1000 => n.to_string(),
        1000..1_000_000 => format!("{}k", (n as f64 / 1000.0).round()),
        _ => {
            let m = format!("{:.1}", n as f64 / 1_000_000.0);
            format!("{}m", m.trim_end_matches(".0"))
        }
    };
    let mut usage = Vec::new();
    if let Some(used) = goal["tokensUsed"].as_u64().filter(|n| *n > 0) {
        usage.push(match goal["tokenBudget"].as_u64() {
            Some(budget) => format!("{} / {} tokens", tokens(used), tokens(budget)),
            None => format!("{} tokens", tokens(used)),
        });
    }
    if let Some(seconds) = goal["timeUsedSeconds"].as_u64().filter(|s| *s >= 60) {
        usage.push(if seconds >= 3600 {
            format!("{}h {}m", seconds / 3600, seconds % 3600 / 60)
        } else {
            format!("{}m", seconds / 60)
        });
    }
    if let Some(checks) = goal["checks"].as_u64().filter(|n| *n > 0) {
        usage.push(format!(
            "{checks} check{}",
            if checks == 1 { "" } else { "s" }
        ));
    }
    if usage.is_empty() {
        status.to_owned()
    } else {
        format!("{status} · {}", usage.join(" · "))
    }
}

/// `presentPendingBackgroundWork`: of `tasks` that `thread` left in the background, the title, the
/// description and whether its agent waits for them.
pub(crate) fn background_work(
    thread: &Thread,
    mut tasks: Vec<&serde_json::Value>,
) -> Option<(String, Option<String>, bool)> {
    if tasks.is_empty() {
        return None;
    }
    // A kind this version does not know is a background task.
    let is = |t: &serde_json::Value, noun: &str| background_tasks::noun(t) == noun;
    tasks.sort_by_key(|t| KINDS.iter().position(|(_, noun)| is(t, noun)));
    let waiting = tasks.iter().any(|task| thread.awaits(task));
    let verb = if waiting { "Waiting on" } else { "Running" };
    let title = if let [task] = tasks.as_slice() {
        match (background_tasks::description(task), waiting) {
            (Some(label), true) if task["kind"] == "monitor" => label.to_owned(),
            (Some(label), true) => format!("Waiting on {} {label}", background_tasks::noun(task)),
            (None, true) => format!("Waiting on a {}", background_tasks::noun(task)),
            (Some(label), false) => format!("Running: {label}"),
            (None, false) => format!("Running a {}", background_tasks::noun(task)),
        }
    } else {
        let counts: Vec<String> = KINDS
            .iter()
            .filter_map(|(_, noun)| {
                let n = tasks.iter().filter(|t| is(t, noun)).count();
                (n > 0).then(|| format!("{n} {noun}{}", if n == 1 { "" } else { "s" }))
            })
            .collect();
        let list = match counts.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            _ => counts.join(""),
        };
        format!("{verb} {list}")
    };
    let single_plain = tasks.len() == 1 && tasks[0]["childThreadId"].as_str().is_none();
    let description = (!single_plain).then(|| {
        tasks
            .iter()
            .map(|task| background_tasks::label(task))
            .collect::<Vec<_>>()
            .join(", ")
    });
    Some((title, description, waiting))
}

fn colors(variant: Variant) -> (Color32, Color32) {
    match variant {
        Variant::Warning => (
            theme::mix(theme::background(), theme::warning(), 0.1),
            theme::mix(theme::background(), theme::warning(), 0.35),
        ),
        Variant::Info | Variant::Default => (theme::shade(16), theme::shade(28)),
    }
}

/// A subagent or a side chat below the open thread, waiting on the user.
struct ChildInput {
    id: String,
    title: String,
    /// It asks for an approval, else for an answer or for something to do.
    approval: bool,
    /// A card to answer, rather than something to do elsewhere.
    card: bool,
    side_chat: bool,
}

/// `childThreadInputsTitle`.
fn child_inputs_title(children: &[ChildInput]) -> String {
    let need = match children.iter().filter(|c| c.approval).count() {
        0 => "input",
        n if n == children.len() => "approval",
        _ => "you",
    };
    let side_chats = children.iter().filter(|c| c.side_chat).count();
    let (one, many) = match side_chats {
        0 => ("Subagent", "subagents"),
        n if n == children.len() => ("Side chat", "side chats"),
        _ => ("Thread", "threads"),
    };
    match children.len() {
        1 => format!("{one} needs {need}"),
        count => format!("{count} {many} need {need}"),
    }
}

/// `childInputNowItem`.
fn child_inputs_notice(children: &[ChildInput]) -> Option<Notice> {
    let first = children.first()?;
    let mut notice = Notice::new(
        format!("child-input:{}", first.id),
        Variant::Info,
        Priority::Activity,
        if first.approval {
            "shield-question"
        } else {
            "message-circle"
        },
        child_inputs_title(children),
    );
    let titles: Vec<_> = children.iter().map(|child| child.title.as_str()).collect();
    notice.description = Some(titles.join(", "));
    let open = match first {
        ChildInput { card: false, .. } => "Open thread",
        ChildInput { approval: true, .. } => "Open approval",
        _ => "Open question",
    };
    notice
        .actions
        .push((open.into(), NoticeAction::OpenThread(first.id.clone())));
    Some(notice)
}

/// The notice on the work that `thread` left in the background; its Stop is on its way while this
/// is among `App::notice_busy`.
fn background_id(thread: &Thread) -> String {
    format!("background-work:{}", thread.id)
}

impl App {
    /// The button that stops all that `thread` left in the background.
    fn stop_background(&self, thread: &Thread) -> (String, NoticeAction) {
        let stopping = self.notice_busy.contains(&background_id(thread));
        let label = if stopping { "Stopping..." } else { "Stop" };
        (label.into(), NoticeAction::StopBackground)
    }

    /// The threads below the open one waiting on the user
    /// (`childThreadInputsAtom`).
    fn child_inputs(&self, parent: &str) -> Vec<ChildInput> {
        let threads = &self.state.threads;
        threads
            .asking_parent()
            .filter_map(|t| {
                // Up the lineage to the open thread.
                let mut current = t.lineage.parent_thread_id.as_deref();
                let mut steps = 0;
                while let Some(id) = current {
                    if id == parent {
                        let request = t.pending_runtime_request.as_ref();
                        return Some(ChildInput {
                            id: t.id.clone(),
                            title: t.title.clone(),
                            approval: t.has_pending_approvals,
                            card: request.is_some_and(PendingRequestSummary::is_card),
                            side_chat: t.is_side_chat(),
                        });
                    }
                    steps += 1;
                    if steps > 64 {
                        return None;
                    }
                    current = threads
                        .get(id)
                        .filter(|p| p.is_subagent() || p.is_side_chat())
                        .and_then(|p| p.lineage.parent_thread_id.as_deref());
                }
                None
            })
            .collect()
    }

    /// The server out of reach for 2 s, and when it is tried again. After 20 s, Change server is the
    /// single environment's Disconnect. A server that refused the key is tried again only when the
    /// window comes back or the button asks: its notice waits for nothing, comes first and says why.
    fn lost_server_notice(&self) -> Option<Notice> {
        let lost = self.link.lost()?;
        let out = lost.since.elapsed();
        if out < LOST_SHOWS && !lost.refused {
            return None;
        }
        let next = self.link.next_try();
        let wait = next.map(|at| at.saturating_duration_since(std::time::Instant::now()));
        let (state, description, retry) = match wait {
            None if self.link.connection().is_none() => {
                ("offline", lost.error.clone(), "Reconnect")
            }
            // Refused until the server says otherwise.
            _ if lost.refused => ("reconnecting", lost.error.clone(), "Retry now"),
            // The hour told before is past, or about to be.
            Some(_) if self.link.slept() => ("reconnecting", "Next try soon".into(), "Retry now"),
            // A time, since nothing redraws to count the seconds down.
            Some(wait) if wait >= std::time::Duration::from_secs(60) => {
                let at = widgets::hour_minute(chrono::Local::now() + wait);
                ("reconnecting", format!("Next try at {at}"), "Retry now")
            }
            // Also while a try is on its way: many fail at once, and other words would flash.
            _ => (
                "reconnecting",
                "Next try within a minute".into(),
                "Retry now",
            ),
        };
        let priority = if lost.refused {
            Priority::Blocking
        } else {
            Priority::Notice
        };
        let mut notice = Notice::new(
            "environment-unavailable".into(),
            Variant::Warning,
            priority,
            "wifi-off",
            format!("{} is {state}", server_host(self.link.address())),
        );
        // A narrow window has little room for it, or none.
        notice.tooltip = Some(description.clone());
        notice.description = Some(description);
        // The buttons end at the right: the retry comes last, so that Change server never appears
        // under the pointer about to press it.
        if out >= LOST_OFFERS_ANOTHER || lost.refused {
            let change = ("Change server".into(), NoticeAction::ChangeServer);
            notice.actions.push(change);
        }
        notice.actions.push((retry.into(), NoticeAction::Reconnect));
        Some(notice)
    }

    /// The messages of the composer whose receipt did not come, which go again by themselves.
    fn waiting_notice(&self, draft: bool) -> Option<Notice> {
        let waiting = self.waiting_here(draft);
        let title = match waiting.as_slice() {
            [] => return None,
            [_] => "Your message waits for the server".into(),
            several => format!("{} messages wait for the server", several.len()),
        };
        let mut notice = Notice::new(
            "messages-waiting".into(),
            Variant::Info,
            Priority::Urgent,
            "clock",
            title,
        );
        let first = self.drafts.held(&waiting[0]);
        let first = first.and_then(|held| held.text.lines().find(|line| !line.trim().is_empty()));
        notice.description = Some(first.unwrap_or("Sent again by itself").trim().to_owned());
        notice.tooltip = Some("Sent again by itself once the server answers.".into());
        notice
            .actions
            .push(("Take back".into(), NoticeAction::TakeBack));
        Some(notice)
    }

    /// The page of a new thread whose first message waits for the server: that notice alone, the
    /// thread having no composer yet. Whether there is one.
    pub(crate) fn waiting_launch(&mut self, ui: &mut Ui, body: Rect) -> bool {
        let Some(notice) = self.waiting_notice(false) else {
            return false;
        };
        let width = self
            .chat_max_width()
            .min(body.width() - 2.0 * theme::WORKSPACE_GUTTER);
        let size = Vec2::new(width, row_height(ui, width, &notice));
        let rect = Rect::from_center_size(body.center().round(), size.round());
        let (fill, outline) = colors(notice.variant);
        ui.painter().rect(
            rect,
            CornerRadius::same(16),
            fill,
            Stroke::new(1.0, outline),
            StrokeKind::Inside,
        );
        let ready = self.notices_read(ui.ctx(), std::slice::from_ref(&notice));
        self.notice_row(ui, &notice, rect, ready);
        true
    }

    /// Whether the buttons of `notices` take a press: they come, move and change what they offer by
    /// themselves.
    fn notices_read(&self, ctx: &egui::Context, notices: &[Notice]) -> bool {
        let offers = notices.iter().map(|notice| {
            let labels: Vec<_> = notice.actions.iter().map(|(label, _)| label).collect();
            (&notice.id, labels)
        });
        let offers: Vec<_> = offers.collect();
        let thread = self.current_thread().map(|thread| thread.id.clone());
        let place = ("composer-notices", self.in_panel());
        // They stand over the request that has the composer, and come down as it ends.
        let shown = (thread, self.requests_ready.request, offers);
        request_wait::takes_presses(ctx, place, shown)
    }

    /// The notices of the open composer, front first.
    pub(crate) fn composer_notices(&self, draft: bool) -> Vec<Notice> {
        let mut notices = Vec::from_iter(self.waiting_notice(draft));
        let thread = if draft { None } else { self.current_thread() };
        let working = thread.as_ref().is_some_and(|t| t.is_running());
        // A usage limit: the reset time it waits for, and what to do then.
        if let Some(thread) = &thread
            && let Some(runtime) = &thread.runtime
            && runtime.status == "failed"
            && runtime.last_error_class.as_deref() == Some("usage_limit")
            && let Some(run) = &thread.latest_run
        {
            let reset = runtime.usage_limit_reset_at.clone();
            let mut notice = Notice::new(
                format!("usage-limit-recovery:{}", run.run_id),
                Variant::Warning,
                Priority::Urgent,
                "gauge",
                "Usage limit reached".into(),
            );
            notice.description = Some(
                match reset.as_deref().and_then(crate::timeline::parse_time) {
                    Some(at) => format!(
                        "Resets {}",
                        at.with_timezone(&chrono::Local).format("%x, %X")
                    ),
                    None => "Reset time unavailable; retry manually".into(),
                },
            );
            let stopped = run
                .completed_at
                .as_deref()
                .unwrap_or(&thread.updated_at)
                .to_owned();
            let later = reset
                .as_deref()
                .and_then(crate::timeline::parse_time)
                .zip(crate::timeline::parse_time(&stopped))
                .is_some_and(|(reset, stopped)| reset > stopped);
            if later && let Some(reset) = &reset {
                let recovery = thread.limit_recovery.as_ref();
                let same = recovery.is_some_and(|r| {
                    r["runId"] == run.run_id.as_str() && r["resetAt"] == reset.as_str()
                });
                let scheduled = same && recovery.is_some_and(|r| r["autoResume"] == true);
                let snoozed = same
                    && recovery.is_some_and(|r| r["snooze"] == true)
                    && thread.snoozed_until.as_deref() == Some(reset.as_str());
                let busy = self.notice_busy.contains(&notice.id);
                notice.actions.push((
                    if busy {
                        "Saving...".into()
                    } else if scheduled {
                        "Cancel auto-resume".into()
                    } else {
                        "Resume at reset".into()
                    },
                    NoticeAction::LimitRecovery { auto_resume: true },
                ));
                let passed = crate::timeline::parse_time(reset).is_some_and(|at| at <= self.now);
                if !snoozed && !passed {
                    notice.actions.push((
                        if busy {
                            "Saving..."
                        } else {
                            "Snooze until reset"
                        }
                        .into(),
                        NoticeAction::LimitRecovery { auto_resume: false },
                    ));
                }
            }
            if let Some(fallback) = self.resume_fallback() {
                let label = format!("Resume with {}", self.model_label(&fallback).0);
                notice
                    .actions
                    .push((label, NoticeAction::ResumeWith(fallback)));
            }
            notices.push(notice);
        }
        notices.extend(self.lost_server_notice());
        // A server older than the one this client expects.
        if let Some(server) = self.state.config["environment"]["serverVersion"].as_str()
            && server_behind(server, PINNED_SERVER)
        {
            let environment = self.state.config["environment"]["environmentId"]
                .as_str()
                .unwrap_or_default();
            let mut notice = Notice::new(
                format!("server-version:{environment}:{PINNED_SERVER}:{server}"),
                Variant::Default,
                Priority::Notice,
                "download",
                "Server update available".into(),
            );
            notice.tooltip = Some(format!("server {server} → {PINNED_SERVER}"));
            notice.description = Some("Update pluto-server to stay in sync".into());
            notice.dismissable = true;
            notice.dismiss_label = "Dismiss update notice";
            notices.push(notice);
        }
        if draft {
            notices.extend(self.fallback_notice());
        }
        // The open project's clone (`ProjectCloneSnapshot`).
        let project = thread
            .as_ref()
            .map(|t| t.project_id.clone())
            .or_else(|| self.draft_project().map(|p| p.id));
        if let Some(snapshot) = project
            .as_ref()
            .and_then(|id| self.clones.iter().find(|c| c["projectId"] == id.as_str()))
            && let Some(notice) = clone_notice(snapshot)
        {
            notices.push(notice);
        }
        if let Some(thread) = &thread {
            notices.extend(self.move_notice(thread));
            // Before the other activities, which would hide it.
            notices.extend(self.stopping_notice(thread));
            // Work a run left going, what only the user can end apart: it comes first, and one Stop
            // stops both.
            let (asks, left): (Vec<_>, Vec<_>) = if working {
                Default::default()
            } else {
                let tasks = thread.pending_background_tasks.iter();
                tasks.partition(|task| needs_user_action(task))
            };
            let waits = (!asks.is_empty()).then(|| {
                let mut notice = Notice::new(
                    format!("user-action:{}", thread.id),
                    Variant::Info,
                    Priority::Activity,
                    "message-circle-question-mark",
                    "Waiting on you".into(),
                );
                let labels: Vec<&str> = asks.into_iter().map(background_tasks::label).collect();
                notice.description = Some(labels.join(", "));
                notice
                    .actions
                    .extend(left.is_empty().then(|| self.stop_background(thread)));
                notice
            });
            // A card of the thread's own hides what is asked below. What it waits for without one
            // does not: an approval below comes before it, as in the thread's row.
            let children = self.child_inputs(&thread.id);
            let approval = children.iter().any(|child| child.approval);
            let card = thread.pending_runtime_request.as_ref();
            let card = card.is_some_and(PendingRequestSummary::is_card);
            let below = child_inputs_notice(&children).filter(|_| !card);
            let (first, second) = if approval {
                (below, waits)
            } else {
                (waits, below)
            };
            notices.extend(first);
            notices.extend(second);
            // A provider goal: where it stands, and resuming or clearing it.
            if let Some(goal) = &thread.goal {
                let mut notice = Notice::new(
                    format!("goal:{}", thread.id),
                    Variant::Default,
                    Priority::Activity,
                    "target",
                    goal_title(goal, working),
                );
                notice.description = goal["objective"].as_str().map(str::to_owned);
                if !working {
                    let status = goal["status"].as_str().unwrap_or("active");
                    if status != "active" && status != "complete" {
                        notice
                            .actions
                            .push(("Resume".into(), NoticeAction::SendCommand("/goal resume")));
                    }
                    notice
                        .actions
                        .push(("Clear".into(), NoticeAction::SendCommand("/goal clear")));
                }
                notices.push(notice);
            }
            if let Some((title, description, waiting)) = background_work(thread, left) {
                let mut notice = Notice::new(
                    background_id(thread),
                    Variant::Default,
                    Priority::Activity,
                    if waiting { "__dot-pulse" } else { "__dot" },
                    title,
                );
                notice.description = description;
                notice.actions.push(self.stop_background(thread));
                notices.push(notice);
            }
        }
        if let Some(thread) = &thread
            && let Some(was) = self.branch_mismatch(thread)
        {
            let key = format!("branch-mismatch:{}:{was}", thread.id);
            // Shown once the composer holds a draft, then while it lasts.
            let has_draft = !self.composer.trim().is_empty()
                || !self.composer_images.is_empty()
                || !self.composer_files.is_empty();
            let revealed = self.revealed_notices.borrow().contains(&key);
            if has_draft || revealed {
                self.revealed_notices.borrow_mut().insert(key.clone());
                let current = self.workspace_branch().unwrap_or_default();
                let restoring = self.restoring_branch.as_deref() == Some(thread.id.as_str());
                let mut notice = Notice::new(
                    key,
                    Variant::Info,
                    Priority::Notice,
                    "git-branch",
                    format!("Branch changed — was {was}"),
                );
                notice.tooltip = Some(format!(
                    "This thread last ran on {was}. Sending will continue on {current}."
                ));
                notice.actions.push((
                    if restoring {
                        "Restoring..."
                    } else {
                        "Restore branch"
                    }
                    .into(),
                    NoticeAction::RestoreBranch(was),
                ));
                notice.dismissable = true;
                notice.dismiss_label = "Dismiss branch change notice";
                notices.push(notice);
            }
        }
        notices.extend(self.fresh_session_notice().filter(|_| !draft));
        notices.retain(|n| !self.dismissed_notices.contains(&n.id));
        notices.sort_by_key(Notice::rank);
        notices
    }

    /// `localCheckoutBranchMismatch`: a thread on the project's own
    /// checkout whose branch is not the checkout's current one.
    fn branch_mismatch(&self, thread: &Thread) -> Option<String> {
        if thread.worktree_path.is_some() {
            return None;
        }
        let was = thread.branch.clone()?;
        let current = self.workspace_branch()?;
        (current != was).then_some(was)
    }

    /// The height the notices take above the other banners.
    pub(crate) fn notices_height(ui: &Ui, width: f32, notices: &[Notice]) -> f32 {
        let Some(front) = notices.first() else {
            return 0.0;
        };
        let peek = if notices.len() > 1 { PEEK } else { 0.0 };
        row_height(ui, width - 2.0 * INSET, front) + peek
    }

    /// Draws the notices with their bottom at `bottom` (the top of what sits
    /// under them), over the composer `surface`'s width.
    pub(crate) fn paint_notices(
        &mut self,
        ui: &mut Ui,
        surface: Rect,
        bottom: f32,
        notices: &[Notice],
    ) {
        let Some(front) = notices.first() else {
            return;
        };
        let ready = self.notices_read(ui.ctx(), notices);
        let left = surface.left() + INSET;
        let right = surface.right() - INSET;
        let height = |notice: &Notice| row_height(ui, right - left, notice);
        let front_height = height(front);
        let front_rect = Rect::from_min_max(
            Pos2::new(left, bottom - front_height),
            Pos2::new(right, bottom + crate::ui::requests_panel::OVERLAP),
        );
        // The others peek behind it; hovering the peek lays them out above.
        let rest = &notices[1..];
        let mut expanded = false;
        if !rest.is_empty() {
            let peek = Rect::from_min_max(
                Pos2::new(left + front_rect.width() * 0.02, front_rect.top() - PEEK),
                Pos2::new(right - front_rect.width() * 0.02, front_rect.top() + 4.0),
            );
            let (fill, outline) = colors(rest[0].variant);
            ui.painter().rect(
                peek,
                CornerRadius {
                    nw: 16,
                    ne: 16,
                    sw: 0,
                    se: 0,
                },
                fill,
                Stroke::new(1.0, outline),
                StrokeKind::Inside,
            );
            let heights: Vec<f32> = rest.iter().map(height).collect();
            let stack_height = heights.iter().map(|height| height + 8.0).sum::<f32>();
            let stack = Rect::from_min_max(
                Pos2::new(left, peek.top() - stack_height),
                Pos2::new(right, peek.bottom()),
            );
            let state = ui.id().with("notice-stack-open");
            let was_open = ui.data(|d| d.get_temp::<bool>(state)).unwrap_or(false);
            let hovered =
                ui.rect_contains_pointer(peek) || (was_open && ui.rect_contains_pointer(stack));
            ui.data_mut(|d| d.insert_temp(state, hovered));
            expanded = hovered;
            if expanded {
                let mut top = stack.top();
                for (notice, height) in rest.iter().zip(heights) {
                    let rect =
                        Rect::from_min_size(Pos2::new(left, top), Vec2::new(right - left, height));
                    let (fill, outline) = colors(notice.variant);
                    ui.painter().rect(
                        rect,
                        CornerRadius::same(16),
                        fill,
                        Stroke::new(1.0, outline),
                        StrokeKind::Inside,
                    );
                    self.notice_row(ui, notice, rect, ready);
                    top = rect.bottom() + 8.0;
                }
            }
        }
        let (fill, outline) = colors(front.variant);
        ui.painter().rect(
            front_rect,
            CornerRadius {
                nw: 16,
                ne: 16,
                sw: 0,
                se: 0,
            },
            fill,
            Stroke::new(1.0, outline),
            StrokeKind::Inside,
        );
        let row = Rect::from_min_size(front_rect.min, Vec2::new(front_rect.width(), front_height));
        let _ = expanded;
        self.notice_row(ui, front, row, ready);
    }

    /// One notice's row: icon, title, description, actions, dismiss. The actions wait until they
    /// are `ready`.
    fn notice_row(&mut self, ui: &mut Ui, notice: &Notice, rect: Rect, ready: bool) {
        let painter = ui.painter().clone();
        let row = title_row(rect);
        // Icons are muted (`[&>svg]:size-3`); running work is a dot,
        // pulsing while it waits.
        let tone = theme::muted_foreground();
        let icon_center = Pos2::new(row.left() + 12.0, row.center().y);
        match notice.icon {
            "__dot" | "__dot-pulse" => {
                let pulse = notice.icon == "__dot-pulse";
                let alpha = if pulse {
                    let t = ui.input(|i| i.time) % 2.0;
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(330));
                    // `steps(6)` from 1 to 0.5 and back over 2 s.
                    let step = (t / 2.0 * 6.0).floor() / 6.0;
                    1.0 - 0.5 * (1.0 - (step * 2.0 - 1.0).abs()) as f32
                } else {
                    1.0
                };
                painter.circle_filled(icon_center, 3.0, theme::alpha(theme::foreground(), alpha));
            }
            icon => theme::paint_icon(
                ui,
                icon,
                Rect::from_center_size(icon_center, Vec2::splat(12.0)),
                12.0,
                tone,
            ),
        }
        // Actions from the right: dismiss, then the buttons.
        let mut right = row.right();
        let mut clicked: Option<(NoticeAction, OpenIntent)> = None;
        let mut dismissed = false;
        if notice.dismissable {
            let close =
                Rect::from_min_size(Pos2::new(right - 24.0, row.top() + 2.0), Vec2::splat(24.0));
            let response = ui
                .interact(
                    close,
                    ui.id().with(("notice-dismiss", &notice.id)),
                    Sense::click(),
                )
                .on_hover_text(notice.dismiss_label);
            widgets::name_button(&response, notice.dismiss_label);
            show_focus(ui, &response, close, 6);
            if response.hovered() {
                painter.rect_filled(close, CornerRadius::same(6), theme::accent());
            }
            theme::paint_icon(
                ui,
                "x",
                Rect::from_center_size(close.center(), Vec2::splat(14.0)),
                14.0,
                theme::muted_foreground(),
            );
            dismissed = response.clicked();
            right = close.left() - 2.0;
        }
        let label_font = font(12.0, Weight::Medium);
        let buttons = action_rects(ui, row, notice);
        for ((label, action), button) in notice.actions.iter().zip(buttons) {
            let response = ui
                .interact(
                    button,
                    ui.id().with(("notice-action", &notice.id, action.key())),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            widgets::name_button(&response, label);
            show_focus(ui, &response, button, 6);
            let response = match action.about() {
                Some(about) => response.on_hover_text(about),
                None => response,
            };
            request_wait::tell_ready(&response, ready);
            request_wait::faded(ui, ready, |ui| {
                if response.hovered() {
                    let corners = CornerRadius::same(6);
                    ui.painter().rect_filled(button, corners, theme::accent());
                }
                let galley = widgets::galley_truncated(
                    ui,
                    label,
                    label_font.clone(),
                    theme::foreground(),
                    16.0,
                    button.width() - 15.0,
                );
                ui.painter().galley(
                    Pos2::new(button.left() + 8.0, button.top() + 4.0),
                    galley,
                    theme::foreground(),
                );
            });
            // On its own line, it takes nothing from the title.
            if button.top() < row.bottom() {
                right = right.min(button.left() - 2.0);
            }
            // The other buttons of the mouse are for what opens a thread.
            let opens = matches!(action, NoticeAction::OpenThread(_));
            if let Some(intent) = open_intent(ui, &response)
                && (opens || response.clicked())
                && ready
            {
                clicked = Some((action.clone(), intent));
            }
        }
        if let Some(since) = notice.since {
            let elapsed = (self.now - since).num_seconds();
            let elapsed = crate::ui::lifecycle::elapsed_label(elapsed);
            let small = font(12.0, Weight::Regular);
            let width = widgets::text_width(ui, &elapsed, small.clone()).ceil();
            let at = Rect::from_min_max(
                Pos2::new(right - 6.0 - width, row.top()),
                Pos2::new(right - 6.0, row.bottom()),
            );
            widgets::text_in(ui, at, &elapsed, small, theme::muted_foreground());
            right = at.left();
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        }
        // The title, then the muted description, cut to the room left.
        let text_left = row.left() + 28.0;
        let room = (right - 8.0 - text_left).max(0.0);
        let title_font = font(12.0, Weight::Medium);
        let title = widgets::galley_truncated(
            ui,
            &notice.title,
            title_font.clone(),
            theme::foreground(),
            16.0,
            room,
        );
        let title_width = title.size().x;
        let title_rect =
            Rect::from_min_size(Pos2::new(text_left, row.center().y - 8.0), title.size());
        painter.galley(title_rect.min, title, theme::foreground());
        if let Some(tooltip) = &notice.tooltip {
            ui.interact(
                title_rect,
                ui.id().with(("notice-title", &notice.id)),
                Sense::hover(),
            )
            .on_hover_text(tooltip);
        }
        if let Some(description) = &notice.description {
            let left = text_left + title_width + 6.0;
            let room = (right - 8.0 - left).max(0.0);
            if room > 24.0 {
                let galley = widgets::galley_truncated(
                    ui,
                    description,
                    font(12.0, Weight::Regular),
                    theme::muted_foreground(),
                    16.0,
                    room,
                );
                let clipped = galley.size().x >= room - 1.0;
                let rect =
                    Rect::from_min_size(Pos2::new(left, row.center().y - 8.0), galley.size());
                painter.galley(rect.min, galley, theme::muted_foreground());
                if clipped {
                    ui.interact(
                        rect,
                        ui.id().with(("notice-description", &notice.id)),
                        Sense::hover(),
                    )
                    .on_hover_text(description);
                }
            }
        }
        if dismissed && notice.id == fresh_session::NOTICE {
            // Taken back for now: the next `/clear` says so again.
            self.keep_session();
        } else if dismissed {
            self.dismissed_notices.insert(notice.id.clone());
            if notice.id.starts_with("server-version:") {
                crate::app::save_ui_state(self);
            }
            self.move_notice_dismissed(&notice.id);
        }
        if let Some((action, intent)) = clicked {
            self.notice_action(notice, action, intent);
        }
    }

    /// A project clone's Cancel, Retry or Remove project.
    pub(crate) fn clone_action(&mut self, project: &str, action: &str) {
        match action {
            "remove" => {
                let command = json!({
                    "type": "project.delete",
                    "commandId": uuid::Uuid::new_v4().to_string(),
                    "projectId": project,
                });
                self.dispatch_titled(command, "Failed to remove project");
            }
            kind => {
                let method = if kind == "cancel" {
                    "projectClone.cancel"
                } else {
                    "projectClone.retry"
                };
                self.send_request(
                    format!("clone-action:{kind}"),
                    method,
                    json!({"projectId": project}),
                );
            }
        }
    }

    fn notice_action(&mut self, notice: &Notice, action: NoticeAction, intent: OpenIntent) {
        let Some(thread) = self.current_thread() else {
            if let NoticeAction::ChangeServer = action {
                self.change_server();
            } else if let NoticeAction::Reconnect = action {
                self.reconnect_now();
            } else if let NoticeAction::TakeBack = action {
                self.take_back_waiting(self.selected.is_none());
            } else if let NoticeAction::Clone { project, action } = action {
                self.clone_action(&project, action);
            } else if let NoticeAction::UseModel(model) = action {
                self.use_model(true, model);
            }
            return;
        };
        match action {
            NoticeAction::ChangeServer => self.change_server(),
            NoticeAction::Reconnect => self.reconnect_now(),
            NoticeAction::TakeBack => self.take_back_waiting(false),
            NoticeAction::Clone { project, action } => self.clone_action(&project, action),
            NoticeAction::OpenThread(id) => self.open_related_thread(&id, Some(intent)),
            NoticeAction::Move(act) => self.move_act(&thread, act),
            NoticeAction::UseModel(model) => self.use_model(false, model),
            NoticeAction::ResumeWith(model) => {
                self.use_model(false, model);
                self.resume_thread();
            }
            NoticeAction::RestoreBranch(branch) => {
                if self.restoring_branch.is_some() {
                    return;
                }
                if let Some(cwd) = self.workspace_cwd() {
                    self.restoring_branch = Some(thread.id.clone());
                    let key = format!("restore-branch:{}:{branch}", thread.id);
                    self.send_request(key, "vcs.switchRef", json!({"cwd": cwd, "refName": branch}));
                }
            }
            NoticeAction::SendCommand(text) => {
                let model = self.composer_model_json(false);
                let runtime = self.composer_runtime_mode(false);
                let interaction = self.composer_interaction_mode(false);
                let command =
                    crate::ui::composer::message_dispatch(&thread.id, text, &model, "auto");
                let before = self.mode_commands(&thread, &runtime, &interaction);
                self.start_turn(crate::ui::composer::TurnSend {
                    thread_id: thread.id.clone(),
                    before,
                    message: command,
                    launch: false,
                    uploads: Vec::new(),
                    redirect: None,
                });
            }
            NoticeAction::ForceStop => {
                self.ask_force_stop();
            }
            NoticeAction::StopBackground => {
                let busy = background_id(&thread);
                if self.notice_busy.contains(&busy) {
                    return;
                }
                let run = thread
                    .runtime
                    .as_ref()
                    .and_then(|r| r.active_run_id.clone())
                    .or_else(|| thread.latest_run.as_ref().map(|r| r.run_id.clone()));
                if let Some(run) = run {
                    let mut command = crate::model::command("run.interrupt", &thread.id);
                    command["runId"] = json!(run);
                    command["holdQueue"] = json!(true);
                    self.dispatch_busy(command, &busy, "Failed to stop background work.");
                }
                // Pull request watches stop with it.
                for link in &thread.pull_requests {
                    if link["watch"].is_null() || link["watch"] == false {
                        continue;
                    }
                    let mut command =
                        crate::model::command("thread.pull-request.watch", &thread.id);
                    command["host"] = link["host"].clone();
                    command["repository"] = link["repository"].clone();
                    command["number"] = link["number"].clone();
                    command["watching"] = json!(false);
                    self.dispatch(command);
                }
            }
            NoticeAction::LimitRecovery { auto_resume } => {
                let (Some(run), Some(reset)) = (
                    thread.latest_run.as_ref().map(|r| r.run_id.clone()),
                    thread
                        .runtime
                        .as_ref()
                        .and_then(|r| r.usage_limit_reset_at.clone()),
                ) else {
                    return;
                };
                if self.notice_busy.contains(&notice.id) {
                    return;
                }
                let recovery = thread.limit_recovery.as_ref();
                let same = recovery
                    .is_some_and(|r| r["runId"] == run.as_str() && r["resetAt"] == reset.as_str());
                let mut value = json!({"runId": run, "resetAt": reset});
                if auto_resume {
                    let scheduled = same && recovery.is_some_and(|r| r["autoResume"] == true);
                    value["autoResume"] = json!(!scheduled);
                } else {
                    let snoozed = same && recovery.is_some_and(|r| r["snooze"] == true);
                    value["snooze"] = json!(!snoozed);
                }
                let mut command = crate::model::command("thread.metadata.update", &thread.id);
                command["limitRecovery"] = value;
                self.dispatch_busy(command, &notice.id, "Could not change limit recovery.");
            }
        }
    }

    /// `projectCloneSendBlockReason`: the open project is still cloning, or
    /// its clone did not finish.
    pub(crate) fn clone_send_block(&self) -> Option<&'static str> {
        let project = self
            .current_thread()
            .map(|t| t.project_id.clone())
            .or_else(|| self.draft_project().map(|p| p.id))?;
        let clone = self
            .clones
            .iter()
            .find(|c| c["projectId"] == project.as_str())?;
        match clone["phase"].as_str() {
            Some("running") => Some("Cloning repository"),
            Some("done") => None,
            _ => Some("Repository not cloned"),
        }
    }

    /// `ProjectCloneToastCoordinator`: a clone's progress, success or
    /// failure as a toast, except while its project's draft is open (the
    /// composer notice shows it there).
    fn sync_clone_toasts(&mut self) {
        use crate::ui::toasts::{Action, Kind, Toast};
        let viewing = self
            .selected
            .is_none()
            .then(|| self.draft_project().map(|p| p.id))
            .flatten();
        let mut seen = std::collections::HashSet::new();
        for clone in self.clones.clone() {
            let Some(project) = clone["projectId"].as_str().map(str::to_owned) else {
                continue;
            };
            seen.insert(project.clone());
            let tracked = self.clone_toasts.get(&project).cloned();
            if viewing.as_deref() == Some(project.as_str()) {
                if let Some((id, ..)) = tracked {
                    self.toasts.close(id);
                    self.clone_toasts.remove(&project);
                }
                continue;
            }
            let text = |key: &str| clone[key].as_str().unwrap_or_default().to_owned();
            let phase = text("phase");
            let key = format!(
                "{phase}:{}:{}:{}:{}",
                text("stage"),
                clone["percent"]
                    .as_f64()
                    .map(|p| p.to_string())
                    .unwrap_or_default(),
                text("detail"),
                text("error")
            );
            if tracked.as_ref().is_some_and(|(_, k, _)| *k == key) {
                continue;
            }
            if !matches!(phase.as_str(), "running" | "done" | "failed" | "cancelled") {
                continue;
            }
            let name = clone_name(&clone);
            let toast = match phase.as_str() {
                "running" => {
                    let mut toast = Toast::new(Kind::Loading, format!("Cloning {name}"));
                    let progress = clone_progress(&clone).into_iter();
                    let lines = progress.chain([CANCEL_DELETES.to_owned()]);
                    toast.description = Some(lines.collect::<Vec<_>>().join("\n"));
                    toast.action = Some((
                        "Cancel".into(),
                        Action::Clone {
                            project: project.clone(),
                            action: "cancel",
                        },
                    ));
                    toast.hide_copy = true;
                    toast.timeout = None;
                    toast
                }
                "done" => {
                    let mut toast = Toast::new(Kind::Success, format!("Cloned {name}"))
                        .description(text("destinationPath"));
                    toast.timeout = Some(8.0);
                    toast.action =
                        Some(("Open project".into(), Action::OpenProject(project.clone())));
                    toast.hide_copy = true;
                    toast
                }
                _ => {
                    let cancelled = phase == "cancelled";
                    let mut toast = if cancelled {
                        Toast::new(Kind::Info, format!("Cancelled cloning {name}"))
                            .description(text("destinationPath"))
                    } else {
                        let error = clone["error"].as_str().unwrap_or("The clone failed.");
                        // The end of a long text is cut.
                        let lines = if error.chars().count() < 100 {
                            [error, LEFT_DELETED]
                        } else {
                            [LEFT_DELETED, error]
                        };
                        Toast::new(Kind::Error, format!("Failed to clone {name}"))
                            .description(lines.join("\n"))
                    };
                    toast.timeout = None;
                    toast.hide_copy = cancelled;
                    toast.action = Some((
                        "Retry".into(),
                        Action::Clone {
                            project: project.clone(),
                            action: "retry",
                        },
                    ));
                    toast.secondary = vec![(
                        "Remove project".into(),
                        Action::Clone {
                            project: project.clone(),
                            action: "remove",
                        },
                    )];
                    toast
                }
            };
            let id = match tracked {
                Some((id, ..)) => {
                    self.toasts.update(id, toast);
                    id
                }
                None => self.toasts.add(toast),
            };
            self.clone_toasts.insert(project, (id, key, phase));
        }
        // A clone the server stopped tracking takes its toast, unless it
        // settled into a timed success toast.
        let gone: Vec<String> = self
            .clone_toasts
            .keys()
            .filter(|p| !seen.contains(*p))
            .cloned()
            .collect();
        for project in gone {
            if let Some((id, _, phase)) = self.clone_toasts.remove(&project)
                && phase != "done"
            {
                self.toasts.close(id);
            }
        }
    }

    /// `subscribeProjectClones` once, where the server tracks clones.
    pub(crate) fn watch_project_clones(&mut self) {
        if !self.clones.is_empty() || !self.clone_toasts.is_empty() {
            self.sync_clone_toasts();
        }
        if self.clones_streaming
            || !self.connected()
            || self.state.config["environment"]["capabilities"]["projectCloneTracking"] != true
        {
            return;
        }
        self.clones_streaming = true;
        self.send(crate::protocol::Action::Stream {
            key: "project-clones".into(),
            method: "subscribeProjectClones",
            payload: json!({}),
        });
    }

    /// The clones' snapshots, and their actions' failures.
    pub(crate) fn clone_result(
        &mut self,
        key: &str,
        result: &Result<serde_json::Value, String>,
    ) -> bool {
        if key == "project-clones" {
            match result {
                Ok(value) => {
                    self.clones = value
                        .as_array()
                        .or(value["clones"].as_array())
                        .cloned()
                        .unwrap_or_default();
                }
                Err(_) => self.clones_streaming = false,
            }
            return true;
        }
        let Some(kind) = key.strip_prefix("clone-action:") else {
            return false;
        };
        if let Err(error) = result {
            let title = if kind == "cancel" {
                "Failed to cancel clone"
            } else {
                "Failed to retry clone"
            };
            self.toasts.add(
                crate::ui::toasts::Toast::new(crate::ui::toasts::Kind::Error, title)
                    .description(error.clone()),
            );
        }
        true
    }

    /// The branch restore's answer: the thread follows the checkout, or
    /// the failure says why.
    pub(crate) fn notice_result(
        &mut self,
        key: &str,
        result: &Result<serde_json::Value, String>,
    ) -> bool {
        let Some(rest) = key.strip_prefix("restore-branch:") else {
            return false;
        };
        self.restoring_branch = None;
        let Some((thread_id, branch)) = rest.split_once(':') else {
            return true;
        };
        match result {
            Ok(value) => {
                let next = value["refName"].as_str().unwrap_or(branch).to_owned();
                let current = self
                    .state
                    .threads
                    .iter()
                    .find(|t| t.id == thread_id)
                    .and_then(|t| t.branch.clone());
                if current.as_deref() != Some(next.as_str()) {
                    let mut command = crate::model::command("thread.metadata.update", thread_id);
                    command["branch"] = json!(next);
                    command["worktreePath"] = serde_json::Value::Null;
                    self.dispatch_titled(
                        command,
                        "Checkout switched, but the thread could not be updated",
                    );
                }
                self.refresh_vcs();
            }
            Err(error) => {
                self.toasts.add(
                    crate::ui::toasts::Toast::new(
                        crate::ui::toasts::Kind::Error,
                        "Failed to switch checkout",
                    )
                    .description(error.clone()),
                );
            }
        }
        true
    }
}

/// `projectCloneDisplayName`: `owner/repo`, else the folder cloned into.
fn clone_name(snapshot: &serde_json::Value) -> String {
    snapshot["repository"]["nameWithOwner"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| {
            snapshot["destinationPath"]
                .as_str()
                .and_then(|p| p.trim_end_matches('/').rsplit('/').next())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "repository".into())
}

/// `projectCloneProgressSummary`: `Receiving objects · 45% · 12.3 MiB`.
fn clone_progress(snapshot: &serde_json::Value) -> Option<String> {
    let stage = match snapshot["stage"].as_str() {
        Some("connecting") => Some("Connecting"),
        Some("counting") => Some("Counting objects"),
        Some("receiving") => Some("Receiving objects"),
        Some("resolving") => Some("Resolving deltas"),
        Some("checkout") => Some("Checking out files"),
        _ => None,
    };
    let parts: Vec<String> = stage
        .map(str::to_owned)
        .into_iter()
        .chain(
            snapshot["percent"]
                .as_f64()
                .map(|p| format!("{}%", p.round())),
        )
        .chain(
            snapshot["detail"]
                .as_str()
                .filter(|d| !d.is_empty())
                .map(str::to_owned),
        )
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The clone's notice; none once done.
fn clone_notice(snapshot: &serde_json::Value) -> Option<Notice> {
    let project = snapshot["projectId"].as_str()?.to_owned();
    let name = clone_name(snapshot);
    let id = format!("project-clone:{project}");
    match snapshot["phase"].as_str()? {
        "running" => {
            let mut notice = Notice::new(
                id,
                Variant::Info,
                Priority::Activity,
                "download",
                format!("Cloning {name}"),
            );
            let progress = clone_progress(snapshot).into_iter();
            let parts = progress.chain([CANCEL_DELETES.to_owned()]);
            notice.description = Some(parts.collect::<Vec<_>>().join(" · "));
            notice.actions.push((
                "Cancel".into(),
                NoticeAction::Clone {
                    project,
                    action: "cancel",
                },
            ));
            Some(notice)
        }
        phase @ ("failed" | "cancelled") => {
            let failed = phase == "failed";
            let mut notice = Notice::new(
                id,
                Variant::Warning,
                Priority::Activity,
                "download",
                if failed {
                    format!("Failed to clone {name}")
                } else {
                    format!("Cancelled cloning {name}")
                },
            );
            notice.description = Some(if failed {
                let error = snapshot["error"].as_str().unwrap_or("The clone failed.");
                format!("{error} · {LEFT_DELETED}")
            } else {
                "Retry to bring in the repository.".into()
            });
            notice.actions.push((
                "Remove project".into(),
                NoticeAction::Clone {
                    project: project.clone(),
                    action: "remove",
                },
            ));
            notice.actions.push((
                "Retry".into(),
                NoticeAction::Clone {
                    project,
                    action: "retry",
                },
            ));
            Some(notice)
        }
        _ => None,
    }
}

#[cfg(test)]
mod presenter_tests {
    use super::*;

    #[test]
    fn goals_background_work_and_versions_read_like_upstream() {
        let goal = json!({"status": "paused", "tokensUsed": 12_400, "tokenBudget": 1_500_000,
            "timeUsedSeconds": 3700, "checks": 1});
        assert_eq!(
            goal_title(&goal, false),
            "Goal paused · 12k / 1.5m tokens · 1h 1m · 1 check"
        );
        assert_eq!(goal_title(&json!({"status": "active"}), false), "Goal set");
        assert_eq!(
            goal_title(&json!({"status": "active"}), true),
            "Pursuing goal"
        );

        // On the server before T3 v0.1.17, whose monitors are all awaited.
        let thread = Thread::default();
        let command = json!({"taskId": "a", "kind": "command", "description": "npm run dev"});
        assert_eq!(
            background_work(&thread, vec![&command]),
            Some(("Running: npm run dev".into(), None, false))
        );
        let monitor =
            json!({"taskId": "b", "kind": "monitor", "description": "Watching pull request #4"});
        let agent = json!({"taskId": "c", "kind": "subagent", "childThreadId": "t2"});
        assert_eq!(
            background_work(&thread, vec![&command, &monitor, &agent]),
            Some((
                "Waiting on 1 subagent, 1 command and 1 monitor".into(),
                Some("subagent, npm run dev, Watching pull request #4".into()),
                true
            ))
        );
        assert!(background_work(&thread, Vec::new()).is_none());
    }

    /// Before the frame that tries again, too.
    #[test]
    fn an_hour_that_the_machine_slept_through_is_not_told() {
        let mut harness = crate::app::offline_harness();
        let link = &mut harness.state_mut().link;
        for _ in 0..10 {
            link.ended("gone".into());
        }
        link.lose_earlier(LOST_SHOWS);
        let said = |app: &App| {
            app.lost_server_notice()
                .and_then(|notice| notice.description)
        };
        let before = said(harness.state()).expect("a notice");
        assert!(before.starts_with("Next try at "), "{before}");
        let link = &mut harness.state_mut().link;
        link.sleep_through(std::time::Duration::from_secs(3600));
        assert_eq!(said(harness.state()).as_deref(), Some("Next try soon"));
    }

    #[test]
    fn a_side_chat_that_asks_the_user_shows_on_its_thread() {
        use serde_json::{Value, json};
        let mut harness = crate::app::offline_harness();
        let app = harness.state_mut();
        let at = "2026-01-01T00:00:00.000Z";
        let child = |id: &str, parent: &str, side: bool, kind: &str| {
            let relationship = if side { "fork" } else { "subagent" };
            json!({"id": id, "projectId": "p", "title": id, "updatedAt": at, "status": "running",
                "lineage": {"parentThreadId": parent, "relationshipToParent": relationship,
                    "rootThreadId": "t", "sideChat": side},
                "pendingRuntimeRequest": {"id": id, "kind": kind, "createdAt": at}})
        };
        let mut title = |children: Value| {
            let mut threads = children.as_array().cloned().unwrap_or_default();
            threads.push(json!({"id": "t", "projectId": "p", "title": "T", "updatedAt": at}));
            let config = json!({"type": "snapshot", "config": {}});
            let shell = json!({"kind": "snapshot", "snapshot":
                {"snapshotSequence": 1, "projects": [], "threads": threads}});
            app.load_offline(&config, &shell).unwrap();
            app.select_thread(Some("t".into()));
            let notices = app.composer_notices(false);
            notices
                .iter()
                .find(|notice| notice.id.starts_with("child-input:"))
                .map(|notice| notice.title.clone())
        };
        assert_eq!(title(json!([])), None);
        assert_eq!(
            title(json!([child("a", "t", true, "user_input")])).as_deref(),
            Some("Side chat needs input")
        );
        assert_eq!(
            title(json!([
                child("a", "t", true, "command"),
                child("b", "t", true, "user_input")
            ]))
            .as_deref(),
            Some("2 side chats need you")
        );
        // A subagent of the side chat asks through it.
        assert_eq!(
            title(json!([
                child("a", "t", true, "command"),
                child("b", "a", false, "command")
            ]))
            .as_deref(),
            Some("2 threads need approval")
        );
        assert_eq!(
            title(json!([child("a", "t", false, "command")])).as_deref(),
            Some("Subagent needs approval")
        );
    }

    #[test]
    fn clone_notice_follows_the_phase() {
        let running = serde_json::json!({
            "projectId": "p", "destinationPath": "/src/pluto/", "repository": null,
            "phase": "running", "stage": "receiving", "percent": 45, "detail": "12 MiB",
        });
        let notice = clone_notice(&running).unwrap();
        assert_eq!(notice.title, "Cloning pluto");
        assert_eq!(
            notice.description.as_deref(),
            Some("Receiving objects · 45% · 12 MiB · Cancelling deletes what was downloaded.")
        );
        assert_eq!(notice.actions.len(), 1);
        let failed = serde_json::json!({
            "projectId": "p", "destinationPath": "/src/x", "repository": {"nameWithOwner": "a/b"},
            "phase": "failed", "error": "denied",
        });
        let notice = clone_notice(&failed).unwrap();
        assert_eq!(notice.title, "Failed to clone a/b");
        assert_eq!(
            notice.description.as_deref(),
            Some("denied · Retry and Remove project delete what the clone left in its folder.")
        );
        assert_eq!(notice.actions.len(), 2);
        let about = notice.actions.iter().map(|(_, action)| action.about());
        assert!(
            about
                .flatten()
                .all(|about| about.contains("eletes what the clone left"))
        );
        // Cancelling has deleted it.
        let mut cancelled = failed;
        cancelled["phase"] = "cancelled".into();
        let notice = clone_notice(&cancelled).expect("a notice");
        assert_eq!(
            notice.description.as_deref(),
            Some("Retry to bring in the repository.")
        );
        assert!(clone_notice(&serde_json::json!({"projectId": "p", "phase": "done"})).is_none());
    }
}
