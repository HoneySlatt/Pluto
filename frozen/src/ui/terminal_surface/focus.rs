//! Which terminal has the keyboard (`terminalFocus.ts`). egui's focus is its only owner: a terminal
//! takes it as a field does, and loses it to whatever is clicked, opened or drawn in its place.
//! Kept here: the wish to have it once drawn, what had it last in each thread, and what a dialog
//! took it from.

use std::collections::HashMap;

use eframe::egui::{Context, Event, EventFilter, Id, Order, Response, Ui};

use super::{Owner, Terminals};
use crate::app::{App, PanelTab};
use crate::ui::widgets;

/// The frames a wish waits for its terminal to be drawn. Later it would take the keyboard from
/// something else.
const WAIT: u64 = 2;

/// The keys egui moves its focus with, or gives it up on: a terminal's program has them.
const PROGRAM_KEYS: EventFilter = EventFilter {
    tab: true,
    horizontal_arrows: true,
    vertical_arrows: true,
    escape: true,
};

/// What a thread gives the keyboard back to.
#[derive(PartialEq)]
enum Holder {
    Composer,
    Terminal(String),
}

#[derive(Default)]
pub(super) struct Keyboard {
    /// The terminal to give it to, and the last frame to do so.
    wanted: Option<(String, u64)>,
    /// What had it last, by thread.
    last: HashMap<String, Holder>,
    /// Something is drawn over the thread, or in its place.
    covered: bool,
    /// The thread has it back once it is not.
    back: bool,
    /// What a dialog that opens takes it from.
    before: Before,
    /// The palette or a dialog was drawn in the last frame.
    dialog: bool,
    /// The key that closed it may be down still.
    answer_held: bool,
    /// The control that was given it as this frame began.
    given: Option<Id>,
}

/// What had the keyboard last while no dialog was open. A press on a button or in a menu takes it
/// from there before the dialog that the press opens does.
#[derive(Default)]
struct Before {
    /// Any control, one of a menu included, which goes with its menu.
    last: Option<Id>,
    /// A control of the page itself.
    page: Option<Id>,
}

impl Before {
    /// Called as a frame begins without a dialog. A press made while nothing has the keyboard shows
    /// that the one that took it opened none: whoever had it let it go, unless a menu is still open.
    fn note(&mut self, ctx: &Context, holder: Option<Id>) {
        if holder.is_some() {
            self.last = holder;
            let control = holder.and_then(|id| ctx.read_response(id));
            if control.is_some_and(|control| control.layer_id.order == Order::Background) {
                self.page = holder;
            }
            return;
        }
        let pressed = ctx.input(|i| {
            let press = |event: &Event| match event {
                Event::Key { pressed, .. } => pressed.then_some(None),
                Event::PointerButton { pos, pressed, .. } => pressed.then_some(Some(*pos)),
                _ => None,
            };
            i.events.iter().find_map(press)
        });
        let on_menu = |pos| {
            let layer = ctx.layer_id_at(pos);
            layer.is_some_and(|layer| layer.order != Order::Background)
        };
        if pressed.is_some_and(|at| !at.is_some_and(on_menu)) {
            *self = Self::default();
        }
    }

    /// The latest of them that is still on screen.
    fn control(&self, ctx: &Context) -> Option<Id> {
        let drawn = |id: &Id| ctx.read_response(*id).is_some();
        self.last.filter(drawn).or(self.page.filter(drawn))
    }
}

/// The id a terminal takes the keyboard with, by its key in [`Terminals`].
pub(super) fn field(key: &str) -> Id {
    Id::new(("terminal", key))
}

impl Terminals {
    /// The key of the terminal that takes the keyboard as `focused`.
    fn key_of(&self, focused: Id) -> Option<&String> {
        self.views.keys().find(|key| field(key) == focused)
    }

    fn has(&self, focused: Id) -> bool {
        self.key_of(focused).is_some()
    }
}

impl App {
    /// Whether a terminal has the keyboard.
    pub(crate) fn terminal_focused(&self) -> bool {
        self.focused_widget()
            .is_some_and(|focused| self.terminals.has(focused))
    }

    /// The id of the open thread's terminal that has the keyboard.
    pub(crate) fn focused_terminal(&self) -> Option<String> {
        let key = self.terminals.key_of(self.focused_widget()?)?;
        let (thread, id) = key.strip_prefix("term:")?.split_once('\0')?;
        (Some(thread) == self.selected.as_deref()).then(|| id.to_owned())
    }

    fn focused_widget(&self) -> Option<Id> {
        self.egui_ctx.as_ref()?.memory(|m| m.focused())
    }

    fn frame(&self) -> u64 {
        let ctx = self.egui_ctx.as_ref();
        ctx.map_or(0, Context::cumulative_pass_nr)
    }

    /// Gives the keyboard to a terminal, once it is drawn (`focusTerminal`).
    pub(crate) fn focus_terminal(&mut self, thread: &str, id: &str) {
        self.focus_terminal_of(format!("term:{thread}\0{id}"));
    }

    pub(super) fn focus_terminal_of(&mut self, key: String) {
        self.terminals.keyboard.wanted = Some((key, self.frame() + WAIT));
        if let Some(ctx) = &self.egui_ctx {
            ctx.request_repaint();
        }
    }

    /// `thread`'s drawer opened, closed or changed: its active terminal has the keyboard while it is
    /// open (`focusActiveDrawerTerminal`).
    pub(crate) fn focus_drawer(&mut self, thread: &str) {
        let drawer = self.drawers.get(thread).filter(|drawer| drawer.open);
        match drawer.map(|drawer| drawer.active.clone()) {
            Some(active) => self.focus_terminal(thread, &active),
            None => self.return_keyboard(),
        }
    }

    /// The panel shows a terminal it did not show: it has the keyboard
    /// (`focusActivePanelTerminal`).
    pub(crate) fn focus_panel_terminal(&mut self) {
        let Some(thread) = self.selected.clone() else {
            return;
        };
        let panel = self.panel();
        if let Some(PanelTab::Terminal {
            id, split, active, ..
        }) = panel.active_tab().filter(|_| panel.open)
        {
            let shown = std::iter::once(id).chain(split).nth(*active);
            self.focus_terminal(&thread, shown.unwrap_or(id));
        }
    }

    /// No terminal has the keyboard once drawn.
    pub(crate) fn forget_wanted_terminal(&mut self) {
        self.terminals.keyboard.wanted = None;
    }

    /// A thread or a draft opened.
    pub(crate) fn thread_opened(&mut self) {
        self.forget_wanted_terminal();
        self.return_keyboard();
    }

    /// Gives the keyboard to what had it last in the open thread, if it is still there, else to its
    /// open drawer, else to the composer (`restoreFocusOnThreadEnter`). A terminal it was just
    /// given to keeps it.
    pub(crate) fn return_keyboard(&mut self) {
        self.composer_focus.opened();
        let frame = self.frame();
        let wanted = self.terminals.keyboard.wanted.as_ref();
        if wanted.is_none_or(|(_, until)| frame > *until)
            && let Some(thread) = self.selected.clone()
            && let Some(id) = self.terminal_to_return_to(&thread)
        {
            self.focus_terminal(&thread, &id);
        }
    }

    fn terminal_to_return_to(&self, thread: &str) -> Option<String> {
        let drawer = self.drawers.get(thread).filter(|drawer| drawer.open);
        match self.terminals.keyboard.last.get(thread) {
            Some(Holder::Composer) => return None,
            Some(Holder::Terminal(last)) => {
                let panel = self.panel();
                let in_panel = matches!(
                    panel.active_tab().filter(|_| panel.open),
                    Some(PanelTab::Terminal { id, split, .. }) if id == last || split.contains(last)
                );
                let in_drawer = drawer.is_some_and(|drawer| {
                    let mut groups = drawer.groups.iter();
                    groups
                        .any(|group| group.ids.contains(last) && group.ids.contains(&drawer.active))
                });
                if in_panel || in_drawer {
                    return Some(last.clone());
                }
            }
            None => {}
        }
        drawer.map(|drawer| drawer.active.clone())
    }

    /// The composer's field has the keyboard.
    pub(crate) fn composer_has_keyboard(&mut self) {
        self.note_holder(Holder::Composer);
    }

    fn note_holder(&mut self, holder: Holder) {
        let Some(thread) = &self.selected else {
            return;
        };
        let last = &mut self.terminals.keyboard.last;
        if last.get(thread) != Some(&holder) {
            last.insert(thread.clone(), holder);
        }
    }

    /// Called as each frame starts. A page took the thread's place, or the palette or a dialog was
    /// drawn over it: the thread, the active one of two, has the keyboard back when it is gone. A
    /// dialog gives it back to any other control that had it, on every page. The key that closed it
    /// presses nothing more until it was let go.
    pub(crate) fn follow_keyboard(&mut self, ctx: &Context) {
        let away = self.settings_page.is_some() || self.page.is_some();
        // Until a dialog's layer is gone too, egui gives the keyboard to nothing under it.
        let dialog = self.palette.open || ctx.memory(|m| m.top_modal_layer().is_some());
        let was_dialog = std::mem::replace(&mut self.terminals.keyboard.dialog, dialog);
        if dialog {
            self.terminals.keyboard.answer_held = true;
        } else {
            if self.terminals.keyboard.answer_held {
                self.terminals.keyboard.answer_held = widgets::ignore_held_answers(ctx);
            }
            if was_dialog {
                self.leave_dialog(ctx, away);
            }
            let holder = self.focused_widget();
            self.terminals.keyboard.before.note(ctx, holder);
        }
        let covered = away || dialog;
        let keyboard = &mut self.terminals.keyboard;
        let was_covered = std::mem::replace(&mut keyboard.covered, covered);
        keyboard.back |= away;
        if covered {
            return;
        }
        if was_covered && keyboard.back {
            if self.panel_thread_active() {
                self.in_panel_pane(|app| app.composer_focus.opened());
            } else {
                self.return_keyboard();
            }
        }
        let holder = self.terminals.keyboard.before.control(ctx);
        self.terminals.keyboard.back = holder.is_some_and(|holder| self.is_of_a_thread(holder));
    }

    /// Whether `control` is a composer or a terminal, which a thread gives the keyboard back to.
    fn is_of_a_thread(&self, control: Id) -> bool {
        let fields = [self.cite.editor_id, self.field_beside()];
        fields.contains(&Some(control)) || self.terminals.has(control)
    }

    /// The palette or a dialog closed: the control that had the keyboard before it has it again,
    /// unless the answer led elsewhere.
    fn leave_dialog(&mut self, ctx: &Context, away: bool) {
        let control = self.terminals.keyboard.before.control(ctx);
        let Some(control) = control.filter(|control| away || !self.is_of_a_thread(*control)) else {
            return;
        };
        let wanted =
            !away && (self.composer_focus.wants() || self.terminals.keyboard.wanted.is_some());
        if !wanted && self.focused_widget().is_none() {
            ctx.memory_mut(|memory| memory.request_focus(control));
            self.terminals.keyboard.given = Some(control);
        }
    }

    /// Called as each frame ends.
    pub(crate) fn settle_keyboard(&mut self, ctx: &Context) {
        // It left in this very frame, and a screen reader is told of what the frame holds.
        if let Some(control) = self.terminals.keyboard.given.take()
            && ctx.viewport(|viewport| viewport.this_pass.widgets.get(control).is_none())
        {
            ctx.memory_mut(|memory| memory.surrender_focus(control));
        }
        // A dialog that closed gives the keyboard back once a frame was drawn without it.
        let layer = ctx.memory(|memory| memory.top_modal_layer());
        let drawn = |layer| {
            ctx.viewport(|viewport| viewport.this_pass.widgets.get_layer(layer).next().is_some())
        };
        if layer.is_some_and(|layer| !drawn(layer)) {
            ctx.request_repaint();
        }
    }

    /// Whether the terminal drawn as `response` has the keyboard in this frame: as a field, it
    /// takes it when pressed.
    pub(super) fn terminal_keyboard(
        &mut self,
        ui: &Ui,
        owner: Owner<'_>,
        response: &Response,
    ) -> bool {
        let frame = ui.ctx().cumulative_pass_nr();
        let wanted = &mut self.terminals.keyboard.wanted;
        let wanted = wanted.take_if(|(key, _)| field(key) == response.id);
        let wanted = wanted.is_some_and(|(_, until)| frame <= until);
        let mut has = ui.memory(|m| m.has_focus(response.id));
        // A tap of a touchpad is over before a frame shows it pressed.
        let pressed = response.is_pointer_button_down_on() || response.clicked();
        if (wanted || pressed) && !has {
            response.request_focus();
            // egui keeps its keys for it from the next frame on: before any is pressed.
            ui.ctx().request_repaint();
            has = true;
        }
        if !has {
            return false;
        }
        let mut keys = PROGRAM_KEYS;
        match owner {
            Owner::Thread { id, .. } => self.note_holder(Holder::Terminal(id.to_owned())),
            // Tab goes on to what follows on the page.
            Owner::Page { .. } => keys.tab = false,
        }
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, keys));
        true
    }
}
