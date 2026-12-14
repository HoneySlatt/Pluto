//! Reading a session's log without its lock: for followers, viewers, and the writer's own repair
//! (docs/adr/0076-the-session-logs-format.md).
//!
//! A [`Reader`] finds the segment that holds a seq through the headers' `first_seq`, then reads
//! segment after segment, each through a file it holds open, so that a segment replaced while it
//! is read (a redaction's rewrite, later its compression) is read as it was when it was opened.
//! How a segment's end is read:
//! - a segment followed by one whose header names it in `previous` was torn: only its first
//!   `previous.valid_bytes` bytes are read;
//! - any other sealed segment is read whole;
//! - the last segment, while a writer holds the lock, up to its last whole line: the writer may be
//!   writing the next;
//! - the last segment without a writer: whole if its last line is `segment.closed`, the writer
//!   having stopped cleanly; otherwise as a stopped writer may have left it, bad bytes inside its
//!   last batch being a tear rather than damage ([`pluto_log::scan::End::MaybeTorn`]).
//!
//! Damage is yielded as a range of seqs, among the entries, and the reading goes on. A reader
//! never yields an entry past the head its caller gives, the last seq the writer announced
//! durable.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use pluto_base::id::SessionId;
use pluto_log::content::{BlobRef, Digest};
use pluto_log::entry::{Body, Entry, read_line};
use pluto_log::scan::{self, End, Item, Tail};

use crate::error::SessionError;
use crate::folder::{Folder, Segment};

/// The most of a segment's file a reader reads: far above a segment's roll size and its last
/// batch, which the writer keeps below it, so that only a file Pluto's writer did not make reaches
/// it. Bytes past it are not read: in a sealed segment what they held shows as missing seqs, which
/// is damage; in the last segment they read as a torn tail.
pub const MAX_SEGMENT_BYTES: u64 = 64 << 20;

/// Seqs from `from` to `to`, both included, that the log does not hold whole. Bad bytes that lose
/// no seq, standing between two consecutive whole entries, are still damage: their range then
/// names the whole entry after them, `from` equal to `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DamageRange {
    /// The first.
    pub from: u64,
    /// The last.
    pub to: u64,
}

impl DamageRange {
    /// Whether `self` holds all of `other`.
    pub fn covers(&self, other: &DamageRange) -> bool {
        self.from <= other.from && other.to <= self.to
    }
}

/// One thing a reader yields, in seq order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadItem {
    /// A whole entry, and its line's checksum, which a reference keeps beside its seq.
    Entry {
        /// The entry.
        entry: Box<Entry>,
        /// Its CRC-32C.
        crc: u32,
    },
    /// Seqs the log does not hold whole: lines that fail their check, or a sequence that skips or
    /// repeats. When the bad bytes stand between two consecutive entries, the range names the
    /// entry after them.
    Damaged(DamageRange),
}

/// How the last segment's end is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LastEnd {
    /// A writer holds the lock: up to the last whole line.
    Live,
    /// No writer holds it: as the last writer stopped, cleanly or not.
    Stopped,
}

/// A session's log, read without its lock.
#[derive(Debug)]
pub struct Reader {
    folder: Folder,
    segments: Vec<Segment>,
}

impl Reader {
    /// The log of `session` in the data root `data_root`. Refused when the folder holds no log, or
    /// a segment's header needs a newer Pluto (`log-version-newer`).
    pub fn open(data_root: &Path, session: SessionId) -> Result<Self, SessionError> {
        let folder = Folder::new(data_root, session);
        if !folder.log().is_dir() {
            return Err(SessionError::Missing {
                path: folder.root().to_owned(),
            });
        }
        let segments = folder.segments()?;
        if segments.is_empty() {
            return Err(SessionError::Missing {
                path: folder.root().to_owned(),
            });
        }
        Ok(Self { folder, segments })
    }

    /// The session.
    pub fn session(&self) -> SessionId {
        self.folder.session()
    }

    /// The segments, with their headers, as the last [`Self::open`] or [`Self::read`] found them.
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// The entries and the damage from seq `from` on, in order, up to `until` included when it is
    /// given: the head the writer announced, past which a reader never goes. It first looks for
    /// segments a writer has added since, and reads each segment only when it reaches it.
    pub fn read(&mut self, from: u64, until: Option<u64>) -> Result<Entries<'_>, SessionError> {
        self.refresh()?;
        let last_end = if self.folder.writer_holds_lock() {
            LastEnd::Live
        } else {
            LastEnd::Stopped
        };
        Ok(Entries::new(
            &self.folder,
            &self.segments,
            from,
            until,
            last_end,
        ))
    }

    /// Opens segment `number` and holds its file, to read it as it is now even if it is replaced
    /// before [`SegmentFile::read`].
    pub fn open_segment(&self, number: u32) -> Result<SegmentFile, SessionError> {
        let index = self
            .segments
            .iter()
            .position(|segment| segment.number == number)
            .ok_or_else(|| SessionError::Missing {
                path: self.folder.segment(number),
            })?;
        let last_end = if self.folder.writer_holds_lock() {
            LastEnd::Live
        } else {
            LastEnd::Stopped
        };
        SegmentFile::open(&self.folder, &self.segments, index, last_end)
    }

    /// The blob `blob` names, read from `blobs/` and verified: refused when its file's size or
    /// digest is not the reference's (`session-blob-damaged`). It never reads more than the
    /// reference's size.
    pub fn read_blob(&self, blob: &BlobRef) -> Result<Vec<u8>, SessionError> {
        read_blob(&self.folder, blob)
    }

    /// Adds the segments a writer made since the last look, and drops those no longer there.
    fn refresh(&mut self) -> Result<(), SessionError> {
        let numbers = self.folder.segment_numbers()?;
        let mut segments = Vec::with_capacity(numbers.len());
        for number in numbers {
            match self
                .segments
                .iter()
                .find(|segment| segment.number == number)
            {
                Some(known) => segments.push(known.clone()),
                None => segments.push(self.folder.read_segment_header(number)?),
            }
        }
        self.segments = segments;
        Ok(())
    }
}

/// Reads and verifies a blob of `folder`.
pub(crate) fn read_blob(folder: &Folder, blob: &BlobRef) -> Result<Vec<u8>, SessionError> {
    let path = folder.blob(&blob.blob);
    let damaged = || SessionError::BlobDamaged {
        path: path.clone(),
        digest: blob.blob,
    };
    let file = File::open(&path).map_err(SessionError::io(&path))?;
    let mut bytes = Vec::new();
    file.take(blob.bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(SessionError::io(&path))?;
    if bytes.len() as u64 != blob.bytes || Digest::of(&bytes) != blob.blob {
        return Err(damaged());
    }
    Ok(bytes)
}

/// The bytes of the segment at `path`, read bounded.
pub(crate) fn read_segment_bytes(path: &Path) -> Result<Vec<u8>, SessionError> {
    let file = File::open(path).map_err(SessionError::io(path))?;
    let mut bytes = Vec::new();
    file.take(MAX_SEGMENT_BYTES)
        .read_to_end(&mut bytes)
        .map_err(SessionError::io(path))?;
    Ok(bytes)
}

/// A segment's file, held open.
#[derive(Debug)]
pub struct SegmentFile {
    file: File,
    path: PathBuf,
    segment: Segment,
    first_seq: u64,
    sealed_at: Option<u64>,
    is_last: bool,
    last_end: LastEnd,
}

/// What reading a segment found at its end, which the writer's repair decides on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SegmentEnd {
    /// How it ends.
    pub(crate) tail: Tail,
    /// How many bytes its file holds.
    pub(crate) len: u64,
    /// Whether damage lies among its entries.
    pub(crate) damaged: bool,
}

impl SegmentFile {
    fn open(
        folder: &Folder,
        segments: &[Segment],
        index: usize,
        last_end: LastEnd,
    ) -> Result<Self, SessionError> {
        let segment = segments[index].clone();
        let path = folder.segment(segment.number);
        let Some(first_seq) = segment.header.as_ref().map(|header| header.first_seq) else {
            return Err(SessionError::HeaderMalformed { path });
        };
        let file = File::open(&path).map_err(SessionError::io(&path))?;
        let sealed_at = segments
            .get(index + 1)
            .and_then(|next| next.header.as_ref()?.previous.as_ref())
            .filter(|previous| previous.segment == segment.number)
            .map(|previous| previous.valid_bytes);
        Ok(Self {
            file,
            path,
            segment,
            first_seq,
            sealed_at,
            is_last: index + 1 == segments.len(),
            last_end,
        })
    }

    /// The segment's number.
    pub fn number(&self) -> u32 {
        self.segment.number
    }

    /// The entries and the damage the segment holds, in order, read from the file held open.
    pub fn read(self) -> Result<Vec<ReadItem>, SessionError> {
        self.read_with_end().map(|(items, _)| items)
    }

    fn read_with_end(mut self) -> Result<(Vec<ReadItem>, SegmentEnd), SessionError> {
        let mut bytes = Vec::new();
        (&mut self.file)
            .take(MAX_SEGMENT_BYTES)
            .read_to_end(&mut bytes)
            .map_err(SessionError::io(&self.path))?;
        let end = match (self.sealed_at, self.is_last, self.last_end) {
            (Some(valid_bytes), _, _) => End::SealedAt(valid_bytes),
            (None, false, _) | (None, true, LastEnd::Live) => End::Whole,
            (None, true, LastEnd::Stopped) if ends_closed(&bytes) => End::Whole,
            (None, true, LastEnd::Stopped) => End::MaybeTorn,
        };
        let scanned = scan::scan(&bytes, end);
        let state = SegmentEnd {
            tail: scanned.tail,
            len: bytes.len() as u64,
            damaged: scanned.damaged(),
        };
        Ok((items_of(scanned.items, self.first_seq), state))
    }
}

/// Whether the last line of `bytes` is a whole `segment.closed`: the writer stopped cleanly, so
/// that no batch of its was left half written.
fn ends_closed(bytes: &[u8]) -> bool {
    let Some(body) = bytes.strip_suffix(b"\n") else {
        return false;
    };
    let start = body
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |index| index + 1);
    matches!(
        read_line(&bytes[start..]),
        Ok((
            Entry {
                body: Body::SegmentClosed(_),
                ..
            },
            _
        ))
    )
}

/// A segment's scanned items as entries and ranges of damaged seqs, its first seq `first_seq`.
fn items_of(items: Vec<Item>, first_seq: u64) -> Vec<ReadItem> {
    let mut read = Vec::with_capacity(items.len());
    let mut previous = first_seq.saturating_sub(1);
    let mut damaged_lines = false;
    for item in items {
        match item {
            Item::Entry { entry, crc, .. } => {
                if damaged_lines {
                    let from = previous + 1;
                    let to = entry.seq.saturating_sub(1).max(from);
                    read.push(ReadItem::Damaged(DamageRange { from, to }));
                    damaged_lines = false;
                }
                previous = entry.seq;
                read.push(ReadItem::Entry { entry, crc });
            }
            Item::Damaged {
                damage: scan::Damage::Line(_),
                ..
            } => damaged_lines = true,
            Item::Damaged {
                damage: scan::Damage::Sequence { expected, found },
                ..
            } => read.push(ReadItem::Damaged(if found > expected {
                DamageRange {
                    from: expected,
                    to: found - 1,
                }
            } else {
                DamageRange {
                    from: found,
                    to: expected.saturating_sub(1).max(found),
                }
            })),
        }
    }
    read
}

/// The entries and damage of a log from a seq on, segment after segment; see [`Reader::read`].
#[derive(Debug)]
pub struct Entries<'a> {
    folder: &'a Folder,
    segments: &'a [Segment],
    from: u64,
    until: Option<u64>,
    last_end: LastEnd,
    /// The next segment to read, by index.
    next: usize,
    /// The seq the next segment should start with, once one was read.
    expected: Option<u64>,
    buffer: std::vec::IntoIter<ReadItem>,
    /// How the last segment read ended.
    last_segment: Option<SegmentEnd>,
    done: bool,
}

impl<'a> Entries<'a> {
    pub(crate) fn new(
        folder: &'a Folder,
        segments: &'a [Segment],
        from: u64,
        until: Option<u64>,
        last_end: LastEnd,
    ) -> Self {
        // The last segment whose first seq is at most `from`: the one that holds it, if any does.
        let start = segments
            .iter()
            .rposition(|segment| {
                segment
                    .header
                    .as_ref()
                    .is_some_and(|header| header.first_seq <= from)
            })
            .unwrap_or(0);
        Self {
            folder,
            segments,
            from,
            until,
            last_end,
            next: start,
            // Read from the first segment, the log must start at 1.
            expected: (start == 0).then_some(1),
            buffer: Vec::new().into_iter(),
            last_segment: None,
            done: segments.is_empty(),
        }
    }

    /// How the last segment ended, once the reading reached it.
    pub(crate) fn last_segment(&self) -> Option<SegmentEnd> {
        self.last_segment
    }

    /// Reads the next segment into the buffer, with the damage between it and the one before.
    fn load(&mut self) -> Result<(), SessionError> {
        let index = self.next;
        self.next += 1;
        if self.segments[index].header.is_none() {
            let lost = self.lost_to_header(index)?;
            self.buffer = lost
                .map(ReadItem::Damaged)
                .into_iter()
                .collect::<Vec<_>>()
                .into_iter();
            return Ok(());
        }
        let file = SegmentFile::open(self.folder, self.segments, index, self.last_end)?;
        let first_seq = file.first_seq;
        let (mut items, end) = file.read_with_end()?;
        if index + 1 == self.segments.len() {
            self.last_segment = Some(end);
        }
        if let Some(expected) = self.expected
            && expected != first_seq
        {
            let range = if first_seq > expected {
                DamageRange {
                    from: expected,
                    to: first_seq - 1,
                }
            } else {
                DamageRange {
                    from: first_seq,
                    to: expected - 1,
                }
            };
            items.insert(0, ReadItem::Damaged(range));
        }
        let last = items.iter().rev().find_map(|item| match item {
            ReadItem::Entry { entry, .. } => Some(entry.seq),
            ReadItem::Damaged(_) => None,
        });
        self.expected = Some(last.map_or(first_seq, |seq| seq + 1));
        self.buffer = items.into_iter();
        Ok(())
    }

    /// The seqs a segment whose header is malformed held, all of them damage: from the seq
    /// expected to the next readable header's first seq, or, past the last readable header, to the
    /// highest seq of its own whole lines. `None` when it held none.
    fn lost_to_header(&mut self, index: usize) -> Result<Option<DamageRange>, SessionError> {
        let from = self.expected.unwrap_or(1);
        let next_first_seq = self.segments[index + 1..]
            .iter()
            .find_map(|segment| segment.header.as_ref().map(|header| header.first_seq));
        let to = match next_first_seq {
            Some(first_seq) => first_seq.saturating_sub(1),
            None => {
                let bytes = read_segment_bytes(&self.folder.segment(self.segments[index].number))?;
                let scanned = scan::scan(&bytes, End::Whole);
                scanned.entries().map(|entry| entry.seq).max().unwrap_or(0)
            }
        };
        if to < from {
            return Ok(None);
        }
        self.expected = Some(to + 1);
        Ok(Some(DamageRange { from, to }))
    }
}

impl Iterator for Entries<'_> {
    type Item = Result<ReadItem, SessionError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(item) = self.buffer.next() {
                let (first, last) = match &item {
                    ReadItem::Entry { entry, .. } => (entry.seq, entry.seq),
                    ReadItem::Damaged(range) => (range.from, range.to),
                };
                if self.until.is_some_and(|until| first > until) {
                    self.done = true;
                    self.buffer = Vec::new().into_iter();
                    return None;
                }
                if last < self.from {
                    continue;
                }
                return Some(Ok(item));
            }
            if self.done || self.next >= self.segments.len() {
                self.done = true;
                return None;
            }
            if let Err(error) = self.load() {
                self.done = true;
                return Some(Err(error));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pluto_base::time::UnixMillis;
    use pluto_log::header::Header;
    use pluto_log::kinds::{SegmentClosed, TurnStart};

    fn line(seq: u64, body: Body) -> Vec<u8> {
        Entry::new(seq, UnixMillis(0), body).encode().unwrap().bytes
    }

    #[test]
    fn only_a_whole_closing_line_at_the_end_is_a_clean_stop() {
        let session = SessionId::from_parts(1, [1; 10]);
        let mut bytes = Header::new(session, 1, 1).encode().unwrap();
        let turn = || {
            Body::TurnStart(TurnStart {
                from: pluto_log::kinds::From::Person,
            })
        };
        bytes.extend(line(1, turn()));
        assert!(!ends_closed(&bytes));
        bytes.extend(line(2, Body::SegmentClosed(SegmentClosed {})));
        assert!(ends_closed(&bytes));
        assert!(!ends_closed(&bytes[..bytes.len() - 1]), "cut");
        let mut after = bytes.clone();
        after.extend(line(3, turn()));
        assert!(!ends_closed(&after), "continued after its close");
        assert!(!ends_closed(b""));
        assert!(!ends_closed(b"\n"));
    }

    #[test]
    fn damaged_lines_become_the_range_of_seqs_between_their_neighbours() {
        let entry = |seq| Item::Entry {
            entry: Box::new(Entry::new(
                seq,
                UnixMillis(0),
                Body::SegmentClosed(SegmentClosed {}),
            )),
            crc: 0,
            offset: 0,
        };
        let line = Item::Damaged {
            offset: 0,
            len: 1,
            damage: scan::Damage::Line(pluto_log::entry::ReadFault::Line(
                pluto_log::line::LineFault::Checksum,
            )),
        };
        let ranges = |items| {
            items_of(items, 1)
                .into_iter()
                .filter_map(|item| match item {
                    ReadItem::Damaged(range) => Some((range.from, range.to)),
                    ReadItem::Entry { .. } => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ranges(vec![entry(1), line.clone(), line.clone(), entry(5)]),
            [(2, 4)]
        );
        assert_eq!(ranges(vec![line.clone(), entry(3)]), [(1, 2)]);
        assert_eq!(
            ranges(vec![entry(1), line, entry(2)]),
            [(2, 2)],
            "nothing lost: the entry after the bad bytes is named"
        );
        let gap = Item::Damaged {
            offset: 0,
            len: 0,
            damage: scan::Damage::Sequence {
                expected: 3,
                found: 6,
            },
        };
        assert_eq!(ranges(vec![entry(1), entry(2), gap, entry(6)]), [(3, 5)]);
        let repeat = Item::Damaged {
            offset: 0,
            len: 0,
            damage: scan::Damage::Sequence {
                expected: 3,
                found: 2,
            },
        };
        assert_eq!(ranges(vec![entry(1), entry(2), repeat, entry(2)]), [(2, 2)]);
    }

    #[test]
    fn a_range_covers_the_ranges_inside_it() {
        let outer = DamageRange { from: 3, to: 9 };
        assert!(outer.covers(&DamageRange { from: 3, to: 9 }));
        assert!(outer.covers(&DamageRange { from: 4, to: 5 }));
        assert!(!outer.covers(&DamageRange { from: 2, to: 5 }));
        assert!(!outer.covers(&DamageRange { from: 8, to: 10 }));
    }
}
