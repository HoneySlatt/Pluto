//! Reading a segment's bytes: its header, its entries, the damage among them, and whether its end
//! was torn (docs/adr/0076-the-session-logs-format.md).
//!
//! Pure: the bytes come from whoever read the file. A torn tail is the bytes after the segment's
//! last line feed, a last line its writer never finished: what a writer killed while it wrote
//! leaves, once its opener has synced the file
//! (docs/adr/0085-a-torn-tail-is-a-last-line-never-finished.md). A line that ends with its line
//! feed but does not check is damage, wherever it is, the last one included: shown, reported, and
//! refused by whatever enforces until the owner acknowledges it.

use crate::entry::{Body, Entry, ReadFault, read_line};
use crate::header::{Header, HeaderFault};
use crate::line::MAX_LINE;

/// What is wrong at a place in a segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damage {
    /// The bytes are not an entry.
    Line(ReadFault),
    /// The entry's seq is not the one expected: entries were lost, or repeated.
    Sequence {
        /// The seq that should have come.
        expected: u64,
        /// The seq that came.
        found: u64,
    },
}

/// One thing a segment holds, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// A whole entry.
    Entry {
        /// The entry.
        entry: Box<Entry>,
        /// Its line's checksum.
        crc: u32,
        /// Where its line starts in the segment.
        offset: u64,
    },
    /// Damage, before the entry that follows it, if any.
    Damaged {
        /// Where the damaged bytes start.
        offset: u64,
        /// How many bytes.
        len: u64,
        /// What is wrong.
        damage: Damage,
    },
}

/// How a segment ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tail {
    /// With a whole line.
    Clean {
        /// Whether its last entry is `segment.closed`: the writer stopped cleanly.
        closed: bool,
    },
    /// Torn: only its first `valid_bytes` bytes are whole lines.
    Torn {
        /// How many bytes are whole lines, the header's included.
        valid_bytes: u64,
    },
}

/// A segment, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scan {
    /// Its header, or why it is not one this reader can use.
    pub header: Result<Header, HeaderFault>,
    /// Its entries and damage, in order.
    pub items: Vec<Item>,
    /// How it ends.
    pub tail: Tail,
}

/// How to read a segment's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The next segment's header says where this torn one ended: bytes past it are torn.
    SealedAt(u64),
    /// Read to the file's end: bad bytes after the last whole line are torn.
    Whole,
}

/// A line read: where it starts, its length, and its entry with its checksum or its fault.
type ReadLine = (u64, u64, Result<(Entry, u32), ReadFault>);

/// Reads `bytes`, a whole segment's file.
pub fn scan(bytes: &[u8], end: End) -> Scan {
    let bytes = match end {
        End::SealedAt(valid) => {
            &bytes[..usize::try_from(valid)
                .unwrap_or(usize::MAX)
                .min(bytes.len())]
        }
        End::Whole => bytes,
    };
    let lines = split_lines(bytes);
    let header_line = lines.first().map(|&(start, end)| &bytes[start..end]);
    let header = match header_line {
        Some(line) => Header::decode(line),
        None => Err(HeaderFault::Line(crate::line::LineFault::Unterminated)),
    };

    let mut read: Vec<ReadLine> = lines
        .iter()
        .skip(1)
        .map(|&(start, end)| {
            (
                start as u64,
                (end - start) as u64,
                read_line(&bytes[start..end]),
            )
        })
        .collect();

    // The torn region is the last line when its line feed never came; a line that ends with its
    // line feed was finished, so a fault in it is damage, which the owner acknowledges.
    let whole_end = |index: usize| read[index].0 + read[index].1;
    let torn_from = match bytes.last() {
        Some(&b'\n') | None => None,
        Some(_) if read.is_empty() => None,
        Some(_) => Some(read.len() - 1),
    };
    let header_bytes = lines.first().map_or(0, |&(_, end)| end as u64);
    let tail = match (header.is_ok(), torn_from) {
        (false, _) if header_line.is_none_or(|line| line.last() != Some(&b'\n')) => {
            read.clear();
            Tail::Torn { valid_bytes: 0 }
        }
        (_, Some(index)) => {
            let valid_bytes = if index == 0 {
                header_bytes
            } else {
                whole_end(index - 1)
            };
            read.truncate(index);
            Tail::Torn { valid_bytes }
        }
        (_, None) => Tail::Clean {
            closed: matches!(
                read.last(),
                Some((_, _, Ok((entry, _)))) if matches!(entry.body, Body::SegmentClosed(_))
            ),
        },
    };

    let mut items = Vec::with_capacity(read.len());
    let mut expected = header.as_ref().map_or(0, |header| header.first_seq);
    // After a damaged line, the next entry's seq says how many were lost: the line's damage
    // already reports them, so no second report of the gap.
    let mut after_damage = false;
    for (offset, len, result) in read {
        match result {
            Ok((entry, crc)) => {
                if expected != 0 && entry.seq != expected && !after_damage {
                    items.push(Item::Damaged {
                        offset,
                        len: 0,
                        damage: Damage::Sequence {
                            expected,
                            found: entry.seq,
                        },
                    });
                }
                expected = entry.seq.saturating_add(1);
                after_damage = false;
                items.push(Item::Entry {
                    entry: Box::new(entry),
                    crc,
                    offset,
                });
            }
            Err(fault) => {
                after_damage = true;
                items.push(Item::Damaged {
                    offset,
                    len,
                    damage: Damage::Line(fault),
                });
            }
        }
    }
    Scan {
        header,
        items,
        tail,
    }
}

/// The lines of `bytes`, each `(start, end)` with its line feed, the last one possibly without it.
/// A run longer than a line may be is cut into [`MAX_LINE`]-long pieces, each damaged, so that no
/// reader buffers more than a line's worth.
fn split_lines(bytes: &[u8]) -> Vec<(usize, usize)> {
    let mut lines = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        let limit = (start + MAX_LINE + 1).min(bytes.len());
        let end = match bytes[start..limit].iter().position(|&byte| byte == b'\n') {
            Some(position) => start + position + 1,
            None => limit,
        };
        lines.push((start, end));
        start = end;
    }
    lines
}

impl Scan {
    /// The last seq whole in this segment, if any entry is.
    pub fn last_seq(&self) -> Option<u64> {
        self.items.iter().rev().find_map(|item| match item {
            Item::Entry { entry, .. } => Some(entry.seq),
            Item::Damaged { .. } => None,
        })
    }

    /// The entries, without the damage.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.items.iter().filter_map(|item| match item {
            Item::Entry { entry, .. } => Some(&**entry),
            Item::Damaged { .. } => None,
        })
    }

    /// Whether any damage lies among the entries.
    pub fn damaged(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item, Item::Damaged { .. }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::Body;
    use crate::kinds::{SegmentClosed, TurnStart};
    use pluto_base::id::SessionId;
    use pluto_base::time::UnixMillis;

    fn segment(count: u64, closed: bool) -> Vec<u8> {
        let session = SessionId::from_parts(1_797_230_000_000, [1; 10]);
        let mut bytes = Header::new(session, 1, 1).encode().unwrap();
        for seq in 1..=count {
            let body = Body::TurnStart(TurnStart {
                from: crate::kinds::From::Person,
            });
            bytes.extend(
                Entry::new(seq, UnixMillis(seq as i64), body)
                    .encode()
                    .unwrap()
                    .bytes,
            );
        }
        if closed {
            let body = Body::SegmentClosed(SegmentClosed {});
            bytes.extend(
                Entry::new(count + 1, UnixMillis(0), body)
                    .encode()
                    .unwrap()
                    .bytes,
            );
        }
        bytes
    }

    #[test]
    fn a_clean_segment_reads_whole() {
        let bytes = segment(3, true);
        let scan = scan(&bytes, End::Whole);
        assert!(scan.header.is_ok());
        assert_eq!(scan.entries().count(), 4);
        assert_eq!(scan.tail, Tail::Clean { closed: true });
        assert!(!scan.damaged());
        assert_eq!(scan.last_seq(), Some(4));
    }

    #[test]
    fn every_cut_of_the_last_line_is_a_torn_tail_at_the_last_whole_line() {
        let whole = segment(3, false);
        let before_last = segment(2, false).len() as u64;
        for cut in before_last as usize + 1..whole.len() {
            let scan = scan(&whole[..cut], End::Whole);
            assert_eq!(
                scan.tail,
                Tail::Torn {
                    valid_bytes: before_last
                },
                "cut at {cut}"
            );
            assert_eq!(scan.last_seq(), Some(2));
            assert!(!scan.damaged());
        }
    }

    #[test]
    fn damage_in_the_middle_is_damage_and_not_a_tear() {
        let mut bytes = segment(3, false);
        let second = segment(1, false).len() + 20;
        bytes[second] ^= 0x20;
        let scan = scan(&bytes, End::Whole);
        assert_eq!(scan.tail, Tail::Clean { closed: false });
        assert!(scan.damaged());
        assert_eq!(
            scan.entries().map(|entry| entry.seq).collect::<Vec<_>>(),
            [1, 3]
        );
        let damage: Vec<_> = scan
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Damaged { damage, .. } => Some(*damage),
                Item::Entry { .. } => None,
            })
            .collect();
        assert!(matches!(damage.as_slice(), [Damage::Line(_)]), "{damage:?}");
    }

    // ADR-0085 replaced this test's former rule, bad bytes in the last MiB taken for a tear: bad
    // bytes followed by a whole line are damage, however near the end.
    #[test]
    fn bad_bytes_followed_by_a_whole_line_are_damage_however_near_the_end() {
        let mut bytes = segment(3, false);
        let second = segment(1, false).len() + 20;
        bytes[second] ^= 0x20;
        let scan = scan(&bytes, End::Whole);
        assert_eq!(scan.tail, Tail::Clean { closed: false });
        assert!(scan.damaged());
        assert_eq!(scan.last_seq(), Some(3));
    }

    #[test]
    fn a_bad_last_line_that_ends_with_its_line_feed_is_damage_not_a_tear() {
        let mut bytes = segment(3, false);
        let last = segment(2, false).len();
        bytes[last + 20] ^= 0x20;
        let scan = scan(&bytes, End::Whole);
        assert_eq!(scan.tail, Tail::Clean { closed: false });
        assert!(
            scan.damaged(),
            "it was finished, perhaps acknowledged: reported, never dropped"
        );
        assert_eq!(scan.last_seq(), Some(2));
    }

    #[test]
    fn a_finished_bad_line_then_an_unfinished_one_is_damage_then_a_tear() {
        let mut bytes = segment(3, false);
        let second = segment(1, false).len();
        bytes[second + 20] ^= 0x20;
        let whole = bytes.len();
        bytes.truncate(whole - 5);
        let scan = scan(&bytes, End::Whole);
        assert!(scan.damaged());
        assert_eq!(
            scan.tail,
            Tail::Torn {
                valid_bytes: segment(2, false).len() as u64
            }
        );
        assert_eq!(scan.last_seq(), Some(1));
    }

    #[test]
    fn a_sealed_segment_ends_where_the_next_header_says() {
        let bytes = segment(3, false);
        let valid = segment(2, false).len() as u64;
        let scan = scan(&bytes, End::SealedAt(valid));
        assert_eq!(scan.last_seq(), Some(2));
    }

    #[test]
    fn an_empty_file_or_a_cut_header_is_torn_at_zero() {
        assert_eq!(scan(b"", End::Whole).tail, Tail::Torn { valid_bytes: 0 });
        let bytes = segment(0, false);
        let cut = scan(&bytes[..bytes.len() - 3], End::Whole);
        assert_eq!(cut.tail, Tail::Torn { valid_bytes: 0 });
        assert!(cut.header.is_err());
    }

    #[test]
    fn a_gap_in_the_sequence_is_damage() {
        let session = SessionId::from_parts(1, [1; 10]);
        let mut bytes = Header::new(session, 1, 1).encode().unwrap();
        for seq in [1, 2, 5] {
            let body = Body::SegmentClosed(SegmentClosed {});
            bytes.extend(Entry::new(seq, UnixMillis(0), body).encode().unwrap().bytes);
        }
        let scan = scan(&bytes, End::Whole);
        assert!(
            scan.items.contains(&Item::Damaged {
                offset: scan
                    .items
                    .iter()
                    .find_map(|item| match item {
                        Item::Entry { entry, offset, .. } if entry.seq == 5 => Some(*offset),
                        _ => None,
                    })
                    .unwrap_or(0),
                len: 0,
                damage: Damage::Sequence {
                    expected: 3,
                    found: 5
                },
            })
        );
    }

    #[test]
    fn a_run_without_line_feeds_is_cut_into_pieces_no_longer_than_a_line() {
        let mut bytes = segment(1, false);
        bytes.extend(std::iter::repeat_n(b'x', 3 * MAX_LINE));
        bytes.extend(segment(0, false));
        let lines = split_lines(&bytes);
        assert!(lines.iter().all(|(start, end)| end - start <= MAX_LINE + 1));
        let scan = scan(&bytes, End::Whole);
        assert!(scan.damaged() || matches!(scan.tail, Tail::Torn { .. }));
    }
}
