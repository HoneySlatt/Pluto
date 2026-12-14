//! The engines' contract, shared by every engine
//! (docs/adr/0079-pluto-drives-the-vendors-agents-first.md): commands in, log entries out.
//!
//! An engine's crate maps its vendor's traffic into the session log
//! (docs/adr/0076-the-session-logs-format.md). This crate holds what every such mapping shares,
//! and nothing of any one vendor's:
//! - [`map`]: a frame of the traffic, the entries a mapper makes of it and what became of it, the
//!   [`map::Mapper`] trait every engine's mapper implements, and the helpers they share;
//! - [`convert`]: a Stage 1 recording (docs/adr/0025-agents-sessions-recorded-and-replayed.md)
//!   read and driven through an engine's mapper, into a log whose origin is `converted`.
//!
//! It is pure: it reads no file and no clock
//! (docs/adr/0057-the-new-foundations-crates-in-five-checked-layers.md).
#![deny(missing_docs, unsafe_code, clippy::expect_used)]

pub mod convert;
pub mod map;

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
