//! The rows that a file's diff is read in. Any of them is found without going through those before
//! it, so that a file of 50,000 lines is drawn a screen at a time.

use super::{Block, FileDiff, Hunk, Line, LineKind};

/// Unchanged lines a patch leaves out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gap {
    /// The hunk they precede; the count of the hunks for those after the last.
    pub hunk: usize,
    /// First and last new-side line numbers.
    pub first: u32,
    pub last: u32,
    /// Old-side minus new-side numbering across them.
    offset: i64,
}

impl Gap {
    pub fn old_number(&self, number: u32) -> u32 {
        (i64::from(number) + self.offset).max(1) as u32
    }
}

/// The gap before each hunk of a file, then the one after the last, which only the file's `total`
/// of lines tells.
pub fn gaps(file: &FileDiff, total: Option<u32>) -> Vec<Option<Gap>> {
    // The number of the next line on each side.
    let (mut old, mut new) = (1_u32, 1_u32);
    let mut gaps = Vec::with_capacity(file.hunks.len() + 1);
    for (index, hunk) in file.hunks.iter().enumerate() {
        gaps.push((hunk.new_start > new).then(|| Gap {
            hunk: index,
            first: new,
            last: hunk.new_start - 1,
            offset: i64::from(hunk.old_start) - i64::from(hunk.new_start),
        }));
        if let Some(last) = last_line(hunk, LineKind::Deletion) {
            new = last.new.saturating_add(1);
        }
        if let Some(last) = last_line(hunk, LineKind::Addition) {
            old = last.old.saturating_add(1);
        }
    }
    gaps.push(total.filter(|total| *total >= new).map(|total| Gap {
        hunk: file.hunks.len(),
        first: new,
        last: total,
        offset: i64::from(old) - i64::from(new),
    }));
    gaps
}

/// The last line of a hunk that is not `without`.
fn last_line(hunk: &Hunk, without: LineKind) -> Option<&Line> {
    hunk.blocks.iter().rev().find_map(|block| match block {
        Block::Context(lines) => lines.last(),
        Block::Change { deletions, .. } if without == LineKind::Addition => deletions.last(),
        Block::Change { additions, .. } => additions.last(),
    })
}

/// The side of a diff that a line is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Side {
    Old,
    New,
}

/// What a row shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row<'a> {
    /// How many unchanged lines are left out there.
    Gap(u32),
    /// The old side beside the new one; without a split, the one line is the first.
    Lines([Option<&'a Line>; 2]),
}

#[derive(Clone, Copy, Debug)]
enum What {
    Gap(u32),
    Block { hunk: usize, block: usize },
}

#[derive(Clone, Copy, Debug)]
struct Part {
    /// Its first row, and how many of the rows before it are gaps.
    first: usize,
    gaps: usize,
    what: What,
}

/// Where the rows of a file are, for the file that they were worked out for.
#[derive(Clone, Debug)]
pub struct Rows {
    parts: Vec<Part>,
    split: bool,
    /// How many there are, and how many of them are gaps.
    pub count: usize,
    pub gaps: usize,
    /// The largest line number.
    pub widest: u32,
}

impl Rows {
    /// The rows of `file` with its sides beside each other (`split`), or one below the other.
    pub fn of(file: &FileDiff, split: bool) -> Self {
        let mut rows = Self {
            parts: Vec::new(),
            split,
            count: 0,
            gaps: 0,
            widest: 1,
        };
        for (gap, (index, hunk)) in gaps(file, None).iter().zip(file.hunks.iter().enumerate()) {
            if let Some(gap) = gap {
                rows.push(What::Gap(gap.last - gap.first + 1), 1);
                rows.gaps += 1;
            }
            for (place, block) in hunk.blocks.iter().enumerate() {
                let count = match block {
                    Block::Context(lines) => lines.len(),
                    Block::Change {
                        deletions,
                        additions,
                    } if split => deletions.len().max(additions.len()),
                    Block::Change {
                        deletions,
                        additions,
                    } => deletions.len() + additions.len(),
                };
                let block = What::Block {
                    hunk: index,
                    block: place,
                };
                rows.push(block, count);
            }
            for without in [LineKind::Deletion, LineKind::Addition] {
                if let Some(line) = last_line(hunk, without) {
                    rows.widest = rows.widest.max(line.old).max(line.new);
                }
            }
        }
        rows
    }

    fn push(&mut self, what: What, count: usize) {
        self.parts.push(Part {
            first: self.count,
            gaps: self.gaps,
            what,
        });
        self.count += count;
    }

    fn part(&self, at: usize) -> Option<&Part> {
        let after = self.parts.partition_point(|part| part.first <= at);
        self.parts[..after].last().filter(|_| at < self.count)
    }

    /// How many of the rows before `at` are gaps.
    pub fn gaps_before(&self, at: usize) -> usize {
        self.part(at).map_or(self.gaps, |part| part.gaps)
    }

    /// Which of the hunks the row at `at` is of; none for a gap.
    pub fn hunk(&self, at: usize) -> Option<usize> {
        match self.part(at)?.what {
            What::Gap(_) => None,
            What::Block { hunk, .. } => Some(hunk),
        }
    }

    /// The row at `at` of `file`, which is the one these are of.
    pub fn row<'a>(&self, file: &'a FileDiff, at: usize) -> Option<Row<'a>> {
        let part = self.part(at)?;
        let (hunk, block) = match part.what {
            What::Gap(hidden) => return Some(Row::Gap(hidden)),
            What::Block { hunk, block } => (hunk, block),
        };
        let at = at - part.first;
        Some(Row::Lines(
            match file.hunks.get(hunk)?.blocks.get(block)? {
                Block::Context(lines) if self.split => [lines.get(at); 2],
                Block::Context(lines) => [lines.get(at), None],
                Block::Change {
                    deletions,
                    additions,
                } if self.split => [deletions.get(at), additions.get(at)],
                Block::Change {
                    deletions,
                    additions,
                } => {
                    let added = || additions.get(at - deletions.len());
                    [deletions.get(at).or_else(added), None]
                }
            },
        ))
    }

    /// The row of the line with that `number` on that `side`, when the diff shows it.
    pub fn place(&self, file: &FileDiff, side: Side, number: u32) -> Option<usize> {
        let within = |lines: &[Line]| {
            let own = |line: &Line| match side {
                Side::Old => line.old,
                Side::New => line.new,
            };
            let from = number.checked_sub(own(lines.first()?))? as usize;
            (own(lines.get(from)?) == number).then_some(from)
        };
        self.parts.iter().find_map(|part| {
            let What::Block { hunk, block } = part.what else {
                return None;
            };
            let from = match file.hunks.get(hunk)?.blocks.get(block)? {
                Block::Context(lines) => within(lines)?,
                Block::Change { deletions, .. } if side == Side::Old => within(deletions)?,
                Block::Change {
                    deletions,
                    additions,
                } => within(additions)? + if self.split { 0 } else { deletions.len() },
            };
            Some(part.first + from)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;

    const PATCH: &str = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n\
        @@ -11,4 +11,5 @@\n one\n-two\n+deux\n+2\n three\n four\n\
        @@ -40,2 +41 @@\n-gone\n kept\n";

    /// The rows one after the other, as anybody would write them who has all day.
    fn told(rows: &Rows, file: &FileDiff) -> Vec<String> {
        let line = |line: Option<&Line>| {
            line.map_or("·".to_owned(), |line| {
                format!("{}{}:{}", line.text, line.old, line.new)
            })
        };
        let row = |at| match rows.row(file, at) {
            Some(Row::Gap(hidden)) => format!("{hidden} hidden"),
            Some(Row::Lines([one, None])) if !rows.split => line(one),
            Some(Row::Lines([old, new])) => format!("{} | {}", line(old), line(new)),
            None => panic!("no row {at}"),
        };
        (0..rows.count).map(row).collect()
    }

    #[test]
    fn any_row_is_found_on_its_own() {
        let file = &parse(PATCH)[0];
        let rows = Rows::of(file, false);
        let expected = [
            "10 hidden",
            "one11:11",
            "two12:0",
            "deux0:12",
            "20:13",
            "three13:14",
            "four14:15",
            "25 hidden",
            "gone40:0",
            "kept41:41",
        ];
        assert_eq!(told(&rows, file), expected);
        assert_eq!((rows.count, rows.gaps, rows.widest), (10, 2, 41));
        assert_eq!(rows.row(file, 10), None);
        let before: Vec<usize> = (0..=10).map(|at| rows.gaps_before(at)).collect();
        assert_eq!(before, [0, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2]);
        let hunks: Vec<Option<usize>> = [0, 1, 6, 7, 8, 10].map(|at| rows.hunk(at)).into();
        assert_eq!(hunks, [None, Some(0), Some(0), None, Some(1), None]);

        let rows = Rows::of(file, true);
        let expected = [
            "10 hidden",
            "one11:11 | one11:11",
            "two12:0 | deux0:12",
            "· | 20:13",
            "three13:14 | three13:14",
            "four14:15 | four14:15",
            "25 hidden",
            "gone40:0 | ·",
            "kept41:41 | kept41:41",
        ];
        assert_eq!(told(&rows, file), expected);
    }

    #[test]
    fn a_line_is_found_by_its_number_on_its_side() {
        let file = &parse(PATCH)[0];
        for split in [false, true] {
            let rows = Rows::of(file, split);
            for (side, number, text) in [
                (Side::New, 11, "one"),
                (Side::Old, 12, "two"),
                (Side::New, 13, "2"),
                (Side::Old, 14, "four"),
                (Side::New, 41, "kept"),
                (Side::Old, 40, "gone"),
            ] {
                let at = rows.place(file, side, number).expect(text);
                let Some(Row::Lines(lines)) = rows.row(file, at) else {
                    panic!("a line");
                };
                assert!(lines.iter().flatten().any(|line| line.text == text));
            }
            // In a gap, past the end, on the other side, and the number of no line.
            assert_eq!(rows.place(file, Side::New, 20), None);
            assert_eq!(rows.place(file, Side::New, 42), None);
            assert_eq!(rows.place(file, Side::Old, u32::MAX), None);
            assert_eq!(rows.place(file, Side::New, 0), None);
        }
    }

    /// Without a hunk there is nothing to find, and hunks that no patch has do not break it.
    #[test]
    fn a_patch_that_makes_no_sense_is_read_as_far_as_it_goes() {
        let empty = &parse("diff --git a/a b/a\nnew file mode 100644\n")[0];
        let rows = Rows::of(empty, false);
        assert_eq!((rows.count, rows.row(empty, 0)), (0, None));
        let odd = "diff --git a/a b/a\n@@ -4294967295,9 +4294967295,9 @@\n a\n \n \n+\n\
            @@ -1 +1 @@\n-b\n+c\n@@ x\n";
        let odd = &parse(odd)[0];
        for split in [false, true] {
            let rows = Rows::of(odd, split);
            assert_eq!(told(&rows, odd).len(), rows.count);
            assert!(rows.place(odd, Side::Old, 1).is_some());
        }
    }
}
