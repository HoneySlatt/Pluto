//! An opened command's output, live while it runs (`CommandOutputPanel.tsx`): it follows the end
//! until the reader scrolls up, keeps the terminal's colours, and is as high as the reader makes
//! it, with the pointer or the keyboard.
//!
//! A command is subscribed to while its open row is drawn, and by one subscription however many
//! threads on screen show it. A closed row, a page or another thread in its place, and a
//! disconnection end it. The last outputs stay, so that a row scrolled away and back is as high as
//! it was. A server that does not stream leaves the output to `tool_images.rs`, once it is done.
//!
//! What it may cost is bounded: 64 Ki of text kept (`terminal_output`), a line wrapped once
//! (`rows`), and only the rows in sight laid out, "Select All" included.
//!
//! Not ported: the command's highlighting.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::text::LayoutJob;
use eframe::egui::{
    self, Color32, CornerRadius, Id, Key, Modifiers, Pos2, Rect, ScrollArea, Sense, Ui, UiBuilder,
    Vec2,
};
use pluto_core::command_output::{self, Command, CommandOutput};
use serde_json::Value;

use crate::app::App;
use crate::model::TurnItem;
use crate::protocol::Action;
use crate::theme;
use crate::ui::settings_parts::show_focus;
use crate::ui::widgets;

mod rows;

use rows::{LINE, Rows, TYPE};

/// The streams' keys start with it. Each opening has its own, so that what a closed one still
/// brings is not taken for the next one's.
const STREAM: &str = "command-output:";
/// The outputs kept once their rows are not drawn.
const KEPT: usize = 8;
/// `max-h-80`, and the bounds of a height set by hand.
const HEIGHT: f32 = 320.0;
const MIN_HEIGHT: f32 = 16.0;
const MAX_HEIGHT: f32 = 640.0;
/// `FOLLOW_SLACK_PX`: near enough to the end to follow it.
const FOLLOW_SLACK: f32 = 8.0;
const HANDLE: f32 = 12.0;
/// One press of an arrow, on the handle and in the text.
const RESIZE_STEP: f32 = 16.0;
const SCROLL_STEP: f32 = 40.0;
/// `line-clamp-4`: the rows of a long command until it is opened.
const COMMAND_ROWS: usize = 4;
const PAD: Vec2 = Vec2::new(12.0, 8.0);
/// Of the padding on the right, what the scroll bar takes.
const BAR: f32 = 8.0;
const GAP: f32 = 6.0;
const MORE: f32 = 20.0;

#[derive(Default)]
pub(crate) struct CommandOutputs {
    opened: HashMap<Command, Opened>,
    /// How many streams were opened, for their keys.
    asked: u64,
    /// Counts the frames, to know what the last one drew.
    frame: u64,
}

/// One command's output.
#[derive(Default)]
struct Opened {
    output: CommandOutput,
    stream: Option<String>,
    /// Why the output stopped coming. It is asked for again by hand, or when the row opens again.
    error: Option<String>,
    drawn: u64,
    /// How each thread that shows it does.
    views: HashMap<String, View>,
}

struct View {
    rows: Rows,
    offset: f32,
    /// Stays at the end as the output grows.
    follow: bool,
    /// How far it can scroll, and where it is, in the frame `drawn`.
    room: f32,
    place: Rect,
    drawn: u64,
    /// The last frame in which it took the wheel.
    turned: Option<u64>,
    /// The notice above the first line.
    above: f32,
    /// The height the reader chose.
    height: Option<f32>,
    /// While the handle is dragged: the pointer's distance under the height.
    grip: Option<f32>,
    /// The whole of a long command is shown.
    whole_command: bool,
    /// Rows drawn while text is selected stay drawn: egui drops a selection whose ends it does not
    /// see.
    pinned: Option<(usize, usize)>,
    /// Rows laid out and their bytes, for the tests.
    #[cfg(test)]
    laid_out: (usize, usize),
}

impl Default for View {
    fn default() -> Self {
        Self {
            rows: Rows::default(),
            offset: 0.0,
            follow: true,
            room: 0.0,
            place: Rect::NOTHING,
            drawn: 0,
            turned: None,
            above: 0.0,
            height: None,
            grip: None,
            whole_command: false,
            pinned: None,
            #[cfg(test)]
            laid_out: (0, 0),
        }
    }
}

impl View {
    fn scroll_to(&mut self, offset: f32) {
        self.offset = offset.clamp(0.0, self.room);
        self.follow = self.room - self.offset <= FOLLOW_SLACK;
    }
}

impl CommandOutputs {
    /// Another server: nothing of the last one's stays.
    pub(crate) fn forget_server(&mut self) {
        self.opened.clear();
    }

    /// The bytes read to wrap, the rows laid out and their bytes, and the lines walked, since the
    /// start.
    #[cfg(test)]
    pub(crate) fn cost(&self) -> [usize; 4] {
        let views = self
            .opened
            .values()
            .flat_map(|opened| opened.views.values());
        views.fold([0; 4], |[read, rows, bytes, walked], view| {
            [
                read + view.rows.read,
                rows + view.laid_out.0,
                bytes + view.laid_out.1,
                walked + view.rows.walked.get(),
            ]
        })
    }

    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.opened.len()
    }
}

impl App {
    /// Whether the output of `item` comes by a stream, while its row is open.
    pub(crate) fn streams_output(&self, item: &TurnItem) -> bool {
        item.kind == "command_execution" && command_output::streams(&self.state.config)
    }

    /// The opened command's body under its row, at `left`.
    pub(crate) fn command_output_body(
        &mut self,
        ui: &mut Ui,
        item: &TurnItem,
        left: f32,
        width: f32,
    ) {
        let (Some(command), Some(pane)) = (Command::of(item), self.selected.clone()) else {
            return;
        };
        self.follow_command(&command);
        let frame = self.command_outputs.frame;
        if let Some(opened) = self.command_outputs.opened.get_mut(&command) {
            // The top of the text stays in place, as when a row opens: the handle is under the
            // pointer, and the end of the thread must not carry it away.
            self.keep_scroll |= opened.show(ui, &pane, frame, item, left, width);
        }
    }

    /// Notes that `command` is drawn, and subscribes to it unless its output is there or on its
    /// way.
    fn follow_command(&mut self, command: &Command) {
        let connected = self.connected();
        let outputs = &mut self.command_outputs;
        let opened = outputs.opened.entry(command.clone()).or_default();
        opened.drawn = outputs.frame;
        let over = opened.output.done || opened.error.is_some();
        if !connected || over || opened.stream.is_some() {
            return;
        }
        outputs.asked += 1;
        let key = format!("{STREAM}{}", outputs.asked);
        opened.stream = Some(key.clone());
        self.send(Action::Stream {
            key,
            method: command_output::METHOD,
            payload: command.subscription(),
        });
    }

    /// A frame of a command's output, or the end of its stream; true when `key` was one.
    pub(crate) fn command_output_result(
        &mut self,
        key: &str,
        result: &Result<Value, String>,
    ) -> bool {
        if !key.starts_with(STREAM) {
            return false;
        }
        let mut opened = self.command_outputs.opened.values_mut();
        let asked = opened.find(|opened| opened.stream.as_deref() == Some(key));
        // Closed since: another opening has another key.
        let Some(opened) = asked else {
            return true;
        };
        match result {
            // The final output comes before the end, whatever became of the command.
            Ok(Value::Null) => opened.error = Some("The server stopped sending it.".into()),
            Ok(frame) => opened.error = opened.output.apply(frame).err(),
            Err(error) => opened.error = Some(error.clone()),
        }
        if opened.output.done || opened.error.is_some() {
            opened.stream = None;
            self.send(Action::StopStream(key.to_owned()));
        }
        true
    }

    /// The connection dropped: a row still open subscribes again once it is back.
    pub(crate) fn command_outputs_lost(&mut self) {
        for opened in self.command_outputs.opened.values_mut() {
            opened.stream = None;
            opened.error = None;
        }
        self.streams.retain(|(key, ..)| !key.starts_with(STREAM));
    }

    /// Ends the subscriptions of the commands that this frame did not draw, and lets go of the
    /// oldest ones.
    pub(crate) fn command_outputs_end_frame(&mut self) {
        let outputs = &mut self.command_outputs;
        let frame = outputs.frame;
        outputs.frame += 1;
        let mut stopped = Vec::new();
        let mut away = Vec::new();
        for (command, opened) in &mut outputs.opened {
            if opened.drawn == frame {
                continue;
            }
            stopped.extend(opened.stream.take());
            opened.error = None;
            away.push((opened.drawn, command.clone()));
        }
        if away.len() > KEPT {
            away.sort_by_key(|(drawn, _)| std::cmp::Reverse(*drawn));
            for (_, command) in &away[KEPT..] {
                outputs.opened.remove(command);
            }
        }
        for key in stopped {
            self.send(Action::StopStream(key));
        }
    }

    /// The wheel over an output of the thread being drawn, in the last frame: true when the output
    /// took it. At its end the wheel is the thread's, once what is left of the step that brought it
    /// there has passed.
    pub(crate) fn scroll_command_output(&mut self, ui: &Ui, wheel: f32) -> bool {
        let Some(pane) = &self.selected else {
            return false;
        };
        let outputs = &mut self.command_outputs;
        let last = outputs.frame.wrapping_sub(1);
        let views = outputs.opened.values_mut();
        let mut views = views.filter_map(|opened| opened.views.get_mut(pane));
        let under = views.find(|view| view.drawn == last && ui.rect_contains_pointer(view.place));
        let Some(view) = under else {
            return false;
        };
        let before = view.offset;
        view.scroll_to(before - wheel);
        let took = (view.offset - before).abs() > 0.01 || view.turned == Some(last);
        if took {
            view.turned = Some(outputs.frame);
        }
        took
    }
}

/// What is told under the text, or in its place when it is `empty`.
fn told(opened: &Opened, empty: bool) -> Option<(String, Color32)> {
    let muted = theme::muted_foreground();
    match &opened.error {
        Some(error) => {
            let lost = if empty { "" } else { "the rest of the " };
            Some((
                format!("Couldn't load {lost}output: {error}"),
                theme::error(),
            ))
        }
        None if opened.output.tails == 0 => Some(("Loading output…".into(), muted)),
        None if empty && opened.output.done => Some(("No output.".into(), muted)),
        None => None,
    }
}

impl Opened {
    /// Draws the command and its output for the thread `pane`; true when the reader resized it.
    fn show(
        &mut self,
        ui: &mut Ui,
        pane: &str,
        frame: u64,
        item: &TurnItem,
        left: f32,
        width: f32,
    ) -> bool {
        self.output.fold();
        let empty = self.output.terminal().is_empty();
        let told = told(self, empty);
        let view = self.views.entry(pane.to_owned()).or_default();
        view.drawn = frame;
        let id = ui.id().with(("command-output", &item.thread_id, &item.id));
        let room = (width - 2.0 * PAD.x).max(40.0);
        let line = |text: &str, color| {
            widgets::galley(ui, text, theme::mono(TYPE), color, LINE, f32::INFINITY)
        };
        let code = item.get("exitCode").as_i64().filter(|code| *code != 0);
        let code = code.map(|code| line(&format!("exit {code}"), theme::error()));
        let beside = code.as_ref().map_or(0.0, |code| code.size().x + 8.0);
        let command = item.str("input").map(str::trim).filter(|c| !c.is_empty());
        let command_color = theme::alpha(theme::foreground(), 0.85);
        let command = command.map(|command| {
            let mut job = LayoutJob::default();
            let format = widgets::format(theme::mono(TYPE), command_color, LINE);
            job.append(command, 0.0, format);
            job.wrap.max_width = (room - beside).max(40.0);
            if !view.whole_command {
                job.wrap.max_rows = COMMAND_ROWS;
            }
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        });
        let long = command.as_ref().is_some_and(|c| c.elided) || view.whole_command;

        let terminal = self.output.terminal();
        let told = told.map(|(text, color)| {
            let mut job = LayoutJob::default();
            let mut format = widgets::format(theme::mono(TYPE), color, LINE);
            format.italics = self.error.is_none();
            job.append(&text, 0.0, format);
            job.wrap.max_width = room;
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        });
        let mut content = 0.0;
        if !empty {
            let cell = ui.fonts_mut(|fonts| fonts.glyph_width(&theme::mono(TYPE), '0'));
            // Rounded: a width that holds eighty columns to a hair holds them.
            let columns = (room / cell + 0.01) as usize;
            let read = ((view.offset - view.above) / LINE).max(0.0) as usize;
            let read = (!view.follow).then_some(read);
            let moved = view.rows.sync(terminal, self.output.tails, columns, read);
            let above = if self.output.truncated() { LINE } else { 0.0 };
            // What is read stays in place, whatever becomes of the lines above it.
            view.offset += above - view.above + moved as f32 * LINE;
            view.above = above;
            content = above + view.rows.total() as f32 * LINE;
        }
        let tallest = (ui.ctx().content_rect().height() * 0.6).floor();
        let tallest = tallest.clamp(MIN_HEIGHT, MAX_HEIGHT);
        let output = match (empty, view.height) {
            (true, _) => 0.0,
            (false, Some(height)) => height.clamp(MIN_HEIGHT, tallest),
            (false, None) => content.min(HEIGHT),
        };

        let call = command.as_ref().map_or(0.0, |command| command.size().y);
        let call = call.max(code.as_ref().map_or(0.0, |code| code.size().y));
        let head = call + if long { MORE } else { 0.0 };
        let below = told.as_ref().map_or(0.0, |told| told.size().y);
        let below = below + if self.error.is_some() { MORE } else { 0.0 };
        if head + output + below == 0.0 {
            return false;
        }
        let gap = if head > 0.0 && output + below > 0.0 {
            GAP
        } else {
            0.0
        };
        // The handle takes the padding's place.
        let foot = match (empty, below > 0.0) {
            (true, _) => PAD.y,
            (false, true) => HANDLE + PAD.y,
            (false, false) => HANDLE,
        };
        let height = PAD.y + head + gap + output + below + foot;
        let size = Vec2::new(ui.available_width(), height);
        ui.add_space(4.0);
        let (row, _) = ui.allocate_exact_size(size, Sense::hover());
        let frame = Rect::from_min_size(Pos2::new(left, row.top()), Vec2::new(width, size.y));
        ui.painter()
            .rect_filled(frame, CornerRadius::same(6), theme::overlay(0.012));

        let mut at = frame.min + PAD;
        if let Some(command) = command {
            widgets::selectable_galley(ui, id.with("command"), at, command, command_color);
        }
        if let Some(code) = code {
            let corner = Pos2::new(at.x + room - code.size().x, at.y);
            ui.painter().galley(corner, code, theme::error());
        }
        at.y += call;
        if long {
            let place = Rect::from_min_size(at, Vec2::new(room, MORE));
            let label = if view.whole_command {
                "Show less"
            } else {
                "Show more"
            };
            if text_button(ui, place, id.with("more"), label) {
                view.whole_command = !view.whole_command;
            }
            at.y += MORE;
        }
        at.y += gap;
        let mut resized = false;
        if empty {
            view.place = Rect::NOTHING;
        } else {
            let place = Rect::from_min_size(at, Vec2::new(room, output));
            view.text(ui, id, &self.output, place, content);
            let handle = Pos2::new(frame.left(), place.bottom());
            let handle = Rect::from_min_size(handle, Vec2::new(width, HANDLE));
            resized = view.handle(ui, id.with("resize"), handle, output, tallest);
            at.y = handle.bottom();
        }
        if let Some(told) = told {
            let height = told.size().y;
            ui.painter().galley(at, told, theme::muted_foreground());
            at.y += height;
        }
        if self.error.is_some() {
            let place = Rect::from_min_size(at, Vec2::new(room, MORE));
            if text_button(ui, place, id.with("again"), "Try again") {
                // The next frame subscribes, as for a row that opens.
                self.error = None;
                ui.ctx().request_repaint();
            }
        }
        resized
    }
}

/// A button of the command's, no more than its `label`.
fn text_button(ui: &Ui, place: Rect, id: Id, label: &str) -> bool {
    let small = theme::font(12.0, theme::Weight::Regular);
    let width = widgets::text_width(ui, label, small.clone());
    let place = Rect::from_min_size(place.min, Vec2::new(width, place.height()));
    let response = ui.interact(place, id, Sense::click());
    widgets::name_button(&response, label);
    let color = if response.hovered() {
        theme::foreground()
    } else {
        theme::muted_foreground()
    };
    widgets::text_in(ui, place, label, small, color);
    show_focus(ui, &response, place, 3);
    response.clicked()
}

impl View {
    /// The rows in sight of the output, `content` high in all, in `place`.
    fn text(&mut self, ui: &mut Ui, id: Id, output: &CommandOutput, place: Rect, content: f32) {
        self.room = (content - place.height()).max(0.0);
        self.place = place.intersect(ui.clip_rect());
        self.offset = if self.follow {
            self.room
        } else {
            self.offset.clamp(0.0, self.room)
        };
        self.keys(ui, id.with("text"), place);
        let muted = theme::muted_foreground();
        let selection = ui.ctx().plugin::<widgets::CopyCleanup>();
        let (selecting, all, gathered) = {
            let plugin = selection.lock();
            (plugin.has_range, plugin.select_all, plugin.gathered())
        };
        // The bar is beside the text, in the padding.
        let beside = Rect::from_min_max(place.min, place.max + Vec2::new(BAR, 0.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(beside));
        child.set_clip_rect(beside.intersect(ui.clip_rect()));
        let scrolled = ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false])
            .vertical_scroll_offset(self.offset)
            .show_viewport(&mut child, |ui, viewport| {
                let origin = ui.max_rect().min;
                ui.allocate_exact_size(Vec2::new(place.width(), content), Sense::hover());
                if viewport.top() < self.above {
                    let mut notice = LayoutJob::default();
                    let mut format = widgets::format(theme::mono(TYPE), muted, LINE);
                    format.italics = true;
                    notice.append("Earlier output not shown", 0.0, format);
                    let notice = ui.fonts_mut(|fonts| fonts.layout_job(notice));
                    ui.painter().galley(origin, notice, muted);
                }
                let total = self.rows.total();
                let row = |y: f32| ((y - self.above) / LINE).max(0.0);
                let mut from = row(viewport.top()) as usize;
                let mut to = (row(viewport.bottom()).ceil() as usize).min(total);
                if selecting && let Some((first, last)) = self.pinned {
                    (from, to) = (from.min(first), to.max(last).min(total));
                }
                self.pinned = selecting.then_some((from, to));
                let jobs = self.rows.jobs(output.terminal(), from, to, muted);
                #[cfg(test)]
                {
                    self.laid_out.0 += jobs.len();
                    self.laid_out.1 += jobs.iter().map(|(_, job)| job.text.len()).sum::<usize>();
                }
                for (index, (row, job)) in jobs.into_iter().enumerate() {
                    let y = self.above + (from + index) as f32 * LINE;
                    let mut galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                    // Its height is rounded to the pixel. A copy puts a line break only between
                    // rows that do not overlap.
                    Arc::make_mut(&mut galley).rect.set_height(LINE - 0.5);
                    let at = origin + Vec2::new(0.0, y);
                    widgets::selectable_galley(ui, id.with(row), at, galley, muted);
                }
            });
        // "Select All" takes the text itself: what is out of sight is not laid out for it.
        if all && ui.input(|i| i.events.contains(&egui::Event::Copy)) {
            let whole = output.terminal().text();
            let whole = whole.trim_end_matches('\n').to_owned();
            selection.lock().gather_whole(gathered, whole);
        }
        // Its bar was dragged.
        let offset = scrolled.state.offset.y;
        if (offset - self.offset).abs() > 0.5 {
            self.scroll_to(offset);
            ui.ctx().request_repaint();
        }
    }

    /// The keyboard scrolls the text it is on, as in a page that scrolls.
    fn keys(&mut self, ui: &Ui, id: Id, place: Rect) {
        let sense = if self.room > 0.0 {
            Sense::focusable_noninteractive()
        } else {
            Sense::hover()
        };
        let response = ui.interact(place, id, sense);
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_role(egui::accesskit::Role::Region);
            node.set_label("Output");
        });
        if !response.has_focus() {
            return;
        }
        show_focus(ui, &response, place, 3);
        let page = (place.height() - LINE).max(LINE);
        if let Some(offset) = scrolled_by_keys(ui, id, self.offset, page, self.room) {
            self.scroll_to(offset);
        }
    }

    /// `OutputResizeHandle`: dragged, or moved by the arrows, Home and End; Enter or a double click
    /// gives the output its own height back. True when it changed.
    fn handle(&mut self, ui: &Ui, id: Id, place: Rect, height: f32, tallest: f32) -> bool {
        let response = ui.interact(place, id, Sense::click_and_drag());
        let label = "Resize command output";
        response
            .widget_info(|| egui::WidgetInfo::slider(response.enabled(), f64::from(height), label));
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_role(egui::accesskit::Role::Splitter);
            node.set_orientation(egui::accesskit::Orientation::Horizontal);
            node.set_min_numeric_value(f64::from(MIN_HEIGHT));
            node.set_max_numeric_value(f64::from(tallest.max(height)));
        });
        let focused = response.has_focus();
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        let color = if focused || response.is_pointer_button_down_on() {
            theme::primary()
        } else if response.hovered() {
            theme::muted_foreground()
        } else {
            theme::alpha(theme::muted_foreground(), 0.35)
        };
        let grip = Rect::from_center_size(place.center(), Vec2::new(32.0, 2.0));
        ui.painter().rect_filled(grip, CornerRadius::same(1), color);

        let before = self.height;
        let mut set = |to: f32| self.height = Some(to.clamp(MIN_HEIGHT, tallest).round());
        if response.drag_started()
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            self.grip = Some(origin.y - height);
        }
        if response.dragged()
            && let (Some(grip), Some(at)) = (self.grip, response.interact_pointer_pos())
        {
            set(at.y - grip);
        }
        if response.drag_stopped() {
            self.grip = None;
        }
        if focused {
            hold_arrows(ui, id);
            let moves = [
                (Key::ArrowUp, height - RESIZE_STEP),
                (Key::ArrowDown, height + RESIZE_STEP),
                (Key::Home, MIN_HEIGHT),
                (Key::End, tallest),
            ];
            for (key, to) in moves {
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
                    set(to);
                }
            }
        }
        let enter = focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        if enter || response.double_clicked() {
            self.height = None;
        }
        let changed = self.height != before;
        if changed {
            ui.ctx().request_repaint();
        }
        changed
    }
}

/// Where the keys pressed take the text `id`, which has the keyboard and is scrolled by `offset` out
/// of `room`: they do as in a page that scrolls, a `page` at a time for some. None without one.
pub(crate) fn scrolled_by_keys(ui: &Ui, id: Id, offset: f32, page: f32, room: f32) -> Option<f32> {
    hold_arrows(ui, id);
    let moves = [
        (Key::ArrowUp, -SCROLL_STEP),
        (Key::ArrowDown, SCROLL_STEP),
        (Key::PageUp, -page),
        (Key::PageDown, page),
        (Key::Home, f32::NEG_INFINITY),
        (Key::End, f32::INFINITY),
    ];
    let mut to = None;
    for (key, by) in moves {
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key)) {
            to = Some((to.unwrap_or(offset) + by).clamp(0.0, room));
        }
    }
    to
}

/// The arrows act on `id`, which has the keyboard, rather than leave it.
fn hold_arrows(ui: &Ui, id: Id) {
    let filter = egui::EventFilter {
        vertical_arrows: true,
        ..egui::EventFilter::default()
    };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
}
