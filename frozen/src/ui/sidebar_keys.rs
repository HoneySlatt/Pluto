//! The keyboard in the sidebar's list. As in T3, Tab goes through the rows and their buttons,
//! Enter or Space opens a thread and folds a group or a shelf, and F2 renames. T3 gives the arrows
//! to its search field, from the last row to the first; here the palette searches, so the rows take
//! them themselves. Escape lets go of the keyboard, and so does a row that opens its thread.
//!
//! The line in hand is held by what it is, not by its place: the list changes order as agents work,
//! and the next key must not fall on another thread.

use eframe::egui::{
    Context, Event, FocusDirection, Id, Key, Modifiers, PointerButton, Rect, Response, Sense, Ui,
};
use pluto_core::thread_groups::Section;

use crate::app::App;
use crate::model::Thread;
use crate::ui::drafts::DraftRow;
use crate::ui::settings_parts::{bring, show_focus};
use crate::ui::sidebar_layout::{Layout, Row, SECTIONS, is_shelf};
use crate::ui::widgets;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Draft,
    Heading(Section),
    Thread,
    /// The header of a shelf, Snoozed or Settled.
    Shelf(Section),
}

/// A line of the list: its kind, and the id of its draft, its group or its thread.
pub(crate) type Line<'a> = (Kind, &'a str);

/// The list's lines, from the top down. What is folded or filtered out is not one.
pub(crate) struct Lines<'a> {
    pub drafts: &'a [DraftRow],
    pub layout: &'a Layout,
}

impl<'a> Lines<'a> {
    fn has_header(&self, section: Section) -> bool {
        // Settled shows its header even when it is empty.
        section == Section::Settled
            || (section == Section::Snoozed && self.layout.block(section).threads > 0)
    }

    fn len(&self) -> usize {
        let sections = SECTIONS.map(|section| {
            self.layout.block(section).entries.len() + usize::from(self.has_header(section))
        });
        self.drafts.len() + sections.iter().sum::<usize>()
    }

    /// Where the rows of `section` begin.
    fn start(&self, section: Section) -> usize {
        let mut start = self.drafts.len();
        for before in SECTIONS {
            start += usize::from(self.has_header(before));
            if before == section {
                break;
            }
            start += self.layout.block(before).entries.len();
        }
        start
    }

    /// The line at `index`, and the section that lists it.
    fn get(&self, index: usize) -> Option<(Line<'a>, Section)> {
        if let Some(draft) = self.drafts.get(index) {
            return Some(((Kind::Draft, &draft.key), Section::Pinned));
        }
        for section in SECTIONS {
            let start = self.start(section);
            if self.has_header(section) && index + 1 == start {
                return Some(((Kind::Shelf(section), ""), section));
            }
            let at = index.checked_sub(start)?;
            let Some(entry) = self.layout.block(section).entries.get(at) else {
                continue;
            };
            let line = match &entry.row {
                Row::Heading(heading) => {
                    let group = &self.layout.headings[*heading].group;
                    (Kind::Heading(section), group.id.as_str())
                }
                Row::Thread(thread) | Row::Member { thread, .. } => {
                    (Kind::Thread, thread.id.as_str())
                }
            };
            return Some((line, section));
        }
        None
    }

    /// Where `line` is: `last`, where it was, as long as nothing moved.
    fn find(&self, line: Line, last: usize) -> Option<usize> {
        let is_at = |index: &usize| self.get(*index).is_some_and(|(at, _)| at == line);
        Some(last)
            .filter(is_at)
            .or_else(|| (0..self.len()).find(is_at))
    }
}

/// The line that has the keyboard, or one of its buttons has it.
pub(crate) struct Hand {
    kind: Kind,
    id: String,
    /// The control that has it.
    widget: Id,
    /// Its place among the lines, as it was last looked for.
    index: usize,
    /// How far down the list it was drawn, once it was.
    top: Option<f32>,
    in_sight: bool,
    /// The keyboard goes to it in the next frame, which draws it: given now, a screen reader would
    /// be told of a control that is not there, and accesskit ends the program for that.
    awaited: bool,
    /// Its thread's title is being typed: the keyboard comes back once it is.
    naming: bool,
    /// A menu or a dialog was open over the list as this frame began: it may have taken the keyboard.
    covered: bool,
    /// The pass that last met it.
    pass: u64,
}

impl Hand {
    fn line(&self) -> Line<'_> {
        (self.kind, &self.id)
    }
}

/// The control of `line` in the list that `ui` draws, where `section` lists it.
pub(crate) fn line_id(ui: &Ui, (kind, id): Line, section: Section) -> Id {
    match kind {
        Kind::Draft => ui.id().with(("draft-row", id)),
        Kind::Heading(section) => ui.id().with(("group-heading", (section as usize, id))),
        Kind::Thread if is_shelf(section) => ui.id().with(("thread-slim", id)),
        Kind::Thread => ui.id().with(("thread-card", id)),
        Kind::Shelf(section) => ui.id().with(("section", section as usize)),
    }
}

/// Has `row`, which opened what it lists, give up the keyboard: what is typed next is for the thread,
/// whose composer takes it (`useFocusComposerOnThreadOpen`).
pub(crate) fn let_go(ui: &Ui, row: &Response) {
    ui.memory_mut(|memory| memory.surrender_focus(row.id));
}

/// How many lines down the arrows ask to go.
fn arrows(ui: &Ui) -> isize {
    let pressed = |key| {
        ui.input(|input| {
            let presses = input.events.iter().filter(|event| {
                matches!(event, Event::Key { key: other, pressed: true, modifiers, .. }
                    if *other == key && modifiers.is_none())
            });
            presses.count() as isize
        })
    };
    let (down, up) = (pressed(Key::ArrowDown), pressed(Key::ArrowUp));
    if down + up + pressed(Key::ArrowLeft) + pressed(Key::ArrowRight) > 0 {
        // egui would move the keyboard to whatever control stands nearest on that side.
        ui.memory_mut(|memory| memory.move_focus(FocusDirection::None));
    }
    down - up
}

impl App {
    /// Whether something over the list, or done in it with the pointer, answers the keys first.
    fn list_is_busy(&self, ui: &Ui) -> bool {
        self.list_is_covered(ui)
            || self.menu_open()
            || self.sidebar_drag.is_some()
            || self.sidebar_sweep.is_some()
    }

    /// Whether `control`, a line of the list or a button in one, was pressed. What is over the list
    /// has the keyboard's presses.
    pub(crate) fn pressed(&self, ui: &Ui, control: &Response) -> bool {
        control.clicked_by(PointerButton::Primary) || (control.clicked() && !self.list_is_busy(ui))
    }

    /// Whether `line`, or one of its buttons, has the keyboard.
    pub(crate) fn holds(&self, line: Line) -> bool {
        let hand = self.organize.hand.as_ref();
        hand.is_some_and(|hand| hand.line() == line)
    }

    /// Notes that the keyboard is on `line`, when `control`, the line or a button of it, has it.
    pub(crate) fn hold(&mut self, ui: &Ui, control: &Response, line: Line) {
        if !control.has_focus() {
            return;
        }
        let pass = ui.ctx().cumulative_pass_nr();
        match &mut self.organize.hand {
            Some(hand) if hand.line() == line => {
                hand.widget = control.id;
                hand.pass = pass;
            }
            hand => {
                *hand = Some(Hand {
                    kind: line.0,
                    id: line.1.to_owned(),
                    widget: control.id,
                    index: 0,
                    top: None,
                    in_sight: false,
                    awaited: false,
                    naming: false,
                    covered: false,
                    pass,
                });
            }
        }
    }

    /// A button of `thread`'s row: it says `name` to a screen reader, and shows when it has the
    /// keyboard, which it then shares with its row.
    pub(crate) fn thread_button(
        &mut self,
        ui: &Ui,
        control: &Response,
        rect: Rect,
        name: &str,
        thread: &Thread,
    ) {
        widgets::name_button(control, name);
        show_focus(ui, control, rect, 6);
        self.hold(ui, control, (Kind::Thread, &thread.id));
    }

    /// Brings `line`, drawn at `rect`, into view when the keyboard has just come to it, or when it
    /// moved while it was in sight. The wheel may leave it behind.
    pub(crate) fn follow_line(&mut self, ui: &Ui, line: Line, rect: Rect) {
        let hand = self.organize.hand.as_mut();
        let Some(hand) = hand.filter(|hand| hand.line() == line) else {
            return;
        };
        let top = rect.top() - ui.min_rect().top();
        let moved = hand.top.is_none_or(|before| (before - top).abs() > 0.5);
        let follows = moved && (hand.top.is_none() || hand.in_sight);
        hand.top = Some(top);
        hand.in_sight = follows || ui.clip_rect().intersects(rect);
        if follows {
            bring(ui, rect.expand(3.0));
            ui.ctx().request_repaint();
        }
    }

    /// The row of `section`, out of the `shown` ones, that has the keyboard and must be drawn all
    /// the same: egui takes the keyboard from a control that is not. Without a key to answer, it
    /// is kept by hand instead: what such a row shows could ask for frames that nobody sees.
    pub(crate) fn line_out_of_sight(
        &mut self,
        ui: &Ui,
        lines: &Lines,
        section: Section,
        shown: &std::ops::Range<usize>,
        place: impl Fn(usize) -> Rect,
    ) -> Option<usize> {
        let hand = self.organize.hand.as_ref()?;
        let at = hand.index.checked_sub(lines.start(section))?;
        let known = at < lines.layout.block(section).entries.len();
        if !known || shown.contains(&at) {
            return None;
        }
        self.keep_line(ui, section, place(at)).then_some(at)
    }

    /// Keeps the keyboard on the line in hand, out of sight at `rect`. Returns whether it must be
    /// drawn to answer a key.
    pub(crate) fn keep_line(&mut self, ui: &Ui, section: Section, rect: Rect) -> bool {
        let pressed = |event: &Event| matches!(event, Event::Key { pressed: true, .. });
        if ui.input(|input| input.events.iter().any(pressed)) {
            return true;
        }
        let Some(hand) = &self.organize.hand else {
            return false;
        };
        let (kind, id) = (hand.kind, hand.id.clone());
        let line = (kind, id.as_str());
        let control = ui.interact(rect, line_id(ui, line, section), Sense::click());
        self.hold(ui, &control, line);
        self.follow_line(ui, line, rect);
        false
    }

    /// Has the keyboard go to the line at `index`.
    fn take_line(&mut self, ui: &Ui, lines: &Lines, index: usize) {
        let known = self.organize.hand.take();
        let Some((line, section)) = lines.get(index) else {
            return;
        };
        let known = known.filter(|hand| hand.line() == line);
        self.organize.hand = Some(Hand {
            kind: line.0,
            id: line.1.to_owned(),
            widget: line_id(ui, line, section),
            index,
            top: known.as_ref().and_then(|hand| hand.top),
            in_sight: known.is_some_and(|hand| hand.in_sight),
            awaited: true,
            naming: false,
            covered: false,
            pass: ui.ctx().cumulative_pass_nr(),
        });
        ui.ctx().request_repaint();
    }

    /// Has the keyboard go to the line of the open thread, or of the open draft, else to the first
    /// one. Whether the list, drawn in this pass, has lines.
    pub(crate) fn hold_open_line(&mut self, ctx: &Context) -> bool {
        let pass = ctx.cumulative_pass_nr();
        if self.organize.lines_at != Some(pass) {
            return false;
        }
        let (kind, id) = match &self.selected {
            Some(thread) => (Kind::Thread, thread.clone()),
            None => (Kind::Draft, self.draft_key.clone()),
        };
        self.organize.hand = Some(Hand {
            kind,
            id,
            widget: Id::NULL,
            index: 0,
            top: None,
            in_sight: false,
            awaited: true,
            covered: false,
            naming: false,
            pass,
        });
        ctx.request_repaint();
        true
    }

    /// Before the list is drawn: finds the line in hand again.
    pub(crate) fn find_hand(&mut self, ui: &Ui, lines: &Lines) {
        self.organize.lines_at = Some(ui.ctx().cumulative_pass_nr());
        let covered = self.list_is_covered(ui) || self.any_card_snooze_open();
        let Some(hand) = &mut self.organize.hand else {
            return;
        };
        hand.covered = covered;
        // The list was not on screen meanwhile.
        if hand.pass + 1 < ui.ctx().cumulative_pass_nr() {
            self.organize.hand = None;
            return;
        }
        let widget = hand.widget;
        let mut focused = ui.memory(|memory| memory.focused());
        if focused.is_none() && !hand.naming && ui.input(|i| i.key_pressed(Key::Escape)) {
            // egui let go of the keyboard already. The key first closes what is over the list, or
            // gives up what is being done in it.
            if self.list_is_busy(ui) || !self.selection.is_empty() {
                ui.memory_mut(|memory| memory.request_focus(widget));
                focused = Some(widget);
            } else {
                self.organize.hand = None;
                // The sheet closes with the same key.
                if !self.mobile {
                    ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
                }
                return;
            }
        }
        let Some(hand) = &mut self.organize.hand else {
            return;
        };
        if let Some(index) = lines.find(hand.line(), hand.index) {
            hand.index = index;
        } else if hand.awaited || focused == Some(widget) {
            // It left the list: the line that comes in its place, or the last one.
            let index = hand.index.min(lines.len() - 1);
            self.take_line(ui, lines, index);
        } else {
            self.organize.hand = None;
        }
        // Before any line is drawn, so that a key of this frame falls on it.
        let Some(hand) = self.organize.hand.as_mut().filter(|hand| hand.awaited) else {
            return;
        };
        if let Some((line, section)) = lines.get(hand.index) {
            hand.widget = line_id(ui, line, section);
            hand.awaited = false;
            ui.memory_mut(|memory| memory.request_focus(hand.widget));
        }
    }

    /// Once the list is drawn: moves to another line when the arrows ask for it.
    pub(crate) fn move_hand(&mut self, ui: &Ui, lines: &Lines) {
        let focused = ui.memory(|memory| memory.focused());
        let renaming = self.renaming.as_ref().map(|(id, _)| id.as_str());
        let Some(hand) = &mut self.organize.hand else {
            return;
        };
        let index = hand.index;
        if hand.pass != ui.ctx().cumulative_pass_nr() {
            if hand.kind == Kind::Thread && renaming == Some(&hand.id) {
                hand.naming = true;
                hand.pass = ui.ctx().cumulative_pass_nr();
            } else if focused == Some(hand.widget) || (hand.naming && focused.is_none()) {
                // The button is gone, the row changed its look with its section, or the title is
                // typed.
                self.take_line(ui, lines, index);
            } else if hand.covered {
                // The line and its buttons stay for when the menu or the dialog closes.
                hand.pass = ui.ctx().cumulative_pass_nr();
            } else {
                self.organize.hand = None;
            }
            return;
        }
        let (kind, id) = (hand.kind, hand.id.clone());
        let steps = arrows(ui);
        if self.list_is_busy(ui) {
            return;
        }
        if kind == Kind::Thread && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F2)) {
            let mut threads = self.state.threads.iter();
            if let Some(thread) = threads.find(|thread| thread.id == id).cloned() {
                self.start_rename(&thread);
            }
            return;
        }
        if steps == 0 {
            return;
        }
        // A line just come to does not know its place yet.
        if let Some(from) = lines.find((kind, &id), index) {
            let to = (from as isize + steps).rem_euclid(lines.len() as isize);
            self.take_line(ui, lines, to as usize);
        }
    }
}
