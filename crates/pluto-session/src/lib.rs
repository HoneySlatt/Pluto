//! A session's folder and its log on disk (docs/adr/0076-the-session-logs-format.md), in the
//! services layer (docs/adr/0057-the-new-foundations-crates-in-five-checked-layers.md), on the
//! format `pluto-log` holds and the writes `pluto-platform` offers.
//!
//! A session lives in `<data root>/sessions/<session id>/` (the data root's layout 2): `lock` and
//! `lock.holder`, the one writer's lock; `log/<8-digit number>.jsonl`, the segments; `blobs/`,
//! content too long for a line, named by its SHA-256. Every folder is the owner's alone (0700 on
//! Unix), every file too (0600).
//!
//! - [`Writer`]: the one writer, under the session's lock. [`Writer::create`] makes a session, in
//!   a data root at this Pluto's layout; [`Writer::open`] takes one up again after repairing what
//!   an unclean stop left. Entries go through [`Writer::append`] and come back as [`Ticket`]s,
//!   answered once their batch is synced; an intent's outcome has a place reserved
//!   ([`Writer::append_intent`], [`OutcomeSlot`]). [`Writer::close`] ends the segment cleanly.
//!   [`Writer::redact`] is the one rewrite.
//! - [`Reader`]: reading without the lock, for followers and viewers, from a seq up to the head
//!   the writer announced, damage shown as ranges of seqs; [`Reader::read_blob`] reads a blob and
//!   verifies it. Every segment is read to its end, a writer at work or not: only a last line
//!   without its line feed is a torn tail (docs/adr/0085-a-torn-tail-is-a-last-line-never-finished.md).
//!
//! Contracts:
//! - Nothing masks secrets here yet: until the masker comes with Stage 3's `pluto-agent`, the
//!   caller masks every content before it appends it (docs/adr/0065-the-session-logs-lasting-rules.md,
//!   docs/adr/0072-privacy-secrets-and-the-sandbox.md). What reaches the log stays there, but for
//!   the owner's redaction.
//! - The writer writes only the kinds this Pluto knows, and never text or JSON held inline past
//!   32 KiB: such an entry is refused as its caller's defect.
//! - A [`Ticket`] answers [`Durable`] only once its entry and the blobs it names are synced. A
//!   cancel never cuts an append: dropping a ticket, or not waiting on it, leaves the entry to be
//!   written (docs/adr/0059-ownership-cancellation-and-limits.md).
//! - Seqs are gapless from 1, across segments. A torn entry, never acknowledged, frees its seq.
//! - A failed write or sync is never retried: the writer stops, every waiting and later ticket
//!   fails with `session-writer-stopped`, and nothing more is written until the log is opened
//!   again, which repairs it. An entry whose ticket failed may still be found in the log after
//!   that repair, if its bytes reached the disk: a failure means "not known durable". A panic on
//!   the writer's thread stops it the same way, its cause `session-writer-panicked`.
//! - No byte of a segment ever changes once written, but for a redaction; a torn segment is
//!   sealed as it is and a new one starts. Bad bytes followed by a whole line are damage, which
//!   refuses the resume until the owner acknowledges their range: no acknowledged entry ever
//!   vanishes unreported, and no seq is given twice.
//! - Only a native log is resumed; a log a newer Pluto wrote is shown, never continued.
//!
//! Bounds, and what happens at them:
//! - The writer's queue holds at most [`QUEUE_BOUND`] entries, outcomes' reserved places
//!   included, and [`QUEUE_BLOB_BYTES`] of blobs: a producer then waits; an outcome filling its
//!   reserved place never waits.
//! - A batch holds at most a line's worth of bytes, 1 MiB, or a single entry; one is written and
//!   synced at a time.
//! - A segment rolls at [`ROLL_BYTES`], 8 MiB, an option; a reader reads at most
//!   [`MAX_SEGMENT_BYTES`] of a segment's file.
//! - A segment's header carries the seqs still open and the commands of the last 24 hours. When
//!   they pass a line's 1 MiB, it keeps the most recent commands that fit and says so
//!   (`commands_cut`), and [`Writer::open`] reads the others back from the segments before. When
//!   the open seqs alone pass it, about 100,000 of them for seqs below a billion, the roll is
//!   refused before anything is written (`session-header-too-large`) and the writer stops: a
//!   session holds at most that many calls, intents, requests and questions without their answer.
//!
//! Limits, stated plainly:
//! - On Windows a folder cannot be synced, so a new segment's or blob's entry in its folder rests
//!   on NTFS's journal (`pluto_platform::durable`).
//! - Segments are not compressed yet: `.jsonl.zst` comes at Stage 3, with its reader.
//! - Until compaction exists, the context runs from seq 1, so [`Writer::open`] reads the whole
//!   log (docs/debt.md); and a follower's [`Reader::read`] reads its starting segment whole, so a
//!   follower that reads often from near the head rescans up to 8 MiB each time.
//! - The last segment's header is written by a durable write; if damage from outside breaks it,
//!   [`Writer::open`] refuses the log (`log-header-malformed`). A sealed segment's broken header
//!   reads as damage, which the owner may acknowledge.
//! - A redaction in a segment sealed after a tear must keep the line's length (see
//!   [`Writer::redact`]).
//! - Every call blocks its thread: the writer's own thread does the writing, but an async caller
//!   runs `create`, `open`, `close`, `redact`, [`Ticket::wait`] and the [`Reader`]'s calls on its
//!   blocking pool (docs/adr/0058-tokio-at-the-edges-a-pure-core.md).
#![deny(missing_docs, unsafe_code, clippy::expect_used)]

mod error;
#[cfg(feature = "fault-hooks")]
pub mod faults;
mod folder;
mod log;
mod queue;
mod read;
mod redact;
mod repair;
mod resume;
mod writer;

use std::path::{Path, PathBuf};

use pluto_base::id::SessionId;

pub use error::{
    BLOB_DAMAGED, ENTRY_INVALID, ENTRY_NOT_FOUND, ENTRY_UNKNOWN, HEADER_TOO_LARGE, IO_FAILED,
    LOG_EXISTS, LOG_MISSING, LOG_READ_ONLY, NOT_NATIVE, REDACTION_INVALID, REDACTION_REFUSED,
    SessionError, WRITER_CLOSED, WRITER_PANICKED, WRITER_STOPPED,
};
pub use folder::Segment;
pub use queue::{QUEUE_BLOB_BYTES, QUEUE_BOUND};
pub use read::{DamageRange, Entries, MAX_SEGMENT_BYTES, ReadItem, Reader, SegmentFile};
pub use redact::{Redacted, RedactionBackup, RedactionDone, confirm_redaction, redaction_backups};
pub use resume::COMMANDS_KEPT_MS;
pub use writer::{Durable, Options, OutcomeSlot, Pending, ROLL_BYTES, Recovered, Ticket, Writer};

/// The folder of `session` in the data root `data_root`: `sessions/<session id>/`.
pub fn session_folder(data_root: &Path, session: SessionId) -> PathBuf {
    folder::Folder::new(data_root, session).root().to_owned()
}
