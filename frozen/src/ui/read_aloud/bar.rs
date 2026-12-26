//! The player over the composer while an answer is read (`ReadAloudBar.tsx`): what it is doing, the
//! way back to the word, how fast, and the stop.

use eframe::egui::{self, CornerRadius, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use pluto_core::read_aloud::SPEEDS;

use super::App;
use super::follow::Away;
use super::reading::Stage;
use crate::theme::{self, Weight, font};
use crate::ui::requests_panel::OVERLAP;
use crate::ui::settings_parts::{icon_button, show_focus};
use crate::ui::widgets::{self, MenuEntry, MenuItem};

/// As the notices beside which it stands.
const INSET: f32 = 22.0;
const HEIGHT: f32 = 34.0;
const PAD: f32 = 5.0;
const BUTTON: f32 = 24.0;
const JUMP: &str = "Jump to current";
const SPEED: &str = "Read-aloud speed";
/// The room of the longest speed and its arrow.
const SPEED_WIDTH: f32 = 62.0;

/// `1.25×`.
pub(in crate::ui) fn speed_label(speed: f64) -> String {
    format!("{speed}×")
}

enum Act {
    Pause,
    Resume,
    GoBack,
    Speed(f64),
    Stop,
}

impl App {
    /// The height it takes over the composer being drawn.
    pub(crate) fn reading_bar_height(&self) -> f32 {
        let current = self.read_aloud.current.as_ref();
        let here = current.is_some_and(|it| it.is_in(self.selected.as_deref()));
        if here { HEIGHT } else { 0.0 }
    }

    /// Draws it from `bottom` up, over the composer `surface`.
    pub(crate) fn reading_bar(&mut self, ui: &mut Ui, surface: Rect, bottom: f32) {
        let Some(current) = &self.read_aloud.current else {
            return;
        };
        let rect = Rect::from_min_max(
            Pos2::new(surface.left() + INSET, bottom - HEIGHT),
            Pos2::new(surface.right() - INSET, bottom + OVERLAP),
        );
        let corners = CornerRadius {
            nw: 16,
            ne: 16,
            sw: 0,
            se: 0,
        };
        let outline = Stroke::new(1.0, theme::shade(28));
        ui.painter()
            .rect(rect, corners, theme::shade(16), outline, StrokeKind::Inside);
        let row = Rect::from_min_size(rect.min, Vec2::new(rect.width(), HEIGHT));
        let row = row.shrink(PAD);
        let square =
            |left: f32| Rect::from_min_size(Pos2::new(left, row.top()), Vec2::splat(BUTTON));
        let id = Id::new(("reading-bar", self.in_panel()));
        let stage = current.reading.stage();
        let mut act = None;

        let (icon, name, words, toggle) = match stage {
            Stage::Making => ("pause", "Pause reading", "Preparing to read", Act::Pause),
            Stage::Reading => ("pause", "Pause reading", "Reading aloud", Act::Pause),
            Stage::Paused => ("play", "Resume reading", "Paused", Act::Resume),
        };
        let left = square(row.left());
        if icon_button(ui, left, id.with("toggle"), icon, name, true).clicked() {
            act = Some(toggle);
        }
        let right = square(row.right() - BUTTON);
        if icon_button(
            ui,
            right,
            id.with("stop"),
            "stop-square",
            "Stop reading",
            true,
        )
        .clicked()
        {
            act = Some(Act::Stop);
        }

        let speed = Rect::from_min_max(
            Pos2::new(right.left() - 4.0 - SPEED_WIDTH, row.top()),
            Pos2::new(right.left() - 4.0, row.bottom()),
        );
        let chosen = self.read_aloud_settings().speed;
        if let Some(speed) = speed_select(ui, speed, chosen, &mut self.open_menu) {
            act = Some(Act::Speed(speed));
        }

        let small = font(12.0, Weight::Medium);
        let said = widgets::text_width(ui, words, small.clone()).ceil();
        let text = Pos2::new(left.right() + 6.0, row.top());
        let mut end = speed.left() - 4.0;
        if let Some(away) = current.follow.away() {
            let label = 24.0 + widgets::text_width(ui, JUMP, small.clone()).ceil() + 8.0;
            // In a narrow window the arrow alone is left of it.
            let whole = end - label - 8.0 >= text.x + said;
            let width = if whole { label } else { BUTTON };
            let button = Rect::from_min_max(
                Pos2::new(end - width, row.top()),
                Pos2::new(end, row.bottom()),
            );
            if jump_button(ui, button, id.with("jump"), away, whole) {
                act = Some(Act::GoBack);
            }
            end = button.left() - 8.0;
        }
        let place = Rect::from_min_max(text, Pos2::new(end.max(text.x), row.bottom()));
        widgets::text_in(ui, place, words, small, theme::foreground());

        match (act, &mut self.read_aloud.current) {
            (Some(Act::Pause), Some(current)) => current.reading.pause(),
            (Some(Act::Resume), Some(current)) => current.reading.resume(),
            (Some(Act::GoBack), Some(current)) => {
                current.follow.go_back();
                ui.ctx().request_repaint();
            }
            (Some(Act::Speed(speed)), _) => self.set_read_aloud_speed(speed),
            (Some(Act::Stop), _) => self.read_aloud.stop(),
            _ => {}
        }
    }
}

/// `Badge variant="info"`: the arrow points to where the word went.
fn jump_button(ui: &mut Ui, rect: Rect, id: Id, away: Away, whole: bool) -> bool {
    let response = ui.interact(rect, id, Sense::click());
    widgets::name_button(&response, JUMP);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let strength = if response.hovered() { 0.24 } else { 0.16 };
    let fill = theme::alpha(theme::BLUE_500, strength);
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    let icon = match away {
        Away::Above => "arrow-up",
        Away::Below => "arrow-down",
    };
    let place = Rect::from_min_size(rect.min, Vec2::splat(BUTTON));
    theme::paint_icon(ui, icon, place, 12.0, theme::BLUE_400);
    if whole {
        let text = rect.with_min_x(rect.left() + 24.0);
        widgets::text_in(ui, text, JUMP, font(12.0, Weight::Medium), theme::BLUE_400);
    }
    show_focus(ui, &response, rect, 6);
    let response = if whole {
        response
    } else {
        response.on_hover_text(JUMP)
    };
    response.clicked()
}

fn speed_select(
    ui: &mut Ui,
    rect: Rect,
    chosen: f64,
    open_menu: &mut Option<String>,
) -> Option<f64> {
    const MENU: &str = "reading-speed";
    let response = ui.interact(rect, Id::new((MENU, ui.id())), Sense::click());
    let label = speed_label(chosen);
    widgets::name_select(&response, SPEED, &label);
    let open = open_menu.as_deref() == Some(MENU);
    if response.hovered() || open {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), theme::accent());
    }
    let arrow = Rect::from_min_max(Pos2::new(rect.right() - 20.0, rect.top()), rect.max);
    theme::paint_icon(ui, "chevron-down", arrow, 12.0, theme::muted_foreground());
    let small = font(12.0, Weight::Medium);
    let width = widgets::text_width(ui, &label, small.clone()).ceil();
    let text = Rect::from_min_max(Pos2::new(arrow.left() - 2.0 - width, rect.top()), arrow.max);
    widgets::text_in(ui, text, &label, small, theme::foreground());
    show_focus(ui, &response, rect, 6);
    let response = response.on_hover_text(SPEED);
    if response.clicked() {
        *open_menu = (!open).then(|| MENU.to_owned());
    }
    let labels = SPEEDS.map(speed_label);
    let entries: Vec<MenuEntry> = labels
        .iter()
        .zip(SPEEDS)
        .map(|(label, speed)| {
            MenuEntry::Item(MenuItem {
                selected: speed == chosen,
                ..MenuItem::new(label)
            })
        })
        .collect();
    let picked = widgets::menu_aligned(ui, open_menu, MENU, rect, true, true, &entries)?;
    Some(SPEEDS[picked])
}
