//! A list to choose from that opens under a button, by the pointer or the keyboard: what narrows
//! the issues, the thread that one is linked to, and where a new one goes. A press on a row is
//! answered at once; `picker` is for what is given to a page, several at a time.

use eframe::egui::{
    self, CornerRadius, Id, Key, Modifiers, Pos2, Rect, Sense, Ui, Vec2, WidgetInfo, WidgetType,
};

use super::popup::{self, AROUND, Popup, ROW, SEARCH};
use super::{Line, held};
use crate::theme::{self, Weight, font};
use crate::ui::widgets;

const ROWS: usize = 9;
/// The line that names the list and leads back to the one before it.
const HEAD: f32 = 33.0;

/// What may be chosen.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Choice {
    pub name: String,
    /// What it stands at now, or where it is.
    pub about: String,
    /// Whether it is chosen, among those that can be.
    pub on: Option<bool>,
    /// The color of a label; its own `None` is one without a color.
    pub color: Option<Option<[u8; 3]>>,
    /// Another list opens with it.
    pub leads: bool,
    pub disabled: bool,
}

/// The list as it shows now.
pub(crate) struct Choosing<'a> {
    pub title: &'a str,
    /// What the field that searches it says; `None` for a list too short to be searched.
    pub hint: Option<&'a str>,
    /// Another list leads to this one.
    pub nested: bool,
    pub rows: &'a [Choice],
    /// What is said below the rows, or in their place.
    pub note: Option<&'a str>,
}

/// What became of the list.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Chose {
    Nothing,
    /// The words searched changed.
    Typed,
    Row(usize),
    /// Back to the list before this one.
    Back,
    Closed,
}

pub(crate) struct Choices {
    popup: Popup,
    shown: bool,
    /// The keys read before the page under it was drawn.
    step: isize,
    go: bool,
    leave: bool,
    /// Space chooses: no field takes it.
    space: bool,
}

impl Choices {
    pub(crate) fn under(anchor: Rect, back: Id) -> Self {
        Self {
            popup: Popup::under(anchor, back),
            shown: false,
            step: 0,
            go: false,
            leave: false,
            space: false,
        }
    }

    /// The same, their left edges aligned.
    pub(crate) fn onwards_from(anchor: Rect, back: Id) -> Self {
        let mut choices = Self::under(anchor, back);
        choices.popup.onwards = true;
        choices
    }

    /// The words that are searched.
    pub(crate) fn query(&self) -> &str {
        &self.popup.query
    }

    /// The arrows start at this row.
    pub(crate) fn start_at(&mut self, row: usize) {
        self.popup.cursor = row;
    }

    /// Another list takes the place of this one, `cursor` being the row it starts at.
    pub(crate) fn turn(&mut self, cursor: usize) {
        self.popup.query.clear();
        self.popup.turn(cursor);
    }

    /// Takes the list's keys, before the page under it reads them: the button that opened it still
    /// has the keyboard. The press that opened it, still held, answers nothing.
    pub(crate) fn keys(&mut self, ui: &Ui) {
        let held = held(ui);
        ui.input_mut(|input| {
            let mut pressed = |key| input.consume_key(Modifiers::NONE, key);
            self.step = isize::from(pressed(Key::ArrowDown)) - isize::from(pressed(Key::ArrowUp));
            let mut go = pressed(Key::Enter);
            if self.space {
                go |= pressed(Key::Space);
            }
            self.go = go && !held;
            self.leave = pressed(Key::Escape);
        });
    }

    pub(crate) fn show(&mut self, ui: &mut Ui, offer: &Choosing<'_>) -> Chose {
        let first = !std::mem::replace(&mut self.shown, true);
        let rows = offer.rows;
        self.space = offer.hint.is_none();
        self.popup.cursor = self.popup.cursor.min(rows.len().saturating_sub(1));

        let (screen, width) = Popup::room(ui);
        let muted = theme::muted_foreground();
        let note = offer.note.map(|note| {
            let small = font(12.0, Weight::Regular);
            widgets::galley(ui, note, small, muted, 16.0, width - 26.0)
        });
        let head = if offer.nested { HEAD } else { 0.0 };
        let search = if offer.hint.is_some() { SEARCH } else { 0.0 };
        let below = note.as_ref().map_or(0.0, |note| note.size().y + 16.0);
        let room = screen.height() - head - search - below - AROUND;
        let list = (ROW * rows.len().min(ROWS) as f32).min(room.max(ROW));
        let step = std::mem::take(&mut self.step);
        self.popup
            .walk(step, rows.len(), list, |row| !rows[row].disabled);
        let cursor = self.popup.cursor;
        let mut chose = match rows.get(cursor) {
            Some(row) if std::mem::take(&mut self.go) && !row.disabled => Chose::Row(cursor),
            _ => Chose::Nothing,
        };
        self.go = false;
        let size = Vec2::new(width, head + search + list + below + AROUND);
        let area = self.popup.show(ui, "choices", size, |popup, ui, rect| {
            let mut y = rect.top();
            if offer.nested {
                let place = Rect::from_min_size(
                    Pos2::new(rect.left() + 5.0, y + 4.0),
                    Vec2::new(width - 10.0, HEAD - 5.0),
                );
                if back_line(ui, place, offer.title) {
                    chose = Chose::Back;
                }
                let border = egui::Stroke::new(1.0, theme::border());
                ui.painter()
                    .hline(rect.x_range().shrink(1.0), y + HEAD, border);
                y += HEAD;
            }
            if let Some(hint) = offer.hint {
                let rest = Rect::from_min_max(Pos2::new(rect.left(), y), rect.max);
                if popup.search(ui, rest, offer.title, hint) {
                    chose = Chose::Typed;
                }
                y += SEARCH;
            } else {
                told(ui, rect, offer, popup.cursor);
            }
            let place = Rect::from_min_size(
                Pos2::new(rect.left() + 5.0, y + AROUND / 2.0),
                Vec2::new(width - 10.0, list),
            );
            let cursor = popup.cursor;
            let draw =
                |ui: &mut Ui, rect, index| row(ui, rect, index, &rows[index], index == cursor);
            if !rows.is_empty()
                && let Some(clicked) = popup.rows(ui, place, rows.len(), draw)
            {
                chose = Chose::Row(clicked);
            }
            if let Some(note) = note {
                let top = if rows.is_empty() {
                    place.top()
                } else {
                    place.bottom()
                };
                let at = Pos2::new(place.left() + 8.0, top + 8.0);
                let said = Rect::from_min_size(at, note.size());
                ui.painter().galley(said.min, note, muted);
                let words = offer.note.unwrap_or_default();
                ui.interact(said, ui.id().with("note"), Sense::hover())
                    .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, words));
            }
        });

        if first {
            return chose;
        }
        if std::mem::take(&mut self.leave) {
            if offer.nested {
                return Chose::Back;
            }
            self.release(ui);
            return Chose::Closed;
        }
        if self.popup.left(ui, &area) {
            return Chose::Closed;
        }
        chose
    }

    /// Gives the keyboard back to what opened the list.
    pub(crate) fn release(&self, ui: &Ui) {
        self.popup.release(ui);
    }
}

/// A list without a field has the keyboard itself, and says the row that it is at.
fn told(ui: &Ui, rect: Rect, offer: &Choosing<'_>, cursor: usize) {
    let id = ui.id().with("list");
    let response = ui.interact(rect, id, Sense::focusable_noninteractive());
    response.request_focus();
    let row = offer.rows.get(cursor);
    let name = row.map_or(offer.title.to_owned(), |row| match row.about.is_empty() {
        true => format!("{}, {}", offer.title, row.name),
        false => format!("{}, {}: {}", offer.title, row.name, row.about),
    });
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, &name));
}

/// The line that names a list which another leads to; whether it was clicked, to go back.
fn back_line(ui: &Ui, rect: Rect, title: &str) -> bool {
    let sense = Sense::click() - Sense::FOCUSABLE;
    let response = ui.interact(rect, ui.id().with("back"), sense);
    widgets::name_button(&response, &format!("Back from {title}"));
    if response.hovered() {
        let round = CornerRadius::same(6);
        ui.painter().rect_filled(rect, round, theme::accent());
    }
    let mut line = Line::new(rect.shrink2(Vec2::new(8.0, 0.0)));
    line.icon(ui, "chevron-left", 14.0, theme::muted_foreground(), 8.0);
    let medium = font(13.0, Weight::Medium);
    line.text(ui, title, medium, theme::foreground(), 0.0);
    response.clicked()
}

/// One row; whether it was clicked.
fn row(ui: &mut Ui, rect: Rect, index: usize, choice: &Choice, current: bool) -> bool {
    // The arrows go through the rows: the field, or the list, keeps the keyboard.
    let sense = match choice.disabled {
        true => Sense::hover(),
        false => Sense::click() - Sense::FOCUSABLE,
    };
    let response = ui.interact(rect, ui.id().with(("choice", index)), sense);
    let name = match choice.about.is_empty() {
        true => choice.name.clone(),
        false => format!("{}, {}", choice.name, choice.about),
    };
    response.widget_info(|| match choice.on {
        Some(on) => WidgetInfo::selected(WidgetType::Checkbox, !choice.disabled, on, &name),
        None => WidgetInfo::labeled(WidgetType::Button, !choice.disabled, &name),
    });
    if !choice.disabled && (current || response.hovered()) {
        popup::lit(ui, rect);
    }
    let muted = theme::muted_foreground();
    let faint = theme::alpha(muted, 0.64);
    let color = match choice.disabled {
        true => faint,
        false => theme::foreground(),
    };
    let mut line = Line::new(rect.shrink2(Vec2::new(8.0, 0.0)));
    if let Some(on) = choice.on {
        popup::mark(ui, &mut line, on, color);
    }
    if let Some(own) = choice.color {
        popup::dot(ui, &mut line, own);
    }
    let aside = if choice.disabled { faint } else { muted };
    if choice.leads
        && let Some(place) = line.take_right(14.0, 14.0, 4.0)
    {
        theme::paint_icon(ui, "chevron-right", place, 14.0, aside);
    }
    // The words at the right keep at most half of the room.
    let small = font(12.0, Weight::Regular);
    if !choice.about.is_empty() {
        let whole = widgets::text_width(ui, &choice.about, small.clone()).ceil() + 1.0;
        let own = whole.min((line.right - line.x) / 2.0);
        if let Some(place) = line.take_right(own, 16.0, 8.0) {
            widgets::text_in(ui, place, &choice.about, small, aside);
        }
    }
    line.text(ui, &choice.name, font(13.0, Weight::Medium), color, 0.0);
    response.clicked()
}
