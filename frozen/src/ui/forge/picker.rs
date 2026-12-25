//! What a page of a forge can be given, picked from a list that is searched: people to ask, labels.
//! It is all sent at once, when the list closes.

use eframe::egui::{
    self, Color32, CornerRadius, Id, Key, Modifiers, Pos2, Rect, ScrollArea, Sense, Ui, Vec2,
    WidgetInfo, WidgetType,
};
use pluto_core::forge::{Candidate, Candidates, Offer, looked_for};

use super::confirm::held;
use super::{Line, Reader, give_back, paint_icon};
use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::wrapped;
use crate::ui::widgets;

const WIDTH: f32 = 300.0;
const ROW: f32 = 32.0;
const ROWS: usize = 8;
const SEARCH: f32 = 41.0;
/// The pause in typing before the forge is asked to look.
const PAUSE: f64 = 0.25;

/// What is picked from.
pub(crate) struct Stock<'a> {
    pub title: &'a str,
    pub hint: &'a str,
    pub all: Option<&'a Candidates>,
    /// The words that the forge looked for to send these.
    pub looked_for: &'a str,
    pub waiting: bool,
    pub failure: Option<&'a str>,
    /// The forge looks for words itself, past the ones it sends at first.
    pub searches: bool,
}

pub(crate) struct Picker {
    anchor: Rect,
    /// What opened it, which gets the keyboard back.
    back: Id,
    query: String,
    typed_at: f64,
    /// Those that were given or taken away here.
    changed: Vec<Candidate>,
    cursor: usize,
    offset: f32,
    /// The forge has more than it sent at first.
    more: bool,
    shown: bool,
}

/// What became of a picker.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Picked {
    Nothing,
    /// The forge is to look for these words.
    Look(String),
    /// It closes: those that change, `held` being what they were.
    Done(Vec<Candidate>),
}

impl Picker {
    pub(crate) fn new(anchor: Rect, back: Id) -> Self {
        Self {
            anchor,
            back,
            query: String::new(),
            typed_at: 0.0,
            changed: Vec::new(),
            cursor: 0,
            offset: 0.0,
            more: false,
            shown: false,
        }
    }

    fn toggle(&mut self, one: &Candidate) {
        match self.changed.iter().position(|other| other.id == one.id) {
            Some(place) => {
                self.changed.remove(place);
            }
            None => self.changed.push(one.clone()),
        }
    }

    /// Whether the page has it once the picker closes.
    fn has(&self, one: &Candidate) -> bool {
        one.held != self.changed.iter().any(|other| other.id == one.id)
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        reader: &mut Reader<'_>,
        stock: &Stock<'_>,
    ) -> Picked {
        let first = !std::mem::replace(&mut self.shown, true);
        let words = looked_for(&self.query);
        let own = words == stock.looked_for;
        self.more |= stock.looked_for.is_empty() && stock.all.is_some_and(|all| all.truncated);
        let small = words.to_lowercase();
        // The forge may have found them by what is not shown here.
        let found = own && !words.is_empty();
        let all = stock.all.map_or(&[][..], |stock| &stock.all);
        let rows: Vec<&Candidate> = all
            .iter()
            .filter(|one| found || one.matches(&small))
            .collect();
        self.cursor = self.cursor.min(rows.len().saturating_sub(1));

        let held = held(ui);
        let (step, enter, escape) = ui.input_mut(|input| {
            let mut pressed = |key| input.consume_key(Modifiers::NONE, key);
            let step = isize::from(pressed(Key::ArrowDown)) - isize::from(pressed(Key::ArrowUp));
            (step, pressed(Key::Enter), pressed(Key::Escape))
        });
        if step != 0 && !rows.is_empty() {
            let next = (self.cursor as isize + step).rem_euclid(rows.len() as isize);
            self.cursor = next as usize;
            let top = self.cursor as f32 * ROW;
            let lowest = (top - (ROWS - 1) as f32 * ROW).max(0.0);
            self.offset = self.offset.clamp(lowest, top);
        }
        if enter
            && !held
            && !first
            && let Some(one) = rows.get(self.cursor)
        {
            self.toggle(one);
        }

        let screen = ui.ctx().content_rect().shrink(4.0);
        let width = WIDTH.min(screen.width());
        let list = ROW * rows.len().clamp(2, ROWS) as f32;
        let size = Vec2::new(width, SEARCH + list + 12.0);
        let mut at = Pos2::new(self.anchor.right() - width, self.anchor.bottom() + 4.0);
        if at.y + size.y > screen.bottom() {
            at.y = (self.anchor.top() - 4.0 - size.y).max(screen.top());
        }
        at.x = at.x.min(screen.right() - width).max(screen.left());
        let area = egui::Area::new(self.back.with("picker"))
            .order(egui::Order::Foreground)
            .fixed_pos(at.round());
        let area = area.show(ui.ctx(), |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            widgets::popup_surface(ui, rect);
            let field = Rect::from_min_size(
                rect.min + Vec2::new(12.0, 8.0),
                Vec2::new(width - 24.0, 33.0),
            );
            let before = self.query.len();
            let response = widgets::combobox_search(ui, field, &mut self.query, stock.hint);
            widgets::name_field(&response, stock.title);
            if self.query.len() != before || response.changed() {
                self.typed_at = ui.input(|input| input.time);
                self.cursor = 0;
                self.offset = 0.0;
            }
            let place = Rect::from_min_size(
                Pos2::new(rect.left() + 5.0, rect.top() + SEARCH + 6.0),
                Vec2::new(width - 10.0, list),
            );
            if rows.is_empty() {
                let text = match stock.failure {
                    Some(failure) => failure,
                    None if stock.waiting => "Loading\u{2026}",
                    None => "Nothing found.",
                };
                let color = theme::muted_foreground();
                wrapped(
                    ui,
                    place.min + Vec2::splat(8.0),
                    text,
                    12.0,
                    color,
                    width - 26.0,
                );
                return;
            }
            self.rows(ui, reader, place, &rows);
        });

        if !first && (escape || widgets::pressed_outside(ui, &area.response, self.anchor)) {
            if escape {
                give_back(ui, self.back);
            }
            return Picked::Done(std::mem::take(&mut self.changed));
        }
        if stock.searches && self.more && !own {
            let now = ui.input(|input| input.time);
            let left = self.typed_at + PAUSE - now;
            if left <= 0.0 {
                return Picked::Look(words);
            }
            let left = std::time::Duration::from_secs_f64(left);
            ui.ctx().request_repaint_after(left);
        }
        Picked::Nothing
    }

    fn rows(&mut self, ui: &mut Ui, reader: &mut Reader<'_>, place: Rect, rows: &[&Candidate]) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt("rows"));
        child.spacing_mut().item_spacing = Vec2::ZERO;
        let drawn = ScrollArea::vertical()
            .auto_shrink([false, false])
            .vertical_scroll_offset(self.offset)
            .show_rows(&mut child, ROW, rows.len(), |ui, range| {
                for index in range {
                    let one = rows[index];
                    let size = Vec2::new(place.width(), ROW);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    if self.row(ui, reader, rect, one, index == self.cursor) {
                        self.cursor = index;
                        self.toggle(one);
                    }
                }
            });
        self.offset = drawn.state.offset.y;
    }

    /// One of them; whether it was clicked.
    fn row(
        &self,
        ui: &mut Ui,
        reader: &mut Reader<'_>,
        rect: Rect,
        one: &Candidate,
        current: bool,
    ) -> bool {
        let id = ui.id().with(("candidate", &one.id));
        // The arrows go through them: the field keeps the keyboard.
        let sense = Sense::click() - Sense::FOCUSABLE;
        let on = self.has(one);
        let response = ui.interact(rect, id, sense);
        let name = one.name();
        response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, name));
        if current || response.hovered() {
            let round = CornerRadius::same(6);
            ui.painter().rect_filled(rect, round, theme::accent());
        }
        let muted = theme::muted_foreground();
        let mut line = Line::new(rect.shrink2(Vec2::new(8.0, 0.0)));
        if let Some(mark) = line.take(14.0, 14.0, 8.0)
            && on
        {
            paint_icon(ui, "check", mark, theme::foreground());
        }
        match &one.offer {
            Offer::Person(person) => {
                if let Some(face) = line.take(18.0, 18.0, 8.0) {
                    reader.avatar(ui, face, id, Some(person));
                }
            }
            Offer::Team(_) => line.icon(ui, "users", 16.0, muted, 10.0),
            Offer::Label(label) => {
                if let Some(dot) = line.take(10.0, 10.0, 8.0) {
                    let color = label.color.map(|[r, g, b]| Color32::from_rgb(r, g, b));
                    ui.painter()
                        .circle_filled(dot.center(), 5.0, color.unwrap_or(muted));
                }
            }
        }
        let medium = font(13.0, Weight::Medium);
        line.text(ui, name, medium, theme::foreground(), 8.0);
        if let Some(about) = one.about()
            && line.right - line.x > 30.0
        {
            line.text(ui, about, font(12.0, Weight::Regular), muted, 0.0);
        }
        response.clicked()
    }
}
