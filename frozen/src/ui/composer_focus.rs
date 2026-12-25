//! The composer's hold on the keyboard. In T3 the prompt, a question's own answer and every thread
//! share one editor, which takes the focus when a thread opens (`useFocusComposerOnThreadOpen.ts`).
//! Here each has a field of its own, so the focus goes from one to the next: what is typed after a
//! send, or once a question is answered, is never lost. Not over an approval, which a message
//! declines: its field is the reader's to take, by a click or Tab.

use eframe::egui::{Event, Id, Ui};

/// How long its cursor, and a terminal's, blinks after the last input, in seconds: past it, it stays still, so that
/// nothing is redrawn while nothing happens.
pub(crate) const BLINK_FOR: f64 = 10.0;

/// The frames a new field waits for the focus. A menu that opened the thread still holds it for a
/// frame or two after it closed; a name being edited keeps it.
const WAIT: u8 = 3;

#[derive(Default)]
pub(crate) struct ComposerFocus {
    /// The field drawn last: none when it takes no text.
    field: Option<Id>,
    /// The approval drawn last over the field.
    approval: Option<String>,
    waits: u8,
    /// egui's time of the last input.
    last_input: f64,
}

/// Whether text was typed or pasted while nothing has the keyboard: it is for the composer, as in T3
/// (`shouldTypeToFocusComposer`). What acts on a key alone, such as a question's options, took it
/// before.
pub(crate) fn typed_to_nobody(ui: &Ui) -> bool {
    let typed = |event: &Event| matches!(event, Event::Text(_) | Event::Paste(_));
    ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.events.iter().any(typed))
}

impl ComposerFocus {
    /// Something opened the thread or the draft on screen, whose field may be the one already there.
    pub(crate) fn opened(&mut self) {
        self.waits = WAIT;
    }

    /// Whether the field is about to take the keyboard.
    pub(crate) fn wants(&self) -> bool {
        self.waits > 0
    }

    /// Called on every frame, before `follow` or `pass`, with the approval that shows over `field`.
    /// As it comes, a field that `holds_nothing` gives the keyboard up: it had most likely taken it
    /// by itself. One that holds a text is being written in, and keeps it.
    pub(crate) fn approval(
        &mut self,
        ui: &Ui,
        shown: Option<&String>,
        field: Id,
        holds_nothing: bool,
    ) {
        if self.approval.as_ref() == shown {
            return;
        }
        self.approval = shown.cloned();
        if shown.is_some() && holds_nothing {
            ui.memory_mut(|m| m.surrender_focus(field));
        }
    }

    /// Called on every frame with the field about to be drawn, none when it takes no text or is the
    /// reader's to take.
    pub(crate) fn follow(&mut self, ui: &mut Ui, field: Option<Id>) {
        let before = self.field;
        if before != field {
            self.field = field;
            self.waits = WAIT;
        }
        if let Some(field) = field
            && self.waits > 0
        {
            let holder = ui.memory(|m| m.focused());
            if holder.is_none() || holder == before || holder == Some(field) {
                self.waits = 0;
                ui.memory_mut(|m| m.request_focus(field));
            } else {
                self.waits -= 1;
                ui.ctx().request_repaint();
            }
        }
        self.rest(ui);
    }

    /// `follow`, for the thread that is not the active one: a field that changes there does not take
    /// the keyboard, neither now nor once a press makes that thread the active one.
    pub(crate) fn pass(&mut self, ui: &mut Ui, field: Option<Id>) {
        self.field = field;
        self.waits = 0;
        self.rest(ui);
    }

    /// The text cursor of the field about to be drawn stays still once nothing was typed for a
    /// while.
    fn rest(&mut self, ui: &mut Ui) {
        let (now, input) = ui.input(|i| (i.time, !i.raw.events.is_empty()));
        if input {
            self.last_input = now;
        }
        ui.visuals_mut().text_cursor.blink = now - self.last_input < BLINK_FOR;
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui;
    use egui_kittest::Harness;

    use super::*;

    /// What a screen of the client draws: a name to edit, and one of the composer's fields.
    #[derive(Default)]
    struct Screen {
        focus: ComposerFocus,
        field: Option<&'static str>,
        name: String,
        naming: bool,
        prompt: String,
    }

    fn screen(field: Option<&'static str>, naming: bool) -> Harness<'static, Screen> {
        let state = Screen {
            field,
            naming,
            ..Screen::default()
        };
        Harness::new_ui_state(
            |ui, state: &mut Screen| {
                if state.naming {
                    ui.add(egui::TextEdit::singleline(&mut state.name).id(Id::new("name")))
                        .request_focus();
                }
                let field = state.field.map(Id::new);
                state.focus.follow(ui, field);
                if let Some(field) = field {
                    ui.add(egui::TextEdit::singleline(&mut state.prompt).id(field));
                }
            },
            state,
        )
    }

    fn holder(harness: &Harness<'_, Screen>) -> Option<Id> {
        harness.ctx.memory(|m| m.focused())
    }

    #[test]
    fn the_keyboard_follows_the_composer_from_field_to_field() {
        let mut harness = screen(Some("draft"), false);
        harness.run_steps(2);
        assert_eq!(holder(&harness), Some(Id::new("draft")));
        // The draft was sent: its thread opens, and what is typed at once goes to it.
        harness.state_mut().field = Some("thread");
        harness.step();
        harness.event(egui::Event::Text("more".into()));
        harness.step();
        assert_eq!(harness.state().prompt, "more");
        // A click elsewhere takes the keyboard away; opening the same thread again gives it back.
        harness.ctx.memory_mut(|m| m.stop_text_input());
        harness.run_steps(2);
        assert_eq!(holder(&harness), None);
        harness.state_mut().focus.opened();
        harness.step();
        assert_eq!(holder(&harness), Some(Id::new("thread")));
        // An approval takes no text; the prompt has the keyboard back after it.
        harness.state_mut().field = None;
        harness.run_steps(2);
        assert_eq!(holder(&harness), None);
        harness.state_mut().field = Some("thread");
        harness.run_steps(2);
        assert_eq!(holder(&harness), Some(Id::new("thread")));
    }

    #[test]
    fn a_name_being_edited_keeps_the_keyboard() {
        let mut harness = screen(Some("thread"), true);
        harness.run_steps(5);
        assert_eq!(holder(&harness), Some(Id::new("name")));
        // Nor is it taken once the name is done, long after the thread opened.
        harness.state_mut().naming = false;
        harness.run_steps(5);
        assert_eq!(holder(&harness), None);
    }

    #[test]
    fn a_menu_that_closes_as_it_opens_a_thread_gives_the_keyboard_up() {
        let mut harness = screen(None, true);
        harness.run_steps(2);
        let state = harness.state_mut();
        state.naming = false;
        state.field = Some("thread");
        harness.run_steps(3);
        assert_eq!(holder(&harness), Some(Id::new("thread")));
    }

    #[test]
    fn its_cursor_stops_blinking_when_nothing_is_typed() {
        let mut harness = screen(Some("thread"), false);
        harness.event(egui::Event::Text("a".into()));
        harness.step();
        let redraws = |harness: &Harness<'_, Screen>| {
            harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
                < std::time::Duration::from_secs(1)
        };
        harness.run_steps(2);
        assert!(redraws(&harness), "it blinks after an input");
        while harness.ctx.time() < 2.0 * BLINK_FOR {
            harness.step();
        }
        assert!(!redraws(&harness), "nothing is drawn at rest");
    }
}
