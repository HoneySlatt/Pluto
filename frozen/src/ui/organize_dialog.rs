//! The frame of the dialogs of groups and tags (`DialogPopup`): a title with its icon, content
//! that scrolls when the window is too short for it, and a line of buttons.

use eframe::egui::{self, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::theme::{self, Weight, font};
use crate::ui::action_editor::{Kind, footer_button, footer_rect};
use crate::ui::settings_parts::show_focus;
use crate::ui::widgets;

/// Around the content (`p-6`, and the border).
const PAD: f32 = 25.0;
/// Between two blocks of the content.
pub(crate) const SPACE: f32 = 16.0;
pub(crate) const FIELD: f32 = 32.0;

pub(crate) struct Frame<'a> {
    pub title: &'a str,
    /// A Lucide name.
    pub icon: &'a str,
    pub description: &'a str,
    pub width: f32,
    /// False while the server is asked: the dialog waits for its answer.
    pub closes: bool,
}

/// Which part of a dialog is being drawn.
pub(crate) enum Part {
    /// In a layout of the content's width.
    Content,
    /// The line of buttons.
    Footer(Rect),
}

impl Frame<'_> {
    /// Draws the dialog over the window. Returns whether its cross or Escape closes it.
    pub(crate) fn show(&self, ui: &mut Ui, mut draw: impl FnMut(&mut Ui, Part)) -> bool {
        let screen = ui.ctx().content_rect();
        let id = ui.id().with("organize-dialog");
        let mut closed = false;
        let area = egui::Area::new(id)
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min);
        area.show(ui.ctx(), |ui| {
            // The backdrop swallows clicks: the page behind stays inert, and nothing typed is
            // lost to a click beside the dialog.
            let (backdrop, _) = widgets::dialog_backdrop(ui, screen.size());
            let veil = theme::alpha(theme::background(), 200.0 / 255.0);
            ui.painter().rect_filled(backdrop, 0.0, veil);

            let width = self.width.min(screen.width() - 32.0);
            let inner = width - 2.0 * PAD;
            let muted = theme::muted_foreground();
            let about_font = font(14.0, Weight::Regular);
            let about = widgets::galley(ui, self.description, about_font, muted, 20.0, inner);
            let above = PAD + 20.0;
            let header = if self.description.is_empty() {
                above + SPACE
            } else {
                above + 8.0 + about.size().y + SPACE
            };
            let bottom = 20.0 + FIELD + 17.0;
            // The content's height is known once it is drawn: another pass places it before it
            // shows.
            let height_id = id.with(("height", self.title));
            let known: f32 = ui.data(|data| data.get_temp(height_id)).unwrap_or(0.0);
            let room = (screen.height() - 48.0 - header - bottom).max(80.0);
            let shown = known.min(room);
            let size = Vec2::new(width, header + shown + bottom);
            let frame = Rect::from_center_size(screen.center(), size);
            let frame = Rect::from_min_size(frame.min.round(), size);
            ui.painter().rect(
                frame,
                CornerRadius::same(18),
                theme::shade(12),
                Stroke::new(1.0, theme::input()),
                StrokeKind::Inside,
            );
            let left = frame.left() + PAD;
            let title = Rect::from_min_size(
                Pos2::new(left, frame.top() + PAD),
                Vec2::new(inner - 28.0, 20.0),
            );
            let icon = Rect::from_min_size(title.min + Vec2::new(0.0, 2.0), Vec2::splat(16.0));
            crate::ui::lucide::paint(ui, icon, self.icon, theme::foreground());
            widgets::text_in(
                ui,
                Rect::from_min_max(title.min + Vec2::new(24.0, 0.0), title.max),
                self.title,
                font(20.0, Weight::SemiBold),
                theme::foreground(),
            );
            let under = Pos2::new(left, title.bottom() + 8.0);
            ui.painter().galley(under, about, muted);
            let cross = Rect::from_min_size(
                Pos2::new(frame.right() - 41.0, frame.top() + 9.0),
                Vec2::splat(32.0),
            );
            let crossed = widgets::icon_button(ui, cross, "close", "x", 16.0, muted, "Close");
            let escaped = ui.input(|input| input.key_pressed(egui::Key::Escape));
            closed = self.closes && (crossed.clicked() || escaped);

            let content = Rect::from_min_size(
                Pos2::new(left, frame.top() + header),
                Vec2::new(inner, shown),
            );
            // The scroll bar stands in the padding, beside the fields.
            let scrolled = Rect::from_min_max(content.min, content.max + Vec2::new(PAD - 6.0, 0.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(scrolled));
            // The fields' borders stand on the edge.
            child.set_clip_rect(content.expand2(Vec2::new(PAD - 2.0, 1.0)));
            let drawn = egui::ScrollArea::vertical()
                .id_salt("organize-dialog-scroll")
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    ui.set_max_width(inner);
                    draw(ui, Part::Content);
                });
            let height = drawn.content_size.y;
            if (height - known).abs() > 0.5 {
                ui.data_mut(|data| data.insert_temp(height_id, height));
                ui.ctx().request_discard("the dialog's height is known");
            }
            let line = Rect::from_min_size(
                Pos2::new(left, content.bottom() + 20.0),
                Vec2::new(inner, FIELD),
            );
            draw(ui, Part::Footer(line));
        });
        closed
    }
}

/// What was clicked in a dialog's footer.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Footer {
    Cancel,
    Submit,
}

/// Cancel, then `submit` at the right; `cancels` and `submits` tell which can be used.
pub(crate) fn footer(
    ui: &mut Ui,
    line: Rect,
    submit: &str,
    cancels: bool,
    submits: bool,
) -> Option<Footer> {
    let mut button = |right: f32, label: &str, kind: Kind, enabled: bool| {
        let rect = footer_rect(ui, right, line.top(), label);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        if !enabled {
            child.disable();
            child.set_opacity(0.64);
        }
        (
            footer_button(&child, rect, label, kind) && enabled,
            rect.left(),
        )
    };
    let (submitted, left) = button(line.right(), submit, Kind::Primary, submits);
    let (cancelled, _) = button(left - 8.0, "Cancel", Kind::Outline, cancels);
    match (submitted, cancelled) {
        (true, _) => Some(Footer::Submit),
        (_, true) => Some(Footer::Cancel),
        _ => None,
    }
}

/// A block of the content's width, in a layout that goes down.
pub(crate) fn block(ui: &mut Ui, height: f32) -> Rect {
    let size = Vec2::new(ui.available_width(), height);
    ui.allocate_exact_size(size, Sense::hover()).0
}

/// A field's name, 14px medium, and the room under it.
pub(crate) fn label(ui: &mut Ui, text: &str) -> Rect {
    let line = block(ui, 24.0);
    let color = theme::foreground();
    let name = Rect::from_min_size(line.min, Vec2::new(line.width(), 16.0));
    widgets::text_in(ui, name, text, font(14.0, Weight::Medium), color);
    line
}

/// A row to pick from (`h-9 rounded-md hover:bg-accent`).
pub(crate) fn choice(ui: &mut Ui, salt: impl egui::AsIdSalt, name: &str) -> (Rect, egui::Response) {
    let rect = block(ui, 36.0);
    let response = ui.interact(rect, ui.id().with(salt), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name));
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), theme::accent());
    }
    show_focus(ui, &response, rect.shrink(1.0), 7);
    (rect, response)
}
