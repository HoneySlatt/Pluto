//! A command's output as a terminal leaves it (`packages/shared/src/terminalOutput.ts`): the
//! redraws of a progress bar are applied, the colours kept, the other controls dropped, and only
//! the last 64 Ki kept.
//!
//! The server sends the raw text as it comes, after a first one that brings its own state back. So
//! both sides must fold it the same way, to the cell: only the last `LIVE_LINES` lines can still be
//! written, nothing wraps, and lines are cut at the same places. Lengths are counted in UTF-16
//! units, as the server counts them. `terminal_output/tests.rs` compares with what T3's own code
//! answers.
//!
//! Lines that scrolled out never change: whoever draws them lays them out once. `Line::stamp`
//! changes with a line's content, and `TerminalOutput::first_line` numbers the lines from the
//! start of the output, so that a reader's place survives what is cut above it.

use std::collections::VecDeque;

mod widths;

#[cfg(test)]
mod tests;

pub use widths::width as char_width;

/// `TERMINAL_OUTPUT_TAIL_CHARS`: what is kept of an output, in UTF-16 units.
pub const TAIL_UNITS: usize = 64 * 1024;
/// The last lines, which a cursor move can still reach.
const LIVE_LINES: usize = 64;
/// What an unfinished escape sequence may hold until the rest comes.
const MAX_PENDING_ESCAPE: usize = 64;
/// Pieces of one line in different styles; past it the oldest ones lose theirs.
const MAX_LINE_RUNS: usize = 2_048;
const TAB: i64 = 8;
const ESC: char = '\u{1b}';

/// A colour as the command named it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Color {
    #[default]
    Default,
    /// One of the sixteen, by its own code (`31`, `92`).
    Named(u8),
    /// One of the 256 (`38;5;n`).
    Indexed(u8),
    Rgb(u8, u8, u8),
}

/// The style in force where a character is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Pen {
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub inverse: bool,
    pub strike: bool,
    pub foreground: Color,
    pub background: Color,
}

/// Text in one style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub pen: Pen,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Line {
    runs: Vec<Run>,
    /// Its length in UTF-16 units and in columns.
    units: usize,
    width: usize,
    stamp: u64,
}

/// `saved`: where the cursor was put aside; with its pen when `ESC 7` did it.
#[derive(Clone, Copy, Debug)]
struct Saved {
    row: usize,
    col: usize,
    pen: Option<Pen>,
}

/// A line that scrolled out.
#[derive(Clone, Debug)]
struct Settled {
    line: Line,
    /// Where it ends in the whole output, its newline and its escapes included.
    end: u64,
}

#[derive(Clone, Debug)]
pub struct TerminalOutput {
    max: usize,
    settled: VecDeque<Settled>,
    /// Where the first settled line starts and the last one ends.
    settled_from: u64,
    settled_to: u64,
    /// How many lines ever settled.
    settled_ever: u64,
    /// The live lines, never empty.
    lines: VecDeque<Line>,
    row: usize,
    col: usize,
    pen: Pen,
    saved: Option<Saved>,
    /// An unfinished escape sequence, waiting for the next chunk.
    pending: String,
    truncated: bool,
    /// What was written made the current line too long (`fit_line`).
    overfull: bool,
    stamps: u64,
    changes: u64,
    /// The first line shown, among the settled then the live ones, and what is shown of it when
    /// the start of the tail falls inside it.
    shown_from: usize,
    shown_cut: Option<Line>,
}

impl Default for TerminalOutput {
    fn default() -> Self {
        Self::with_limit(TAIL_UNITS)
    }
}

fn units_of(text: &str) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        text.chars().map(char::len_utf16).sum()
    }
}

fn width_of(text: &str) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        text.chars().map(char_width).sum()
    }
}

/// `isDetachedTailStart`: a character that belongs to the one before it, so that a tail does not
/// start there: a mark, a skin tone, the second letter of a flag. `before` gives the characters
/// before it, the nearest first.
fn is_detached(character: char, mut before: impl Iterator<Item = char>) -> bool {
    let regional = |c: char| ('\u{1f1e6}'..='\u{1f1ff}').contains(&c);
    let tone = |c: char| ('\u{1f3fb}'..='\u{1f3ff}').contains(&c);
    if regional(character) {
        return before.take_while(|c| regional(*c)).count() % 2 == 1;
    }
    if tone(character) {
        // Any wide character passes for an emoji that takes one.
        let base = before.find(|c| char_width(*c) > 0);
        return base.is_some_and(|c| char_width(c) == 2 && !tone(c));
    }
    widths::is_zero_width(character)
}

impl Pen {
    /// The length of the escape sequence that sets it from nothing (`sgr`).
    fn sgr_units(&self) -> usize {
        let digits = |n: u8| match n {
            0..=9 => 1,
            10..=99 => 2,
            _ => 3,
        };
        let color = |color: Color| match color {
            Color::Default => 0,
            Color::Named(code) => 1 + digits(code),
            Color::Indexed(index) => 1 + 5 + digits(index),
            Color::Rgb(r, g, b) => 1 + 5 + digits(r) + digits(g) + digits(b) + 2,
        };
        let flags = [
            self.bold,
            self.dim,
            self.italic,
            self.underline,
            self.inverse,
            self.strike,
        ];
        let flags = 2 * flags.iter().filter(|on| **on).count();
        // `ESC [ 0 … m`, each parameter after a semicolon.
        4 + flags + color(self.foreground) + color(self.background)
    }

    /// `applySgr`.
    fn apply(&mut self, params: &[u32]) {
        let params = if params.is_empty() { &[0][..] } else { params };
        let mut index = 0;
        while let Some(&code) = params.get(index) {
            index += 1;
            match code {
                0 => *self = Self::default(),
                1 => self.bold = true,
                2 => self.dim = true,
                3 => self.italic = true,
                4 => self.underline = true,
                7 => self.inverse = true,
                9 => self.strike = true,
                22 => (self.bold, self.dim) = (false, false),
                23 => self.italic = false,
                24 => self.underline = false,
                27 => self.inverse = false,
                29 => self.strike = false,
                30..=37 | 90..=97 => self.foreground = Color::Named(code as u8),
                40..=47 | 100..=107 => self.background = Color::Named(code as u8),
                39 => self.foreground = Color::Default,
                49 => self.background = Color::Default,
                // 58, the underline's colour, is read past: nothing draws it.
                38 | 48 | 58 => {
                    let (color, read) = extended_color(&params[index..]);
                    index += read;
                    match (code, color) {
                        (38, Some(color)) => self.foreground = color,
                        (48, Some(color)) => self.background = color,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }
}

/// `extendedColor`: the colour after a 38, 48 or 58, and how many parameters it took.
fn extended_color(params: &[u32]) -> (Option<Color>, usize) {
    match params {
        [5, rest @ ..] => {
            let index = rest.first().and_then(|n| u8::try_from(*n).ok());
            (index.map(Color::Indexed), 2)
        }
        [2, r, g, b, ..] => (Some(Color::Rgb(*r as u8, *g as u8, *b as u8)), 4),
        [2, ..] => (None, 4),
        _ => (None, 1),
    }
}

/// `csiParams`: a sequence's numbers. A colour written with colons (`38:2::12:34:56`) may carry a
/// colour space, and is one parameter: what is past its mode's length must not read as styles.
fn csi_params(params: &str) -> Vec<u32> {
    /// After a 38, 48 or 58 with semicolons comes its mode, then that many values.
    enum Next {
        Code,
        Mode,
        Values(usize),
    }
    let number = |text: &str| {
        if text.is_empty() {
            0
        } else {
            text.parse().unwrap_or(u32::MAX)
        }
    };
    if params.is_empty() {
        return Vec::new();
    }
    let mut numbers = Vec::new();
    let mut next = Next::Code;
    for part in params.split(';') {
        let mut sub: Vec<u32> = part.split(':').map(number).collect();
        let head = sub[0];
        match next {
            Next::Values(left) => {
                numbers.push(head);
                next = if left > 1 {
                    Next::Values(left - 1)
                } else {
                    Next::Code
                };
            }
            Next::Mode => {
                next = Next::Code;
                if sub.len() == 1 {
                    numbers.push(head);
                    match head {
                        5 => next = Next::Values(1),
                        2 => next = Next::Values(3),
                        _ => {}
                    }
                    continue;
                }
                // The mode's own fields after colons (`38;2:255:0:0`).
                if head == 2 && sub.len() >= 5 {
                    sub.remove(1);
                }
                sub.truncate(match head {
                    5 => 2,
                    2 => 4,
                    _ => 1,
                });
                numbers.extend(sub);
            }
            Next::Code if sub.len() == 1 => {
                numbers.push(head);
                if matches!(head, 38 | 48 | 58) {
                    next = Next::Mode;
                }
            }
            // A variant of a style (`4:3`, a curly underline) reads as the style; `4:0` ends it.
            Next::Code if !matches!(head, 38 | 48 | 58) => {
                numbers.push(if head == 4 && sub[1] == 0 { 24 } else { head });
            }
            Next::Code => {
                if sub[1] == 2 && sub.len() >= 6 {
                    sub.remove(2);
                }
                sub.truncate(match sub[1] {
                    5 => 3,
                    2 => 5,
                    _ => 2,
                });
                numbers.extend(sub);
            }
        }
    }
    numbers
}

impl Line {
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// Another content has another stamp; an empty line's is 0.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// `serializedLineLength`: its length with the escapes that set its styles.
    fn serialized(&self) -> usize {
        let mut length = 0;
        let mut pen = Pen::default();
        for run in &self.runs {
            if run.pen != pen {
                length += run.pen.sgr_units();
                pen = run.pen;
            }
            length += units_of(&run.text);
        }
        if pen != Pen::default() {
            length += Pen::default().sgr_units();
        }
        length
    }

    /// `pushRun`.
    fn push(&mut self, pen: Pen, text: &str) {
        if text.is_empty() {
            return;
        }
        self.units += units_of(text);
        self.width += width_of(text);
        match self.runs.last_mut() {
            Some(last) if last.pen == pen => last.text.push_str(text),
            _ => self.runs.push(Run {
                pen,
                text: text.to_owned(),
            }),
        }
    }

    fn push_line(&mut self, other: &Line) {
        for run in &other.runs {
            self.push(run.pen, &run.text);
        }
    }

    /// `sliceLine`: the columns from `start` to `end`. Cutting a wide character leaves a space in
    /// its other cell. A mark goes with its character; one before any goes with `leading`.
    fn slice(&self, start: usize, end: usize, leading: bool) -> Line {
        let mut out = Line::default();
        if start >= end && !leading {
            return out;
        }
        let mut col = 0;
        // The cells of the last character that takes some.
        let mut base = 0;
        let mut base_end = 0;
        for run in &self.runs {
            if col > end {
                break;
            }
            if run.text.is_ascii() {
                let run_end = col + run.text.len();
                if run_end > start && col < end {
                    let to = run.text.len().min(end - col);
                    let from = start.saturating_sub(col).min(to);
                    out.push(run.pen, &run.text[from..to]);
                }
                base = run_end - 1;
                base_end = run_end;
                col = run_end;
                continue;
            }
            let mut text = String::new();
            for character in run.text.chars() {
                if col > end {
                    break;
                }
                let width = char_width(character);
                if width > 0 {
                    base = col;
                    base_end = col + width;
                }
                if width == 0 {
                    let kept = if base_end == 0 {
                        leading
                    } else {
                        base >= start && base < end && base_end <= end
                    };
                    if kept {
                        text.push(character);
                    }
                } else if col < end && col + width > start {
                    if col >= start && col + width <= end {
                        text.push(character);
                    } else {
                        let cells = end.min(col + width) - start.max(col);
                        text.extend(std::iter::repeat_n(' ', cells));
                    }
                }
                col += width;
            }
            out.push(run.pen, &text);
        }
        out
    }

    /// Writes `text` over what is at `col`, where it stands in one run of the same style: the
    /// frequent redraw, without copying the line. False when it does not.
    fn overwrite_in_place(&mut self, col: usize, text: &str, pen: Pen) -> bool {
        if !text.is_ascii() {
            return false;
        }
        let mut start = 0;
        for run in &mut self.runs {
            if !run.text.is_ascii() {
                return false;
            }
            let end = start + run.text.len();
            if col < end {
                if run.pen != pen || col + text.len() > end {
                    return false;
                }
                let at = col - start;
                run.text.replace_range(at..at + text.len(), text);
                return true;
            }
            start = end;
        }
        false
    }

    /// `trimLineStart`: drops `units` from its start, and the marks that would then have lost their
    /// character. Gives the columns that went.
    fn trim_start(&mut self, units: usize) -> usize {
        let before = self.width;
        let mut left = units;
        let mut dropped = 0;
        while dropped < self.runs.len() {
            let text = &self.runs[dropped].text;
            let mut cut = 0;
            for character in text.chars() {
                if left == 0 {
                    let earlier = self.runs[..dropped].iter().rev();
                    let earlier = earlier.flat_map(|run| run.text.chars().rev());
                    if !is_detached(character, text[..cut].chars().rev().chain(earlier)) {
                        break;
                    }
                }
                left = left.saturating_sub(character.len_utf16());
                cut += character.len_utf8();
            }
            self.units -= units_of(&text[..cut]);
            self.width -= width_of(&text[..cut]);
            if cut < text.len() {
                self.runs[dropped].text.drain(..cut);
                break;
            }
            dropped += 1;
        }
        self.runs.drain(..dropped);
        before - self.width
    }

    /// The same, `units` counted with the escapes that set its styles (`styleAt`).
    fn trim_start_serialized(&mut self, units: usize) {
        let mut passed = 0;
        let mut text = 0;
        let mut pen = Pen::default();
        for run in &self.runs {
            if run.pen != pen {
                passed += run.pen.sgr_units();
                pen = run.pen;
            }
            let length = units_of(&run.text);
            if passed + length > units {
                text += units.saturating_sub(passed);
                break;
            }
            passed += length;
            text += length;
        }
        self.trim_start(text);
    }

    /// Past `MAX_LINE_RUNS`, the oldest pieces become one without style, so that a line of
    /// coloured letters stays cheap.
    fn flatten(&mut self) {
        if self.runs.len() <= MAX_LINE_RUNS {
            return;
        }
        let plain = self.runs.len() - MAX_LINE_RUNS / 8;
        let text: String = self.runs.drain(..plain).map(|run| run.text).collect();
        let pen = Pen::default();
        self.runs.insert(0, Run { pen, text });
    }
}

/// What to do with a complete escape sequence.
enum Sequence {
    /// Its final byte.
    Csi(char),
    Escape(char),
    /// It has no effect here.
    None,
}

impl TerminalOutput {
    fn with_limit(max: usize) -> Self {
        Self {
            max,
            settled: VecDeque::new(),
            settled_from: 0,
            settled_to: 0,
            settled_ever: 0,
            lines: VecDeque::from([Line::default()]),
            row: 0,
            col: 0,
            pen: Pen::default(),
            saved: None,
            pending: String::new(),
            truncated: false,
            overfull: false,
            stamps: 0,
            changes: 0,
            shown_from: 0,
            shown_cut: None,
        }
    }

    /// Empty again. The stamps go on, so that no new line passes for an old one.
    pub fn restart(&mut self) {
        let (stamps, changes) = (self.stamps, self.changes);
        *self = Self::with_limit(self.max);
        (self.stamps, self.changes) = (stamps, changes + 1);
    }

    /// Another number each time something may have changed: with the same one, what was read of it
    /// holds.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// Whether something of the output is not kept.
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    /// How many lines are kept. The last one may be empty: the output ends with a newline.
    pub fn len(&self) -> usize {
        self.settled.len() + self.lines.len() - self.shown_from
    }

    /// Nothing to show, not even a newline.
    pub fn is_empty(&self) -> bool {
        self.len() == 1 && self.line(0).is_empty()
    }

    /// The number of the line `line(0)` since the start of the output.
    pub fn first_line(&self) -> u64 {
        self.settled_ever - self.settled.len() as u64 + self.shown_from as u64
    }

    /// The line at `index` of those kept.
    ///
    /// # Panics
    ///
    /// When there is none.
    pub fn line(&self, index: usize) -> &Line {
        if index == 0
            && let Some(cut) = &self.shown_cut
        {
            return cut;
        }
        let index = self.shown_from + index;
        match self.settled.get(index) {
            Some(settled) => &settled.line,
            None => &self.lines[index - self.settled.len()],
        }
    }

    /// The whole of what is kept, without its styles.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for index in 0..self.len() {
            if index > 0 {
                text.push('\n');
            }
            for run in self.line(index).runs() {
                text.push_str(&run.text);
            }
        }
        text
    }

    /// Takes the next piece of the output (`appendTerminalOutputScreen`).
    pub fn append(&mut self, chunk: &str) {
        if chunk.is_empty() {
            return;
        }
        self.changes += 1;
        if self.pending.is_empty() {
            self.pending = self.feed(chunk);
        } else {
            let mut input = std::mem::take(&mut self.pending);
            input.push_str(chunk);
            self.pending = self.feed(&input);
        }
        self.fit_line();
        self.fit_window();
        self.fit_settled(self.max);
        self.find_tail();
    }

    fn stamp(&mut self, row: usize) {
        self.stamps += 1;
        let line = &mut self.lines[row];
        line.stamp = if line.is_empty() { 0 } else { self.stamps };
    }

    /// The live lines hold no more than the limit: the first ones scroll out, then those under the
    /// cursor, which cannot, keep their ends.
    fn fit_window(&mut self) {
        let mut window: usize = self.lines.iter().map(|line| line.units).sum();
        while window > self.max && self.row > 0 {
            window -= self.scroll_out();
        }
        if window <= self.max {
            return;
        }
        let above = self.lines.range(..=self.row).map(|line| line.units);
        let mut budget = self.max.saturating_sub(above.sum());
        for row in self.row + 1..self.lines.len() {
            let units = self.lines[row].units;
            let kept = units.min(budget);
            if kept < units {
                self.truncated = true;
                let removed = self.lines[row].trim_start(units - kept);
                self.stamp(row);
                self.pull_saved(row, removed);
            }
            budget = budget.saturating_sub(self.lines[row].units);
        }
    }

    /// The saved cursor follows what is cut before it on its line.
    fn pull_saved(&mut self, row: usize, removed: usize) {
        if let Some(saved) = self.saved.as_mut().filter(|saved| saved.row == row) {
            saved.col = saved.col.saturating_sub(removed);
        }
    }

    /// The settled lines hold no more than `max` units with their escapes.
    fn fit_settled(&mut self, max: usize) {
        let total = self.settled_to - self.settled_from;
        let Some(start) = total.checked_sub(max as u64).filter(|over| *over > 0) else {
            return;
        };
        self.truncated = true;
        let start = self.settled_from + start;
        let (first, inside) = self.tail_at(start);
        self.settled.drain(..first);
        self.settled_from = self.settled_to;
        if let Some(front) = self.settled.front_mut() {
            if inside > 0 {
                front.line.trim_start_serialized(inside);
                self.stamps += 1;
                front.line.stamp = if front.line.is_empty() {
                    0
                } else {
                    self.stamps
                };
            }
            self.settled_from = front.end - front.line.serialized() as u64 - 1;
        }
    }

    /// `terminalOutputTail`: the first line of a tail that starts at `start`, and what to cut from
    /// it. The line `start` falls in goes whole when little is left of it.
    fn tail_at(&self, start: u64) -> (usize, usize) {
        let index = self.settled.partition_point(|line| line.end <= start);
        let from = match index.checked_sub(1) {
            Some(before) => self.settled[before].end,
            None => self.settled_from,
        };
        if index < self.settled.len() {
            return self.cut_at(
                index,
                start - from,
                Some(self.settled[index].end - start - 1),
            );
        }
        let mut from = from;
        for (row, line) in self.lines.iter().enumerate() {
            let end = from + line.serialized() as u64;
            let last = row + 1 == self.lines.len();
            if end + u64::from(!last) > start || last {
                let left = (!last).then(|| end - start);
                return self.cut_at(index + row, start - from, left);
            }
            from = end + 1;
        }
        (index, 0)
    }

    /// `inside`: how far into the line at `index` the tail starts. `left`: what is left of it
    /// before its newline, if it has one.
    fn cut_at(&self, index: usize, inside: u64, left: Option<u64>) -> (usize, usize) {
        if inside == 0 {
            (index, 0)
        } else if left.is_some_and(|left| left * 4 < self.max as u64) {
            (index + 1, 0)
        } else {
            (index, inside as usize)
        }
    }

    /// `formatTerminalOutput`: the settled lines and the live ones together may be over the limit.
    fn find_tail(&mut self) {
        let window: usize = self.lines.iter().map(Line::serialized).sum();
        let to = self.settled_to + (window + self.lines.len() - 1) as u64;
        self.shown_from = 0;
        self.shown_cut = None;
        let total = to - self.settled_from;
        if total <= self.max as u64 {
            return;
        }
        self.truncated = true;
        let (first, inside) = self.tail_at(to - self.max as u64);
        self.shown_from = first;
        if inside > 0 {
            let mut line = self.line(0).clone();
            line.trim_start_serialized(inside);
            self.stamps += 1;
            line.stamp = if line.is_empty() { 0 } else { self.stamps };
            self.shown_cut = Some(line);
        }
    }

    /// The line being written holds no more than the limit. An output without a newline is trimmed
    /// here, once a chunk rather than once a character: nothing looks at its start before the
    /// cursor moves, and each move comes through here first.
    fn fit_line(&mut self) {
        if !std::mem::take(&mut self.overfull) {
            return;
        }
        let line = &mut self.lines[self.row];
        let removed = line.trim_start(line.units.saturating_sub(self.max));
        self.truncated = true;
        self.col = self.col.saturating_sub(removed);
        self.pull_saved(self.row, removed);
        self.stamp(self.row);
    }

    fn write(&mut self, text: &str, insert: bool) {
        if text.is_empty() {
            return;
        }
        if self.col != self.lines[self.row].width {
            self.fit_line();
        }
        let (col, pen) = (self.col, self.pen);
        let line = &mut self.lines[self.row];
        if col == line.width {
            line.push(pen, text);
        } else if insert || !line.overwrite_in_place(col, text, pen) {
            let width = width_of(text);
            let end = line.width;
            let mut out = line.slice(0, col.min(end), true);
            out.push(Pen::default(), &" ".repeat(col.saturating_sub(end)));
            out.push(pen, text);
            out.push_line(&line.slice(if insert { col } else { col + width }, end, false));
            *line = out;
        }
        line.flatten();
        self.overfull = line.units > self.max;
        // An endless line in one chunk: what is far over the limit goes now.
        let far_over = line.units > 2 * self.max;
        if !insert {
            self.col += width_of(text);
        }
        self.stamp(self.row);
        if far_over {
            self.fit_line();
        }
    }

    fn newline(&mut self) {
        self.fit_line();
        self.row += 1;
        self.col = 0;
        if self.row == self.lines.len() {
            self.lines.push_back(Line::default());
        }
        while self.lines.len() > LIVE_LINES {
            self.scroll_out();
        }
    }

    /// The first live line is settled. Gives its units.
    fn scroll_out(&mut self) -> usize {
        let Some(line) = self.lines.pop_front() else {
            return 0;
        };
        let units = line.units;
        self.row -= 1;
        if let Some(saved) = &mut self.saved {
            saved.row = saved.row.saturating_sub(1);
        }
        self.settled_to += line.serialized() as u64 + 1;
        self.settled_ever += 1;
        let end = self.settled_to;
        self.settled.push_back(Settled { line, end });
        // Cut at twice the limit, then to the limit: rarely, and never far over.
        if self.settled_to - self.settled_from > 2 * self.max as u64 {
            self.fit_settled(self.max);
        }
        units
    }

    fn move_to(&mut self, row: i64, col: i64) {
        self.row = row.clamp(0, LIVE_LINES as i64 - 1) as usize;
        while self.lines.len() <= self.row {
            self.lines.push_back(Line::default());
        }
        // A huge column would otherwise pad a line without end.
        self.col = col.clamp(0, 2 * TAIL_UNITS as i64) as usize;
    }

    /// A control outside a sequence. False for a character that is none of them.
    fn control(&mut self, character: char) -> bool {
        match character {
            '\n' | '\u{b}' | '\u{c}' => self.newline(),
            '\r' => {
                self.fit_line();
                self.col = 0;
            }
            '\u{8}' => {
                self.fit_line();
                self.col = self.col.saturating_sub(1);
            }
            '\u{7}' | '\0' => {}
            _ => return false,
        }
        true
    }

    /// Applies `input`; gives the unfinished sequence left at its end.
    fn feed(&mut self, input: &str) -> String {
        let bytes = input.as_bytes();
        let mut printable = 0;
        let mut index = 0;
        while let Some(&byte) = bytes.get(index) {
            // The C1 controls (U+0080 to U+009F) are two bytes, the first always 0xc2.
            let c1 = (byte == 0xc2)
                .then(|| bytes.get(index + 1).copied())
                .flatten()
                .filter(|next| *next < 0xa0);
            if c1.is_none() && (byte == b'\t' || (byte >= 0x20 && byte != 0x7f)) {
                index += 1;
                continue;
            }
            self.write(&input[printable..index], false);
            // DCS, SOS, CSI, OSC, PM and APC: each is `ESC` and its code less 0x40.
            let introducer = c1
                .filter(|code| matches!(code, 0x90 | 0x98 | 0x9b | 0x9d | 0x9e | 0x9f))
                .map(|code| char::from(code - 0x40));
            index += if c1.is_some() { 2 } else { 1 };
            if introducer.is_none() && byte != 0x1b {
                self.control(char::from(byte));
                printable = index;
                continue;
            }
            let mut rest = &input[index..];
            let introducer = introducer.or_else(|| {
                // Controls between an ESC and its sequence are applied, and are not part of it.
                while let Some(character) = rest.chars().next().filter(|c| self.control(*c)) {
                    rest = &rest[character.len_utf8()..];
                }
                let next = rest.chars().next()?;
                rest = &rest[next.len_utf8()..];
                Some(next)
            });
            let Some(introducer) = introducer else {
                return ESC.into();
            };
            match introducer {
                // It starts another sequence.
                ESC => index = input.len() - rest.len() - 1,
                '[' => {
                    let (length, last) = csi_length(rest);
                    // The controls inside are applied before the sequence.
                    let mut body = String::new();
                    for character in rest[..length].chars() {
                        let applied = matches!(character, '\0' | '\u{7}'..='\u{8}' | '\n'..='\r')
                            && self.control(character);
                        if !applied {
                            body.push(character);
                        }
                    }
                    let Some(last) = last else {
                        return pending(introducer, &body);
                    };
                    if let Sequence::Csi(last) = last {
                        body.truncate(body.len() - last.len_utf8());
                        self.csi(&body, last);
                    }
                    index = input.len() - rest.len() + length;
                }
                ']' | 'P' | 'X' | '_' | '^' => {
                    let Some(length) = string_length(introducer, rest) else {
                        return pending(introducer, rest);
                    };
                    index = input.len() - rest.len() + length;
                }
                _ => {
                    let (length, last) = escape_length(introducer, rest);
                    let Some(last) = last else {
                        return pending(introducer, &rest.replace('\0', ""));
                    };
                    if let Sequence::Escape(last) = last {
                        self.escape(last);
                    }
                    index = input.len() - rest.len() + length;
                }
            }
            printable = index;
        }
        self.write(&input[printable..], false);
        String::new()
    }

    fn csi(&mut self, params: &str, last: char) {
        let numeric = |b: u8| b.is_ascii_digit() || b == b';' || b == b':';
        if !params.bytes().all(numeric) || (last != 'm' && params.contains(':')) {
            return;
        }
        let numbers = csi_params(params);
        if last == 'm' {
            self.pen.apply(&numbers);
            return;
        }
        self.fit_line();
        let first = numbers.first().copied();
        let count = first.unwrap_or(1).max(1) as usize;
        let (row, col) = (self.row as i64, self.col as i64);
        let step = count as i64;
        match last {
            // The writing starts on a cell the line has.
            '@' if self.col < self.lines[self.row].width => {
                self.write(&" ".repeat(count.min(self.max)), true);
            }
            'A' => self.move_to(row - step, col),
            'B' | 'e' => self.move_to(row + step, col),
            'C' | 'a' => self.move_to(row, col + step),
            'D' => self.move_to(row, col - step),
            'E' => self.move_to(row + step, 0),
            'F' => self.move_to(row - step, 0),
            'G' | '`' => self.move_to(row, step - 1),
            // From a stop, the one before it.
            'Z' => self.move_to(row, ((col + TAB - 1) / TAB - step) * TAB),
            'd' => self.move_to(step - 1, col),
            // Rows count from the top of the live lines: a command has no screen height here.
            'H' | 'f' => {
                let column = numbers.get(1).copied().unwrap_or(1).max(1);
                self.move_to(step - 1, i64::from(column) - 1);
            }
            'b' => self.repeat(count),
            'X' => {
                let line = &self.lines[self.row];
                let width = count.min(line.width.saturating_sub(self.col));
                if width > 0 {
                    let mut out = line.slice(0, self.col, true);
                    out.push(Pen::default(), &" ".repeat(width));
                    out.push_line(&line.slice(self.col + width, line.width, false));
                    self.set_line(out);
                }
            }
            'K' => self.erase_line(first.unwrap_or(0)),
            'M' => {
                // The rows under move up; as many empty ones keep the height.
                let end = self.lines.len().min(self.row + count);
                let deleted = self.lines.drain(self.row..end).count();
                self.lines
                    .extend(std::iter::repeat_n(Line::default(), deleted));
                self.col = 0;
            }
            'L' => {
                let added = count.min(LIVE_LINES);
                let below = self.lines.split_off(self.row);
                self.lines
                    .extend(std::iter::repeat_n(Line::default(), added));
                self.lines.extend(below);
                self.lines.truncate(LIVE_LINES);
                self.col = 0;
            }
            'J' => self.erase_display(first.unwrap_or(0)),
            's' => self.save(None),
            'u' => {
                if let Some(saved) = self.saved {
                    self.move_to(saved.row as i64, saved.col as i64);
                }
            }
            _ => {}
        }
    }

    fn save(&mut self, pen: Option<Pen>) {
        self.saved = Some(Saved {
            row: self.row,
            col: self.col,
            pen,
        });
    }

    fn set_line(&mut self, line: Line) {
        self.lines[self.row] = line;
        self.stamp(self.row);
    }

    /// Writes what is left of the cursor again, `count` times.
    fn repeat(&mut self, count: usize) {
        let line = &self.lines[self.row];
        let cell = |columns: usize| {
            let start = self.col.saturating_sub(columns);
            let cell = line.slice(start, self.col, start == 0 && self.col > 0);
            cell.runs.into_iter().map(|run| run.text).collect()
        };
        let wide: String = cell(2);
        let is_wide = wide.chars().next().is_some_and(|c| char_width(c) == 2);
        let text = if is_wide { wide } else { cell(1) };
        let units = units_of(&text);
        if units > 0 {
            self.write(&text.repeat(count.min(self.max.div_ceil(units))), false);
        }
    }

    /// `eraseLine`: 0 from the cursor on, 1 up to it, 2 all of it.
    fn erase_line(&mut self, mode: u32) {
        let line = &self.lines[self.row];
        let col = self.col;
        let erased = match mode {
            0 => line.slice(0, col, col > 0),
            1 => {
                let mut out = Line::default();
                out.push(Pen::default(), &" ".repeat(line.width.min(col + 1)));
                out.push_line(&line.slice(col + 1, line.width, false));
                out
            }
            2 => Line::default(),
            _ => return,
        };
        self.set_line(erased);
    }

    fn erase_display(&mut self, mode: u32) {
        match mode {
            0 => {
                self.erase_line(0);
                self.lines.truncate(self.row + 1);
            }
            1 => {
                for line in self.lines.range_mut(..self.row) {
                    *line = Line::default();
                }
                self.erase_line(1);
            }
            2 => {
                self.lines = VecDeque::from([Line::default()]);
                (self.row, self.col) = (0, 0);
            }
            3 => {
                self.truncated |= !self.settled.is_empty();
                self.settled.clear();
                self.settled_from = self.settled_to;
            }
            _ => {}
        }
    }

    fn escape(&mut self, last: char) {
        self.fit_line();
        match last {
            // A reset: as `clear` does, and the pen and the saved cursor with it.
            'c' => {
                self.erase_display(3);
                self.erase_display(2);
                self.pen = Pen::default();
                self.saved = None;
            }
            '7' => self.save(Some(self.pen)),
            '8' => {
                if let Some(saved) = self.saved {
                    self.move_to(saved.row as i64, saved.col as i64);
                    self.pen = saved.pen.unwrap_or(self.pen);
                }
            }
            'M' if self.row > 0 => self.row -= 1,
            'M' => {
                // At the top, the live lines go down under a new one; the last leaves when there
                // are too many or it is empty, so that the height holds.
                self.lines.push_front(Line::default());
                if self.lines.len() > LIVE_LINES || self.lines.back().is_some_and(Line::is_empty) {
                    self.lines.pop_back();
                }
            }
            'E' => self.newline(),
            // A line feed that keeps the column.
            'D' => {
                let col = self.col;
                self.newline();
                self.col = col;
            }
            _ => {}
        }
    }
}

/// An unfinished sequence, kept for the next chunk. Of a long string (a window's title, an image)
/// only its start and what may be its end stay, so that its text remains hidden; anything else as
/// long is not a sequence, and goes.
fn pending(introducer: char, body: &str) -> String {
    let whole = 2 + units_of(body);
    if whole <= MAX_PENDING_ESCAPE {
        return format!("{ESC}{introducer}{body}");
    }
    if introducer == '[' || !is_string_introducer(introducer) {
        return String::new();
    }
    let ending = if body.ends_with(ESC) { "\u{1b}" } else { "" };
    format!("{ESC}{introducer}{ending}")
}

fn is_string_introducer(introducer: char) -> bool {
    matches!(introducer, ']' | 'P' | 'X' | '_' | '^')
}

/// How far the control sequence whose parameters start `rest` goes, and how it ends: `None` while
/// its end is not there.
fn csi_length(rest: &str) -> (usize, Option<Sequence>) {
    for (at, character) in rest.char_indices() {
        match character {
            // As xterm does: another sequence starts, which leaves this one without effect.
            ESC => return (at, Some(Sequence::None)),
            '@'..='~' => return (at + 1, Some(Sequence::Csi(character))),
            // Cancelled, or not a control sequence after all: the character goes with it.
            '\u{18}' | '\u{1a}' | '\u{80}'.. => {
                return (at + character.len_utf8(), Some(Sequence::None));
            }
            _ => {}
        }
    }
    (rest.len(), None)
}

/// How far the string whose text starts `rest` goes: to its terminator, or to a newline, so that a
/// stray byte cannot hide the output that follows. `None` while its end is not there.
fn string_length(introducer: char, rest: &str) -> Option<usize> {
    for (at, character) in rest.char_indices() {
        match character {
            '\u{7}' if introducer == ']' => return Some(at + 1),
            '\u{18}' | '\u{1a}' | '\u{9c}' => return Some(at + character.len_utf8()),
            '\n' => return Some(at),
            ESC => {
                let next = rest[at + 1..].chars().next()?;
                return Some(if next == '\\' { at + 2 } else { at });
            }
            _ => {}
        }
    }
    None
}

/// The same for the other escapes: intermediate characters, then a final one (ECMA-35).
fn escape_length(introducer: char, rest: &str) -> (usize, Option<Sequence>) {
    let intermediate = |c: char| c == '\0' || (' '..='/').contains(&c);
    if !intermediate(introducer) {
        return (0, Some(Sequence::Escape(introducer)));
    }
    let last = rest.char_indices().find(|(_, c)| !intermediate(*c));
    match last {
        None => (rest.len(), None),
        // A control is not a final character: it is applied after.
        Some((at, last)) if !('0'..='~').contains(&last) => (at, Some(Sequence::None)),
        Some((at, _)) => (at + 1, Some(Sequence::None)),
    }
}

/// `TERMINAL_PALETTES.dark`: the sixteen colours.
const PALETTE: [[u8; 3]; 16] = [
    [0x3b, 0x40, 0x48],
    [0xf4, 0x70, 0x67],
    [0x57, 0xab, 0x5a],
    [0xc6, 0x90, 0x26],
    [0x53, 0x9b, 0xf5],
    [0xb0, 0x83, 0xf0],
    [0x39, 0xc5, 0xcf],
    [0xad, 0xba, 0xc7],
    [0x76, 0x83, 0x90],
    [0xff, 0x93, 0x8a],
    [0x6b, 0xc4, 0x6d],
    [0xda, 0xaa, 0x3f],
    [0x6c, 0xb6, 0xff],
    [0xdc, 0xbd, 0xfb],
    [0x56, 0xd4, 0xdd],
    [0xcd, 0xd9, 0xe5],
];

impl Color {
    /// `resolveColor` and `xtermColor`; `None` for the text's own colour.
    fn rgb(self) -> Option<[u8; 3]> {
        Some(match self {
            Self::Default => return None,
            Self::Named(code) => {
                let bright = if code >= 90 { 8 } else { 0 };
                PALETTE[usize::from(code % 10) + bright]
            }
            Self::Indexed(index @ 0..16) => PALETTE[usize::from(index)],
            Self::Indexed(index @ 232..) => [8 + (index - 232) * 10; 3],
            Self::Indexed(index) => {
                let cube = index - 16;
                let channel = |value: u8| if value == 0 { 0 } else { 55 + value * 40 };
                [channel(cube / 36), channel(cube / 6 % 6), channel(cube % 6)]
            }
            Self::Rgb(r, g, b) => [r, g, b],
        })
    }
}

/// How a run looks (`spanStyle`): the colours to draw it with, `None` for the text's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub color: Option<[u8; 3]>,
    pub background: Option<[u8; 3]>,
}

impl Pen {
    pub fn look(&self) -> Look {
        let mut color = self.foreground.rgb();
        let mut background = self.background.rgb();
        if self.inverse {
            (color, background) = (background, Some(color.unwrap_or(PALETTE[7])));
        }
        // A badge such as `PASS` on green expects a terminal's own palette: its text stays
        // readable on this one.
        if let Some(behind) = background
            && color.is_none_or(|color| contrast(color, behind) < 3.0)
        {
            color = Some(if luminance(behind) > 0.3 {
                [0x1f, 0x23, 0x28]
            } else {
                [0xff; 3]
            });
        }
        Look { color, background }
    }
}

fn luminance([r, g, b]: [u8; 3]) -> f64 {
    let channel = |value: u8| {
        let scaled = f64::from(value) / 255.0;
        if scaled <= 0.03928 {
            scaled / 12.92
        } else {
            ((scaled + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
