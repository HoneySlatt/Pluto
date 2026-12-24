//! How a settings page is laid out: one width for the page, and one way for its rows to stand in
//! it. What measures a row is what draws it.
use std::sync::Arc;

use eframe::egui::{Galley, Pos2, Rect, Ui};

use super::{
    CONNECTIONS_PAGE, Control, DIAGNOSTICS_PAGE, PROVIDERS_PAGE, ROW_PAD_X, ROW_PAD_Y, Row,
    control_width,
};
use crate::theme::{self, Weight, font};
use crate::ui::providers::GENERATOR_ROW;
use crate::ui::server_settings::{confirm_height, lines_height};
use crate::ui::settings_parts::clamped;
use crate::ui::widgets;

/// The widest that the cards of a page are, and those of Providers and Connections
/// (`SettingsPageContainer width="wide"`) and of Diagnostics, which holds tables.
const WIDEST: f32 = 848.0;
const WIDEST_WIDE: f32 = 976.0;
const WIDEST_TABLES: f32 = 1216.0;
/// The narrowest: in a window that leaves less, the page scrolls sideways.
const NARROWEST: f32 = 280.0;
/// What stays free on each side of a page.
pub(super) const GUTTER: f32 = 20.0;

/// Between a text and what stands beside it, which goes under the text when it would leave less
/// than `TEXT_MIN` of a line.
const BESIDE: f32 = 32.0;
pub(crate) const TEXT_MIN: f32 = 200.0;
pub(crate) const TEXT_MAX: f32 = 576.0; // max-w-xl
/// The height of a control, and what is above one that stands under its text.
const CONTROL: f32 = 28.0;
const CONTROL_GAP: f32 = 8.0;
/// The most lines that a row's status takes; its tip has it whole.
const STATUS_LINES: usize = 3;
/// A small button beside the title, and what is before it.
pub(super) const SLOT: f32 = 26.0;

/// How wide the cards of `page` are in `room`: all that is drawn there follows this width.
pub(crate) fn page_width(page: usize, room: f32) -> f32 {
    let widest = match page {
        CONNECTIONS_PAGE | PROVIDERS_PAGE => WIDEST_WIDE,
        DIAGNOSTICS_PAGE => WIDEST_TABLES,
        _ => WIDEST,
    };
    (room - 2.0 * GUTTER).clamp(NARROWEST, widest)
}

/// Whether the narrowest page is wider than `room`.
pub(super) fn scrolls_sideways(room: f32) -> bool {
    room < NARROWEST + 2.0 * GUTTER
}

/// How a text and its controls share a line of a page.
pub(crate) struct Split {
    /// The widest that the text's lines are.
    pub text: f32,
    /// There is no room for both: the controls go under the text.
    pub under: bool,
}

/// Shares `room` between a text and its controls, `controls` wide; 0 for none.
pub(crate) fn split(room: f32, controls: f32) -> Split {
    let beside = room - BESIDE - controls;
    let under = controls > 0.0 && beside < TEXT_MIN;
    let text = if under { room } else { beside };
    Split {
        text: text.min(TEXT_MAX),
        under,
    }
}

/// Places things one after another, on the next line when theirs has no room left.
pub(crate) struct Flow {
    left: f32,
    right: f32,
    line: f32,
    at: Pos2,
}

impl Flow {
    /// From `at` to `right`, on lines that are `line` apart.
    pub(crate) fn new(at: Pos2, right: f32, line: f32) -> Self {
        Self {
            left: at.x,
            right,
            line,
            at,
        }
    }

    /// The widest that a thing can be.
    pub(crate) fn room(&self) -> f32 {
        self.right - self.left
    }

    /// Where a thing `width` wide stands; `gap` is before the next one.
    pub(crate) fn place(&mut self, width: f32, gap: f32) -> Pos2 {
        if self.at.x > self.left && self.at.x + width > self.right + 0.5 {
            self.at = Pos2::new(self.left, self.at.y + self.line);
        }
        let place = self.at;
        self.at.x += width + gap;
        place
    }

    /// The top of the last line.
    pub(crate) fn top(&self) -> f32 {
        self.at.y
    }
}

/// A settings row in the width that it is drawn in.
pub(super) struct RowLayout {
    /// The title; the last of its lines keeps room for the slots beside it.
    pub title: Arc<Galley>,
    pub description: Option<Arc<Galley>>,
    pub status: Option<Arc<Galley>>,
    /// The control stands under the text rather than beside it.
    pub under: bool,
    /// The widest that the control may be.
    pub room: f32,
    /// What the content under the text and the control takes.
    pub children: f32,
    /// The whole row, but for the divider above it.
    pub height: f32,
}

impl RowLayout {
    pub fn of(ui: &Ui, row: &Row, width: f32) -> Self {
        let room = width - 2.0 * ROW_PAD_X - row_mark(row);
        let control = control_width(ui, &row.control).min(room);
        // A switch after a model's button takes its place from what is free before the button.
        let switched = matches!(
            &row.control,
            Control::Model {
                switch: Some(true),
                ..
            }
        );
        let free = if switched { BESIDE - CONTROL_GAP } else { 0.0 };
        let Split { text, under } = split(room, control - free);
        // The title and the status go as far as the control.
        let line = if under || control == 0.0 {
            room
        } else {
            room - control - CONTROL_GAP
        };
        let title = font(14.0, Weight::Medium);
        let title = widgets::galley(
            ui,
            &row.title,
            title,
            theme::foreground(),
            20.0,
            line - title_slots(ui, row),
        );
        let small = |text: &str, color, height: f32, width: f32| {
            let small = font(12.0, Weight::Regular);
            widgets::galley(ui, text, small, color, height, width)
        };
        let faint = theme::alpha(theme::muted_foreground(), 0.8);
        let described = !row.description.is_empty();
        let description = described.then(|| small(&row.description, faint, 18.0, text));
        let status = row.status.as_deref();
        let status = status.map(|status| {
            // What a server says may be of any length.
            let (small, muted) = (font(12.0, Weight::Regular), theme::muted_foreground());
            clamped(ui, status, small, muted, 16.0, line, STATUS_LINES)
        });

        let children = row_children_height(ui, row, room);
        let mut height = 2.0 * ROW_PAD_Y + title_height(row, &title) + children;
        height += description.as_ref().map_or(0.0, |d| 4.0 + d.size().y);
        height += status.as_ref().map_or(0.0, |s| 6.0 + s.size().y);
        if under {
            height += CONTROL_GAP + CONTROL;
        }
        Self {
            title,
            description,
            status,
            under,
            room,
            children,
            height,
        }
    }

    /// The middle of the control in the row whose text starts at `top` and that ends at `bottom`.
    pub fn control_middle(&self, top: f32, bottom: f32) -> f32 {
        let bottom = bottom - self.children;
        if self.under {
            bottom - ROW_PAD_Y - CONTROL / 2.0
        } else {
            top + (bottom - top) / 2.0
        }
    }
}

/// The height of the title's lines. One with an inline icon is 22px tall (`inline-flex` line box).
pub(super) fn title_height(row: &Row, title: &Galley) -> f32 {
    let inline_icon = if row.id == "archive-empty" { 2.0 } else { 0.0 };
    title.size().y + inline_icon
}

/// What the title leaves free on its line: the marks and the small buttons of the row.
fn title_slots(ui: &Ui, row: &Row) -> f32 {
    let version = env!("CARGO_PKG_VERSION");
    let own = match row.id.as_str() {
        "about-version" => 8.0 + widgets::text_width(ui, version, version_font()),
        "background-activity" => SLOT,
        "archive-empty" => 22.0,
        _ => 0.0,
    };
    let layers = if row.layers { SLOT } else { 0.0 };
    // A project's override can be given up on each row that says where its value comes from.
    let reset = if row.layers || row.reset { SLOT } else { 0.0 };
    own + layers + reset
}

/// The font of the version beside the title "Version".
pub(super) fn version_font() -> eframe::egui::FontId {
    eframe::egui::FontId::monospace(10.0)
}

/// What the mark of a text generator's service takes before its row's text.
pub(super) fn row_mark(row: &Row) -> f32 {
    if row.id.starts_with(GENERATOR_ROW) {
        30.0
    } else {
        0.0
    }
}

/// The height of a row in a card `card_width` wide: its padding, its text, its control when it is
/// under, and the divider above every row but the first.
pub(crate) fn row_height(ui: &Ui, row: &Row, card_width: f32) -> f32 {
    RowLayout::of(ui, row, card_width - 2.0).height + 1.0
}

/// The middle of the control of a row in `rect`, which leaves out the divider above it.
pub(crate) fn control_middle(ui: &Ui, row: &Row, rect: Rect) -> f32 {
    RowLayout::of(ui, row, rect.width()).control_middle(rect.top(), rect.bottom())
}

/// Content under a row's header: a text area, what saves a rule that deletes, the browser
/// profile list (`mt-2`, 42) or the snooze options.
fn row_children_height(ui: &Ui, row: &Row, width: f32) -> f32 {
    match (&row.control, row.id.as_str()) {
        (Control::Lines { .. }, _) => lines_height(),
        (Control::Unconfirmed { confirm, .. }, _) => confirm_height(ui, width, confirm),
        (_, "browser-profiles") => 8.0 + 42.0,
        (_, crate::ui::snooze_settings::ROW) => crate::ui::snooze_settings::height(ui),
        _ => 0.0,
    }
}
