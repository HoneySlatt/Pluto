//! Context window meter (`chat/ContextWindowMeter.tsx`, `lib/contextWindow.ts`).
//!
//! The ring and the snapshot follow upstream: what the active provider thread
//! last reported, live in its turns or as its `contextUsage`, unless a
//! compaction came after it. Pluto replaces upstream's popover with Claude Code's
//! layout: a hover card with the context and the most used quota window, and
//! on click a panel with the context bar, the auto-compact budget, "Compact
//! session" (`/compact`, like upstream's `onCompact`) and the plan usage
//! limits the thread's provider reports (`usageLimits` windows). Limits the
//! server may not read before the owner answers have T3's `UsageAccessRow` in
//! their place: it opens the question on the Usage page, and goes with the
//! answer, whatever it is.
//!
//! Not ported: the slot reserved while the thread's detail loads, the cost
//! and total processed rows, and upstream's disabled-compaction reasons.
use std::collections::HashSet;

use chrono::{DateTime, Utc};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2};
use serde_json::Value;

use crate::app::App;
use crate::model::{Detail, TurnItem};
use crate::theme::{self, Weight};
use crate::timeline::parse_time;
use crate::ui::widgets;

const MENU: &str = "context-meter";
const PANEL_WIDTH: f32 = 360.0;
/// The panel grows up to this width before its labels truncate.
const PANEL_MAX_WIDTH: f32 = 520.0;
const LINK: &str = "See all \u{2192}";
const COMPACT: &str = "Compact session";
/// `limitsNotice` for limits that need an answer, and `UsageAccessRow`'s button.
const LIMITS_WAIT: &str = "Allow usage access to show this agent's limits.";
const SET_UP: &str = "Set up";
const PAD: f32 = 16.0;

/// `ContextWindowSnapshot`, the fields this meter shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Snapshot {
    pub used: f64,
    pub max: Option<f64>,
    pub auto_compact_threshold: Option<f64>,
    pub compacts_automatically: bool,
}

impl Snapshot {
    fn percent(&self) -> Option<f64> {
        self.max
            .filter(|max| *max > 0.0)
            .map(|max| (self.used / max * 100.0).min(100.0))
    }
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().filter(|n| n.is_finite())
}

/// What the context holds, and when the server last knew it.
#[derive(Clone)]
pub(crate) struct Reading {
    snapshot: Snapshot,
    at: Option<DateTime<Utc>>,
    /// How long the agent's cache keeps it, in milliseconds, when the report says.
    cache_ttl: Option<f64>,
}

/// `deriveLatestContextWindowSnapshot` over the open thread.
fn reading(detail: &Detail) -> Option<Reading> {
    let time = |value: &Value| value.as_str().and_then(parse_time);
    let active = &detail.thread["activeProviderThreadId"];
    let mut threads = detail.provider_threads.iter();
    let thread = threads.find(|thread| !active.is_null() && thread["id"] == *active);
    let live = latest_usage(detail, thread);
    let own = thread.map(|thread| (thread, &thread["contextUsage"]));
    let own = own.filter(|(_, usage)| number(&usage["usedTokens"]).is_some());
    let reported = match (live, own) {
        (Some(usage), _) => Some(Reading {
            snapshot: Snapshot {
                used: number(&usage["usedTokens"])?.max(0.0),
                max: number(&usage["maxTokens"]),
                auto_compact_threshold: number(&usage["autoCompactThreshold"]),
                compacts_automatically: true,
            },
            at: time(&usage["updatedAt"]),
            cache_ttl: number(&usage["promptCacheTtlMs"]),
        }),
        (None, Some((thread, usage))) => Some(Reading {
            snapshot: Snapshot {
                used: number(&usage["usedTokens"])?,
                max: number(&usage["maxTokens"]),
                auto_compact_threshold: number(&usage["autoCompactThreshold"]),
                compacts_automatically: usage["compactsAutomatically"] == true,
            },
            at: time(&thread["updatedAt"]),
            cache_ttl: None,
        }),
        (None, None) => None,
    };
    // `compactionSnapshot`. Nobody knows what the context holds after one that does not say.
    let after = |item: &TurnItem, max: Option<f64>| {
        let used = number(item.get("afterTokenCount")).filter(|used| *used >= 0.0)?;
        Some(Reading {
            snapshot: Snapshot {
                used,
                max,
                auto_compact_threshold: None,
                compacts_automatically: true,
            },
            at: parse_time(item.completed_at.as_deref().unwrap_or(&item.updated_at)),
            cache_ttl: None,
        })
    };
    // One of a provider thread that the conversation left says nothing of this one.
    let of_this_thread = |item: &&TurnItem| {
        let its = item.provider_thread_id.as_deref();
        item.kind == "compaction"
            && (its.is_none() || thread.is_none_or(|thread| thread["id"].as_str() == its))
    };
    let items = detail.visible.iter().rev().map(|row| &*row.item);
    let mut compactions = items.filter(of_this_thread);
    // A report from before a compaction speaks of what the compaction threw away; one of the same
    // instant is the agent's own count after it.
    let discards = |item: &&TurnItem| {
        let at = parse_time(item.completed_at.as_deref().unwrap_or(&item.updated_at));
        let told = reported.as_ref().map(|reported| reported.at);
        told.is_none_or(|told| at.is_some() && told.is_some() && at > told)
    };
    let latest = compactions.clone().find(|item| item.status == "completed");
    if let Some(item) = latest.filter(discards) {
        let max = [live, own.map(|(_, usage)| usage)].into_iter().flatten();
        return after(
            item,
            max.filter_map(|usage| number(&usage["maxTokens"])).next(),
        );
    }
    reported.or_else(|| compactions.find_map(|item| after(item, None)))
}

/// `latestProviderTurnTokenUsage` over `keptProviderTurns`: the newest report of the turns of
/// `thread`, or of all of them when none is active. The agent that the conversation left counted
/// another context, and so did a turn that was taken back.
fn latest_usage<'a>(detail: &'a Detail, thread: Option<&Value>) -> Option<&'a Value> {
    let runs = detail.runs.iter().filter(|run| run.status == "rolled_back");
    let taken_back: HashSet<&str> = runs.map(|run| run.id.as_str()).collect();
    let attempts = detail.attempts.iter();
    let attempts = attempts.filter(|attempt| taken_back.contains(attempt.run_id.as_str()));
    let discarded: HashSet<&str> = attempts.map(|attempt| attempt.id.as_str()).collect();
    let turns = detail.provider_turns.iter().filter(|turn| {
        let its = &turn["providerThreadId"];
        let attempt = turn["runAttemptId"].as_str();
        number(&turn["tokenUsage"]["usedTokens"]).is_some()
            && (its.is_null() || thread.is_none_or(|thread| thread["id"] == *its))
            && attempt.is_none_or(|attempt| !discarded.contains(attempt))
    });
    // Ties go to the later one.
    turns
        .map(|turn| &turn["tokenUsage"])
        .max_by_key(|usage| usage["updatedAt"].as_str().and_then(parse_time))
}

/// Claude Code's token counts: "850", "712.5k", "1M", "1.2M".
pub(crate) fn format_tokens(value: f64) -> String {
    let trim = |n: f64, unit: &str| {
        let text = format!("{n:.1}");
        format!("{}{unit}", text.strip_suffix(".0").unwrap_or(&text))
    };
    if value < 1_000.0 {
        format!("{}", value.max(0.0).round())
    } else if value < 999_950.0 {
        trim(value / 1_000.0, "k")
    } else {
        trim(value / 1_000_000.0, "M")
    }
}

/// "712.5k / 1M (71%)", or the bare count without a window size.
fn usage_text(snapshot: &Snapshot) -> String {
    match (snapshot.max, snapshot.percent()) {
        (Some(max), Some(percent)) => format!(
            "{} / {} ({}%)",
            format_tokens(snapshot.used),
            format_tokens(max),
            percent.round()
        ),
        _ => format_tokens(snapshot.used),
    }
}

/// The line under the bar: the room left before auto-compaction.
fn budget_text(snapshot: &Snapshot) -> Option<String> {
    if let Some(threshold) = snapshot.auto_compact_threshold {
        return Some(format!(
            "{} until auto-compact",
            format_tokens((threshold - snapshot.used).max(0.0))
        ));
    }
    if let Some(max) = snapshot.max {
        return Some(format!(
            "{} left",
            format_tokens((max - snapshot.used).max(0.0))
        ));
    }
    snapshot
        .compacts_automatically
        .then(|| "Compacts automatically when needed".to_owned())
}

/// A quota window as the panel lists it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Window {
    pub label: String,
    pub used: f64,
    pub resets_at: Option<String>,
}

/// What the meter knows of the agent's plan limits.
enum Limits {
    /// The usable windows; none when the agent reports none.
    Windows(Vec<Window>),
    /// The server reads them only once the owner answered for this agent.
    Unanswered,
}

impl Limits {
    fn of(provider: Option<&Value>, settings: &Value) -> Self {
        let Some(provider) = provider else {
            return Self::Windows(Vec::new());
        };
        let agent = std::slice::from_ref(provider);
        if crate::ui::usage_access::unanswered(None, agent, settings).is_empty() {
            Self::Windows(windows(provider))
        } else {
            Self::Unanswered
        }
    }

    fn windows(&self) -> &[Window] {
        match self {
            Self::Windows(windows) => windows,
            Self::Unanswered => &[],
        }
    }

    fn wait(&self) -> bool {
        matches!(self, Self::Unanswered)
    }

    /// Whether the meter has nothing to say of them.
    fn is_empty(&self) -> bool {
        self.windows().is_empty() && !self.wait()
    }
}

/// The provider's usable windows, session first (`kindRank`).
pub(crate) fn windows(provider: &Value) -> Vec<Window> {
    let limits = &provider["usageLimits"];
    if !limits["unavailable"].is_null() {
        return Vec::new();
    }
    let rank = |kind: &str| match kind {
        "session" => 0,
        "weekly" => 1,
        "monthly" => 2,
        _ => 3,
    };
    let mut windows: Vec<(u8, Window)> = limits["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| {
            let label = w["label"].as_str()?.trim();
            let label = if label == "Session" {
                "Session limit"
            } else {
                label
            };
            Some((
                rank(w["kind"].as_str().unwrap_or("")),
                Window {
                    label: label.to_owned(),
                    used: number(&w["usedPercent"])?.clamp(0.0, 100.0),
                    resets_at: w["resetsAt"].as_str().map(str::to_owned),
                },
            ))
        })
        .collect();
    windows.sort_by_key(|(rank, _)| *rank);
    windows.into_iter().map(|(_, w)| w).collect()
}

/// "Resets at 5:00 PM", "Resets tomorrow at 9:10 AM", "Resets 11/3 5:00 PM".
fn reset_text(iso: &str, now: chrono::DateTime<chrono::Utc>) -> String {
    let when = crate::ui::usage::upcoming_time(iso, now);
    if when.starts_with(|c: char| c.is_ascii_digit()) && !when.contains('/') {
        format!("Resets at {when}")
    } else {
        format!("Resets {when}")
    }
}

/// The part of a row left of a `right_width` text at its end, with a 12px gap,
/// so long labels truncate instead of running under it.
fn before(line: Rect, right_width: f32) -> Rect {
    let end = if right_width > 0.0 {
        line.right() - right_width - 12.0
    } else {
        line.right()
    };
    Rect::from_min_max(line.min, Pos2::new(end.max(line.left()), line.bottom()))
}

/// Red past 90%, like upstream's ring.
fn level_color(percent: f64, normal: Color32) -> Color32 {
    if percent > 90.0 {
        theme::error_foreground()
    } else {
        normal
    }
}

fn bar(ui: &Ui, rect: Rect, percent: f64, fill: Color32) {
    let radius = CornerRadius::same((rect.height() / 2.0) as u8);
    ui.painter()
        .rect_filled(rect, radius, theme::alpha(theme::muted_foreground(), 0.24));
    if percent > 0.0 {
        let width = (rect.width() * (percent / 100.0) as f32).max(rect.height());
        let filled = Rect::from_min_size(rect.min, Vec2::new(width, rect.height()));
        ui.painter().rect_filled(filled, radius, fill);
    }
}

/// The ring: a 20px circle of radius 9.75/24 with a 3/24 stroke, filled
/// clockwise from the top.
fn ring(ui: &Ui, center: Pos2, percent: f64) {
    let scale = 20.0 / 24.0;
    let radius = 9.75 * scale;
    let width = 3.0 * scale;
    let track = theme::alpha(theme::muted_foreground(), 0.24);
    ui.painter()
        .circle_stroke(center, radius, Stroke::new(width, track));
    if percent <= 0.0 {
        return;
    }
    let color = level_color(percent, theme::alpha(theme::muted_foreground(), 0.72));
    let sweep = std::f32::consts::TAU * (percent / 100.0) as f32;
    let steps = ((sweep / 0.1).ceil() as usize).max(2);
    let point = |angle: f32| {
        let angle = angle - std::f32::consts::FRAC_PI_2;
        center + Vec2::new(angle.cos(), angle.sin()) * radius
    };
    let points: Vec<Pos2> = (0..=steps)
        .map(|i| point(sweep * i as f32 / steps as f32))
        .collect();
    // `strokeLinecap="round"`.
    ui.painter().circle_filled(points[0], width / 2.0, color);
    ui.painter()
        .circle_filled(points[steps], width / 2.0, color);
    ui.painter()
        .add(Shape::line(points, Stroke::new(width, color)));
}

/// `CLAUDE_RESUME_COMPACTION_TOKENS`, `CLAUDE_RESUME_COMPACTION_FALLBACK_MS`.
const RESUME_COMPACTION_TOKENS: f64 = 100_000.0;
const RESUME_COMPACTION_FALLBACK_MS: f64 = 70.0 * 60_000.0;

impl Reading {
    /// `shouldOfferResumeCompaction` over the context's source: true once a
    /// large Claude context's prompt cache has expired, so the next turn would
    /// re-read all of it uncached. Returns the tokens.
    fn stale(&self, now: DateTime<Utc>) -> Option<f64> {
        let used = self.snapshot.used;
        let age = (now - self.at?).num_milliseconds() as f64;
        let kept = self.cache_ttl.unwrap_or(RESUME_COMPACTION_FALLBACK_MS);
        (used >= RESUME_COMPACTION_TOKENS && age >= kept).then_some(used)
    }
}

/// `hasDismissedResumeCompaction`: the session's own compaction question
/// was answered "Don't ask again".
fn dismissed_resume_compaction(detail: &Detail) -> bool {
    detail
        .runtime_requests
        .iter()
        .filter(|r| r.kind == "user_input" && r.status == "resolved")
        .filter_map(|r| r.answers.as_ref()?.as_object())
        .flatten()
        .any(|(question, answer)| {
            question.starts_with("This session is ")
                && question.contains(" old and uses ")
                && question.ends_with(" tokens. Compact it before continuing?")
                && answer == "Don't ask again"
        })
}

impl App {
    /// `resumeCompactionTokens`: the tokens a stale Claude session would
    /// re-read on its next turn, unless held queues or a dismissal hide the
    /// offer.
    pub(crate) fn resume_compaction_tokens(&self) -> Option<f64> {
        let detail = self.current_detail()?;
        if self.composer_provider(false)?["driver"] != "claudeAgent"
            || dismissed_resume_compaction(&detail)
            || detail
                .runs
                .iter()
                .any(|run| run.status == "queued" && run.queue_held == Some(true))
        {
            return None;
        }
        self.context_reading()?.stale(Utc::now())
    }

    /// `reading` of the open thread, once for each change of it.
    fn context_reading(&self) -> Option<Reading> {
        let detail = self.current_detail()?;
        let (id, readings) = (detail.id(), &self.context_readings);
        readings.get(id, self.detail_revision(id), || reading(&detail))
    }

    fn meter_snapshot(&self) -> Option<Snapshot> {
        Some(self.context_reading()?.snapshot)
    }

    /// Paints the meter in `rect` (28px) when there is something to show.
    /// Returns whether it was painted.
    pub(crate) fn context_meter(&mut self, ui: &mut Ui, rect: Rect, draft: bool) -> bool {
        if self.client_setting("contextWindowMeterEnabled") != true {
            return false;
        }
        let context = if draft { None } else { self.meter_snapshot() };
        let provider = self.composer_provider(draft).cloned();
        let limits = Limits::of(provider.as_ref(), &self.state.config["settings"]);
        if context.is_none() && limits.is_empty() {
            return false;
        }
        let percent = context.as_ref().and_then(Snapshot::percent).unwrap_or(0.0);
        let response = ui.interact(rect, ui.id().with(MENU), Sense::click());
        let open = self.open_menu.as_deref() == Some(MENU);
        if response.hovered() || open {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), theme::overlay(0.06));
        }
        ring(ui, rect.center(), percent);
        if response.clicked() {
            self.open_menu = (!open).then(|| MENU.to_owned());
            if !open {
                self.refresh_limits(true);
            }
        }
        if self.open_menu.as_deref() == Some(MENU) {
            let plan = provider
                .as_ref()
                .and_then(|p| p["auth"]["label"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            self.context_panel(ui, rect, draft, context.as_ref(), &limits, plan);
        } else if response.hovered() {
            hover_card(ui, rect, context.as_ref(), &limits);
        }
        true
    }

    fn context_panel(
        &mut self,
        ui: &mut Ui,
        anchor: Rect,
        draft: bool,
        context: Option<&Snapshot>,
        limits: &Limits,
        plan: Option<String>,
    ) {
        let windows = limits.windows();
        let can_compact = !draft
            && !self.running()
            && self.connected()
            && self
                .provider_list(draft, "slashCommands")
                .iter()
                .any(|c| c["name"] == "compact");
        let budget = context.and_then(budget_text);
        let now = chrono::Utc::now();
        let title = match &plan {
            Some(plan) => format!("Plan usage limits · {plan}"),
            None => "Plan usage limits".to_owned(),
        };
        let resets: Vec<String> = windows
            .iter()
            .map(|window| match &window.resets_at {
                Some(at) => format!("{}  {}%", reset_text(at, now), window.used.round()),
                None => format!("{}%", window.used.round()),
            })
            .collect();
        // Wide enough for each row's label, a 12px gap and its right-hand text.
        let body = theme::font(13.0, Weight::Regular);
        let measure = |text: &str| widgets::text_width(ui, text, body.clone());
        let mut rows: Vec<(f32, f32)> = Vec::new();
        if let Some(context) = context {
            rows.push((measure("Context window"), measure(&usage_text(context))));
            let button = if can_compact {
                widgets::outline_button_width(ui, false, COMPACT)
            } else {
                0.0
            };
            rows.push((budget.as_deref().map_or(0.0, measure), button));
        }
        if !windows.is_empty() {
            rows.push((measure(&title), measure(LINK)));
        }
        for (window, reset) in windows.iter().zip(&resets) {
            rows.push((measure(&window.label), measure(reset)));
        }
        if limits.wait() {
            let button = widgets::outline_button_width(ui, false, SET_UP);
            rows.push((measure(LIMITS_WAIT), button));
        }
        let needed = rows
            .iter()
            .map(|(left, right)| left + 12.0 + right)
            .fold(0.0, f32::max)
            + 2.0 * PAD;
        let screen = ui.ctx().content_rect();
        let panel_width = needed
            .ceil()
            .clamp(PANEL_WIDTH, PANEL_MAX_WIDTH)
            .min(screen.width() - 8.0);
        let mut height = PAD;
        if context.is_some() {
            height += 20.0 + 10.0 + 6.0;
            if budget.is_some() || can_compact {
                height += 10.0 + 24.0;
            }
        }
        if context.is_some() && !limits.is_empty() {
            height += 16.0 + 1.0 + 16.0;
        }
        if !windows.is_empty() {
            height += 20.0 + windows.len() as f32 * (12.0 + 18.0 + 6.0 + 4.0);
        }
        if limits.wait() {
            height += 24.0;
        }
        height += PAD;
        let left = (anchor.right() - panel_width).max(screen.left() + 4.0);
        let popup = Rect::from_min_size(
            Pos2::new(left, anchor.top() - 6.0 - height),
            Vec2::new(panel_width, height),
        );
        let mut compact = false;
        let mut open_limits = false;
        let mut open = self.open_menu.take();
        widgets::popup(ui, &mut open, MENU, popup, anchor, |ui, rect| {
            let muted = theme::muted_foreground();
            let x = rect.left() + PAD;
            let right = rect.right() - PAD;
            let width = right - x;
            let mut y = rect.top() + PAD;
            let row = |ui: &Ui, y: f32, height: f32, left: &str, right_text: &str, color| {
                let line = Rect::from_min_max(Pos2::new(x, y), Pos2::new(right, y + height));
                let w = widgets::text_width(ui, right_text, body.clone());
                widgets::text_in(ui, before(line, w), left, body.clone(), color);
                widgets::text_in(
                    ui,
                    Rect::from_min_max(Pos2::new(right - w, y), line.max),
                    right_text,
                    body.clone(),
                    muted,
                );
            };
            if let Some(context) = context {
                row(ui, y, 20.0, "Context window", &usage_text(context), muted);
                y += 20.0 + 10.0;
                let percent = context.percent().unwrap_or(0.0);
                bar(
                    ui,
                    Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, 6.0)),
                    percent,
                    level_color(percent, theme::primary()),
                );
                y += 6.0;
                if budget.is_some() || can_compact {
                    y += 10.0;
                    let line = Rect::from_min_max(Pos2::new(x, y), Pos2::new(right, y + 24.0));
                    let w = if can_compact {
                        widgets::outline_button_width(ui, false, COMPACT)
                    } else {
                        0.0
                    };
                    if let Some(budget) = &budget {
                        let room = before(line, w);
                        widgets::text_in(ui, room, budget, body.clone(), theme::foreground());
                    }
                    if can_compact {
                        let button = Rect::from_min_max(Pos2::new(right - w, y), line.max);
                        compact = widgets::outline_button(
                            ui,
                            button,
                            "context-compact",
                            None,
                            COMPACT,
                            CornerRadius::same(6),
                        )
                        .clicked();
                    }
                    y += 24.0;
                }
            }
            if context.is_some() && !limits.is_empty() {
                y += 16.0;
                ui.painter().hline(
                    rect.left()..=rect.right(),
                    y + 0.5,
                    Stroke::new(1.0, theme::border()),
                );
                y += 1.0 + 16.0;
            }
            if limits.wait() {
                let line = Rect::from_min_max(Pos2::new(x, y), Pos2::new(right, y + 24.0));
                let w = widgets::outline_button_width(ui, false, SET_UP);
                widgets::text_in(ui, before(line, w), LIMITS_WAIT, body.clone(), muted);
                open_limits = widgets::outline_button(
                    ui,
                    Rect::from_min_max(Pos2::new(right - w, y), line.max),
                    "context-usage-access",
                    None,
                    SET_UP,
                    CornerRadius::same(6),
                )
                .clicked();
            }
            if !windows.is_empty() {
                let line = Rect::from_min_max(Pos2::new(x, y), Pos2::new(right, y + 20.0));
                let w = widgets::text_width(ui, LINK, body.clone());
                widgets::text_in(ui, before(line, w), &title, body.clone(), muted);
                let link_rect = Rect::from_min_max(Pos2::new(right - w, y), line.max);
                let response =
                    ui.interact(link_rect, ui.id().with("context-see-all"), Sense::click());
                let color = if response.hovered() {
                    theme::foreground()
                } else {
                    theme::alpha(theme::foreground(), 0.85)
                };
                widgets::text_in(ui, link_rect, LINK, body.clone(), color);
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                open_limits = response.clicked();
                y += 20.0;
                for (window, reset) in windows.iter().zip(&resets) {
                    y += 12.0;
                    row(ui, y, 18.0, &window.label, reset, theme::foreground());
                    y += 18.0 + 6.0;
                    bar(
                        ui,
                        Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, 4.0)),
                        window.used,
                        level_color(window.used, theme::foreground()),
                    );
                    y += 4.0;
                }
            }
        });
        self.open_menu = open;
        if compact {
            self.open_menu = None;
            self.compact_context();
        }
        // The page asks the question first when these limits wait for an answer.
        if open_limits {
            self.open_menu = None;
            self.usage.metric = 2;
            self.open_usage();
        }
    }

    /// `onCompactContext`: sends `/compact` as its own turn.
    fn compact_context(&mut self) {
        let Some(thread) = self.current_thread() else {
            return;
        };
        let runtime = self.composer_runtime_mode(false);
        let interaction = self.composer_interaction_mode(false);
        let model = self.composer_model_json(false);
        let send = crate::ui::composer::TurnSend {
            thread_id: thread.id.clone(),
            before: self.mode_commands(&thread, &runtime, &interaction),
            message: crate::ui::composer::message_dispatch(&thread.id, "/compact", &model, "auto"),
            launch: false,
            uploads: Vec::new(),
            redirect: None,
        };
        self.start_turn(send);
    }
}

/// Claude Code's hover card: the context, then the most used quota window.
fn hover_card(ui: &Ui, anchor: Rect, context: Option<&Snapshot>, limits: &Limits) {
    let mut lines: Vec<(String, Color32)> = Vec::new();
    if let Some(context) = context {
        lines.push((
            format!("Context {}", usage_text(context)),
            theme::foreground(),
        ));
    }
    if limits.wait() {
        lines.push((LIMITS_WAIT.to_owned(), theme::muted_foreground()));
    }
    let most_used = limits
        .windows()
        .iter()
        .max_by(|a, b| a.used.total_cmp(&b.used));
    if let Some(window) = most_used {
        let now = chrono::Utc::now();
        lines.push((format!("{}:", window.label), theme::muted_foreground()));
        let detail = match &window.resets_at {
            Some(at) => format!("{}% · {}", window.used.round(), reset_text(at, now)),
            None => format!("{}%", window.used.round()),
        };
        lines.push((detail, theme::muted_foreground()));
    }
    let galleys: Vec<_> = lines
        .iter()
        .enumerate()
        .map(|(i, (text, color))| {
            let font = theme::font(if i == 0 { 13.0 } else { 12.0 }, Weight::Regular);
            widgets::galley(ui, text, font, *color, 18.0, f32::INFINITY)
        })
        .collect();
    let width = galleys.iter().map(|g| g.size().x).fold(0.0, f32::max) + 20.0;
    let height = galleys.len() as f32 * 18.0 + 12.0;
    let screen = ui.ctx().content_rect();
    let left = (anchor.right() - width).max(screen.left() + 4.0);
    let card = Rect::from_min_size(
        Pos2::new(left, anchor.top() - 6.0 - height),
        Vec2::new(width, height),
    );
    egui::Area::new(ui.id().with("context-hover"))
        .order(egui::Order::Tooltip)
        .fixed_pos(card.min)
        .interactable(false)
        .show(ui.ctx(), |ui| {
            widgets::popup_surface(ui, card);
            let mut y = card.top() + 6.0;
            for galley in galleys {
                ui.painter().galley(
                    Pos2::new(card.left() + 10.0, y),
                    galley,
                    theme::foreground(),
                );
                y += 18.0;
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn detail(value: Value) -> Detail {
        serde_json::from_value(value).unwrap()
    }

    fn snapshot(detail: &Detail) -> Option<Snapshot> {
        Some(reading(detail)?.snapshot)
    }

    fn stale_context(detail: &Detail, now: DateTime<Utc>) -> Option<f64> {
        reading(detail)?.stale(now)
    }

    #[test]
    fn the_retired_agent_does_not_compact() {
        let mut client = crate::ui::providers::testing::Client::on_retired_agent();
        client.harness.state_mut().compact_context();
        client.assert_no_turn();
    }

    #[test]
    fn offers_compaction_once_the_cache_expired() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-10-27T12:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let live = |used: u64, at: &str, ttl: Option<u64>| {
            detail(json!({"providerTurns": [{"tokenUsage": {
                "usedTokens": used, "updatedAt": at, "promptCacheTtlMs": ttl,
            }}]}))
        };
        assert_eq!(
            stale_context(&live(150_000, "2026-10-27T10:00:00Z", None), now),
            Some(150_000.0)
        );
        // Under 70 minutes, or under 100k tokens: no offer.
        assert_eq!(
            stale_context(&live(150_000, "2026-10-27T11:00:00Z", None), now),
            None
        );
        assert_eq!(
            stale_context(&live(90_000, "2026-10-27T10:00:00Z", None), now),
            None
        );
        // The live report's own TTL wins.
        assert!(
            stale_context(&live(150_000, "2026-10-27T11:50:00Z", Some(300_000)), now).is_some()
        );
        let answered = detail(json!({"runtimeRequests": [{
            "kind": "user_input", "status": "resolved",
            "answers": {"This session is 2h 5m old and uses 150,000 tokens. Compact it before continuing?": "Don't ask again"},
        }]}));
        assert!(dismissed_resume_compaction(&answered));
    }

    #[test]
    fn formats_tokens_like_claude_code() {
        assert_eq!(format_tokens(850.0), "850");
        assert_eq!(format_tokens(712_500.0), "712.5k");
        assert_eq!(format_tokens(250_000.0), "250k");
        assert_eq!(format_tokens(1_000_000.0), "1M");
        assert_eq!(format_tokens(999_960.0), "1M");
        assert_eq!(format_tokens(1_234_000.0), "1.2M");
    }

    #[test]
    fn live_usage_wins_and_newest_report_counts() {
        let d = detail(json!({
            "thread": {"activeProviderThreadId": "pt"},
            "providerTurns": [
                {"tokenUsage": {"usedTokens": 900, "maxTokens": 1000, "updatedAt": "2026-10-27T10:00:00Z"}},
                {"tokenUsage": {"usedTokens": 500, "maxTokens": 1000, "updatedAt": "2026-10-27T09:00:00Z"}},
            ],
            "providerThreads": [{"id": "pt", "contextUsage": {"usedTokens": 1}}],
        }));
        let snapshot = snapshot(&d).unwrap();
        assert_eq!(snapshot.used, 900.0);
        assert_eq!(snapshot.percent(), Some(90.0));
        assert_eq!(usage_text(&snapshot), "900 / 1k (90%)");
    }

    #[test]
    fn falls_back_to_provider_thread_then_compaction() {
        let d = detail(json!({
            "thread": {"activeProviderThreadId": "pt"},
            "providerThreads": [{"id": "pt", "contextUsage": {
                "usedTokens": 712_500, "maxTokens": 1_000_000, "autoCompactThreshold": 962_500,
            }}],
        }));
        let snapshot = snapshot(&d).unwrap();
        assert_eq!(usage_text(&snapshot), "712.5k / 1M (71%)");
        assert_eq!(budget_text(&snapshot).unwrap(), "250k until auto-compact");

        let d = detail(json!({
            "visibleTurnItems": [{"item": {"type": "compaction", "afterTokenCount": 40_000}}],
        }));
        let snapshot = reading(&d).unwrap().snapshot;
        assert_eq!(snapshot.used, 40_000.0);
        assert_eq!(snapshot.max, None);
        assert!(reading(&Detail::default()).is_none());
    }

    /// A thread whose agent `codex` is active, after `claude`, with the reports of `turns`.
    fn reported(turns: Value, more: Value) -> Detail {
        let mut value = json!({
            "thread": {"id": "t", "activeProviderThreadId": "codex"},
            "providerThreads": [{"id": "claude"}, {"id": "codex"}],
            "providerTurns": turns});
        for (key, field) in more.as_object().unwrap() {
            value[key] = field.clone();
        }
        detail(value)
    }

    fn compaction(status: &str, at: &str, fields: Value) -> Value {
        let mut item = json!({"id": "c", "type": "compaction", "status": status,
            "startedAt": "2026-12-20T09:00:00Z", "completedAt": at, "updatedAt": at});
        for (key, field) in fields.as_object().unwrap() {
            item[key] = field.clone();
        }
        json!([{"visibility": "local", "sourceItemId": "c", "item": item}])
    }

    #[test]
    fn a_compacted_context_reads_compacted() {
        let turn = json!([{"providerThreadId": "codex", "tokenUsage": {"usedTokens": 712_000,
            "maxTokens": 1_000_000, "autoCompactThreshold": 900_000,
            "updatedAt": "2026-12-20T10:00:00Z"}}]);
        let read = |status: &str, at: &str, fields: Value| {
            let rows = json!({"visibleTurnItems": compaction(status, at, fields)});
            let detail = reported(turn.clone(), rows);
            let now = crate::timeline::parse_time("2026-12-21T10:00:00Z").unwrap();
            let offered = stale_context(&detail, now);
            let used = snapshot(&detail).map(|snapshot| usage_text(&snapshot));
            (used.unwrap_or_default(), offered)
        };
        let counted = json!({"beforeTokenCount": 712_000, "afterTokenCount": 48_000});
        let after = ("48k / 1M (5%)".to_owned(), None);
        let before = ("712k / 1M (71%)".to_owned(), Some(712_000.0));
        assert_eq!(
            read("completed", "2026-12-20T10:05:00Z", counted.clone()),
            after
        );
        // Its own count came with it, or later.
        assert_eq!(
            read("completed", "2026-12-20T10:00:00Z", counted.clone()),
            before
        );
        assert_eq!(
            read("completed", "2026-12-20T09:59:59Z", counted.clone()),
            before
        );
        // It did not end, or belongs to the agent that the conversation left.
        assert_eq!(
            read("failed", "2026-12-20T10:05:00Z", counted.clone()),
            before
        );
        let mut left = counted;
        left["providerThreadId"] = json!("claude");
        assert_eq!(read("completed", "2026-12-20T10:05:00Z", left), before);
        // Nobody knows what is left: neither count is right.
        for unknown in [json!({}), json!({"afterTokenCount": -1})] {
            let read = read("completed", "2026-12-20T10:05:00Z", unknown);
            assert_eq!(read, (String::new(), None));
        }
    }

    #[test]
    fn the_count_is_that_of_the_agent_in_charge() {
        let turn = |thread: Value, used: u64, at: &str| {
            json!({"providerThreadId": thread, "tokenUsage": {"usedTokens": used,
                "maxTokens": 1_000_000, "updatedAt": at}})
        };
        let left = turn(json!("claude"), 712_000, "2026-12-20T10:00:00Z");
        let threads = json!({"providerThreads": [{"id": "claude"}, {"id": "codex",
            "updatedAt": "2026-12-20T08:00:00Z",
            "contextUsage": {"usedTokens": 9_000, "maxTokens": 400_000}}]});
        let switched = reported(json!([left]), threads);
        assert_eq!(usage_text(&snapshot(&switched).unwrap()), "9k / 400k (2%)");
        let now = crate::timeline::parse_time("2026-12-21T10:00:00Z").unwrap();
        assert_eq!(stale_context(&switched, now), None);
        // Before its first report nothing is known of it.
        assert_eq!(snapshot(&reported(json!([left]), json!({}))), None);
        let own = turn(json!("codex"), 20_000, "2026-12-20T09:00:00Z");
        let both = reported(json!([own, left]), json!({}));
        assert_eq!(snapshot(&both).unwrap().used, 20_000.0);
        // A turn that names no agent counts, as every turn does while none is active.
        let unnamed = turn(Value::Null, 30_000, "2026-12-20T09:30:00Z");
        let unnamed = reported(json!([own, unnamed, left]), json!({}));
        assert_eq!(snapshot(&unnamed).unwrap().used, 30_000.0);
        let none = json!({"thread": {"id": "t", "activeProviderThreadId": null}});
        let none = reported(json!([own, left]), none);
        assert_eq!(snapshot(&none).unwrap().used, 712_000.0);
    }

    #[test]
    fn a_turn_taken_back_counts_for_nothing() {
        let turn = |attempt: &str, used: u64, at: &str| {
            json!({"providerThreadId": "codex", "runAttemptId": attempt,
                "tokenUsage": {"usedTokens": used, "updatedAt": at}})
        };
        let turns = json!([
            turn("a1", 20_000, "2026-12-20T09:00:00Z"),
            turn("a2", 90_000, "2026-12-20T10:00:00Z")
        ]);
        let used = |status: &str| {
            let runs = json!({
                "runs": [{"id": "r1", "status": "completed"}, {"id": "r2", "status": status}],
                "attempts": [{"id": "a1", "runId": "r1"}, {"id": "a2", "runId": "r2"}]});
            snapshot(&reported(turns.clone(), runs)).unwrap().used
        };
        assert_eq!(used("completed"), 90_000.0);
        assert_eq!(used("rolled_back"), 20_000.0);
    }

    #[test]
    fn a_running_turn_tells_when_it_compacts() {
        let turn = |threshold: Value| {
            let usage = json!({"usedTokens": 700_000, "maxTokens": 1_000_000,
                "autoCompactThreshold": threshold, "updatedAt": "2026-12-20T10:00:00Z"});
            let turns = json!([{"providerThreadId": "codex", "tokenUsage": usage}]);
            budget_text(&snapshot(&reported(turns, json!({}))).unwrap()).unwrap()
        };
        assert_eq!(turn(json!(900_000)), "200k until auto-compact");
        assert_eq!(turn(Value::Null), "300k left");
    }

    /// A long thread has thousands of turns and items: they are not read at each frame.
    #[test]
    fn a_thread_is_read_once_for_each_change() {
        let usage = |used: u64| {
            json!({"id": "pt", "tokenUsage": {"usedTokens": used,
                "updatedAt": "2026-12-20T10:00:00Z"}})
        };
        let mut harness =
            crate::ui::changed_files::tests::open_thread(json!({"providerTurns": [usage(20_000)]}));
        let app = harness.state_mut();
        let used = |app: &App| app.meter_snapshot().map(|snapshot| snapshot.used);
        assert_eq!(used(app), Some(20_000.0));
        // Behind its back: nothing says that the thread changed.
        let mut other = app.state.detail.as_deref().unwrap().clone();
        other.provider_turns = vec![usage(30_000)];
        app.state.detail = Some(std::sync::Arc::new(other));
        assert_eq!(used(app), Some(20_000.0));
        let told = json!({"kind": "event", "sequence": 3, "event": {
            "type": "provider-turn.updated", "threadId": "a",
            "occurredAt": "2026-12-20T10:00:00Z", "payload": usage(40_000)}});
        app.load_offline_thread(&told).unwrap();
        assert_eq!(used(app), Some(40_000.0));
    }

    /// The meter, painted alone at the bottom of a window, with the pointer's moves and clicks.
    struct Meter {
        harness: egui_kittest::Harness<'static, App>,
    }

    impl Meter {
        const RECT: Rect = Rect::from_min_max(Pos2::new(600.0, 700.0), Pos2::new(628.0, 728.0));

        fn new(provider: &Value, settings: &Value) -> Self {
            let mut harness = crate::app::offline_harness();
            harness.state_mut().state.config =
                json!({"providers": [provider], "settings": settings});
            Self { harness }
        }

        /// One frame: whether the meter was painted, and the texts with their places.
        fn frame(&mut self, events: Vec<egui::Event>) -> (bool, Vec<(String, Rect)>) {
            let ctx = self.harness.ctx.clone();
            let app = self.harness.state_mut();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
                events,
                ..Default::default()
            };
            let mut painted = false;
            let output = ctx.run_ui(input, |ui| {
                painted = app.context_meter(ui, Self::RECT, true);
            });
            let texts = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    Shape::Text(text) => Some((
                        text.galley.text().to_owned(),
                        text.galley.rect.translate(text.pos.to_vec2()),
                    )),
                    _ => None,
                })
                .collect();
            output.drop_without_applying_deltas();
            (painted, texts)
        }

        fn hover(&mut self, pos: Pos2) -> Vec<(String, Rect)> {
            self.frame(vec![egui::Event::PointerMoved(pos)]);
            self.frame(Vec::new()).1
        }

        fn click(&mut self, pos: Pos2) -> Vec<(String, Rect)> {
            self.hover(pos);
            for pressed in [true, false] {
                self.frame(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            self.frame(Vec::new()).1
        }
    }

    fn agent(limits: Value) -> Value {
        json!({"instanceId": "claudeAgent", "driver": "claudeAgent", "enabled": true,
            "status": "ready", "models": [{"slug": "opus"}], "usageLimits": limits})
    }

    #[test]
    fn the_meter_says_the_limits_wait_for_an_answer_and_opens_the_question() {
        let waiting = agent(json!({"windows": [], "needsUsageAccess": true}));
        let mut meter = Meter::new(&waiting, &json!({}));
        assert!(meter.frame(Vec::new()).0, "the meter is not shown");
        let sentence = "Allow usage access to show this agent's limits.";
        let hovered = meter.hover(Meter::RECT.center());
        assert!(hovered.iter().any(|(text, _)| text == sentence));
        assert_eq!(meter.harness.state().page, None);

        let opened = meter.click(Meter::RECT.center());
        assert!(opened.iter().any(|(text, _)| text == sentence));
        let (_, set_up) = opened
            .iter()
            .find(|(text, _)| text == "Set up")
            .expect("the panel has the button to the question");
        meter.click(set_up.center());
        let app = meter.harness.state();
        assert_eq!(app.page, Some(crate::app::Page::Usage));
        assert_eq!(app.usage.metric, 2);
        assert!(app.open_menu.is_none());
        let asked = crate::ui::usage_access::unanswered(
            None,
            app.providers(),
            &app.state.config["settings"],
        );
        assert_eq!(asked.len(), 1, "the page opened has no question");
    }

    #[test]
    fn the_meter_says_nothing_of_limits_that_do_not_wait() {
        let limits = json!({"windows": [], "needsUsageAccess": true});
        let answer = |answer: Value| {
            json!({"providerInstances": {"claudeAgent": {"driver": "claudeAgent",
                "usageAccess": answer}}})
        };
        let mut off = agent(limits.clone());
        off["enabled"] = json!(false);
        for (what, provider, settings) in [
            ("refused", agent(limits.clone()), answer(json!("denied"))),
            ("allowed", agent(limits.clone()), answer(json!("allowed"))),
            ("settings not loaded", agent(limits), Value::Null),
            ("disabled", off, json!({})),
            ("not asked", agent(json!({"windows": []})), json!({})),
            ("no limits", agent(Value::Null), json!({})),
            (
                "malformed",
                agent(json!({"windows": "none", "needsUsageAccess": "yes"})),
                json!({}),
            ),
        ] {
            let mut meter = Meter::new(&provider, &settings);
            assert!(!meter.frame(Vec::new()).0, "{what}");
        }
        // The limits themselves, once they are read.
        let read = agent(json!({"windows": [
            {"kind": "session", "label": "Session", "usedPercent": 3}]}));
        let mut meter = Meter::new(&read, &answer(json!("allowed")));
        let opened = meter.click(Meter::RECT.center());
        assert!(opened.iter().any(|(text, _)| text == "Session limit"));
        assert!(!opened.iter().any(|(text, _)| text == "Set up"));
    }

    #[test]
    fn windows_skip_unavailable_and_sort_session_first() {
        let provider = json!({"usageLimits": {"windows": [
            {"id": "seven_day", "kind": "weekly", "label": "Weekly", "usedPercent": 97},
            {"id": "five_hour", "kind": "session", "label": "Session", "usedPercent": 3},
        ]}});
        let labels: Vec<String> = windows(&provider).into_iter().map(|w| w.label).collect();
        assert_eq!(labels, ["Session limit", "Weekly"]);
        let unavailable = json!({"usageLimits": {
            "windows": [{"kind": "weekly", "label": "Weekly", "usedPercent": 1}],
            "unavailable": {"reason": "unsupported"},
        }});
        assert!(windows(&unavailable).is_empty());
    }
}
