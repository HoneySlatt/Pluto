//! The files of the Code tab, one below the other. The header of the one that is being read stays in
//! view. Of an open file, the rows are placed `PART` at a time, and only the parts near the view are
//! laid out.

use std::cmp::Ordering;
use std::sync::Arc;

use eframe::egui::{
    Align, CornerRadius, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    WidgetInfo, WidgetType,
};
use pluto_core::pull_requests::activity::Activity;
use pluto_core::pull_requests::changes::{Alone, ChangedFile, Changes, Shown};

use super::{Need, RowRead};
use crate::diff::{Row, Rows};
use crate::theme::{self, Weight, font};
use crate::ui::diff_panel::{
    Cell, Columns, FILE_HEADER, Heading, Pen, SEPARATOR, code_line_height, separator_row,
};
use crate::ui::forge::{Act, acts, held};
use crate::ui::in_view::{self, Guess};
use crate::ui::pull_requests::remarks::{Note, Notes, Place, guess_of};
use crate::ui::pull_requests::view::{Ask, Sheet, plural};
use crate::ui::settings_parts::show_focus;
use crate::ui::widgets;

/// How many rows are placed at once when any of them is near the view.
const PART: usize = 32;

#[cfg(test)]
thread_local! {
    /// How many rows were gone through, whether they show or not.
    pub(in crate::ui::pull_requests) static ROWS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

/// How high the rows of a file are, near enough: as if its text was spread evenly over the lines
/// that wrap.
fn height_of(shown: &Shown, rows: &Rows, letters: Option<usize>) -> f32 {
    let lines = rows.count - rows.gaps;
    let lines = letters.map_or(lines, |letters| {
        lines.max(shown.bytes / letters + lines / 2)
    });
    lines as f32 * code_line_height() + rows.gaps as f32 * SEPARATOR
}

/// The same for some of its rows, by the length of each.
fn height_of_part(shown: &Shown, rows: &Rows, part: usize, letters: Option<usize>) -> f32 {
    let end = rows.count.min((part + 1) * PART);
    let heights = (part * PART..end).map(|at| match rows.row(&shown.file, at) {
        Some(Row::Lines(lines)) => {
            let longest = lines.iter().flatten().map(|line| line.text.len()).max();
            let lines = letters.map_or(1, |letters| longest.unwrap_or(0).div_ceil(letters).max(1));
            lines as f32 * code_line_height()
        }
        _ => SEPARATOR,
    });
    heights.sum()
}

/// T3's `Checkbox`.
fn tick_box(ui: &Ui, place: Rect, on: bool, enabled: bool) {
    let seen = if enabled { 1.0 } else { 0.5 };
    let (fill, stroke) = match on {
        true => (theme::alpha(theme::primary(), seen), Stroke::NONE),
        false => {
            let border = Stroke::new(1.0, theme::alpha(theme::input(), seen));
            (theme::alpha(theme::input(), 0.32 * seen), border)
        }
    };
    let radius = CornerRadius::same(4);
    ui.painter()
        .rect(place, radius, fill, stroke, StrokeKind::Inside);
    if on {
        theme::paint_icon(
            ui,
            "check",
            place.shrink(2.0),
            12.0,
            theme::primary_foreground(),
        );
    }
}

/// How high what is said under some rows of a file may be.
fn height_of_notes(notes: &[(usize, Note)], activity: Option<&Activity>) -> f32 {
    notes
        .iter()
        .map(|(_, note)| guess_of(*note, activity))
        .sum()
}

/// For how many passes the row that is read is brought back to its place: rows that were not drawn
/// at this width yet may push it out of view.
const KEEPS: u8 = 4;

/// Where the rows are that tell what is read, as they are drawn.
#[derive(Default)]
struct Rowed {
    /// The first that starts in view, or else the last one before it: which of the files it is in,
    /// which of its rows it is, and how far below the start of the view.
    first: Option<(usize, usize, f32)>,
    /// The row that is looked for, of which file, and where it is; until it is drawn, where the
    /// last one before it ends, or the first one after it starts.
    wanted: Option<(usize, usize)>,
    found: Option<f32>,
}

impl Rowed {
    /// One more was drawn, after those before it: from where to where below the start of the view.
    fn row(&mut self, (file, row): (usize, usize), (top, end): (f32, f32)) {
        if self.first.is_none_or(|(_, _, last)| last < 0.0) {
            self.first = Some((file, row, top));
        }
        let Some(wanted) = self.wanted else {
            return;
        };
        self.found = match (file, row).cmp(&wanted) {
            Ordering::Less => Some(end),
            Ordering::Equal => Some(top),
            Ordering::Greater => self.found.or(Some(top)),
        };
    }
}

/// How a file was drawn last, and is to be drawn now.
struct Drawn<'a> {
    /// Which of the files that show it is.
    at: usize,
    open: bool,
    last: Option<f32>,
    layout: Id,
    notes: &'a Notes,
    /// Its lines can be chosen.
    chooses: bool,
}

/// What was pressed on the header of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pressed {
    Fold,
    /// It was read, or not; and so were all those from the last one marked, when `along`.
    Viewed {
        viewed: bool,
        along: bool,
    },
}

impl Sheet<'_> {
    pub(super) fn files(
        &mut self,
        ui: &mut Ui,
        changes: &Changes,
        places: &[usize],
        notes: &Notes,
        width: f32,
    ) {
        let look = self.around.code.look;
        let chooses = self.chooses_lines(changes);
        let activity = self.known.and_then(|known| known.activity.value());
        let activity = activity.map(|activity| &**activity);
        // Another way to show them has heights of its own. Another width leaves them as the best
        // guess until each file is drawn again.
        let layout = (look.split, look.wrap, look.whitespace);
        let id = self.around.id.with("changed files");
        let mut reading = std::mem::take(&mut self.view.code);
        let layout = id.with((layout, reading.folds));
        let same = reading.layout.replace(layout) == Some(layout);
        if !same {
            reading.heights.clear();
        }
        if std::mem::replace(&mut reading.width, width) != width {
            let read = reading.keep.take().map(|(read, _)| read);
            reading.keep = read.or(reading.read.take()).map(|read| (read, KEEPS));
        }
        // Whoever goes to a file, or shows them otherwise, leaves the row that they read.
        reading.keep.take_if(|_| !same || reading.reveal.is_some());
        let wanted = reading.keep.as_ref().and_then(|(read, _)| {
            let mut files = places.iter().map(|place| &changes.files[*place]);
            Some((files.position(|file| file.key == read.key)?, read.row))
        });
        let mut rowed = Rowed {
            wanted,
            ..Rowed::default()
        };
        let viewed = self.viewed();
        let file = |at: usize| changes.in_full(&changes.files[places[at]]);
        let key = |at: usize| layout.with(&changes.files[places[at]].key);
        let columns = |ui: &Ui, file: &ChangedFile| {
            let widest = file.shown(look.whitespace).rows(look.split).widest;
            Columns::new(ui, "", widest, (width, width), look.split).letters(ui)
        };
        let nowhere = Rect::from_min_size(ui.cursor().min, Vec2::ZERO);
        let measure = ui.new_child(UiBuilder::new().max_rect(nowhere));
        let guess = |at: usize| {
            let file = file(at);
            let open = reading.is_open(file, look, viewed);
            let shown = file.shown(look.whitespace);
            let rows = shown.rows(look.split);
            let body = match rows.count {
                _ if !open => 0.0,
                0 => 40.0,
                _ => {
                    let letters = look.wrap.then(|| columns(&measure, file));
                    let said = height_of_notes(notes.under(&file.key, 0..rows.count), activity);
                    height_of(shown, rows, letters) + said
                }
            };
            Guess {
                height: FILE_HEADER + body,
                stops: true,
            }
        };
        let start = ui.cursor().top();
        let view = ui.clip_rect();
        let (mut top, mut found) = (None, None);
        let (mut acted, mut heights) = (None, Vec::new());
        in_view::column(ui, places.len(), key, guess, |ui, at| {
            let file = file(at);
            let place = ui.cursor().top();
            if reading
                .reveal
                .as_ref()
                .is_some_and(|(key, _)| *key == file.key)
            {
                found = Some(place);
            }
            let open = reading.is_open(file, look, viewed);
            let last = reading.heights.get(&file.key).copied();
            let drawn = Drawn {
                at,
                open,
                last,
                layout,
                notes,
                chooses,
            };
            let pressed = self.changed_file(ui, drawn, &mut rowed, (changes, file), width);
            let end = ui.cursor().top();
            if last != Some(end - place) {
                heights.push((file.key.clone(), end - place));
            }
            if place < view.top() && end > view.top() {
                top = Some(file.key.clone());
            }
            if let Some(pressed) = pressed {
                acted = Some((at, pressed, open, place < view.top()));
            }
        });
        // Where the file to go to is, by the heights that the column goes by.
        let wanted = reading.reveal.as_ref().and_then(|(key, _)| {
            let key_of = |at: usize| &changes.files[places[at]].key;
            let at = (0..places.len()).find(|at| key_of(*at) == key)?;
            let height = |at: usize| {
                let known = reading.heights.get(key_of(at)).copied();
                known.unwrap_or_else(|| guess(at).height)
            };
            let place = found.unwrap_or_else(|| start + (0..at).map(height).sum::<f32>());
            Some(place - self.pinned)
        });
        reading.heights.extend(heights);
        // Before the first file nothing of them is read: the page keeps what is there instead.
        let first = rowed.first.filter(|_| top.is_some());
        reading.read = first.map(|(at, row, below)| RowRead {
            key: changes.files[places[at]].key.clone(),
            row,
            below,
        });
        if let Some((read, passes)) = &mut reading.keep {
            let away = rowed.found.map(|below| below - read.below);
            if let Some(away) = away {
                in_view::moved(ui.ctx(), away);
            }
            *passes -= 1;
            if *passes == 0 || away.is_some_and(|away| away.abs() < 0.5) {
                reading.keep = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
        self.view.code = reading;
        let code = &mut self.view.code;
        code.top = top;
        match (&mut code.reveal, wanted) {
            (Some((_, tries)), Some(away)) if away.abs() >= 1.0 && *tries > 0 => {
                *tries -= 1;
                self.view.move_by(away);
                ui.ctx().request_repaint();
            }
            _ => code.reveal = None,
        }
        if let Some((at, pressed, open, passed)) = acted {
            let code = &mut self.view.code;
            let key = file(at).key.clone();
            match pressed {
                Pressed::Fold => code.set_open(key.clone(), !open),
                Pressed::Viewed { viewed, along } => {
                    let presses = code.mark(changes, places, (at, viewed, along));
                    self.asks.push(Ask::Viewed(presses));
                }
            }
            if passed {
                // Its header was kept in view: it still is once what was read of it is gone.
                self.view.code.reveal(&key);
            }
            ui.ctx().request_repaint();
        }
    }

    /// A file: its header and, when it is open, what changed in it; what was pressed on the header.
    fn changed_file(
        &mut self,
        ui: &mut Ui,
        drawn: Drawn<'_>,
        rowed: &mut Rowed,
        (changes, file): (&Changes, &Arc<ChangedFile>),
        width: f32,
    ) -> Option<Pressed> {
        let Drawn { open, last, .. } = drawn;
        let id = self.around.id.with(("changed file", &file.key));
        let (min, view) = (ui.cursor().min, ui.clip_rect());
        let mut top = min.y;
        if open && top < view.top() {
            let end = min.y + last.unwrap_or(f32::INFINITY) - FILE_HEADER;
            top = view.top().min(end).max(min.y);
        }
        let place = Rect::from_min_size(Pos2::new(min.x, top), Vec2::new(width, FILE_HEADER));
        let mut head = ui.new_child(UiBuilder::new().id_salt(id).max_rect(place));
        head.spacing_mut().item_spacing = Vec2::ZERO;
        let pressed = in_view::follow(&mut head, |ui| self.file_header(ui, file, open, width));
        let size = Vec2::new(width, f32::INFINITY);
        let below = Rect::from_min_size(min + Vec2::new(0.0, FILE_HEADER), size);
        let mut body = ui.new_child(UiBuilder::new().id_salt(id.with("body")).max_rect(below));
        body.spacing_mut().item_spacing = Vec2::ZERO;
        if open {
            body.shrink_clip_rect(Rect::everything_below(place.bottom()));
            in_view::follow(&mut body, |ui| {
                // The header of the file that the view starts in covers so much of it.
                let start = view.top() + FILE_HEADER;
                self.file_body(ui, (&drawn, rowed, start), (changes, file), width);
            });
        }
        ui.add_space(body.cursor().top() - min.y);
        pressed
    }

    fn file_header(
        &mut self,
        ui: &mut Ui,
        file: &ChangedFile,
        open: bool,
        width: f32,
    ) -> Option<Pressed> {
        let viewed = self.viewed();
        let changed = viewed.is_some_and(|viewed| viewed.is_changed(file.path()));
        // Beside the tree in a narrow page, only the path has room.
        let tight = width < 300.0;
        // What it says is left out where the path needs the room, but not that it changed.
        let word = match changed {
            true if tight => "",
            true => "Changed",
            false if width < 420.0 => "",
            false => "Viewed",
        };
        let small = font(11.0, Weight::Regular);
        let words = widgets::text_width(ui, word, small.clone()).ceil();
        let aside = match viewed {
            Some(_) if word.is_empty() => 16.0 + 12.0,
            Some(_) => 16.0 + 6.0 + words + 12.0,
            None => 0.0,
        };
        // Copied, a name of several lines is not to run as commands where it is pasted.
        let path = match file.path().contains(char::is_control) {
            true => &file.name,
            false => file.path(),
        };
        let heading = Heading {
            path,
            name: &file.name,
            status: file.whole.file.status,
            counts: (!tight).then_some((file.additions, file.deletions)),
            open,
            aside,
        };
        let head = heading.show(ui, width);
        // A stranger named this file: its path opens nothing here.
        head.path(ui, &heading, Sense::hover());
        let kind = WidgetType::CollapsingHeader;
        let info = || WidgetInfo::selected(kind, true, open, &file.name);
        head.row.widget_info(info);
        let row = head.row.rect;
        show_focus(ui, &head.row, row.shrink(1.0), 4);
        let mut pressed = head.finish(ui, &heading).then_some(Pressed::Fold);
        if let Some(viewed) = viewed {
            let place = Rect::from_min_max(
                Pos2::new(row.right() - aside, row.top() + 4.0),
                Pos2::new(row.right() - 8.0, row.bottom() - 4.0),
            );
            let on = viewed.is_viewed(file.path());
            let enabled = self.around.connected && self.around.acts.allowed;
            let sense = if enabled {
                Sense::click()
            } else {
                Sense::hover()
            };
            let button = ui.interact(place, ui.id().with("viewed"), sense);
            let name = if changed { "Changed" } else { "Viewed" };
            let name = format!("{name}: {}", file.name);
            button.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, on, &name));
            let tick = Rect::from_center_size(
                Pos2::new(place.left() + 8.0, row.center().y),
                Vec2::splat(16.0),
            );
            tick_box(ui, tick, on, enabled);
            let color = match changed {
                true => theme::warning_foreground(),
                false => theme::muted_foreground(),
            };
            if changed && word.is_empty() {
                let round = CornerRadius::same(4);
                let stroke = Stroke::new(1.0, color);
                ui.painter()
                    .rect_stroke(tick, round, stroke, StrokeKind::Inside);
            }
            let text = place.with_min_x(tick.right() + 6.0);
            widgets::text_in(ui, text, word, small, color);
            show_focus(ui, &button, place.expand2(Vec2::new(3.0, 0.0)), 4);
            if button.clicked() {
                let along = ui.input(|i| i.modifiers.shift);
                pressed = Some(Pressed::Viewed { viewed: !on, along });
            }
            if changed {
                button.on_hover_text("This file has been pushed to since you marked it viewed.");
            }
        }
        pressed.filter(|_| !held(ui))
    }

    fn file_body(
        &mut self,
        ui: &mut Ui,
        (drawn, rowed, start): (&Drawn<'_>, &mut Rowed, f32),
        (changes, file): (&Changes, &Arc<ChangedFile>),
        width: f32,
    ) {
        let look = self.around.code.look;
        let shown = file.shown(look.whitespace);
        if file.whole.file.binary {
            separator_row(ui, width, width, "Binary file not shown", false, false);
            return;
        }
        if file.withheld {
            self.withheld(ui, changes, file, width);
            return;
        }
        let rows = shown.rows(look.split);
        if rows.count == 0 {
            let words = match file.whole.rows(false).count {
                0 => "No text diff for this file.",
                _ => "Only whitespace changed.",
            };
            separator_row(ui, width, width, words, false, false);
            return;
        }
        let path = file.path();
        let columns = Columns::new(ui, path, rows.widest, (width, width), look.split);
        let letters = look.wrap.then(|| columns.letters(ui));
        let mut place = Place {
            file,
            shown,
            rows,
            at: 0,
        };
        if drawn.chooses {
            self.go_along(ui, &place);
        }
        // Where the rows are is asked for only to go to one of them.
        let seeks = drawn.chooses && self.seeks_line(&file.key);
        let line = Vec2::new(width, code_line_height());
        let mut seen = vec![(0, Rect::from_min_size(ui.cursor().min, line))];
        let own = drawn.layout.with((&file.key, "rows"));
        let activity = self.known.and_then(|known| known.activity.value());
        let activity = activity.map(|activity| &**activity);
        let of = |part: usize| part * PART..rows.count.min((part + 1) * PART);
        let guess = |part: usize| {
            let notes = drawn.notes.under(&file.key, of(part));
            Guess {
                height: height_of_part(shown, rows, part, letters)
                    + height_of_notes(notes, activity),
                stops: !notes.is_empty(),
            }
        };
        let count = rows.count.div_ceil(PART);
        in_view::column(
            ui,
            count,
            |part| own.with(part),
            guess,
            |ui, part| {
                let mut notes = drawn.notes.under(&file.key, of(part));
                for at in of(part) {
                    place.at = at;
                    let row = self.diff_row(ui, &place, &columns, drawn.chooses, width);
                    rowed.row((drawn.at, at), (row.top() - start, row.bottom() - start));
                    if seeks {
                        seen.push((at, row));
                    }
                    while let Some(((_, note), rest)) =
                        notes.split_first().filter(|((under, _), _)| *under == at)
                    {
                        self.say_on_line(ui, *note, width);
                        notes = rest;
                    }
                }
            },
        );
        if seeks {
            self.keep_line_in_view(ui, &file.key, &seen);
        }
    }

    /// A row of a diff; where it is, seen or not.
    fn diff_row(
        &mut self,
        ui: &mut Ui,
        place: &Place<'_>,
        columns: &Columns<'_>,
        chooses: bool,
        width: f32,
    ) -> Rect {
        #[cfg(test)]
        ROWS.set(ROWS.get() + 1);
        let split = self.around.code.look.split;
        let lines = match place.rows.row(&place.shown.file, place.at) {
            Some(Row::Gap(hidden)) => {
                let words = plural(hidden.into(), "unmodified line");
                let min = ui.cursor().min;
                separator_row(ui, width, width, &words, split, false);
                return Rect::from_min_size(min, Vec2::new(width, SEPARATOR));
            }
            Some(Row::Lines(lines)) => lines,
            None => return Rect::from_min_size(ui.cursor().min, Vec2::ZERO),
        };
        let cells = std::array::from_fn(|side| Some(Cell::of(lines[side]?, split, side)));
        let mut pen = Pen {
            highlighter: self.reader.highlighter,
            heights: self.heights,
            wrap: self.around.code.look.wrap,
        };
        // Known before it shows: what is read does not move once it does.
        let height = pen.settled(ui, &cells, columns);
        let rect = Rect::from_min_size(ui.cursor().min, Vec2::new(width, height));
        if !ui.is_rect_visible(rect) {
            ui.add_space(height);
            return rect;
        }
        let (row, _) = pen.row(ui, cells, columns, &[Vec::new(), Vec::new()]);
        if chooses {
            self.line_numbers(ui, place, columns.gutters(row));
        }
        row
    }

    /// A file that the host sent no diff of: what is said of it, and what reads it on its own.
    fn withheld(&mut self, ui: &mut Ui, changes: &Changes, file: &ChangedFile, width: f32) {
        let connected = self.around.connected;
        let alone = changes.alone(file.path());
        let (words, button) = match alone {
            _ if file.too_large => ("Too large to be shown here.", None),
            Some(Alone::TooLarge) => ("Too large to be shown here.", None),
            Some(Alone::Empty) => ("No text diff for this file.", None),
            Some(Alone::Failed(_)) => ("Couldn't load this diff.", Some("Retry")),
            Some(Alone::Waiting(_)) => ("Diff too large to display.", Some("Loading...")),
            // Its turn comes once those before it are read.
            Some(Alone::Queued(_)) if connected => {
                ("Diff too large to display.", Some("Loading..."))
            }
            _ if changes.readable => ("Diff too large to display.", Some("Load diff")),
            _ => ("Diff too large to display.", None),
        };
        ui.add_space(8.0);
        separator_row(ui, width, width, words, false, false);
        if let Some(label) = button {
            let min = ui.cursor().min;
            let own = self.around.id.with(("alone", &file.key));
            let act = Act {
                id: own,
                icon: Some(("download", theme::muted_foreground())),
                label,
                or: "Load diff",
                enabled: label != "Loading..." && connected && !self.is_behind(changes),
            };
            let column = Rect::from_min_size(min, Vec2::new(width, f32::INFINITY));
            let mut inner = ui.new_child(UiBuilder::new().max_rect(column));
            if acts(&mut inner, width, Align::Center, &[act])[0].now {
                let path = file.path().to_owned();
                self.asks.push(Ask::Changes(Need::Alone(path)));
            }
            ui.add_space(inner.cursor().top() - min.y);
        }
        ui.add_space(8.0);
    }
}
