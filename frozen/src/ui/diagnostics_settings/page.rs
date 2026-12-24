//! The page as it is drawn, from the server's answers alone. What the user does comes back as
//! `Act`s, which the client carries out once the page is drawn.
//!
//! The tables keep to the page's width: in a narrow one the columns that matter least go, and a
//! long text stands under its row.

use eframe::egui::{
    self, Color32, CornerRadius, Id, Pos2, Rect, Sense, Ui, UiBuilder, Vec2,
    text::{LayoutJob, TextFormat},
};
use pluto_core::access::{DIAGNOSTICS_READ, ENVIRONMENT_MAINTAIN};
use pluto_core::diagnostics::{
    Bar, History, Process, Processes, Signal, Traces, UNKNOWN, Used, WINDOWS, Window, cpu_time,
    duration, percent, pid, process_name, short_trace,
};

use super::{Asked, DiagnosticsSettings, LongText};
use crate::app::App;
use crate::protocol::UNKNOWN_REQUEST;
use crate::theme::{self, Weight, font};
use crate::ui::content_search::grouped;
use crate::ui::settings::{format_bytes, relative_time_label};
use crate::ui::settings_parts::{
    BUTTON, Button, Look, PAD, Sheet, Tone, bring, hairline, icon_button, told, wrapped,
};
use crate::ui::usage::segmented;
use crate::ui::widgets;

/// `py-2` around a line, in the tables of processes.
const ROW: f32 = 36.0;
const HEADER: f32 = 32.0;
const GAP: f32 = 12.0;
/// `max-h-[min(64vh,44rem)]`, for the tables of processes.
const TALLEST: f32 = 704.0;
/// The searches in the settings lead to these.
pub(crate) const PROCESSES_TARGET: &str = "live-processes";
pub(crate) const HISTORY_TARGET: &str = "resource-history";
pub(crate) const TRACES_TARGET: &str = "trace-diagnostics";

enum Act {
    RefreshProcesses,
    RefreshHistory,
    RefreshTraces,
    Look(Window),
    /// Hides a process's children, or shows them.
    Fold(u64),
    Signal(Process, Signal),
    /// Shows a long text whole, or cut.
    Whole(LongText),
    OpenLogs,
}

/// How wide a column is.
#[derive(Clone, Copy)]
enum Wide {
    /// In points.
    Of(f32),
    /// Its part of what the others leave.
    Share(f32),
}

struct Column {
    title: &'static str,
    wide: Wide,
    /// Its numbers stand at its end.
    right: bool,
    /// The table's width from which it is there.
    from: f32,
}

const fn column(title: &'static str, wide: Wide, from: f32) -> Column {
    Column {
        title,
        wide,
        right: false,
        from,
    }
}

const fn figures(title: &'static str, width: f32, from: f32) -> Column {
    Column {
        title,
        wide: Wide::Of(width),
        right: true,
        from,
    }
}

/// Where each column stands, or `None` for one that has no room.
type Places = Vec<Option<(f32, f32)>>;

fn places(columns: &[Column], left: f32, width: f32) -> Places {
    let there = |column: &&Column| width >= column.from;
    let shown: Vec<&Column> = columns.iter().filter(there).collect();
    let gaps = GAP * shown.len().saturating_sub(1) as f32;
    let fixed = shown.iter().map(|column| match column.wide {
        Wide::Of(width) => width,
        Wide::Share(_) => 0.0,
    });
    let shares = shown.iter().map(|column| match column.wide {
        Wide::Of(_) => 0.0,
        Wide::Share(share) => share,
    });
    let rest = (width - gaps - fixed.sum::<f32>()).max(0.0) / shares.sum::<f32>().max(1.0);
    let mut at = left;
    let place = |column: &Column| {
        there(&column).then(|| {
            let start = at;
            at += match column.wide {
                Wide::Of(width) => width,
                Wide::Share(share) => share * rest,
            };
            let end = at;
            at += GAP;
            (start, end)
        })
    };
    columns.iter().map(place).collect()
}

/// One row of a table being drawn.
struct Cells<'a> {
    id: Id,
    places: &'a Places,
    columns: &'a [Column],
    top: f32,
    height: f32,
}

impl Cells<'_> {
    fn place(&self, index: usize) -> Option<Rect> {
        let (left, right) = self.places[index]?;
        let corner = Pos2::new(left, self.top);
        Some(Rect::from_min_max(
            corner,
            Pos2::new(right, self.top + self.height),
        ))
    }

    /// Figures, in a face where they all have one width.
    fn figure(&self, ui: &Ui, index: usize, text: &str, color: Color32) {
        if let Some(place) = self.place(index) {
            let mono = theme::mono(12.0);
            let width = widgets::text_width(ui, text, mono.clone());
            let place = if self.columns[index].right {
                Rect::from_min_max(
                    Pos2::new(place.right() - width - 1.0, place.top()),
                    place.max,
                )
            } else {
                place
            };
            widgets::text_in(ui, place, text, mono, color);
        }
    }

    fn text(&self, ui: &Ui, index: usize, text: &str, weight: Weight, color: Color32) {
        if let Some(place) = self.place(index) {
            let id = self.id.with(index);
            told(ui, place, id, text, font(12.0, weight), color, None);
        }
    }
}

/// The line above a section.
struct Top<'a> {
    title: &'static str,
    /// When it was last read, as the server wrote it.
    read_at: Option<&'a str>,
    /// It is being asked for.
    pending: bool,
    /// What the button to ask again is called, and does.
    refresh: (&'static str, Act),
    /// The room to leave before them.
    before: f32,
}

/// A table of what the traces hold.
struct Table<'a, T> {
    title: &'static str,
    columns: &'a [Column],
    /// Said while the entries come, then when there are none.
    empty: [&'static str; 2],
    entries: Option<&'a [T]>,
    long: Option<Long<T>>,
}

/// A text of any length: its column, where an entry has it, and what tells that entry from another
/// with the same text once the server is asked again.
struct Long<T> {
    column: usize,
    of: fn(&T) -> &String,
    key: fn(&T) -> &String,
    /// Its lines until it is asked for whole, and the button that asks.
    lines: usize,
    more: &'static str,
}

struct Page<'a> {
    state: &'a DiagnosticsSettings,
    now: chrono::DateTime<chrono::Utc>,
    connected: bool,
    /// The connection may signal the processes.
    maintain: bool,
    /// The traces' folder can be opened, or why not.
    logs: Result<(), &'static str>,
    /// The most a table of processes takes.
    tallest: f32,
    /// The keyboard has just come to the row being drawn.
    reached: bool,
    acts: Vec<Act>,
}

impl App {
    /// The page, from `top`. Returns where its last card ends.
    pub(crate) fn diagnostics_page(&mut self, ui: &mut Ui, left: f32, top: f32, width: f32) -> f32 {
        if !self.diagnostics.open {
            // It is asked for as the next frame begins.
            ui.ctx().request_repaint();
        }
        let refusal = if !self.access.may(DIAGNOSTICS_READ) {
            Some("This connection does not have access to diagnostics and usage.")
        } else if !self.connected() && self.diagnostics.processes.answer.is_none() {
            Some("Connect an environment to see diagnostics.")
        } else {
            None
        };
        if let Some(refusal) = refusal {
            let at = Pos2::new(left + PAD, top);
            let muted = theme::muted_foreground();
            return top + wrapped(ui, at, refusal, 14.0, muted, width - 2.0 * PAD);
        }
        let logs = if self.logs_folder().is_none() {
            Err("The server does not say where its logs are.")
        } else if !self.access.may("orchestration:operate") {
            Err("This connection does not have the orchestration:operate scope.")
        } else if self.preferred_editor().is_none() {
            Err("No installed editors found.")
        } else {
            Ok(())
        };
        let mut page = Page {
            state: &self.diagnostics,
            now: self.now,
            connected: self.connected(),
            maintain: self.access.may(ENVIRONMENT_MAINTAIN),
            logs,
            tallest: (ui.ctx().content_rect().height() * 0.64).min(TALLEST),
            reached: false,
            acts: Vec::new(),
        };
        let mut sheet = Sheet::new(left, top, width);
        let targets = [
            (PROCESSES_TARGET, page.processes(&mut sheet, ui)),
            (HISTORY_TARGET, page.history(&mut sheet, ui)),
            (TRACES_TARGET, page.traces(&mut sheet, ui)),
        ];
        let acts = page.acts;
        for (target, card) in targets {
            self.settings_target_row(ui, target, card);
        }
        for act in acts {
            self.do_in_diagnostics(act);
            // What it wants is asked for as the next frame begins.
            ui.ctx().request_repaint();
        }
        sheet.y - 32.0
    }

    fn logs_folder(&self) -> Option<&str> {
        self.state.config["observability"]["logsDirectoryPath"].as_str()
    }

    fn do_in_diagnostics(&mut self, act: Act) {
        let page = &mut self.diagnostics;
        match act {
            Act::RefreshProcesses => page.processes.wanted = true,
            Act::RefreshHistory => page.history.wanted = true,
            Act::RefreshTraces => page.traces.wanted = true,
            Act::Look(window) => {
                page.window = window;
                page.history = Asked {
                    wanted: true,
                    ..Asked::default()
                };
            }
            Act::Fold(pid) => {
                if !page.closed.remove(&pid) {
                    page.closed.insert(pid);
                }
            }
            Act::Signal(process, signal) => page.question = Some((process, signal)),
            Act::Whole(text) => {
                if !page.whole.remove(&text) {
                    page.whole.insert(text);
                }
            }
            Act::OpenLogs => {
                let folder = self.logs_folder().map(str::to_owned);
                if let (Some(folder), Some(editor)) = (folder, self.preferred_editor()) {
                    self.open_in_editor(&folder, editor);
                }
            }
        }
    }
}

/// A count, or a dash for one the server left out.
fn count(value: f64) -> String {
    if value.is_finite() {
        grouped(value as usize)
    } else {
        UNKNOWN.into()
    }
}

fn bytes(value: f64) -> String {
    if value.is_finite() {
        format_bytes(value)
    } else {
        UNKNOWN.into()
    }
}

/// `formatShortProcessName`.
fn short_name(command: &str) -> String {
    let name = process_name(command);
    if name.chars().count() <= 42 {
        return name.to_owned();
    }
    let start: String = name.chars().take(39).collect();
    format!("{start}...")
}

/// A stat's label and value, what it means, and its color when it calls for a look.
struct Stat {
    label: &'static str,
    value: String,
    about: String,
    color: Color32,
}

fn stat(label: &'static str, value: Option<String>, about: &str) -> Stat {
    Stat {
        label,
        // `"..."` until the first answer.
        value: value.unwrap_or_else(|| "...".into()),
        about: about.to_owned(),
        color: theme::foreground(),
    }
}

impl Page<'_> {
    /// A section's title, when it was last read, and the button to ask again. Returns where the
    /// room before them ends.
    fn heading(&mut self, sheet: &mut Sheet, ui: &mut Ui, top: Top) -> Pos2 {
        let small = font(11.0, Weight::Regular);
        let muted = theme::alpha(theme::muted_foreground(), 0.8);
        let words = match top.read_at {
            None => "Checking".to_owned(),
            Some(at) => match relative_time_label(at, self.now) {
                when if when.is_empty() => "Checked unavailable".into(),
                when => format!("Checked {when}"),
            },
        };
        let checked = widgets::text_width(ui, &words, small.clone());
        let width = top.before + checked + 6.0 + BUTTON;
        let end = sheet.heading(ui, top.title, width);
        let icon = Rect::from_min_size(Pos2::new(end.x - BUTTON, end.y + 2.0), Vec2::splat(BUTTON));
        let (name, act) = top.refresh;
        let enabled = !top.pending && self.connected;
        let id = Id::new(("diagnostics", name));
        if icon_button(ui, icon, id, "refresh-cw", name, enabled).clicked() {
            self.acts.push(act);
        }
        let left = icon.left() - 6.0 - checked;
        let line = Rect::from_min_max(Pos2::new(left, end.y), Pos2::new(icon.left(), end.y + 28.0));
        widgets::text_in(ui, line, &words, small, muted);
        Pos2::new(left - 6.0, end.y)
    }

    /// `StatsGrid`: four figures on a line, or two lines of two.
    fn stats(&self, sheet: &mut Sheet, ui: &Ui, stats: [Stat; 4]) {
        const CELL: f32 = 66.0;
        sheet.divide(ui);
        let across = if sheet.width >= 640.0 { 4 } else { 2 };
        let cell = sheet.width / across as f32;
        for (index, stat) in stats.iter().enumerate() {
            let (column, row) = (index % across, index / across);
            let corner = Pos2::new(
                sheet.left + column as f32 * cell,
                sheet.y + row as f32 * CELL,
            );
            if column > 0 {
                let edge = Rect::from_min_size(corner, Vec2::new(1.0, CELL));
                let color = crate::ui::settings::row_divider();
                ui.painter().rect_filled(edge, 0.0, color);
            }
            if row > 0 {
                hairline(ui, corner.x + 1.0, corner.x + cell - 1.0, corner.y);
            }
            let line = Rect::from_min_size(
                corner + Vec2::new(PAD, 12.0),
                Vec2::new(cell - 2.0 * PAD, 16.0),
            );
            let small = font(11.0, Weight::Medium);
            let muted = theme::alpha(theme::muted_foreground(), 0.8);
            let label = stat.label.to_uppercase();
            let width = widgets::text_in(ui, line, &label, small, muted);
            if !stat.about.is_empty() {
                let info = Rect::from_min_size(
                    Pos2::new(line.left() + width + 5.0, line.top()),
                    Vec2::splat(16.0),
                );
                theme::paint_icon(ui, "info", info, 12.0, muted);
                // The words too: a small target is hard to point at.
                let place = Rect::from_min_max(line.min, info.max);
                ui.interact(place, Id::new(("stat", stat.label)), Sense::hover())
                    .on_hover_text(&stat.about);
            }
            let value = Rect::from_min_size(
                corner + Vec2::new(PAD, 30.0),
                Vec2::new(cell - 2.0 * PAD, 24.0),
            );
            widgets::text_in(ui, value, &stat.value, theme::mono_bold(18.0), stat.color);
        }
        sheet.y += CELL * (stats.len() / across) as f32;
    }

    /// What went wrong: with the answer itself, or with asking for it.
    fn troubles<T>(
        &self,
        sheet: &mut Sheet,
        ui: &Ui,
        asked: &Asked<T>,
        said: Option<(Tone, &str)>,
    ) {
        if let Some((tone, words)) = said {
            sheet.say(ui, tone, words);
        }
        if let Some(failure) = &asked.failure {
            if failure == UNKNOWN_REQUEST {
                let words = "This server does not say it: it is older than this version of Pluto. \
                             Update it to see it here.";
                sheet.say(ui, Tone::Quiet, words);
            } else {
                sheet.say(ui, Tone::Error, failure);
            }
        }
        if !self.connected {
            let words = "Not connected to the server: this is what it said last.";
            sheet.say(ui, Tone::Quiet, words);
        }
    }

    /// The columns' titles, over their rows. Returns where the columns stand.
    fn header(&self, sheet: &mut Sheet, ui: &Ui, columns: &[Column]) -> Places {
        sheet.divide(ui);
        let places = places(columns, sheet.left + PAD, sheet.width - 2.0 * PAD);
        let muted = theme::alpha(theme::muted_foreground(), 0.8);
        for (column, place) in columns.iter().zip(&places) {
            if let Some((left, right)) = *place {
                let small = font(11.0, Weight::SemiBold);
                let title = column.title.to_uppercase();
                let width = widgets::text_width(ui, &title, small.clone());
                let left = if column.right {
                    right - width - 1.0
                } else {
                    left
                };
                let line = Rect::from_min_max(
                    Pos2::new(left, sheet.y),
                    Pos2::new(right + 1.0, sheet.y + HEADER),
                );
                widgets::text_in(ui, line, &title, small, muted);
            }
        }
        sheet.y += HEADER;
        places
    }

    /// `count` rows of one height, in an area of its own when they are many. Only those on screen
    /// are drawn, and one more on each side, which the keyboard can go on to: it comes into view
    /// as it does.
    fn rows(
        &mut self,
        sheet: &mut Sheet,
        ui: &mut Ui,
        id: &str,
        count: usize,
        mut draw: impl FnMut(&mut Self, &mut Ui, usize, f32),
    ) {
        let whole = count as f32 * ROW;
        let shown = whole.min(self.tallest);
        let (left, right) = (sheet.left + 1.0, sheet.left + sheet.width - 1.0);
        let area = Rect::from_min_max(Pos2::new(left, sheet.y), Pos2::new(right, sheet.y + shown));
        sheet.y += shown;
        let mut child = ui.new_child(UiBuilder::new().max_rect(area).id_salt(id));
        let mut reached = false;
        egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                let top = ui.max_rect().top();
                let seen = ui.clip_rect();
                let first = ((seen.top() - top) / ROW).floor().max(0.0) as usize;
                let last = ((seen.bottom() - top) / ROW).ceil().max(0.0) as usize;
                for index in first.saturating_sub(1)..(last + 1).min(count) {
                    let y = top + index as f32 * ROW;
                    let row = Rect::from_min_max(Pos2::new(left, y), Pos2::new(right, y + ROW));
                    if ui.rect_contains_pointer(row) {
                        ui.painter().rect_filled(row, 0.0, theme::overlay(0.02));
                    }
                    hairline(ui, left, right, y);
                    draw(self, ui, index, y);
                    if std::mem::take(&mut self.reached) {
                        bring(ui, row);
                        reached = true;
                    }
                }
                let corner = Pos2::new(left, top);
                let size = Vec2::new(right - left, whole);
                ui.allocate_rect(Rect::from_min_size(corner, size), Sense::hover());
            });
        // The table itself may be partly out of the page's view.
        if reached {
            bring(ui, area);
        }
    }

    fn processes(&mut self, sheet: &mut Sheet, ui: &mut Ui) -> Rect {
        const COLUMNS: [Column; 7] = [
            column("Name", Wide::Share(24.0), 0.0),
            figures("CPU", 52.0, 0.0),
            figures("Memory", 56.0, 360.0),
            column("Command", Wide::Share(33.0), 760.0),
            // At the narrowest window too: it tells two processes of one name apart.
            figures("PID", 54.0, 330.0),
            column("Type", Wide::Of(76.0), 900.0),
            figures("Kill", 76.0, 0.0),
        ];
        let state = self.state;
        let asked = &state.processes;
        let answer = asked.answer.as_ref();
        self.heading(
            sheet,
            ui,
            Top {
                title: "Live Processes",
                read_at: answer.map(|answer| answer.read_at.as_str()),
                pending: asked.pending.is_some(),
                refresh: ("Refresh process diagnostics", Act::RefreshProcesses),
                before: 0.0,
            },
        );
        sheet.card(ui, |sheet, ui| {
            const NOT_ALL: &str = "The desktop shell and other parent processes are not included.";
            let of = |read: fn(&Processes) -> String| answer.map(read);
            let across = "across live child processes of the current server process.";
            let stats = [
                stat("Child Processes", of(|said| count(said.count)), ""),
                stat(
                    "CPU",
                    of(|said| percent(said.cpu)),
                    &format!("Total CPU {across} {NOT_ALL}"),
                ),
                stat(
                    "Memory",
                    of(|said| bytes(said.memory)),
                    &format!("Total resident memory {across} {NOT_ALL}"),
                ),
                stat("Server PID", of(|said| pid(said.server_pid)), ""),
            ];
            self.stats(sheet, ui, stats);
            let error = answer.and_then(|answer| answer.error.as_deref());
            self.troubles(sheet, ui, asked, error.map(|words| (Tone::Error, words)));
            let shown = answer.map_or(Vec::new(), |answer| answer.visible(&state.closed));
            if shown.is_empty() {
                if asked.failure.is_none() {
                    sheet.say(
                        ui,
                        Tone::Quiet,
                        if answer.is_none() {
                            "Loading live processes..."
                        } else {
                            "No live descendant processes found."
                        },
                    );
                }
                return;
            }
            let places = self.header(sheet, ui, &COLUMNS);
            self.rows(
                sheet,
                ui,
                "processes",
                shown.len(),
                |page, ui, index, top| {
                    let process = shown[index];
                    let cells = Cells {
                        id: Id::new(("diagnostics-process", process.pid)),
                        places: &places,
                        columns: &COLUMNS,
                        top,
                        height: ROW,
                    };
                    page.process(ui, &cells, process);
                },
            );
        })
    }

    fn process(&mut self, ui: &mut Ui, cells: &Cells, process: &Process) {
        let (color, muted) = (theme::foreground(), theme::muted_foreground());
        let name = process_name(&process.command);
        if let Some(place) = cells.place(0) {
            let open = !self.state.closed.contains(&process.pid);
            let mut at = place.left() + process.depth.min(6) as f32 * 10.0;
            if process.has_children {
                let fold = Rect::from_center_size(
                    Pos2::new(at + 8.0, place.center().y),
                    Vec2::splat(20.0),
                );
                let (icon, verb) = if open {
                    ("chevron-down", "Collapse")
                } else {
                    ("chevron-right", "Expand")
                };
                let label = format!("{verb} {name}");
                let id = cells.id.with("fold");
                let response = icon_button(ui, fold, id, icon, &label, true);
                self.reached |= response.gained_focus();
                if response.clicked() {
                    self.acts.push(Act::Fold(process.pid));
                }
            }
            at += 24.0;
            let line = Rect::from_min_max(Pos2::new(at, place.top()), place.max);
            program(
                ui,
                cells.id,
                line,
                name,
                &process.command,
                theme::EMERALD_500,
            );
        }
        cells.figure(ui, 1, &percent(process.cpu), color);
        cells.figure(ui, 2, &bytes(process.memory), color);
        cells.text(ui, 3, &process.command, Weight::Regular, muted);
        cells.figure(ui, 4, &process.pid.to_string(), muted);
        cells.text(ui, 5, process.kind(), Weight::Regular, muted);
        let Some(place) = cells.place(6) else {
            return;
        };
        // One signal at a time.
        let named = process.signal(Signal::Kill).is_some();
        let why = if !self.maintain {
            Some("This connection does not have the environment:maintain scope.")
        } else if !named {
            Some("The server does not say when it started, so it cannot be told from another.")
        } else {
            None
        };
        let free = why.is_none() && self.connected && self.state.signaling.is_none();
        let mut right = place.right();
        for (signal, label, look) in [
            (Signal::Kill, "KILL", Look::Danger),
            (Signal::Interrupt, "INT", Look::Plain),
        ] {
            let says = format!("Send {} to {name} ({})", signal.name(), process.pid);
            let button = Button::new(label, look).named(&says).enabled(free);
            right -= button.width(ui);
            let at = Pos2::new(right, place.center().y - BUTTON / 2.0);
            let response = button.show(ui, at, cells.id.with(label));
            self.reached |= response.gained_focus();
            if response.clicked() {
                self.acts.push(Act::Signal(process.clone(), signal));
            }
            response.on_hover_text(why.unwrap_or(&says));
            right -= 2.0;
        }
    }

    fn history(&mut self, sheet: &mut Sheet, ui: &mut Ui) -> Rect {
        const COLUMNS: [Column; 8] = [
            column("Process", Wide::Share(24.0), 0.0),
            figures("CPU Time", 72.0, 0.0),
            figures("Current", 64.0, 560.0),
            figures("Average", 64.0, 640.0),
            figures("Peak", 60.0, 440.0),
            figures("Max Mem", 68.0, 340.0),
            column("Command", Wide::Share(16.0), 900.0),
            figures("PID", 54.0, 330.0),
        ];
        let state = self.state;
        let asked = &state.history;
        let answer = asked.answer.as_ref();
        let labels = WINDOWS.map(|window| window.label);
        let medium = font(14.0, Weight::Medium);
        let words = labels.map(|label| widgets::text_width(ui, label, medium.clone()));
        let selector = words.iter().map(|width| width + 24.0).sum::<f32>() + 8.0;
        let end = self.heading(
            sheet,
            ui,
            Top {
                title: "Resource History",
                read_at: answer.map(|answer| answer.read_at.as_str()),
                // It is asked for by itself, so the button is not made to blink.
                pending: asked.pending.is_some() && answer.is_none(),
                refresh: ("Refresh resource history", Act::RefreshHistory),
                before: selector,
            },
        );
        let now = WINDOWS.iter().position(|window| *window == state.window);
        let now = now.unwrap_or_default();
        let (_, chosen) = segmented(
            ui,
            end.x,
            end.y,
            &labels,
            now,
            !self.connected,
            "diagnostics-window",
        );
        if let Some(chosen) = chosen.filter(|index| *index != now) {
            self.acts.push(Act::Look(WINDOWS[chosen]));
        }
        sheet.card(ui, |sheet, ui| {
            let of = |read: fn(&History) -> String| answer.map(read);
            let interval = of(|said| match said.interval {
                0.0 => "On demand".into(),
                interval => duration(interval),
            });
            let stats = [
                stat(
                    "CPU Time",
                    of(|said| cpu_time(said.cpu_seconds)),
                    "Approximate active CPU time for the T3 server root process and its \
                     descendants during the selected window. It grows only while sampled \
                     processes use CPU and older samples leave as the window moves.",
                ),
                stat(
                    "Samples",
                    of(|said| count(said.samples)),
                    "In-memory process samples retained by the server. The server samples only \
                     while diagnostics is open, and this resets when the server restarts.",
                ),
                stat("Interval", interval, ""),
                stat("Processes", of(|said| grouped(said.processes.len())), ""),
            ];
            self.stats(sheet, ui, stats);
            let error = answer.and_then(|answer| answer.error.as_deref());
            self.troubles(sheet, ui, asked, error.map(|words| (Tone::Error, words)));
            let (bars, processes): (&[Bar], &[Used]) = match answer {
                Some(answer) => (&answer.bars, &answer.processes),
                None => (&[], &[]),
            };
            chart(sheet, ui, bars);
            if processes.is_empty() {
                if asked.failure.is_none() {
                    sheet.say(
                        ui,
                        Tone::Quiet,
                        if answer.is_none() {
                            "Collecting process resource samples..."
                        } else {
                            "No process resource samples found for this window."
                        },
                    );
                }
                return;
            }
            let places = self.header(sheet, ui, &COLUMNS);
            self.rows(
                sheet,
                ui,
                "history",
                processes.len(),
                |_, ui, index, top| {
                    let used = &processes[index];
                    let cells = Cells {
                        id: Id::new(("diagnostics-used", &used.key)),
                        places: &places,
                        columns: &COLUMNS,
                        top,
                        height: ROW,
                    };
                    used_row(ui, &cells, used);
                },
            );
        })
    }

    fn traces(&mut self, sheet: &mut Sheet, ui: &mut Ui) -> Rect {
        let state = self.state;
        let asked = &state.traces;
        let answer = asked.answer.as_ref();
        let end = self.heading(
            sheet,
            ui,
            Top {
                title: "Trace Diagnostics",
                read_at: answer.map(|answer| answer.read_at.as_str()),
                pending: asked.pending.is_some(),
                refresh: ("Refresh trace diagnostics", Act::RefreshTraces),
                before: BUTTON + 6.0,
            },
        );
        let folder =
            Rect::from_min_size(Pos2::new(end.x - BUTTON, end.y + 2.0), Vec2::splat(BUTTON));
        let (name, enabled) = match self.logs {
            Ok(()) => ("Open logs folder", self.connected),
            Err(why) => (why, false),
        };
        let id = Id::new("diagnostics-logs");
        if icon_button(ui, folder, id, "folder", name, enabled).clicked() {
            self.acts.push(Act::OpenLogs);
        }
        let card = sheet.card(ui, |sheet, ui| {
            let of = |read: fn(&Traces) -> String| answer.map(read);
            // A color for a count above zero alone.
            let marked = |stat: Stat, read: fn(&Traces) -> f64, color: Color32| {
                let any = answer.is_some_and(|answer| read(answer) > 0.0);
                Stat {
                    color: if any { color } else { stat.color },
                    ..stat
                }
            };
            let (amber, red) = (theme::warning_foreground(), theme::error_foreground());
            let slow = match answer {
                Some(answer) => {
                    let from = duration(answer.slow_from);
                    format!("Spans with a duration of {from} or longer.")
                }
                None => "Spans at or above the configured slow-span threshold.".into(),
            };
            let failures = stat("Failures", of(|said| count(said.failures)), "");
            let slow = stat("Slow Spans", of(|said| count(said.slow)), &slow);
            let unreadable = stat("Parse Errors", of(|said| count(said.unreadable)), "");
            let stats = [
                stat("Spans", of(|said| count(said.spans)), ""),
                marked(failures, |said| said.failures, red),
                marked(slow, |said| said.slow, amber),
                marked(unreadable, |said| said.unreadable, amber),
            ];
            self.stats(sheet, ui, stats);
            let partial = answer.is_some_and(|answer| answer.partial);
            let error = answer.and_then(|answer| answer.error.as_deref());
            let words = error.map(|error| match partial {
                true => format!(
                    "Some trace files could not be read, so diagnostics may be incomplete. {error}"
                ),
                false => error.to_owned(),
            });
            let tone = if partial { Tone::Warning } else { Tone::Error };
            self.troubles(
                sheet,
                ui,
                asked,
                words.as_deref().map(|words| (tone, words)),
            );
        });
        self.spans(sheet, ui);
        card
    }

    /// What the traces hold, a table each.
    fn spans(&mut self, sheet: &mut Sheet, ui: &mut Ui) {
        let asked = &self.state.traces;
        let answer = asked.answer.as_ref();
        if answer.is_none() && asked.failure.is_some() {
            return;
        }
        let (color, muted) = (theme::foreground(), theme::muted_foreground());
        let now = self.now;

        const FAILURES: [Column; 4] = [
            column("Span", Wide::Share(30.0), 0.0),
            column("Cause", Wide::Share(45.0), 640.0),
            figures("Duration", 72.0, 0.0),
            figures("Ended", 72.0, 0.0),
        ];
        let failures = answer.map(|answer| answer.latest_failures.as_slice());
        self.table(
            sheet,
            ui,
            Table {
                title: "Latest Failures",
                columns: &FAILURES,
                empty: ["Loading failures...", "No failed spans found."],
                entries: failures,
                long: Some(Long {
                    column: 1,
                    of: |failure| &failure.cause,
                    key: |failure| &failure.ended_at,
                    lines: 3,
                    more: "Show full error",
                }),
            },
            |_, ui, cells, failure| {
                cells.text(ui, 0, &failure.name, Weight::Medium, color);
                cells.figure(ui, 2, &duration(failure.duration), color);
                cells.figure(ui, 3, &relative_time_label(&failure.ended_at, now), muted);
            },
        );

        const COMMON: [Column; 4] = [
            column("Span", Wide::Share(30.0), 0.0),
            figures("Count", 56.0, 0.0),
            column("Cause", Wide::Share(45.0), 640.0),
            figures("Last Seen", 76.0, 0.0),
        ];
        let common = answer.map(|answer| answer.common_failures.as_slice());
        self.table(
            sheet,
            ui,
            Table {
                title: "Most Common Failures",
                columns: &COMMON,
                empty: ["Loading failure groups...", "No repeated failures found."],
                entries: common,
                long: Some(Long {
                    column: 2,
                    of: |failure| &failure.cause,
                    key: |failure| &failure.name,
                    lines: 3,
                    more: "Show full error",
                }),
            },
            |_, ui, cells, failure| {
                cells.text(ui, 0, &failure.name, Weight::Medium, color);
                cells.figure(ui, 1, &count(failure.count), color);
                let seen = relative_time_label(&failure.last_seen_at, now);
                cells.figure(ui, 3, &seen, muted);
            },
        );

        const SLOWEST: [Column; 4] = [
            column("Span", Wide::Share(44.0), 0.0),
            figures("Duration", 72.0, 0.0),
            figures("Ended", 72.0, 0.0),
            column("Trace", Wide::Share(30.0), 640.0),
        ];
        let slowest = answer.map(|answer| answer.slowest.as_slice());
        self.table(
            sheet,
            ui,
            Table {
                title: "Slowest Spans",
                columns: &SLOWEST,
                empty: ["Loading slow spans...", "No spans found."],
                entries: slowest,
                long: None,
            },
            |_, ui, cells, span| {
                cells.text(ui, 0, &span.name, Weight::Medium, color);
                cells.figure(ui, 1, &duration(span.duration), color);
                cells.figure(ui, 2, &relative_time_label(&span.ended_at, now), muted);
                trace(ui, cells, 3, &span.trace);
            },
        );

        const LOGS: [Column; 5] = [
            column("Time", Wide::Of(64.0), 0.0),
            column("Level", Wide::Of(64.0), 0.0),
            column("Span", Wide::Share(24.0), 0.0),
            column("Message", Wide::Share(40.0), 640.0),
            column("Trace", Wide::Share(24.0), 900.0),
        ];
        let logs = answer.map(|answer| answer.logs.as_slice());
        self.table(
            sheet,
            ui,
            Table {
                title: "Span Logs",
                columns: &LOGS,
                empty: ["Loading recent logs...", "No warnings or errors found."],
                entries: logs,
                long: Some(Long {
                    column: 3,
                    of: |log| &log.message,
                    key: |log| &log.seen_at,
                    lines: 2,
                    more: "Show full message",
                }),
            },
            |_, ui, cells, log| {
                cells.figure(ui, 0, &relative_time_label(&log.seen_at, now), muted);
                cells.figure(ui, 1, &log.level.to_uppercase(), color);
                cells.text(ui, 2, &log.span, Weight::Medium, color);
                trace(ui, cells, 4, &log.trace);
            },
        );

        const NAMES: [Column; 5] = [
            column("Span", Wide::Share(1.0), 0.0),
            figures("Count", 64.0, 0.0),
            figures("Failures", 68.0, 480.0),
            figures("Average", 72.0, 360.0),
            figures("Max", 72.0, 0.0),
        ];
        let names = answer.map(|answer| answer.names.as_slice());
        self.table(
            sheet,
            ui,
            Table {
                title: "Top Span Names",
                columns: &NAMES,
                empty: ["Loading span names...", "No spans found."],
                entries: names,
                long: None,
            },
            |_, ui, cells, span| {
                cells.text(ui, 0, &span.name, Weight::Medium, color);
                cells.figure(ui, 1, &count(span.count), color);
                cells.figure(ui, 2, &count(span.failures), color);
                cells.figure(ui, 3, &duration(span.average), color);
                cells.figure(ui, 4, &duration(span.longest), color);
            },
        );
    }

    /// A section with a table, or why it has none.
    fn table<T>(
        &mut self,
        sheet: &mut Sheet,
        ui: &mut Ui,
        table: Table<T>,
        mut draw: impl FnMut(&mut Self, &mut Ui, &Cells, &T),
    ) {
        let Table {
            title,
            columns,
            empty,
            entries,
            long,
        } = table;
        sheet.heading(ui, title, 0.0);
        sheet.card(ui, |sheet, ui| {
            let Some(entries) = entries.filter(|entries| !entries.is_empty()) else {
                sheet.say(ui, Tone::Quiet, empty[usize::from(entries.is_some())]);
                return;
            };
            let places = self.header(sheet, ui, columns);
            for (index, entry) in entries.iter().enumerate() {
                sheet.divide(ui);
                let cells = Cells {
                    id: Id::new(("diagnostics-table", title, index)),
                    places: &places,
                    columns,
                    top: sheet.y,
                    height: 40.0,
                };
                draw(self, ui, &cells, entry);
                let mut height = cells.height;
                if let Some(long) = &long {
                    let text = (long.of)(entry).clone();
                    let key = (title, (long.key)(entry).clone(), text);
                    let inner = (sheet.left + PAD, sheet.left + sheet.width - PAD);
                    let (at, (left, right)) = match places[long.column] {
                        Some(place) => (sheet.y + 12.0, place),
                        None => (sheet.y + 34.0, inner),
                    };
                    let place = Rect::from_min_max(Pos2::new(left, at), Pos2::new(right, at));
                    let cut = (long.lines, long.more);
                    let bottom = self.long(ui, cells.id.with("long"), place, key, cut);
                    height = height.max(bottom + 12.0 - sheet.y);
                }
                sheet.y += height;
            }
        });
    }

    /// `ExpandableText`: a few lines of `text` from the top of `place`, and the whole of it once
    /// asked. Returns where it ends.
    fn long(
        &mut self,
        ui: &mut Ui,
        id: Id,
        place: Rect,
        text: LongText,
        (lines, more): (usize, &str),
    ) -> f32 {
        let whole = self.state.whole.contains(&text);
        let muted = theme::muted_foreground();
        let format = TextFormat {
            line_height: Some(16.0),
            ..TextFormat::simple(font(12.0, Weight::Regular), muted)
        };
        let mut job = LayoutJob::single_section(text.2.clone(), format);
        job.wrap.max_width = place.width().max(1.0);
        if !whole {
            job.wrap.max_rows = lines;
        }
        let galley = widgets::center_rows(ui.fonts_mut(|fonts| fonts.layout_job(job)));
        let cut = galley.elided;
        let mut bottom = place.top() + galley.size().y;
        ui.painter().galley(place.min, galley, muted);
        if cut || whole {
            let label = if whole { "Show less" } else { more };
            let button = Button::new(label, Look::Plain);
            let at = Pos2::new(place.left() - 8.0, bottom + 2.0);
            if button.show(ui, at, id).clicked() {
                self.acts.push(Act::Whole(text));
            }
            bottom += 2.0 + BUTTON - 6.0;
        }
        bottom
    }
}

/// A dot and a program's name, whose tip is its whole command.
fn program(ui: &Ui, id: Id, line: Rect, name: &str, command: &str, dot: Color32) {
    let center = Pos2::new(line.left() + 3.0, line.center().y);
    ui.painter().circle_filled(center, 3.0, dot);
    let line = Rect::from_min_max(line.min + Vec2::new(14.0, 0.0), line.max);
    let medium = font(12.0, Weight::Medium);
    let tip = Some(command).filter(|command| !command.is_empty());
    told(
        ui,
        line,
        id.with("name"),
        name,
        medium,
        theme::foreground(),
        tip,
    );
}

/// What one process used.
fn used_row(ui: &Ui, cells: &Cells, used: &Used) {
    let (color, muted) = (theme::foreground(), theme::muted_foreground());
    if let Some(place) = cells.place(0) {
        let left = place.left() + used.level.min(6) as f32 * 10.0;
        let line = Rect::from_min_max(Pos2::new(left, place.top()), place.max);
        let dot = if used.is_server {
            theme::warning()
        } else {
            theme::EMERALD_500
        };
        let name = short_name(&used.command);
        program(ui, cells.id, line, &name, &used.command, dot);
    }
    cells.figure(ui, 1, &cpu_time(used.cpu_seconds), color);
    cells.figure(ui, 2, &percent(used.current), color);
    cells.figure(ui, 3, &percent(used.average), color);
    cells.figure(ui, 4, &percent(used.peak), color);
    cells.figure(ui, 5, &bytes(used.memory), color);
    cells.text(ui, 6, &used.command, Weight::Regular, muted);
    cells.figure(ui, 7, &pid(used.pid), muted);
}

/// `TraceIdCell`: a trace's id, and the button that copies it.
fn trace(ui: &mut Ui, cells: &Cells, index: usize, trace: &str) {
    let Some(place) = cells.place(index).filter(|_| !trace.is_empty()) else {
        return;
    };
    let line = Rect::from_min_max(place.min, place.max - Vec2::new(26.0, 0.0));
    let (mono, muted) = (theme::mono(11.0), theme::muted_foreground());
    let id = cells.id.with("trace");
    told(ui, line, id, &short_trace(trace), mono, muted, Some(trace));
    let copy = Rect::from_center_size(
        Pos2::new(place.right() - 10.0, place.center().y),
        Vec2::splat(20.0),
    );
    widgets::copy_button(
        ui,
        copy,
        id.with("copy"),
        "Copy full trace ID",
        "Copied",
        theme::EMERALD_500,
        1.2,
        false,
        || trace.to_owned(),
    );
}

/// `ProcessResourceHistoryChart`: the peak of each part of the window behind its average.
fn chart(sheet: &mut Sheet, ui: &Ui, bars: &[Bar]) {
    sheet.divide(ui);
    let frame = Rect::from_min_size(
        Pos2::new(sheet.left + PAD, sheet.y + 12.0),
        Vec2::new(sheet.width - 2.0 * PAD, 112.0),
    );
    ui.painter()
        .rect_filled(frame, CornerRadius::same(4), theme::overlay(0.02));
    sheet.y = frame.bottom() + 12.0;
    let inner = frame.shrink(8.0);
    let highest = bars.iter().map(|bar| bar.peak).fold(1.0, f64::max);
    let step = (inner.width() + 4.0) / bars.len().max(1) as f32;
    for (index, bar) in bars.iter().enumerate() {
        let left = inner.left() + index as f32 * step;
        let width = (step - 4.0).max(1.0);
        for (value, strength) in [(bar.peak, 0.15), (bar.average, 0.6)] {
            let part = (value / highest).clamp(0.02, 1.0) as f32;
            let column = Rect::from_min_max(
                Pos2::new(left, inner.bottom() - part * inner.height()),
                Pos2::new(left + width, inner.bottom()),
            );
            let radius = CornerRadius {
                nw: 3,
                ne: 3,
                ..CornerRadius::ZERO
            };
            let color = theme::alpha(theme::foreground(), strength);
            ui.painter().rect_filled(column, radius, color);
        }
        let place = Rect::from_min_max(
            Pos2::new(left, inner.top()),
            Pos2::new(left + step, inner.bottom()),
        );
        let (average, peak) = (percent(bar.average), percent(bar.peak));
        ui.interact(place, Id::new(("diagnostics-bar", index)), Sense::hover())
            .on_hover_text(format!("Avg {average}, peak {peak}"));
    }
}
