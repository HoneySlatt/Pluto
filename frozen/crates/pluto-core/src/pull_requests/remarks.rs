//! The comments that a reader writes on lines, which wait for the review that they go with
//! (`PullRequestReviewCommentDraft`, `resolveDiffReviewAnchor` of `reviewCommentContext.ts`).
//!
//! Each keeps the commit that it was written on, and how its lines read there. Once later commits
//! are loaded it is for the lines that read so now, or for none: it never goes to another line
//! because their numbers moved. It follows its lines only when no others can be taken for them:
//! nothing changed in their hunk, or they read so once in the file, then and now, and are still
//! beside a line that has a word in it. Otherwise it is held, and its reader is told why (`Loss`).

use std::hash::{DefaultHasher, Hash, Hasher};

use serde_json::{Value, json};

use super::changes::{Alone, ChangedFile, Changes, Shown};
use crate::diff::{Hunk, Line, LineKind, Row, Side};

/// A line of a diff (`PullRequestReviewPosition`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Added(u32),
    Deleted(u32),
    Context { old: u32, new: u32 },
}

impl Position {
    pub fn of(line: &Line) -> Self {
        match line.kind {
            LineKind::Addition => Self::Added(line.new),
            LineKind::Deletion => Self::Deleted(line.old),
            LineKind::Context => Self::Context {
                old: line.old,
                new: line.new,
            },
        }
    }

    /// The number it goes by, and on which side.
    pub fn anchor(self) -> (Side, u32) {
        match self {
            Self::Added(new) | Self::Context { new, .. } => (Side::New, new),
            Self::Deleted(old) => (Side::Old, old),
        }
    }

    fn to_json(self) -> Value {
        match self {
            Self::Added(new) => json!({"kind": "added", "newLine": new}),
            Self::Deleted(old) => json!({"kind": "deleted", "oldLine": old}),
            // Its two numbers are of one line: it goes by the new one, as in the unified diff.
            Self::Context { old, new } => {
                json!({"kind": "context", "oldLine": old, "newLine": new, "side": "right"})
            }
        }
    }

    fn read(value: &Value) -> Option<Self> {
        let number = |key: &str| {
            let number = value[key].as_u64().filter(|number| *number > 0)?;
            u32::try_from(number).ok()
        };
        match value["kind"].as_str()? {
            "added" => Some(Self::Added(number("newLine")?)),
            "deleted" => Some(Self::Deleted(number("oldLine")?)),
            "context" => Some(Self::Context {
                old: number("oldLine")?,
                new: number("newLine")?,
            }),
            _ => None,
        }
    }
}

/// The first or the last line of a comment, as it read.
#[derive(Clone, Debug, PartialEq, Eq)]
struct End {
    position: Position,
    text: String,
}

impl End {
    fn of(line: &Line) -> Self {
        Self {
            position: Position::of(line),
            text: line.text.clone(),
        }
    }

    /// Whether `line` reads the same, whatever its number is.
    fn reads(&self, line: &Line) -> bool {
        let same = |one: Position, other: Position| {
            std::mem::discriminant(&one) == std::mem::discriminant(&other)
        };
        same(self.position, Position::of(line)) && self.text == line.text
    }
}

/// The lines that a comment is on; one without a `start`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lines {
    pub start: Option<Position>,
    pub end: Position,
}

impl Lines {
    /// "Line 12", "Lines 10 to 12".
    pub fn label(self) -> String {
        let number = |position: Position| position.anchor().1;
        match self.start {
            Some(start) if number(start) != number(self.end) => {
                format!("Lines {} to {}", number(start), number(self.end))
            }
            _ => format!("Line {}", number(self.end)),
        }
    }
}

/// Where a comment stands in the diff of the commit that its reader has read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    At(Lines),
    /// On no line that is surely its own (`Loss`).
    Gone,
    /// What was read of the diff does not tell yet.
    Unread,
}

/// Why a comment stands on no line of a diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loss {
    /// No line reads as its own did.
    Gone,
    /// Some do, and may be others.
    Doubt,
    /// They may be in what is not read here: the forge withheld it, or there was no room for it.
    Beyond,
}

/// A comment on a line, or on several of one hunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remark {
    pub path: String,
    /// What the file was called before, when it was renamed.
    old_path: Option<String>,
    start: Option<End>,
    end: End,
    /// How many rows of the diff it is on.
    rows: usize,
    /// How its hunk read, and where it was (`print_of_hunk`).
    hunk: Option<u64>,
    /// What tells its lines in another diff; `None` when others of the file read as its first and
    /// its last do.
    around: Option<Around>,
    /// The commit that it was written on.
    pub commit: String,
    pub body: String,
}

/// How the lines of a comment read (`print_of`), and the one before and the one after them: none of
/// these that is blank or a brace, which are beside anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Around {
    lines: u64,
    beside: [Option<u64>; 2],
}

impl Around {
    /// Of the `count` rows of a file from `first` on.
    fn of(shown: &Shown, first: usize, count: usize) -> Self {
        let rows = shown.rows(false);
        let own = (first..first + count).filter_map(|at| line_at(shown, at));
        let beside = [first.checked_sub(1), Some(first + count)].map(|at| {
            let line = line_at(shown, at.filter(|at| rows.hunk(*at) == rows.hunk(first))?)?;
            let says = line.text.contains(char::is_alphanumeric);
            says.then(|| print_of(&line.text))
        });
        Self {
            lines: print_of(own.map(read_as).collect::<Vec<_>>()),
            beside,
        }
    }

    /// The same lines, with one of those beside them still there.
    fn is_same(self, other: Self) -> bool {
        let mut beside = self.beside.into_iter().zip(other.beside);
        self.lines == other.lines && beside.any(|(one, other)| one.is_some() && one == other)
    }

    fn to_json(self) -> Value {
        json!({"lines": self.lines, "beside": self.beside})
    }

    fn read(value: &Value) -> Option<Self> {
        Some(Self {
            lines: value["lines"].as_u64()?,
            beside: [0, 1].map(|side| value["beside"][side].as_u64()),
        })
    }
}

/// The line of a row, with the sides of the diff one below the other.
fn line_at(shown: &Shown, at: usize) -> Option<&Line> {
    match shown.rows(false).row(&shown.file, at)? {
        Row::Lines([line, _]) => line,
        Row::Gap(_) => None,
    }
}

/// A line as it is compared with those of another diff.
fn read_as(line: &Line) -> (u8, &str) {
    (line.kind as u8, &line.text)
}

/// A number for what is read. A later Pluto may have another one for the same lines: a comment that
/// was kept until then is held, never taken elsewhere.
fn print_of(read: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    read.hash(&mut hasher);
    hasher.finish()
}

/// All that a hunk reads, and where it starts.
fn print_of_hunk(hunk: &Hunk) -> u64 {
    let lines: Vec<_> = hunk.lines().map(read_as).collect();
    print_of((hunk.old_start, hunk.new_start, lines))
}

/// The first line of a comment on the rows of `whole` between `first` and `last`, the last one, and
/// how many they are. Where it cannot be on all of them, for they are in several hunks or the forge
/// takes no `ranges`, it is on the last line, as in T3.
fn ends(
    whole: &Shown,
    (first, last): (usize, usize),
    ranges: bool,
) -> Option<(Option<End>, End, usize)> {
    let rows = whole.rows(false);
    let end = End::of(line_at(whole, last)?);
    let one_hunk = rows.hunk(first).is_some() && rows.hunk(first) == rows.hunk(last);
    if !ranges || first >= last || !one_hunk {
        return Some((None, end, 1));
    }
    let start = End::of(line_at(whole, first)?);
    Some((Some(start), end, last - first + 1))
}

/// The lines that a comment on these `rows` of `file` is on (`Remark::new`).
pub fn lines_of(file: &ChangedFile, rows: (usize, usize), ranges: bool) -> Option<Lines> {
    let (start, end, _) = ends(&file.whole, rows, ranges)?;
    Some(Lines {
        start: start.map(|start| start.position),
        end: end.position,
    })
}

impl Remark {
    /// On the lines of `file` between two `rows`, which are those of its diff as a whole with its
    /// sides one below the other.
    pub fn new(
        file: &ChangedFile,
        rows: (usize, usize),
        ranges: bool,
        commit: &str,
        body: &str,
    ) -> Option<Self> {
        let whole = &file.whole;
        let (start, end, count) = ends(whole, rows, ranges)?;
        let first = rows.1 + 1 - count;
        let hunk = whole.rows(false).hunk(first);
        let hunk = hunk.and_then(|hunk| whole.file.hunks.get(hunk));
        let mut remark = Self {
            path: file.path().to_owned(),
            old_path: whole.file.old_path.clone().filter(|old| old != file.path()),
            start,
            end,
            rows: count,
            hunk: hunk.map(print_of_hunk),
            around: None,
            commit: commit.to_owned(),
            body: body.to_owned(),
        };
        let alone = remark.places(whole).nth(1).is_none();
        remark.around = alone.then(|| Around::of(whole, first, count));
        Some(remark)
    }

    /// The lines that it was written on.
    pub fn lines(&self) -> Lines {
        Lines {
            start: self.start.as_ref().map(|start| start.position),
            end: self.end.position,
        }
    }

    /// Where it is in the diff of the commit `head`, of which `changes` may have been read.
    pub fn stand(&self, head: &str, changes: Option<&Changes>) -> Stand {
        match self.place(head, changes) {
            Ok(lines) => Stand::At(lines),
            Err(Some(_)) => Stand::Gone,
            Err(None) => Stand::Unread,
        }
    }

    /// Why it stands on no line there (`Stand::Gone`).
    pub fn loss(&self, head: &str, changes: Option<&Changes>) -> Option<Loss> {
        self.place(head, changes).err().flatten()
    }

    /// Its lines, or why it has none once that is known.
    fn place(&self, head: &str, changes: Option<&Changes>) -> Result<Lines, Option<Loss>> {
        if self.commit == head {
            return Ok(self.lines());
        }
        // Until the page of those commits came, the files that are kept are of the ones before.
        let read = |changes: &&Changes| changes.read() && changes.came_for() == Some(head);
        let changes = changes.filter(read).ok_or(None)?;
        let file = changes.files.iter().find(|file| file.path() == self.path);
        let Some(file) = file.map(|file| changes.in_full(file)) else {
            return Err(match (changes.more(), changes.full || changes.stopped) {
                (true, _) => None,
                (_, true) => Some(Loss::Beyond),
                _ => Some(Loss::Gone),
            });
        };
        if file.withheld {
            let given_up = matches!(
                changes.alone(&self.path),
                Some(Alone::TooLarge | Alone::Empty)
            );
            let comes = changes.readable && !file.too_large && !given_up;
            return Err((!comes).then_some(Loss::Beyond));
        }
        self.found(&file.whole).map_err(Some)
    }

    /// Its lines in a file as it is now.
    fn found(&self, whole: &Shown) -> Result<Lines, Loss> {
        let rows = whole.rows(false);
        let (side, number) = self.end.position.anchor();
        let last = rows.place(&whole.file, side, number);
        let first = last.and_then(|last| (last + 1).checked_sub(self.rows));
        if let Some(first) = first
            && let Some(lines) = self.lines_at(whole, first)
            && let Some(hunk) = rows.hunk(first).and_then(|hunk| whole.file.hunks.get(hunk))
            && self.hunk == Some(print_of_hunk(hunk))
        {
            return Ok(lines);
        }
        let mut places = self.places(whole);
        let (first, lines) = places.next().ok_or(Loss::Gone)?;
        let alone = places.next().is_none();
        let now = || Around::of(whole, first, self.rows);
        match alone && self.around.is_some_and(|then| then.is_same(now())) {
            true => Ok(lines),
            false => Err(Loss::Doubt),
        }
    }

    /// The lines from the row `first` on, when the first and the last of as many as its own read as
    /// they do.
    fn lines_at(&self, whole: &Shown, first: usize) -> Option<Lines> {
        let rows = whole.rows(false);
        let last = first + self.rows - 1;
        let (one, other) = (line_at(whole, first)?, line_at(whole, last)?);
        let same = self.end.reads(other)
            && self.start.as_ref().is_none_or(|start| start.reads(one))
            // The forge takes none over two of them.
            && rows.hunk(first) == rows.hunk(last);
        same.then(|| Lines {
            start: self.start.as_ref().map(|_| Position::of(one)),
            end: Position::of(other),
        })
    }

    /// The first row and the lines of each place of a file that `lines_at` finds.
    fn places<'a>(&'a self, whole: &'a Shown) -> impl Iterator<Item = (usize, Lines)> + 'a {
        let all = 0..whole.rows(false).count;
        all.filter_map(|first| Some((first, self.lines_at(whole, first)?)))
    }

    /// As a review sends it, on those `lines`.
    pub fn payload(&self, lines: Lines) -> Value {
        let mut payload = json!({"path": self.path, "position": lines.end.to_json(),
            "body": self.body});
        if let Some(old) = &self.old_path {
            payload["oldPath"] = json!(old);
        }
        if let Some(start) = lines.start {
            payload["startPosition"] = start.to_json();
        }
        payload
    }

    /// As it is kept until then.
    pub fn to_json(&self) -> Value {
        let mut saved = self.payload(self.lines());
        saved["text"] = json!(self.end.text);
        if let Some(start) = &self.start {
            saved["startText"] = json!(start.text);
        }
        saved["rows"] = json!(self.rows);
        saved["hunk"] = json!(self.hunk);
        saved["around"] = json!(self.around.map(Around::to_json));
        saved["commit"] = json!(self.commit);
        saved
    }

    /// `None` for what this version cannot tell the line of.
    pub fn read(saved: &str) -> Option<Self> {
        let saved: Value = serde_json::from_str(saved).ok()?;
        let text = |key: &str| saved[key].as_str().map(str::to_owned);
        let end = |position: &str, words: &str| {
            Some(End {
                position: Position::read(&saved[position])?,
                text: text(words)?,
            })
        };
        let start = match saved["startPosition"].is_null() {
            true => None,
            false => Some(end("startPosition", "startText")?),
        };
        let rows = saved["rows"]
            .as_u64()
            .and_then(|rows| usize::try_from(rows).ok());
        Some(Self {
            path: text("path")?,
            old_path: text("oldPath"),
            end: end("position", "text")?,
            rows: match start {
                Some(_) => rows.filter(|rows| (2..=u32::MAX as usize).contains(rows))?,
                None => 1,
            },
            start,
            // Without them it is for the commit that it was written on, and followed to no other.
            hunk: saved["hunk"].as_u64(),
            around: Around::read(&saved["around"]),
            commit: text("commit")?,
            body: text("body")?,
        })
    }
}

#[cfg(test)]
mod tests;
