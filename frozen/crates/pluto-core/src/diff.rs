//! Unified git patches, as returned by `orchestration.getTurnDiff`, parsed
//! into files, hunks and change blocks with word-level emphasis for changed
//! pairs. Blocks are realigned like @pierre/diffs' `parsePatchFiles`
//! (`realignChangeContent.ts`), which both the unified and split views use.
use std::ops::Range;

use serde_json::Value;

use crate::timeline::repository_file_path;

#[cfg(test)]
mod as_before;
mod effort;
mod rows;
mod whitespace;

pub use effort::Effort;
pub use rows::{Gap, Row, Rows, Side, gaps};
#[cfg(test)]
pub use whitespace::without_whitespace;
pub use whitespace::without_whitespace_within;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Addition,
    Deletion,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub kind: LineKind,
    pub text: String,
    /// Old-side line number (context and deletions).
    pub old: u32,
    /// New-side line number (context and additions).
    pub new: u32,
    /// Byte ranges of `text` that changed relative to the paired line.
    pub emphasis: Vec<(usize, usize)>,
}

impl Line {
    /// The unified gutter number: the new side unless the line was deleted.
    pub fn number(&self) -> u32 {
        if self.kind == LineKind::Deletion {
            self.old
        } else {
            self.new
        }
    }
}

/// A run of unchanged lines, or deletions paired index by index with the
/// additions that replace them.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Context(Vec<Line>),
    Change {
        deletions: Vec<Line>,
        additions: Vec<Line>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hunk {
    pub old_start: u32,
    pub new_start: u32,
    pub blocks: Vec<Block>,
}

impl Hunk {
    /// Lines in unified order: each change lists its deletions first.
    pub fn lines(&self) -> impl Iterator<Item = &Line> {
        self.blocks
            .iter()
            .flat_map(|block| -> Box<dyn Iterator<Item = &Line> + '_> {
                match block {
                    Block::Context(lines) => Box::new(lines.iter()),
                    Block::Change {
                        deletions,
                        additions,
                    } => Box::new(deletions.iter().chain(additions.iter())),
                }
            })
    }

    fn lines_mut(&mut self) -> impl Iterator<Item = &mut Line> {
        self.blocks.iter_mut().flat_map(|block| match block {
            Block::Context(lines) => lines.iter_mut().chain(&mut []),
            Block::Change {
                deletions,
                additions,
            } => deletions.iter_mut().chain(additions),
        })
    }

    /// Numbers its lines one after the other again, from where it starts.
    fn number(&mut self) {
        let (mut old, mut new) = (self.old_start, self.new_start);
        for line in self.lines_mut() {
            // As in `read`: a hunk may start near `u32::MAX`.
            if line.kind != LineKind::Addition {
                line.old = old;
                old = old.saturating_add(1);
            }
            if line.kind != LineKind::Deletion {
                line.new = new;
                new = new.saturating_add(1);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    pub status: FileStatus,
    pub hunks: Vec<Hunk>,
    pub additions: u32,
    pub deletions: u32,
    pub binary: bool,
}

fn strip_prefix(path: &str) -> String {
    path.strip_prefix("a/")
        .or_else(|| path.strip_prefix("b/"))
        .unwrap_or(path)
        .to_owned()
}

/// A name as git writes it in a header: quoted with C escapes (`"caf\303\251"`) when it holds a
/// byte outside printable ASCII, and followed by a tab on `---`/`+++` lines when it holds a space.
fn git_name(raw: &str) -> String {
    let raw = raw.strip_suffix('\t').unwrap_or(raw);
    match raw
        .strip_prefix('"')
        .and_then(|quoted| quoted.strip_suffix('"'))
    {
        Some(quoted) => unquote(quoted),
        None => raw.to_owned(),
    }
}

/// Git's C quoting undone: `\\`, `\"`, `\a` to `\r`, and a byte as three octal digits.
fn unquote(quoted: &str) -> String {
    let mut bytes = Vec::with_capacity(quoted.len());
    let mut rest = quoted.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        rest = tail;
        if byte != b'\\' {
            bytes.push(byte);
            continue;
        }
        let Some((&escape, tail)) = rest.split_first() else {
            bytes.push(b'\\');
            break;
        };
        rest = tail;
        let octal = |b: &u8| matches!(b, b'0'..=b'7');
        bytes.push(match escape {
            b'a' => 0x07,
            b'b' => 0x08,
            b't' => b'\t',
            b'n' => b'\n',
            b'v' => 0x0b,
            b'f' => 0x0c,
            b'r' => b'\r',
            b'0'..=b'3' if rest.len() >= 2 && rest[..2].iter().all(octal) => {
                let value = (escape - b'0') * 64 + (rest[0] - b'0') * 8 + (rest[1] - b'0');
                rest = &rest[2..];
                value
            }
            other => other,
        });
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The name on the new side of a `diff --git` line, each side of which is quoted on its own when
/// its name needs it.
fn header_path(sides: &str) -> String {
    // Unquoted, a name may hold " b/" itself: most entries have one name twice, whatever it holds.
    let half = sides.len() / 2;
    if sides.len() % 2 == 1
        && sides.as_bytes()[half] == b' '
        && let Some(old) = sides[..half].strip_prefix("a/")
        && sides[half + 1..].strip_prefix("b/") == Some(old)
    {
        return old.to_owned();
    }
    let new_side = if sides.ends_with('"') {
        sides.rsplit_once(" \"b/").map(|(_, b)| format!("\"{b}"))
    } else {
        sides.rsplit_once(" b/").map(|(_, b)| b.to_owned())
    };
    new_side.map_or_else(|| strip_prefix(sides), |b| git_name(&b))
}

/// The git object that each file of a patch becomes, in the order of `parse`; `None` where the
/// patch does not say.
pub fn revisions(patch: &str) -> Vec<Option<String>> {
    let mut revisions: Vec<Option<String>> = Vec::new();
    let mut in_hunks = false;
    for line in patch.lines() {
        if line.starts_with("diff --git ") {
            revisions.push(None);
            in_hunks = false;
        } else if line.starts_with("@@") {
            in_hunks = true;
        } else if let Some(objects) = line.strip_prefix("index ")
            && !in_hunks
            && let Some(revision) = revisions.last_mut()
        {
            let new = objects.split_once("..").map(|(_, new)| new);
            let new = new.and_then(|new| new.split(' ').next());
            *revision = new.filter(|new| !new.is_empty()).map(str::to_owned);
        }
    }
    revisions
}

fn parse_range(text: &str) -> u32 {
    text.split(',')
        .next()
        .and_then(|n| n.trim_start_matches(['-', '+']).parse().ok())
        .unwrap_or(0)
}

pub fn parse(patch: &str) -> Vec<FileDiff> {
    parse_within(patch, &mut Effort::default()).unwrap_or_default()
}

/// `parse` with no more than an `effort`; `None` once it is given up.
pub fn parse_within(patch: &str, effort: &mut Effort) -> Option<Vec<FileDiff>> {
    let mut files = read(patch);
    for hunk in files.iter_mut().flat_map(|file| &mut file.hunks) {
        if effort.given_up() {
            return None;
        }
        arrange(hunk, effort);
    }
    Some(files)
}

/// The files of a patch, their changes as they came.
fn read(patch: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut old_line = 0u32;
    let mut new_line = 0u32;
    for raw in patch.lines() {
        if let Some(rest) = raw.strip_prefix("diff --git ") {
            files.push(FileDiff {
                path: header_path(rest),
                old_path: None,
                status: FileStatus::Modified,
                hunks: Vec::new(),
                additions: 0,
                deletions: 0,
                binary: false,
            });
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if file.hunks.is_empty() {
            if raw.starts_with("new file mode") {
                file.status = FileStatus::Added;
            } else if raw.starts_with("deleted file mode") {
                file.status = FileStatus::Deleted;
            } else if let Some(from) = raw.strip_prefix("rename from ") {
                file.old_path = Some(git_name(from));
                file.status = FileStatus::Renamed;
            } else if let Some(to) = raw.strip_prefix("rename to ") {
                file.path = git_name(to);
            } else if raw.starts_with("Binary files ") {
                file.binary = true;
            } else if let Some(path) = raw.strip_prefix("+++ ") {
                if path != "/dev/null" {
                    file.path = strip_prefix(&git_name(path));
                }
                continue;
            }
            if raw.starts_with("--- ") || raw.starts_with("+++ ") {
                continue;
            }
        }
        if let Some(header) = raw.strip_prefix("@@ ") {
            let mut parts = header.split_whitespace();
            let old = parts.next().map(parse_range).unwrap_or(0);
            let new = parts.next().map(parse_range).unwrap_or(0);
            old_line = old;
            new_line = new;
            file.hunks.push(Hunk {
                old_start: old,
                new_start: new,
                blocks: Vec::new(),
            });
            continue;
        }
        let Some(hunk) = file.hunks.last_mut() else {
            continue;
        };
        let (kind, text) = match raw.chars().next() {
            Some('+') => (LineKind::Addition, &raw[1..]),
            Some('-') => (LineKind::Deletion, &raw[1..]),
            Some(' ') => (LineKind::Context, &raw[1..]),
            Some('\\') => continue, // "\ No newline at end of file"
            None => (LineKind::Context, ""),
            _ => continue,
        };
        let line = Line {
            kind,
            text: text.to_owned(),
            old: if kind == LineKind::Addition {
                0
            } else {
                old_line
            },
            new: if kind == LineKind::Deletion {
                0
            } else {
                new_line
            },
            emphasis: Vec::new(),
        };
        // A hunk's header comes from the server: one starting near `u32::MAX` saturates rather
        // than overflow, which panics in a debug build.
        match kind {
            LineKind::Addition => {
                new_line = new_line.saturating_add(1);
                file.additions += 1;
            }
            LineKind::Deletion => {
                old_line = old_line.saturating_add(1);
                file.deletions += 1;
            }
            LineKind::Context => {
                old_line = old_line.saturating_add(1);
                new_line = new_line.saturating_add(1);
            }
        }
        push_line(&mut hunk.blocks, line);
    }
    files
}

/// Pairs the lines of the changes as they read best, and marks what differs in each pair.
fn arrange(hunk: &mut Hunk, effort: &mut Effort) {
    realign_by_similarity(&mut hunk.blocks);
    slide_blank_blocks_up(hunk);
    for block in &mut hunk.blocks {
        if let Block::Change {
            deletions,
            additions,
        } = block
        {
            emphasize(deletions, additions, &mut effort.words);
        }
    }
}

/// Cuts the lines of a file that are longer than `most` characters, and says of how many: a line is
/// laid out whole to be drawn, however long it is.
pub fn shorten(file: &mut FileDiff, most: usize) {
    for line in file.hunks.iter_mut().flat_map(Hunk::lines_mut) {
        let Some((cut, _)) = line.text.char_indices().nth(most) else {
            continue;
        };
        let more = line.text[cut..].chars().count();
        line.text.truncate(cut);
        // As the server says it of the lines that it cuts itself (`cutLineNote`).
        line.text += &format!(" …[{} more characters]", grouped(more));
        line.text.shrink_to_fit();
        line.emphasis.clear();
    }
}

/// A number as it is read, "1,234" (`toLocaleString`).
pub fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let mut told = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            told.push(',');
        }
        told.push(digit);
    }
    told
}

/// `TurnDiffSection`: the files a turn changed in one folder.
#[derive(Debug, PartialEq)]
pub struct TurnSection<'a> {
    /// The repository's entry in the answer; `None` for the thread's own folder.
    pub repository: Option<&'a Value>,
    /// Its files' places in the turn's list.
    pub files: Range<usize>,
}

/// An `orchestration.getTurnDiff` answer: the files changed in the thread's folder, then those of
/// each repository the turn changed, all named from the thread's folder
/// (`getRenderablePatchSections`), so that two repositories may hold the same path. A folder
/// without a patch has no section.
pub fn parse_turn(answer: &Value) -> (Vec<FileDiff>, Vec<TurnSection<'_>>) {
    let patch = |folder: &Value| parse(folder["diff"].as_str().unwrap_or_default());
    let changed = |folder: &Value| {
        let patch = folder["diff"].as_str().unwrap_or_default();
        !patch.trim().is_empty()
    };
    let mut files = patch(answer);
    let mut sections = Vec::new();
    if changed(answer) {
        sections.push(TurnSection {
            repository: None,
            files: 0..files.len(),
        });
    }
    for repository in answer["repositories"].as_array().into_iter().flatten() {
        let folder = repository["relativePath"]
            .as_str()
            .or(repository["name"].as_str())
            .unwrap_or_default();
        let first = files.len();
        files.extend(patch(repository).into_iter().map(|file| FileDiff {
            path: repository_file_path(folder, &file.path),
            old_path: file.old_path.map(|old| repository_file_path(folder, &old)),
            ..file
        }));
        if changed(repository) {
            sections.push(TurnSection {
                repository: Some(repository),
                files: first..files.len(),
            });
        }
    }
    (files, sections)
}

/// Appends a parsed line: context extends a context run, a deletion opens a
/// change unless one is still collecting deletions, an addition joins the
/// current change.
fn push_line(blocks: &mut Vec<Block>, line: Line) {
    match (line.kind, blocks.last_mut()) {
        (LineKind::Context, Some(Block::Context(lines))) => lines.push(line),
        (LineKind::Context, _) => blocks.push(Block::Context(vec![line])),
        (
            LineKind::Deletion,
            Some(Block::Change {
                deletions,
                additions,
            }),
        ) if additions.is_empty() => deletions.push(line),
        (LineKind::Deletion, _) => blocks.push(Block::Change {
            deletions: vec![line],
            additions: Vec::new(),
        }),
        (LineKind::Addition, Some(Block::Change { additions, .. })) => additions.push(line),
        (LineKind::Addition, _) => blocks.push(Block::Change {
            deletions: Vec::new(),
            additions: vec![line],
        }),
    }
}

const MAX_ALIGNMENT_COMPARISONS: usize = 4096;
const MIN_IMPROVEMENT_PER_PAIR: f64 = 0.5;

/// `lineSimilarity` on whitespace-stripped text: shared prefix and suffix
/// over the longer length.
fn line_similarity(a: &[char], b: &[char]) -> f64 {
    if a == b {
        return 1.0;
    }
    let max = a.len().max(b.len());
    let min = a.len().min(b.len());
    if min == 0 {
        return 0.0;
    }
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(min - prefix)
        .take_while(|(x, y)| x == y)
        .count();
    (prefix + suffix) as f64 / max as f64
}

/// `realignChangeContentBySimilarity`: a change with more lines on one side
/// pairs its lines at the offset whose content matches best, splitting the
/// surplus into pure insertions or deletions around the pairs.
fn realign_by_similarity(blocks: &mut Vec<Block>) {
    let mut aligned = Vec::with_capacity(blocks.len());
    for block in std::mem::take(blocks) {
        match block {
            Block::Change {
                deletions,
                additions,
            } => match best_offset(&deletions, &additions) {
                0 => aligned.push(Block::Change {
                    deletions,
                    additions,
                }),
                offset => split_surplus(deletions, additions, offset, &mut aligned),
            },
            context => aligned.push(context),
        }
    }
    *blocks = aligned;
}

/// How many lines of the longer side stand before those that read most like the other side's; none
/// when that is not much better than pairing them from the first.
fn best_offset(deletions: &[Line], additions: &[Line]) -> usize {
    let pairs = deletions.len().min(additions.len());
    let surplus = deletions.len().abs_diff(additions.len());
    if pairs == 0 || surplus == 0 || pairs * (surplus + 1) > MAX_ALIGNMENT_COMPARISONS {
        return 0;
    }
    let strip =
        |line: &Line| -> Vec<char> { line.text.chars().filter(|c| !c.is_whitespace()).collect() };
    let old: Vec<Vec<char>> = deletions.iter().map(strip).collect();
    let new: Vec<Vec<char>> = additions.iter().map(strip).collect();
    let additions_longer = additions.len() > deletions.len();
    let mut best_offset = 0;
    let mut best_score = -1.0;
    for offset in 0..=surplus {
        let score: f64 = (0..pairs)
            .map(|pair| {
                let (d, a) = if additions_longer {
                    (pair, pair + offset)
                } else {
                    (pair + offset, pair)
                };
                line_similarity(&old[d], &new[a])
            })
            .sum();
        if offset == 0 {
            best_score = score + pairs as f64 * MIN_IMPROVEMENT_PER_PAIR;
        } else if score > best_score {
            best_score = score;
            best_offset = offset;
        }
    }
    best_offset
}

/// Appends a change to `blocks` with the lines of its longer side paired from `offset` on, and those
/// before and after them as changes of their own.
fn split_surplus(
    mut deletions: Vec<Line>,
    mut additions: Vec<Line>,
    offset: usize,
    blocks: &mut Vec<Block>,
) {
    let pairs = deletions.len().min(additions.len());
    let mut push = |deletions: Vec<Line>, additions: Vec<Line>| {
        if !deletions.is_empty() || !additions.is_empty() {
            blocks.push(Block::Change {
                deletions,
                additions,
            });
        }
    };
    if additions.len() > deletions.len() {
        let rest = additions.split_off(offset + pairs);
        let paired = additions.split_off(offset);
        push(Vec::new(), additions);
        push(deletions, paired);
        push(Vec::new(), rest);
    } else {
        let rest = deletions.split_off(offset + pairs);
        let paired = deletions.split_off(offset);
        push(deletions, Vec::new());
        push(paired, additions);
        push(rest, Vec::new());
    }
}

/// What each line of an insertion or a deletion of identical blank lines reads.
fn blank_lines(block: &Block) -> Option<&str> {
    let lines = match block {
        Block::Change {
            deletions,
            additions,
        } if deletions.is_empty() => additions,
        Block::Change {
            deletions,
            additions,
        } if additions.is_empty() => deletions,
        _ => return None,
    };
    let text = lines.first()?.text.as_str();
    let alike = text.trim().is_empty() && lines.iter().all(|line| line.text == text);
    alike.then_some(text)
}

/// `slideBlankBoundaryBlocksUp`: a pure insertion or deletion of identical
/// blank lines moves to the top of the blank run above it, so the change
/// anchors to the content before it.
fn slide_blank_blocks_up(hunk: &mut Hunk) {
    fn slides(above: &[Line], block: &Block) -> bool {
        let last = above.last().map(|line| line.text.as_str());
        last.is_some() && blank_lines(block) == last
    }
    let any =
        |pair: &[Block]| matches!(pair, [Block::Context(above), block] if slides(above, block));
    if !hunk.blocks.windows(2).any(any) {
        return;
    }
    let mut slid = Vec::with_capacity(hunk.blocks.len() + 1);
    // The unchanged lines since the last change, and how many of the last ones read the same. They
    // wait for the change after them, which may go above some of them.
    let mut above: Vec<Line> = Vec::new();
    let mut alike = 0;
    for block in std::mem::take(&mut hunk.blocks) {
        if let Block::Context(lines) = block {
            for line in lines {
                let same = above.last().is_some_and(|last| last.text == line.text);
                alike = if same { alike + 1 } else { 1 };
                above.push(line);
            }
            continue;
        }
        let below = match slides(&above, &block) {
            true if alike == above.len() => std::mem::take(&mut above),
            true => above.split_off(above.len() - alike),
            false => Vec::new(),
        };
        if !above.is_empty() {
            slid.push(Block::Context(above));
        }
        slid.push(block);
        above = below;
    }
    if !above.is_empty() {
        slid.push(Block::Context(above));
    }
    hunk.blocks = slid;
    hunk.number();
}

/// Pairs a change's deletions with its additions line by line and marks the
/// tokens that differ.
fn emphasize(deletions: &mut [Line], additions: &mut [Line], work: &mut usize) {
    for (old, new) in deletions.iter_mut().zip(additions.iter_mut()) {
        let (old_ranges, new_ranges) = token_diff(&old.text, &new.text, work);
        old.emphasis = old_ranges;
        new.emphasis = new_ranges;
    }
}

/// jsdiff `diffWordsWithSpace` tokens: words, whitespace runs, and every
/// other character on its own.
fn tokens(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        let class = |c: char| {
            if c.is_alphanumeric() || c == '_' {
                1
            } else if c.is_whitespace() {
                2
            } else {
                0
            }
        };
        let kind = class(c);
        let mut end = start + c.len_utf8();
        if kind != 0 {
            while let Some(&(i, next)) = chars.peek() {
                if class(next) != kind {
                    break;
                }
                end = i + next.len_utf8();
                chars.next();
            }
        }
        out.push((start, end));
    }
    out
}

type Ranges = Vec<(usize, usize)>;

/// Lines longer than this get no word emphasis (`maxLineDiffLength`).
const MAX_LINE_DIFF_LENGTH: usize = 1000;

/// `computeLineDiffDecorations` with `lineDiffType: "word-alt"`: a token LCS,
/// then each side's spans, where a one-character unchanged gap between two
/// changes joins them (`pushOrJoinSpan`). Returns the changed byte ranges.
/// `work`: how many pairs of tokens may still be compared.
fn token_diff(old: &str, new: &str, work: &mut usize) -> (Ranges, Ranges) {
    if old.len() > MAX_LINE_DIFF_LENGTH || new.len() > MAX_LINE_DIFF_LENGTH {
        return (Vec::new(), Vec::new());
    }
    let a = tokens(old);
    let b = tokens(new);
    let pairs = a.len() * b.len();
    if pairs > 250_000 || pairs > *work {
        return (Vec::new(), Vec::new());
    }
    *work -= pairs;
    fn word(text: &str, (start, end): (usize, usize)) -> &str {
        &text[start..end]
    }
    let mut table = vec![vec![0u16; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            table[i][j] = if word(old, a[i]) == word(new, b[j]) {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    // Walk the LCS into (changed?, range) items per side, merging runs.
    let mut old_items: Vec<(bool, (usize, usize))> = Vec::new();
    let mut new_items: Vec<(bool, (usize, usize))> = Vec::new();
    let push =
        |items: &mut Vec<(bool, (usize, usize))>, changed: bool, range: (usize, usize)| match items
            .last_mut()
        {
            Some((last_changed, last)) if *last_changed == changed && last.1 == range.0 => {
                last.1 = range.1
            }
            _ => items.push((changed, range)),
        };
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && word(old, a[i]) == word(new, b[j]) {
            push(&mut old_items, false, a[i]);
            push(&mut new_items, false, b[j]);
            i += 1;
            j += 1;
        } else if j < b.len() && (i >= a.len() || table[i][j + 1] >= table[i + 1][j]) {
            push(&mut new_items, true, b[j]);
            j += 1;
        } else {
            push(&mut old_items, true, a[i]);
            i += 1;
        }
    }
    let spans = |items: Vec<(bool, (usize, usize))>, text: &str| -> Ranges {
        let mut joined: Vec<(bool, (usize, usize))> = Vec::new();
        let count = items.len();
        for (index, (changed, range)) in items.into_iter().enumerate() {
            let last_item = index + 1 == count;
            match joined.last_mut() {
                Some((last_changed, last)) if !last_item => {
                    let one_char = text[range.0..range.1].chars().count() == 1;
                    if changed == *last_changed || (!changed && one_char && *last_changed) {
                        last.1 = range.1;
                        continue;
                    }
                    joined.push((changed, range));
                }
                _ => joined.push((changed, range)),
            }
        }
        joined
            .into_iter()
            .filter(|(changed, _)| *changed)
            .map(|(_, range)| range)
            .collect()
    };
    (spans(old_items, old), spans(new_items, new))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `git diff`'s own output: a name holding a space ends its `---`/`+++` lines with a tab, and
    /// a name outside ASCII is quoted with octal escapes (`core.quotePath`), in every header.
    #[test]
    fn paths_with_a_space_or_outside_ascii_keep_their_names() {
        let patch = "diff --git a/my file.txt b/my file.txt\n\
            --- a/my file.txt\t\n\
            +++ b/my file.txt\t\n\
            @@ -1 +1 @@\n-one\n+two\n\
            diff --git \"a/\\303\\251t\\303\\251.txt\" \"b/\\303\\251t\\303\\251.txt\"\n\
            --- \"a/\\303\\251t\\303\\251.txt\"\n\
            +++ \"b/\\303\\251t\\303\\251.txt\"\n\
            @@ -1 +1 @@\n-deux\n+trois\n\
            diff --git \"a/logo \\303\\251.png\" \"b/logo \\303\\251.png\"\n\
            Binary files \"a/logo \\303\\251.png\" and \"b/logo \\303\\251.png\" differ\n\
            diff --git \"a/old\\tname\" \"b/caf\\303\\251\"\n\
            similarity index 100%\n\
            rename from \"old\\tname\"\n\
            rename to \"caf\\303\\251\"\n";
        let files = parse(patch);
        let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["my file.txt", "été.txt", "logo é.png", "café"]);
        assert_eq!(files[3].old_path.as_deref(), Some("old\tname"));
    }

    const PATCH: &str = "diff --git a/src/theme.rs b/src/theme.rs
index 1111111..2222222 100644
--- a/src/theme.rs
+++ b/src/theme.rs
@@ -6,6 +6,4 @@
 const OLD: u8 = 6;
-const OLD: u8 = 8;
-const OLD: u8 = 9;
+const NEW: u8 = 1;
 const OLD: u8 = 7;
\\ No newline at end of file
diff --git a/new.txt b/new.txt
new file mode 100644
--- /dev/null
+++ b/new.txt
@@ -0,0 +1 @@
+hello
";

    #[test]
    fn parses_files_hunks_and_numbers() {
        let files = parse(PATCH);
        assert_eq!(files.len(), 2);
        let theme = &files[0];
        assert_eq!(theme.path, "src/theme.rs");
        assert_eq!((theme.additions, theme.deletions), (1, 2));
        let numbers: Vec<u32> = theme.hunks[0].lines().map(Line::number).collect();
        assert_eq!(numbers, [6, 7, 8, 7, 8]);
        assert_eq!(files[1].status, FileStatus::Added);
        assert_eq!(files[1].path, "new.txt");
    }

    /// The entry of a binary file, which has no `---` line to say its name.
    #[test]
    fn a_name_that_looks_like_two_is_told_whole() {
        let patch = "diff --git a/x b/y.png b/x b/y.png\nBinary files differ\n\
            diff --git a/docs/a b/docs/a\nold mode 100644\nnew mode 100755\n\
            diff --git a/été b/été\nBinary files differ\n";
        let files = parse(patch);
        let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["x b/y.png", "docs/a", "été"]);
    }

    /// `git help diff`: "The a/ and b/ filenames are the same unless rename/copy is
    /// involved", and a rename says its names below.
    #[test]
    fn both_sides_of_a_header_have_one_name() {
        let of = |sides: &str, more: &str| {
            let files = parse(&format!("diff --git {sides}\n{more}"));
            (files[0].path.clone(), files[0].old_path.clone())
        };
        assert_eq!(of("a/x b/y b/x b/y", ""), ("x b/y".into(), None));
        assert_eq!(of("a/b b/b b/b b/b", ""), ("b b/b".into(), None));
        // A file "x" that became "y b/x b/y" has the same header.
        let renamed = "similarity index 100%\nrename from x\nrename to y b/x b/y\n";
        let expected = ("y b/x b/y".into(), Some("x".into()));
        assert_eq!(of("a/x b/y b/x b/y", renamed), expected);
        // Two names that differ, and nothing below: the last one.
        assert_eq!(of("a/old b/new", ""), ("new".into(), None));
        for odd in ["", " ", "a/", "a/ b/", "é é", "a/é b/è"] {
            of(odd, "");
        }
    }

    #[test]
    fn a_patch_says_which_objects_its_files_become() {
        let patch = format!(
            "{PATCH}diff --git a/gone b/gone\nindex 1..0 100644\n@@ -1 +0,0 @@\n-x\nindex 3..4\n"
        );
        let expected = [Some("2222222"), None, Some("0")];
        assert_eq!(
            revisions(&patch),
            expected.map(|object| object.map(str::to_owned))
        );
        assert!(revisions("index 1..2\nindex\n").is_empty());
    }

    #[test]
    fn a_line_longer_than_a_page_is_cut_and_says_so() {
        let long = "é".repeat(5_000);
        let patch = format!("diff --git a/a b/a\n@@ -1,2 +1,2 @@\n short\n-{long}\n+x\n");
        let file = &mut parse(&patch)[0];
        shorten(file, 2_000);
        let lines: Vec<&Line> = file.hunks[0].lines().collect();
        assert_eq!((&*lines[0].text, &*lines[2].text), ("short", "x"));
        let expected = format!("{} …[3,000 more characters]", "é".repeat(2_000));
        assert_eq!(lines[1].text, expected);
        assert_eq!(grouped(1_234_567), "1,234,567");
    }

    /// A patch of long lines, each of which has another in its place, ends in a bounded time.
    #[test]
    fn the_words_that_changed_are_looked_for_within_a_limit() {
        let mut work = 10;
        assert_ne!(token_diff("a b", "a c", &mut work), Default::default());
        assert_eq!(work, 1);
        assert_eq!(token_diff("a b", "a c", &mut work), Default::default());
    }

    /// The budget is one for all the files of a patch, and for what is made of each without its
    /// whitespace.
    #[test]
    fn a_patch_has_one_budget() {
        let of = |path: &str| {
            let head = format!("diff --git a/{path} b/{path}\n@@ -1,2 +1,2 @@\n");
            head + "-a b\n-c d\n-e\n+a c\n+g\n+c  d\n"
        };
        let patch = of("one") + &of("two");
        let has_marks = |file: &FileDiff| {
            let mut lines = file.hunks.iter().flat_map(Hunk::lines);
            lines.any(|line| !line.emphasis.is_empty())
        };
        let unchanged = |file: &FileDiff| {
            let mut lines = file.hunks.iter().flat_map(Hunk::lines);
            lines.any(|line| line.kind == LineKind::Context)
        };
        let mut effort = Effort::default();
        let files = parse_within(&patch, &mut effort).expect("nobody gave it up");
        assert!(files.iter().all(has_marks));
        let words = Effort::default().words - effort.words;
        assert!(words > 0 && words.is_multiple_of(2));
        let whole = without_whitespace_within(&files[0], &mut effort).expect("a line of it");
        assert!(unchanged(&whole) && has_marks(&whole));
        let lines = Effort::default().lines - effort.lines;
        assert_eq!(lines, 9);

        // Enough for the first of them.
        let mut effort = Effort::until(&|| false);
        (effort.words, effort.lines) = (words / 2, lines);
        let files = parse_within(&patch, &mut effort).expect("nobody gave it up");
        let marked: Vec<bool> = files.iter().map(has_marks).collect();
        assert_eq!(marked, [true, false]);
        // Of the copies of both, one is made, and nothing is left to mark its words with.
        let mut copies = files
            .iter()
            .map(|file| without_whitespace_within(file, &mut effort));
        let copy = copies.next().flatten().expect("the lines of one file");
        assert!(unchanged(&copy) && !has_marks(&copy));
        assert_eq!(copies.next(), Some(None));
    }

    /// Nobody waits for it any more.
    #[test]
    fn a_patch_is_given_up_between_two_hunks() {
        let asked = std::cell::Cell::new(0);
        let given_up = || {
            asked.set(asked.get() + 1);
            asked.get() > 2
        };
        let patch = hunk("-a\n+ a\n") + &"@@ -9 +9 @@\n-a\n+ a\n".repeat(9);
        assert_eq!(parse_within(&patch, &mut Effort::until(&given_up)), None);
        assert_eq!(asked.get(), 3);
        let file = &parse(&patch)[0];
        assert!(without_whitespace(file).is_some());
        asked.set(0);
        assert_eq!(
            without_whitespace_within(file, &mut Effort::until(&given_up)),
            None
        );
        assert_eq!(asked.get(), 3);
    }

    #[test]
    fn changed_tokens_are_emphasized() {
        let files = parse(PATCH);
        let lines: Vec<&Line> = files[0].hunks[0].lines().collect();
        let text = &lines[1].text;
        let emphasized: Vec<&str> = lines[1]
            .emphasis
            .iter()
            .map(|(s, e)| &text[*s..*e])
            .collect();
        assert_eq!(emphasized, ["OLD", "8"]);
    }

    #[test]
    fn one_character_gaps_join_changed_words() {
        let (old, new) = token_diff("// app", "// edited first line", &mut 100);
        assert_eq!(old, [(3, 6)]);
        assert_eq!(new, [(3, 20)]);
    }

    fn change_shape(hunk: &Hunk) -> Vec<(usize, usize)> {
        hunk.blocks
            .iter()
            .map(|block| match block {
                Block::Context(lines) => (lines.len(), lines.len()),
                Block::Change {
                    deletions,
                    additions,
                } => (deletions.len(), additions.len()),
            })
            .collect()
    }

    #[test]
    fn surplus_additions_pair_by_similarity() {
        let mut patch = String::from(
            "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,4 +1,8 @@\n ctx\n",
        );
        for n in 3..=4 {
            patch.push_str(&format!("-let old_line = {n}\n"));
        }
        for n in 1..=4 {
            patch.push_str(&format!("+let new_line = {n}\n"));
        }
        let files = parse(&patch);
        let hunk = &files[0].hunks[0];
        // The two leading additions become a pure insertion; old 3 and 4
        // pair with new 3 and 4.
        assert_eq!(change_shape(hunk), [(1, 1), (0, 2), (2, 2)]);
        let Block::Change { additions, .. } = &hunk.blocks[2] else {
            panic!("expected the paired change");
        };
        assert_eq!(additions[0].text, "let new_line = 3");
        assert_eq!(additions[0].new, 4);
    }

    #[test]
    fn blank_insertions_slide_to_the_top_of_their_run() {
        let patch =
            "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1,3 +1,4 @@\n x\n \n \n+\n";
        let files = parse(patch);
        let hunk = &files[0].hunks[0];
        assert_eq!(change_shape(hunk), [(1, 1), (0, 1), (2, 2)]);
        let Block::Change { additions, .. } = &hunk.blocks[1] else {
            panic!("expected the insertion");
        };
        assert_eq!(additions[0].new, 2);
        let Block::Context(after) = &hunk.blocks[2] else {
            panic!("expected trailing context");
        };
        assert_eq!((after[0].old, after[0].new), (2, 3));
    }

    /// How much longer `patch` takes to read than as many lines that are not changed.
    fn slower(patch: &str) -> f64 {
        let time = |patch: &str| {
            let start = std::time::Instant::now();
            assert_eq!(parse(patch).len(), 1);
            start.elapsed().as_secs_f64()
        };
        let plain = hunk(&" a\n".repeat(patch.lines().count()));
        let plain = (0..5).map(|_| time(&plain)).fold(f64::MAX, f64::min);
        (0..2).map(|_| time(patch)).fold(f64::MAX, f64::min) / plain
    }

    fn hunk(lines: &str) -> String {
        format!("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n{lines}")
    }

    /// Whoever writes a patch does not choose how long it is read: this one and the next took a
    /// time that grew with the square of their length.
    #[test]
    fn blank_lines_among_others_are_read_at_once() {
        let blank = slower(&hunk(&"+\n \n".repeat(10_000)));
        assert!(blank < 40.0, "{blank:.1} times");
    }

    #[test]
    fn uneven_changes_are_read_at_once() {
        let uneven = slower(&hunk(&"-x\n+y\n+x\n c\n".repeat(60_000)));
        assert!(uneven < 40.0, "{uneven:.1} times");
    }
}
