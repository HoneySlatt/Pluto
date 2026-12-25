//! What the Connections and Diagnostics pages draw with: a page of cards from the top down, their
//! buttons and lines, and the dialogs that open over them.

use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Color32, CornerRadius, FontId, Galley, Id, Key, Modifiers, Pos2, Rect, Response, Sense,
    Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};

use crate::theme::{self, Weight, font};
use crate::ui::action_editor::{Kind, footer_button, footer_rect};
use crate::ui::settings::{card_border, card_fill, row_divider};
use crate::ui::widgets;

/// Between a card's edge and its content.
pub(super) const PAD: f32 = 16.0;
pub(super) const BUTTON: f32 = 24.0;
const DIALOG_PAD: f32 = 24.0;

/// A page of cards, drawn from the top down.
pub(super) struct Sheet {
    pub left: f32,
    pub width: f32,
    pub y: f32,
    /// The next row of the card is its first.
    first: bool,
}

impl Sheet {
    pub fn new(left: f32, top: f32, width: f32) -> Self {
        Self {
            left,
            width,
            y: top,
            first: true,
        }
    }

    /// A section's title. Returns where its actions, `actions` wide, end: on the title's line, or
    /// under it when they have no room there.
    pub fn heading(&mut self, ui: &Ui, title: &str, actions: f32) -> Pos2 {
        let regular = font(14.0, Weight::Regular);
        let words = widgets::text_width(ui, title, regular.clone());
        let line = Rect::from_min_size(
            Pos2::new(self.left + PAD, self.y),
            Vec2::new(self.width - PAD, 28.0),
        );
        let color = theme::alpha(theme::foreground(), 0.7);
        let id = ui.id().with(("sheet-title", title));
        told(ui, line, id, title, regular, color, None);
        let under = actions > 0.0 && words + 2.0 * PAD + actions > self.width;
        let top = if under { self.y + 32.0 } else { self.y };
        self.y = top + 38.0;
        Pos2::new(self.left + self.width, top)
    }

    /// A card around what `rows` draws, and the gap under it. Returns the card.
    pub fn card(&mut self, ui: &mut Ui, rows: impl FnOnce(&mut Self, &mut Ui)) -> Rect {
        // Painted last, under the rows, whose height decides it.
        let backdrop = ui.painter().add(Shape::Noop);
        let top = self.y;
        self.y += 1.0;
        self.first = true;
        rows(self, ui);
        let card = Rect::from_min_max(
            Pos2::new(self.left, top),
            Pos2::new(self.left + self.width, self.y + 1.0),
        );
        let stroke = Stroke::new(1.0, card_border());
        let radius = CornerRadius::same(14);
        let shape =
            egui::epaint::RectShape::new(card, radius, card_fill(), stroke, StrokeKind::Inside);
        ui.painter().set(backdrop, shape);
        self.y = card.bottom() + 32.0;
        card
    }

    /// The hairline above every row but a card's first.
    pub fn divide(&mut self, ui: &Ui) {
        if !std::mem::take(&mut self.first) {
            hairline(ui, self.left + 1.0, self.left + self.width - 1.0, self.y);
            self.y += 1.0;
        }
    }

    /// A row that says `text` in small print, with a sign before it when something is wrong.
    pub fn say(&mut self, ui: &Ui, tone: Tone, text: &str) {
        self.divide(ui);
        let color = match tone {
            Tone::Quiet => theme::muted_foreground(),
            Tone::Warning => theme::warning_foreground(),
            Tone::Error => theme::error_foreground(),
        };
        let mut left = self.left + PAD;
        if tone != Tone::Quiet {
            let sign = Rect::from_min_size(Pos2::new(left, self.y + 12.0), Vec2::splat(16.0));
            theme::paint_icon(ui, "triangle-alert", sign, 14.0, color);
            left += 22.0;
        }
        let width = self.left + self.width - PAD - left;
        let at = Pos2::new(left, self.y + 12.0);
        self.y += 24.0 + wrapped(ui, at, text, 12.0, color, width);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tone {
    Quiet,
    Warning,
    Error,
}

pub(super) fn hairline(ui: &Ui, left: f32, right: f32, y: f32) {
    let line = Rect::from_min_max(Pos2::new(left, y), Pos2::new(right, y + 1.0));
    ui.painter().rect_filled(line, 0.0, row_divider());
}

/// Wrapped text at `at`, that a screen reader reads too; returns its height.
pub(super) fn wrapped(ui: &Ui, at: Pos2, text: &str, size: f32, color: Color32, width: f32) -> f32 {
    let line = widgets::line_height_for(size);
    let laid = widgets::galley(ui, text, font(size, Weight::Regular), color, line, width);
    paint_text(ui, at, laid, text).rect.height()
}

/// `text` wrapped on `rows` lines at most, its end cut: what a server says may be of any length.
pub(super) fn clamped(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    line: f32,
    width: f32,
    rows: usize,
) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.append(text, 0.0, widgets::format(font, color, line));
    job.wrap = TextWrapping {
        max_width: width.max(1.0),
        max_rows: rows,
        overflow_character: Some('\u{2026}'),
        ..TextWrapping::default()
    };
    widgets::center_rows(ui.fonts_mut(|fonts| fonts.layout_job(job)))
}

/// Paints `text` as it was `laid` out. A screen reader reads it whole, and a tip has it when it is
/// cut.
pub(super) fn paint_text(ui: &Ui, at: Pos2, laid: Arc<Galley>, text: &str) -> Response {
    let (place, cut) = (Rect::from_min_size(at, laid.size()), laid.elided);
    // It has its own colors.
    ui.painter().galley(at, laid, Color32::PLACEHOLDER);
    let painted = ui.interact(place, ui.id().with(("painted", text)), Sense::hover());
    painted.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
    if cut {
        painted.on_hover_text(text)
    } else {
        painted
    }
}

/// Shows the control at `rect` that has the keyboard, by a ring around it (`focus-visible:ring-2`).
pub(super) fn show_focus(ui: &Ui, response: &Response, rect: Rect, radius: u8) {
    if response.has_focus() {
        ring(ui, rect, radius);
    }
}

/// Scrolls as little as it takes to have `rect` in view, at once: the keyboard may go on.
pub(super) fn bring(ui: &Ui, rect: Rect) {
    ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
}

/// Draws the content of a part that scrolls, which shows in `view`, and brings into view the control
/// that the keyboard has just come to. A part may scroll within another: both follow.
pub(super) fn follow_keyboard<R>(ui: &mut Ui, view: Rect, draw: impl FnOnce(&mut Ui) -> R) -> R {
    let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
    let before = ctx.viewport(|viewport| viewport.this_pass.widgets.get_layer(layer).count());
    let result = draw(ui);
    let focused = ctx.memory(|memory| memory.focused());
    let control = focused.and_then(|id| ctx.read_response(id));
    // The pointer comes to a control where it is: it does not make it move.
    let pointed = ctx.input(|i| i.pointer.any_down() || i.pointer.any_released());
    let Some(control) = control.filter(|control| control.gained_focus() && !pointed) else {
        return result;
    };
    let own = ctx.viewport(|viewport| {
        let mut drawn = viewport.this_pass.widgets.get_layer(layer).skip(before);
        drawn.any(|widget| widget.id == control.id)
    });
    if !own {
        return result;
    }
    // Where a part within this one leaves the control, once it has scrolled in this very pass.
    let (left_at, pass) = (Id::new("keyboard-left-at"), ctx.cumulative_pass_nr());
    let left: Option<(u64, Rect)> = ctx.data(|data| data.get_temp(left_at));
    let place = left.filter(|(when, _)| *when == pass);
    let place = place.map_or(control.rect, |(_, place)| place);
    bring(ui, place);
    let place = place.translate(shift_into(place, view));
    ctx.data_mut(|data| data.insert_temp(left_at, (pass, place)));
    result
}

/// The least move that puts `rect` in `view`, or its start when it is larger.
fn shift_into(rect: Rect, view: Rect) -> Vec2 {
    let before = (rect.max - view.max).max(Vec2::ZERO);
    let start = rect.min - before;
    -before + (view.min - start).max(Vec2::ZERO)
}

pub(super) fn ring(ui: &Ui, rect: Rect, radius: u8) {
    let stroke = Stroke::new(2.0, theme::primary());
    let radius = CornerRadius::same(radius);
    ui.painter()
        .rect_stroke(rect.expand(1.0), radius, stroke, StrokeKind::Outside);
}

/// One line of `text`, whole in a tip when it is cut, or `tip` in any case.
pub(super) fn told(
    ui: &Ui,
    rect: Rect,
    id: Id,
    text: &str,
    font: FontId,
    color: Color32,
    tip: Option<&str>,
) -> f32 {
    let whole = widgets::text_width(ui, text, font.clone());
    let width = widgets::text_in(ui, rect, text, font, color);
    let cut = whole > rect.width();
    if let Some(tip) = tip.or(cut.then_some(text)) {
        let place = Rect::from_min_size(rect.min, Vec2::new(width, rect.height()));
        ui.interact(place, id, Sense::hover()).on_hover_text(tip);
    }
    width
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Look {
    Outline,
    Primary,
    /// `destructive-outline`.
    Danger,
    /// Text alone (`InlineButton`).
    Plain,
}

/// A small button (`size="xs"`), which says `name` to a screen reader.
pub(super) struct Button<'a> {
    pub label: &'a str,
    pub name: &'a str,
    pub icon: Option<&'a str>,
    pub look: Look,
    pub enabled: bool,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str, look: Look) -> Self {
        Self {
            label,
            name: label,
            icon: None,
            look,
            enabled: true,
        }
    }

    pub fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }

    pub fn icon(self, icon: &'a str) -> Self {
        Self {
            icon: Some(icon),
            ..self
        }
    }

    pub fn named(self, name: &'a str) -> Self {
        Self { name, ..self }
    }

    pub fn width(&self, ui: &Ui) -> f32 {
        let icon = if self.icon.is_some() { 18.0 } else { 0.0 };
        let words = widgets::text_width(ui, self.label, font(12.0, Weight::Medium));
        (words + icon + 16.0).ceil()
    }

    pub fn show(&self, ui: &Ui, left_top: Pos2, id: Id) -> Response {
        let rect = Rect::from_min_size(left_top, Vec2::new(self.width(ui), BUTTON));
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(rect, id, sense);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, self.enabled, self.name)
        });
        let hovered = response.hovered() && self.enabled;
        let faded = |color| theme::alpha(color, if self.enabled { 1.0 } else { 0.5 });
        let color = match self.look {
            Look::Primary => theme::primary_foreground(),
            Look::Danger => theme::error_foreground(),
            Look::Plain if !hovered => theme::muted_foreground(),
            Look::Outline | Look::Plain => theme::foreground(),
        };
        let fill = match (self.look, hovered) {
            (Look::Primary, false) => theme::primary(),
            (Look::Primary, true) => theme::primary_hover(),
            (Look::Danger, true) => theme::alpha(theme::error(), 0.1),
            (Look::Plain, false) => Color32::TRANSPARENT,
            (_, true) => theme::overlay(0.06),
            (_, false) => theme::control_surface(),
        };
        let edge = match self.look {
            Look::Outline => theme::input(),
            Look::Danger => theme::alpha(theme::error(), 0.4),
            Look::Primary | Look::Plain => Color32::TRANSPARENT,
        };
        let radius = CornerRadius::same(theme::CONTROL_RADIUS);
        let stroke = Stroke::new(1.0, faded(edge));
        ui.painter()
            .rect(rect, radius, faded(fill), stroke, StrokeKind::Inside);
        let mut left = rect.left() + 8.0;
        if let Some(icon) = self.icon {
            let place = Rect::from_min_size(Pos2::new(left, rect.top()), Vec2::new(12.0, BUTTON));
            theme::paint_icon(ui, icon, place, 12.0, faded(color));
            left += 18.0;
        }
        let words = Rect::from_min_max(Pos2::new(left, rect.top()), rect.max);
        widgets::text_in(
            ui,
            words,
            self.label,
            font(12.0, Weight::Medium),
            faded(color),
        );
        show_focus(ui, &response, rect, theme::CONTROL_RADIUS);
        response
    }
}

/// An icon to click, named by its tip; faded and inert when not `enabled`.
pub(super) fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    icon: &str,
    name: &str,
    enabled: bool,
) -> Response {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(id));
    if !enabled {
        child.disable();
    }
    let muted = theme::muted_foreground();
    let response = widgets::icon_button(&mut child, rect, "icon", icon, 14.0, muted, name);
    show_focus(ui, &response, rect, theme::CONTROL_RADIUS);
    response
}

/// What a dialog says of itself.
pub(super) struct Heading<'a> {
    pub title: &'a str,
    pub about: &'a str,
    /// It can be closed now.
    pub closes: bool,
}

/// What a dialog's last frame asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Said {
    Close,
    Go,
}

/// A dialog's button that does what it is about.
pub(super) struct Go<'a> {
    pub label: &'a str,
    pub enabled: bool,
    /// It ends something.
    pub danger: bool,
}

/// A button of a dialog's footer: `footer_button` with a name for a screen reader and a ring when
/// it has the keyboard. Returns its id and whether it was clicked.
fn footer(ui: &Ui, rect: Rect, label: &str, kind: Kind) -> (Id, bool) {
    let clicked = footer_button(ui, rect, label, kind);
    let id = ui.id().with(("action-footer", label));
    if let Some(response) = ui.ctx().read_response(id) {
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        if response.has_focus() {
            ring(ui, rect, 8);
        }
    }
    (id, clicked)
}

/// A dialog over `screen`, as wide as `width` and the window let it be, whose `content` scrolls
/// when it is higher than the window. The page behind stays inert, and a click beside the dialog
/// does not close it.
///
/// The keyboard begins at the content's first control, whose id `content` returns, or else at
/// "Cancel", and stays in the dialog until it closes.
pub(super) fn dialog(
    ui: &mut Ui,
    screen: Rect,
    width: f32,
    heading: &Heading,
    go: &Go,
    content: impl FnOnce(&mut Ui) -> Option<Id>,
) -> Option<Said> {
    let id = ui.id().with(("settings-dialog", heading.title));
    let mut said = None;
    let area = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min);
    area.show(ui.ctx(), |ui| {
        let layer = ui.layer_id();
        // What stands behind can neither take the keyboard nor answer it.
        let (backdrop, _) = widgets::dialog_backdrop(ui, screen.size());
        let veil = theme::alpha(theme::background(), 200.0 / 255.0);
        ui.painter().rect_filled(backdrop, 0.0, veil);

        let width = width.min(screen.width() - 32.0);
        let inner = width - 2.0 * DIALOG_PAD;
        let (bold, regular) = (font(18.0, Weight::SemiBold), font(14.0, Weight::Regular));
        let (color, muted) = (theme::foreground(), theme::muted_foreground());
        let title = widgets::galley(ui, heading.title, bold, color, 24.0, inner - 28.0);
        let about = widgets::galley(ui, heading.about, regular, muted, 20.0, inner);
        let header = DIALOG_PAD + title.size().y + 4.0 + about.size().y;
        // "Cancel" goes under the other button where a narrow window has no room beside it.
        let wide = |label| footer_rect(ui, 0.0, 0.0, label).width();
        let under = if wide(go.label) + 8.0 + wide("Cancel") > inner {
            40.0
        } else {
            0.0
        };
        let bottom = 20.0 + 32.0 + under + DIALOG_PAD;
        // The content's height is known once it is drawn: another pass places it before it shows.
        let height_id = id.with("height");
        let known: f32 = ui.data(|data| data.get_temp(height_id)).unwrap_or(0.0);
        let shown = known.min((screen.height() - 48.0 - header - bottom).max(80.0));
        let size = Vec2::new(width, header + shown + bottom);
        let corner = Rect::from_center_size(screen.center(), size).min.round();
        let frame = Rect::from_min_size(corner, size);
        let edge = Stroke::new(1.0, theme::input());
        let radius = CornerRadius::same(18);
        ui.painter()
            .rect(frame, radius, theme::shade(12), edge, StrokeKind::Inside);
        let left = frame.left() + DIALOG_PAD;
        let mut at = Pos2::new(left, frame.top() + DIALOG_PAD - 2.0);
        for (laid, text) in [(title, heading.title), (about, heading.about)] {
            at.y += paint_text(ui, at, laid, text).rect.height() + 4.0;
        }

        let place = Rect::from_min_size(
            Pos2::new(left, frame.top() + header),
            Vec2::new(inner, shown),
        );
        // The scroll bar stands in the padding, beside the content.
        let scrolled = Rect::from_min_max(place.min, place.max + Vec2::new(18.0, 0.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(scrolled).id_salt("content"));
        child.set_clip_rect(place.expand2(Vec2::new(22.0, 1.0)));
        let drawn = egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.set_max_width(inner);
                follow_keyboard(ui, place, content)
            });
        let height = drawn.content_size.y;
        if (height - known).abs() > 0.5 {
            ui.data_mut(|data| data.insert_temp(height_id, height));
            ui.ctx().request_discard("the dialog's height is known");
        }

        // Drawn in the order that Tab follows, the button that ends nothing first.
        let (right, top) = (left + inner, place.bottom() + 20.0);
        let accept = footer_rect(ui, right, top, go.label);
        let end = if under > 0.0 {
            right
        } else {
            accept.left() - 8.0
        };
        let cancel = footer_rect(ui, end, top + under, "Cancel");
        let mut faded = ui.new_child(UiBuilder::new().id_salt("cancel"));
        if !heading.closes {
            faded.disable();
        }
        let (cancel, closes) = footer(&faded, cancel, "Cancel", Kind::Outline);
        let kind = if go.danger {
            Kind::DestructiveFill
        } else {
            Kind::Primary
        };
        let mut faded = ui.new_child(UiBuilder::new().id_salt("accept"));
        if !go.enabled {
            faded.disable();
        }
        if footer(&faded, accept, go.label, kind).1 {
            said = Some(Said::Go);
        }
        let cross = Rect::from_min_size(
            Pos2::new(frame.right() - 41.0, frame.top() + 9.0),
            Vec2::splat(32.0),
        );
        let crossed = icon_button(ui, cross, id.with("close"), "x", "Close", heading.closes);
        if closes || crossed.clicked() {
            said = Some(Said::Close);
        }

        let focused = ui.memory(|memory| memory.focused());
        let focused = focused.and_then(|id| ui.ctx().read_response(id));
        let here = focused.is_some_and(|control| control.layer_id == layer);
        // Tab leaves the last control for the first, which takes the keyboard as the next frame
        // is drawn.
        let leaving = ui.input(|i| i.key_pressed(Key::Tab));
        if !here && !leaving && heading.closes {
            let first = drawn.inner.unwrap_or(cancel);
            ui.memory_mut(|memory| memory.request_focus(first));
        }
    });
    let escape = |i: &mut egui::InputState| i.consume_key(Modifiers::NONE, Key::Escape);
    if ui.input_mut(escape) && heading.closes {
        said = Some(Said::Close);
    }
    said
}

/// `AlertDialog`: asks before what cannot be taken back.
pub(super) fn confirm(
    ui: &mut Ui,
    screen: Rect,
    title: &str,
    about: &str,
    label: &str,
) -> Option<Said> {
    let heading = Heading {
        title,
        about,
        closes: true,
    };
    let go = Go {
        label,
        enabled: true,
        danger: true,
    };
    dialog(ui, screen, 448.0, &heading, &go, |_| None)
}

#[cfg(test)]
pub(super) mod testing;
