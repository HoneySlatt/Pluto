//! A diff without the changes that are of whitespace only (`hideWhitespaceChanges`), for what a
//! forge sends, which cannot be asked to leave them out.

use super::{Block, Effort, FileDiff, Hunk, Line, LineKind, arrange, push_line};

/// How many pairs of lines are compared for one change. Past it the lines of a change stay as they
/// are, but for those that match at its start and at its end.
const PAIRS: usize = 4_000_000;

fn bare(line: &Line) -> String {
    let blank = |c: char| matches!(c, ' ' | '\t' | '\r' | '\n');
    line.text.replace(blank, "")
}

#[cfg(test)]
pub fn without_whitespace(file: &FileDiff) -> Option<FileDiff> {
    without_whitespace_within(file, &mut Effort::default())
}

/// `file` with the lines that differ by their whitespace alone as unchanged ones, and without the
/// hunks that had nothing else, with no more than the `effort` that is left for its patch; `None`
/// when it has no such line, or once it is given up. Its counts stay those of the source.
pub fn without_whitespace_within(file: &FileDiff, effort: &mut Effort) -> Option<FileDiff> {
    let mut found = false;
    let mut hunks = Vec::with_capacity(file.hunks.len());
    for hunk in &file.hunks {
        if effort.given_up() {
            return None;
        }
        match quiet(hunk, &mut effort.lines) {
            None => hunks.push(hunk.clone()),
            Some(mut quiet) => {
                found = true;
                let changes = |block: &Block| matches!(block, Block::Change { .. });
                if quiet.blocks.iter().any(changes) {
                    arrange(&mut quiet, effort);
                    hunks.push(quiet);
                }
            }
        }
    }
    found.then(|| FileDiff {
        hunks,
        ..file.clone_head()
    })
}

impl FileDiff {
    /// All of it but its hunks.
    fn clone_head(&self) -> Self {
        Self {
            path: self.path.clone(),
            old_path: self.old_path.clone(),
            hunks: Vec::new(),
            ..*self
        }
    }
}

fn quiet(hunk: &Hunk, pairs: &mut usize) -> Option<Hunk> {
    let mut blocks = Vec::new();
    let mut found = false;
    // The changes that follow each other were one before their lines were paired.
    let (mut old, mut new): (Vec<&Line>, Vec<&Line>) = (Vec::new(), Vec::new());
    for block in &hunk.blocks {
        match block {
            Block::Change {
                deletions,
                additions,
            } => {
                old.extend(deletions);
                new.extend(additions);
            }
            Block::Context(lines) => {
                found |= rejoin(&mut blocks, &old, &new, pairs);
                old.clear();
                new.clear();
                for line in lines {
                    push_line(&mut blocks, line.clone());
                }
            }
        }
    }
    found |= rejoin(&mut blocks, &old, &new, pairs);
    found.then_some(Hunk {
        old_start: hunk.old_start,
        new_start: hunk.new_start,
        blocks,
    })
}

/// Appends a change to `blocks`, the lines that both sides have but for their whitespace as
/// unchanged ones; whether it had any.
fn rejoin(blocks: &mut Vec<Block>, old: &[&Line], new: &[&Line], pairs: &mut usize) -> bool {
    let olds: Vec<String> = old.iter().map(|line| bare(line)).collect();
    let news: Vec<String> = new.iter().map(|line| bare(line)).collect();
    let matched = matches(&olds, &news, pairs);
    let plain = |line: &Line| Line {
        emphasis: Vec::new(),
        ..line.clone()
    };
    let (mut from_old, mut from_new) = (0, 0);
    let end = [(old.len(), new.len())];
    for (at_old, at_new) in matched.iter().copied().chain(end) {
        for line in old[from_old..at_old].iter().chain(&new[from_new..at_new]) {
            push_line(blocks, plain(line));
        }
        if let (Some(old), Some(new)) = (old.get(at_old), new.get(at_new)) {
            let both = Line {
                kind: LineKind::Context,
                old: old.old,
                ..plain(new)
            };
            push_line(blocks, both);
        }
        (from_old, from_new) = (at_old + 1, at_new + 1);
    }
    !matched.is_empty()
}

/// The places of the longest run of texts that both have in the same order.
fn matches(old: &[String], new: &[String], pairs: &mut usize) -> Vec<(usize, usize)> {
    let least = old.len().min(new.len());
    let ends = |(a, b): &(&String, &String)| a == b;
    let start = old.iter().zip(new).take_while(ends).count();
    let same = old.iter().rev().zip(new.iter().rev()).take(least - start);
    let end = same.take_while(ends).count();
    let (old_end, new_end) = (old.len() - end, new.len() - end);
    let mut found: Vec<(usize, usize)> = (0..start).map(|at| (at, at)).collect();
    let (a, b) = (&old[start..old_end], &new[start..new_end]);
    let size = a.len().saturating_mul(b.len());
    if size > 0 && size <= PAIRS && size <= *pairs {
        *pairs -= size;
        let wide = b.len() + 1;
        let mut table = vec![0_u32; (a.len() + 1) * wide];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                table[i * wide + j] = match a[i] == b[j] {
                    true => table[(i + 1) * wide + j + 1] + 1,
                    false => table[(i + 1) * wide + j].max(table[i * wide + j + 1]),
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            if a[i] == b[j] {
                found.push((start + i, start + j));
                (i, j) = (i + 1, j + 1);
            } else if table[(i + 1) * wide + j] >= table[i * wide + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    found.extend((0..end).map(|at| (old_end + at, new_end + at)));
    found
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;

    fn told(file: &FileDiff) -> Vec<String> {
        let lines = file.hunks.iter().flat_map(Hunk::lines);
        let sign = |kind| match kind {
            LineKind::Context => ' ',
            LineKind::Addition => '+',
            LineKind::Deletion => '-',
        };
        lines
            .map(|line| format!("{}{} {}:{}", sign(line.kind), line.text, line.old, line.new))
            .collect()
    }

    fn of(body: &str) -> FileDiff {
        let head = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n";
        parse(&format!("{head}{body}")).remove(0)
    }

    /// A block that was indented, with one line of it that was changed too.
    #[test]
    fn a_line_moved_by_its_indentation_is_not_a_change() {
        let file = of("@@ -1,4 +1,5 @@\n a\n-b\n-c\n-d\n+if x {\n+  b\n+  see\n+  d\n");
        let quiet = without_whitespace(&file).expect("two lines were only indented");
        let expected = [
            " a 1:1",
            "+if x { 0:2",
            "   b 2:3",
            "-c 3:0",
            "+  see 0:4",
            "   d 4:5",
        ];
        assert_eq!(told(&quiet), expected);
        // The counts are the forge's.
        assert_eq!((quiet.additions, quiet.deletions), (4, 3));
        // What is left of it reads the same again.
        assert_eq!(without_whitespace(&quiet), None);
    }

    #[test]
    fn a_hunk_of_whitespace_alone_is_left_out() {
        let body = "@@ -1,2 +1,2 @@\n a\n-b\r\n+b\n@@ -9 +9 @@\n-x\n+y\n";
        let quiet = without_whitespace(&of(body)).expect("the end of a line");
        assert_eq!(told(&quiet), ["-x 9:0", "+y 0:9"]);
        let only = without_whitespace(&of("@@ -1 +1 @@\n-a b\n+a\tb\n")).expect("a tab");
        assert!(only.hunks.is_empty());
        // A blank line that comes or goes is a change of its own.
        assert_eq!(
            without_whitespace(&of("@@ -1 +1,2 @@\n a\n+\n@@ -4 +5 @@\n-b\n+c\n")),
            None
        );
    }

    /// Past what is compared, what matches at both ends of a change still does.
    #[test]
    fn a_change_too_long_to_compare_keeps_its_middle() {
        let mut body = "@@ -1,3000 +1,3000 @@\n".to_owned();
        // Those of the middle match too, each with the one before it: nobody sees it without
        // comparing them with each other.
        let side = |sign: char, indent: &str| -> String {
            let shift = usize::from(sign == '-');
            let line = |at| match at {
                1..2999 => format!("{sign}{indent}{}\n", at + shift),
                _ => format!("{sign}{indent}{at}\n"),
            };
            (0..3000).map(line).collect()
        };
        body += &side('-', "");
        body += &side('+', " ");
        let quiet = without_whitespace(&of(&body)).expect("its two ends");
        let lines = told(&quiet);
        assert_eq!(lines.len(), 2 + 2 * 2998);
        assert_eq!((&*lines[0], &*lines[5997]), ("  0 1:1", "  2999 3000:3000"));
        // The same with fewer lines: those of the middle are found.
        let few = "@@ -1,4 +1,4 @@\n-0\n-2\n-3\n-9\n+ 0\n+ 1\n+ 2\n+ 9\n";
        let quiet = without_whitespace(&of(few)).expect("all but one");
        let expected = ["  0 1:1", "+ 1 0:2", "  2 2:3", "-3 3:0", "  9 4:4"];
        assert_eq!(told(&quiet), expected);
    }
}
