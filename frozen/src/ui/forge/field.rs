//! A field for the words that go to a forge: it grows with what is typed, and says when that is
//! longer than the forge takes.

use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    self, CornerRadius, Event, Galley, Id, Key, Rect, Shape, Stroke, StrokeKind, TextBuffer, Ui,
    UiBuilder, Vec2, epaint::RectShape,
};
use pluto_core::forge::too_long;

use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::{show_focus, wrapped};
use crate::ui::widgets;

/// The highest it grows: more than that scrolls in it.
const HIGHEST: f32 = 360.0;
/// What it holds at most. The forges take a third of it: a longer paste is no comment.
const HELD: usize = 200_000;
const LINE: f32 = 20.0;

pub(crate) struct Field<'a> {
    pub id: Id,
    /// What a screen reader calls it.
    pub name: &'a str,
    pub hint: &'a str,
    /// How many lines it shows when it is empty; one takes no second line, and Enter sends it.
    pub rows: usize,
    /// How long a text the forge takes.
    pub most: usize,
}

/// What was done in a field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Typed {
    /// Ctrl+Enter, or Enter where there is one line.
    pub sent: bool,
    /// Escape.
    pub left: bool,
    /// The forge would refuse it.
    pub too_long: bool,
}

impl Field<'_> {
    /// Takes the keys that send or leave the field, before the field reads them. A key that is held
    /// sends nothing again.
    fn keys(&self, ui: &Ui) -> Typed {
        let mut typed = Typed::default();
        if !ui.memory(|memory| memory.has_focus(self.id)) {
            return typed;
        }
        let one_line = self.rows == 1;
        ui.input_mut(|input| {
            input.events.retain(|event| {
                let Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    repeat,
                    modifiers,
                    ..
                } = event
                else {
                    return true;
                };
                let plain = !modifiers.shift && !modifiers.alt;
                if !plain || !(modifiers.command || one_line) {
                    return true;
                }
                typed.sent |= !repeat;
                false
            });
        });
        typed
    }

    /// The words as they are drawn, in lines of [`LINE`]. egui keeps what it laid out: the height
    /// is asked of the galley that the field then draws.
    fn lines(&self, ui: &Ui, text: &str, width: f32) -> Arc<Galley> {
        let one_line = self.rows == 1;
        let mut format = TextFormat::simple(font(14.0, Weight::Regular), theme::foreground());
        format.line_height = Some(LINE);
        let mut job = LayoutJob::single_section(text.to_owned(), format);
        job.wrap.max_width = if one_line { f32::INFINITY } else { width };
        job.break_on_newline = !one_line;
        job.keep_trailing_whitespace = true;
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    }

    /// Draws it at the cursor, as wide as `width`.
    pub(crate) fn show(&self, ui: &mut Ui, width: f32, text: &mut String) -> Typed {
        let mut typed = self.keys(ui);
        let min = ui.cursor().min;
        let back = ui.painter().add(Shape::Noop);
        let pad = Vec2::new(10.0, 7.0);
        let regular = font(14.0, Weight::Regular);
        let room = width - 2.0 * pad.x;
        let least = self.rows as f32 * LINE;
        let height = match self.rows {
            1 => least,
            _ => self.lines(ui, text, room).size().y.clamp(least, HIGHEST),
        };
        let inner = Rect::from_min_size(min + pad, Vec2::new(room, height));
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt(self.id));
        let response = egui::ScrollArea::vertical()
            .id_salt("lines")
            .max_height(inner.height())
            .auto_shrink(false)
            .show(&mut child, |ui| {
                let edit = match self.rows {
                    1 => egui::TextEdit::singleline(text),
                    // Its least height is the field's: egui's own, in its own lines, would scroll.
                    _ => egui::TextEdit::multiline(text).desired_rows(1),
                };
                ui.add(
                    edit.id(self.id)
                        .char_limit(HELD)
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .font(regular.clone())
                        .layouter(&mut |ui: &Ui, text: &dyn TextBuffer, width| {
                            self.lines(ui, text.as_str(), width)
                        })
                        .desired_width(inner.width())
                        .min_size(Vec2::new(0.0, inner.height())),
                )
            })
            .inner;
        let rect = Rect::from_min_size(min, Vec2::new(width, inner.height() + 2.0 * pad.y));
        let radius = CornerRadius::same(theme::RADIUS);
        let stroke = Stroke::new(1.0, theme::input());
        let fill = theme::control_surface();
        let frame = RectShape::new(rect, radius, fill, stroke, StrokeKind::Inside);
        ui.painter().set(back, frame);
        // egui has taken the keyboard from the field before it is drawn.
        typed.left = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Escape));
        widgets::name_field(&response, self.name);
        show_focus(ui, &response, rect, theme::RADIUS);
        if text.is_empty() {
            let line = Rect::from_min_size(inner.min, Vec2::new(inner.width(), LINE));
            widgets::placeholder(ui, response, line, self.hint, regular);
        }
        ui.advance_cursor_after_rect(rect);
        typed.too_long = too_long(text, self.most);
        if typed.too_long {
            let over = text.encode_utf16().count() - self.most;
            let s = if over == 1 { "" } else { "s" };
            let words = format!("{over} character{s} over what the host takes.");
            let at = ui.cursor().min + Vec2::new(0.0, 4.0);
            let color = theme::error_foreground();
            let height = wrapped(ui, at, &words, 12.0, color, width);
            ui.advance_cursor_after_rect(Rect::from_min_size(at, Vec2::new(width, height)));
        }
        typed
    }
}
