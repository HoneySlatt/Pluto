//! A command's output as rows of a given width: its lines, wrapped between words where they can be
//! (`whitespace-pre-wrap wrap-anywhere`).
//!
//! All characters have the same width, so a line is wrapped by counting, without laying it out.
//! Each line is counted once, and again only when it changes; a frame that brings nothing walks
//! none; only the rows in sight are laid out.

use std::cmp::Reverse;
use std::collections::VecDeque;

use eframe::egui::text::LayoutJob;
use eframe::egui::{Color32, Stroke};
use pluto_core::terminal_output::{Line, Pen, TerminalOutput, char_width};

use crate::theme;
use crate::ui::widgets;

/// The body's 11px mono type, `leading-relaxed`.
pub(super) const TYPE: f32 = 11.0;
pub(super) const LINE: f32 = 17.875;
/// `tab-size`.
const TAB: usize = 8;
/// The lines that tell where a text that came again has the one that was read.
const ALIKE: usize = 8;

/// A place in a line: a run, and a byte of its text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Place {
    run: usize,
    byte: usize,
}

struct Wrapped {
    stamp: u64,
    /// Its text, as a number, by which a line that comes again is known.
    key: u64,
    /// Its first row, among those of all lines.
    start: usize,
    /// Where its rows start, after the first one.
    breaks: Vec<Place>,
}

impl Wrapped {
    fn end(&self) -> usize {
        self.start + self.breaks.len() + 1
    }
}

/// FNV-1a over the letters of `line`, whatever its styles.
fn key(line: &Line) -> u64 {
    let letters = line.runs().iter().flat_map(|run| run.text.bytes());
    letters.fold(0xcbf2_9ce4_8422_2325, |key, letter| {
        (key ^ u64::from(letter)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[derive(Default)]
pub(super) struct Rows {
    /// The columns, `CommandOutput::tails` and `TerminalOutput::changes` of what was counted last.
    counted: Option<(usize, u64, u64)>,
    /// The number of the first line, since the start of the output.
    first: u64,
    lines: VecDeque<Wrapped>,
    /// Bytes read to wrap, and lines walked, for the tests.
    #[cfg(test)]
    pub(super) read: usize,
    #[cfg(test)]
    pub(super) walked: std::cell::Cell<usize>,
}

/// How many lines there are to show: the empty one after a last newline is not.
fn shown(output: &TerminalOutput) -> usize {
    let lines = output.len();
    let ended = lines > 1 && output.line(lines - 1).is_empty();
    lines - usize::from(ended)
}

/// The columns that `character` takes at `column`.
fn cells(character: char, column: usize) -> usize {
    if character == '\t' {
        TAB - column % TAB
    } else {
        char_width(character)
    }
}

/// Where the rows of `line` start, after the first one.
fn wrap(line: &Line, columns: usize) -> Vec<Place> {
    let mut breaks = Vec::new();
    let mut column = 0;
    // The start of the last word, and the columns before it.
    let mut word: Option<(Place, usize)> = None;
    for (run, piece) in line.runs().iter().enumerate() {
        for (byte, character) in piece.text.char_indices() {
            let place = Place { run, byte };
            let blank = matches!(character, ' ' | '\t');
            let cells = cells(character, column);
            // Blanks at the end of a row hang there.
            while !blank && column > 0 && cells > 0 && column + cells > columns {
                // Text without spaces, such as Chinese, breaks anywhere.
                let (start, before) = match word.take().filter(|_| cells == 1) {
                    Some(word) => word,
                    None => (place, column),
                };
                breaks.push(start);
                column -= before;
            }
            column += cells;
            if blank {
                column = column.min(columns);
                let byte = byte + character.len_utf8();
                word = Some((Place { run, byte }, column));
            }
        }
    }
    breaks
}

impl Rows {
    pub(super) fn total(&self) -> usize {
        self.lines.back().map_or(0, Wrapped::end)
    }

    /// The line that the row `row` is of.
    fn line_at(&self, row: usize) -> usize {
        self.lines.partition_point(|line| line.end() <= row)
    }

    /// Counts what changed in `output` since the last time. Gives by how many rows what was at the
    /// row `read`, if one is read, moved: up, when negative, as lines leave above it.
    pub(super) fn sync(
        &mut self,
        output: &TerminalOutput,
        tails: u64,
        columns: usize,
        read: Option<usize>,
    ) -> isize {
        let columns = columns.max(1);
        let now = (columns, tails, output.changes());
        if self.counted == Some(now) {
            return 0;
        }
        let same_tail = self.counted.is_some_and(|(_, last, _)| last == tails);
        let same_width = self.counted.is_some_and(|(last, ..)| last == columns);
        self.counted = Some(now);

        let read = read.filter(|read| *read < self.total());
        let line = read.map_or(0, |read| self.line_at(read));
        let within = read.map_or(0, |read| read - self.lines[line].start);
        // Where the line should be, had the text not been sent again.
        let place = (self.first + line as u64).checked_sub(output.first_line());
        let place = place.and_then(|place| usize::try_from(place).ok());
        let left = output.first_line().checked_sub(self.first);
        let left = left.and_then(|left| usize::try_from(left).ok());
        let mut before = VecDeque::new();
        match left.filter(|_| same_tail && same_width) {
            Some(left) => drop(self.lines.drain(..left.min(self.lines.len()))),
            None => before = std::mem::take(&mut self.lines),
        }
        self.first = output.first_line();
        self.count(output, columns);

        let Some(read) = read else {
            return 0;
        };
        let place = if same_tail {
            place
        } else {
            match self.find(&before, line, place.unwrap_or(0)) {
                Some(place) => Some(place),
                // It is another text: the view stays as far from the top.
                None => return 0,
            }
        };
        let now = place.and_then(|place| self.lines.get(place));
        let row = now.map_or(0, |line| line.start + within.min(line.breaks.len()));
        row as isize - read as isize
    }

    /// Wraps the lines of `output` that are not as they were, and places them all.
    fn count(&mut self, output: &TerminalOutput, columns: usize) {
        let shown = shown(output);
        self.lines.truncate(shown);
        let mut start = 0;
        for index in 0..shown {
            #[cfg(test)]
            self.walked.set(self.walked.get() + 1);
            let line = output.line(index);
            let counted = self.lines.get(index);
            if counted.is_none_or(|counted| counted.stamp != line.stamp()) {
                #[cfg(test)]
                {
                    self.read += line.runs().iter().map(|run| run.text.len()).sum::<usize>();
                }
                let wrapped = Wrapped {
                    stamp: line.stamp(),
                    key: key(line),
                    start,
                    breaks: wrap(line, columns),
                };
                if index < self.lines.len() {
                    self.lines[index] = wrapped;
                } else {
                    self.lines.push_back(wrapped);
                }
            }
            self.lines[index].start = start;
            start = self.lines[index].end();
        }
    }

    /// Where the line at `line` of `before` is now: where the most of the first ones from it on
    /// are, the nearest to `near` of such places; None when none of them is anywhere.
    fn find(&self, before: &VecDeque<Wrapped>, line: usize, near: usize) -> Option<usize> {
        let alike = |place: usize| {
            let same = |n: &usize| {
                let pair = before.get(line + n).zip(self.lines.get(place + n));
                pair.is_some_and(|(before, now)| before.key == now.key)
            };
            (0..ALIKE).filter(same).count()
        };
        let places = (0..self.lines.len()).map(|place| (alike(place), place));
        let best = places.max_by_key(|(alike, place)| (*alike, Reverse(place.abs_diff(near))));
        best.filter(|(alike, _)| *alike > 0).map(|(_, place)| place)
    }

    /// The rows from `from` to `to`, each by the number of its line and its place in it, which stay
    /// its own as others come: what it is laid out from.
    pub(super) fn jobs(
        &self,
        output: &TerminalOutput,
        from: usize,
        to: usize,
        color: Color32,
    ) -> Vec<((u64, usize), LayoutJob)> {
        let mut jobs = Vec::new();
        for index in self.line_at(from)..self.lines.len() {
            let wrapped = &self.lines[index];
            if wrapped.start >= to {
                break;
            }
            #[cfg(test)]
            self.walked.set(self.walked.get() + 1);
            for row in from.max(wrapped.start)..to.min(wrapped.end()) {
                let row = row - wrapped.start;
                let start = match row.checked_sub(1) {
                    Some(earlier) => wrapped.breaks[earlier],
                    None => Place::default(),
                };
                let job = job(
                    output.line(index),
                    start,
                    wrapped.breaks.get(row).copied(),
                    color,
                );
                jobs.push(((self.first + index as u64, row), job));
            }
        }
        jobs
    }
}

/// The row of `line` from `start` to `end`, or to the line's own end.
fn job(line: &Line, start: Place, end: Option<Place>, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let mut column = 0;
    let last = end.map_or(line.runs().len(), |end| end.run + 1);
    for (index, run) in line.runs().iter().enumerate().take(last).skip(start.run) {
        let from = if index == start.run { start.byte } else { 0 };
        let to = end.filter(|end| end.run == index);
        let text = &run.text[from..to.map_or(run.text.len(), |end| end.byte)];
        if text.is_empty() {
            continue;
        }
        let mut expanded = String::new();
        for character in text.chars() {
            let cells = cells(character, column);
            column += cells;
            if character == '\t' {
                expanded.extend(std::iter::repeat_n(' ', cells));
            } else {
                expanded.push(character);
            }
        }
        job.append(&expanded, 0.0, format(&run.pen, color));
    }
    // A row that goes on under it: a copy takes no line break for it (`widgets::CopyCleanup`).
    if end.is_some() || job.text.is_empty() {
        let mark = if end.is_some() { "\u{200b}" } else { " " };
        job.append(mark, 0.0, format(&Pen::default(), color));
    }
    job
}

/// `terminalOutputSpans`' styles.
fn format(pen: &Pen, color: Color32) -> eframe::egui::TextFormat {
    let look = pen.look();
    let faded = |color: Color32| {
        if pen.dim {
            theme::alpha(color, 0.65)
        } else {
            color
        }
    };
    let rgb = |[r, g, b]: [u8; 3]| faded(Color32::from_rgb(r, g, b));
    let color = look.color.map_or_else(|| faded(color), rgb);
    let font = if pen.bold {
        theme::mono_bold(TYPE)
    } else {
        theme::mono(TYPE)
    };
    let line = |on: bool| {
        if on {
            Stroke::new(1.0, color)
        } else {
            Stroke::NONE
        }
    };
    eframe::egui::TextFormat {
        background: look.background.map_or(Color32::TRANSPARENT, rgb),
        italics: pen.italic,
        underline: line(pen.underline),
        strikethrough: line(pen.strike),
        ..widgets::format(font, color, LINE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(text: &str) -> TerminalOutput {
        let mut output = TerminalOutput::default();
        output.append(text);
        output
    }

    fn rows(text: &str, columns: usize) -> Vec<String> {
        let output = output(text);
        let mut rows = Rows::default();
        rows.sync(&output, 1, columns, None);
        let jobs = rows.jobs(&output, 0, usize::MAX, Color32::WHITE);
        assert_eq!(jobs.len(), rows.total());
        jobs.into_iter().map(|(_, job)| job.text).collect()
    }

    #[test]
    fn a_long_line_wraps_between_words() {
        assert_eq!(rows("one two three", 80), ["one two three"]);
        assert_eq!(rows("one two three", 7), ["one two \u{200b}", "three"]);
        // A word longer than the row breaks where it must.
        assert_eq!(
            rows("ab cdefghijk", 4),
            ["ab \u{200b}", "cdef\u{200b}", "ghij\u{200b}", "k"]
        );
        // Blanks hang at the end of a row, whatever their number.
        assert_eq!(rows("abcd      ef", 4), ["abcd      \u{200b}", "ef"]);
        // Wide characters take two columns and break anywhere.
        assert_eq!(rows("进度进度", 5), ["进度\u{200b}", "进度"]);
        assert_eq!(rows("e\u{301}e\u{301}e\u{301}", 2).len(), 2);
        assert_eq!(rows("\ta\tb", 80), ["        a       b"]);
        assert_eq!(rows("x\u{1b}[31mred blue", 6), ["xred \u{200b}", "blue"]);
        // A column too narrow for anything still ends.
        assert_eq!(rows("进度", 0).len(), 2);
    }

    #[test]
    fn an_empty_line_has_a_row_and_the_last_newline_none() {
        assert_eq!(rows("a\n\nb\n", 80), ["a", " ", "b"]);
        assert_eq!(rows("\n", 80), [" "]);
        assert_eq!(rows("", 80), [" "]);
    }

    /// Whatever its length and the width, a row fits, and nothing is lost.
    #[test]
    fn rows_hold_the_whole_text() {
        let text =
            "Compiling 进度 e\u{301} pluto-core v0.1.0 (/home/x) 👍 [====>    ] 12% ".repeat(9);
        for columns in 2..60 {
            let mut whole = String::new();
            for row in rows(&text, columns) {
                let row = row.trim_end_matches('\u{200b}');
                let cells: usize = row.trim_end().chars().map(char_width).sum();
                assert!(cells <= columns, "{cells} in {columns}: {row:?}");
                whole.push_str(row);
            }
            assert_eq!(whole, text);
        }
    }

    /// The bytes read are those that came, the row that is read tells how far it moved, and what
    /// brought nothing walks no line.
    #[test]
    fn only_what_changed_is_counted_again() {
        let mut output = output(&"0123456789\n".repeat(1_000));
        let mut rows = Rows::default();
        assert_eq!(rows.sync(&output, 1, 5, None), 0);
        assert_eq!((rows.total(), rows.read), (2_000, 10_000));
        output.append("abc");
        assert_eq!(rows.sync(&output, 1, 5, Some(1_500)), 0);
        assert_eq!((rows.total(), rows.read), (2_001, 10_003));
        rows.walked.take();
        assert_eq!(rows.sync(&output, 1, 5, Some(1_500)), 0);
        assert_eq!((rows.read, rows.walked.take()), (10_003, 0));
        // Thousands of lines more: the first ones leave.
        output.append(&"\n0123456789".repeat(5_300));
        let gone = output.first_line() as isize;
        assert!((100..900).contains(&gone), "{gone}");
        assert_eq!(rows.sync(&output, 1, 5, Some(1_801)), -2 * gone);
        assert_eq!(rows.first as isize, gone);
        // And the one that was read with them: the first one left takes its place.
        output.append(&"\n0123456789".repeat(300));
        assert_eq!(rows.sync(&output, 1, 5, Some(7)), -7);
        // Lines erased at the end let some come back above.
        let gone = output.first_line();
        output.append("\u{1b}[60A\u{1b}[J");
        let back = (gone - output.first_line()) as isize;
        assert!(back > 0);
        assert_eq!(rows.sync(&output, 1, 5, Some(7)), 2 * back);
        // An endless line is read whole, but no more than is kept.
        output.append(&"x".repeat(1_000_000));
        rows.read = 0;
        rows.sync(&output, 1, 5, None);
        assert!(rows.read <= 65_536);
        // And only the rows asked for are made, without a walk to them.
        rows.walked.take();
        let jobs = rows.jobs(&output, 5_000, 5_010, Color32::WHITE);
        assert_eq!(jobs.len(), 10);
        assert!(jobs.iter().all(|(_, job)| job.text.len() <= 5 + 3));
        assert!(rows.walked.take() <= 10);
    }

    /// The lines from the row `at` on, without the marks of the rows that go on.
    fn read_at(rows: &Rows, output: &TerminalOutput, at: usize) -> String {
        let jobs = rows.jobs(output, at, at + 1, Color32::WHITE).into_iter();
        jobs.map(|(_, job)| job.text.replace('\u{200b}', ""))
            .collect()
    }

    #[test]
    fn another_width_keeps_the_line_that_is_read() {
        let output = output(&"first\n0123456789\nlast\n".repeat(50));
        let mut rows = Rows::default();
        rows.sync(&output, 1, 80, None);
        let read = 3 * 20 + 1;
        let moved = rows.sync(&output, 1, 5, Some(read));
        let now = (read as isize + moved) as usize;
        assert_eq!(read_at(&rows, &output, now), "01234");
        assert_eq!(read_at(&rows, &output, now - 1), "first");
        let back = rows.sync(&output, 1, 80, Some(now + 1));
        assert_eq!((now + 1) as isize + back, read as isize);
    }

    /// The text comes again, more or less of it above, with lines that say the same.
    #[test]
    fn a_text_that_comes_again_is_read_where_it_was() {
        let block = |n: usize| format!("test {n}\n\nok\nok\n");
        let blocks = |from, to| (from..to).map(block).collect::<String>();
        let first = output(&blocks(10, 60));
        let moved = |text: &str, read: usize| {
            let mut rows = Rows::default();
            rows.sync(&first, 1, 80, None);
            rows.sync(&output(text), 2, 80, Some(read))
        };
        for within in 0..4 {
            let read = 4 * 20 + within;
            assert_eq!(moved(&blocks(10, 60), read), 0);
            assert_eq!(moved(&blocks(10, 90), read), 0);
            assert_eq!(moved(&blocks(0, 90), read), 40);
            assert_eq!(moved(&blocks(25, 90), read), -60);
            assert_eq!(moved(&format!("more\n{}", blocks(10, 90)), read), 1);
            // What was read left, or nothing is the same: as far from the top.
            assert_eq!(moved("another\ntext", read), 0);
        }
        // One of its lines changed, a counter on the way.
        let changed = blocks(5, 90).replace("test 30\n", "test 30 done\n");
        assert_eq!(moved(&changed, 4 * 20), 20);
        // Nothing but lines that say the same: the same one.
        let same = output(&"ok\n".repeat(100));
        let mut rows = Rows::default();
        rows.sync(&same, 1, 80, None);
        assert_eq!(rows.sync(&same, 2, 80, Some(40)), 0);
        // The first time, there was nothing to read.
        assert_eq!(Rows::default().sync(&same, 1, 80, Some(40)), 0);
    }

    #[test]
    fn a_row_has_the_colours_of_its_text() {
        let output = output("ok \u{1b}[1;4;31mfailed\u{1b}[0m \u{1b}[7;2mx");
        let mut rows = Rows::default();
        rows.sync(&output, 1, 80, None);
        let (_, job) = rows.jobs(&output, 0, 1, Color32::WHITE).remove(0);
        assert_eq!(job.text, "ok failed x");
        let formats: Vec<_> = job.sections.iter().map(|section| &section.format).collect();
        assert_eq!(formats[0].color, Color32::WHITE);
        assert_eq!(formats[1].color, Color32::from_rgb(0xf4, 0x70, 0x67));
        assert_eq!(formats[1].font_id, theme::mono_bold(TYPE));
        assert!(formats[1].underline.width > 0.0 && !formats[1].italics);
        assert_ne!(formats[3].background, Color32::TRANSPARENT);
    }
}
