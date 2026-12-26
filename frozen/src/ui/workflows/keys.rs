//! The keys of the runs (`WorkflowInbox.tsx`'s `onKeyDown`): J and K move through the list, a
//! number arms a choice and Enter sends it. A field keeps its own keys, and so does the button
//! that has the keyboard; Escape leaves either.
//!
//! The rows and what they lead to are drawn for the pointer: with nothing focused, the keys here
//! are the list's.

use std::sync::Arc;

use eframe::egui::{Event, Id, Key, Modifiers, Ui};
use pluto_core::workflows::{Question, QuestionKey, Row};

use super::{Detour, Shown};
use crate::app::App;

/// The page as it was drawn last, which a key acts on.
pub(super) struct View<'a> {
    pub rows: &'a [Row],
    pub selected: Option<&'a Row>,
    pub shown: Option<&'a Shown>,
    /// The list and the detail take turns.
    pub narrow: bool,
}

/// What the keyboard asks of what is drawn next.
#[derive(Default)]
pub(super) struct Keyboard {
    /// A control had it as the last frame ended. By the time a page sees Escape, egui already took
    /// the keyboard from that control.
    held: bool,
    /// The picked row comes into view.
    pub reveal: bool,
    pub to_reason: bool,
    pub to_filter: bool,
    /// The answer goes in this frame, once the reason's field has what was typed in it.
    pub sends: bool,
    /// How far the detail scrolls down.
    pub scroll: f32,
}

/// Each question has its own, so that the keyboard does not pass from one to the next.
pub(super) fn reason_field(question: &QuestionKey) -> Id {
    Id::new(("workflow-reason", question))
}

pub(super) fn filter_field() -> Id {
    Id::new("workflow-filter")
}

/// Ctrl, or Cmd on a Mac, without the keys that make another chord of it.
pub(super) fn is_command_alone(modifiers: Modifiers) -> bool {
    modifiers.command && !modifiers.shift && !modifiers.alt
}

/// A plain key pressed in this frame, and whether it only goes on being held.
fn presses(ui: &Ui) -> Vec<(Key, bool)> {
    ui.input(|i| {
        let presses = i.events.iter().filter_map(|event| match event {
            Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } if !modifiers.command && !modifiers.ctrl && !modifiers.alt => Some((*key, *repeat)),
            _ => None,
        });
        presses.collect()
    })
}

/// Which choice a number picks.
fn number(key: Key) -> Option<usize> {
    let numbers = [
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ];
    numbers.iter().position(|number| *number == key)
}

impl App {
    /// Something stands over the page, and the keys are its own.
    pub(super) fn is_page_covered(&self, ui: &Ui) -> bool {
        // The sheet of a narrow window is no layer of egui's.
        self.sidebar_sheet_open || self.thread_covered(ui)
    }

    /// Takes the keys of the runs before anything is drawn, so that a field which gets the
    /// keyboard from one does not also write it.
    pub(super) fn workflow_keys(&mut self, ui: &Ui, view: &View) {
        self.workflows.keyboard.sends = false;
        let held = std::mem::take(&mut self.workflows.keyboard.held);
        if self.is_page_covered(ui) {
            return;
        }
        let focused = ui.memory(|m| m.focused());
        let ask = view.shown.and_then(|shown| shown.ask.as_ref());
        if ui.ctx().text_edit_focused() {
            let sends = ui.input_mut(|i| {
                let enter = i.events.iter().any(|event| {
                    matches!(event, Event::Key { key: Key::Enter, pressed: true, repeat: false,
                        modifiers, .. } if is_command_alone(*modifiers))
                });
                enter && i.consume_key(Modifiers::COMMAND, Key::Enter)
            });
            let field = ask.map(|ask| reason_field(&ask.key()));
            self.workflows.keyboard.sends = sends && focused == field;
            let down =
                |i: &mut eframe::egui::InputState| i.consume_key(Modifiers::NONE, Key::ArrowDown);
            if focused == Some(filter_field()) && ui.input_mut(down) {
                ui.memory_mut(|m| m.surrender_focus(filter_field()));
            }
            return;
        }
        for (key, repeat) in presses(ui) {
            if key == Key::Escape && held {
                continue;
            }
            // The control that has the keyboard answers these itself.
            let its_own = matches!(
                key,
                Key::Enter | Key::Space | Key::Tab | Key::ArrowUp | Key::ArrowDown
            );
            if focused.is_some() && its_own {
                continue;
            }
            if self.workflow_key(ui, key, repeat, view, ask) {
                ui.input_mut(|i| {
                    i.events.retain(|event| match event {
                        Event::Key { key: other, .. } => *other != key,
                        Event::Text(_) => false,
                        _ => true,
                    });
                });
            }
        }
    }

    fn workflow_key(
        &mut self,
        ui: &Ui,
        key: Key,
        repeat: bool,
        view: &View,
        ask: Option<&Arc<Question>>,
    ) -> bool {
        let View {
            rows,
            selected,
            shown,
            narrow,
        } = *view;
        let page = ui.ctx().content_rect().height() * 0.6;
        let state = &mut self.workflows;
        match key {
            Key::J | Key::ArrowDown | Key::K | Key::ArrowUp => {
                let back = matches!(key, Key::K | Key::ArrowUp);
                let from = selected.map(|row| &row.key);
                let to = Row::step(rows, from, back, |row| state.stops_at(row));
                let to = rows.iter().find(|row| Some(&row.key) == to.as_ref());
                if let Some(row) = to.filter(|row| Some(&row.key) != from) {
                    let row = row.clone();
                    // A control of the row that is left has nothing to do with the next one.
                    ui.memory_mut(|m| m.stop_text_input());
                    self.workflows.pick(row);
                }
            }
            Key::PageDown | Key::Space => state.keyboard.scroll = page,
            Key::PageUp => state.keyboard.scroll = -page,
            // Held down, a key that picks, sends or opens would do it more than once.
            _ if repeat => return false,
            Key::Escape => {
                if state.armed.take().is_none() && state.detour.take().is_none() {
                    if !(narrow && state.reading) {
                        return false;
                    }
                    state.reading = false;
                }
            }
            Key::Enter => {
                let Some(ask) = ask.filter(|_| state.armed.is_some()) else {
                    return false;
                };
                self.send_answer(ask);
            }
            Key::R => {
                if !ask.is_some_and(|ask| self.can_answer(&ask.key())) {
                    return false;
                }
                self.workflows.keyboard.to_reason = true;
            }
            Key::Slash => {
                state.keyboard.to_filter = true;
                state.reading = false;
            }
            Key::O => {
                let Some(row) = selected else {
                    return false;
                };
                match (&state.detour, &row.ask) {
                    (Some(Detour::Run(_)), _) => state.detour = None,
                    (_, Some(_)) => state.open_run(&row.run_id.clone()),
                    // The run is the detail already.
                    (_, None) => state.reading = true,
                }
            }
            Key::L => {
                let Some(shown) = shown else {
                    return false;
                };
                let links = self.workflow_links(selected, shown);
                let Some(first) = links.into_iter().next() else {
                    return false;
                };
                self.open_workflow_link(first.target);
            }
            _ => {
                let choice = number(key).and_then(|index| ask?.choices.get(index).cloned());
                let (Some(ask), Some(choice)) = (ask, choice) else {
                    return false;
                };
                self.arm_choice(ui, ask, &choice);
            }
        }
        true
    }

    /// Picks a choice without sending it. What had the keyboard gives it back, so that Enter
    /// confirms the choice instead of pressing a button.
    pub(super) fn arm_choice(
        &mut self,
        ui: &Ui,
        ask: &Arc<Question>,
        choice: &pluto_core::workflows::Choice,
    ) {
        let key = ask.key();
        if !(self.can_answer(&key) && self.workflows.was_read) {
            return;
        }
        ui.memory_mut(|m| m.stop_text_input());
        let state = &mut self.workflows;
        state.keyboard.to_reason = choice.needs_reason && state.reason(&key).trim().is_empty();
        state.armed = Some((key, choice.value.clone()));
    }

    /// Called once all is drawn.
    pub(super) fn remember_workflow_focus(&mut self, ui: &Ui) {
        self.workflows.keyboard.held = ui.memory(|m| m.focused().is_some());
    }
}
