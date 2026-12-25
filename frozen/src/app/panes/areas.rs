//! F6 goes round the parts of the window, as in T3 (`workspaceFocus.ts`): the threads, the
//! conversation, its composer, the right panel, with the same two for a thread it shows, and the
//! terminals; in the settings, their sections and the page. A part gives the keyboard back to what
//! had it last there, while that is in sight, else to its main control.
//!
//! A key only makes a wish, granted once the frame is drawn, to a control that is in it: a screen
//! reader told of one that is not there ends the program (accesskit).

use std::collections::HashMap;

use eframe::egui::accesskit::Role;
use eframe::egui::{Event, EventFilter, Id, Pos2, Rect, Response, Sense, Ui};

use super::Side;
use crate::app::layout::{Layout, Place};
use crate::app::{App, PanelTab};
use crate::theme;

/// The passes that a wish made in the palette waits for it to be gone.
const WAIT: u64 = 4;

/// The keys that scroll a conversation, which egui would move the keyboard with.
const SCROLL_KEYS: EventFilter = EventFilter {
    tab: false,
    horizontal_arrows: true,
    vertical_arrows: true,
    escape: false,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Area {
    Threads,
    /// A thread's conversation, or the page in its place.
    Content(Side),
    Composer(Side),
    /// The right panel, but for the thread it shows.
    Panel,
    Terminal,
    /// The settings' two: their sections, and the one that is open.
    Sections,
    Settings,
}

/// The parts on screen and where they are, in the order the key goes through them.
type Places = Vec<(Area, Rect)>;

#[derive(Default)]
pub(super) struct Areas {
    /// The one that had the keyboard last, or was pressed last.
    latest: Option<Area>,
    /// What had the keyboard last in each.
    holders: HashMap<Area, Id>,
    wish: Option<Wish>,
    /// The conversation that takes the keyboard as it is drawn.
    conversation: Option<Side>,
}

struct Wish {
    forward: bool,
    /// The last pass that grants it: later it would take the keyboard from something else.
    until: u64,
}

/// The part that holds `at`: the smallest, since the composer lies over its conversation.
fn area_at(places: &Places, at: Pos2) -> Option<Area> {
    let holding = places.iter().filter(|(_, place)| place.contains(at));
    let smallest = holding.min_by(|(_, a), (_, b)| a.area().total_cmp(&b.area()));
    smallest.map(|(area, _)| *area)
}

fn conversation_id(side: Side, thread: &str) -> Id {
    Id::new(("conversation", side, thread))
}

fn current_row() -> Id {
    Id::new("current-row")
}

/// Notes the row of a list that stands for what is open (`aria-current`): F6 goes to it.
pub(crate) fn mark_current(row: &Response) {
    let drawn = (row.ctx.cumulative_pass_nr(), row.id);
    row.ctx
        .data_mut(|data| data.insert_temp(current_row(), drawn));
}

/// What takes the keyboard in `area` and is in sight.
fn controls(ui: &Ui, places: &Places, area: Area) -> Vec<(Id, Rect)> {
    ui.ctx().viewport(|viewport| {
        let drawn = viewport.this_pass.widgets.get_layer(ui.layer_id());
        let taking = drawn.filter(|control| {
            // An edge to drag is no control for the keyboard.
            let dragged = control.sense.senses_drag() && !control.sense.senses_click();
            control.enabled
                && control.sense.is_focusable()
                && !dragged
                && control.interact_rect.is_positive()
                && area_at(places, control.interact_rect.center()) == Some(area)
        });
        taking.map(|control| (control.id, control.rect)).collect()
    })
}

/// The first of `controls` as one reads them: a toolbar may be drawn from its end.
fn first<'a>(controls: impl Iterator<Item = &'a (Id, Rect)>) -> Option<Id> {
    let place = |rect: &Rect| (rect.center().y.round() as i32, rect.left().round() as i32);
    let first = controls.min_by_key(|(_, rect)| place(rect));
    first.map(|(id, _)| *id)
}

impl App {
    /// `workspace.focusNext` and `workspace.focusPrevious`. Nothing under a dialog, a menu or the
    /// sheet of a narrow window takes the keyboard.
    pub(crate) fn go_round(&mut self, ui: &Ui, forward: bool) {
        let focused = ui.memory(|memory| memory.focused());
        // The composer keeps the keyboard while it proposes commands and files.
        let writes =
            focused.is_some() && [self.cite.editor_id, self.field_beside()].contains(&focused);
        let covered = self.sidebar_sheet_open
            || self.menu_open()
            || self.list_is_covered(ui)
            || (!writes && self.floats_over(ui));
        if !covered {
            let until = ui.ctx().cumulative_pass_nr();
            self.panes.areas.wish = Some(Wish { forward, until });
        }
    }

    /// `queueWorkspaceFocusFromPalette`: the palette, where it was asked for, closes first.
    pub(crate) fn go_round_after_palette(&mut self, forward: bool) {
        if let Some(ctx) = &self.egui_ctx {
            let until = ctx.cumulative_pass_nr() + WAIT;
            self.panes.areas.wish = Some(Wish { forward, until });
        }
    }

    /// Called once the window is drawn: notes which part has the keyboard, and gives it to another
    /// when a key asked for that.
    pub(crate) fn follow_areas(&mut self, ui: &Ui, window: Rect) {
        let press = ui.input(|i| i.pointer.interact_pos().filter(|_| i.pointer.any_pressed()));
        let focused = ui.memory(|memory| memory.focused());
        let areas = &self.panes.areas;
        let known = areas.latest.and_then(|area| areas.holders.get(&area)) == focused.as_ref();
        if areas.wish.is_none() && press.is_none() && (focused.is_none() || known) {
            return;
        }
        let places = self.places(window);
        // What is pressed in a menu or a dialog over a part is not in it.
        let on_window = |at: &Pos2| {
            let over = ui.ctx().layer_id_at(*at);
            over.is_none_or(|layer| layer == ui.layer_id())
        };
        let pressed = press.filter(on_window).and_then(|at| area_at(&places, at));
        let areas = &mut self.panes.areas;
        areas.latest = pressed.or(areas.latest);
        if let Some(focused) = focused
            && let Some(area) = self.area_of(ui, &places, focused)
        {
            self.panes.areas.latest = Some(area);
            self.panes.areas.holders.insert(area, focused);
        }
        let Some(wish) = self.panes.areas.wish.take() else {
            return;
        };
        // Until the palette's layer is gone too, egui gives the keyboard to nothing under it.
        let waits = wish.until > ui.ctx().cumulative_pass_nr();
        if waits && (self.palette.open || self.floats_over(ui)) {
            self.panes.areas.wish = Some(wish);
            ui.ctx().request_repaint();
            return;
        }
        self.move_on(ui, &places, wish.forward);
    }

    /// The threads on screen.
    fn conversations(&self) -> impl Iterator<Item = (Side, &str)> {
        let beside = self.panes.parked.as_ref();
        let beside = beside.and_then(|pane| pane.selected.as_deref());
        let main = self.selected.as_deref().map(|id| (Side::Main, id));
        main.into_iter().chain(beside.map(|id| (Side::Panel, id)))
    }

    /// The part that `control` is in, when it was drawn in this pass and not over the window.
    fn area_of(&self, ui: &Ui, places: &Places, control: Id) -> Option<Area> {
        // The middle of a conversation may lie under its composer.
        for (side, thread) in self.conversations() {
            if control == conversation_id(side, thread) {
                return Some(Area::Content(side));
            }
        }
        let (layer, at) = ui.ctx().viewport(|viewport| {
            let drawn = viewport.this_pass.widgets.get(control)?;
            Some((drawn.layer_id, drawn.interact_rect.center()))
        })?;
        (layer == ui.layer_id()).then(|| area_at(places, at))?
    }

    fn places(&self, window: Rect) -> Places {
        if self.settings_page.is_some() {
            let split = window.left() + theme::SIDEBAR_WIDTH;
            let (list, page) = window.split_left_right_at_x(split);
            return vec![(Area::Sections, list), (Area::Settings, page)];
        }
        let Some(layout) = self.panes.layout else {
            return Vec::new();
        };
        let Layout { main, place, .. } = layout;
        let mut places = Vec::new();
        if layout.docked {
            places.push((Area::Threads, layout.sidebar));
        }
        let mut terminal = None;
        // Over the main view, the panel hides it, all of it or its middle.
        if !matches!(place, Place::Over | Place::Alone) {
            let thread = self.page.is_none();
            let shown = thread && self.current_thread().is_some();
            let drawer = self.drawer_height(main.height()).filter(|_| shown);
            let (view, below) = main.split_top_bottom_at_y(main.bottom() - drawer.unwrap_or(0.0));
            terminal = drawer.map(|_| (Area::Terminal, below));
            places.push((Area::Content(Side::Main), view));
            let composer = self.composer_rect.filter(|_| thread);
            places.extend(composer.map(|rect| (Area::Composer(Side::Main), rect)));
        }
        if let Some(panel) = self.panes.panel.filter(|_| place != Place::Closed) {
            if let Some(pane) = &self.panes.parked {
                let thread = panel.with_min_y(panel.top() + theme::TOPBAR_HEIGHT);
                places.push((Area::Content(Side::Panel), thread));
                let composer = pane.composer_rect;
                places.extend(composer.map(|rect| (Area::Composer(Side::Panel), rect)));
            }
            places.push((Area::Panel, panel));
        }
        places.extend(terminal);
        places
    }

    /// Gives the keyboard to the part after the one that had it last, or to the one before. One
    /// where nothing takes it is passed over.
    fn move_on(&mut self, ui: &Ui, places: &Places, forward: bool) {
        let count = places.len();
        let latest = self.panes.areas.latest;
        let from = places.iter().position(|(area, _)| Some(*area) == latest);
        // From nowhere, it goes to the first part, or to the last one.
        let from = from.unwrap_or(if forward { count.wrapping_sub(1) } else { 0 });
        for step in 1..=count {
            let step = if forward { step } else { count - step };
            let area = places[(from + step) % count].0;
            if !self.enter(ui, places, area) {
                continue;
            }
            self.panes.areas.latest = Some(area);
            match area {
                Area::Content(side) | Area::Composer(side) => self.panes.active = side,
                Area::Terminal => self.panes.active = Side::Main,
                Area::Threads | Area::Panel | Area::Sections | Area::Settings => {}
            }
            ui.ctx().request_repaint();
            return;
        }
    }

    /// Gives the keyboard to `area`. Whether something there takes it.
    fn enter(&mut self, ui: &Ui, places: &Places, area: Area) -> bool {
        let controls = controls(ui, places, area);
        let has = |id: &Id| controls.iter().any(|(control, _)| control == id);
        let holder = self.panes.areas.holders.get(&area).copied().filter(has);
        if holder.is_none() && self.enter_as_drawn(ui, area) {
            return true;
        }
        let control = holder.or_else(|| match area {
            Area::Threads | Area::Sections => {
                let (pass, id) = ui.data(|data| data.get_temp::<(u64, Id)>(current_row()))?;
                Some(id).filter(|id| pass == ui.ctx().cumulative_pass_nr() && has(id))
            }
            Area::Composer(Side::Main) => self.cite.editor_id.filter(has),
            Area::Composer(Side::Panel) => self.field_beside().filter(has),
            // What the panel shows, before its tabs.
            Area::Panel => {
                let tabs = self.panes.panel?.top() + theme::TOPBAR_HEIGHT;
                let shown = controls.iter();
                first(shown.filter(|(_, rect)| rect.center().y > tabs))
            }
            Area::Content(_) | Area::Terminal | Area::Settings => None,
        });
        let control = control.or_else(|| first(controls.iter()));
        if let Some(control) = control {
            ui.memory_mut(|memory| memory.request_focus(control));
        }
        control.is_some()
    }

    /// Has the main control of `area` take the keyboard as it is drawn, in the next frame: the line
    /// of the open thread, which may be out of sight, a conversation or a terminal.
    fn enter_as_drawn(&mut self, ui: &Ui, area: Area) -> bool {
        match area {
            Area::Threads => self.hold_open_line(ui.ctx()),
            Area::Content(side) if self.conversation_is_drawn(ui, side) => {
                self.panes.areas.conversation = Some(side);
                true
            }
            Area::Panel if matches!(self.panel().active_tab(), Some(PanelTab::Terminal { .. })) => {
                self.focus_panel_terminal();
                true
            }
            Area::Terminal => {
                let thread = self.selected.clone().unwrap_or_default();
                self.focus_drawer(&thread);
                true
            }
            _ => false,
        }
    }

    fn conversation_is_drawn(&self, ui: &Ui, side: Side) -> bool {
        let mut shown = self.conversations().filter(|(at, _)| *at == side);
        shown.next().is_some_and(|(_, thread)| {
            let id = conversation_id(side, thread);
            ui.ctx()
                .viewport(|viewport| viewport.this_pass.widgets.get(id).is_some())
        })
    }

    /// The conversation of `thread`, drawn at `rect`, as something the keyboard can be on: the
    /// arrows and the page keys scroll it. F6 alone brings it there, Tab goes by, and what is typed
    /// is for the composer. Given back while it has the keyboard.
    pub(crate) fn conversation_control(
        &mut self,
        ui: &Ui,
        rect: Rect,
        thread: &str,
    ) -> Option<Response> {
        let side = if self.panes.drawing {
            Side::Panel
        } else {
            Side::Main
        };
        let id = conversation_id(side, thread);
        let wanted = &mut self.panes.areas.conversation;
        let wanted = wanted.take_if(|wanted| *wanted == side).is_some();
        let typed = |event: &Event| matches!(event, Event::Text(_) | Event::Paste(_));
        let typed = ui.input(|i| i.events.iter().any(typed));
        let has = !typed && (wanted || ui.memory(|memory| memory.has_focus(id)));
        let sense = if has {
            Sense::focusable_noninteractive()
        } else {
            // egui takes the keyboard from it.
            Sense::hover()
        };
        let control = ui.interact(rect, id, sense);
        if !has {
            return None;
        }
        if wanted {
            control.request_focus();
            // egui keeps its keys for it from the next frame on: before any is pressed.
            ui.ctx().request_repaint();
        }
        ui.memory_mut(|memory| memory.set_focus_lock_filter(id, SCROLL_KEYS));
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_role(Role::Region);
            node.set_label("Conversation");
        });
        Some(control)
    }
}
