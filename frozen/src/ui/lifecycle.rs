//! Lifecycle cards in the timeline (`V2LifecycleRow.tsx`,
//! `TimelineSystemDivider.tsx`, `MessagesTimeline.tsx`'s `V2SubagentGroup`):
//! an interrupted run and a context handoff as dividers, a fork as a divider
//! whose pill opens the other conversation, and subagents as cards that open
//! their thread, adjacent ones of a provider turn grouped under a
//! disclosure. A card reads the thread's projected subagent for its live
//! status, like upstream. A subagent working on a linked environment names it
//! and opens nothing: its thread is there.
//!
//! Not ported: the subagent hover card (`SubagentTimelineTooltip`), the
//! middle truncation of path-like details, and the provider's own label
//! colors (a handoff's models take the provider mark's tint).

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use serde_json::Value;

use crate::app::App;
use crate::model::{Detail, Subagent, TurnItem};
use crate::theme::{self, Weight, font};
use crate::timeline::WorkEntry;
use crate::ui::thread_pane::open_intent;
use crate::ui::widgets;

const DESTRUCTIVE: Color32 = Color32::from_rgb(251, 65, 74); // --destructive
const SUCCESS: Color32 = Color32::from_rgb(0, 188, 125); // --success
const INFO: Color32 = Color32::from_rgb(43, 127, 255); // --info
/// The subagent card: `py-1.5` around a 12px title and an 11px relaxed line.
const CARD: f32 = 46.0;
/// The group's disclosure: `py-2` around a 12px label and a 10px summary.
const GROUP: f32 = 46.0;

/// A piece of a divider's pill.
enum Piece {
    Icon(&'static str, Color32),
    /// Text, its font, color and widest extent.
    Text(String, FontId, Color32, f32),
    Gap(f32),
}

fn piece_width(ui: &Ui, piece: &Piece) -> f32 {
    match piece {
        Piece::Icon(..) => 12.0,
        Piece::Text(text, font, _, max) => widgets::text_width(ui, text, font.clone()).min(*max),
        Piece::Gap(gap) => *gap,
    }
}

fn paint_pieces(ui: &Ui, mut x: f32, center: f32, pieces: &[Piece]) {
    for piece in pieces {
        match piece {
            Piece::Icon(icon, color) => theme::paint_icon(
                ui,
                icon,
                Rect::from_center_size(Pos2::new(x + 6.0, center), Vec2::splat(12.0)),
                12.0,
                *color,
            ),
            Piece::Text(text, font, color, max) => {
                let galley = widgets::galley_truncated(ui, text, font.clone(), *color, 16.0, *max);
                ui.painter()
                    .galley(Pos2::new(x, center - 8.0), galley, *color);
            }
            Piece::Gap(_) => {}
        }
        x += piece_width(ui, piece);
    }
}

fn divider_height(action: bool) -> f32 {
    if action { 42.0 } else { 40.0 }
}

/// `TimelineSystemDivider`: a centered pill between two hairlines, a button
/// when it has an action. Returns the pill's response.
fn divider(ui: &mut Ui, width: f32, pieces: &[Piece], action: Option<&str>) -> egui::Response {
    let height = divider_height(action.is_some());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let content: f32 = pieces.iter().map(|p| piece_width(ui, p)).sum();
    let pad = if action.is_some() { 11.0 } else { 8.0 };
    let pill_width = (content + pad * 2.0).min(width - 32.0);
    let pill = Rect::from_center_size(
        rect.center(),
        Vec2::new(pill_width, if action.is_some() { 26.0 } else { 24.0 }),
    );
    let response = ui.interact(
        pill,
        ui.id().with(("divider", rect.top() as i32)),
        if action.is_some() {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let line = theme::alpha(theme::border(), 0.7);
    for (from, to) in [
        (rect.left(), pill.left() - 8.0),
        (pill.right() + 8.0, rect.right()),
    ] {
        if to > from {
            ui.painter().rect_filled(
                Rect::from_min_max(
                    Pos2::new(from, rect.center().y - 0.5),
                    Pos2::new(to, rect.center().y + 0.5),
                ),
                0.0,
                line,
            );
        }
    }
    if action.is_some() {
        let fill = if response.hovered() {
            theme::accent()
        } else {
            theme::background()
        };
        ui.painter().rect(
            pill,
            CornerRadius::same(13),
            fill,
            Stroke::new(1.0, line),
            StrokeKind::Inside,
        );
    }
    paint_pieces(ui, pill.left() + pad, pill.center().y, pieces);
    match action {
        Some(label) => response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(label),
        None => response,
    }
}

/// `STATUS_VISUALS`: the dot and the word for a subagent's status.
pub(crate) fn status_visual(status: &str) -> (Color32, &'static str) {
    let muted = theme::muted_foreground();
    match status {
        "pending" => (theme::BLUE_500, "Queued"),
        "running" => (theme::BLUE_500, "Running"),
        "waiting" => (theme::BLUE_500, "Waiting"),
        "idle" => (theme::alpha(muted, 0.5), "Idle · resumable"),
        "completed" => (SUCCESS, "Completed"),
        "failed" => (DESTRUCTIVE, "Failed"),
        _ => (theme::alpha(muted, 0.6), "Stopped"),
    }
}

pub(crate) fn active(status: &str) -> bool {
    matches!(status, "pending" | "running" | "waiting")
}

/// `plainDetail`: one line of a markdown result.
pub(crate) fn plain_detail(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    // `[label](target)` reads as its label.
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find("](").map(|i| open + i) else {
            break;
        };
        let Some(end) = rest[close..].find(')').map(|i| close + i) else {
            break;
        };
        out.push_str(&rest[..open]);
        out.push_str(&rest[open + 1..close]);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    let lines: Vec<String> = out
        .replace('`', "")
        .lines()
        .map(|line| {
            let trimmed = line.trim_start_matches([' ', '\t']);
            match trimmed.strip_prefix(['-', '*']) {
                Some(after) if after.starts_with([' ', '\t']) => after.trim_start().to_owned(),
                _ => line.to_owned(),
            }
        })
        .collect();
    lines
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A subagent as its card shows it: the item, updated by the thread's
/// projected subagent.
struct Agent {
    title: String,
    driver: Option<String>,
    /// The status its label and hover card say.
    status: String,
    /// The status the server sent: a parked agent reads as waiting, but it is
    /// idle, so its dot, its time and its group's do not run.
    sent_status: String,
    /// The linked environment it runs on, where its thread is: none here opens.
    remote: Option<String>,
    detail: Option<String>,
    started_at: Option<String>,
    completed_at: Option<String>,
    child_thread_id: Option<String>,
    /// For the hover card: the instance and model it reported, and
    /// `subagentDetailPreview`.
    instance: Option<String>,
    model: Option<String>,
    preview: Option<String>,
}

/// `subagentDetailPreview`: whitespace collapsed, cut at 280 characters.
pub(crate) fn detail_preview(raw: Option<&str>) -> Option<String> {
    let compact = raw?.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.is_empty() {
        return None;
    }
    Some(match compact.char_indices().nth(280) {
        Some((at, _)) => format!("{}…", compact[..at].trim_end()),
        None => compact,
    })
}

/// The card of a subagent known only from the thread's projection, its
/// detail picked as of `status` when an event reports one.
fn live_agent(live: &Subagent, status: Option<&str>) -> Agent {
    let trimmed = |v: &Option<String>| {
        v.as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    };
    let (result, progress) = (trimmed(&live.result), trimmed(&live.progress));
    let settled = matches!(
        status.unwrap_or(&live.status),
        "completed" | "failed" | "cancelled" | "interrupted"
    );
    let raw = if settled {
        result.or(progress)
    } else {
        progress.or(result)
    };
    let preview = detail_preview(raw.as_deref());
    Agent {
        instance: Some(live.provider_instance_id.clone()).filter(|i| !i.is_empty()),
        model: live.model.clone(),
        preview,
        title: crate::model::subagent_display_title(live.title.as_deref().unwrap_or("Subagent")),
        driver: Some(live.driver.clone()).filter(|d| !d.is_empty()),
        detail: raw
            .filter(|d| !d.to_lowercase().starts_with("child task ended with status"))
            .map(|d| plain_detail(&d))
            .filter(|d| !d.is_empty()),
        started_at: live.started_at.clone(),
        completed_at: live.completed_at.clone(),
        child_thread_id: live.child_thread_id.clone(),
        remote: live.remote_label().map(str::to_owned),
        status: live.display_status().to_owned(),
        sent_status: live.status.clone(),
    }
}

fn agent(item: &TurnItem, detail: &Detail) -> Agent {
    let live: Option<&Subagent> = item
        .str("subagentId")
        .and_then(|id| detail.subagents.iter().find(|a| a.id == id));
    let status = live.map_or(item.status.clone(), |a| a.status.clone());
    let pick = |live: Option<&Option<String>>, key: &str| {
        live.and_then(|v| v.clone())
            .or_else(|| item.str(key).map(str::to_owned))
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let result = pick(live.map(|a| &a.result), "result");
    let progress = pick(live.map(|a| &a.progress), "progress");
    let settled = matches!(
        status.as_str(),
        "completed" | "failed" | "cancelled" | "interrupted"
    );
    let raw = if settled {
        result.or(progress)
    } else {
        progress.or(result)
    };
    let preview = detail_preview(raw.as_deref());
    // The server's placeholder when a child ends without output.
    let detail = raw
        .filter(|d| !d.to_lowercase().starts_with("child task ended with status"))
        .map(|d| plain_detail(&d))
        .filter(|d| !d.is_empty());
    Agent {
        instance: live
            .map(|a| a.provider_instance_id.clone())
            .or_else(|| item.str("providerInstanceId").map(str::to_owned))
            .filter(|i| !i.is_empty()),
        model: live
            .and_then(|a| a.model.clone())
            .or_else(|| item.str("model").map(str::to_owned)),
        preview,
        title: crate::model::subagent_display_title(item.title.as_deref().unwrap_or("Subagent")),
        driver: item.str("driver").map(str::to_owned),
        detail,
        started_at: live
            .and_then(|a| a.started_at.clone())
            .or_else(|| item.started_at.clone()),
        completed_at: live
            .and_then(|a| a.completed_at.clone())
            .or_else(|| item.completed_at.clone()),
        child_thread_id: item.str("childThreadId").map(str::to_owned),
        remote: crate::model::remote_label(item.get("remoteChild"))
            .or_else(|| live.and_then(Subagent::remote_label))
            .map(str::to_owned),
        status: live.map_or_else(|| status.clone(), |a| a.display_status().to_owned()),
        sent_status: status,
    }
}

/// `formatElapsedSeconds` of `deriveSubagentElapsedMs`.
pub(crate) fn elapsed(
    status: &str,
    started_at: Option<&str>,
    completed_at: Option<&str>,
) -> Option<String> {
    let start = crate::timeline::parse_time(started_at?)?;
    let end = if active(status) {
        chrono::Utc::now()
    } else {
        crate::timeline::parse_time(completed_at?)?
    };
    Some(elapsed_label((end - start).num_seconds()))
}

/// `formatElapsedSeconds`.
pub(crate) fn elapsed_label(seconds: i64) -> String {
    let seconds = seconds.max(0);
    let minutes = seconds / 60;
    if minutes == 0 {
        format!("{seconds}s")
    } else if minutes < 60 {
        format!("{minutes}m {:02}s", seconds % 60)
    } else {
        format!("{}h {:02}m", minutes / 60, minutes % 60)
    }
}

/// `summarizeSubagentStatuses`.
pub(crate) fn summarize(statuses: &[&str]) -> String {
    let mut counts = [0usize; 5];
    for status in statuses {
        let slot = match *status {
            s if active(s) => 0,
            "completed" => 1,
            "failed" => 2,
            "idle" => 4,
            _ => 3,
        };
        counts[slot] += 1;
    }
    ["working", "done", "failed", "stopped", "idle"]
        .iter()
        .zip(counts)
        .filter(|(_, count)| *count > 0)
        .map(|(word, count)| format!("{count} {word}"))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// `SubagentAvatar`: the provider's mark in a round tile, the status dot at
/// its corner.
pub(crate) fn avatar(
    ui: &Ui,
    center: Pos2,
    mark: Option<(&'static str, Color32)>,
    status: Option<&str>,
) {
    let painter = ui.painter();
    painter.circle_filled(center, 14.0, theme::background());
    painter.circle(
        center,
        12.0,
        theme::muted(),
        Stroke::new(1.0, theme::alpha(theme::border(), 0.7)),
    );
    let (icon, tint) = mark.unwrap_or(("bot", theme::muted_foreground()));
    theme::paint_icon(
        ui,
        icon,
        Rect::from_center_size(center, Vec2::splat(14.0)),
        14.0,
        tint,
    );
    if let Some(status) = status {
        let dot = center + Vec2::new(12.0 - 3.0, 12.0 - 3.0);
        painter.circle_filled(dot, 6.0, theme::background());
        painter.circle_filled(dot, 4.0, status_visual(status).0);
    }
}

impl App {
    /// A lifecycle row and the space under it.
    pub(crate) fn event_row(&mut self, ui: &mut Ui, id: &str, entries: &[WorkEntry], width: f32) {
        let Some(detail) = self.current_detail() else {
            return;
        };
        let items: Vec<&TurnItem> = entries.iter().filter_map(|e| e.item.as_deref()).collect();
        let Some(first) = items.first() else {
            return;
        };
        if items.len() > 1 {
            self.subagent_group(ui, id, &items, &detail, width);
        } else {
            match first.kind.as_str() {
                "subagent" => self.subagent_card(ui, first, &detail, width, 0.0),
                "fork" => self.fork_divider(ui, first, width),
                "handoff" => self.handoff_divider(ui, first, &detail, width),
                "secret_request" => self.secret_request(ui, first, width),
                "thread_created" => self.created_thread_card(ui, first, width),
                _ => {
                    // `run_interrupt_result`.
                    let mut pieces = vec![
                        Piece::Icon("x", DESTRUCTIVE),
                        Piece::Gap(6.0),
                        Piece::Text(
                            "Run interrupted".into(),
                            font(11.0, Weight::Medium),
                            DESTRUCTIVE,
                            f32::INFINITY,
                        ),
                    ];
                    if let Some(message) = first.str("message").filter(|m| !m.trim().is_empty()) {
                        pieces.push(Piece::Gap(6.0));
                        pieces.push(Piece::Text(
                            format!("·\u{a0}{}", message.trim()),
                            font(11.0, Weight::Regular),
                            theme::alpha(DESTRUCTIVE, 0.7),
                            320.0,
                        ));
                    }
                    divider(ui, width, &pieces, None);
                }
            }
        }
        ui.add_space(8.0);
    }

    /// `V2LifecycleRow`'s resource summary: a thread the run created, under
    /// its final answer, with Open chat.
    fn created_thread_card(&mut self, ui: &mut Ui, item: &TurnItem, width: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 62.0), Sense::hover());
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, theme::alpha(theme::border(), 0.6)),
            egui::StrokeKind::Inside,
        );
        let tile = Rect::from_min_size(rect.min + Vec2::splat(13.0), Vec2::splat(36.0));
        ui.painter().rect_filled(
            tile,
            CornerRadius::same(8),
            theme::alpha(theme::muted(), 0.6),
        );
        theme::paint_icon(ui, "message-square", tile, 16.0, theme::secondary_label());
        let title = item
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or("Created thread");
        let label = "Open chat";
        let button_width = widgets::outline_button_width(ui, false, label);
        let button = Rect::from_min_size(
            Pos2::new(rect.right() - 13.0 - button_width, rect.center().y - 12.0),
            Vec2::new(button_width, 24.0),
        );
        widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(tile.right() + 12.0, rect.top()),
                Pos2::new(button.left() - 12.0, rect.bottom()),
            ),
            title,
            font(14.0, Weight::Medium),
            theme::foreground(),
        );
        let target = item.str("targetThreadId").map(str::to_owned);
        let response = widgets::outline_button(
            ui,
            button,
            ("created-thread", &item.id),
            None,
            label,
            CornerRadius::same(6),
        )
        .on_hover_text(format!(
            "Open {}",
            item.title.as_deref().unwrap_or("created thread")
        ));
        if response.clicked()
            && let Some(target) = target
        {
            self.open_related_thread(&target, None);
        }
    }

    fn fork_divider(&mut self, ui: &mut Ui, item: &TurnItem, width: f32) {
        let from_run = item.get("source")["type"] == "run";
        let (label, action) = if from_run {
            ("Forked from conversation", "Open source conversation")
        } else {
            ("Conversation fork", "Open fork")
        };
        let related = if from_run {
            item.get("source")["threadId"].as_str()
        } else {
            item.str("targetThreadId")
        }
        .map(str::to_owned);
        let muted = theme::muted_foreground();
        let pieces = [
            Piece::Icon("git-fork", muted),
            Piece::Gap(6.0),
            Piece::Text(
                label.into(),
                font(11.0, Weight::Medium),
                muted,
                f32::INFINITY,
            ),
        ];
        if divider(ui, width, &pieces, Some(action)).clicked()
            && let Some(thread) = related
        {
            self.open_related_thread(&thread, None);
        }
    }

    /// `HandoffRow` (`resolveHandoffEndpoints`): the providers the context
    /// came from, an arrow, and the one it went to.
    fn handoff_divider(&self, ui: &mut Ui, item: &TurnItem, detail: &Detail, width: f32) {
        let handoff_run = item
            .run_id
            .as_deref()
            .and_then(|id| detail.runs.iter().find(|r| r.id == id));
        let to_instance = item
            .str("toProviderInstanceId")
            .unwrap_or_default()
            .to_owned();
        let to_model = item.str("toModel").map(str::to_owned).or_else(|| {
            handoff_run
                .filter(|r| r.provider_instance_id == to_instance)
                .map(|r| r.model_selection.model.clone())
        });
        let selections: Vec<(String, Option<String>)> = item
            .get("fromModelSelections")
            .as_array()
            .filter(|list| !list.is_empty())
            .map(|list| {
                list.iter()
                    .map(|s| {
                        (
                            s["instanceId"].as_str().unwrap_or_default().to_owned(),
                            s["model"].as_str().map(str::to_owned),
                        )
                    })
                    .collect()
            })
            .unwrap_or_else(|| {
                item.get("fromProviderInstanceIds")
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|instance| {
                        // The newest run of that instance before the handoff's own.
                        let model = detail
                            .runs
                            .iter()
                            .filter(|r| {
                                r.provider_instance_id == instance
                                    && handoff_run.is_none_or(|h| r.ordinal < h.ordinal)
                            })
                            .max_by_key(|r| r.ordinal)
                            .map(|r| r.model_selection.model.clone());
                        (instance.to_owned(), model)
                    })
                    .collect()
            });
        let failed = item.status == "failed";
        let base = if failed {
            DESTRUCTIVE
        } else {
            theme::muted_foreground()
        };
        let mut pieces = vec![
            Piece::Icon("arrow-right-left", base),
            Piece::Gap(6.0),
            Piece::Text(
                "Context handoff".into(),
                font(11.0, Weight::Medium),
                base,
                f32::INFINITY,
            ),
            Piece::Gap(6.0),
        ];
        let endpoint = |pieces: &mut Vec<Piece>, instance: &str, model: Option<&str>| {
            let selection = crate::model::ModelSelection {
                instance_id: instance.to_owned(),
                model: model.unwrap_or_default().to_owned(),
                options: None,
            };
            let mark = self
                .provider_driver(instance)
                .and_then(|d| crate::ui::pickers::provider_icon(&d));
            let label = match model.filter(|m| !m.trim().is_empty()) {
                Some(_) => self.model_label(&selection).0,
                None => self
                    .providers()
                    .iter()
                    .find(|p| p["instanceId"] == instance)
                    .and_then(|p| p["displayName"].as_str())
                    .unwrap_or(instance)
                    .to_owned(),
            };
            if let Some((icon, tint)) = mark {
                pieces.push(Piece::Icon(icon, theme::alpha(tint, 0.7)));
                pieces.push(Piece::Gap(4.0));
            }
            let color = mark.map_or(base, |(_, tint)| tint);
            pieces.push(Piece::Text(
                label,
                font(11.0, Weight::Medium),
                theme::alpha(color, 0.7),
                160.0,
            ));
        };
        for (index, (instance, model)) in selections.iter().enumerate() {
            endpoint(&mut pieces, instance, model.as_deref());
            if index + 1 < selections.len() {
                pieces.push(Piece::Text(
                    ",".into(),
                    font(11.0, Weight::Regular),
                    theme::alpha(base, 0.7),
                    f32::INFINITY,
                ));
            }
            pieces.push(Piece::Gap(6.0));
        }
        if !selections.is_empty() {
            pieces.push(Piece::Icon("arrow-right", theme::alpha(base, 0.7)));
            pieces.push(Piece::Gap(6.0));
        }
        endpoint(&mut pieces, &to_instance, to_model.as_deref());
        divider(ui, width, &pieces, None);
    }

    /// `SubagentTimelineLink`: opens the child's thread when it has one.
    fn subagent_card(
        &mut self,
        ui: &mut Ui,
        item: &TurnItem,
        detail: &Detail,
        width: f32,
        inset: f32,
    ) {
        let agent = agent(item, detail);
        self.agent_card(ui, &item.id, agent, width, inset, None);
    }

    /// `SubagentNotificationLink`: a notification about a subagent the
    /// thread knows, as that subagent's card with the status it reported
    /// and when. False when the thread has no record of it.
    pub(crate) fn notification_card(&mut self, ui: &mut Ui, entry: &WorkEntry, width: f32) -> bool {
        let Some(item) = entry.item.as_deref().filter(|i| i.kind == "notification") else {
            return false;
        };
        let source = item.get("source");
        let subagent_source =
            matches!(source["kind"].as_str(), Some("subagent" | "delegated_task"))
                || (source["kind"] == "background_task" && source["work"] == "subagent");
        let Some(child) = source["childThreadId"].as_str().filter(|_| subagent_source) else {
            return false;
        };
        let Some(detail) = self.current_detail() else {
            return false;
        };
        let Some(live) = detail
            .subagents
            .iter()
            .find(|a| a.child_thread_id.as_deref() == Some(child))
        else {
            return false;
        };
        let outcome = item.str("outcome").unwrap_or("unknown");
        let status = match outcome {
            "completed" | "failed" | "cancelled" => Some(outcome),
            _ => None,
        };
        let label = match outcome {
            "failed" => "Failed",
            "cancelled" => "Stopped",
            "updated" => "Updated",
            _ => "Finished",
        };
        let agent = live_agent(live, status);
        let time = widgets::clock_time(&entry.created_at, self.now);
        self.agent_card(ui, &item.id, agent, width, 0.0, Some((status, label, time)));
        ui.add_space(8.0);
        true
    }

    /// A subagent's card; `event` draws a past event about it instead: its
    /// status then (none for an update), the label, and when.
    fn agent_card(
        &mut self,
        ui: &mut Ui,
        id: &str,
        agent: Agent,
        width: f32,
        inset: f32,
        event: Option<(Option<&str>, &str, String)>,
    ) {
        let (row, _) = ui.allocate_exact_size(Vec2::new(width, CARD), Sense::hover());
        let rect = row.shrink2(Vec2::new(inset, 0.0));
        let opens = agent.child_thread_id.is_some();
        let response = ui.interact(
            rect,
            ui.id().with(("subagent", id)),
            if opens {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        if opens && response.hovered() {
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(6),
                theme::alpha(theme::accent(), 0.2),
            );
        }
        let mark = agent
            .driver
            .as_deref()
            .and_then(crate::ui::pickers::provider_icon);
        let (shown_status, sent_status) = match &event {
            Some((status, ..)) => (*status, *status),
            None => (
                Some(agent.status.as_str()),
                Some(agent.sent_status.as_str()),
            ),
        };
        avatar(
            ui,
            Pos2::new(rect.left() + 8.0 + 12.0, rect.center().y),
            mark,
            sent_status,
        );
        let muted = theme::muted_foreground();
        let mut right = rect.right() - 8.0;
        if opens {
            theme::paint_icon(
                ui,
                "chevron-right",
                Rect::from_center_size(Pos2::new(right - 7.0, rect.center().y), Vec2::splat(14.0)),
                14.0,
                if response.hovered() {
                    theme::foreground()
                } else {
                    theme::alpha(muted, 0.6)
                },
            );
            right -= 14.0 + 10.0;
        }
        let time = match &event {
            Some((.., timestamp)) => Some(timestamp.clone()),
            None => elapsed(
                &agent.sent_status,
                agent.started_at.as_deref(),
                agent.completed_at.as_deref(),
            ),
        };
        if let Some(time) = time {
            let time_font = font(12.0, Weight::Regular);
            let time_width = widgets::tabular_width(ui, &time, time_font.clone());
            widgets::tabular_text(
                ui,
                Pos2::new(right - time_width, rect.center().y - 8.0),
                &time,
                time_font,
                muted,
                16.0,
            );
            right -= time_width + 10.0;
            if event.is_none() && active(&agent.sent_status) {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
        let left = rect.left() + 8.0 + 24.0 + 10.0;
        let failed = shown_status == Some("failed");
        let status_label = match &event {
            Some((_, label, _)) => *label,
            None => status_visual(&agent.status).1,
        };
        // A task on a linked environment names it after its title, in a third
        // of the line at most.
        let remote = agent.remote.as_ref().map(|label| {
            let label = format!("on {label}");
            let width = widgets::text_width(ui, &label, font(12.0, Weight::Regular));
            (label, width.min((right - left) / 3.0))
        });
        let reserved = remote.as_ref().map_or(0.0, |(_, width)| width + 8.0);
        let mut title_width = widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(left, rect.top() + 6.0),
                Pos2::new(right - reserved, rect.top() + 22.0),
            ),
            &agent.title,
            font(12.0, Weight::Medium),
            theme::foreground(),
        );
        if let Some((label, width)) = remote {
            let start = left + title_width + 8.0;
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(start, rect.top() + 6.0),
                    Pos2::new(start + width, rect.top() + 22.0),
                ),
                &label,
                font(12.0, Weight::Regular),
                muted,
            );
            title_width += reserved;
        }
        if agent.detail.is_some() && (event.is_some() || agent.status != "completed") {
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(left + title_width + 8.0, rect.top() + 7.0),
                    Pos2::new(right, rect.top() + 22.0),
                ),
                status_label,
                font(10.0, Weight::Regular),
                if failed { DESTRUCTIVE } else { muted },
            );
        }
        widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(left, rect.top() + 22.0),
                Pos2::new(right, rect.top() + 40.0),
            ),
            agent.detail.as_deref().unwrap_or(status_label),
            font(11.0, Weight::Regular),
            if failed { DESTRUCTIVE } else { muted },
        );
        let response = if opens {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        };
        self.subagent_hover(ui, rect, response.hovered(), id, &agent, shown_status);
        if let Some(intent) = open_intent(ui, &response)
            && let Some(thread) = agent.child_thread_id
        {
            self.open_related_thread(&thread, Some(intent));
        }
    }

    /// `SubagentTooltipContent` after 150 ms on a card: the model, the
    /// status and time, where it works when that differs from the parent,
    /// and what it last reported.
    fn subagent_hover(
        &mut self,
        ui: &mut Ui,
        card: Rect,
        hovered: bool,
        id: &str,
        agent: &Agent,
        status: Option<&str>,
    ) {
        let key = ui.id().with(("subagent-hover", id));
        let now = ui.input(|i| i.time);
        if !hovered || ui.ctx().dragged_id().is_some() {
            ui.data_mut(|d| d.remove::<f64>(key));
            return;
        }
        let since = ui.data_mut(|d| *d.get_temp_mut_or(key, now));
        if now - since < 0.15 {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(0.15 - (now - since)));
            return;
        }
        let muted = theme::muted_foreground();
        let status = status.unwrap_or(&agent.status);
        let model = agent
            .model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty());
        let model_label = match (&agent.instance, model) {
            (Some(instance), Some(model)) => {
                self.model_label(&crate::model::ModelSelection {
                    instance_id: instance.clone(),
                    model: model.to_owned(),
                    options: None,
                })
                .0
            }
            (None, Some(model)) => model.to_owned(),
            _ => "Not reported".into(),
        };
        let mark = agent
            .driver
            .as_deref()
            .and_then(crate::ui::pickers::provider_icon);
        let working = matches!(status, "running" | "in_progress" | "pending" | "waiting");
        let (status_icon, status_color) = if working {
            ("circle-dashed", INFO)
        } else if matches!(status, "failed" | "error") {
            ("circle-x", theme::error())
        } else if status == "completed" {
            ("check", SUCCESS)
        } else {
            ("circle-dashed", muted)
        };
        let status_text = {
            let text = status.replace('_', " ");
            let mut chars = text.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default()
        };
        let elapsed_text = elapsed(
            &agent.sent_status,
            agent.started_at.as_deref(),
            agent.completed_at.as_deref(),
        );
        // Where it works, when that differs from the parent.
        let parent = self.current_thread();
        let child = agent
            .child_thread_id
            .as_ref()
            .and_then(|c| self.state.threads.iter().find(|t| &t.id == c).cloned());
        let mut places: Vec<(&'static str, String)> = Vec::new();
        if let (Some(parent), Some(child)) = (&parent, &child) {
            let child_project = self.state.project(&child.project_id).cloned();
            if child.project_id != parent.project_id
                && let Some(project) = &child_project
            {
                places.push(("folder", format!("Project {}", project.title)));
            }
            let parent_workspace = parent.worktree_path.clone().or_else(|| {
                self.state
                    .project(&parent.project_id)
                    .map(|p| p.workspace_root.clone())
            });
            let child_workspace = child
                .worktree_path
                .clone()
                .or_else(|| child_project.as_ref().map(|p| p.workspace_root.clone()));
            if let (Some(a), Some(b)) = (parent_workspace, child_workspace)
                && a != b
            {
                let (icon, label) = if child.branch.is_some() {
                    ("git-branch", "Branch")
                } else if child.worktree_path.is_some() {
                    ("folder", "Worktree")
                } else {
                    ("folder", "Workspace")
                };
                let value = child.branch.clone().unwrap_or_else(|| {
                    b.trim_end_matches('/')
                        .rsplit('/')
                        .next()
                        .unwrap_or(&b)
                        .to_owned()
                });
                places.push((icon, format!("{label} {value}")));
            }
        }
        let line = 18.0;
        let rows = 2 + places.len() + usize::from(agent.preview.is_some());
        let width = 320.0f32.min(card.width());
        let height = 12.0 + 16.0 + 6.0 + rows as f32 * line + 12.0;
        let above = card.top() - 6.0 - height;
        let top = if above >= ui.clip_rect().top() {
            above
        } else {
            card.bottom() + 6.0
        };
        let rect = Rect::from_min_size(Pos2::new(card.left(), top), Vec2::new(width, height));
        let painter = ui
            .ctx()
            .layer_painter(egui::LayerId::new(egui::Order::Tooltip, key));
        painter.add(
            egui::epaint::Shadow {
                offset: [0, 10],
                blur: 25,
                spread: 0,
                color: Color32::from_black_alpha(60),
            }
            .as_shape(rect, CornerRadius::same(6)),
        );
        painter.rect(
            rect,
            CornerRadius::same(6),
            widgets::menu_surface(),
            Stroke::new(1.0, widgets::menu_outline()),
            egui::StrokeKind::Inside,
        );
        let child_ui = ui.new_child(
            egui::UiBuilder::new()
                .layer_id(painter.layer_id())
                .max_rect(rect),
        );
        let left = rect.left() + 12.0;
        let inner = width - 24.0;
        let mut y = rect.top() + 12.0;
        widgets::text_in(
            &child_ui,
            Rect::from_min_size(Pos2::new(left, y), Vec2::new(inner, 16.0)),
            &agent.title,
            font(12.0, Weight::Medium),
            theme::foreground(),
        );
        y += 16.0 + 6.0;
        let icon_at = |y: f32| {
            Rect::from_center_size(
                Pos2::new(left + 2.0 + 6.0, y + line / 2.0),
                Vec2::splat(12.0),
            )
        };
        let text_at = |y: f32, right: f32| {
            Rect::from_min_max(Pos2::new(left + 22.0, y), Pos2::new(right, y + line))
        };
        match mark {
            Some((icon, _)) => {
                theme::paint_icon(&child_ui, icon, icon_at(y), 12.0, theme::alpha(muted, 0.6))
            }
            None => theme::paint_icon(&child_ui, "bot", icon_at(y), 12.0, muted),
        }
        widgets::text_in(
            &child_ui,
            text_at(y, rect.right() - 12.0),
            &model_label,
            font(12.0, Weight::Regular),
            theme::alpha(theme::foreground(), 0.75),
        );
        y += line;
        theme::paint_icon(&child_ui, status_icon, icon_at(y), 12.0, status_color);
        let mut right = rect.right() - 12.0;
        if let Some(time) = &elapsed_text {
            let w = widgets::tabular_width(&child_ui, time, font(12.0, Weight::Regular));
            widgets::tabular_text(
                &child_ui,
                Pos2::new(right - w, y + 1.0),
                time,
                font(12.0, Weight::Regular),
                muted,
                16.0,
            );
            right -= w + 8.0;
        }
        widgets::text_in(
            &child_ui,
            text_at(y, right),
            &status_text,
            font(12.0, Weight::Regular),
            muted,
        );
        y += line;
        for (icon, text) in &places {
            theme::paint_icon(&child_ui, icon, icon_at(y), 12.0, muted);
            widgets::text_in(
                &child_ui,
                text_at(y, rect.right() - 12.0),
                text,
                font(12.0, Weight::Regular),
                muted,
            );
            y += line;
        }
        if let Some(preview) = &agent.preview {
            theme::paint_icon(&child_ui, "terminal", icon_at(y), 12.0, muted);
            widgets::text_in(
                &child_ui,
                text_at(y, rect.right() - 12.0),
                preview,
                font(12.0, Weight::Regular),
                muted,
            );
        }
    }

    /// `V2SubagentGroup`: the members' avatars, their count and states, and
    /// the cards once opened.
    fn subagent_group(
        &mut self,
        ui: &mut Ui,
        id: &str,
        items: &[&TurnItem],
        detail: &Detail,
        width: f32,
    ) {
        let key = format!("subagent-group:{id}");
        let expanded = self.expansion.groups.contains(&key);
        let agents: Vec<Agent> = items.iter().map(|item| agent(item, detail)).collect();
        let statuses: Vec<&str> = agents.iter().map(|a| a.sent_status.as_str()).collect();
        let live = statuses.iter().any(|s| active(s));
        let failed = statuses.contains(&"failed");
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, GROUP), Sense::hover());
        let response = ui
            .interact(rect, ui.id().with(&key), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if response.clicked() {
            if !self.expansion.groups.remove(&key) {
                self.expansion.groups.insert(key.clone());
            }
            self.keep_scroll = true;
        }
        let opacity = if expanded || live || response.hovered() {
            1.0
        } else {
            0.55
        };
        let tint = |color: Color32| theme::alpha(color, opacity);
        let mut x = rect.left() + 12.0;
        for agent in agents.iter().take(3) {
            let mark = agent
                .driver
                .as_deref()
                .and_then(crate::ui::pickers::provider_icon);
            avatar(
                ui,
                Pos2::new(x, rect.center().y),
                mark,
                (agents.len() == 1).then_some(agent.sent_status.as_str()),
            );
            x += 24.0 - 6.0;
        }
        if agents.len() > 3 {
            let center = Pos2::new(x, rect.center().y);
            ui.painter()
                .circle_filled(center, 14.0, theme::background());
            ui.painter().circle_filled(center, 12.0, theme::muted());
            let more = format!("+{}", agents.len() - 3);
            let more_font = font(10.0, Weight::Medium);
            let more_width = widgets::text_width(ui, &more, more_font.clone());
            widgets::text(
                ui,
                Pos2::new(center.x - more_width / 2.0, center.y - 7.0),
                &more,
                more_font,
                theme::muted_foreground(),
                14.0,
            );
            x += 24.0 - 6.0;
        }
        // The stack's right edge, then `gap-3`.
        let left = x - 18.0 + 12.0 + 12.0;
        let muted = theme::muted_foreground();
        let mut right = rect.right();
        theme::paint_icon(
            ui,
            if expanded {
                "chevron-up"
            } else {
                "chevron-down"
            },
            Rect::from_center_size(Pos2::new(right - 7.0, rect.center().y), Vec2::splat(14.0)),
            14.0,
            tint(muted),
        );
        right -= 14.0 + 12.0;
        // `subagentGroupTiming`: the earliest start to the latest end.
        let start = agents.iter().filter_map(|a| a.started_at.clone()).min();
        let end = agents
            .iter()
            .map(|a| a.completed_at.clone())
            .collect::<Option<Vec<_>>>()
            .and_then(|ends| ends.into_iter().max());
        let timing_status = if live { "running" } else { "completed" };
        if let Some(time) = elapsed(timing_status, start.as_deref(), end.as_deref()) {
            let time_font = font(12.0, Weight::Regular);
            let time_width = widgets::tabular_width(ui, &time, time_font.clone());
            widgets::tabular_text(
                ui,
                Pos2::new(right - time_width, rect.center().y - 8.0),
                &time,
                time_font,
                tint(muted),
                16.0,
            );
            right -= time_width + 12.0;
            if live {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
        let label = format!("{} subagents", agents.len());
        let text_color = if expanded || live {
            theme::foreground()
        } else {
            muted
        };
        widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(left, rect.top() + 8.0),
                Pos2::new(right, rect.top() + 24.0),
            ),
            &label,
            font(12.0, Weight::SemiBold),
            tint(text_color),
        );
        widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(left, rect.top() + 24.0),
                Pos2::new(right, rect.top() + 38.0),
            ),
            &summarize(&statuses),
            font(10.0, Weight::Regular),
            tint(if live {
                theme::BLUE_500
            } else if failed {
                DESTRUCTIVE
            } else {
                muted
            }),
        );
        if !expanded {
            return;
        }
        // The members, in a bordered panel (`mt-1 mb-1 p-1`).
        ui.add_space(4.0);
        let top = ui.cursor().top();
        let panel = Rect::from_min_size(
            Pos2::new(rect.left(), top),
            Vec2::new(width, items.len() as f32 * CARD + 8.0),
        );
        ui.painter().rect(
            panel,
            CornerRadius::same(8),
            theme::alpha(theme::card(), 0.3),
            Stroke::new(1.0, theme::alpha(theme::border(), 0.6)),
            StrokeKind::Inside,
        );
        ui.add_space(4.0);
        for item in items {
            self.subagent_card(ui, item, detail, width, 4.0);
        }
        ui.add_space(4.0 + 4.0);
    }
}

impl App {
    /// The parent that `subagent_header` opens: none beside its parent.
    fn parent_to_open(&self, thread: &crate::model::Thread) -> Option<String> {
        let parent = thread.lineage.parent_thread_id.as_ref();
        parent
            .filter(|parent| self.main_thread_id() != Some(parent))
            .cloned()
    }

    /// The height of `subagent_header`: the timeline counts it before it draws it, and one that
    /// differs would have every frame laid out twice.
    pub(crate) fn subagent_header_height(&self, thread: &crate::model::Thread) -> f32 {
        divider_height(self.parent_to_open(thread).is_some())
    }

    /// "Subagent of · <parent>", opening the parent (`MessagesTimeline`'s
    /// list header for a subagent thread).
    pub(crate) fn subagent_header(
        &mut self,
        ui: &mut Ui,
        thread: &crate::model::Thread,
        width: f32,
    ) {
        let title = thread
            .lineage
            .parent_thread_id
            .as_deref()
            .and_then(|id| self.listed_thread(id))
            .map_or_else(|| "Parent thread".to_owned(), |t| t.title.clone());
        let muted = theme::muted_foreground();
        let pieces = [
            Piece::Icon("bot", muted),
            Piece::Gap(6.0),
            Piece::Text(
                "Subagent of".into(),
                font(11.0, Weight::Medium),
                muted,
                f32::INFINITY,
            ),
            Piece::Gap(4.0),
            Piece::Text(
                format!("· {title}"),
                font(11.0, Weight::Regular),
                theme::alpha(muted, 0.7),
                320.0,
            ),
        ];
        let parent = self.parent_to_open(thread);
        let action = parent.as_ref().map(|_| "Open parent thread");
        let response = divider(ui, width, &pieces, action);
        if response.clicked()
            && let Some(parent) = parent
        {
            self.open_thread_route(parent);
        }
    }

    /// `ProviderSubagentBar`: the model, its effort and what the subagent
    /// does, "Runs on its own", and Open parent, where the composer was.
    pub(crate) fn provider_subagent_bar(
        &mut self,
        ui: &mut Ui,
        top_left: Pos2,
        width: f32,
        thread: &crate::model::Thread,
    ) {
        let bar = Rect::from_min_size(top_left, Vec2::new(width, 48.0));
        ui.painter().rect(
            bar,
            CornerRadius::same(22),
            theme::card(),
            Stroke::new(1.0, theme::border()),
            StrokeKind::Inside,
        );
        let center = bar.center().y;
        let mut x = bar.left() + 20.0;
        let provider = self
            .providers()
            .iter()
            .find(|p| p["instanceId"] == thread.model_selection.instance_id.as_str())
            .cloned();
        if let Some((icon, color)) = provider.as_ref().and_then(|p| {
            crate::ui::pickers::provider_icon(p["driver"].as_str().unwrap_or_default())
        }) {
            theme::paint_icon(
                ui,
                icon,
                Rect::from_center_size(Pos2::new(x + 8.0, center), Vec2::splat(16.0)),
                16.0,
                color,
            );
            x += 16.0 + 12.0;
        }
        let (model, _) = self.model_label(&thread.model_selection);
        let text = |ui: &Ui, x: &mut f32, text: &str, weight: Weight, color: Color32| {
            let width = widgets::text_width(ui, text, font(14.0, weight));
            widgets::text(
                ui,
                Pos2::new(*x, center - 10.0),
                text,
                font(14.0, weight),
                color,
                20.0,
            );
            *x += width + 12.0;
        };
        text(ui, &mut x, &model, Weight::Medium, theme::foreground());
        if let Some(effort) = self.traits_label(&thread.model_selection) {
            text(
                ui,
                &mut x,
                &effort,
                Weight::Regular,
                theme::muted_foreground(),
            );
        }
        let detail = self.current_detail();
        let (status, active) = detail
            .as_deref()
            .map_or(("Starting".to_owned(), true), |d| {
                crate::timeline::provider_subagent_status(d, self.now)
            });
        if active {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
        }
        text(
            ui,
            &mut x,
            &status,
            Weight::Regular,
            theme::muted_foreground(),
        );
        // Open parent at the right, "Runs on its own" before it.
        let mut right = bar.right() - 8.0;
        if let Some(parent) = thread.lineage.parent_thread_id.clone() {
            let label = "Open parent";
            let button_width =
                9.0 + 16.0 + 6.0 + widgets::text_width(ui, label, font(14.0, Weight::Medium)) + 9.0;
            let button = Rect::from_min_size(
                Pos2::new(right - button_width, center - 14.0),
                Vec2::new(button_width, 28.0),
            );
            let response = ui
                .interact(button, ui.id().with("subagent-open-parent"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if response.hovered() {
                ui.painter()
                    .rect_filled(button, CornerRadius::same(8), theme::accent());
            }
            theme::paint_icon(
                ui,
                "arrow-up-left",
                Rect::from_center_size(
                    Pos2::new(button.left() + 9.0 + 8.0, center),
                    Vec2::splat(16.0),
                ),
                16.0,
                theme::foreground(),
            );
            widgets::text(
                ui,
                Pos2::new(button.left() + 9.0 + 16.0 + 6.0, center - 10.0),
                label,
                font(14.0, Weight::Medium),
                theme::foreground(),
                20.0,
            );
            if response.clicked() {
                self.open_thread_route(parent);
            }
            right = button.left() - 12.0;
        }
        let own = "Runs on its own";
        let own_width = widgets::text_width(ui, own, font(14.0, Weight::Regular));
        if width >= 640.0 && right - own_width > x {
            widgets::text(
                ui,
                Pos2::new(right - own_width, center - 10.0),
                own,
                font(14.0, Weight::Regular),
                theme::muted_foreground(),
                20.0,
            );
        }
    }
}

/// Fuzzing's entry point (`crate::fuzzing::client_text`): an event's detail text.
#[cfg(any(test, feature = "fuzzing"))]
pub(crate) fn fuzz(text: &str) {
    let _ = plain_detail(text);
    let _ = detail_preview(Some(text));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_previews_collapse_and_cut() {
        assert_eq!(detail_preview(Some("  a\n\n b  ")).as_deref(), Some("a b"));
        assert_eq!(detail_preview(Some("   ")), None);
        let long = "x".repeat(300);
        let cut = detail_preview(Some(&long)).unwrap();
        assert_eq!(cut.chars().count(), 281);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn a_parked_subagent_reads_as_waiting() {
        let item: TurnItem = serde_json::from_value(serde_json::json!({
            "id": "i", "type": "subagent", "status": "running", "subagentId": "n",
            "title": "Worker", "childThreadId": null}))
        .unwrap();
        let shown = |agent_state: Value| {
            let mut live = serde_json::json!({"id": "n", "status": "idle"});
            for (key, value) in agent_state.as_object().unwrap() {
                live[key] = value.clone();
            }
            let detail: Detail =
                serde_json::from_value(serde_json::json!({"subagents": [live]})).unwrap();
            let shown = agent(&item, &detail).status;
            assert_eq!(live_agent(&detail.subagents[0], None).status, shown);
            status_visual(&shown).1
        };
        assert_eq!(shown(serde_json::json!({"parked": true})), "Waiting");
        assert_eq!(shown(serde_json::json!({})), "Idle · resumable");
        assert_eq!(
            shown(serde_json::json!({"parked": true, "status": "completed"})),
            "Completed"
        );
    }

    #[test]
    fn a_parked_subagent_does_not_tick() {
        let detail: Detail = serde_json::from_value(serde_json::json!({"subagents": [
            {"id": "n", "status": "idle", "parked": true,
             "startedAt": "2026-01-01T00:00:00.000Z"}
        ]}))
        .unwrap();
        let agent = live_agent(&detail.subagents[0], None);
        assert!(!active(&agent.sent_status));
        assert_eq!(
            elapsed(&agent.sent_status, agent.started_at.as_deref(), None),
            None
        );
    }

    #[test]
    fn a_remote_subagent_names_its_environment_and_opens_nothing() {
        let remote = |item_child: Value, agent_child: Value| {
            let item: TurnItem = serde_json::from_value(serde_json::json!({
                "id": "i", "type": "subagent", "status": "running", "subagentId": "n",
                "remoteChild": item_child}))
            .unwrap();
            let detail: Detail = serde_json::from_value(serde_json::json!({"subagents": [
                {"id": "n", "status": "running", "remoteChild": agent_child}
            ]}))
            .unwrap();
            let agent = agent(&item, &detail);
            assert_eq!(agent.child_thread_id, None);
            agent.remote
        };
        let studio = serde_json::json!({
            "environmentId": "e", "threadId": "t", "label": "Studio"});
        assert_eq!(
            remote(studio.clone(), Value::Null).as_deref(),
            Some("Studio")
        );
        assert_eq!(remote(Value::Null, studio).as_deref(), Some("Studio"));
        assert_eq!(remote(Value::Null, Value::Null), None);
        // Malformed or empty: no name to show.
        let odd = serde_json::json!({"label": 3});
        assert_eq!(remote(odd, serde_json::json!({"label": ""})), None);
    }

    #[test]
    fn details_read_as_one_plain_line() {
        assert_eq!(
            plain_detail("- Fixed [the parser](src/p.rs)\n- Ran `cargo test`"),
            "Fixed the parser Ran cargo test"
        );
    }

    #[test]
    fn group_states_count_in_reading_order() {
        assert_eq!(
            summarize(&["completed", "running", "failed", "completed", "interrupted"]),
            "1 working · 2 done · 1 failed · 1 stopped"
        );
    }
}
