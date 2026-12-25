//! A menu of a page, that the keyboard goes through as well: `context_menu` knows only the pointer.

use eframe::egui::{Key, Modifiers, Pos2, Ui};

use crate::ui::context_menu::{self, Item, State};

pub(crate) struct Menu {
    at: Pos2,
    /// Its left edge is at `at`, instead of its right one.
    onwards: bool,
    state: State,
    /// The item that the arrows came to.
    cursor: Option<usize>,
    /// The keys read before the page was drawn.
    step: isize,
    go: bool,
}

/// What became of a menu.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Chosen {
    /// It goes on.
    Nothing,
    Closed,
    Item(String),
}

impl Menu {
    /// Under a button, their right edges at `at`.
    pub(crate) fn under(at: Pos2) -> Self {
        Self::new(at, false)
    }

    /// The same, their left edges at `at`.
    pub(crate) fn onwards_from(at: Pos2) -> Self {
        Self::new(at, true)
    }

    fn new(at: Pos2, onwards: bool) -> Self {
        Self {
            at,
            onwards,
            state: Self::fresh(at, onwards),
            cursor: None,
            step: 0,
            go: false,
        }
    }

    fn fresh(at: Pos2, onwards: bool) -> State {
        let state = State::dropdown(at);
        match onwards {
            true => state,
            false => state.aligned_end(),
        }
    }

    /// Takes the menu's keys, before the page that it is over reads them: the button that opened it
    /// still has the keyboard.
    pub(crate) fn keys(&mut self, ui: &Ui) {
        ui.input_mut(|input| {
            let mut pressed = |key| input.consume_key(Modifiers::NONE, key);
            let (down, up) = (pressed(Key::ArrowDown), pressed(Key::ArrowUp));
            self.step = isize::from(down) - isize::from(up);
            // The key that opened it, still held, chooses nothing.
            let held = super::confirm::held_in(input);
            let enter = input.consume_key(Modifiers::NONE, Key::Enter);
            let space = input.consume_key(Modifiers::NONE, Key::Space);
            self.go = (enter || space) && !held;
        });
    }

    /// Draws it; what was chosen closes it.
    pub(crate) fn show(&mut self, ui: &mut Ui, items: &mut [Item]) -> Chosen {
        let usable = |item: &Item| !item.disabled && item.note.is_none();
        let step = std::mem::take(&mut self.step);
        if step != 0 && items.iter().any(usable) {
            let count = items.len() as isize;
            // The first press goes to the first item, or to the last one.
            let start = if step > 0 { -1 } else { count };
            let mut at = self.cursor.map_or(start, |at| at as isize);
            loop {
                at = (at + step).rem_euclid(count);
                if usable(&items[at as usize]) {
                    break;
                }
            }
            self.cursor = Some(at as usize);
        }
        let cursor = self
            .cursor
            .and_then(|at| items.get_mut(at))
            .filter(|item| usable(item));
        if let Some(item) = cursor {
            item.selected = true;
            if std::mem::take(&mut self.go) {
                return Chosen::Item(item.id.clone());
            }
        }
        let fresh = Self::fresh(self.at, self.onwards);
        let mut open = Some(std::mem::replace(&mut self.state, fresh));
        let chosen = context_menu::show(ui, &mut open, items);
        match (chosen, open) {
            (Some(id), _) => Chosen::Item(id),
            (None, None) => Chosen::Closed,
            (None, Some(state)) => {
                self.state = state;
                Chosen::Nothing
            }
        }
    }
}
