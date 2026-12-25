//! The refinements of a patch as they were first written, which moved all of a hunk for each of its
//! changes, and a check that those of today make the same of any patch: the diff panel, the Android
//! app and the pull requests show it.

use super::*;

fn realign_by_similarity(blocks: &mut Vec<Block>) {
    let mut index = 0;
    while index < blocks.len() {
        let Block::Change {
            deletions,
            additions,
        } = &blocks[index]
        else {
            index += 1;
            continue;
        };
        let pairs = deletions.len().min(additions.len());
        let surplus = deletions.len().abs_diff(additions.len());
        if pairs == 0 || surplus == 0 || pairs * (surplus + 1) > MAX_ALIGNMENT_COMPARISONS {
            index += 1;
            continue;
        }
        let strip = |line: &Line| -> Vec<char> {
            line.text.chars().filter(|c| !c.is_whitespace()).collect()
        };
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
        if best_offset == 0 {
            index += 1;
            continue;
        }
        let Block::Change {
            mut deletions,
            mut additions,
        } = blocks.remove(index)
        else {
            unreachable!("matched a change above");
        };
        let mut replacement = Vec::new();
        let mut push = |deletions: Vec<Line>, additions: Vec<Line>| {
            if !deletions.is_empty() || !additions.is_empty() {
                replacement.push(Block::Change {
                    deletions,
                    additions,
                });
            }
        };
        if additions_longer {
            let rest = additions.split_off(best_offset + pairs);
            let paired = additions.split_off(best_offset);
            push(Vec::new(), additions);
            push(deletions, paired);
            push(Vec::new(), rest);
        } else {
            let rest = deletions.split_off(best_offset + pairs);
            let paired = deletions.split_off(best_offset);
            push(deletions, Vec::new());
            push(paired, additions);
            push(rest, Vec::new());
        }
        let count = replacement.len();
        blocks.splice(index..index, replacement);
        index += count;
    }
}

fn slide_blank_blocks_up(blocks: &mut Vec<Block>) {
    let mut index = 1;
    while index < blocks.len() {
        let (before, after) = blocks.split_at_mut(index);
        let (
            Block::Context(previous),
            Block::Change {
                deletions,
                additions,
            },
        ) = (&mut before[index - 1], &mut after[0])
        else {
            index += 1;
            continue;
        };
        if !deletions.is_empty() && !additions.is_empty() {
            index += 1;
            continue;
        }
        let insert = !additions.is_empty();
        let lines = if insert { additions } else { deletions };
        let unit = lines[0].text.clone();
        if !unit.trim().is_empty() || lines.iter().any(|l| l.text != unit) {
            index += 1;
            continue;
        }
        let slide = previous
            .iter()
            .rev()
            .take_while(|line| line.text == unit)
            .count();
        if slide == 0 {
            index += 1;
            continue;
        }
        // The block takes the numbers of the last `slide` context lines,
        // which move below it.
        let length = lines.len() as u32;
        for line in lines.iter_mut() {
            if insert {
                line.new -= slide as u32;
            } else {
                line.old -= slide as u32;
            }
        }
        let mut moved = previous.split_off(previous.len() - slide);
        for line in &mut moved {
            if insert {
                line.new += length;
            } else {
                line.old += length;
            }
        }
        let previous_empty = previous.is_empty();
        match blocks.get_mut(index + 1) {
            Some(Block::Context(next)) => {
                moved.append(next);
                *next = moved;
            }
            _ => blocks.insert(index + 1, Block::Context(moved)),
        }
        if previous_empty {
            blocks.remove(index - 1);
        } else {
            index += 1;
        }
    }
}

/// The files of `patch`, as both ways make them.
fn both(patch: &str) -> (Vec<FileDiff>, Vec<FileDiff>) {
    let mut before = read(patch);
    let mut words = usize::MAX;
    for hunk in before.iter_mut().flat_map(|file| &mut file.hunks) {
        realign_by_similarity(&mut hunk.blocks);
        slide_blank_blocks_up(&mut hunk.blocks);
        for block in &mut hunk.blocks {
            if let Block::Change {
                deletions,
                additions,
            } = block
            {
                emphasize(deletions, additions, &mut words);
            }
        }
    }
    (parse(patch), before)
}

fn changes(files: &[FileDiff]) -> usize {
    let blocks = files.iter().flat_map(|file| &file.hunks);
    blocks.map(|hunk| hunk.blocks.len()).sum()
}

/// Some of what changed in this repository in December 2026.
#[test]
fn real_changes_read_as_before() {
    let patch = include_str!("history.patch");
    let (now, before) = both(patch);
    assert_eq!(now.len(), 21);
    for (now, before) in now.iter().zip(&before) {
        assert_eq!(now, before, "{}", now.path);
    }
    // Some of them are paired otherwise than they came.
    assert!(changes(&now) > changes(&read(patch)) + 20);
}

/// The next of numbers that only look like chance, below `most`.
fn next(state: &mut u64, most: usize) -> usize {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state % most as u64) as usize
}

/// Blank lines of two kinds beside each other, changes of one line among larger ones, and what makes
/// no sense.
#[test]
fn made_up_changes_read_as_before() {
    const LINES: &[&str] = &[
        " \n",
        " \n",
        " \n",
        "  \n",
        "+\n",
        "+\n",
        "+\n",
        "+ \n",
        "-\n",
        "-\n",
        "- \n",
        " a\n",
        "+a\n",
        "-a\n",
        "+  a\n",
        "+a b\n",
        "- a b c\n",
        "+}\n",
        "-}\n",
        " }\n",
        "\n",
        "\\ No newline\n",
        "é\n",
        "-é\r\n",
        "@@ -40,2 +50 @@\n",
        "@@\n",
        "diff --git a/b b/b\n",
    ];
    let mut state = 0x9E37_79B9_7F4A_7C15;
    let (mut slid, mut paired) = (0, 0);
    for _ in 0..20_000 {
        let count = 1 + next(&mut state, 30);
        let mut patch = String::from("diff --git a/a b/a\n@@ -7 +9 @@\n");
        for _ in 0..count {
            patch += LINES[next(&mut state, LINES.len())];
        }
        let (now, before) = both(&patch);
        assert_eq!(now, before, "{patch:?}");
        let came = read(&patch);
        slid += usize::from(now != came && changes(&now) == changes(&came));
        paired += usize::from(changes(&now) > changes(&came));
        // Without its whitespace it is another diff, whose lines are numbered as well.
        for hunk in now
            .iter()
            .filter_map(without_whitespace)
            .flat_map(|file| file.hunks)
        {
            let mut again = hunk.clone();
            again.number();
            assert_eq!(again, hunk, "{patch:?}");
        }
    }
    assert!(slid > 1_000 && paired > 1_000, "{slid} {paired}");
}
