//! The engines' contract, shared by every engine
//! (docs/adr/0079-pluto-drives-the-vendors-agents-first.md): commands in, log entries out.
//!
//! An engine's crate maps its vendor's traffic into the session log
//! (docs/adr/0076-the-session-logs-format.md). This crate holds what every such mapping shares,
//! and nothing of any one vendor's:
//! - [`map`]: a frame of the traffic, the entries a mapper makes of it and what became of it, the
//!   [`map::Mapper`] trait every engine's mapper implements, and the helpers they share;
//! - [`convert`]: a Stage 1 recording (docs/adr/0025-agents-sessions-recorded-and-replayed.md)
//!   read and driven through an engine's mapper, into a log whose origin is `converted`;
//! - [`reference`]: a log's thread projected into Stage 1's reference format, to check converted
//!   recordings against the references their live runs wrote.
//!
//! It is pure: it reads no file and no clock
//! (docs/adr/0057-the-new-foundations-crates-in-five-checked-layers.md).
#![deny(missing_docs, unsafe_code, clippy::expect_used)]

pub mod convert;
#[cfg(feature = "fuzzing")]
pub mod fuzzing;
pub mod map;
pub mod reference;

use pluto_base::error::{ErrorClass, ErrorCode};

/// A file the converter refuses whole: not a recording of the engine's protocol that it reads.
pub const RECORDING_REFUSED: ErrorCode = ErrorCode::new(
    "engine-recording-refused",
    ErrorClass::Outside,
    "the file is not a recording of {speaker} that this Pluto reads: {reason}",
);

/// A line of a recording that is not one of its records: written as an `error` entry, and the
/// conversion goes on.
pub const RECORDING_LINE_MALFORMED: ErrorCode = ErrorCode::new(
    "engine-recording-line-malformed",
    ErrorClass::Outside,
    "line {line} of the recording is not a record: {reason}",
);

/// An entry a mapper made that no line can hold, such as a tool's name of megabytes: written as
/// this `error` in its place, its frame kept raw beside it, so that a converted log is always
/// written whole.
pub const ENTRY_UNWRITABLE: ErrorCode = ErrorCode::new(
    "engine-entry-unwritable",
    ErrorClass::Outside,
    "an entry of kind {kind} made at line {line} of the recording cannot be written ({reason}): its frame is kept raw",
);

/// An entry a mapper made holding text or JSON inline past the blob threshold: the mapper's own
/// defect, never the input's, since a mapper makes long content a blob. Written as this `error`,
/// its frame kept raw, so that a release build still writes the log; a debug build, the tests and
/// the fuzzing stop on it.
pub const ENTRY_INLINE_TOO_LONG: ErrorCode = ErrorCode::new(
    "engine-entry-inline-too-long",
    ErrorClass::Defect,
    "the mapper made an entry of kind {kind} at line {line} of the recording holding long content inline, which only a blob may hold: its frame is kept raw",
);
