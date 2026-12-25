//! The Subagents surface of the right panel (`ThreadSubagentsPanel.tsx`): the main thread's
//! subagents, what each does and for how long, those they launched under them, and a workflow's
//! phases and steps. A row opens its thread in a tab (`crate::ui::thread_pane`).

pub(crate) mod card;
mod opening;
pub(crate) mod overview;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

use crate::app::panes::PerThread;
use crate::app::{App, PanelTab};
use crate::model::ModelSelection;
use crate::theme::{self, Weight, font};
use crate::ui::lifecycle::{avatar, summarize};
use crate::ui::thread_details::status_label;
use crate::ui::thread_pane::{OpenIntent, open_intent};
use crate::ui::widgets;
use card::{Card, Side};
use overview::{Activity, Member, Phase, Row};

/// `min-h-12`.
const ROW: f32 = 48.0;
/// `h-7`.
const PHASE: f32 = 28.0;
const FOOTER: f32 = 29.0;
/// `p-1.5`.
const PADDING: f32 = 6.0;
/// How far a child is from its parent, three times at most: a panel is narrow.
const INDENT: f32 = 20.0;
const AVATAR: f32 = 24.0;

#[derive(Default)]
pub(crate) struct SubagentsPanel {
    /// The rows, the thread they are of and the revision they were made at.
    rows: Option<(String, u64, Arc<Vec<Row>>)>,
    /// The workflows of the threads on screen, by the revision of the thread that launched each.
    openings: PerThread<Option<Arc<overview::Opening>>>,
    /// The workflows and phases opened or folded by hand.
    folds: HashMap<String, bool>,
    /// The Stops sent, by child thread, and what the reply to each answers.
    stops: HashMap<String, String>,
}

impl SubagentsPanel {
    /// What the reply to the last Stop of `child` answers.
    pub(crate) fn stop_asked(&self, child: &str) -> Option<&str> {
        self.stops.get(child).map(String::as_str)
    }

    pub(crate) fn stopping(&mut self, child: &str, key: String) {
        self.stops.insert(child.to_owned(), key);
    }
}

impl Activity {
    pub(crate) fn color(self) -> Color32 {
        match self {
            Self::Running => theme::muted_foreground(),
            Self::Approval | Self::Input => theme::BLUE_500,
        }
    }

    /// What a screen reader says after the tab's name.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Approval => "needs approval",
            Self::Input => "needs input",
            Self::Running => "running",
        }
    }
}

/// One line of the surface.
enum Line<'a> {
    Agent(&'a Row),
    Phase {
        phase: &'a Phase,
        depth: usize,
        fold: String,
        open: bool,
    },
    Member {
        row: &'a Row,
        member: &'a Member,
        depth: usize,
    },
}

impl Line<'_> {
    fn height(&self) -> f32 {
        match self {
            Self::Phase { .. } => PHASE,
            Self::Agent(_) | Self::Member { .. } => ROW,
        }
    }
}

/// What a click on a line asks, done once all are drawn.
enum Pick {
    Open(String, OpenIntent),
    Fold(String, bool),
}

/// The text pieces of a line, from left to right, cut where the room ends.
struct Pen {
    x: f32,
    right: f32,
    center: f32,
}

impl Pen {
    fn text(&mut self, ui: &Ui, text: &str, font: FontId, color: Color32, gap: f32) {
        if self.x >= self.right {
            return;
        }
        let at = Rect::from_min_max(
            Pos2::new(self.x, self.center - 10.0),
            Pos2::new(self.right, self.center + 10.0),
        );
        self.x += widgets::text_in(ui, at, text, font, color) + gap;
    }

    fn icon(&mut self, ui: &Ui, icon: &str, size: f32, color: Color32, gap: f32) {
        if self.x + size > self.right {
            return;
        }
        let center = Pos2::new(self.x + size / 2.0, self.center);
        theme::paint_icon(
            ui,
            icon,
            Rect::from_center_size(center, Vec2::splat(size)),
            size,
            color,
        );
        self.x += size + gap;
    }
}

impl App {
    /// Whether the main thread has subagents to list.
    pub(crate) fn subagents_available(&self) -> bool {
        let Some(host) = self.main_thread_id() else {
            return false;
        };
        let detail = self.open_detail(host);
        overview::any(host, detail.as_deref(), &self.state.threads)
    }

    /// Shows the Subagents surface in the main thread's panel.
    pub(crate) fn open_subagents(&mut self) {
        if let Some(panel) = self.panel_mut() {
            panel.show(PanelTab::Subagents, |tab| *tab == PanelTab::Subagents);
            panel.open = true;
        }
    }

    /// What the Subagents tab's dot tells: a request below the main thread, or work.
    pub(crate) fn subagents_activity(&self) -> Option<Activity> {
        let host = self.main_thread_id()?;
        let request = self.listed_thread(host)?.pending_subagent_request.clone();
        if let Some(request) = request {
            return Some(if request == "approval" {
                Activity::Approval
            } else {
                Activity::Input
            });
        }
        let detail = self.open_detail(host);
        overview::any_working(host, detail.as_deref(), &self.state.threads)
            .then_some(Activity::Running)
    }

    fn subagent_rows(&mut self, host: &str) -> Arc<Vec<Row>> {
        let revision = self.state.revision;
        if let Some((of, at, rows)) = &self.subagents.rows
            && of == host
            && *at == revision
        {
            return rows.clone();
        }
        let detail = self.open_detail(host);
        let rows = overview::overview(host, detail.as_deref(), &self.state.threads);
        let rows = Arc::new(rows);
        self.subagents.rows = Some((host.to_owned(), revision, rows.clone()));
        rows
    }

    pub(crate) fn subagents_surface(&mut self, ui: &mut Ui, body: Rect) {
        let Some(host) = self.main_thread_id().cloned() else {
            return;
        };
        // In a narrow window the chat is under the panel: no click goes through to it.
        ui.interact(body, ui.id().with("subagents"), Sense::click());
        let rows = self.subagent_rows(&host);
        if rows.is_empty() {
            self.no_subagents(ui, body, &host);
            return;
        }
        let lines = self.subagent_lines(&rows);
        let list = Rect::from_min_max(body.min, Pos2::new(body.right(), body.bottom() - FOOTER));
        let mut picked = None;
        let mut area = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical()
            .id_salt(("subagents", &host))
            .auto_shrink([false, false])
            .show_viewport(&mut area, |ui, viewport| {
                let height: f32 = lines.iter().map(Line::height).sum();
                ui.set_height(height + 2.0 * PADDING);
                let origin = ui.max_rect().min;
                let mut top = PADDING;
                for line in &lines {
                    let height = line.height();
                    if top + height >= viewport.top() && top <= viewport.bottom() {
                        let rect = Rect::from_min_size(
                            origin + Vec2::new(PADDING, top),
                            Vec2::new(list.width() - 2.0 * PADDING, height),
                        );
                        picked = self.subagent_line(ui, rect, &host, line).or(picked.take());
                    }
                    top += height;
                }
            });
        self.subagents_footer(ui, Rect::from_min_max(list.left_bottom(), body.max), &rows);
        if rows
            .iter()
            .any(|row| overview::working(row.counted_status()))
        {
            // How long each has worked, in seconds.
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        match picked {
            Some(Pick::Open(id, intent)) => self.open_related_thread(&id, Some(intent)),
            Some(Pick::Fold(fold, open)) => {
                self.subagents.folds.insert(fold, open);
            }
            None => {}
        }
    }

    /// The rows, and under a workflow that is open its phases and their steps.
    fn subagent_lines<'a>(&self, rows: &'a [Row]) -> Vec<Line<'a>> {
        let folds = &self.subagents.folds;
        let mut lines = Vec::with_capacity(rows.len());
        for row in rows {
            lines.push(Line::Agent(row));
            let Some(workflow) = row.workflow.as_ref().filter(|_| self.workflow_open(row)) else {
                continue;
            };
            let depth = row.depth + 1;
            for phase in &workflow.phases {
                let fold = format!("{}\0{}", row.key, phase.index);
                let open = folds.get(&fold).copied();
                let open = open.unwrap_or_else(|| phase.running());
                lines.push(Line::Phase {
                    phase,
                    depth,
                    fold,
                    open,
                });
                let members = phase.members.iter().filter(|_| open);
                lines.extend(members.map(|member| Line::Member { row, member, depth }));
            }
            let unphased = workflow.unphased.iter();
            lines.extend(unphased.map(|member| Line::Member { row, member, depth }));
        }
        lines
    }

    fn workflow_open(&self, row: &Row) -> bool {
        let by_hand = self.subagents.folds.get(&row.key).copied();
        by_hand.unwrap_or_else(|| overview::working(row.counted_status()))
    }

    /// Nothing to list: none yet, or not known yet.
    fn no_subagents(&mut self, ui: &mut Ui, body: Rect, host: &str) {
        let muted = theme::muted_foreground();
        let center = body.center();
        let failed = self.thread_load_failed();
        if self.open_detail(host).is_none() && !failed {
            let small = font(12.0, Weight::Regular);
            let text = "Loading…";
            ui.painter()
                .text(center, Align2::CENTER_CENTER, text, small, muted);
            return;
        }
        let icon = Rect::from_center_size(center - Vec2::new(0.0, 16.0), Vec2::splat(24.0));
        theme::paint_icon(ui, "bot", icon, 24.0, theme::alpha(muted, 0.6));
        let text = if failed {
            "Could not load subagents"
        } else {
            "No subagents yet"
        };
        ui.painter().text(
            center + Vec2::new(0.0, 14.0),
            Align2::CENTER_CENTER,
            text,
            font(14.0, Weight::Medium),
            theme::foreground(),
        );
        if failed {
            let width = widgets::outline_button_width(ui, false, "Retry");
            let button =
                Rect::from_center_size(center + Vec2::new(0.0, 44.0), Vec2::new(width, 24.0));
            let corners = egui::CornerRadius::same(8);
            if widgets::outline_button(ui, button, "subagents-retry", None, "Retry", corners)
                .clicked()
            {
                self.retry_thread(host);
            }
        }
    }

    fn subagents_footer(&self, ui: &Ui, rect: Rect, rows: &[Row]) {
        let border = Stroke::new(1.0, theme::alpha(theme::border(), 0.6));
        ui.painter().hline(rect.x_range(), rect.top() + 0.5, border);
        let statuses: Vec<&str> = rows.iter().map(Row::counted_status).collect();
        let noun = if rows.len() == 1 {
            "subagent"
        } else {
            "subagents"
        };
        let text = format!("{} · {} {noun}", summarize(&statuses), rows.len());
        let space = rect.shrink2(Vec2::new(10.0, 0.0));
        let small = font(10.0, Weight::Regular);
        widgets::text_in(ui, space, &text, small, theme::muted_foreground());
    }

    fn subagent_line(&mut self, ui: &mut Ui, rect: Rect, host: &str, line: &Line) -> Option<Pick> {
        match line {
            Line::Agent(row) => self.subagent_row(ui, rect, host, row),
            Line::Phase {
                phase,
                depth,
                fold,
                open,
            } => {
                let now = self.now.timestamp_millis();
                phase_row(ui, rect, phase, *depth, fold, *open, now)
            }
            Line::Member { row, member, depth } => {
                self.subagent_member_row(ui, rect, row, member, *depth, Side::Left)
            }
        }
    }

    /// The provider's mark of an instance, or of the driver that a record names.
    fn agent_mark(&self, instance: &str, driver: &str) -> Option<(&'static str, Color32)> {
        let known = self.provider_driver(instance);
        crate::ui::pickers::provider_icon(known.as_deref().unwrap_or(driver))
    }

    /// Whether the main thread's panel has a tab for the thread `id`.
    fn has_thread_tab(&self, id: &str) -> bool {
        let panel = self.main_thread_id().and_then(|main| self.panels.get(main));
        let tabs = panel.into_iter().flat_map(|panel| &panel.tabs);
        tabs.into_iter()
            .any(|tab| matches!(tab, PanelTab::Thread { id: shown } if shown == id))
    }

    fn subagent_row(&mut self, ui: &mut Ui, rect: Rect, host: &str, row: &Row) -> Option<Pick> {
        let status = row.shown_status();
        let active = row.standing.active();
        let word = match row.attention {
            Some(Activity::Approval) => "Needs approval",
            Some(Activity::Input) => "Needs input",
            _ => status_label(Some(status)),
        };
        let opens = row.thread_id.is_some();
        let response = line_response(ui, rect, &row.key, opens, &format!("{}, {word}", row.title));
        self.subagent_hover_card(ui, &response, Side::Left, || Card {
            title: row.title.clone(),
            driver: row.driver.clone(),
            selection: ModelSelection {
                instance_id: row.instance.clone(),
                model: row.model.clone().unwrap_or_default(),
                options: row.options.clone(),
            },
            status: status.to_owned(),
            elapsed: row.standing.elapsed(),
            child: row.thread_id.clone(),
            parent: Some(host.to_owned()),
            preview: row.preview.clone(),
        });
        let hovered = ui.rect_contains_pointer(rect);
        let mark = self.agent_mark(&row.instance, &row.driver);
        let left = line_start(ui, rect, row.depth, mark, row.standing.status);
        let muted = theme::muted_foreground();
        let small = font(10.0, Weight::Regular);

        let mut right = rect.right() - 8.0;
        let (first, second) = (rect.top() + 16.0, rect.top() + 33.0);
        let mut picked = None;
        if row.workflow.is_some() {
            let open = self.workflow_open(row);
            let button =
                Rect::from_center_size(Pos2::new(right - 8.0, rect.center().y), Vec2::splat(20.0));
            let (icon, verb) = if open {
                ("chevron-up", "Collapse")
            } else {
                ("chevron-down", "Expand")
            };
            let label = format!("{verb} {}", row.title);
            let id = ("workflow-fold", &row.key);
            if widgets::icon_button(ui, button, id, icon, 14.0, muted, &label).clicked() {
                picked = Some(Pick::Fold(row.key.clone(), !open));
            }
            right = button.left() - 4.0;
        }
        // What can be done with it takes the place of how it stands.
        if hovered && let Some(id) = &row.thread_id {
            let button =
                Rect::from_center_size(Pos2::new(right - 12.0, rect.center().y), Vec2::splat(24.0));
            let label = "Open in main view";
            let icon = "arrow-up-right";
            let salt = ("subagent-main", &row.key);
            if widgets::icon_button(ui, button, salt, icon, 14.0, muted, label).clicked() {
                picked = Some(Pick::Open(id.clone(), OpenIntent::Alternate));
            }
            right = button.left() - 2.0;
        }
        if hovered && let Some(stop) = &row.stop {
            let button =
                Rect::from_center_size(Pos2::new(right - 12.0, rect.center().y), Vec2::splat(24.0));
            let child = row.thread_id.as_deref().unwrap_or(&row.key);
            self.stop_button(ui, button, "subagent-stop", host, child, stop.clone());
            right = button.left() - 2.0;
        }
        let mut end = right;
        if !hovered {
            let failed = row.standing.status == "failed";
            let elapsed = row.standing.elapsed();
            let named = active || failed || status == "waiting" || row.attention.is_some();
            let color = match status {
                _ if row.attention.is_some() || active => theme::BLUE_500,
                "failed" => theme::error(),
                _ => muted,
            };
            let mut pieces = Vec::new();
            if let Some(elapsed) = &elapsed {
                pieces.push((elapsed.as_str(), muted));
            }
            if named || elapsed.is_none() {
                if elapsed.is_some() {
                    pieces.push(("·", muted));
                }
                pieces.push((word, color));
            }
            for (text, color) in pieces {
                end = text_before(ui, end, first, text, small.clone(), color) - 4.0;
            }
        }

        let mut pen = Pen {
            x: left,
            right: end - 4.0,
            center: first,
        };
        pen.title(ui, &row.title, title_reserve(row));
        if let Some(id) = &row.thread_id
            && self.has_thread_tab(id)
        {
            let dot = Pos2::new(pen.x + 3.0, first);
            ui.painter()
                .circle_filled(dot, 3.0, theme::alpha(theme::primary(), 0.7));
            pen.x += 6.0 + 6.0;
        }
        if row.children > 0 {
            pen.icon(ui, "git-fork", 12.0, muted, 2.0);
            pen.text(ui, &row.children.to_string(), small.clone(), muted, 6.0);
        }
        if let Some(remote) = &row.remote {
            pen.text(ui, &format!("on {remote}"), small.clone(), muted, 6.0);
        }

        let mut end = right;
        let settled = !active && !hovered;
        if settled && let Some(at) = &row.standing.updated_at {
            let ago = crate::ui::palette::relative_ago(at, self.now);
            let faint = theme::alpha(muted, 0.7);
            end = text_before(ui, end, second, &ago, small.clone(), faint) - 8.0;
        }
        let mut pen = Pen {
            x: left,
            right: end,
            center: second,
        };
        if let Some(model) = &row.model {
            let selection = ModelSelection {
                instance_id: row.instance.clone(),
                model: model.clone(),
                ..ModelSelection::default()
            };
            let (label, _) = self.model_label(&selection);
            pen.text(ui, &label, small.clone(), muted, 4.0);
        }
        if let Some(branch) = &row.branch {
            pen.icon(ui, "git-branch", 10.0, muted, 2.0);
            // `max-w-28`.
            let room = pen.right;
            pen.right = room.min(pen.x + 112.0);
            pen.text(ui, branch, theme::mono(10.0), muted, 4.0);
            pen.right = room;
        }
        if let Some(preview) = &row.preview {
            let color = if row.standing.status == "failed" {
                theme::alpha(theme::error(), 0.9)
            } else {
                theme::alpha(muted, 0.85)
            };
            let alone = row.model.is_none() && row.branch.is_none();
            let dot = if alone { "" } else { "· " };
            pen.text(ui, &format!("{dot}{preview}"), small, color, 0.0);
        }

        picked.or_else(|| {
            let intent = open_intent(ui, &response)?;
            Some(Pick::Open(row.thread_id.clone()?, intent))
        })
    }

    fn subagent_member_row(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        row: &Row,
        member: &Member,
        depth: usize,
        side: Side,
    ) -> Option<Pick> {
        // A step names its thread before the server lists it, and the thread can be gone.
        let thread = member.thread_id.as_ref();
        let thread = thread.filter(|id| self.listed_thread(id).is_some());
        let word = status_label(Some(member.status));
        let name = format!("{}, {word}", member.title);
        let key = format!("{}\0step\0{}", row.key, member.key);
        let response = line_response(ui, rect, &key, thread.is_some(), &name);
        let now = self.now.timestamp_millis();
        let elapsed = member.elapsed(now);
        self.subagent_hover_card(ui, &response, side, || Card {
            title: member.title.clone(),
            driver: row.driver.clone(),
            selection: ModelSelection {
                instance_id: row.instance.clone(),
                model: member.model.clone().unwrap_or_default(),
                options: member.options.clone(),
            },
            status: member.status.to_owned(),
            elapsed: elapsed.clone(),
            // T3 says of a step neither its thread's title nor where it works.
            child: None,
            parent: None,
            preview: member.detail.clone(),
        });
        let mark = self.agent_mark(&row.instance, &row.driver);
        let left = line_start(ui, rect, depth, mark, member.status);
        let failed = member.status == "failed";
        let muted = theme::muted_foreground();
        let small = font(10.0, Weight::Regular);
        let (first, second) = (rect.top() + 16.0, rect.top() + 33.0);
        let trailing = if member.cached {
            "Cached"
        } else {
            elapsed.as_deref().unwrap_or(word)
        };
        let color = if failed { theme::error() } else { muted };
        let right = rect.right() - 8.0;
        let end = text_before(ui, right, first, trailing, small.clone(), color);
        let mut pen = Pen {
            x: left,
            right: end - 8.0,
            center: first,
        };
        pen.title(ui, &member.title, 0.0);
        if let Some(detail) = &member.detail {
            let color = if failed {
                theme::alpha(theme::error(), 0.9)
            } else {
                theme::alpha(muted, 0.85)
            };
            let mut pen = Pen {
                x: left,
                right,
                center: second,
            };
            pen.text(ui, detail, small, color, 0.0);
        }
        let intent = open_intent(ui, &response)?;
        Some(Pick::Open(thread?.clone(), intent))
    }
}

impl Pen {
    /// A line's title; `reserve` is the room that what follows it needs.
    fn title(&mut self, ui: &Ui, title: &str, reserve: f32) {
        let right = self.right;
        self.right -= reserve;
        let color = theme::foreground();
        self.text(ui, title, font(14.0, Weight::Medium), color, 6.0);
        self.right = right;
    }
}

/// The room for what follows a row's title: it is never cut for it, so it is counted whole.
fn title_reserve(row: &Row) -> f32 {
    let tab = if row.thread_id.is_some() { 12.0 } else { 0.0 };
    let children = if row.children > 0 { 32.0 } else { 0.0 };
    let remote = if row.remote.is_some() { 80.0 } else { 0.0 };
    tab + children + remote
}

/// Where a line's text goes: after its indent and its avatar, which this draws.
fn line_start(
    ui: &Ui,
    rect: Rect,
    depth: usize,
    mark: Option<(&'static str, Color32)>,
    status: &str,
) -> f32 {
    let left = rect.left() + indent(depth);
    let center = Pos2::new(left + AVATAR / 2.0, rect.center().y);
    if depth > 0 {
        // The elbow from the one that launched it.
        let line = Stroke::new(1.0, theme::alpha(theme::border(), 0.7));
        let x = (center.x - INDENT).round() + 0.5;
        let painter = ui.painter();
        painter.vline(x, rect.top()..=center.y, line);
        painter.hline(x..=center.x - AVATAR / 2.0, center.y, line);
    }
    avatar(ui, center, mark, Some(status));
    left + AVATAR + 10.0
}

fn indent(depth: usize) -> f32 {
    8.0 + depth.min(3) as f32 * INDENT
}

fn line_response(ui: &Ui, rect: Rect, key: &str, opens: bool, name: &str) -> Response {
    // The keyboard reaches the card of one that opens nothing too.
    let sense = if opens {
        Sense::click()
    } else {
        Sense::focusable_noninteractive()
    };
    let response = ui.interact(rect, ui.id().with(("subagent", key)), sense);
    response.widget_info(|| {
        let kind = if opens {
            egui::WidgetType::Button
        } else {
            egui::WidgetType::Label
        };
        egui::WidgetInfo::labeled(kind, true, name)
    });
    if response.has_focus() || opens && ui.rect_contains_pointer(rect) {
        let corners = widgets::radius(theme::CONTROL_RADIUS as f32);
        ui.painter()
            .rect_filled(rect, corners, theme::alpha(theme::accent(), 0.5));
    }
    if opens {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Text that ends at `right`; gives where it starts.
fn text_before(ui: &Ui, right: f32, center: f32, text: &str, font: FontId, color: Color32) -> f32 {
    let width = widgets::text_width(ui, text, font.clone()).ceil();
    let at = Rect::from_min_max(
        Pos2::new(right - width, center - 10.0),
        Pos2::new(right + 1.0, center + 10.0),
    );
    widgets::text_in(ui, at, text, font, color);
    at.left()
}

fn phase_row(
    ui: &Ui,
    rect: Rect,
    phase: &Phase,
    depth: usize,
    fold: &str,
    open: bool,
    now: i64,
) -> Option<Pick> {
    let (settled, total) = (phase.settled(), phase.members.len());
    let name = format!("{}, {settled} of {total}", phase.title);
    let response = ui.interact(rect, ui.id().with(("phase", fold)), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, open, &name)
    });
    let hovered = response.hovered();
    if hovered || response.has_focus() {
        let corners = widgets::radius(theme::CONTROL_RADIUS as f32);
        ui.painter()
            .rect_filled(rect, corners, theme::alpha(theme::accent(), 0.5));
    }
    let color = if hovered {
        theme::foreground()
    } else {
        theme::muted_foreground()
    };
    let small = font(10.0, Weight::Medium);
    let mut right = rect.right() - 8.0;
    if let Some(elapsed) = phase.elapsed(now) {
        right = text_before(ui, right, rect.center().y, &elapsed, small.clone(), color) - 6.0;
    }
    let count = format!("{settled}/{total}");
    right = text_before(ui, right, rect.center().y, &count, small.clone(), color) - 6.0;
    let mut pen = Pen {
        x: rect.left() + indent(depth),
        right,
        center: rect.center().y,
    };
    let chevron = if open {
        "chevron-down"
    } else {
        "chevron-right"
    };
    pen.icon(ui, chevron, 12.0, color, 6.0);
    pen.text(ui, &phase.title, small, color, 0.0);
    response
        .clicked()
        .then(|| Pick::Fold(fold.to_owned(), !open))
}
