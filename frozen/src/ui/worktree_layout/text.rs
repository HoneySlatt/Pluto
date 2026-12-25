//! A command's text, in a box of its own. It is approved once it was shown to its end: what a text
//! hides, it hides below.

use std::fmt::Debug;
use std::hash::Hash;

use eframe::egui::{
    self, CornerRadius, Id, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};

use crate::theme;
use crate::ui::command_output::scrolled_by_keys;
use crate::ui::settings_parts::{bring, show_focus, wrapped};
use crate::ui::{undrawn, widgets};

/// The tallest box (`max-h-48`).
const TALLEST: f32 = 192.0;
/// What says, under a box, how much of its text is below.
const COUNT: f32 = 4.0 + 16.0;
const INSET: Vec2 = Vec2::new(12.0, 8.0);
const SIZE: f32 = 12.0;

/// What a box keeps from a frame to the next, for as long as its text is the same.
#[derive(Clone, Copy, Default, PartialEq)]
struct Reading {
    offset: f32,
    /// The end of the text was in sight.
    ended: bool,
}

pub(super) struct Drawn {
    pub height: f32,
    /// What the keyboard scrolls, when the box does not hold the text.
    pub scrolls: Option<Id>,
    /// Whether the end of the text was in sight, now or before. Not known while a dialog opens:
    /// what it shows has no height yet.
    pub read: Option<bool>,
}

/// The whole of a command's `text`, what would not show in it named, in a box `width` wide at `at`.
/// A text higher than the box scrolls in it. `salt` tells the box from the others.
pub(super) fn command_text(
    ui: &mut Ui,
    salt: impl Hash + Debug,
    at: Pos2,
    width: f32,
    text: &str,
) -> Drawn {
    let id = ui.id().with(("worktree-command", salt, text));
    let line = widgets::line_height_for(SIZE);
    let color = theme::foreground();
    let mono = theme::mono(SIZE);
    let room = width - 2.0 * INSET.x;
    let laid = undrawn::command_galley(ui, text, mono, color, line, room);
    let whole = laid.size().y + 2.0 * INSET.y;
    let sight = ui.clip_rect();
    let known = sight.height() > 2.0 * line;
    // Never higher than what it scrolls in itself, or it could not be read by the keyboard.
    let tallest = if known {
        TALLEST.min(sight.height() - COUNT - 2.0)
    } else {
        TALLEST
    };
    let frame = Rect::from_min_size(at, Vec2::new(width, whole.min(tallest)));
    let hidden = whole - frame.height();
    let height = frame.height() + if hidden > 0.0 { COUNT } else { 0.0 };

    let radius = theme::CONTROL_RADIUS;
    let edge = Stroke::new(1.0, theme::input());
    ui.painter().rect(
        frame,
        CornerRadius::same(radius),
        theme::overlay(0.03),
        edge,
        StrokeKind::Inside,
    );
    // One that is whole is a stop only to be brought into sight.
    let has_keyboard = ui.memory(|memory| memory.has_focus(id));
    let stops = hidden > 0.0 || has_keyboard || known && !sight.contains_rect(frame);
    let sense = if stops {
        Sense::focusable_noninteractive()
    } else {
        Sense::hover()
    };
    let shown = ui.interact(frame, id, sense);
    // A screen reader says what the eye sees, the names included.
    shown.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, laid.text()));

    let before: Reading = ui.data(|data| data.get_temp(id)).unwrap_or_default();
    let mut reading = before;
    reading.offset = reading.offset.min(hidden);
    if hidden > 0.0 && shown.has_focus() {
        let page = (frame.height() - 2.0 * line).max(line);
        if let Some(offset) = scrolled_by_keys(ui, id, reading.offset, page, hidden) {
            reading.offset = offset;
            bring(ui, Rect::from_min_size(at, Vec2::new(width, height)));
        }
    }
    let mut inner = ui.new_child(UiBuilder::new().id_salt(id).max_rect(frame));
    inner.set_clip_rect(frame.shrink(1.0).intersect(sight));
    let drawn_at = reading.offset;
    let scrolled = ScrollArea::vertical()
        .auto_shrink([false, false])
        .vertical_scroll_offset(drawn_at)
        .show(&mut inner, |ui| {
            let (place, _) = ui.allocate_exact_size(Vec2::new(width, whole), Sense::hover());
            ui.painter().galley(place.min + INSET, laid, color);
        });
    show_focus(ui, &shown, frame, radius);

    let end = frame.top() + whole - INSET.y - drawn_at;
    let in_sight = frame.intersect(sight);
    reading.ended |= known && end - line >= in_sight.top() - 1.0 && end <= in_sight.bottom() + 1.0;
    if hidden > 0.0 {
        let lines = ((end - frame.bottom()) / line).ceil().max(0.0) as usize;
        let more = if lines == 1 { "line" } else { "lines" };
        let (words, color) = match (lines, reading.ended) {
            (0, _) => ("The end of the command".into(), theme::muted_foreground()),
            (_, true) => (
                format!("{lines} more {more} below"),
                theme::muted_foreground(),
            ),
            (_, false) => (
                format!("{lines} more {more} below, scroll to read all of it"),
                theme::warning_foreground(),
            ),
        };
        let under = Pos2::new(at.x, frame.bottom() + 4.0);
        wrapped(ui, under, &words, 12.0, color, width);
    }
    // By the wheel or its bar: it shows there in the next frame.
    reading.offset = scrolled.state.offset.y;
    if reading != before {
        ui.data_mut(|data| data.insert_temp(id, reading));
        ui.ctx().request_repaint();
    }
    Drawn {
        height,
        scrolls: (hidden > 0.0).then_some(id),
        read: known.then_some(reading.ended),
    }
}
