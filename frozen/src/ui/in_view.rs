//! A long column of which only what is in view is laid out and painted: its cells, and the cells
//! inside them. Each keeps the height it was last drawn with; an estimate stands for it before
//! that. Heights that turn out other than thought above the view move the scroll offset with them,
//! so that what is read stays in place.
//!
//! The keyboard goes through all of it. A cell that is not drawn and has a control in it has a stop
//! of its own for Tab; what comes to the stop has the cell drawn, wherever it is, and goes on to the
//! first control in it, or to the last one when it comes backwards. The cell that holds the keyboard
//! stays drawn.

use std::collections::HashMap;

use eframe::egui::{
    self, FocusDirection, Id, LayerId, Rect, Sense, Ui, WidgetInfo, WidgetType, scroll_area::State,
    vec2,
};

/// How far out of view a cell is drawn already: its true height is known before it shows.
const AHEAD: f32 = 400.0;
/// Past it, the heights of the cells that are not in the column any more are forgotten.
const KEPT: usize = 20_000;
/// How many cells of a column are placed at once when any of them is in view.
const PART: usize = 64;
/// What is left between a control that the keyboard comes to and the edge of the view: its ring.
const ROOM: f32 = 4.0;
/// For how many passes a control the keyboard jumped to is kept in view, while the heights around
/// it become known.
const SETTLES: u64 = 4;

/// What is thought of a cell that was never drawn.
#[derive(Clone, Copy)]
pub(crate) struct Guess {
    pub height: f32,
    /// Whether something in it takes the keyboard.
    pub stops: bool,
}

/// What of a cell the keyboard goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    First,
    Last,
}

#[derive(Clone, Copy)]
struct Cell {
    height: f32,
    stops: bool,
    /// The passes it was last placed and last drawn in.
    placed: u64,
    drawn: u64,
    /// What had the keyboard in it when it was last drawn.
    focus: Option<Id>,
}

/// The cells of every column of a context, by their id.
#[derive(Clone, Default)]
struct Cells {
    cells: HashMap<Id, Cell>,
    /// How much what is above the view grew since `keep_in_place`.
    grown: f32,
    /// The stop that the keyboard was sent to, and what of its cell it goes to.
    heading: Option<(Id, End)>,
    /// The first control drawn since is what the keyboard goes to: how many widgets were drawn
    /// before.
    seeking: Option<usize>,
    /// The pass in which the keyboard last came to a stop.
    entered: u64,
    /// The control it jumped to, and in which pass: it is kept in view for a few.
    settling: Option<(Id, u64)>,
    /// Where a control was drawn that is to be in view, and what it is to be in view of.
    wanted: Option<(Rect, Rect)>,
}

fn cells<T>(ctx: &egui::Context, with: impl FnOnce(&mut Cells) -> T) -> T {
    ctx.data_mut(|data| with(data.get_temp_mut_or_default::<Cells>(Id::NULL)))
}

/// How many widgets were drawn in `layer` in this pass.
pub(crate) fn count_drawn(ctx: &egui::Context, layer: LayerId) -> usize {
    ctx.viewport(|viewport| viewport.this_pass.widgets.get_layer(layer).count())
}

/// The controls drawn in `layer` in this pass, past the first `from` widgets, in the order that Tab
/// goes through them.
pub(crate) fn controls(ctx: &egui::Context, layer: LayerId, from: usize) -> Vec<Id> {
    ctx.viewport(|viewport| {
        let drawn = viewport.this_pass.widgets.get_layer(layer).skip(from);
        drawn
            .filter(|widget| widget.enabled && widget.sense.is_focusable())
            .map(|widget| widget.id)
            .collect()
    })
}

/// Places a cell of a column at the cursor, `draw`n if it is in view.
pub(crate) fn cell(ui: &mut Ui, id: Id, guess: impl FnOnce() -> Guess, draw: impl FnOnce(&mut Ui)) {
    let ctx = ui.ctx().clone();
    let pass = ctx.cumulative_pass_nr();
    let (min, view) = (ui.cursor().min, ui.clip_rect());
    let known = cells(&ctx, |cells| cells.cells.get(&id).copied());
    let mut cell = known.unwrap_or_else(|| {
        let Guess { height, stops } = guess();
        Cell {
            height,
            stops,
            placed: pass,
            drawn: 0,
            focus: None,
        }
    });
    cell.placed = pass;
    let height = cell.height;
    let in_view = min.y + height >= view.top() - AHEAD && min.y <= view.bottom() + AHEAD;
    let focused = ctx.memory(|memory| memory.focused());
    // egui drops a selection whose ends it does not see, and takes the keyboard from a control that
    // is not drawn.
    let just_drawn = cell.drawn > 0 && cell.drawn + 1 >= pass;
    let selected = just_drawn
        && ctx
            .plugin::<egui::text_selection::LabelSelectionState>()
            .lock()
            .has_selection();
    let held = selected || cell.focus.is_some() && cell.focus == focused;
    let stop = id.with("stop");
    let layer = ui.layer_id();
    let mut comes = None;
    if focused == Some(stop) {
        let heading = cells(&ctx, |cells| cells.heading.take());
        let heading = heading.filter(|(at, _)| *at == stop);
        // egui itself sends it backwards from one frame to the next.
        comes = Some(heading.map_or(End::Last, |(_, end)| end));
    } else if cell.stops && is_sought(&ctx, layer) {
        comes = Some(End::First);
    } else if cell.stops && !in_view && !held {
        let place = Rect::from_min_size(min, vec2(ui.available_width(), height));
        let response = ui.interact(place, stop, Sense::focusable_noninteractive());
        let kind = WidgetType::Label;
        response.widget_info(|| WidgetInfo::labeled(kind, true, "More of the page"));
        if response.has_focus() {
            comes = cells(&ctx, |cells| {
                // What had nothing for the keyboard after all has it go on: one cell a pass, for
                // the frame to come in time.
                if std::mem::replace(&mut cells.entered, pass) == pass {
                    cells.heading = Some((stop, End::First));
                    return None;
                }
                Some(End::First)
            });
            if comes.is_none() {
                ctx.request_repaint();
            }
        }
    }
    if in_view || held || comes.is_some() {
        let before = cells(&ctx, |cells| cells.grown);
        let from = count_drawn(&ctx, layer);
        let at_stop = comes.is_some() && ctx.memory(|memory| memory.has_focus(stop));
        if at_stop && comes == Some(End::First) {
            cells(&ctx, |cells| cells.seeking = Some(from));
        }
        draw(ui);
        cell.height = ui.cursor().top() - min.y;
        cell.drawn = pass;
        if min.y + height <= view.top() {
            // What grew inside it is part of what it grew.
            cells(&ctx, |cells| {
                cells.grown = before + cell.height - height;
            });
        }
        let controls = controls(&ctx, layer, from);
        cell.stops = !controls.is_empty();
        if let Some(end) = comes {
            go_on(&ctx, &controls, end, at_stop.then_some(stop));
        }
        let focused = ctx.memory(|memory| memory.focused());
        cell.focus = focused.filter(|id| controls.contains(id));
    } else {
        ui.add_space(height);
    }
    cells(&ctx, |cells| {
        if cells.cells.len() >= KEPT {
            cells.cells.retain(|_, cell| cell.placed + 1 >= pass);
        }
        cells.cells.insert(id, cell);
    });
}

/// Whether the keyboard goes to the first control of what is being drawn, which has none so far.
fn is_sought(ctx: &egui::Context, layer: LayerId) -> bool {
    let from = cells(ctx, |cells| cells.seeking);
    from.is_some_and(|from| controls(ctx, layer, from).is_empty())
}

/// Sends the keyboard into a cell that was just drawn, whose `controls` are these; past it when it
/// has none and the keyboard came to its `stop`.
fn go_on(ctx: &egui::Context, controls: &[Id], end: End, stop: Option<Id>) {
    if end == End::First && cells(ctx, |cells| cells.seeking.is_none()) {
        // A cell inside it has it already.
        return;
    }
    let (control, onwards) = match end {
        End::First => (controls.first(), FocusDirection::Next),
        End::Last => (controls.last(), FocusDirection::Previous),
    };
    match (control, stop) {
        (Some(control), _) => {
            ctx.memory_mut(|memory| memory.request_focus(*control));
            let pass = ctx.cumulative_pass_nr();
            cells(ctx, |cells| {
                cells.seeking = None;
                // It may be the stop of a cell inside this one.
                cells.heading = Some((*control, end));
                cells.settling = Some((*control, pass));
            });
            ctx.request_discard("the keyboard went to what is out of view");
        }
        (None, Some(stop)) => {
            cells(ctx, |cells| cells.seeking = None);
            ctx.memory_mut(|memory| {
                memory.surrender_focus(stop);
                memory.move_focus(onwards);
            });
        }
        // Whatever comes next in the cell around it may have one.
        (None, None) => {}
    }
}

/// Draws a part of what a scroll area holds, and has the control in it that the keyboard has just
/// come to in view: where `ui` shows, which may be less than the area. `keep_in_place` moves there.
/// (`scroll_to_rect` counts from an offset that the pass it is called in may not be drawn at.)
pub(crate) fn follow<R>(ui: &mut Ui, draw: impl FnOnce(&mut Ui) -> R) -> R {
    let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
    let from = count_drawn(&ctx, layer);
    let result = draw(ui);
    let focused = ctx.memory(|memory| memory.focused());
    let Some(control) = focused.and_then(|id| ctx.read_response(id)) else {
        return result;
    };
    // The pointer comes to a control where it is: it does not make it move.
    let pointed = ctx.input(|i| i.pointer.any_down() || i.pointer.any_released());
    let settling = cells(&ctx, |cells| cells.settling);
    let jumped = settling.is_some_and(|(id, _)| id == control.id);
    if (jumped || control.gained_focus() && !pointed)
        && controls(&ctx, layer, from).contains(&control.id)
    {
        let wanted = Some((control.rect, ui.clip_rect()));
        cells(&ctx, |cells| cells.wanted = wanted);
    }
    result
}

/// Places a column of `count` cells from the cursor on. Those out of view cost nothing, however
/// many they are: `key` names each by what it shows, and the column has them in parts, each of
/// which is a cell.
pub(crate) fn column(
    ui: &mut Ui,
    count: usize,
    key: impl Fn(usize) -> Id,
    guess: impl Fn(usize) -> Guess,
    mut draw: impl FnMut(&mut Ui, usize),
) {
    let mut one = |ui: &mut Ui, place: usize| {
        cell(ui, key(place), || guess(place), |ui| draw(ui, place));
    };
    if count <= PART {
        (0..count).for_each(|place| one(ui, place));
        return;
    }
    let ctx = ui.ctx().clone();
    let known = |place: usize| {
        let known = cells(&ctx, |cells| cells.cells.get(&key(place)).copied());
        known.map_or_else(
            || guess(place),
            |cell| Guess {
                height: cell.height,
                stops: cell.stops,
            },
        )
    };
    for start in (0..count).step_by(PART) {
        let places = start..(start + PART).min(count);
        let part = key(start).with(("part", key(places.end - 1), places.len()));
        let whole = || {
            let cells = places.clone().map(known);
            let none = Guess {
                height: 0.0,
                stops: false,
            };
            cells.fold(none, |whole, cell| Guess {
                height: whole.height + cell.height,
                stops: whole.stops || cell.stops,
            })
        };
        cell(ui, part, whole, |ui| {
            places.clone().for_each(|place| one(ui, place));
        });
    }
}

/// To be called with a scroll area's id once its column is placed: keeps what is in view where it
/// was, unless the keyboard went elsewhere, and draws it anew at once when it had moved.
pub(crate) fn keep_in_place(ctx: &egui::Context, area: Id) {
    let pass = ctx.cumulative_pass_nr();
    let (mut shift, wanted, settling) = cells(ctx, |cells| {
        cells.settling = cells.settling.filter(|(_, at)| pass < at + SETTLES);
        let grown = std::mem::take(&mut cells.grown);
        (grown, cells.wanted.take(), cells.settling.is_some())
    });
    if settling {
        ctx.request_repaint();
    }
    if let Some((control, view)) = wanted {
        // Its end first: the start of one that is larger than the view matters more.
        shift += (control.bottom() + ROOM - shift - view.bottom()).max(0.0);
        shift -= (view.top() + shift + ROOM - control.top()).max(0.0);
    }
    if shift.abs() < 0.5 {
        return;
    }
    if let Some(mut state) = State::load(ctx, area) {
        state.offset.y = (state.offset.y + shift).max(0.0);
        state.store(ctx, area);
        ctx.request_discard("what is in view moved");
    }
}

/// What is in view stands `points` below where it was, as its caller knows from something in it:
/// `keep_in_place` moves by that, whatever is thought of what is above.
pub(crate) fn moved(ctx: &egui::Context, points: f32) {
    cells(ctx, |cells| cells.grown = points);
}

/// How many cells were placed in the last pass, drawn or not.
#[cfg(test)]
pub(crate) fn count_placed(ctx: &egui::Context) -> usize {
    cells(ctx, |cells| {
        let last = cells.cells.values().map(|cell| cell.placed).max();
        let cells = cells.cells.values();
        cells.filter(|cell| Some(cell.placed) == last).count()
    })
}

#[cfg(test)]
mod tests;
