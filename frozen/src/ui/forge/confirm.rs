//! What takes a second press within three seconds, the first one only asking for it
//! (`useInlineActionConfirm`).

use eframe::egui::{Event, InputState, Key, PointerButton, Ui};

use super::Pressed;

/// How long the second press is waited for.
const WAIT: f64 = 3.0;

#[derive(Debug, Default)]
pub(crate) struct Confirm {
    /// What was pressed once, and until when it can be confirmed, by egui's clock.
    armed: Option<(String, f64)>,
}

/// Whether the press that this frame reads is of a key that is held since before.
pub(crate) fn held(ui: &Ui) -> bool {
    ui.input(held_in)
}

pub(super) fn held_in(input: &InputState) -> bool {
    let mut presses = input.events.iter().filter_map(|event| match event {
        Event::Key {
            key: Key::Enter | Key::Space,
            pressed: true,
            repeat,
            ..
        } => Some(*repeat),
        _ => None,
    });
    // A slow frame may read a press and its first repeat.
    presses.next().is_some_and(|repeat| repeat) && !presses.any(|repeat| !repeat)
}

/// Whether the click that this frame reads is the second of a double click, or the third of a triple
/// one. It was on its way before the words that the first one brought could be read: it answers
/// none of them.
pub(crate) fn clicked_again(ui: &Ui) -> bool {
    ui.input(|input| {
        let (pointer, button) = (&input.pointer, PointerButton::Primary);
        pointer.button_double_clicked(button) || pointer.button_triple_clicked(button)
    })
}

impl Confirm {
    /// Whether `what` was pressed once and waits for the second press.
    pub(crate) fn waits_for(&mut self, ui: &Ui, what: &str) -> bool {
        let now = ui.input(|input| input.time);
        let Some((of, until)) = &self.armed else {
            return false;
        };
        if now >= *until {
            self.armed = None;
            return false;
        }
        // Its words change once the time is over.
        let left = std::time::Duration::from_secs_f64(until - now);
        ui.ctx().request_repaint_after(left);
        of == what
    }

    /// `what` is pressed; whether it is for the second time. A double click is one press.
    pub(crate) fn press(&mut self, ui: &Ui, what: &str) -> bool {
        if self.waits_for(ui, what) {
            let second = !clicked_again(ui);
            if second {
                self.armed = None;
            }
            return second;
        }
        let now = ui.input(|input| input.time);
        self.armed = Some((what.to_owned(), now + WAIT));
        ui.ctx().request_repaint();
        false
    }

    /// The same for a button, which a press elsewhere or Escape disarms.
    pub(crate) fn button(&mut self, ui: &Ui, what: &str, button: &Pressed) -> bool {
        if self.waits_for(ui, what) {
            let elsewhere = ui.input(|input| {
                let at = input.pointer.interact_pos();
                let on = at.is_some_and(|at| button.rect.contains(at));
                input.pointer.any_pressed() && !on || input.key_pressed(Key::Escape)
            });
            if elsewhere {
                self.release();
            }
        }
        button.now && self.press(ui, what)
    }

    pub(crate) fn release(&mut self) {
        self.armed = None;
    }
}
