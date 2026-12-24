//! What the Tools page and its dialogs draw with: their buttons, text, fields and dialog frame.

use eframe::egui::{
    self, CornerRadius, Id, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder,
    Vec2,
};

use crate::theme::{self, Weight, font};
use crate::ui::secret_field::forget_typing;
use crate::ui::widgets;

pub(super) const BUTTON: f32 = 28.0;
const FIELD: f32 = 32.0;
const FIELD_PAD: Vec2 = Vec2::new(11.0, 8.0);
/// The dialogs' padding, header text included.
const PAD: f32 = 24.0;
const FOOTER: f32 = 32.0;
const TITLE_LINE: f32 = 24.0;
/// The lines a dialog's title may take. A server's name, at most 48 characters, never needs more,
/// even in a window 400 points wide.
const TITLE_LINES: f32 = 5.0;

/// A child that draws in `rect` and takes no room; faded and inert when not `enabled`.
fn part(ui: &mut Ui, rect: Rect, id: impl egui::AsId, enabled: bool) -> Ui {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(id));
    if !enabled {
        child.disable();
    }
    child
}

/// An outline button, or a filled one when `primary`.
pub(super) fn button(
    ui: &mut Ui,
    rect: Rect,
    icon: Option<&str>,
    label: &str,
    primary: bool,
    enabled: bool,
) -> Response {
    let mut child = part(ui, rect, ("tools-button", label), enabled);
    if primary {
        return widgets::primary_button(&mut child, rect, "button", label, enabled);
    }
    let icon = icon.map(|name| (name, theme::foreground()));
    let corners = CornerRadius::same(theme::CONTROL_RADIUS);
    widgets::outline_button(&mut child, rect, "button", icon, label, corners)
}

pub(super) fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    icon: &str,
    name: &str,
    enabled: bool,
) -> Response {
    let mut child = part(ui, rect, ("tools-icon", name), enabled);
    let muted = theme::muted_foreground();
    widgets::icon_button(&mut child, rect, "icon", icon, 14.0, muted, name)
}

/// Wrapped text at `at`; returns its height.
pub(super) fn wrapped(
    ui: &Ui,
    at: Pos2,
    text: &str,
    size: f32,
    color: egui::Color32,
    width: f32,
) -> f32 {
    let line = widgets::line_height_for(size);
    let galley = widgets::galley(ui, text, font(size, Weight::Regular), color, line, width);
    let height = galley.size().y;
    ui.painter().galley(at, galley, color);
    height
}

/// A paragraph of a dialog, with the gap that follows it; returns its place.
pub(super) fn paragraph(
    ui: &mut Ui,
    text: &str,
    size: f32,
    color: egui::Color32,
    gap: f32,
) -> Rect {
    let width = ui.available_width();
    let line = widgets::line_height_for(size);
    let galley = widgets::galley(ui, text, font(size, Weight::Regular), color, line, width);
    let room = Vec2::new(width, galley.size().y + gap);
    let (rect, _) = ui.allocate_exact_size(room, Sense::hover());
    ui.painter().galley(rect.min, galley, color);
    rect
}

/// What is wrong with a field.
#[derive(Clone, Copy)]
pub(super) struct Fault {
    pub words: &'static str,
    /// It has just stopped a save: it comes into view.
    pub reveal: bool,
}

/// How a field shows, beside its text.
#[derive(Clone, Copy)]
pub(super) struct Look<'a> {
    pub placeholder: &'a str,
    /// Masked, and out of the undo history.
    pub secret: bool,
    pub invalid: bool,
    pub enabled: bool,
}

pub(super) const PLAIN: Look = Look {
    placeholder: "",
    secret: false,
    invalid: false,
    enabled: true,
};

fn field_frame(rect: Rect, invalid: bool) -> Shape {
    let border = if invalid {
        theme::error()
    } else {
        theme::input()
    };
    let stroke = Stroke::new(1.0, border);
    let radius = CornerRadius::same(10);
    let fill = theme::control_surface();
    egui::epaint::RectShape::new(rect, radius, fill, stroke, StrokeKind::Inside).into()
}

/// A one-line field in `rect`.
pub(super) fn field(ui: &mut Ui, rect: Rect, id: Id, text: &mut String, look: Look) -> Response {
    ui.painter().add(field_frame(rect, look.invalid));
    let inner = rect.shrink2(Vec2::new(FIELD_PAD.x, 1.0));
    let mut child = part(ui, inner, id, look.enabled);
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    let response = child.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .password(look.secret)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(font(14.0, Weight::Regular))
            .text_color(theme::foreground())
            .vertical_align(egui::Align::Center)
            .desired_width(inner.width())
            .min_size(Vec2::new(0.0, inner.height())),
    );
    if look.secret {
        forget_typing(ui.ctx(), id);
    }
    // Painted as the settings' fields do: egui's hint text renders lighter.
    if text.is_empty() {
        let regular = font(14.0, Weight::Regular);
        let muted = theme::muted_foreground();
        widgets::text_in(ui, inner, look.placeholder, regular, muted);
    }
    response
}

fn label(ui: &mut Ui, text: &str) {
    let room = Vec2::new(ui.available_width(), 26.0);
    let (rect, _) = ui.allocate_exact_size(room, Sense::hover());
    let line = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 20.0));
    let medium = font(14.0, Weight::Medium);
    widgets::text_in(ui, line, text, medium, theme::foreground());
}

/// `Field`: a label, a line to fill, and what is wrong with it.
pub(super) fn labelled(
    ui: &mut Ui,
    id: Id,
    name: &str,
    text: &mut String,
    problem: Option<Fault>,
    look: Look,
) -> Response {
    label(ui, name);
    let room = Vec2::new(ui.available_width(), FIELD);
    let (rect, _) = ui.allocate_exact_size(room, Sense::hover());
    let invalid = problem.is_some();
    let response = field(ui, rect, id, text, Look { invalid, ..look });
    fault(ui, problem);
    response
}

/// What is wrong with the field above, then the gap to the next.
pub(super) fn fault(ui: &mut Ui, problem: Option<Fault>) {
    if let Some(Fault { words, reveal }) = problem {
        ui.add_space(6.0);
        let rect = paragraph(ui, words, 12.0, theme::error_foreground(), 0.0);
        if reveal {
            // With its field and label, which stand above.
            let above = Vec2::new(0.0, 6.0 + FIELD + 26.0);
            ui.scroll_to_rect(Rect::from_min_max(rect.min - above, rect.max), None);
        }
    }
    ui.add_space(16.0);
}

/// `Textarea rows={3}`: a labelled field that grows with its lines.
pub(super) fn labelled_lines(ui: &mut Ui, id: Id, name: &str, text: &mut String, enabled: bool) {
    label(ui, name);
    let backdrop = ui.painter().add(Shape::Noop);
    let origin = ui.cursor().min;
    let width = ui.available_width();
    let inner = Rect::from_min_size(
        origin + FIELD_PAD,
        Vec2::new(width - 2.0 * FIELD_PAD.x, f32::INFINITY),
    );
    let mut child = part(ui, inner, id, enabled);
    let response = child.add(
        egui::TextEdit::multiline(text)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(font(14.0, Weight::Regular))
            .text_color(theme::foreground())
            .desired_width(inner.width())
            .desired_rows(3),
    );
    let height = response.rect.height() + 2.0 * FIELD_PAD.y;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    ui.painter().set(backdrop, field_frame(rect, false));
    ui.add_space(16.0);
}

/// A line of `height` with text at its start, whose end is left to the caller.
pub(super) fn heading_line(ui: &mut Ui, text: &str, height: f32) -> Rect {
    let room = Vec2::new(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(room, Sense::hover());
    let medium = font(14.0, Weight::Medium);
    widgets::text_in(ui, rect, text, medium, theme::foreground());
    rect
}

/// `Checkbox` and its label; returns whether it was clicked. That of the git dialog is its own.
pub(super) fn checkbox(ui: &mut Ui, rect: Rect, name: &str, on: bool, enabled: bool) -> bool {
    let child = part(ui, rect, ("tools-checkbox", name), enabled);
    let response = child.interact(rect, child.id().with("checkbox"), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, on, name));
    let slot = Rect::from_min_size(rect.min, Vec2::new(16.0, rect.height()));
    let tick = Rect::from_center_size(slot.center(), Vec2::splat(16.0));
    let (fill, stroke) = if on {
        (theme::primary(), Stroke::NONE)
    } else {
        let surface = theme::alpha(theme::input(), 0.32);
        (surface, Stroke::new(1.0, theme::input()))
    };
    let radius = CornerRadius::same(4);
    child
        .painter()
        .rect(tick, radius, fill, stroke, StrokeKind::Inside);
    if on {
        let color = theme::primary_foreground();
        theme::paint_icon(&child, "check", tick.shrink(2.0), 12.0, color);
    }
    let text = Rect::from_min_max(Pos2::new(tick.right() + 8.0, rect.top()), rect.max);
    let regular = font(14.0, Weight::Regular);
    widgets::text_in(&child, text, name, regular, theme::foreground());
    response.clicked()
}

/// What a dialog says above its content.
pub(super) struct Heading<'a> {
    pub title: &'a str,
    pub description: &'a str,
    /// Its cross can be used.
    pub closes: bool,
}

/// Which part of a dialog is being drawn.
pub(super) enum Part {
    /// In a layout of the content's width.
    Content,
    /// On a line at the bottom.
    Footer(Rect),
}

/// A dialog over `screen`, as wide as `width` and the window let it be, that scrolls when its
/// content is higher than the window. Returns whether its cross was clicked.
pub(super) fn dialog(
    ui: &mut Ui,
    screen: Rect,
    width: f32,
    heading: &Heading,
    footer: bool,
    mut draw: impl FnMut(&mut Ui, Part),
) -> bool {
    let id = ui.id().with("tools-dialog");
    let mut closed = false;
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min);
    area.show(ui.ctx(), |ui| {
        // The backdrop swallows clicks: the page behind stays inert, and nothing typed is lost to
        // a click beside the dialog.
        let (backdrop, _) = ui.allocate_exact_size(screen.size(), Sense::click());
        let veil = theme::alpha(theme::background(), 200.0 / 255.0);
        ui.painter().rect_filled(backdrop, 0.0, veil);

        let width = width.min(screen.width() - 32.0);
        let inner = width - 2.0 * PAD;
        let muted = theme::muted_foreground();
        let regular = font(14.0, Weight::Regular);
        let about = widgets::galley(ui, heading.description, regular, muted, 20.0, inner);
        // Whole, on as many lines as it needs: two long names may differ by their end alone. Only
        // an agent's own server may have a name longer than these.
        let (bold, color) = (font(18.0, Weight::SemiBold), theme::foreground());
        let title = widgets::galley(ui, heading.title, bold, color, TITLE_LINE, inner - 28.0);
        let titled = title.size().y.min(TITLE_LINES * TITLE_LINE);
        let above = PAD + titled + 4.0;
        let header = if heading.description.is_empty() {
            above + 12.0
        } else {
            above + about.size().y + 20.0
        };
        let bottom = if footer {
            16.0 + FOOTER + PAD
        } else {
            PAD - 8.0
        };
        // The content's height is known once it is drawn: another pass places it before it shows.
        let height_id = id.with(("height", heading.title));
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
        let place = Rect::from_min_size(
            Pos2::new(left, frame.top() + PAD - 2.0),
            Vec2::new(inner - 28.0, titled),
        );
        if title.size().y > titled {
            ui.interact(place, id.with("title"), Sense::hover())
                .on_hover_text(heading.title);
        }
        ui.painter()
            .with_clip_rect(place)
            .galley(place.min, title, color);
        let under = Pos2::new(left, frame.top() + above);
        ui.painter().galley(under, about, muted);
        let cross = Rect::from_min_size(
            Pos2::new(frame.right() - 41.0, frame.top() + 9.0),
            Vec2::splat(32.0),
        );
        closed = icon_button(ui, cross, "x", "Close", heading.closes).clicked();

        let content = Rect::from_min_size(
            Pos2::new(left, frame.top() + header),
            Vec2::new(inner, shown),
        );
        // The scroll bar stands in the padding, beside the fields.
        let scrolled = Rect::from_min_max(content.min, content.max + Vec2::new(PAD - 6.0, 0.0));
        let mut child = part(ui, scrolled, "tools-dialog-content", true);
        // The fields' borders stand on the edge.
        child.set_clip_rect(content.expand2(Vec2::new(PAD - 2.0, 1.0)));
        let drawn = egui::ScrollArea::vertical()
            .id_salt("tools-dialog-scroll")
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
        if footer {
            let line = Rect::from_min_size(
                Pos2::new(left, content.bottom() + 16.0),
                Vec2::new(inner, FOOTER),
            );
            draw(ui, Part::Footer(line));
        }
    });
    closed
}
