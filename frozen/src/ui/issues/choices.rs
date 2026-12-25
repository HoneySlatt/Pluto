//! A list to choose from that opens under a button, by the pointer or the keyboard: what narrows
//! the issues, and the thread that one is linked to. Only the rows in view are drawn.

use eframe::egui::{
    self, Color32, CornerRadius, Id, Key, Modifiers, Pos2, Rect, ScrollArea, Sense, Ui, UiBuilder,
    Vec2, WidgetInfo, WidgetType,
};

use crate::theme::{self, Weight, font};
use crate::ui::forge::{Line, give_back, held};
use crate::ui::widgets;

const WIDTH: f32 = 300.0;
const ROW: f32 = 32.0;
const ROWS: usize = 9;
/// The line that names the list and leads back to the one before it.
const HEAD: f32 = 33.0;
const SEARCH: f32 = 41.0;

/// What may be chosen.
#[derive(Clone, Debug, PartialEq, Default)]
pub(super) struct Choice {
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
pub(super) struct Offer<'a> {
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
pub(super) enum Chose {
    Nothing,
    /// The words searched changed.
    Typed,
    Row(usize),
    /// Back to the list before this one.
    Back,
    Closed,
}

pub(super) struct Choices {
    anchor: Rect,
    /// What opened it, which gets the keyboard back.
    back: Id,
    pub query: String,
    /// The row that the arrows came to.
    pub cursor: usize,
    offset: f32,
    /// How much of the rows shows at once.
    height: f32,
    shown: bool,
    /// The keys read before the page under it was drawn.
    step: isize,
    go: bool,
    leave: bool,
    /// Space chooses: no field takes it.
    space: bool,
}

impl Choices {
    pub(super) fn under(anchor: Rect, back: Id) -> Self {
        Self {
            anchor,
            back,
            query: String::new(),
            cursor: 0,
            offset: 0.0,
            height: ROW,
            shown: false,
            step: 0,
            go: false,
            leave: false,
            space: false,
        }
    }

    /// Another list takes the place of this one, `cursor` being the row it starts at.
    pub(super) fn turn(&mut self, cursor: usize) {
        self.query.clear();
        self.cursor = cursor;
        self.offset = 0.0;
    }

    /// Takes the list's keys, before the page under it reads them: the button that opened it still
    /// has the keyboard. The press that opened it, still held, answers nothing.
    pub(super) fn keys(&mut self, ui: &Ui) {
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

    fn walk(&mut self, rows: &[Choice]) {
        let step = std::mem::take(&mut self.step);
        if step == 0 || rows.iter().all(|row| row.disabled) {
            return;
        }
        let count = rows.len() as isize;
        let mut at = self.cursor as isize;
        loop {
            at = (at + step).rem_euclid(count);
            if !rows[at as usize].disabled {
                break;
            }
        }
        self.cursor = at as usize;
        let top = self.cursor as f32 * ROW;
        let lowest = (top + ROW - self.height).max(0.0);
        self.offset = self.offset.clamp(lowest, top);
    }

    pub(super) fn show(&mut self, ui: &mut Ui, offer: &Offer<'_>) -> Chose {
        let first = !std::mem::replace(&mut self.shown, true);
        let rows = offer.rows;
        self.space = offer.hint.is_none();
        self.cursor = self.cursor.min(rows.len().saturating_sub(1));

        let screen = ui.ctx().content_rect().shrink(4.0);
        let width = WIDTH.min(screen.width());
        let muted = theme::muted_foreground();
        let note = offer.note.map(|note| {
            let small = font(12.0, Weight::Regular);
            widgets::galley(ui, note, small, muted, 16.0, width - 26.0)
        });
        let head = if offer.nested { HEAD } else { 0.0 };
        let search = if offer.hint.is_some() { SEARCH } else { 0.0 };
        let below = note.as_ref().map_or(0.0, |note| note.size().y + 16.0);
        let room = screen.height() - head - search - below - 12.0;
        let list = (ROW * rows.len().min(ROWS) as f32).min(room.max(ROW));
        self.height = list;
        self.walk(rows);
        let go = std::mem::take(&mut self.go);
        let mut chose = match rows.get(self.cursor) {
            Some(row) if go && !row.disabled => Chose::Row(self.cursor),
            _ => Chose::Nothing,
        };
        let size = Vec2::new(width, head + search + list + below + 12.0);
        let mut at = Pos2::new(self.anchor.right() - width, self.anchor.bottom() + 4.0);
        if at.y + size.y > screen.bottom() {
            at.y = (self.anchor.top() - 4.0 - size.y).max(screen.top());
        }
        at.x = at.x.min(screen.right() - width).max(screen.left());
        let area = egui::Area::new(self.back.with("choices"))
            .order(egui::Order::Foreground)
            .fixed_pos(at.round());
        let area = area.show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::click() - Sense::FOCUSABLE);
            widgets::popup_surface(ui, rect);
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
                let field = Rect::from_min_size(
                    Pos2::new(rect.left() + 12.0, y + 8.0),
                    Vec2::new(width - 24.0, 33.0),
                );
                let before = self.query.clone();
                let response = widgets::combobox_search(ui, field, &mut self.query, hint);
                widgets::name_field(&response, offer.title);
                if self.query != before {
                    self.cursor = 0;
                    self.offset = 0.0;
                    chose = Chose::Typed;
                }
                y += SEARCH;
            } else {
                self.told(ui, rect, offer);
            }
            let place = Rect::from_min_size(
                Pos2::new(rect.left() + 5.0, y + 6.0),
                Vec2::new(width - 10.0, list),
            );
            if !rows.is_empty()
                && let Some(clicked) = self.rows(ui, place, rows)
            {
                self.cursor = clicked;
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
        if widgets::pressed_outside(ui, &area.response, self.anchor) {
            return Chose::Closed;
        }
        chose
    }

    /// Gives the keyboard back to what opened the list.
    pub(super) fn release(&self, ui: &Ui) {
        give_back(ui, self.back);
    }

    /// A list without a field has the keyboard itself, and says the row that it is at.
    fn told(&self, ui: &Ui, rect: Rect, offer: &Offer<'_>) {
        let id = ui.id().with("list");
        let response = ui.interact(rect, id, Sense::focusable_noninteractive());
        response.request_focus();
        let row = offer.rows.get(self.cursor);
        let name = row.map_or(offer.title.to_owned(), |row| match row.about.is_empty() {
            true => format!("{}, {}", offer.title, row.name),
            false => format!("{}, {}: {}", offer.title, row.name, row.about),
        });
        response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, &name));
    }

    /// The rows in view; the one that was clicked.
    fn rows(&mut self, ui: &mut Ui, place: Rect, rows: &[Choice]) -> Option<usize> {
        let mut child = ui.new_child(UiBuilder::new().max_rect(place).id_salt("rows"));
        child.spacing_mut().item_spacing = Vec2::ZERO;
        let mut clicked = None;
        let drawn = ScrollArea::vertical()
            .auto_shrink([false, false])
            .vertical_scroll_offset(self.offset)
            .show_rows(&mut child, ROW, rows.len(), |ui, range| {
                for index in range {
                    let size = Vec2::new(place.width(), ROW);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    if row(ui, rect, index, &rows[index], index == self.cursor) {
                        clicked = Some(index);
                    }
                }
            });
        self.offset = drawn.state.offset.y;
        clicked
    }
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
        let round = CornerRadius::same(6);
        ui.painter().rect_filled(rect, round, theme::accent());
    }
    let muted = theme::muted_foreground();
    let faint = theme::alpha(muted, 0.64);
    let color = match choice.disabled {
        true => faint,
        false => theme::foreground(),
    };
    let mut line = Line::new(rect.shrink2(Vec2::new(8.0, 0.0)));
    if let Some(on) = choice.on
        && let Some(mark) = line.take(14.0, 14.0, 8.0)
        && on
    {
        theme::paint_icon(ui, "check", mark, 14.0, color);
    }
    if let Some(own) = choice.color
        && let Some(dot) = line.take(10.0, 10.0, 8.0)
    {
        let own = own.map(|[r, g, b]| Color32::from_rgb(r, g, b));
        ui.painter()
            .circle_filled(dot.center(), 5.0, own.unwrap_or(muted));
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
