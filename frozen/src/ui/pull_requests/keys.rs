//! The keys that scroll the pull request being read, as they do a page of a browser: Page Up, Page
//! Down, Home, End, Space and the arrows. A field keeps its own keys, and so does the button that
//! has the keyboard: Space presses it.
//!
//! Beside a chat, whose keys some of these are too, they are the page's once the pointer was last
//! pressed in it or the keyboard is on a control of it.

use eframe::egui::{Event, EventFilter, Id, Key, Modifiers, Rect, TextEdit, Ui};

use super::view::Scroll;
use crate::app::App;

/// What an arrow scrolls by, as in the browsers.
const ARROW: f32 = 40.0;
/// Less room than this for the chat beside the page: the page is what is read.
const CHAT: f32 = 360.0;

/// The page as it was drawn last, which a key acts on.
pub(super) struct Reading {
    pub reference: pluto_core::pull_requests::Reference,
    /// Nothing else on screen is read.
    pub alone: bool,
    /// A control of it has the keyboard.
    pub holds: bool,
    /// What has it goes along the lines of a file, with the keys that would scroll.
    pub goes_along: bool,
}

/// What a key asks of the page; `pressing` when a control answers Space itself.
fn scroll_of(key: Key, modifiers: Modifiers, pressing: bool) -> Option<Scroll> {
    if key == Key::Space && !pressing {
        return match modifiers {
            Modifiers::NONE => Some(Scroll::Page(1.0)),
            Modifiers::SHIFT => Some(Scroll::Page(-1.0)),
            _ => None,
        };
    }
    if modifiers.any() {
        return None;
    }
    Some(match key {
        Key::PageUp => Scroll::Page(-1.0),
        Key::PageDown => Scroll::Page(1.0),
        Key::Home => Scroll::Start,
        Key::End => Scroll::End,
        Key::ArrowUp => Scroll::By(-ARROW),
        Key::ArrowDown => Scroll::By(ARROW),
        _ => return None,
    })
}

/// Whether what has the keyboard is a field, whose keys are its own.
fn is_field(ui: &Ui, control: Id) -> bool {
    TextEdit::load_state(ui.ctx(), control).is_some()
}

impl App {
    /// Whether the chat leaves the page in `body` alone on screen, or next to it.
    pub(super) fn is_read_alone(&self, body: Rect, window: Rect) -> bool {
        let workspace = match self.sidebar_docked() {
            true => window.left() + self.sidebar_width(),
            false => window.left(),
        };
        body.left() - workspace < CHAT
    }

    /// Takes the keys of the page that shows, before what else is on screen sees them.
    pub(crate) fn pull_request_keys(&mut self, ui: &Ui) {
        let Some(reading) = self.prs.reading.take() else {
            return;
        };
        let focused = ui.memory(|memory| memory.focused());
        if focused.is_some_and(|control| reading.goes_along || is_field(ui, control)) {
            return;
        }
        let own = match focused {
            Some(_) => reading.holds,
            None => reading.alone || self.prs.pressed,
        };
        // The sheet of a narrow window is no layer of egui's.
        if !own || self.sidebar_sheet_open || self.thread_covered(ui) {
            return;
        }
        if let Some(control) = focused {
            // egui would go to the control above or below.
            let arrows = EventFilter {
                vertical_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(control, arrows));
        }
        let views = &mut self.prs.views;
        let Some((_, view)) = views.iter_mut().find(|(of, _)| *of == reading.reference) else {
            return;
        };
        ui.input_mut(|input| {
            let mut spaces = false;
            input.events.retain(|event| {
                let Event::Key {
                    key,
                    pressed,
                    modifiers,
                    ..
                } = event
                else {
                    return true;
                };
                let Some(scroll) = scroll_of(*key, *modifiers, focused.is_some()) else {
                    return true;
                };
                spaces |= *key == Key::Space;
                if *pressed {
                    view.scroll(scroll);
                }
                false
            });
            // What is typed while nothing has the keyboard goes to the composer.
            if spaces {
                input
                    .events
                    .retain(|event| !matches!(event, Event::Text(text) if text == " "));
            }
        });
    }
}
