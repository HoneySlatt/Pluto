//! What a page of a forge can be given, picked from a list that is searched: people to ask, labels.
//! It is all sent at once, when the list closes.

use eframe::egui::{Id, Key, Modifiers, Pos2, Rect, Sense, Ui, Vec2, WidgetInfo, WidgetType};
use pluto_core::forge::{Candidate, Candidates, Offer, looked_for};

use super::confirm::held;
use super::popup::{self, AROUND, Popup, ROW, SEARCH};
use super::{Line, Reader};
use crate::theme::{self, Weight, font};
use crate::ui::settings_parts::wrapped;
use crate::ui::widgets;

const ROWS: usize = 8;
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
    /// What is said below the rows.
    pub note: Option<&'a str>,
}

pub(crate) struct Picker {
    popup: Popup,
    typed_at: f64,
    /// Those that were given or taken away here.
    changed: Vec<Candidate>,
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
            popup: Popup::under(anchor, back),
            typed_at: 0.0,
            changed: Vec::new(),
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

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        reader: &mut Reader<'_>,
        stock: &Stock<'_>,
    ) -> Picked {
        let first = !std::mem::replace(&mut self.shown, true);
        let words = looked_for(&self.popup.query);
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
        self.popup.cursor = self.popup.cursor.min(rows.len().saturating_sub(1));

        let held = held(ui);
        let (step, enter, escape) = ui.input_mut(|input| {
            let mut pressed = |key| input.consume_key(Modifiers::NONE, key);
            let step = isize::from(pressed(Key::ArrowDown)) - isize::from(pressed(Key::ArrowUp));
            (step, pressed(Key::Enter), pressed(Key::Escape))
        });
        let list = ROW * rows.len().clamp(2, ROWS) as f32;
        self.popup.walk(step, rows.len(), list, |_| true);
        if enter
            && !held
            && !first
            && let Some(one) = rows.get(self.popup.cursor)
        {
            self.toggle(one);
        }

        let (_, width) = Popup::room(ui);
        let muted = theme::muted_foreground();
        let note = stock.note.filter(|_| !rows.is_empty()).map(|note| {
            let small = font(12.0, Weight::Regular);
            widgets::galley(ui, note, small, muted, 16.0, width - 26.0)
        });
        let below = note.as_ref().map_or(0.0, |note| note.size().y + 8.0);
        let size = Vec2::new(width, SEARCH + list + below + AROUND);
        let (changed, mut typed, mut clicked) = (&self.changed, false, None);
        let area = self.popup.show(ui, "picker", size, |popup, ui, rect| {
            typed = popup.search(ui, rect, stock.title, stock.hint);
            let place = Rect::from_min_size(
                Pos2::new(rect.left() + 5.0, rect.top() + SEARCH + AROUND / 2.0),
                Vec2::new(width - 10.0, list),
            );
            if rows.is_empty() {
                let text = match stock.failure {
                    Some(failure) => failure,
                    None if stock.waiting => "Loading\u{2026}",
                    None => "Nothing found.",
                };
                let at = place.min + Vec2::splat(8.0);
                wrapped(ui, at, text, 12.0, muted, width - 26.0);
                return;
            }
            let cursor = popup.cursor;
            clicked = popup.rows(ui, place, rows.len(), |ui, rect, index| {
                let one = rows[index];
                // Whether the page has it once the picker closes.
                let on = one.held != changed.iter().any(|other| other.id == one.id);
                row(ui, reader, rect, one, on, index == cursor)
            });
            if let Some(note) = note {
                let at = Pos2::new(place.left() + 8.0, place.bottom() + 4.0);
                let said = Rect::from_min_size(at, note.size());
                ui.painter().galley(at, note, muted);
                let words = stock.note.unwrap_or_default();
                ui.interact(said, ui.id().with("note"), Sense::hover())
                    .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, words));
            }
        });
        if typed {
            self.typed_at = ui.input(|input| input.time);
        }
        if let Some(clicked) = clicked {
            self.toggle(rows[clicked]);
        }

        if !first && (escape || self.popup.left(ui, &area)) {
            if escape {
                self.popup.release(ui);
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
}

/// One of them, `on` when the page is to have it; whether it was clicked.
fn row(
    ui: &mut Ui,
    reader: &mut Reader<'_>,
    rect: Rect,
    one: &Candidate,
    on: bool,
    current: bool,
) -> bool {
    let id = ui.id().with(("candidate", &one.id));
    // The arrows go through them: the field keeps the keyboard.
    let sense = Sense::click() - Sense::FOCUSABLE;
    let response = ui.interact(rect, id, sense);
    let name = one.name();
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, name));
    if current || response.hovered() {
        popup::lit(ui, rect);
    }
    let muted = theme::muted_foreground();
    let mut line = Line::new(rect.shrink2(Vec2::new(8.0, 0.0)));
    popup::mark(ui, &mut line, on, theme::foreground());
    match &one.offer {
        Offer::Person(person) => {
            if let Some(face) = line.take(18.0, 18.0, 8.0) {
                reader.avatar(ui, face, id, Some(person));
            }
        }
        Offer::Team(_) => line.icon(ui, "users", 16.0, muted, 10.0),
        Offer::Label(label) => popup::dot(ui, &mut line, label.color),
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
