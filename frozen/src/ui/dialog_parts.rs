//! What the dialogs that link a machine and move a thread there are made of, beside
//! `settings_parts`: a line of small print, and a framed list to choose one thing in, each row with
//! what choosing it means (T3's `RadioGroup`, and its `Select`s whose items explain themselves).
//! The keyboard reaches each row.

use eframe::egui::{
    self, Color32, CornerRadius, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};

use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::{hairline, show_focus, wrapped};
use crate::ui::widgets;

const EDGE: f32 = 12.0;
const RADIO: f32 = 16.0;

pub(super) struct Row<'a> {
    pub icon: Option<&'a str>,
    pub title: &'a str,
    /// What choosing it means, or why it cannot be chosen.
    pub about: &'a str,
    /// What to know, said once it is chosen.
    pub warning: Option<&'a str>,
    pub on: bool,
    pub enabled: bool,
}

/// What a frame of the list ended with.
pub(super) struct Drawn {
    /// The row that was just chosen.
    pub chosen: Option<usize>,
    /// The first row that can be.
    pub first: Option<Id>,
}

/// Small print on lines of its own, when there is something to say.
pub(super) fn say(ui: &mut Ui, words: &str, color: Color32) {
    if words.is_empty() {
        return;
    }
    let width = ui.available_width();
    let at = ui.cursor().min + Vec2::new(0.0, 10.0);
    let height = 10.0 + wrapped(ui, at, words, 12.0, color, width);
    ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
}

/// The list under its `name`, as wide as the room there is.
pub(super) fn radio_rows(ui: &mut Ui, name: &str, rows: &[Row]) -> Drawn {
    let width = ui.available_width();
    let (title, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
    let line = Rect::from_min_size(title.min, Vec2::new(width, 16.0));
    let medium = font(12.0, Weight::Medium);
    widgets::text_in(ui, line, name, medium.clone(), theme::foreground());

    // Painted last, under the rows, whose height decides it.
    let backdrop = ui.painter().add(Shape::Noop);
    let start = ui.cursor().min;
    let mut drawn = Drawn {
        chosen: None,
        first: None,
    };
    for (index, row) in rows.iter().enumerate() {
        let fade = if row.enabled { 1.0 } else { 0.6 };
        let (muted, amber) = (theme::muted_foreground(), theme::warning_foreground());
        let room = width - EDGE - RADIO - 12.0 - EDGE;
        let small = font(12.0, Weight::Regular);
        let text = |text: &str, color| widgets::galley(ui, text, small.clone(), color, 16.5, room);
        let about = Some(row.about).filter(|about| !about.is_empty());
        let about = about.map(|about| text(about, muted));
        let warning = row
            .warning
            .filter(|_| row.on)
            .map(|words| text(words, amber));
        let under = [&about, &warning];
        let under: f32 = under.into_iter().flatten().map(|text| text.size().y).sum();
        let size = Vec2::new(width, 20.0 + 16.0 + under);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let sense = if row.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let enabled = row.enabled && ui.is_enabled();
        let response = ui.interact(rect, ui.id().with((name, index)), sense);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::RadioButton, enabled, row.on, row.title)
        });
        // A screen reader hears why a row cannot be chosen, and what a choice means.
        let explain = |node: &mut egui::accesskit::Node| node.set_description(row.about);
        ui.ctx().accesskit_node_builder(response.id, explain);
        if response.hovered() && enabled {
            let fill = theme::overlay(0.03);
            ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
        }
        if index > 0 {
            hairline(ui, rect.left() + 1.0, rect.right() - 1.0, rect.top());
        }
        let place = Rect::from_min_size(rect.min + Vec2::new(EDGE, 10.0), Vec2::splat(RADIO));
        radio(ui, place, row.on, fade);
        let mut at = Pos2::new(place.right() + 12.0, rect.top() + 10.0);
        let mut title = Rect::from_min_size(at, Vec2::new(room, 16.0));
        if let Some(icon) = row.icon {
            let place = Rect::from_min_size(title.min, Vec2::new(14.0, 16.0));
            theme::paint_icon(ui, icon, place, 14.0, theme::alpha(muted, fade));
            title.min.x += 20.0;
        }
        let color = theme::alpha(theme::foreground(), fade);
        widgets::text_in(ui, title, row.title, medium.clone(), color);
        at.y += 16.0;
        for (galley, color) in [(about, muted), (warning, amber)] {
            if let Some(galley) = galley {
                let height = galley.size().y;
                ui.painter().galley(at, galley, color);
                at.y += height;
            }
        }
        show_focus(ui, &response, rect.shrink(3.0), 8);
        if row.enabled && drawn.first.is_none() {
            drawn.first = Some(response.id);
        }
        if response.clicked() && enabled {
            drawn.chosen = Some(index);
            // Else the dialog gives the keyboard back to its first field.
            response.request_focus();
        }
    }
    let list = Rect::from_min_max(start, Pos2::new(start.x + width, ui.cursor().min.y));
    let (fill, edge) = (theme::overlay(0.02), Stroke::new(1.0, theme::input()));
    let radius = CornerRadius::same(10);
    let shape = egui::epaint::RectShape::new(list, radius, fill, edge, StrokeKind::Inside);
    ui.painter().set(backdrop, shape);
    drawn
}

fn radio(ui: &Ui, rect: Rect, on: bool, fade: f32) {
    let color = |color| theme::alpha(color, fade);
    let (fill, stroke) = if on {
        (color(theme::primary()), Stroke::NONE)
    } else {
        let surface = theme::alpha(theme::input(), 0.32 * fade);
        (surface, Stroke::new(1.0, color(theme::input())))
    };
    let radius = rect.width() / 2.0;
    ui.painter().circle(rect.center(), radius, fill, stroke);
    if on {
        let dot = color(theme::primary_foreground());
        ui.painter().circle_filled(rect.center(), 3.0, dot);
    }
}

#[cfg(test)]
pub(super) mod testing;
