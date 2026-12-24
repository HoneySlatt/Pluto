//! What the page's two dialogs draw with: their frame, and a form's lines from the top down, each
//! as wide as the dialog. Every control has a name for a screen reader and a ring when it has the
//! keyboard.

use std::sync::Arc;

use eframe::egui::accesskit::{Live, Node};
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Id, Key, LayerId, Modifiers, Order, Pos2, Rect, Response,
    Sense, Stroke, StrokeKind, TextBuffer, Ui, UiBuilder, Vec2, WidgetInfo, WidgetType,
};

use crate::theme::{self, Weight, font};
use crate::ui::action_editor::{Kind, footer_button, footer_rect};
use crate::ui::secret_field::forget_undo;
use crate::ui::settings_parts::{bring, clamped, icon_button, paint_text, show_focus, wrapped};
use crate::ui::widgets;

const PAD: f32 = 24.0;
/// Of a field, a trigger and a dialog's button.
pub(super) const CONTROL: f32 = 32.0;
/// Between two fields.
pub(super) const GAP: f32 = 20.0;
/// Two fields stand side by side from this width.
const PAIRED: f32 = 420.0;
/// The highest a read-only text is before it scrolls (`max-h-64`).
const TEXT_MAX: f32 = 256.0;
/// Of what is said above a dialog's buttons, which stay in the window.
const WARNING_LINES: usize = 8;

pub(super) struct Dialog<'a> {
    pub id: &'static str,
    /// What the content shows. It is read from its top as the dialog opens and as this changes.
    pub page: &'a str,
    pub title: &'a str,
    pub about: &'a str,
    pub width: f32,
    /// It can be closed now.
    pub closes: bool,
    /// What it opened is over it, and has the keyboard.
    pub covered: bool,
    /// What to know before going on, then what went wrong: said above the buttons, always in view.
    pub notice: Option<&'a str>,
    pub problem: Option<&'a str>,
    /// From left to right, the last being what the dialog is for: their words, and whether each can
    /// be used now.
    pub buttons: [(&'a str, bool); 2],
}

/// What a dialog's last frame asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Said {
    Close,
    /// By its place among `Dialog::buttons`.
    Button(usize),
}

impl Dialog<'_> {
    /// Draws the dialog over `screen`; its `content` scrolls when it is higher than the window.
    /// The page behind stays inert, and a click beside the dialog does not close it.
    ///
    /// The keyboard begins at the control whose id `content` returns, or else at the first button,
    /// and stays in the dialog until it closes.
    pub fn show(
        &self,
        ui: &mut Ui,
        screen: Rect,
        content: impl FnOnce(&mut Ui) -> Option<Id>,
    ) -> Option<Said> {
        let id = ui.id().with(self.id);
        let mut said = None;
        let area = egui::Area::new(id)
            .order(Order::Foreground)
            .fixed_pos(screen.min);
        area.show(ui.ctx(), |ui| {
            let layer = ui.layer_id();
            let (backdrop, _) = widgets::dialog_backdrop(ui, screen.size());
            let veil = theme::alpha(theme::background(), 200.0 / 255.0);
            ui.painter().rect_filled(backdrop, 0.0, veil);

            let width = self.width.min(screen.width() - 32.0);
            let inner = width - 2.0 * PAD;
            let (bold, regular) = (font(18.0, Weight::SemiBold), font(14.0, Weight::Regular));
            let (color, muted) = (theme::foreground(), theme::muted_foreground());
            let title = widgets::galley(ui, self.title, bold, color, 24.0, inner - 28.0);
            let about = widgets::galley(ui, self.about, regular.clone(), muted, 20.0, inner);
            let warnings = [
                (self.notice, theme::warning_foreground()),
                (self.problem, theme::error_foreground()),
            ];
            let warnings: Vec<_> = warnings
                .into_iter()
                .filter_map(|(words, color)| {
                    let (words, regular) = (words?, regular.clone());
                    let laid = clamped(ui, words, regular, color, 20.0, inner, WARNING_LINES);
                    Some((laid, words))
                })
                .collect();
            let header = PAD + title.size().y + 4.0 + about.size().y + GAP;
            let warned = warnings.iter().map(|(laid, _)| laid.size().y + 12.0);
            let warned: f32 = warned.sum();
            let bottom = 16.0 + warned + CONTROL + PAD;
            // The content's height is known once it is drawn: another pass places it before it
            // shows.
            let height_id = id.with("height");
            let known: f32 = ui.data(|data| data.get_temp(height_id)).unwrap_or(0.0);
            let shown = known.min((screen.height() - 32.0 - header - bottom).max(80.0));
            let size = Vec2::new(width, header + shown + bottom);
            let corner = Rect::from_center_size(screen.center(), size).min.round();
            let frame = Rect::from_min_size(corner, size);
            ui.painter().rect(
                frame,
                CornerRadius::same(18),
                theme::shade(12),
                Stroke::new(1.0, theme::input()),
                StrokeKind::Inside,
            );
            let left = frame.left() + PAD;
            let mut at = Pos2::new(left, frame.top() + PAD - 2.0);
            for (laid, text) in [(title, self.title), (about, self.about)] {
                at.y += paint_text(ui, at, laid, text).rect.height() + 4.0;
            }

            let place = Rect::from_min_size(
                Pos2::new(left, frame.top() + header),
                Vec2::new(inner, shown),
            );
            // The scroll bar stands in the padding, beside the content.
            let scrolled = Rect::from_min_max(place.min, place.max + Vec2::new(18.0, 0.0));
            let mut child = ui.new_child(UiBuilder::new().max_rect(scrolled).id_salt("content"));
            child.set_clip_rect(place.expand2(Vec2::new(22.0, 2.0)));
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt("scroll")
                .auto_shrink([false, false]);
            if begins(ui, id.with("page"), self.page) {
                scroll = scroll.vertical_scroll_offset(0.0);
            }
            let drawn = scroll.show(&mut child, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.set_max_width(inner);
                let start = content(ui);
                follow_keyboard(ui, id.with("followed"));
                start
            });
            let height = drawn.content_size.y;
            if (height - known).abs() > 0.5 {
                ui.data_mut(|data| data.insert_temp(height_id, height));
                ui.ctx().request_discard("the dialog's height is known");
            }

            let mut at = Pos2::new(left, place.bottom() + 16.0);
            for (laid, text) in warnings {
                let painted = paint_text(ui, at, laid, text);
                // A screen reader reads it as it comes, whatever has the keyboard.
                let live = |node: &mut Node| node.set_live(Live::Polite);
                ui.ctx().accesskit_node_builder(painted.id, live);
                at.y += painted.rect.height() + 12.0;
            }
            // Drawn in the order that Tab follows.
            let top = place.bottom() + 16.0 + warned;
            let [first, last] = self.buttons;
            let last_rect = footer_rect(ui, left + inner, top, last.0);
            let first_rect = footer_rect(ui, last_rect.left() - 8.0, top, first.0);
            let mut start = None;
            let buttons = [
                (first, first_rect, Kind::Outline),
                (last, last_rect, Kind::Primary),
            ];
            for (index, ((label, enabled), rect, kind)) in buttons.into_iter().enumerate() {
                let (button, clicked) = footer(ui, rect, label, kind, enabled);
                if clicked {
                    said = Some(Said::Button(index));
                }
                if enabled {
                    start = start.or(button);
                }
            }
            let cross = Rect::from_min_size(
                Pos2::new(frame.right() - 41.0, frame.top() + 9.0),
                Vec2::splat(CONTROL),
            );
            if icon_button(ui, cross, id.with("close"), "x", "Close", self.closes).clicked() {
                said = Some(Said::Close);
            }

            if let Some(start) = drawn.inner.or(start) {
                self.keep_keyboard(ui, id.with("keyboard"), layer, start);
            }
        });
        // An Escape that a menu over the dialog took is no longer there to be read.
        let escape = |i: &mut egui::InputState| i.consume_key(Modifiers::NONE, Key::Escape);
        if !self.covered && ui.input_mut(escape) && self.closes {
            said = Some(Said::Close);
        }
        said
    }

    /// Gives the keyboard to `start` as the dialog opens, and when the control that had it is no
    /// longer drawn; and back to the control that had it once it can take it again, when nothing
    /// covers the dialog anymore or an answer came. A press of the pointer takes the keyboard from
    /// a control too, but leaves the dialog where it is scrolled.
    fn keep_keyboard(&self, ui: &Ui, key: Id, layer: LayerId, start: Id) {
        let pass = ui.ctx().cumulative_pass_nr();
        let before: Option<Keyboard> = ui.data(|data| data.get_temp(key));
        let before = before.filter(|before| before.drawn + 1 >= pass);
        let last = before.and_then(|before| ui.ctx().read_response(before.control?));
        let focused = ui.memory(|memory| memory.focused());
        let control = focused.and_then(|id| ui.ctx().read_response(id));
        // Asked for, and drawn next.
        let coming = focused.is_some() && control.is_none();
        let behind = control.as_ref().is_some_and(|at| at.layer_id != layer);
        let here = control.filter(|at| at.layer_id == layer).map(|at| at.id);
        let inert = |at: &Response| !at.enabled() || !at.sense.is_focusable();
        let kept = self.covered || last.as_ref().is_some_and(inert);
        let returns = !kept && before.is_some_and(|before| before.kept);
        let last = last.map(|at| at.id);
        let lost = here.is_none() && !coming && (behind || returns || last.is_none());
        let mut control = here.or(last);
        if !self.covered && (before.is_none() || lost) {
            // Not before this frame: egui gives nothing to a control under another dialog.
            let next = last.unwrap_or(start);
            ui.memory_mut(|memory| memory.request_focus(next));
            control = Some(next);
        }
        let keyboard = Keyboard {
            drawn: pass,
            control,
            kept,
        };
        ui.data_mut(|data| data.insert_temp(key, keyboard));
    }
}

/// Whether the last frame did not show `page` in the place that `key` names. To ask at each frame.
fn begins(ui: &Ui, key: Id, page: &str) -> bool {
    let now = (ui.ctx().cumulative_pass_nr(), Id::new(page));
    let before: Option<(u64, Id)> = ui.data(|data| data.get_temp(key));
    ui.data_mut(|data| data.insert_temp(key, now));
    before.is_none_or(|(drawn, page)| drawn + 1 < now.0 || page != now.1)
}

/// Drops the cursor and the texts to undo to that egui keeps of the text field `id`, when the
/// field is back: they may be another task's.
fn renew(ui: &Ui, id: Id) {
    if begins(ui, id.with("shown"), "") {
        forget_undo(ui.ctx(), id);
    }
}

/// Brings into view the control of a dialog's content that has the keyboard since this frame.
/// `show_focus` does it for Tab alone, not for a control that the keyboard was given to.
fn follow_keyboard(ui: &Ui, key: Id) {
    // The dialog's buttons, which do not scroll, are drawn after the content.
    let drawn = |id: &Id| {
        let context = ui.ctx();
        context.viewport(|viewport| viewport.this_pass.used_ids.contains_key(id))
    };
    let focused = ui.memory(|memory| memory.focused()).filter(drawn);
    let control = focused.and_then(|id| ui.ctx().read_response(id));
    let control = control.filter(|control| control.layer_id == ui.layer_id());
    let now = control.as_ref().map(|control| control.id);
    let before: Option<Id> = ui.data(|data| data.get_temp(key)).flatten();
    ui.data_mut(|data| data.insert_temp(key, now));
    if let Some(control) = control.filter(|_| now != before) {
        bring(ui, control.rect);
    }
}

/// What a dialog's last frame knew of the keyboard.
#[derive(Clone, Copy)]
struct Keyboard {
    /// The pass that drew it.
    drawn: u64,
    /// Which of its controls had it last.
    control: Option<Id>,
    /// That control could not have it, being covered or waiting for an answer.
    kept: bool,
}

/// A dialog's button. Returns its id and whether it was clicked.
fn footer(ui: &mut Ui, rect: Rect, label: &str, kind: Kind, enabled: bool) -> (Option<Id>, bool) {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(label));
    if !enabled {
        child.disable();
    }
    let clicked = footer_button(&child, rect, label, kind);
    // Read after it is drawn, by the id that `footer_button` gives it.
    let id = child.id().with(("action-footer", label));
    let response = child.ctx().read_response(id);
    if let Some(response) = &response {
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
        show_focus(&child, response, rect, theme::CONTROL_RADIUS);
    }
    (response.map(|_| id), clicked)
}

/// The next `height` of the dialog.
pub(super) fn line(ui: &mut Ui, height: f32) -> Rect {
    let size = Vec2::new(ui.available_width(), height);
    ui.allocate_exact_size(size, Sense::hover()).0
}

/// The words above a field, and what it takes at the end of their line.
pub(super) fn label(ui: &mut Ui, text: &str, hint: &str) {
    let rect = line(ui, 22.0);
    let words = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 16.0));
    let medium = font(14.0, Weight::Medium);
    widgets::text_in(ui, words, text, medium, theme::foreground());
    if !hint.is_empty() {
        let small = font(11.0, Weight::Regular);
        let start = words.right() - widgets::text_width(ui, hint, small.clone());
        let place = Rect::from_min_max(Pos2::new(start, words.top()), words.max);
        let muted = theme::muted_foreground();
        widgets::text_in(ui, place, hint, small, muted);
    }
}

/// Wrapped small print.
pub(super) fn note(ui: &mut Ui, text: &str, size: f32, color: Color32) {
    let (at, width) = (ui.cursor().min, ui.available_width());
    let height = wrapped(ui, at, text, size, color, width);
    line(ui, height);
}

/// What to know before going on, with a sign before it.
pub(super) fn warning(ui: &mut Ui, text: &str) {
    let color = theme::warning_foreground();
    let (at, width) = (ui.cursor().min, ui.available_width());
    let sign = Rect::from_min_size(at, Vec2::splat(16.0));
    theme::paint_icon(ui, "triangle-alert", sign, 14.0, color);
    let height = wrapped(
        ui,
        at + Vec2::new(22.0, 0.0),
        text,
        12.0,
        color,
        width - 22.0,
    );
    line(ui, height);
}

/// Two fields side by side, or one under the other where they have no room.
pub(super) fn pair(ui: &mut Ui, mut draw: impl FnMut(&mut Ui, usize)) {
    let (top, width) = (ui.cursor().min, ui.available_width());
    if width < PAIRED {
        draw(ui, 0);
        ui.add_space(GAP);
        draw(ui, 1);
        return;
    }
    let half = (width - 12.0) / 2.0;
    let mut bottom = top.y;
    for index in 0..2 {
        let left = top.x + index as f32 * (half + 12.0);
        let place = Rect::from_min_max(
            Pos2::new(left, top.y),
            Pos2::new(left + half, ui.max_rect().bottom().max(top.y)),
        );
        let mut child = ui.new_child(UiBuilder::new().max_rect(place).id_salt(("half", index)));
        draw(&mut child, index);
        bottom = bottom.max(child.min_rect().bottom());
    }
    line(ui, bottom - top.y);
}

/// The surface of a field.
fn surface(ui: &Ui, rect: Rect, fill: Color32) {
    let stroke = Stroke::new(1.0, theme::input());
    let radius = CornerRadius::same(theme::RADIUS);
    ui.painter()
        .rect(rect, radius, fill, stroke, StrokeKind::Inside);
}

fn name(ui: &Ui, id: Id, name: &str) {
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_label(name));
}

/// A line of text to type.
pub(super) struct Field<'a> {
    pub id: Id,
    /// What a screen reader calls it.
    pub name: &'a str,
    /// Shown while it is empty.
    pub example: &'a str,
    /// Its text is never shown, nor kept once the field is gone.
    pub secret: bool,
}

impl Field<'_> {
    pub fn show(&self, ui: &mut Ui, rect: Rect, text: &mut String) -> Response {
        renew(ui, self.id);
        surface(ui, rect, theme::control_surface());
        let inner = rect.shrink2(Vec2::new(12.0, 1.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt(self.id));
        child.set_clip_rect(inner.intersect(ui.clip_rect()));
        let regular = font(14.0, Weight::Regular);
        let response = child.add(
            egui::TextEdit::singleline(text)
                .id(self.id)
                .password(self.secret)
                // Enter leaves the keyboard where it is.
                .return_key(None)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(regular.clone())
                .text_color(theme::foreground())
                .vertical_align(Align::Center)
                .desired_width(inner.width())
                .min_size(Vec2::new(0.0, inner.height())),
        );
        if text.is_empty() {
            let muted = theme::muted_foreground();
            widgets::text_in(ui, inner, self.example, regular, muted);
        }
        name(ui, response.id, self.name);
        show_focus(ui, &response, rect, theme::RADIUS);
        response
    }
}

/// A field of its own line under its words.
pub(super) fn labeled(ui: &mut Ui, title: &str, hint: &str, field: &Field, text: &mut String) {
    label(ui, title, hint);
    let rect = line(ui, CONTROL);
    field.show(ui, rect, text);
}

/// Several lines to type, that scroll once they are higher than `height`.
pub(super) fn text_area(
    ui: &mut Ui,
    id: Id,
    called: &str,
    example: &str,
    height: f32,
    text: &mut String,
) {
    renew(ui, id);
    let rect = line(ui, height);
    surface(ui, rect, theme::control_surface());
    let inner = rect.shrink2(Vec2::new(12.0, 8.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt(id));
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    let regular = font(14.0, Weight::Regular);
    let response = egui::ScrollArea::vertical()
        .id_salt("lines")
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            ui.add(
                egui::TextEdit::multiline(text)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .font(regular.clone())
                    .text_color(theme::foreground())
                    .desired_width(f32::INFINITY)
                    .min_size(Vec2::new(0.0, inner.height())),
            )
        })
        .inner;
    if text.is_empty() {
        let first = Rect::from_min_size(inner.min, Vec2::new(inner.width(), 20.0));
        widgets::text_in(ui, first, example, regular, theme::muted_foreground());
    }
    name(ui, response.id, called);
    show_focus(ui, &response, rect, theme::RADIUS);
}

/// A text to read and copy from, as it is, that scrolls once it is long.
pub(super) fn read_only(ui: &mut Ui, id: Id, title: &str, text: &str) {
    label(ui, title, "");
    let (width, mono) = (ui.available_width(), theme::mono(12.0));
    let mut lay_out = |ui: &Ui, text: &dyn TextBuffer, _: f32| -> Arc<egui::Galley> {
        let color = theme::foreground();
        let mut job = LayoutJob::simple(text.as_str().into(), mono.clone(), color, 0.0);
        job.wrap = TextWrapping {
            max_width: width - 24.0,
            break_anywhere: true,
            ..TextWrapping::default()
        };
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let height = lay_out(ui, &text, 0.0).size().y;
    let rect = line(ui, height.min(TEXT_MAX) + 16.0);
    let radius = CornerRadius::same(theme::CONTROL_RADIUS);
    ui.painter().rect_filled(rect, radius, theme::muted());
    let inner = rect.shrink(8.0);
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt(id));
    child.set_clip_rect(inner.intersect(ui.clip_rect()));
    let mut shown = text;
    let response = egui::ScrollArea::vertical()
        .id_salt("text")
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut shown)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .desired_rows(1)
                    .desired_width(width - 24.0)
                    .layouter(&mut lay_out),
            )
        })
        .inner;
    name(ui, response.id, title);
    show_focus(ui, &response, rect, theme::CONTROL_RADIUS);
}

/// The switch at the end of `rect`. Returns whether it was clicked.
fn switch(ui: &mut Ui, rect: Rect, id: &str, name: &str, on: bool) -> bool {
    let middle = rect.center().y;
    let clicked = crate::ui::settings::switch(ui, rect.right(), middle, on, id, name);
    let drawn = ui.id().with(("settings-switch", id));
    if let Some(response) = ui.ctx().read_response(drawn) {
        show_focus(ui, &response, response.rect, 9);
    }
    clicked
}

/// A line with its title, what it does, and its switch.
pub(super) fn switch_line(ui: &mut Ui, id: &str, title: &str, about: &str, on: &mut bool) {
    let (top, width) = (ui.cursor().min, ui.available_width());
    let medium = font(14.0, Weight::Medium);
    let first = Rect::from_min_size(top, Vec2::new(width - 46.0, 20.0));
    widgets::text_in(ui, first, title, medium, theme::foreground());
    let mut height = first.height();
    if !about.is_empty() {
        let (at, muted) = (top + Vec2::new(0.0, 24.0), theme::muted_foreground());
        height = 24.0 + wrapped(ui, at, about, 14.0, muted, width - 46.0);
    }
    let rect = line(ui, height.max(CONTROL));
    if switch(ui, rect, id, title, *on) {
        *on = !*on;
    }
}

/// A `Toggle` (`variant="outline" size="sm"`), pressed when `on`.
fn toggle(ui: &Ui, rect: Rect, id: Id, text: &str, on: bool, enabled: bool) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, enabled, on, text));
    let fill = if on {
        theme::accent()
    } else if response.hovered() && enabled {
        theme::overlay(0.06)
    } else {
        theme::control_surface()
    };
    let radius = CornerRadius::same(theme::CONTROL_RADIUS);
    let stroke = Stroke::new(1.0, theme::input());
    ui.painter()
        .rect(rect, radius, fill, stroke, StrokeKind::Inside);
    let medium = font(13.0, Weight::Medium);
    let width = widgets::text_width(ui, text, medium.clone());
    let left = Pos2::new(rect.center().x - width / 2.0, rect.top());
    let color = if on {
        theme::foreground()
    } else {
        theme::alpha(theme::muted_foreground(), if enabled { 1.0 } else { 0.5 })
    };
    let words = Rect::from_min_max(left, rect.max);
    widgets::text_in(ui, words, text, medium, color);
    show_focus(ui, &response, rect, theme::CONTROL_RADIUS);
    response.clicked()
}

/// `Toggle`s on as many lines as they need: the words of each, whether it is pressed, and whether
/// it can be used, `pad` being on both sides of the words. Returns the one clicked.
pub(super) fn toggles(
    ui: &mut Ui,
    id: &str,
    pad: f32,
    texts: &[(&str, bool, bool)],
) -> Option<usize> {
    let mut clicked = None;
    let (start, width) = (ui.cursor().min, ui.available_width());
    let mut at = Vec2::ZERO;
    for (index, (text, on, enabled)) in texts.iter().enumerate() {
        let words = widgets::text_width(ui, text, font(13.0, Weight::Medium));
        let wide = (words + 2.0 * pad).ceil();
        if at.x > 0.0 && at.x + wide > width {
            at = Vec2::new(0.0, at.y + CONTROL + 4.0);
        }
        let rect = Rect::from_min_size(start + at, Vec2::new(wide, CONTROL));
        if toggle(ui, rect, Id::new((id, index)), text, *on, *enabled) {
            clicked = Some(index);
        }
        at.x += wide + 4.0;
    }
    line(ui, at.y + CONTROL);
    clicked
}

/// What opens a menu (`SelectTrigger size="sm"`): the value, then the chevron.
pub(super) fn trigger(
    ui: &Ui,
    rect: Rect,
    id: Id,
    name: &str,
    value: &str,
    icon: Option<&str>,
) -> bool {
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(WidgetType::ComboBox, true, name);
        info.current_text_value = Some(value.to_owned());
        info
    });
    let fill = if response.hovered() {
        theme::overlay(0.06)
    } else {
        theme::control_surface()
    };
    surface(ui, rect, fill);
    let muted = theme::muted_foreground();
    let mut left = rect.left() + 12.0;
    if let Some(icon) = icon {
        let place = Pos2::new(left + 7.0, rect.center().y);
        let place = Rect::from_center_size(place, Vec2::splat(14.0));
        theme::paint_icon(ui, icon, place, 14.0, muted);
        left += 22.0;
    }
    let words = Rect::from_min_max(
        Pos2::new(left, rect.top()),
        Pos2::new(rect.right() - 30.0, rect.bottom()),
    );
    let regular = font(14.0, Weight::Regular);
    widgets::text_in(ui, words, value, regular, theme::foreground());
    let chevron = Pos2::new(rect.right() - 16.0, rect.center().y);
    let chevron = Rect::from_center_size(chevron, Vec2::splat(16.0));
    theme::paint_icon(ui, "chevron-down", chevron, 16.0, muted);
    show_focus(ui, &response, rect, theme::RADIUS);
    if response.clicked() {
        // It has the keyboard back when what it opens closes.
        response.request_focus();
    }
    response.clicked()
}

/// A value to choose at `rect` among `choices`, each with whether it is the value now, from a menu
/// whose name in `open` is `menu`. Returns the one chosen.
pub(super) fn select(
    ui: &mut Ui,
    rect: Rect,
    open: &mut Option<String>,
    menu: &str,
    name: &str,
    value: &str,
    choices: &[(&str, bool)],
) -> Option<usize> {
    if trigger(ui, rect, Id::new(menu), name, value, None) {
        *open = if open.as_deref() == Some(menu) {
            None
        } else {
            Some(menu.to_owned())
        };
    }
    let entries: Vec<_> = choices
        .iter()
        .map(|(label, selected)| {
            widgets::MenuEntry::Item(widgets::MenuItem {
                selected: *selected,
                ..widgets::MenuItem::new(label)
            })
        })
        .collect();
    let was_open = open.as_deref() == Some(menu);
    let chosen = widgets::menu(ui, open, menu, rect, false, &entries);
    if was_open {
        // The menu's entries take the keyboard, but show nothing of it.
        let layer = LayerId::new(Order::Foreground, ui.id().with(("popup", menu)));
        let focused = ui.memory(|memory| memory.focused());
        let focused = focused.and_then(|id| ui.ctx().read_response(id));
        if let Some(entry) = focused.filter(|entry| entry.layer_id == layer) {
            let stroke = Stroke::new(2.0, theme::primary());
            let radius = CornerRadius::same(6);
            ui.ctx().layer_painter(layer).rect_stroke(
                entry.rect.shrink(1.0),
                radius,
                stroke,
                StrokeKind::Inside,
            );
        }
    }
    chosen
}
