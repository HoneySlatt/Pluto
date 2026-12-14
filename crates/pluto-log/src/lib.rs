//! The session log's format, pure (docs/adr/0076-the-session-logs-format.md).
//!
//! A session's log is its truth (docs/adr/0033-one-pluto-agent-process-per-session.md): a
//! numbered series of segment files, each a header line then one entry per line, in JSON with a
//! CRC-32C at the end of each line. This crate holds the format and nothing else: it reads no file
//! and no clock (docs/adr/0057-the-new-foundations-crates-in-five-checked-layers.md);
//! `pluto-session` writes and reads the files.
//!
//! - [`line`]: one line and its checksum; [`crc`] the checksum itself.
//! - [`entry`]: the envelope every entry shares, and its body by kind; [`kinds`] each kind's body.
//! - [`header`]: a segment's first line: its versions, where a torn segment before it ended, the
//!   resume point.
//! - [`scan`]: a segment's bytes read into its header, its entries, the damage among them and how
//!   it ends.
//! - [`content`]: digests, and text and JSON held inline or as a blob; [`json`]: how JSON is
//!   written in a line.
//! - [`view`]: the thread as a person reads it, and the context a model receives; the projection
//!   into Stage 1's reference format lives with the engines (`pluto_engine::reference`).
#![deny(missing_docs, unsafe_code, clippy::expect_used)]

pub mod content;
pub mod crc;
pub mod entry;
#[cfg(feature = "fuzzing")]
pub mod fuzzing;
pub mod header;
pub mod json;
pub mod kinds;
pub mod line;
pub mod scan;
pub mod view;

use pluto_base::error::{ErrorClass, ErrorCode};

/// A log written by a newer Pluto, whose envelope this one cannot read.
pub const VERSION_NEWER: ErrorCode = ErrorCode::new(
    "log-version-newer",
    ErrorClass::PersonMustAct,
    "{path} was written by a newer Pluto (format version {version}, readable from version {readable_by}): update Pluto to read it",
);

/// Entries that are damaged, or missing from the sequence: `ranges` names each range of seqs, such
/// as `5 to 5, 9 to 12`.
pub const ENTRY_DAMAGED: ErrorCode = ErrorCode::new(
    "log-entry-damaged",
    ErrorClass::PersonMustAct,
    "the log of session {session} is damaged at entries {ranges}: it is shown, but not resumed until each range is acknowledged",
);

/// A segment whose first line is not a header.
pub const HEADER_MALFORMED: ErrorCode = ErrorCode::new(
    "log-header-malformed",
    ErrorClass::Outside,
    "{path} does not start with a session log's header",
);

/// An entry whose line would pass the longest a line may be.
pub const ENTRY_TOO_LARGE: ErrorCode = ErrorCode::new(
    "log-entry-too-large",
    ErrorClass::Defect,
    "an entry of kind {kind} would take more than a line's 1 MiB: its long content should have been a blob",
);
