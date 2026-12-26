//! Sidebar (`Sidebar.tsx`): wordmark, search, thread cards grouped into the
//! pinned/active list and the settled shelf, footer shortcuts.
//!
//! Collapsing follows `ui/sidebar.tsx` and `AppSidebarLayout.tsx`: the toggle
//! (or `sidebar.toggle`) hides the docked sidebar and a floating trigger takes
//! its place; below `md` (768px) the sidebar opens as a sheet over a dimmed
//! workspace and closes once a destination is picked. The sheet keeps the
//! docked width rather than upstream's near full width, since this sidebar's
//! layout is fixed to 16rem.
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use pluto_core::order_keys;
use pluto_core::thread_groups::Section;

use crate::app::App;
use crate::model::Thread;
use crate::theme::{self, Weight, font};
use crate::timeline::parse_time;
use crate::ui::settings_parts::show_focus;
use crate::ui::shown_items::RowItems;
use crate::ui::sidebar_drag::Dragged;
use crate::ui::sidebar_keys::{Kind, Lines, let_go, line_id};
use crate::ui::sidebar_layout::{CARD_SLOT, LIST_GAP, Row, is_shelf};
use crate::ui::{project_icon, project_scope, widgets};

const CARD_HEIGHT: f32 = 78.0; // h-[4.875rem]
// Pluto: header (52), Code | Chat (36 + 12), New (34) and, in chat mode, its
// search (34); then the project scope row (28 + 8).
pub(crate) const NEW_TOP: f32 = 100.0;
const SCOPE_TOP: f32 = 138.0;
const LIST_TOP: f32 = 174.0;
/// The range the sidebar can be dragged to.
const SIDEBAR_MIN_WIDTH: f32 = 220.0;
const SIDEBAR_MAX_WIDTH: f32 = 420.0;
const FOOTER_HEIGHT: f32 = 48.0;
const TEAL_300: Color32 = Color32::from_rgb(0x46, 0xec, 0xd5);

/// The status pulse (`animate-status-pulse`): 2s, full then half opacity,
/// each change in six steps.
fn pulse_alpha(time: f64) -> f32 {
    let t = (time % 2.0) / 2.0;
    let step = |from: f64| ((t - from) / 0.1 * 6.0).floor() / 6.0;
    (match t {
        t if t < 0.4 => 1.0,
        t if t < 0.5 => 1.0 - 0.5 * step(0.4),
        t if t < 0.9 => 0.5,
        _ => 0.5 + 0.5 * step(0.9),
    }) as f32
}

fn timestamp_ms(iso: Option<&str>) -> i64 {
    iso.and_then(parse_time)
        .map(|d| d.timestamp_millis())
        .unwrap_or(0)
}

/// Pluto: when `thread` last worked, the latest of its creation, its
/// return from the settled shelf, the user's last message, the last reply
/// and the end of its last run. The card shows it.
pub(crate) fn activity_at(thread: &Thread) -> &str {
    [
        thread.unsettled_at.as_deref(),
        thread.latest_user_message_at.as_deref(),
        thread
            .latest_visible_message
            .as_ref()
            .map(|message| message.updated_at.as_str()),
        thread
            .latest_run
            .as_ref()
            .and_then(|run| run.completed_at.as_deref()),
    ]
    .into_iter()
    .flatten()
    .fold(thread.created_at.as_str(), |latest, at| {
        if timestamp_ms(Some(at)) > timestamp_ms(Some(latest)) {
            at
        } else {
            latest
        }
    })
}

/// Pluto, after Claude Code rather than `sortActiveThreadsByOrderKey`: the
/// threads working now first, then the latest to have worked. Keys are
/// computed once per thread: parsing timestamps in every comparison added
/// up every frame.
pub fn sort_active(threads: &mut [&Thread]) {
    threads.sort_by_cached_key(|&t| {
        (
            t.active_run_id.is_none(),
            std::cmp::Reverse(timestamp_ms(Some(activity_at(t)))),
            t.id.as_str(),
        )
    });
}

/// `topOfPinnedRunOrderKey`: a key before every keyed pinned thread, so a
/// new pin lands at the top; `None` when the keys are corrupt.
pub(crate) fn top_pin_key(threads: &[std::sync::Arc<Thread>]) -> Option<String> {
    let first = threads
        .iter()
        .filter(|t| t.pinned_at.is_some())
        .filter_map(|t| t.pin_order_key.as_deref())
        .min();
    order_keys::between(None, first)
}

impl App {
    /// The pen of a thread with an unsent draft (`text-warning-foreground`).
    pub(crate) fn draft_pen(&self, ui: &Ui, at: Pos2, thread_id: &str) {
        let rect = Rect::from_min_size(at, Vec2::splat(12.0));
        theme::paint_icon(ui, "square-pen", rect, 12.0, theme::warning_foreground());
        ui.interact(rect, ui.id().with(("draft-pen", thread_id)), Sense::hover())
            .on_hover_text("Unsent draft");
    }

    /// A pinned thread's pin; it unpins on a click where pinning is offered,
    /// showing pin-off on hover.
    pub(crate) fn pin_glyph(&mut self, ui: &Ui, at: Pos2, thread: &Thread) {
        let rect = Rect::from_min_size(at, Vec2::splat(12.0));
        let muted = theme::alpha(theme::muted_foreground(), 0.65);
        if !self.capability("threadPinning") {
            theme::paint_icon(ui, "pin", rect, 12.0, muted);
            ui.interact(rect, ui.id().with(("pin", &thread.id)), Sense::hover())
                .on_hover_text("Pinned");
            return;
        }
        let response = ui
            .interact(
                rect.expand(2.0),
                ui.id().with(("pin", &thread.id)),
                Sense::click(),
            )
            .on_hover_text("Unpin thread");
        self.thread_button(ui, &response, rect.expand(2.0), "Unpin thread", thread);
        let (icon, color) = if response.hovered() {
            ("pin-off", theme::foreground())
        } else {
            ("pin", muted)
        };
        theme::paint_icon(ui, icon, rect, 12.0, color);
        if self.pressed(ui, &response) {
            self.unpin(thread);
        }
    }
}

/// `formatWorkingDurationLabel`: "42s", "5m", "1h 5m".
fn working_duration(seconds: i64) -> String {
    let seconds = seconds.max(0);
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        _ => format!("{}h {}m", seconds / 3600, seconds % 3600 / 60),
    }
}

/// `resolveSettledThreadTimestamp`: when it was settled, else its latest
/// activity (user message, run requested, started or completed), else its
/// update.
fn settled_timestamp(thread: &Thread) -> Option<&str> {
    fn parsed(at: &Option<String>) -> Option<(chrono::DateTime<chrono::Utc>, &str)> {
        at.as_deref()
            .and_then(|s| crate::timeline::parse_time(s).map(|t| (t, s)))
    }
    if let Some((_, at)) = parsed(&thread.settled_at) {
        return Some(at);
    }
    let run = thread.latest_run.as_ref();
    [
        parsed(&thread.latest_user_message_at),
        run.and_then(|r| parsed(&r.requested_at)),
        run.and_then(|r| parsed(&r.started_at)),
        run.and_then(|r| parsed(&r.completed_at)),
    ]
    .into_iter()
    .flatten()
    .max_by_key(|(time, _)| *time)
    .map(|(_, at)| at)
    .or_else(|| crate::timeline::parse_time(&thread.updated_at).map(|_| thread.updated_at.as_str()))
}

pub struct Sections<'a> {
    pub pinned: Vec<&'a Thread>,
    pub active: Vec<&'a Thread>,
    pub snoozed: Vec<&'a Thread>,
    pub settled: Vec<&'a Thread>,
}

pub fn sections<'a>(
    threads: impl IntoIterator<Item = &'a Thread>,
    now: chrono::DateTime<chrono::Utc>,
) -> Sections<'a> {
    let mut sections = Sections {
        pinned: Vec::new(),
        active: Vec::new(),
        snoozed: Vec::new(),
        settled: Vec::new(),
    };
    // `filterSidebarV2VisibleThreads`: subagents and side chats have no row;
    // their requests show on the threads above them.
    for thread in threads
        .into_iter()
        .filter(|t| t.archived_at.is_none() && t.is_listed())
    {
        // Snooze outranks settlement and pinning until the thread wakes.
        if crate::snooze::effective_snoozed(thread, now) {
            sections.snoozed.push(thread);
        } else if thread.settled_override.as_deref() == Some("settled") {
            sections.settled.push(thread);
        } else if thread.pinned_at.is_some() {
            sections.pinned.push(thread);
        } else {
            sections.active.push(thread);
        }
    }
    // Pinned goes by its keys (`pluto_core::thread_groups::order::arrange`), and Settled, most of
    // a long list, is put in order only while it shows (`sort_settled`).
    sort_active(&mut sections.active);
    // Soonest wake first.
    sections
        .snoozed
        .sort_by_cached_key(|t| timestamp_ms(t.snoozed_until.as_deref()));
    sections
}

/// The last settled first.
pub(crate) fn sort_settled(threads: &mut [&Thread]) {
    threads.sort_by_cached_key(|&t| {
        (
            std::cmp::Reverse(timestamp_ms(settled_timestamp(t))),
            t.id.as_str(),
        )
    });
}

pub(crate) use pluto_core::notifications::Status;
use pluto_core::notifications::{left_something_to_read, row_status};

/// `App::open_menu` while a row's snooze menu is open, before its thread's id.
const CARD_SNOOZE: &str = "card-snooze:";

/// What a row shows of its thread this frame.
pub(crate) struct RowState {
    pub active: bool,
    pub status: Status,
    pub recede: bool,
    pub unread: bool,
    pub woke: Option<String>,
    pub hovered: bool,
    /// It shows its actions: the pointer or the keyboard is on it.
    pub acting: bool,
}

impl RowState {
    /// The status it shows ([`status_look`]).
    pub(crate) fn look(&self, thread: &Thread) -> Option<(&'static str, &'static str, Color32)> {
        status_look(thread, self.status, self.woke.is_some(), self.unread)
    }

    pub(crate) fn title_color(&self, thread: &Thread) -> Color32 {
        let foreground = theme::sidebar_foreground();
        let color = if self.recede {
            theme::secondary_label()
        } else if self.unread || self.woke.is_some() || self.status == Status::Input {
            foreground
        } else if matches!(self.status, Status::Failed | Status::Limited) {
            theme::alpha(foreground, 0.95)
        } else {
            theme::alpha(foreground, 0.9)
        };
        // A title the server rewrites dims meanwhile.
        match thread.title_regeneration {
            Some(_) => theme::alpha(color, 0.55),
            None => color,
        }
    }
}

/// `resolveThreadStatusPresentation`: a status's name, icon and color; none for a thread at rest.
pub(crate) fn status_look(
    thread: &Thread,
    status: Status,
    woke: bool,
    unread: bool,
) -> Option<(&'static str, &'static str, Color32)> {
    match status {
        Status::Approval => Some((
            "Approval",
            "shield-question-mark",
            theme::warning_foreground(),
        )),
        Status::Input => Some(("Input", "message-circle-question-mark", theme::INDIGO_300)),
        // A native /goal keeps the agent going across turns.
        Status::Working
            if thread
                .goal
                .as_ref()
                .is_some_and(|g| g["status"] == "active") =>
        {
            Some(("Goal", "circle-dashed", theme::BLUE_500))
        }
        Status::Working => Some(("Working", "circle-dashed", theme::BLUE_500)),
        Status::Waiting => Some(("Waiting", "circle-dot-dashed", theme::muted_foreground())),
        Status::Limited => Some(("Limited", "circle-alert", theme::warning())),
        Status::Failed => Some(("Failed", "circle-alert", theme::error())),
        Status::Ready if woke => Some(("Woke", "alarm-clock", theme::warning())),
        Status::Ready if unread => Some(("Done", "circle-check", theme::EMERALD_500)),
        Status::Ready => None,
    }
}

impl App {
    /// The sidebar surface, its right border and the toggle + wordmark header,
    /// shared by the app and settings sidebars.
    pub(crate) fn sidebar_chrome(&mut self, ui: &mut Ui, rect: Rect) {
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 0.0, theme::sidebar());
        // Right border: 1px of white 7.8% over the app background.
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(rect.right() - 1.0, rect.top()),
                Vec2::new(1.0, rect.height()),
            ),
            0.0,
            theme::sidebar_border(),
        );
        let left = rect.left();

        // Header: logo and wordmark, the sidebar toggle at the right.
        let toggle = widgets::icon_button(
            ui,
            Rect::from_min_size(Pos2::new(rect.right() - 39.0, 12.0), Vec2::splat(28.0)),
            "toggle-sidebar",
            "panel-left-close",
            16.0,
            theme::muted_foreground(),
            "Toggle Sidebar",
        );
        show_focus(ui, &toggle, toggle.rect, theme::CONTROL_RADIUS);
        // The settings sidebar does not collapse.
        if toggle.clicked() && self.settings_page.is_none() {
            self.toggle_sidebar();
        }
        // Pluto's logo, centered on the toggle's row, then the wordmark.
        crate::ui::logo::paint(
            ui,
            Rect::from_center_size(Pos2::new(left + 26.0, 26.0), Vec2::new(24.0, 20.0)),
        );
        // Pluto's wordmark (in place of T3's mark and "Code"), its baseline
        // where T3's wordmark sat.
        let wordmark = widgets::galley(
            ui,
            "Pluto",
            font(14.0, Weight::SemiBold),
            theme::sidebar_foreground(),
            20.0,
            f32::INFINITY,
        );
        // Glyph positions are baselines relative to their row.
        let baseline = wordmark.rows[0].pos.y
            + wordmark.rows[0]
                .row
                .glyphs
                .first()
                .map_or(15.0, |g| g.pos.y);
        painter.galley(
            Pos2::new(left + 46.0, 30.9 - baseline),
            wordmark,
            theme::sidebar_foreground(),
        );
    }

    /// The footer's Back row of the settings and usage sidebars; returns
    /// whether it was clicked.
    pub(crate) fn sidebar_back(&mut self, ui: &mut Ui, rect: Rect, id: &str) -> bool {
        let left = rect.left();
        let back = Rect::from_min_size(
            Pos2::new(left + 8.0, rect.bottom() - 36.0),
            Vec2::new(rect.width() - 17.0, 32.0),
        );
        let response = ui.interact(back, ui.id().with(id), Sense::click());
        widgets::name_button(&response, "Back");
        show_focus(ui, &response, back, 8);
        if response.hovered() {
            ui.painter().rect_filled(
                back,
                CornerRadius::same(8),
                theme::alpha(theme::sidebar_foreground(), 0.08),
            );
        }
        // Back rests like an inactive item and lights up on hover.
        let (back_icon, back_text) = if response.hovered() {
            (theme::sidebar_foreground(), theme::sidebar_foreground())
        } else {
            (
                theme::sidebar_icon(),
                theme::alpha(theme::sidebar_muted(), 0.8),
            )
        };
        theme::paint_icon(
            ui,
            "arrow-left",
            Rect::from_min_size(
                Pos2::new(back.left() + 10.0, back.center().y - 8.0),
                Vec2::splat(16.0),
            ),
            16.0,
            back_icon,
        );
        widgets::text_in(
            ui,
            Rect::from_min_max(Pos2::new(back.left() + 34.0, back.top()), back.max),
            "Back",
            font(14.0, Weight::Medium),
            back_text,
        );
        response.clicked()
    }

    /// Pluto: the sidebar's width, dragged by its right edge and kept with
    /// the client settings.
    pub fn sidebar_width(&self) -> f32 {
        self.client_settings["plutoSidebarWidth"]
            .as_f64()
            .map_or(theme::SIDEBAR_WIDTH, |w| {
                (w as f32).clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH)
            })
    }

    /// The docked sidebar's right edge: dragging it resizes the sidebar,
    /// a double click brings back the default width.
    pub(crate) fn sidebar_resize_handle(&mut self, ui: &mut Ui, sidebar: Rect) {
        // Mostly outside the sidebar, clear of its list's scroll bar.
        let handle = Rect::from_min_max(
            Pos2::new(sidebar.right() - 2.0, sidebar.top()),
            Pos2::new(sidebar.right() + 4.0, sidebar.bottom()),
        );
        let response = ui.interact(
            handle,
            ui.id().with("sidebar-resize"),
            Sense::click_and_drag(),
        );
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            ui.painter().rect_filled(
                Rect::from_min_max(
                    Pos2::new(sidebar.right() - 1.0, sidebar.top()),
                    Pos2::new(sidebar.right() + 1.0, sidebar.bottom()),
                ),
                0.0,
                theme::alpha(theme::primary(), 0.5),
            );
        }
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let width = (pointer.x - sidebar.left())
                .clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH)
                .round();
            self.client_settings["plutoSidebarWidth"] = serde_json::json!(width);
        }
        if response.drag_stopped() {
            self.save_client_settings();
        }
        if response.double_clicked() {
            if let Some(settings) = self.client_settings.as_object_mut() {
                settings.remove("plutoSidebarWidth");
            }
            self.save_client_settings();
        }
    }

    /// Whether the sidebar takes its column in the layout.
    pub(crate) fn sidebar_docked(&self) -> bool {
        !self.mobile && self.sidebar_open
    }

    /// `toggleSidebar`: the sheet below `md`, the docked sidebar above.
    pub(crate) fn toggle_sidebar(&mut self) {
        if self.mobile {
            self.sidebar_sheet_open = !self.sidebar_sheet_open;
        } else {
            self.sidebar_open = !self.sidebar_open;
        }
    }

    /// The hidden sidebar: the floating trigger, or the open sheet over a
    /// dimmed window (`bg-background/60`).
    pub(crate) fn sidebar_sheet(&mut self, ui: &mut Ui, window: Rect, rect: Rect) {
        if !self.sidebar_sheet_open {
            let trigger = widgets::icon_button(
                ui,
                Rect::from_min_size(Pos2::new(window.left() + 13.0, 12.0), Vec2::splat(28.0)),
                "open-sidebar",
                "panel-left-open",
                16.0,
                theme::muted_foreground(),
                "Toggle main sidebar",
            );
            if trigger.clicked() {
                self.toggle_sidebar();
            }
            return;
        }
        let backdrop = ui.interact(window, ui.id().with("sidebar-backdrop"), Sense::click());
        ui.painter()
            .rect_filled(window, 0.0, theme::alpha(theme::background(), 0.6));
        let destination = |app: &App| {
            (
                app.selected.clone(),
                app.draft_project().map(|p| p.id),
                app.page,
                app.settings_page.is_some(),
            )
        };
        let before = destination(self);
        // The sheet sits over the backdrop, so it takes the pointer first.
        ui.interact(rect, ui.id().with("sidebar-sheet"), Sense::click());
        // Asked first: a menu that this Escape closes in the sheet is gone once it is drawn.
        let covered = self.list_is_covered(ui);
        self.sidebar(ui, rect);
        let escape = !covered && ui.input(|i| i.key_pressed(egui::Key::Escape));
        if backdrop.clicked() || escape || destination(self) != before {
            self.sidebar_sheet_open = false;
        }
    }

    pub(crate) fn sidebar(&mut self, ui: &mut Ui, rect: Rect) {
        self.sidebar_chrome(ui, rect);
        // Pluto: Code | Chat (`crate::ui::chat_mode`).
        self.mode_switch(ui, rect);
        if self.chat_mode() {
            self.chat_sidebar(ui, rect);
        } else {
            self.inbox_sidebar(ui, rect);
            self.sidebar_selection_menu(ui);
            self.draft_row_menu(ui);
        }
        self.sidebar_footer(ui, rect);
    }

    /// Opens the stream behind the cards' running-terminal badge, once
    /// connected (`useThreadRunningTerminalIds`).
    pub(crate) fn watch_terminal_metadata(&mut self) {
        if !self.terminal_metadata_open && self.connected() {
            self.terminal_metadata_open = true;
            self.send(crate::protocol::Action::Stream {
                key: "sidebar-terminal-metadata".into(),
                method: "subscribeTerminalMetadata",
                payload: serde_json::json!({}),
            });
        }
    }

    /// `terminalMetadata` stream events: the snapshot, then upserts and removals.
    pub(crate) fn terminal_metadata_event(&mut self, event: &serde_json::Value) {
        let key = |t: &serde_json::Value| {
            (
                t["threadId"].as_str().unwrap_or_default().to_owned(),
                t["terminalId"].as_str().unwrap_or_default().to_owned(),
            )
        };
        match event["type"].as_str() {
            Some("snapshot") => {
                self.terminal_metadata = event["terminals"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|t| (key(t), t.clone()))
                    .collect();
            }
            Some("upsert") => {
                let terminal = &event["terminal"];
                self.terminal_metadata
                    .insert(key(terminal), terminal.clone());
            }
            Some("remove") => {
                self.terminal_metadata.remove(&key(event));
            }
            _ => {}
        }
    }

    /// The default sidebar's New row, scope and thread inbox.
    fn inbox_sidebar(&mut self, ui: &mut Ui, rect: Rect) {
        let painter = ui.painter().clone();
        let left = rect.left();
        self.watch_terminal_metadata();

        if Self::sidebar_new_row(ui, rect, "New thread") {
            self.start_draft(None);
        }

        // Project scope: the scoped project (or "All projects") and its menu,
        // with Add project at the right.
        let scoped = self.scoped_project().cloned();
        let label = scoped
            .as_ref()
            .map_or("All projects", |p| p.title.as_str())
            .to_owned();
        let label_font = font(12.5, Weight::Medium);
        let room = rect.width() - 1.0 - 20.0 - 36.0;
        let label_width = widgets::text_width(ui, &label, label_font.clone()).min(room - 50.0);
        let scope_button = Rect::from_min_size(
            Pos2::new(left + 10.0, SCOPE_TOP),
            Vec2::new((label_width + 50.0).min(room), 28.0),
        );
        let scope_open = self.open_menu.as_deref() == Some(project_scope::MENU_ID);
        let scope_response = ui
            .interact(scope_button, ui.id().with("sidebar-scope"), Sense::click())
            .on_hover_text("Filter threads by project");
        widgets::name_button(&scope_response, &label);
        let lit = scope_open || scope_response.hovered();
        if lit {
            painter.rect_filled(
                scope_button,
                widgets::radius(theme::CONTROL_RADIUS as f32),
                theme::accent(),
            );
        }
        show_focus(ui, &scope_response, scope_button, theme::CONTROL_RADIUS);
        let icon_rect = Rect::from_min_size(
            Pos2::new(scope_button.left() + 8.0, SCOPE_TOP + 6.0),
            Vec2::splat(16.0),
        );
        match &scoped {
            Some(project) => project_icon::paint(ui, icon_rect, project),
            None => theme::paint_icon(ui, "folder", icon_rect, 16.0, theme::sidebar_icon()),
        }
        let text_color = if lit {
            theme::sidebar_foreground()
        } else {
            theme::sidebar_muted()
        };
        let text_left = scope_button.left() + 30.0;
        widgets::text_in(
            ui,
            Rect::from_min_max(
                Pos2::new(text_left, SCOPE_TOP),
                Pos2::new(text_left + label_width + 1.0, SCOPE_TOP + 28.0),
            ),
            &label,
            label_font,
            text_color,
        );
        theme::paint_icon(
            ui,
            "chevron-down",
            Rect::from_min_size(
                Pos2::new(text_left + label_width + 6.0, SCOPE_TOP + 8.0),
                Vec2::splat(12.0),
            ),
            12.0,
            text_color,
        );
        if scope_response.clicked() {
            self.toggle_project_scope_menu();
        }
        let add = widgets::icon_button(
            ui,
            Rect::from_min_size(Pos2::new(rect.right() - 39.0, SCOPE_TOP), Vec2::splat(28.0)),
            "sidebar-add-project",
            "folder-plus",
            16.0,
            theme::sidebar_icon(),
            "Add project",
        );
        show_focus(ui, &add, add.rect, theme::CONTROL_RADIUS);
        if add.clicked() {
            self.toggle_palette(crate::ui::palette::View::AddProject);
        }
        self.project_scope_menu(
            ui,
            Rect::from_min_size(scope_button.min, Vec2::new(246.0, 28.0)),
        );

        // Thread list.
        // The undo notice heads the footer.
        let notice = self.undo_notice(
            ui,
            left + 10.0,
            rect.right() - 10.0,
            rect.bottom() - FOOTER_HEIGHT,
        );
        let list_rect = Rect::from_min_max(
            Pos2::new(left, LIST_TOP),
            Pos2::new(rect.right() - 1.0, rect.bottom() - FOOTER_HEIGHT - notice),
        );
        self.thread_list(ui, list_rect);
        self.sidebar_drag_frame(ui, list_rect);
        self.sweep_frame(ui, list_rect);
    }

    /// Pluto: the New row under Code | Chat, shared by both modes; returns
    /// whether it was clicked.
    pub(crate) fn sidebar_new_row(ui: &mut Ui, rect: Rect, new_label: &str) -> bool {
        let left = rect.left();
        let width = rect.width() - 1.0 - 16.0;
        let new_row = Rect::from_min_size(Pos2::new(left + 8.0, NEW_TOP), Vec2::new(width, 34.0));
        let response = ui.interact(new_row, ui.id().with("sidebar-new"), Sense::click());
        widgets::name_button(&response, new_label);
        if response.hovered() {
            ui.painter()
                .rect_filled(new_row, widgets::radius(8.0), theme::accent());
        }
        show_focus(ui, &response, new_row, 8);
        theme::paint_icon(
            ui,
            "square-pen",
            Rect::from_min_size(Pos2::new(left + 18.0, NEW_TOP + 9.0), Vec2::splat(16.0)),
            16.0,
            theme::sidebar_icon(),
        );
        widgets::text_in(
            ui,
            Rect::from_min_max(Pos2::new(left + 44.0, NEW_TOP), new_row.max),
            new_label,
            font(14.0, Weight::Medium),
            theme::sidebar_foreground(),
        );
        response.clicked()
    }

    /// Footer shortcuts; the usage page swaps them for Back.
    fn sidebar_footer(&mut self, ui: &mut Ui, rect: Rect) {
        let left = rect.left();
        if self.page.is_some() {
            if self.sidebar_back(ui, rect, "page-back") {
                self.page = None;
            }
            return;
        }
        let mut footer = vec![
            ("settings", "Settings"),
            ("git-pull-request-arrow", "Pull requests"),
            ("circle-dot", "Issues"),
            ("chart-no-axes-column", "Usage"),
            // Pluto: a design session (`crate::ui::design_home`).
            ("palette", "New design"),
        ];
        if self.has_workflows() {
            footer.push(("workflow", "Workflows"));
        }
        for (i, (icon, label)) in footer.iter().enumerate() {
            let button = Rect::from_min_size(
                Pos2::new(left + 10.0 + 36.0 * i as f32, rect.bottom() - 34.0),
                Vec2::splat(28.0),
            );
            let response = widgets::icon_button(
                ui,
                button,
                ("sidebar-footer", i),
                icon,
                16.0,
                theme::sidebar_icon(),
                label,
            );
            show_focus(ui, &response, button, theme::CONTROL_RADIUS);
            if response.clicked() {
                if *icon == "settings" {
                    self.open_settings();
                } else if *icon == "chart-no-axes-column" {
                    self.open_usage();
                } else if *icon == "git-pull-request-arrow" {
                    self.open_pull_requests();
                } else if *icon == "circle-dot" {
                    self.open_issues();
                } else if *icon == "palette" {
                    self.open_design_home();
                } else if *icon == "workflow" {
                    self.open_workflows();
                } else {
                    self.notify(
                        crate::ui::toasts::Kind::Info,
                        format!("{label} is not implemented yet"),
                    );
                }
            }
        }
    }

    fn thread_list(&mut self, ui: &mut Ui, rect: Rect) {
        let scope = self.scoped_project().map(|p| p.id.clone());
        let layout = self.sidebar_layout();
        let [pinned, active, snoozed, settled] = &layout.blocks;
        // Shelf headers and rows, 1px apart (`gap-px`).
        let snoozed_block = if snoozed.threads > 0 {
            32.0 + LIST_GAP + snoozed.height
        } else {
            0.0
        };
        let tail_height = snoozed_block + 32.0 + settled.height;
        // Unsent drafts lead the list.
        let draft_rows = self.draft_rows(scope.as_deref());
        let drafts_height = Self::draft_block_height(&draft_rows);
        // While a thread is dragged and Pinned is empty, it opens over a group that heads Active,
        // whose heading the drop would otherwise miss.
        let opens_pinned = pinned.entries.is_empty()
            && matches!(active.entries.first(), Some(first) if first.thread().is_none())
            && matches!(&self.sidebar_drag, Some(drag) if matches!(drag.dragged, Dragged::Thread(_)));
        let pinned_height = if opens_pinned {
            CARD_SLOT * 0.5
        } else {
            pinned.height
        };
        let content_height = drafts_height + pinned_height + active.height + tail_height + 4.0;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        egui::ScrollArea::vertical()
            .id_salt("sidebar-threads")
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                // dnd-kit's auto-scroll while a row is dragged within the
                // list: 20% of the viewport at either edge, faster deeper
                // in (10px every 5ms at the edge).
                if self.sidebar_drag.is_some()
                    && let Some(pointer) = ui.ctx().pointer_latest_pos()
                    && (rect.left()..=rect.right()).contains(&pointer.x)
                {
                    let threshold = rect.height() * 0.2;
                    let depth = if pointer.y < rect.top() + threshold {
                        (rect.top() + threshold - pointer.y).min(threshold)
                    } else if pointer.y > rect.bottom() - threshold {
                        -(pointer.y - (rect.bottom() - threshold)).min(threshold)
                    } else {
                        0.0
                    };
                    if depth != 0.0 && threshold > 0.0 {
                        let dt = ui.input(|i| i.stable_dt).min(0.1);
                        ui.scroll_with_delta(Vec2::new(0.0, 2000.0 * depth / threshold * dt));
                        ui.ctx().request_repaint();
                    }
                }
                let height = content_height.max(rect.height());
                let (area, _) =
                    ui.allocate_exact_size(Vec2::new(rect.width(), height), Sense::hover());
                let mut y = area.top();
                if draft_rows.is_empty() && layout.blocks.iter().all(|block| block.threads == 0) {
                    self.empty_list(ui, area, layout.tag_hidden);
                    return;
                }
                let lines = Lines {
                    drafts: &draft_rows,
                    layout: &layout,
                };
                self.find_hand(ui, &lines);
                y = self.draft_block(ui, area, y, &draft_rows);
                // The sections a dragged row can land on.
                let pinned_top = y;
                let active_top = if pinned.entries.is_empty() {
                    pinned_top + CARD_SLOT * 0.5
                } else {
                    pinned_top + pinned.height
                };
                self.sidebar_zones.clear();
                self.sidebar_rows.clear();
                self.sidebar_zones.push((
                    Section::Pinned,
                    Rect::from_min_max(
                        Pos2::new(area.left() + 4.0, pinned_top),
                        Pos2::new(area.right() - 4.0, active_top),
                    ),
                ));
                self.section_rows(ui, area, y, &lines, Section::Pinned);
                y += pinned_height;
                self.section_rows(ui, area, y, &lines, Section::Active);
                y += active.height;
                self.sidebar_zones.push((
                    Section::Active,
                    Rect::from_min_max(
                        Pos2::new(area.left() + 4.0, active_top),
                        Pos2::new(
                            area.right() - 4.0,
                            (y.max(active_top + CARD_SLOT)).min(area.bottom() - tail_height),
                        ),
                    ),
                ));
                // The shelves sink to the bottom (`mt-auto`).
                let mut header_top = y.max(area.bottom() - tail_height);
                if snoozed.threads > 0 {
                    let label = if self.snoozed_expanded {
                        "Snoozed".to_owned()
                    } else {
                        format!("Snoozed ({})", snoozed.threads)
                    };
                    let header = Rect::from_min_size(
                        Pos2::new(area.left() + 10.0, header_top),
                        Vec2::new(area.width() - 20.0, 32.0),
                    );
                    if self.section_header(
                        ui,
                        header,
                        &label,
                        self.snoozed_expanded,
                        Section::Snoozed,
                    ) {
                        self.snoozed_expanded = !self.snoozed_expanded;
                    }
                    header_top = header.bottom() + LIST_GAP;
                    self.section_rows(ui, area, header_top, &lines, Section::Snoozed);
                    header_top += snoozed.height;
                }
                let label = if self.settled_expanded {
                    "Settled".to_owned()
                } else {
                    format!("Settled ({})", settled.threads)
                };
                let header = Rect::from_min_size(
                    Pos2::new(area.left() + 10.0, header_top),
                    Vec2::new(area.width() - 20.0, 32.0),
                );
                self.sidebar_zones.push((
                    Section::Settled,
                    Rect::from_min_max(
                        Pos2::new(area.left() + 4.0, header.top()),
                        Pos2::new(area.right() - 4.0, area.bottom()),
                    ),
                ));
                if self.section_header(ui, header, &label, self.settled_expanded, Section::Settled)
                {
                    self.settled_expanded = !self.settled_expanded;
                }
                let rows = header.bottom() + LIST_GAP;
                self.section_rows(ui, area, rows, &lines, Section::Settled);
                self.move_hand(ui, &lines);
            });
    }

    /// The rows of `section` that show, its first one at `top`.
    fn section_rows(&mut self, ui: &mut Ui, area: Rect, top: f32, lines: &Lines, section: Section) {
        let layout = lines.layout;
        let block = layout.block(section);
        self.organize.tops[section as usize] = top;
        let slot = |entry: &crate::ui::sidebar_layout::Entry| {
            Rect::from_min_size(
                Pos2::new(area.left() + 8.0, top + entry.top),
                Vec2::new(area.width() - 16.0, entry.height),
            )
        };
        // A sweep reaches rows out of sight.
        if matches!(&self.sidebar_sweep, Some(sweep) if sweep.zone == section) {
            let threads = block.entries.iter().filter_map(|entry| {
                let thread = entry.thread()?;
                Some((thread.id.clone(), section, slot(entry)))
            });
            self.sidebar_rows.extend(threads);
        }
        let sight = ui.clip_rect();
        let shown = block.between(sight.top() - top, sight.bottom() - top);
        let held =
            self.line_out_of_sight(ui, lines, section, &shown, |at| slot(&block.entries[at]));
        for at in shown.chain(held) {
            let entry = &block.entries[at];
            let slot = slot(entry);
            match &entry.row {
                Row::Heading(heading) => self.group_heading(ui, slot, &layout.headings[*heading]),
                Row::Member {
                    thread,
                    heading,
                    last,
                } => {
                    let heading = &layout.headings[*heading];
                    self.group_member(ui, slot, thread, heading, *last, layout.items());
                }
                Row::Thread(thread) if is_shelf(section) => {
                    self.slim_row(ui, slot, thread, section, true);
                }
                Row::Thread(thread) => {
                    let card = Rect::from_min_size(
                        slot.min + Vec2::new(0.0, 2.0),
                        Vec2::new(slot.width(), slot.height() - CARD_SLOT + CARD_HEIGHT),
                    );
                    self.thread_card(ui, card, thread, section, layout.items());
                }
            }
        }
    }

    /// What the list says when it holds nothing, the tag filter leaving out `tag_hidden` threads.
    fn empty_list(&mut self, ui: &mut Ui, area: Rect, tag_hidden: usize) {
        let muted = theme::alpha(theme::muted_foreground(), 0.6);
        let center = area.center().x;
        let small = font(12.0, Weight::Regular);
        if self.state.projects.is_empty() {
            let width = widgets::text_width(ui, "No projects yet", small.clone());
            widgets::text(
                ui,
                Pos2::new(center - width / 2.0, area.top() + 24.0),
                "No projects yet",
                small,
                muted,
                16.0,
            );
            let label_font = font(11.0, Weight::Medium);
            let w = widgets::text_width(ui, "Add project", label_font.clone()) + 10.0 + 6.0 + 20.0;
            let button = Rect::from_min_size(
                Pos2::new(center - w / 2.0, area.top() + 48.0),
                Vec2::new(w, 24.0),
            );
            let response = ui.interact(button, ui.id().with("empty-add-project"), Sense::click());
            widgets::name_button(&response, "Add project");
            ui.painter().rect(
                button,
                widgets::radius(6.0),
                if response.hovered() {
                    theme::accent()
                } else {
                    Color32::TRANSPARENT
                },
                Stroke::new(1.0, theme::border()),
                egui::StrokeKind::Inside,
            );
            theme::paint_icon(
                ui,
                "plus",
                Rect::from_min_size(button.min + Vec2::new(8.0, 6.0), Vec2::splat(12.0)),
                12.0,
                theme::sidebar_muted(),
            );
            widgets::text_in(
                ui,
                Rect::from_min_max(button.min + Vec2::new(24.0, 0.0), button.max),
                "Add project",
                label_font,
                theme::sidebar_muted(),
            );
            show_focus(ui, &response, button, 6);
            if response.clicked() {
                self.toggle_palette(crate::ui::palette::View::AddProject);
            }
        } else {
            let label = match self.scoped_project() {
                _ if tag_hidden > 0 => "Every thread is hidden by its tags".to_owned(),
                Some(project) => format!("No threads in {} yet", project.title),
                None => "No threads yet".to_owned(),
            };
            let label = label.as_str();
            let width = widgets::text_width(ui, label, small.clone());
            widgets::text(
                ui,
                Pos2::new(center - width / 2.0, area.top() + 24.0),
                label,
                small,
                muted,
                16.0,
            );
        }
    }

    /// A shelf's header; returns whether it was pressed.
    fn section_header(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        label: &str,
        expanded: bool,
        section: Section,
    ) -> bool {
        let line = (Kind::Shelf(section), "");
        let response = ui.interact(rect, line_id(ui, line, section), Sense::click());
        response.widget_info(|| {
            let kind = egui::WidgetType::CollapsingHeader;
            egui::WidgetInfo::selected(kind, ui.is_enabled(), expanded, label)
        });
        show_focus(ui, &response, rect.shrink(2.0), 6);
        self.hold(ui, &response, line);
        self.follow_line(ui, line, rect);
        // The snoozed shelf wears the info tone.
        let color = if section == Section::Snoozed {
            theme::BLUE_400
        } else {
            theme::sidebar_muted()
        };
        // "Settled (3)": the name, then its count in the icon tone.
        let (name, count) = label
            .rsplit_once(" (")
            .map_or((label, ""), |(name, count)| {
                (name, count.trim_end_matches(')'))
            });
        let heading = font(11.5, Weight::Medium);
        let x = rect.left() + 10.0;
        let width = widgets::text_in(
            ui,
            Rect::from_min_max(Pos2::new(x, rect.top()), rect.max),
            name,
            heading.clone(),
            color,
        );
        if !count.is_empty() {
            widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(x + width + 6.0, rect.top()), rect.max),
                count,
                heading,
                theme::sidebar_icon(),
            );
        }
        let chevron = Rect::from_center_size(
            Pos2::new(rect.right() - 14.0, rect.center().y),
            Vec2::splat(12.0),
        );
        theme::paint_icon(
            ui,
            if expanded {
                "chevron-up"
            } else {
                "chevron-down"
            },
            chevron,
            12.0,
            if response.hovered() {
                theme::sidebar_foreground()
            } else {
                theme::sidebar_icon()
            },
        );
        self.pressed(ui, &response)
    }

    /// Where `thread` stands, for a list that also tells which threads are read.
    pub(crate) fn row_status(&self, thread: &Thread) -> Status {
        row_status(thread, self.last_visited(thread).as_deref())
    }

    /// Whether `thread` can be marked unread: at rest, with something to read.
    pub(crate) fn can_mark_unread(&self, thread: &Thread) -> bool {
        let works = thread.runtime.as_ref().is_some_and(|r| !r.can_archive());
        !works && left_something_to_read(thread)
    }

    /// What a row shows of `thread`, by the row's `response`.
    pub(crate) fn row_state(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        thread: &Thread,
    ) -> RowState {
        self.hold(ui, response, (Kind::Thread, &thread.id));
        let active = self.selected.as_deref() == Some(thread.id.as_str());
        // `group-hover`: the row stays hovered while the pointer is over its
        // own buttons (egui's `hovered()` only reports the topmost widget).
        // A sweep takes the hovers.
        let hovered = response.contains_pointer() && self.sidebar_sweep.is_none();
        let row = RowState {
            active,
            status: self.row_status(thread),
            recede: self.recedes(thread, active),
            unread: self.is_unread(thread),
            woke: self.woke_at(thread),
            hovered,
            acting: hovered || self.holds((Kind::Thread, &thread.id)),
        };
        // `resolveSidebarRowAccessibility`.
        response.widget_info(|| {
            let status = row.look(thread).map(|(label, _, _)| label);
            let project = self.state.project(&thread.project_id);
            let project = project.map(|project| project.title.as_str());
            let parts = [Some(thread.title.as_str()), status, project];
            let name: Vec<&str> = parts.into_iter().flatten().collect();
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name.join(", "))
        });
        row
    }

    /// The row's surface: open, selected or swept, else hovered.
    pub(crate) fn row_surface(&self, ui: &Ui, rect: Rect, thread: &Thread, row: &RowState) {
        let fill = if row.active {
            theme::row_active()
        } else if self.selection.contains(&thread.id) || self.swept(&thread.id) {
            // `bg-sidebar-row-selected`.
            theme::muted()
        } else if row.hovered {
            theme::accent()
        } else {
            return;
        };
        ui.painter().rect_filled(rect, widgets::radius(8.0), fill);
    }

    /// What every row does once drawn: the sweep's badge, the hover card, files dropped on it,
    /// clicks and its menu.
    pub(crate) fn row_end(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        response: &egui::Response,
        thread: &Thread,
        hovered: bool,
    ) {
        if self.swept(&thread.id) {
            self.sweep_badge(ui, rect);
        }
        self.thread_hover_card(ui, rect, hovered, thread);
        self.row_file_drop(ui, rect, thread);
        show_focus(ui, response, rect.shrink(2.0), 6);
        self.follow_line(ui, (Kind::Thread, &thread.id), rect);
        if self.pressed(ui, response) {
            // Two presses of Enter are not a double click, which renames.
            if !response.clicked_by(egui::PointerButton::Primary) {
                self.last_row_click = None;
            }
            self.sidebar_row_clicked(ui, response, thread);
        }
        if response.secondary_clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            // A selected row opens the selection's menu, another its own.
            if self.selection.contains(&thread.id) {
                self.open_menu = None;
                self.open_snooze_menu();
                self.selection_menu = Some(crate::ui::context_menu::State::new(at));
            } else {
                self.open_thread_menu(&thread.id, at);
            }
        }
    }

    fn thread_card(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        thread: &Thread,
        section: Section,
        items: RowItems,
    ) {
        let response = ui.interact(
            rect,
            line_id(ui, (Kind::Thread, &thread.id), section),
            Sense::click_and_drag(),
        );
        self.sidebar_row_drag(&response, thread, section);
        let row = self.row_state(ui, &response, thread);
        self.row_surface(ui, rect, thread, &row);
        let status_label = row.look(thread);
        let title_color = row.title_color(thread);
        let RowState {
            active,
            status,
            recede,
            woke,
            hovered,
            acting,
            ..
        } = row;
        let x = rect.left() + 10.0;
        let right = rect.right() - 10.0;
        let top = rect.top() + 8.0;

        // Row 1: unsent draft, project icon, project name, pin, status or time.
        let draft = !active && self.has_draft(&thread.id);
        if draft {
            self.draft_pen(ui, Pos2::new(x, top + 4.0), &thread.id);
        }
        let mut name_left = x + if draft { 18.0 } else { 0.0 };
        let project = self.state.project(&thread.project_id).cloned();
        if let Some(project) = project.as_ref().filter(|_| items.project_icon) {
            project_icon::paint(
                ui,
                Rect::from_min_size(Pos2::new(name_left, top + 2.0), Vec2::splat(16.0)),
                project,
            );
            name_left += 22.0;
        }
        let is_woke_status = status_label.is_some_and(|(label, _, _)| label == "Woke");
        let row1 = Rect::from_min_max(Pos2::new(x, top), Pos2::new(right, top + 20.0));
        let acting = acting || self.card_snooze_open(thread);
        let show_snooze = self.can_snooze(thread);
        // The visible state owns the slot: actions on hover, with the keyboard or while the
        // snooze menu is open, the status at rest. Woke stays beside them.
        let mut slot_right = right;
        let mut status_width = 0.0;
        if acting {
            let settle = Rect::from_min_size(Pos2::new(right - 58.0, top), Vec2::new(62.0, 20.0));
            let settle_response = ui.interact(
                settle,
                ui.id().with(("settle", &thread.id)),
                Sense::click_and_drag(),
            );
            if self.capability("threadSettlement") {
                self.sweep_button(&settle_response, thread, "settle", section);
            }
            self.thread_button(ui, &settle_response, settle, "Settle thread", thread);
            let color = if settle_response.hovered() {
                theme::foreground()
            } else {
                theme::sidebar_muted()
            };
            theme::paint_icon(
                ui,
                "check",
                Rect::from_min_size(Pos2::new(settle.left() + 6.0, top + 3.0), Vec2::splat(14.0)),
                14.0,
                color,
            );
            widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(settle.left() + 24.0, top), settle.max),
                "Settle",
                font(12.0, Weight::Regular),
                color,
            );
            if self.pressed(ui, &settle_response) {
                let settle = crate::model::command("thread.settle", &thread.id);
                self.park(&thread.id, settle, crate::ui::park::Park::Settle, &[]);
            }
            slot_right = settle.left();
            if show_snooze {
                let clock = Rect::from_min_size(
                    Pos2::new(settle.left() - 24.0, top),
                    Vec2::new(24.0, 20.0),
                );
                self.card_snooze_button(ui, clock, thread);
                slot_right = clock.left();
            }
            status_width = right - slot_right + 4.0;
        }
        if let Some((label, icon, color)) = status_label
            && (!acting || is_woke_status)
        {
            // Working and Waiting count the time (`WorkingDuration`).
            let since = match status {
                Status::Working => thread.working_started_at(),
                Status::Waiting => thread
                    .latest_run
                    .as_ref()
                    .and_then(|r| r.completed_at.clone()),
                _ => None,
            };
            let duration = since
                .as_deref()
                .and_then(crate::timeline::parse_time)
                .map(|start| working_duration((self.now - start).num_seconds()));
            let duration_width = duration.as_ref().map_or(0.0, |d| {
                widgets::tabular_width(ui, d, font(12.0, Weight::Medium)) + 4.0
            });
            if duration.is_some() {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(1));
            }
            let width = widgets::text_width(ui, label, font(12.0, Weight::Medium)) + duration_width;
            let start = slot_right - width - 20.0;
            theme::paint_icon(
                ui,
                icon,
                Rect::from_min_size(Pos2::new(start, top + 2.0), Vec2::splat(16.0)),
                16.0,
                color,
            );
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(start + 20.0, top),
                    Pos2::new(slot_right, row1.bottom()),
                ),
                label,
                font(12.0, Weight::Medium),
                color,
            );
            if let Some(duration) = &duration {
                widgets::tabular_text(
                    ui,
                    Pos2::new(slot_right - duration_width + 4.0, top + 2.0),
                    duration,
                    font(12.0, Weight::Medium),
                    color,
                    16.0,
                );
            }
            status_width = right - start;
            if is_woke_status {
                let badge =
                    Rect::from_min_max(Pos2::new(start, top), Pos2::new(slot_right, row1.bottom()));
                let badge_response = ui
                    .interact(badge, ui.id().with(("woke", &thread.id)), Sense::click())
                    .on_hover_text("Dismiss Woke notification");
                self.thread_button(ui, &badge_response, badge, "Woke from snooze", thread);
                if self.pressed(ui, &badge_response)
                    && let Some(at) = &woke
                {
                    self.acknowledge_woke(&thread.id, at);
                }
            }
        } else if !acting && items.time {
            let time = widgets::relative_time(activity_at(thread), self.now);
            let width = widgets::text_width(ui, &time, font(12.0, Weight::Regular));
            widgets::text_in(
                ui,
                Rect::from_min_max(Pos2::new(right - width, top), row1.max),
                &time,
                font(12.0, Weight::Regular),
                theme::secondary_label(),
            );
            status_width = width;
        }
        let pinned = thread.pinned_at.is_some();
        let name = project.as_ref().filter(|_| items.project_name);
        if pinned && name.is_none() {
            self.pin_glyph(ui, Pos2::new(name_left, top + 4.0), thread);
        }
        if let Some(project) = name {
            let name_rect = Rect::from_min_max(
                Pos2::new(name_left, top),
                Pos2::new(
                    right - status_width - 6.0 - if pinned { 16.0 } else { 0.0 },
                    top + 20.0,
                ),
            );
            if pinned {
                let name_width =
                    widgets::text_width(ui, &project.title, font(12.0, Weight::Medium))
                        .min(name_rect.width());
                self.pin_glyph(
                    ui,
                    Pos2::new(name_rect.left() + name_width + 4.0, top + 4.0),
                    thread,
                );
            }
            widgets::text_in(
                ui,
                name_rect,
                &project.title,
                font(
                    12.0,
                    if recede {
                        Weight::Regular
                    } else {
                        Weight::Medium
                    },
                ),
                theme::secondary_label(),
            );
        }

        // Row 2: title, and the providers where the card has no last line.
        let mut title_rect =
            Rect::from_min_max(Pos2::new(x, top + 24.0), Pos2::new(right, top + 44.0));
        let folded = rect.height() < CARD_HEIGHT;
        if folded && items.provider {
            title_rect.max.x = self.provider_stack(ui, title_rect, thread);
        }
        if !self.rename_editor(ui, &thread.id, title_rect) {
            widgets::text_in(
                ui,
                title_rect,
                &thread.title,
                font(
                    14.0,
                    if recede {
                        Weight::Regular
                    } else {
                        Weight::Medium
                    },
                ),
                title_color,
            );
        }

        if !folded {
            let row3 = Rect::from_min_max(Pos2::new(x, top + 46.0), Pos2::new(right, top + 62.0));
            self.row_details(ui, row3, thread, items);
        }
        self.row_end(ui, rect, &response, thread, hovered);
    }

    /// The providers `thread` ran on, at the right of `line` (`SidebarProviderStack`): the current
    /// one, then up to two before it. Returns where what is before them ends.
    fn provider_stack(&self, ui: &Ui, line: Rect, thread: &Thread) -> f32 {
        let center = line.center().y;
        let mut stack_left = line.right();
        let current = thread.model_selection.instance_id.clone();
        if let Some((icon, tint)) = self
            .provider_driver(&current)
            .and_then(|driver| crate::ui::pickers::provider_icon(&driver))
        {
            stack_left -= 14.0;
            theme::paint_icon(
                ui,
                icon,
                Rect::from_min_size(Pos2::new(stack_left, center - 7.0), Vec2::splat(14.0)),
                14.0,
                theme::alpha(tint, 0.6),
            );
            let previous: Vec<&String> = thread
                .provider_instance_history
                .iter()
                .filter(|id| **id != current)
                .collect();
            for id in previous.iter().rev().take(2) {
                if let Some((icon, _)) = self
                    .provider_driver(id)
                    .and_then(|driver| crate::ui::pickers::provider_icon(&driver))
                {
                    stack_left -= 6.0 + 12.0;
                    theme::paint_icon(
                        ui,
                        icon,
                        Rect::from_min_size(Pos2::new(stack_left, center - 6.0), Vec2::splat(12.0)),
                        12.0,
                        theme::alpha(theme::muted_foreground(), 0.35),
                    );
                }
            }
            stack_left -= 6.0;
        }
        stack_left
    }

    /// A row's last line: worktree, branch, running terminals, pull request; at the
    /// right the providers it ran on.
    pub(crate) fn row_details(
        &mut self,
        ui: &mut Ui,
        row3: Rect,
        thread: &Thread,
        items: RowItems,
    ) {
        let center = row3.center().y;
        let stack_left = match items.provider {
            true => self.provider_stack(ui, row3, thread),
            false => row3.right(),
        };
        let mut lx = row3.left();
        // The worktree it runs in.
        if let Some(path) = thread
            .worktree_path
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty() && items.branch)
        {
            let name = path
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or(path);
            let slot = Rect::from_min_size(Pos2::new(lx, center - 6.0), Vec2::splat(12.0));
            crate::ui::lucide::paint(
                ui,
                slot,
                "folder-git-2",
                theme::alpha(theme::muted_foreground(), 0.4),
            );
            ui.interact(slot, ui.id().with(("worktree", &thread.id)), Sense::hover())
                .on_hover_text(match &thread.branch {
                    Some(branch) => format!("Worktree: {name} ({branch})"),
                    None => format!("Worktree: {name}"),
                });
            lx += 12.0 + 6.0;
        }
        // Running terminals and the pull request sit after the branch.
        let terminals = match items.terminals {
            true => (self.running_terminals())
                .filter(|id| **id == thread.id)
                .count(),
            false => 0,
        };
        let pull_request = match items.pull_request {
            true => crate::ui::thread_pull_requests::current_link(&thread.pull_requests).cloned(),
            false => None,
        };
        let pr_label = pull_request.as_ref().map(|link| {
            let others = thread.pull_requests.len().saturating_sub(1);
            let number = link["number"].as_u64().unwrap_or(0);
            if others > 0 {
                format!("#{number} +{others}")
            } else {
                format!("#{number}")
            }
        });
        let pr_width = pr_label.as_ref().map_or(0.0, |l| {
            12.0 + 4.0 + widgets::tabular_width(ui, l, font(12.0, Weight::Regular)) + 6.0
        });
        let terminal_width = if terminals > 0 { 14.0 + 6.0 } else { 0.0 };
        let branch_right = stack_left - pr_width - terminal_width;
        let mut after_branch = lx;
        if let Some(branch) = thread.branch.as_ref().filter(|_| items.branch) {
            let width = widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(lx, row3.top()),
                    Pos2::new(branch_right, row3.bottom()),
                ),
                branch,
                font(12.0, Weight::Regular),
                theme::alpha(theme::sidebar_muted(), 0.4),
            );
            after_branch = lx + width + 6.0;
        }
        let mut gx = after_branch.min(branch_right);
        if terminals > 0 {
            let alpha = pulse_alpha(ui.input(|i| i.time));
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
            let slot = Rect::from_min_size(Pos2::new(gx, center - 7.0), Vec2::splat(14.0));
            theme::paint_icon(
                ui,
                "terminal",
                slot,
                14.0,
                theme::alpha(TEAL_300, 0.9 * alpha),
            );
            let label = if terminals == 1 {
                "1 terminal process running. Open terminal".to_owned()
            } else {
                format!("{terminals} terminal processes running. Open terminal")
            };
            let badge = slot.expand(2.0);
            let id = ui.id().with(("terminal", &thread.id));
            let response = ui.interact(badge, id, Sense::click()).on_hover_text(&label);
            self.thread_button(ui, &response, badge, &label, thread);
            if self.pressed(ui, &response) {
                self.select_thread(Some(thread.id.clone()));
                self.open_terminal_drawer(&thread.id);
            }
            gx += terminal_width;
        }
        if let (Some(link), Some(label)) = (&pull_request, &pr_label) {
            let standing = self.link_standing(link);
            let status =
                standing.map(|standing| crate::ui::thread_pull_requests::status(link, &standing));
            let (icon, tone, tooltip) = status.unwrap_or((
                "git-pull-request-arrow",
                theme::muted_foreground(),
                format!(
                    "PR #{}, status pending",
                    link["number"].as_u64().unwrap_or(0)
                ),
            ));
            let badge =
                Rect::from_min_size(Pos2::new(gx, row3.top()), Vec2::new(pr_width - 6.0, 16.0));
            theme::paint_icon(
                ui,
                icon,
                Rect::from_min_size(Pos2::new(gx, center - 6.0), Vec2::splat(12.0)),
                12.0,
                tone,
            );
            widgets::tabular_text(
                ui,
                Pos2::new(gx + 16.0, row3.top()),
                label,
                font(12.0, Weight::Regular),
                tone,
                16.0,
            );
            let id = ui.id().with(("pr-badge", &thread.id));
            let response = ui.interact(badge, id, Sense::click());
            self.thread_button(ui, &response, badge, &tooltip, thread);
            let pressed = response.middle_clicked() || self.pressed(ui, &response);
            let intent = crate::ui::thread_pane::open_intent(ui, &response).filter(|_| pressed);
            response
                .on_hover_text(tooltip)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if let (Some(intent), Some(url)) = (intent, link["url"].as_str()) {
                let outside = intent == crate::ui::thread_pane::OpenIntent::Alternate;
                self.open_pull_request_of(&thread.id, url, outside);
            }
        }
    }

    /// Whether the snooze menu of any row is open.
    pub(crate) fn any_card_snooze_open(&self) -> bool {
        let open = self.open_menu.as_deref();
        open.is_some_and(|menu| menu.starts_with(CARD_SNOOZE))
    }

    pub(crate) fn card_snooze_open(&self, thread: &Thread) -> bool {
        let open = self.open_menu.as_deref();
        open.and_then(|menu| menu.strip_prefix(CARD_SNOOZE)) == Some(thread.id.as_str())
    }

    /// `SnoozeMenuButton`: a clock on the hovered row, and its popup of options, then Custom….
    pub(crate) fn card_snooze_button(&mut self, ui: &mut Ui, clock: Rect, thread: &Thread) {
        let open = self.card_snooze_open(thread);
        let id = format!("{CARD_SNOOZE}{}", thread.id);
        let response = ui
            .interact(clock, ui.id().with(("snooze", &thread.id)), Sense::click())
            .on_hover_text("Snooze thread");
        self.thread_button(ui, &response, clock, "Snooze thread", thread);
        let color = if response.hovered() || open {
            theme::foreground()
        } else {
            theme::sidebar_muted()
        };
        theme::paint_icon(ui, "clock", clock, 12.0, color);
        // Pressed again, it closes its own menu.
        if self.pressed(ui, &response) || (open && response.clicked()) {
            self.open_menu = (!open).then(|| id.clone());
            self.open_snooze_menu();
        }
        if !self.card_snooze_open(thread) {
            return;
        }
        let presets = &self.organize.snooze_menu;
        let mut entries: Vec<widgets::MenuEntry> = presets
            .iter()
            .map(|preset| {
                widgets::MenuEntry::Item(widgets::MenuItem {
                    shortcut: Some(preset.when.as_str()).filter(|when| !when.is_empty()),
                    ..widgets::MenuItem::new(&preset.label)
                })
            })
            .collect();
        entries.push(widgets::MenuEntry::Separator);
        entries.push(widgets::MenuEntry::Item(widgets::MenuItem::new("Custom…")));
        let chosen =
            widgets::menu_aligned(ui, &mut self.open_menu, &id, clock, false, true, &entries);
        if let Some(index) = chosen {
            let option = presets.get(index).map(|preset| preset.id.clone());
            let option = option.as_deref().unwrap_or("custom");
            self.snooze_threads(option, vec![thread.id.clone()]);
        }
    }

    /// `shouldRecedeSidebarThread`: quiet rows drop to regular weight.
    fn recedes(&self, thread: &Thread, active: bool) -> bool {
        if active {
            return false;
        }
        match self.row_status(thread) {
            Status::Working | Status::Waiting => true,
            Status::Ready | Status::Approval => {
                !self.is_unread(thread) && self.woke_at(thread).is_none()
            }
            Status::Input | Status::Failed | Status::Limited => false,
        }
    }

    /// Settled and snoozed rows (`variant="slim"`): favicon, title and the
    /// settled age or the wake countdown; hover offers un-settle or wake.
    /// `tells_wake` is false under a heading that shows when all of its group wakes.
    pub(crate) fn slim_row(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        thread: &Thread,
        section: Section,
        tells_wake: bool,
    ) {
        let snoozed = section == Section::Snoozed;
        let response = ui.interact(
            rect,
            line_id(ui, (Kind::Thread, &thread.id), section),
            Sense::click_and_drag(),
        );
        self.sidebar_row_drag(&response, thread, section);
        let row = self.row_state(ui, &response, thread);
        self.row_surface(ui, rect, thread, &row);
        let RowState {
            active,
            recede,
            woke,
            hovered,
            acting,
            ..
        } = row;
        let x = rect.left() + 10.0;
        if let Some(project) = self.state.project(&thread.project_id).cloned() {
            let icon_rect =
                Rect::from_min_size(Pos2::new(x, rect.center().y - 8.0), Vec2::splat(16.0));
            // Parked rows recede: dimmed, grayscale favicon at rest.
            if (!active || !snoozed) && !hovered {
                project_icon::paint_dimmed(ui, icon_rect, &project);
            } else {
                project_icon::paint(ui, icon_rect, &project);
            }
        }
        let small = font(12.0, Weight::Regular);
        // Right slot: wake countdown, Woke badge or settled age.
        let (label, label_font, label_color) =
            if let (true, Some(until)) = (snoozed, thread.snoozed_until.as_deref()) {
                (
                    match tells_wake {
                        true => crate::snooze::wake_label(until, self.now),
                        false => String::new(),
                    },
                    small.clone(),
                    theme::BLUE_400,
                )
            } else if woke.is_some() {
                (
                    "Woke".to_owned(),
                    font(12.0, Weight::Medium),
                    theme::warning_foreground(),
                )
            } else {
                (
                    widgets::relative_time(settled_timestamp(thread).unwrap_or_default(), self.now),
                    small.clone(),
                    theme::alpha(theme::secondary_label(), 0.7),
                )
            };
        let woke_badge = woke.is_some() && !snoozed;
        let label_width = widgets::text_width(ui, &label, label_font.clone())
            + if woke_badge { 16.0 } else { 0.0 };
        // The action button sits in the slot's right edge (`-mr-1`); a Woke
        // badge stays visible and the button moves in beside it.
        let action_width = if snoozed { 24.0 } else { 26.0 };
        let action_right = rect.right() - 6.0;
        let label_right = if acting && woke_badge {
            action_right - action_width
        } else {
            rect.right() - 10.0
        };
        // Settled rows dim everything at rest; snoozed rows keep the wake,
        // input and unread emphasis.
        let emphasized =
            snoozed && !recede && (woke.is_some() || self.row_status(thread) == Status::Input);
        let title_color = if acting || active || emphasized {
            theme::foreground()
        } else if snoozed && !recede && self.is_unread(thread) {
            theme::muted_foreground()
        } else {
            theme::alpha(theme::secondary_label(), 0.7)
        };
        let title_color = if thread.title_regeneration.is_some() {
            theme::alpha(title_color, 0.55)
        } else {
            title_color
        };
        // After the favicon: an unsent draft; after the title: the pin.
        let draft = !active && self.has_draft(&thread.id);
        if draft {
            self.draft_pen(ui, Pos2::new(x + 24.0, rect.center().y - 6.0), &thread.id);
        }
        let title_left = x + 26.0 + if draft { 18.0 } else { 0.0 };
        let pinned = thread.pinned_at.is_some();
        let title_rect = Rect::from_min_max(
            Pos2::new(title_left, rect.top()),
            Pos2::new(
                label_right - label_width.max(32.0) - 8.0 - if pinned { 16.0 } else { 0.0 },
                rect.bottom(),
            ),
        );
        if pinned {
            let title_font = font(
                14.0,
                if recede {
                    Weight::Regular
                } else {
                    Weight::Medium
                },
            );
            let width = widgets::text_width(ui, &thread.title, title_font).min(title_rect.width());
            self.pin_glyph(
                ui,
                Pos2::new(title_left + width + 4.0, rect.center().y - 6.0),
                thread,
            );
        }
        if !self.rename_editor(ui, &thread.id, title_rect) {
            widgets::text_in(
                ui,
                title_rect,
                &thread.title,
                font(
                    14.0,
                    if recede {
                        Weight::Regular
                    } else {
                        Weight::Medium
                    },
                ),
                title_color,
            );
        }
        if !acting || woke_badge {
            let left = label_right - label_width;
            if woke_badge {
                theme::paint_icon(
                    ui,
                    "alarm-clock",
                    Rect::from_min_size(Pos2::new(left, rect.center().y - 6.0), Vec2::splat(12.0)),
                    12.0,
                    label_color,
                );
            }
            let text_left = if woke_badge { left + 16.0 } else { left };
            let badge = Rect::from_min_max(
                Pos2::new(left, rect.top() + 6.0),
                Pos2::new(label_right, rect.bottom() - 6.0),
            );
            widgets::text_in(
                ui,
                Rect::from_min_max(
                    Pos2::new(text_left, rect.top()),
                    Pos2::new(label_right, rect.bottom()),
                ),
                &label,
                label_font,
                label_color,
            );
            if woke_badge {
                let badge_response = ui
                    .interact(badge, ui.id().with(("woke", &thread.id)), Sense::click())
                    .on_hover_text("Dismiss Woke notification");
                self.thread_button(ui, &badge_response, badge, "Woke from snooze", thread);
                if self.pressed(ui, &badge_response)
                    && let Some(at) = &woke
                {
                    self.acknowledge_woke(&thread.id, at);
                }
            }
        }
        if acting {
            let button = Rect::from_min_max(
                Pos2::new(action_right - action_width, rect.center().y - 12.0),
                Pos2::new(action_right, rect.center().y + 12.0),
            );
            let (id, icon, size, tooltip) = if snoozed {
                ("wake", "alarm-clock-off", 12.0, "Wake thread now")
            } else {
                ("unsettle", "undo-2", 14.0, "Un-settle thread")
            };
            let button_response = ui
                .interact(
                    button,
                    ui.id().with((id, &thread.id)),
                    Sense::click_and_drag(),
                )
                .on_hover_text(tooltip);
            self.thread_button(ui, &button_response, button, tooltip, thread);
            let capable = self.capability(if snoozed {
                "threadSnooze"
            } else {
                "threadSettlement"
            });
            if capable {
                self.sweep_button(
                    &button_response,
                    thread,
                    if snoozed { "unsnooze" } else { "unsettle" },
                    section,
                );
            }
            theme::paint_icon(
                ui,
                icon,
                button.translate(Vec2::new(0.0, -0.5)),
                size,
                if button_response.hovered() {
                    theme::foreground()
                } else {
                    theme::muted_foreground()
                },
            );
            if self.pressed(ui, &button_response) {
                let kind = if snoozed {
                    "thread.unsnooze"
                } else {
                    "thread.unsettle"
                };
                let mut cmd = crate::model::command(kind, &thread.id);
                cmd["reason"] = serde_json::json!("user");
                let failure = if snoozed {
                    "Failed to wake thread"
                } else {
                    "Failed to un-settle thread"
                };
                self.dispatch_titled(cmd, failure);
            }
        }
        self.row_end(ui, rect, &response, thread, hovered);
    }
}

impl App {
    /// Select on click; a second click on the same row within 400ms renames
    /// it (upstream renames on double click).
    /// Files dragged over a row ring it; dropped, they open its thread and
    /// join its composer.
    fn row_file_drop(&mut self, ui: &Ui, rect: Rect, thread: &Thread) {
        let pointer_in = ui
            .input(|i| i.pointer.latest_pos())
            .is_some_and(|p| rect.contains(p));
        if !pointer_in {
            return;
        }
        if ui.input(|i| !i.raw.hovered_files.is_empty()) {
            ui.painter().rect_stroke(
                rect,
                widgets::radius(8.0),
                Stroke::new(1.0, theme::alpha(theme::primary(), 0.7)),
                egui::StrokeKind::Inside,
            );
        }
        let dropped = ui.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            if self.selected.as_deref() != Some(thread.id.as_str()) {
                self.select_thread(Some(thread.id.clone()));
            }
            crate::ui::attachments::add_dropped_files(&self.incoming_images, ui.ctx(), dropped);
        }
    }

    /// `handleThreadClick`: Ctrl toggles the row in the selection, Shift
    /// selects from the anchor, a plain click clears it and opens the thread.
    fn sidebar_row_clicked(&mut self, ui: &Ui, row: &egui::Response, thread: &Thread) {
        let modifiers = ui.input(|i| i.modifiers);
        if modifiers.command {
            if !self.selection.remove(&thread.id) {
                self.selection.insert(thread.id.clone());
                self.selection_anchor = Some(thread.id.clone());
            }
        } else if modifiers.shift {
            // Among the rows shown: a menu on the selection must not reach what the user cannot see.
            let layout = self.sidebar_layout();
            let ordered: Vec<&String> = layout.threads().map(|thread| &thread.id).collect();
            let anchor = self
                .selection_anchor
                .as_ref()
                .and_then(|a| ordered.iter().position(|id| *id == a));
            match (anchor, ordered.iter().position(|id| **id == thread.id)) {
                (Some(a), Some(t)) => {
                    let range = &ordered[a.min(t)..=a.max(t)];
                    self.selection.extend(range.iter().map(|id| (*id).clone()));
                }
                _ => {
                    self.selection.insert(thread.id.clone());
                    self.selection_anchor = Some(thread.id.clone());
                }
            }
        } else {
            self.selection.clear();
            self.selection_anchor = Some(thread.id.clone());
            self.thread_row_clicked(ui, thread);
            let_go(ui, row);
        }
    }

    pub(crate) fn clear_selection(&mut self) {
        self.selection.clear();
        self.selection_anchor = None;
    }

    /// The selected threads that the list holds, in a folded group or shelf included. One that
    /// left it, or that a filter hides, is not acted on: nobody sees that it is selected.
    fn selected_threads(&mut self) -> Vec<std::sync::Arc<Thread>> {
        let layout = self.sidebar_layout();
        let listed = layout.listed.iter();
        listed
            .filter(|thread| self.selection.contains(&thread.id))
            .cloned()
            .collect()
    }

    /// Whether a menu or a dialog is over the list. It is drawn after the list, which would
    /// otherwise answer first to an Escape meant for it. The popups of `open_menu` are drawn
    /// before, and take theirs.
    pub(crate) fn list_is_covered(&self, ui: &Ui) -> bool {
        self.thread_menu.is_some()
            || self.selection_menu.is_some()
            || self.draft_menu.is_some()
            || self.organize.heading_menu.is_some()
            || ui.memory(|memory| memory.top_modal_layer().is_some())
    }

    /// The selection's menu (`Sidebar.tsx`'s multi-select menu): Unpin,
    /// Settle, Snooze, Regenerate titles, Mark unread, Delete.
    pub(crate) fn sidebar_selection_menu(&mut self, ui: &mut Ui) {
        use crate::ui::context_menu::{self, Item};
        // Escape clears the selection.
        if !self.selection.is_empty()
            && !self.list_is_covered(ui)
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.clear_selection();
            return;
        }
        let Some(state) = self.selection_menu.take() else {
            return;
        };
        let threads = self.selected_threads();
        let count = threads.len();
        if count == 0 {
            return;
        }
        let pinned = threads.iter().filter(|t| t.pinned_at.is_some()).count();
        let unsettled = threads
            .iter()
            .filter(|t| t.settled_override.as_deref() != Some("settled"))
            .count();
        let snoozable = threads.iter().all(|thread| self.can_snooze(thread));
        let regenerating = threads
            .iter()
            .filter(|t| t.title_regeneration.is_some())
            .count();
        let mut items = Vec::new();
        if pinned > 0 && self.capability("threadPinning") {
            items.push(Item::new("unpin", format!("Unpin ({pinned})")));
        }
        items.push(Item {
            disabled: unsettled == 0,
            ..Item::new("settle", format!("Settle ({count})"))
        });
        if snoozable {
            items.push(Item {
                children: crate::ui::thread_menu::snooze_items(&self.organize.snooze_menu),
                ..Item::new("snooze", format!("Snooze ({count})"))
            });
        }
        // This menu's rows have no icons.
        items.extend(self.organize_items(&threads).into_iter().map(|item| Item {
            project: None,
            ..item
        }));
        if self.capability("threadTitleRegeneration") {
            items.push(if regenerating == count {
                Item {
                    disabled: true,
                    ..Item::new("regenerate", format!("Regenerating… ({regenerating})"))
                }
            } else {
                Item::new(
                    "regenerate",
                    format!("Regenerate titles ({})", count - regenerating),
                )
            });
        }
        let readable = threads.iter().filter(|t| self.can_mark_unread(t)).count();
        if readable > 0 {
            items.push(Item::new(
                "mark-unread",
                format!("Mark unread ({readable})"),
            ));
        }
        items.push(Item {
            destructive: true,
            ..Item::new("delete", format!("Delete ({count})"))
        });
        let mut open = Some(state);
        let clicked = context_menu::show(ui, &mut open, &items);
        self.selection_menu = open;
        let Some(clicked) = clicked else {
            return;
        };
        let ids: Vec<String> = threads.iter().map(|t| t.id.clone()).collect();
        match clicked.as_str() {
            "unpin" => {
                for thread in threads.iter().filter(|t| t.pinned_at.is_some()) {
                    self.unpin(thread);
                }
                self.clear_selection();
            }
            "settle" => {
                for thread in threads
                    .iter()
                    .filter(|t| t.settled_override.as_deref() != Some("settled"))
                {
                    let settle = crate::model::command("thread.settle", &thread.id);
                    self.park(&thread.id, settle, crate::ui::park::Park::Settle, &ids);
                }
                self.clear_selection();
            }
            id if id.starts_with("snooze:") => {
                if self.snooze_threads(id.trim_start_matches("snooze:"), ids) {
                    self.clear_selection();
                }
            }
            "regenerate" => {
                let mut threads = threads;
                threads.retain(|thread| thread.title_regeneration.is_none());
                self.regenerate_titles(&threads);
                self.clear_selection();
            }
            "mark-unread" => {
                for thread in &threads {
                    if self.can_mark_unread(thread) {
                        self.mark_unread(thread);
                    }
                }
                self.clear_selection();
            }
            "delete" => {
                let mut list: Vec<serde_json::Value> = ids
                    .iter()
                    .map(|id| crate::model::command("thread.delete", id))
                    .collect();
                let plural = if count == 1 { "" } else { "s" };
                if self.client_setting("confirmThreadDelete") != false {
                    let first = list.remove(0);
                    self.confirm = Some(crate::ui::thread_menu::Confirm {
                        title: format!("Delete {count} thread{plural}?"),
                        message: "This permanently clears conversation history for these threads."
                            .into(),
                        confirm_label: "Delete",
                        command: first,
                        more: list,
                    });
                } else {
                    let open_deleted = self.selected.as_ref().is_some_and(|s| ids.contains(s));
                    for command in list {
                        self.dispatch_titled(command, "Failed to delete threads");
                    }
                    if open_deleted {
                        self.start_draft(None);
                    }
                }
                self.clear_selection();
            }
            id => {
                if self.organize_clicked(id, &threads) {
                    self.clear_selection();
                }
            }
        }
    }

    pub(crate) fn thread_row_clicked(&mut self, ui: &Ui, thread: &Thread) {
        let now = ui.input(|i| i.time);
        let double = self
            .last_row_click
            .as_ref()
            .is_some_and(|(id, at)| *id == thread.id && now - at < 0.4);
        if double {
            self.last_row_click = None;
            self.start_rename(thread);
        } else {
            self.last_row_click = Some((thread.id.clone(), now));
            self.select_thread(Some(thread.id.clone()));
        }
    }
}

/// Fuzzing's entry point (`crate::fuzzing::client_text`): a key before a pinned thread's, as
/// `top_pin_key` makes it, strictly before it and itself valid.
#[cfg(any(test, feature = "fuzzing"))]
pub(crate) fn fuzz(key: &str) {
    if order_keys::valid(key) {
        let before = order_keys::between(None, Some(key)).expect("a valid key has room above");
        assert!(
            order_keys::valid(&before) && before.as_str() < key,
            "{before:?} for {key:?}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(id: &str, created: &str) -> Thread {
        Thread {
            id: id.into(),
            created_at: created.into(),
            updated_at: created.into(),
            ..Default::default()
        }
    }

    #[test]
    fn active_threads_lead_with_the_working_then_the_latest_to_work() {
        let old = thread("old", "2026-01-01T00:00:00.000Z");
        let new = thread("new", "2026-01-05T00:00:00.000Z");
        // Created first, but the user wrote in it last.
        let mut talked = thread("talked", "2026-01-02T00:00:00.000Z");
        talked.latest_user_message_at = Some("2026-01-06T00:00:00.000Z".into());
        // Its run finished after that message.
        let mut ran = thread("ran", "2026-01-03T00:00:00.000Z");
        ran.latest_run = Some(crate::model::RunSummary {
            completed_at: Some("2026-01-07T00:00:00.000Z".into()),
            ..Default::default()
        });
        let mut working = thread("working", "2026-01-01T12:00:00.000Z");
        working.active_run_id = Some("run".into());
        let mut list = vec![&old, &new, &talked, &ran, &working];
        sort_active(&mut list);
        let ids: Vec<&str> = list.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["working", "ran", "talked", "new", "old"]);
        assert_eq!(activity_at(&ran), "2026-01-07T00:00:00.000Z");
    }

    #[test]
    fn snoozed_threads_leave_every_other_section() {
        let now = chrono::Utc::now();
        let iso = |minutes: i64| {
            (now + chrono::Duration::minutes(minutes))
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        };
        let mut later = thread("later", "2026-01-01T00:00:00.000Z");
        later.snoozed_until = Some(iso(120));
        later.pinned_at = Some("2026-01-01T00:00:00.000Z".into());
        let mut sooner = thread("sooner", "2026-01-02T00:00:00.000Z");
        sooner.snoozed_until = Some(iso(30));
        sooner.settled_override = Some("settled".into());
        let mut elapsed = thread("elapsed", "2026-01-03T00:00:00.000Z");
        elapsed.snoozed_until = Some(iso(-1));
        let threads = [later, sooner, elapsed];
        let sections = sections(&threads, now);
        let ids = |list: &[&Thread]| list.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&sections.snoozed), ["sooner", "later"]);
        assert_eq!(ids(&sections.active), ["elapsed"]);
        assert!(sections.pinned.is_empty() && sections.settled.is_empty());
    }

    #[test]
    fn side_chats_and_workflow_steps_have_no_row() {
        let child = |id: &str, set: fn(&mut crate::model::Lineage)| {
            let mut thread = thread(id, "2026-01-01T00:00:00.000Z");
            thread.lineage.parent_thread_id = Some("fork".into());
            thread.lineage.relationship_to_parent = Some("fork".into());
            set(&mut thread.lineage);
            thread
        };
        let mut pinned = child("pinned-side", |l| l.side_chat = Some(true));
        pinned.pinned_at = Some("2026-01-02T00:00:00.000Z".into());
        let mut settled = child("settled-step", |l| l.workflow_step = Some(true));
        settled.settled_override = Some("settled".into());
        let threads = [
            child("fork", |_| {}),
            child("side", |l| l.side_chat = Some(true)),
            child("step", |l| l.workflow_step = Some(true)),
            pinned,
            settled,
        ];
        let sections = sections(&threads, chrono::Utc::now());
        let ids = |list: &[&Thread]| list.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&sections.active), ["fork"]);
        assert!(sections.pinned.is_empty() && sections.settled.is_empty());
    }

    #[test]
    fn new_pins_go_first_and_durations_compact() {
        let above = |key: Option<&str>| {
            let mut pinned = thread("pinned", "2026-01-01T00:00:00.000Z");
            pinned.pinned_at = Some("2026-01-02T00:00:00.000Z".into());
            pinned.pin_order_key = key.map(str::to_owned);
            top_pin_key(&[std::sync::Arc::new(pinned)])
        };
        assert_eq!(above(None).as_deref(), Some("n"));
        assert_eq!(above(Some("n")).as_deref(), Some("h"));
        assert_eq!(above(Some("b")).as_deref(), Some("an"));
        assert!(above(Some("ab")).is_some_and(|key| key.as_str() < "ab"));
        assert_eq!(above(Some("ba")), None, "a corrupt key");
        assert_eq!(working_duration(-3), "0s");
        assert_eq!(working_duration(42), "42s");
        assert_eq!(working_duration(300), "5m");
        assert_eq!(working_duration(3900), "1h 5m");
    }
}
