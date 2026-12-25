//! What is said on the lines of a diff (`PullRequestReviewAnnotation.tsx`): the conversations that
//! the forge has there, the comments that wait for the reader's review, and the form that writes
//! one. Lines are chosen by their numbers, as in the diff panel (`diff_review`), or by the keyboard.
//!
//! What goes under which row is worked out once for each change of any of it, never in a frame.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    Align, CornerRadius, EventFilter, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind,
    Ui, UiBuilder, Vec2, WidgetInfo, WidgetType,
};
use pluto_core::diff::Side;
use pluto_core::forge::{TEXT, one_line, without_blank_lines};
use pluto_core::pull_requests::activity::Activity;
use pluto_core::pull_requests::changes::{ChangedFile, Changes, Shown};
use pluto_core::pull_requests::remarks::{self, Lines, Loss, Position, Remark, Stand};
use pluto_core::pull_requests::writes::LineComment;
use pluto_core::pull_requests::{Detail, State};
use serde_json::Value;

use super::actions::short;
use super::code::{Need, Toggle};
use super::threads::estimate;
use super::view::{Ask, ForAgent, Sheet, Tab, plural};
use super::words::{ON_LINES, REVIEW};
use crate::diff::{FileDiff, Line as DiffLine, Row, Rows};
use crate::theme::{self, Weight, font};
use crate::ui::diff_panel::code_line_height;
use crate::ui::diff_review::{Drag, choose_lines, record_of, tint_line};
use crate::ui::forge::{
    AMBER, Act, Field, Line, Notice, SMALL, acts, framed, held, nothing, paint_icon, section,
};
use crate::ui::in_view::{self, Guess};
use crate::ui::settings_parts::{icon_button, show_focus};
use crate::ui::widgets;

/// What starts the names of the comments that wait for the review.
const WAITING: &str = "remark\0";
/// What the keyboard goes back to once the form of a file is closed.
const LINES_OF: &str = "lines\0";
/// Around what is said on a line, and as wide as it gets.
const PAD: Vec2 = Vec2::new(12.0, 8.0);
const WIDE: f32 = 800.0;
/// How many rows a key that turns pages goes along.
const PAGE: usize = 10;
/// How many frames may bring a line into view: rows that were never drawn may be higher than
/// thought.
const MOVES: u8 = 12;
/// How many comments may wait for one review: they are sent in one request, and kept on the disk
/// until then.
const MOST: usize = 100;

/// A comment that waits for the review.
#[derive(Clone)]
pub(super) struct Waiting {
    /// What it is kept by, and what is kept.
    name: String,
    saved: String,
    /// `None` when another version of Pluto kept it: it stays as it is.
    remark: Option<Remark>,
    stand: Stand,
    /// Why it stands on no line, once that is known.
    loss: Option<Loss>,
}

/// Something said on a line, by its place among those of its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Note {
    /// One of `Activity::items`.
    Thread(usize),
    Waiting(usize),
    Form,
}

/// What the places of the notes were worked out for.
#[derive(Clone, Default)]
struct Told {
    activity: Option<Arc<Activity>>,
    /// The diff, the words that are kept, and the lines chosen, by the numbers of their versions.
    versions: (u64, u64, u64),
    seen: Option<String>,
    look: (bool, bool, bool),
}

impl PartialEq for Told {
    fn eq(&self, other: &Self) -> bool {
        let same = match (&self.activity, &other.activity) {
            (Some(one), Some(other)) => Arc::ptr_eq(one, other),
            (None, None) => true,
            _ => false,
        };
        same && self.versions == other.versions
            && self.seen == other.seen
            && self.look == other.look
    }
}

/// Where everything that is said on lines goes.
#[derive(Default)]
pub(super) struct Notes {
    of: Told,
    /// By the key of a file, what is under its rows, in their order.
    under: HashMap<String, Vec<(usize, Note)>>,
    /// Those whose line does not show, by their paths.
    left: Vec<Left>,
}

struct Left {
    path: String,
    note: Note,
    /// What tells it from the others for as long as it is there.
    name: String,
    height: f32,
}

impl Notes {
    /// Those under some rows of a file.
    pub(super) fn under(&self, key: &str, rows: Range<usize>) -> &[(usize, Note)] {
        let all = self.under.get(key).map_or(&[][..], Vec::as_slice);
        let place = |row: usize| all.partition_point(|(at, _)| *at < row);
        &all[place(rows.start)..place(rows.end)]
    }
}

/// The lines that the form is for: some of the rows of a file, its whole diff with the sides one
/// below the other.
struct Chosen {
    key: String,
    file: Arc<ChangedFile>,
    rows: (usize, usize),
    /// The first and the last of their numbers on each side.
    numbers: [Option<(u32, u32)>; 2],
}

impl Chosen {
    fn new(file: &Arc<ChangedFile>, one: usize, other: usize) -> Self {
        let (first, last) = (one.min(other), one.max(other));
        let mut numbers = [None; 2];
        for line in lines_of(file, (first, last)) {
            for (side, number) in [line.old, line.new].into_iter().enumerate() {
                if number > 0 {
                    let from = numbers[side].map_or(number, |(from, _)| from);
                    numbers[side] = Some((from, number));
                }
            }
        }
        Self {
            key: file.key.clone(),
            file: file.clone(),
            rows: (first, last),
            numbers,
        }
    }

    fn holds(&self, key: &str, line: &DiffLine) -> bool {
        let (side, number) = Position::of(line).anchor();
        let numbers = self.numbers[usize::from(side == Side::New)];
        self.key == key && numbers.is_some_and(|(from, to)| (from..=to).contains(&number))
    }
}

/// The lines of some rows of a file's whole diff, without what the diff leaves out between them.
fn lines_of(file: &ChangedFile, (first, last): (usize, usize)) -> impl Iterator<Item = &DiffLine> {
    let rows = file.whole.rows(false);
    let line = |at| match rows.row(&file.whole.file, at) {
        Some(Row::Lines([line, _])) => line,
        _ => None,
    };
    (first..=last).filter_map(line)
}

/// The record of some rows of a file's whole diff that an agent is asked about
/// (`buildAddSelectionToAgentHandoff`).
fn lines_for_agent(detail: &Detail, file: &ChangedFile, rows: (usize, usize)) -> Value {
    let lines: Vec<&DiffLine> = lines_of(file, rows).collect();
    let (number, address) = (detail.number, one_line(&detail.url));
    let id = format!(
        "pull-request-selection:{address}:{}:{}:{}",
        file.key, rows.0, rows.1
    );
    let section = format!("pull-request:{number}");
    let title = format!("PR #{number} review ({address})");
    let first = rows.0 - file.whole.rows(false).gaps_before(rows.0);
    // What the reader asks is in the message.
    record_of(&id, (&section, &title), &file.name, (first, &lines), "")
}

/// How far the keyboard went along the lines of a file, by the rows that show.
struct Cursor {
    key: String,
    /// Those rows are of a diff shown this way.
    look: (bool, bool),
    from: usize,
    at: usize,
    /// The side it goes along, when there are two and a row has something on both.
    side: usize,
    /// How many frames may still bring it into view.
    moves: u8,
}

/// The place of the line that shows in the row at `at`, on `side` if it has one there.
fn line_at(rows: &Rows, file: &FileDiff, at: usize, side: usize) -> Option<usize> {
    let Row::Lines(lines) = rows.row(file, at)? else {
        return None;
    };
    let side = [side, 1 - side]
        .into_iter()
        .find(|side| lines[*side].is_some())?;
    Some(at * 2 + side)
}

/// What a line is called for whoever hears it: its number, what became of it and what it says.
fn said_of(line: &DiffLine, file: &str) -> String {
    let (number, what) = match Position::of(line) {
        Position::Added(number) => (number, ", added"),
        Position::Deleted(number) => (number, ", deleted"),
        Position::Context { new, .. } => (new, ""),
    };
    let text: String = line.text.chars().take(200).collect();
    format!("Line {number} of {file}{what}: {}", one_line(&text))
}

/// What is said and written on the lines of one pull request.
#[derive(Default)]
pub(super) struct Remarks {
    waiting: Arc<[Waiting]>,
    /// The words, the diff and the commit that those were worked out for.
    waiting_of: Option<(u64, u64, Option<String>)>,
    notes: Arc<Notes>,
    drag: Option<Drag>,
    chosen: Option<Chosen>,
    /// How often lines were chosen, or left.
    choices: u64,
    cursor: Option<Cursor>,
    /// The keyboard goes along the lines of a file: the arrows are its own.
    pub(super) goes_along: bool,
}

/// What a row that shows is of.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    pub file: &'a Arc<ChangedFile>,
    pub shown: &'a Shown,
    pub rows: &'a Rows,
    pub at: usize,
}

impl Place<'_> {
    /// The row of the whole diff that has the line at `index`: the places of the two sides of each
    /// row that shows, one after the other.
    fn in_whole(&self, index: usize) -> Option<usize> {
        let Row::Lines(lines) = self.rows.row(&self.shown.file, index / 2)? else {
            return None;
        };
        let (side, number) = Position::of(lines[index % 2]?).anchor();
        let whole = &self.file.whole;
        whole.rows(false).place(&whole.file, side, number)
    }
}

/// Those of the comments that wait which this version reads.
fn known_of(waiting: &[Waiting]) -> Vec<(&Waiting, &Remark)> {
    let known = waiting.iter();
    let known = known.filter_map(|one| Some((one, one.remark.as_ref()?)));
    known.collect()
}

/// How high a note may be, before it was ever drawn.
pub(super) fn guess_of(note: Note, activity: Option<&Activity>) -> f32 {
    let own = match note {
        Note::Thread(at) => activity.map_or(0.0, |activity| estimate(&activity.items[at])),
        Note::Waiting(_) => 80.0,
        Note::Form => 160.0,
    };
    own + 2.0 * PAD.y
}

impl Sheet<'_> {
    /// The comments that wait for the review, each with where it stands in what was read.
    pub(super) fn waiting(&mut self) -> Arc<[Waiting]> {
        let whole = self.around.code.whole;
        let of = (
            self.words.version(),
            whole.map_or(0, |changes| changes.version),
            self.view.seen.clone(),
        );
        let remarks = &mut self.view.remarks;
        if remarks.waiting_of.as_ref() == Some(&of) {
            return remarks.waiting.clone();
        }
        // While something is typed only the words change: looking for lines takes longer.
        let same = |last: &(u64, u64, Option<String>)| (last.1, &last.2) == (of.1, &of.2);
        let before = match remarks.waiting_of.as_ref().is_some_and(same) {
            true => remarks.waiting.clone(),
            false => Arc::default(),
        };
        let all = self.words.of(WAITING).map(|(name, saved)| {
            let known = |one: &&Waiting| one.name == name && one.saved == saved;
            if let Some(known) = before.iter().find(known) {
                return known.clone();
            }
            let remark = Remark::read(saved);
            let (stand, loss) = match (&remark, &of.2) {
                (Some(remark), Some(seen)) => (remark.stand(seen, whole), remark.loss(seen, whole)),
                _ => (Stand::Unread, None),
            };
            Waiting {
                name: name.to_owned(),
                saved: saved.to_owned(),
                remark,
                stand,
                loss,
            }
        });
        remarks.waiting = all.collect();
        remarks.waiting_of = Some(of);
        remarks.waiting.clone()
    }

    /// Whether the reader may write on lines, for the review that they send after.
    pub(super) fn writes_on_lines(&self, detail: &Detail) -> bool {
        detail.rights.comment_lines
            && !detail.rights.rulings.is_empty()
            && detail.state == State::Open
            && self.ties(detail)
    }

    /// Whether the files of `changes`, when they are of all the commits, are not of those that their
    /// reader went on to: these are on their way, or could not be read.
    pub(super) fn is_behind(&self, changes: &Changes) -> bool {
        let one = self.view.code.commit.is_some();
        !one && changes.read() && changes.came_for() != self.view.seen.as_deref()
    }

    /// Whether lines of `changes` can be chosen: they are of the commit that was read, and not of
    /// one of those before it alone. An agent is asked about them without a word to the forge.
    pub(super) fn chooses_lines(&self, changes: &Changes) -> bool {
        let detail = self.known.and_then(|known| known.detail.value());
        self.view.code.commit.is_none() && !self.is_behind(changes) && detail.is_some()
    }

    /// The commit that a comment on lines of `changes` is written on, when one can wait there for
    /// the review.
    fn reviews_lines(&self, changes: &Changes) -> Option<String> {
        let detail = self.known.and_then(|known| known.detail.value())?;
        let writes = self.chooses_lines(changes) && self.writes_on_lines(detail);
        self.view.seen.clone().filter(|_| writes)
    }

    /// Where what is said on lines goes in what shows of `changes`.
    pub(super) fn notes(&mut self, changes: &Changes) -> Arc<Notes> {
        let waiting = self.waiting();
        let look = self.around.code.look;
        let all = self.view.code.commit.is_none();
        let chooses = self.chooses_lines(changes);
        let activity = self.known.and_then(|known| known.activity.value()).cloned();
        let remarks = &mut self.view.remarks;
        let of = Told {
            activity: activity.clone(),
            versions: (changes.version, self.words.version(), remarks.choices),
            seen: self.view.seen.clone(),
            look: (look.split, look.whitespace, all),
        };
        if remarks.notes.of == of {
            return remarks.notes.clone();
        }
        // The file that lines were chosen in may have changed, or be of the last commits, or its
        // line may no longer show. What was typed is kept for the next ones.
        let current = |chosen: &Chosen| {
            let own = |file: &&Arc<ChangedFile>| file.key == chosen.key;
            let file = changes.files.iter().find(own);
            chooses && file.is_some_and(|file| Arc::ptr_eq(changes.in_full(file), &chosen.file))
        };
        remarks.chosen.take_if(|chosen| !current(chosen));

        // For each path, its notes, each with the line that it is about if there still is one.
        type Wanted = Vec<(Option<(Side, u32)>, Note)>;
        let mut wanted: BTreeMap<&str, Wanted> = BTreeMap::new();
        let items = activity
            .iter()
            .flat_map(|activity| activity.items.iter().enumerate());
        for (at, item) in items {
            if let Some(thread) = item.thread()
                && let Some(path) = &thread.path
            {
                let line = thread.line.and_then(|line| u32::try_from(line).ok());
                let line = line.map(|line| (thread.side, line));
                wanted
                    .entry(path)
                    .or_default()
                    .push((line, Note::Thread(at)));
            }
        }
        for (at, one) in waiting.iter().enumerate() {
            if let Some(remark) = &one.remark {
                let line = match one.stand {
                    Stand::At(lines) => Some(lines.end.anchor()),
                    Stand::Gone | Stand::Unread => None,
                };
                let of_file = wanted.entry(&remark.path).or_default();
                of_file.push((line, Note::Waiting(at)));
            }
        }
        if let Some(chosen) = &remarks.chosen
            && let Some(last) = lines_of(&chosen.file, (chosen.rows.1, chosen.rows.1)).next()
        {
            let line = Some(Position::of(last).anchor());
            let of_file = wanted.entry(chosen.file.path()).or_default();
            of_file.push((line, Note::Form));
        }

        let (mut under, mut left) = (HashMap::new(), Vec::new());
        // One commit has other numbers.
        for file in changes.files.iter().filter(|_| all) {
            let Some(notes) = wanted.remove(file.path()) else {
                continue;
            };
            let shown = changes.in_full(file).shown(look.whitespace);
            let rows = shown.rows(look.split);
            let mut placed: Vec<(usize, Note)> = Vec::new();
            for (line, note) in notes {
                let row = line.and_then(|(side, line)| rows.place(&shown.file, side, line));
                match row {
                    Some(row) => placed.push((row, note)),
                    None => left.push((file.path().to_owned(), note)),
                }
            }
            placed.sort_by_key(|(row, _)| *row);
            under.insert(file.key.clone(), placed);
        }
        let others = wanted.into_iter();
        left.extend(
            others.flat_map(|(path, notes)| {
                notes.into_iter().map(|(_, note)| (path.to_owned(), note))
            }),
        );
        left.sort_by(|(one, _), (other, _)| one.cmp(other));
        let before = left.len();
        left.retain(|(_, note)| *note != Note::Form);
        if left.len() < before {
            // Its words are kept: the next lines chosen have them.
            remarks.chosen = None;
        }
        let left = left.into_iter().map(|(path, note)| Left {
            path,
            note,
            name: match note {
                Note::Thread(at) => activity
                    .as_ref()
                    .map(|activity| activity.items[at].first().id.clone())
                    .unwrap_or_default(),
                Note::Waiting(at) => waiting[at].name.clone(),
                Note::Form => String::new(),
            },
            height: guess_of(note, activity.as_deref()),
        });
        let left = left.collect();
        let notes = Arc::new(Notes { of, under, left });
        self.view.remarks.notes = notes.clone();
        notes
    }

    pub(super) fn say_on_line(&mut self, ui: &mut Ui, note: Note, width: f32) {
        let min = ui.cursor().min;
        let wide = (width - 2.0 * PAD.x).min(WIDE);
        let place = Rect::from_min_size(min + PAD, Vec2::new(wide, f32::INFINITY));
        let id = self.around.id.with("on a line");
        let mut inner = ui.new_child(UiBuilder::new().max_rect(place));
        inner.spacing_mut().item_spacing = Vec2::ZERO;
        match note {
            Note::Thread(at) => {
                let activity = self.known.and_then(|known| known.activity.value()).cloned();
                if let Some(item) = activity.as_ref().map(|activity| &activity.items[at]) {
                    let own = id.with(&item.first().id);
                    self.conversation(&mut inner, own, item, wide);
                }
            }
            Note::Waiting(at) => {
                let waiting = self.view.remarks.waiting.clone();
                self.waiting_card(&mut inner, &waiting[at], wide);
            }
            Note::Form => self.line_form(&mut inner, wide),
        }
        ui.add_space(inner.cursor().top() + PAD.y - min.y);
    }

    /// A comment that waits for the review, with what gives it up.
    fn waiting_card(&mut self, ui: &mut Ui, one: &Waiting, width: f32) {
        let Some(remark) = &one.remark else {
            return;
        };
        let muted = theme::muted_foreground();
        let id = self.around.id.with(&one.name);
        let detail = self.known.and_then(|known| known.detail.value());
        let over = detail.and_then(|detail| self.no_review(detail));
        let (lines, words, color) = match (one.stand, over) {
            (Stand::At(lines), None) => {
                let words = "Pending. Sent when you submit the review";
                (lines, words.to_owned(), muted)
            }
            (Stand::At(lines), Some(why)) => (lines, format!("Kept, not sent: {why}"), muted),
            (Stand::Gone | Stand::Unread, _) => {
                let words = match one.loss {
                    Some(Loss::Gone) => "Its lines are not in the diff any more",
                    Some(Loss::Doubt) => "Other lines read as its own did",
                    Some(Loss::Beyond) => "Its lines are not in what is read here",
                    None => "Its lines are not read yet",
                };
                let words = format!("{words}. Written on {}", short(&remark.commit));
                (remark.lines(), words, AMBER)
            }
        };
        framed(ui, width, |ui, inner| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(inner, 36.0), Sense::hover());
            let mut line = Line::new(rect);
            if let Some(place) = line.take_right(24.0, 24.0, 8.0) {
                let name = "Discard this comment";
                let trash = icon_button(ui, place, id.with("discard"), "trash-2", name, true);
                if trash.clicked() && !held(ui) {
                    self.words.remove(&one.name);
                    ui.ctx().request_repaint();
                }
            }
            line.icon(ui, "message-square", 14.0, color, 6.0);
            let small = font(12.0, Weight::Regular);
            line.text(
                ui,
                &lines.label(),
                font(12.0, Weight::Medium),
                theme::foreground(),
                8.0,
            );
            line.text(ui, &words, small, color, 0.0);
            let color = theme::foreground();
            let text = font(14.0, Weight::Regular);
            let text = widgets::galley(ui, &remark.body, text, color, 20.0, inner);
            let (at, height) = (ui.cursor().min, text.size().y);
            widgets::selectable_galley(ui, id.with("words"), at, text, color);
            ui.add_space(height + PAD.x);
        });
    }

    /// Writes on the lines chosen, for the review or for an agent.
    fn line_form(&mut self, ui: &mut Ui, width: f32) {
        let Some(detail) = self.known.and_then(|known| known.detail.value()).cloned() else {
            return;
        };
        let Some(chosen) = &self.view.remarks.chosen else {
            return;
        };
        let (file, rows) = (chosen.file.clone(), chosen.rows);
        let line = |row| lines_of(&file, (row, row)).next().map(Position::of);
        let (Some(first), Some(last)) = (line(rows.0), line(rows.1)) else {
            return;
        };
        let all = Lines {
            start: Some(first),
            end: last,
        };
        let whole = self.around.code.whole;
        let commit = whole.and_then(|changes| self.reviews_lines(changes));
        let reviews = commit.is_some();
        let room = self.words.of(WAITING).nth(MOST - 1).is_none();
        let ranges = detail.rights.comment_ranges;
        let remark = |body: &str| Remark::new(&file, rows, ranges, commit.as_deref()?, body);
        let on = remarks::lines_of(&file, rows, ranges).filter(|_| reviews);
        let on = on.unwrap_or(all);
        framed(ui, width, |ui, inner| {
            ui.add_space(10.0);
            let mut words = format!("{} of {}", on.label(), file.name);
            if on.label() != all.label() {
                // The forge takes a comment on one line there; an agent is given all of them.
                let given = all.label().to_lowercase();
                words = format!("{words} (an agent is given {given})");
            }
            nothing(ui, inner, &words);
            ui.add_space(6.0);
            let id = self.field_id(ON_LINES);
            let (name, hint) = match reviews {
                true => ("Comment on these lines", "Leave a comment"),
                false => (
                    "Ask an agent about these lines",
                    "Ask an agent about these lines",
                ),
            };
            let field = Field {
                id,
                name,
                hint,
                rows: 3,
                most: TEXT,
            };
            let written = self.typed(ui, ON_LINES, &field, inner);
            let ready = !written.blank && !written.too_long;
            if reviews && !room {
                let words = format!(
                    "{MOST} comments wait already, as many as one review takes. Submit it, or \
                     discard some of them."
                );
                nothing(ui, inner, &words);
                ui.add_space(6.0);
            }
            let button = |name: &str, label, enabled| Act {
                id: id.with(name),
                icon: None,
                label,
                or: "",
                enabled,
            };
            let buttons = [
                button("cancel", "Cancel", true),
                button("agent", "Add to agent", ready),
                button("add", "Add to review", ready && room),
            ];
            let buttons = &buttons[..if reviews { 3 } else { 2 }];
            let pressed = acts(ui, inner, Align::Max, buttons);
            ui.add_space(PAD.x);
            // The keys that send do what the last button says.
            let now = |at: usize| {
                let last = at + 1 == buttons.len();
                ready && (pressed.get(at).is_some_and(|one| one.now) || last && written.sent)
            };
            if now(2) {
                let written = remark(without_blank_lines(&written.text));
                let Some(remark) = written.filter(|_| room) else {
                    return;
                };
                let name = self.next_name();
                self.words.set(&name, remark.to_json().to_string());
            } else if now(1) {
                let words = written.text.trim().to_owned();
                let lines = lines_for_agent(&detail, &file, rows);
                self.asks.push(Ask::Fill(ForAgent::Lines { words, lines }));
            } else if !(pressed[0].now || written.left && written.blank) {
                return;
            }
            self.words.remove(ON_LINES);
            self.leave_lines();
            // The pointer is where it is: the keyboard goes back to the lines for who came from them.
            if !ui.input(|input| input.pointer.any_released()) {
                self.back_to_lines(ui, &file, rows.1);
            }
        });
    }

    /// The keyboard goes back to a row of a file's whole diff.
    fn back_to_lines(&mut self, ui: &Ui, file: &ChangedFile, row: usize) {
        let look = self.around.code.look;
        let shown = file.shown(look.whitespace);
        let position = lines_of(file, (row, row)).next().map(Position::of);
        let own = position.and_then(|position| {
            let (side, number) = position.anchor();
            let at = shown.rows(look.split).place(&shown.file, side, number)?;
            Some((at, usize::from(side == Side::New)))
        });
        if let Some((at, side)) = own {
            // What has it is of the form, which egui only sees gone a frame later.
            ui.memory_mut(|memory| {
                if let Some(focused) = memory.focused() {
                    memory.surrender_focus(focused);
                }
            });
            self.view.remarks.cursor = Some(Cursor {
                key: file.key.clone(),
                look: (look.split, look.whitespace),
                from: at,
                at,
                side,
                moves: MOVES,
            });
            self.go_to(ui, &format!("{LINES_OF}{}", file.key));
        }
    }

    /// What the next comment that waits is kept by: after all the others.
    fn next_name(&self) -> String {
        let last = self.words.of(WAITING).last();
        let last = last.and_then(|(name, _)| name[WAITING.len()..].parse::<u64>().ok());
        format!("{WAITING}{:06}", last.unwrap_or(0) + 1)
    }

    fn leave_lines(&mut self) {
        self.view.remarks.chosen = None;
        self.view.remarks.choices += 1;
    }

    /// Opens the form under the lines at `one` and `other`, as `Place::in_whole` counts them.
    fn choose(&mut self, ui: &Ui, place: &Place<'_>, one: usize, other: usize) {
        let (Some(one), Some(other)) = (place.in_whole(one), place.in_whole(other)) else {
            return;
        };
        let remarks = &mut self.view.remarks;
        remarks.chosen = Some(Chosen::new(place.file, one, other));
        remarks.choices += 1;
        self.go_to(ui, ON_LINES);
    }

    /// The numbers of a row that shows, which choose its lines.
    pub(super) fn line_numbers(&mut self, ui: &Ui, place: &Place<'_>, gutters: [Rect; 2]) {
        let Some(Row::Lines(lines)) = place.rows.row(&place.shown.file, place.at) else {
            return;
        };
        let key = &place.file.key;
        for side in 0..2 {
            let Some(line) = lines[side] else {
                continue;
            };
            let remarks = &mut self.view.remarks;
            let chosen = remarks.chosen.as_ref();
            if chosen.is_some_and(|chosen| chosen.holds(key, line)) {
                tint_line(ui, gutters[side]);
            }
            // The keyboard has one place for all of them (`go_along`).
            let sense = Sense::click_and_drag() - Sense::FOCUSABLE;
            let index = place.at * 2 + side;
            let drag = &mut remarks.drag;
            if let Some((one, other)) = choose_lines(ui, gutters[side], (key, index), sense, drag) {
                self.choose(ui, place, one, other);
            }
        }
        let cursor = self.view.remarks.cursor.as_ref();
        let Some(cursor) = cursor.filter(|cursor| cursor.key == *key) else {
            return;
        };
        let rows = cursor.from.min(cursor.at)..=cursor.from.max(cursor.at);
        let own = |at: usize| line_at(place.rows, &place.shown.file, at, cursor.side);
        let Some(side) = own(place.at).filter(|_| rows.contains(&place.at)) else {
            return;
        };
        let gutter = gutters[side % 2];
        tint_line(ui, gutter);
        if cursor.at == place.at {
            let right = match gutters[1].left() > gutter.right() {
                true => gutters[1].left(),
                false => ui.max_rect().right(),
            };
            let ring = Stroke::new(2.0, theme::primary());
            let round = CornerRadius::same(3);
            let line = gutter.with_max_x(right).shrink(1.0);
            ui.painter()
                .rect_stroke(line, round, ring, StrokeKind::Inside);
        }
    }

    /// Whether the keyboard went to a line of this file that is still to be brought into view.
    pub(super) fn seeks_line(&self, key: &str) -> bool {
        let cursor = self.view.remarks.cursor.as_ref();
        cursor.is_some_and(|cursor| cursor.key == key && cursor.moves > 0)
    }

    /// Brings the line that the keyboard went to in view, once its file is placed: `drawn` are the
    /// rows of it that were laid out, seen or not, and where each is.
    pub(super) fn keep_line_in_view(&mut self, ui: &Ui, key: &str, drawn: &[(usize, Rect)]) {
        let own = |cursor: &&mut Cursor| cursor.key == key && cursor.moves > 0;
        let Some(cursor) = self.view.remarks.cursor.as_mut().filter(own) else {
            return;
        };
        let view = ui.clip_rect();
        let away = match drawn.iter().find(|(at, _)| *at == cursor.at) {
            Some((_, row)) => {
                cursor.moves = 0;
                let above = (row.top() - view.top()).min(0.0);
                if above < 0.0 {
                    above
                } else {
                    (row.bottom() - view.bottom()).max(0.0)
                }
            }
            None => {
                // From the nearest one, as if none between was higher than a line of code: that is
                // never too far, and the next frame goes on from there.
                cursor.moves -= 1;
                let near = drawn.iter().min_by_key(|(at, _)| at.abs_diff(cursor.at));
                let Some((at, row)) = near else {
                    return;
                };
                let rows = cursor.at as f32 - *at as f32;
                row.top() + rows * code_line_height() - view.center().y
            }
        };
        if away != 0.0 {
            self.view.move_by(away);
            ui.ctx().request_repaint();
        }
    }

    /// The place that the keyboard has for all the lines of a file: arrows go along them, with Shift
    /// they select, and Enter writes on those.
    pub(super) fn go_along(&mut self, ui: &mut Ui, place: &Place<'_>) {
        let look = self.around.code.look;
        let look = (look.split, look.whitespace);
        let key = &place.file.key;
        let id = self.around.id.with(("lines", key));
        // It is wherever the file is seen: what moves the page is the line that the keyboard is at.
        let min = ui.cursor().min;
        let top = min.y.max(ui.clip_rect().top() + 4.0);
        let size = Vec2::new(40.0, code_line_height());
        let start = Rect::from_min_size(Pos2::new(min.x, top), size);
        let stop = ui.interact(start, id, Sense::focusable_noninteractive());
        let back = format!("{LINES_OF}{key}");
        self.come_back(ui, &back, id);
        let (rows, file) = (place.rows, &place.shown.file);
        let name = &place.file.name;
        let label = |words: &str| WidgetInfo::labeled(WidgetType::Label, true, words);
        let coming = self.view.focus.as_ref() == Some(&back);
        let remarks = &mut self.view.remarks;
        if !ui.memory(|memory| memory.has_focus(id)) {
            remarks
                .cursor
                .take_if(|cursor| !coming && cursor.key == *key);
            stop.widget_info(|| label(&format!("Lines of {name}")));
            return;
        }
        remarks.goes_along = true;
        let mine = |cursor: &Cursor| cursor.key == *key && cursor.look == look;
        let last = remarks.cursor.take().filter(mine);
        let line = |at: usize| line_at(rows, file, at, 1);
        let mut cursor = last.unwrap_or_else(|| {
            let first = (0..rows.count).find(|at| line(*at).is_some()).unwrap_or(0);
            Cursor {
                key: key.clone(),
                look,
                from: first,
                at: first,
                side: 1,
                moves: MOVES,
            }
        });
        let filter = EventFilter {
            vertical_arrows: true,
            horizontal_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
        for (key, side) in [(Key::ArrowLeft, 0), (Key::ArrowRight, 1)] {
            if ui.input_mut(|input| input.consume_key(Modifiers::NONE, key)) {
                cursor.side = side;
            }
        }
        let steps = [
            (Key::ArrowUp, 1, false),
            (Key::ArrowDown, 1, true),
            (Key::PageUp, PAGE, false),
            (Key::PageDown, PAGE, true),
        ];
        for (key, by, down) in steps {
            // Shift is asked for first: without it, it would be left aside.
            let shift = ui.input_mut(|input| input.consume_key(Modifiers::SHIFT, key));
            if !shift && !ui.input_mut(|input| input.consume_key(Modifiers::NONE, key)) {
                continue;
            }
            let to = match down {
                true => (cursor.at + by).min(rows.count - 1),
                false => cursor.at.saturating_sub(by),
            };
            // One of two rows that follow each other is a line.
            let next = if down { to + 1 } else { to.saturating_sub(1) };
            if let Some(to) = [to, next].into_iter().find(|at| line(*at).is_some()) {
                cursor.at = to;
            }
            if !shift {
                cursor.from = cursor.at;
            }
            cursor.moves = MOVES;
        }
        let own = |at: usize| line_at(rows, file, at, cursor.side);
        let (from, at) = (own(cursor.from), own(cursor.at));
        let words = at.and_then(|at| match rows.row(file, at / 2) {
            Some(Row::Lines(lines)) => Some(said_of(lines[at % 2]?, name)),
            _ => None,
        });
        stop.widget_info(|| label(words.as_ref().unwrap_or(name)));
        self.view.remarks.cursor = Some(cursor);
        if let (Some(from), Some(at)) = (from, at)
            && ui.input(|input| input.key_pressed(Key::Enter))
            && !held(ui)
        {
            self.choose(ui, place, from, at);
        }
    }

    /// Whatever the pointer was doing with the lines ends with its press, even out of view.
    pub(super) fn end_drag(&mut self, ui: &Ui) {
        if !ui.input(|input| input.pointer.primary_down()) {
            self.view.remarks.drag = None;
        }
    }

    /// What is said on lines that do not show, folded until it is asked.
    pub(super) fn left_notes(&mut self, ui: &mut Ui, changes: &Changes, notes: &Notes, width: f32) {
        // The page that has the file of a comment that waits may be one of the next.
        let waiting = self.view.remarks.waiting.clone();
        let unread = waiting
            .iter()
            .any(|one| one.remark.is_some() && one.stand == Stand::Unread);
        if unread && self.takes_more(changes) && self.view.code.commit.is_none() {
            self.asks.push(Ask::Changes(Need::More));
        }
        if notes.left.is_empty() {
            return;
        }
        let words = match changes.more() || self.is_behind(changes) {
            true => "Conversations not on the diff loaded so far",
            false => "Conversations not on the current diff",
        };
        let id = self.around.id.with("left notes");
        let open = self.view.folds.open("left notes", false);
        let min = ui.cursor().min;
        let wide = width - 2.0 * PAD.x;
        let place =
            Rect::from_min_size(min + Vec2::new(PAD.x, 4.0), Vec2::new(wide, f32::INFINITY));
        let mut inner = ui.new_child(UiBuilder::new().max_rect(place));
        inner.spacing_mut().item_spacing = Vec2::ZERO;
        let title = format!("{words} ({})", notes.left.len());
        if section(&mut inner, id, wide, &title, open, |_, _| {}) {
            self.view.folds.set("left notes", !open);
        }
        if open {
            let left = &notes.left;
            let key = |at: usize| id.with(&left[at].name);
            // Each file is named once, over the first of its own.
            let named = |at: usize| at == 0 || left[at - 1].path != left[at].path;
            let guess = |at: usize| Guess {
                height: left[at].height + if named(at) { 24.0 } else { 0.0 },
                stops: true,
            };
            in_view::column(&mut inner, left.len(), key, guess, |ui, at| {
                if named(at) {
                    let size = Vec2::new(wide, 24.0);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    let (path, mono) = (one_line(&left[at].path), theme::mono(12.0));
                    widgets::text_in(ui, rect, &path, mono, theme::foreground());
                }
                self.say_on_line(ui, left[at].note, wide);
            });
        }
        ui.add_space(inner.cursor().top() + 4.0 - min.y);
    }

    /// The comments that go with the review being written, and what stands in their way. `None` when
    /// it cannot be sent with them yet.
    pub(super) fn waiting_comments(
        &mut self,
        ui: &mut Ui,
        detail: &Detail,
        width: f32,
    ) -> Option<Vec<LineComment>> {
        let waiting = self.waiting();
        let id = self.around.id.with("waiting");
        let known = known_of(&waiting);
        let unknown = waiting.len() - known.len();
        self.waiting_rows(ui, &known, width);
        let count = |loss| known.iter().filter(|(one, _)| one.loss == loss).count() as u64;
        let mut notices = Vec::new();
        for (loss, name) in [
            (Loss::Gone, "gone"),
            (Loss::Doubt, "doubt"),
            (Loss::Beyond, "beyond"),
        ] {
            let count = count(Some(loss));
            if count == 0 {
                continue;
            }
            let comments = plural(count, "comment");
            let (its, it) = match count {
                1 => ("its", "it"),
                _ => ("their", "them"),
            };
            let words = match loss {
                Loss::Gone => format!(
                    "The lines of {comments} are not in the diff any more. Discard {it}, or write \
                     {it} again on the lines of now."
                ),
                Loss::Doubt => format!(
                    "Other lines read as those of {comments} did, so {its} place is in doubt. \
                     Discard {it}, or write {it} again on the lines of now."
                ),
                Loss::Beyond => format!(
                    "The lines of {comments} are not in what is read here. Discard {it}, or write \
                     {it} on {}.",
                    self.terms().forge_name()
                ),
            };
            notices.push((name, words, None));
        }
        let unread = known
            .iter()
            .filter(|(one, _)| one.stand == Stand::Unread)
            .count();
        // Until the new commits are loaded, the page says that nothing is sent.
        let current = self.seen_commit(detail).is_some();
        if notices.is_empty() && unread > 0 && current {
            let words = format!(
                "{} written on earlier commits. The code tells whether their lines are still there.",
                match unread {
                    1 => "1 comment was".to_owned(),
                    more => format!("{more} comments were"),
                }
            );
            notices.push(("unread", words, Some("Open the code")));
        }
        if unknown > 0 {
            let words = format!(
                "{} kept by another version of Pluto and cannot be read here. What is kept stays, \
                 and is not sent.",
                match unknown {
                    1 => "1 pending comment was".to_owned(),
                    more => format!("{more} pending comments were"),
                }
            );
            notices.push(("unknown", words, None));
        }
        for (name, text, button) in notices {
            let notice = Notice {
                icon: "triangle-alert",
                color: AMBER,
                text: &text,
                button,
            };
            if notice.show(ui, id.with(name), width) {
                self.view.code.commit = None;
                self.show_tab(Tab::Code);
            }
            ui.add_space(8.0);
        }
        let sent = known.iter().map(|(one, remark)| match one.stand {
            Stand::At(lines) => Some(LineComment {
                kept: (one.name.clone(), one.saved.clone()),
                payload: remark.payload(lines),
            }),
            Stand::Gone | Stand::Unread => None,
        });
        sent.collect()
    }

    /// How many comments wait for the review.
    pub(super) fn count_waiting(&mut self) -> usize {
        known_of(&self.waiting()).len()
    }

    fn waiting_rows(&mut self, ui: &mut Ui, known: &[(&Waiting, &Remark)], width: f32) {
        let id = self.around.id.with("waiting");
        let own = |at: usize| id.with(&known[at].0.name);
        let guess = |_| Guess {
            height: 28.0,
            stops: true,
        };
        in_view::column(ui, known.len(), own, guess, |ui, at| {
            self.waiting_row(ui, own(at), known[at], width);
        });
        if !known.is_empty() {
            ui.add_space(8.0);
        }
    }

    /// Why no review with comments on lines can be sent; `None` where one can.
    fn no_review(&self, detail: &Detail) -> Option<String> {
        let one = detail.terms().singular;
        match &detail.state {
            State::Closed => Some(format!("this {one} is closed")),
            State::Merged => Some(format!("this {one} is merged")),
            _ if self.writes_on_lines(detail) => None,
            _ => Some("no review can be sent from here".to_owned()),
        }
    }

    /// The comments that wait where no review can be sent: they are kept, for it may be opened
    /// again, and nothing else says so.
    pub(super) fn kept_comments(&mut self, ui: &mut Ui, detail: &Detail, width: f32) {
        let waiting = self.waiting();
        let known = known_of(&waiting);
        let Some(why) = self.no_review(detail).filter(|_| !known.is_empty()) else {
            return;
        };
        let (was, they_are, them) = match known.len() {
            1 => ("was", "It is", "it"),
            _ => ("were", "They are", "them"),
        };
        let words = format!(
            "{} on the code {was} not sent: {why}. {they_are} kept until you discard {them}.",
            plural(known.len() as u64, "comment")
        );
        let notice = Notice {
            icon: "info",
            color: AMBER,
            text: &words,
            button: None,
        };
        notice.show(ui, self.around.id.with("kept comments"), width);
        ui.add_space(8.0);
        self.waiting_rows(ui, &known, width);
    }

    fn waiting_row(&mut self, ui: &mut Ui, id: Id, (one, remark): (&Waiting, &Remark), width: f32) {
        let muted = theme::muted_foreground();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
        let mut line = Line::new(rect);
        let mut discards = false;
        if let Some(place) = line.take_right(24.0, 24.0, 4.0) {
            let name = "Discard this comment";
            let trash = icon_button(ui, place, id.with("discard"), "trash-2", name, true);
            discards = trash.clicked() && !held(ui);
        }
        let row = rect.with_max_x(line.right);
        let response = ui.interact(row, id.with("open"), Sense::click());
        let lines: Lines = match one.stand {
            Stand::At(lines) => lines,
            Stand::Gone | Stand::Unread => remark.lines(),
        };
        let place = format!("{}:{}", one_line(&remark.path), lines.end.anchor().1);
        widgets::name_button(&response, &format!("Pending comment on {place}"));
        if response.hovered() {
            let round = CornerRadius::same(6);
            ui.painter()
                .rect_filled(row, round, theme::alpha(theme::accent(), 0.4));
        }
        show_focus(ui, &response, row, 6);
        line.x += 4.0;
        let color = if matches!(one.stand, Stand::At(_)) {
            muted
        } else {
            AMBER
        };
        if let Some(place) = line.take(12.0, 12.0, 6.0) {
            paint_icon(ui, "message-square", place, color);
        }
        let mono = theme::mono(11.0);
        let whole = widgets::text_width(ui, &place, mono.clone()).ceil() + 1.0;
        let room = whole.min((line.right - line.x) * 0.6);
        if let Some(at) = line.take(room, SMALL, 8.0) {
            widgets::text_in(ui, at, &place, mono, theme::foreground());
        }
        let start: String = remark.body.chars().take(300).collect();
        line.text(
            ui,
            &one_line(&start),
            font(12.0, Weight::Regular),
            muted,
            0.0,
        );
        if discards {
            self.words.remove(&one.name);
            ui.ctx().request_repaint();
        } else if response.clicked() && !held(ui) {
            let code = self.around.code;
            let mut files = code.whole.iter().flat_map(|changes| &changes.files);
            let hidden = |file: &Arc<ChangedFile>| file.for_tests && file.path() == remark.path;
            if code.look.hide_tests && files.any(hidden) {
                self.asks.push(Ask::Show(Toggle::Tests));
            }
            self.view.code.show_file(&remark.path);
            self.show_tab(Tab::Code);
        }
    }

    /// Goes from the code to the review that its comments go with.
    pub(super) fn go_to_review(&mut self, ui: &Ui) {
        self.view.folds.set("review", true);
        self.show_tab(Tab::Summary);
        self.go_to(ui, REVIEW);
    }
}
