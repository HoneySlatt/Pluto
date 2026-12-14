//! Claude Code as an engine (docs/adr/0079-pluto-drives-the-vendors-agents-first.md).
//!
//! Today: [`map`], the mapping of its `stream-json` traffic into the session log, pure; and
//! [`convert`], which turns a Stage 1 recording of that traffic into a log whose origin is
//! `converted` (docs/adr/0076-the-session-logs-format.md). Its driver comes at Stage 3
//! (docs/adr/0083-the-order-of-the-stages-from-stage-2.md).
#![deny(missing_docs, unsafe_code, clippy::expect_used)]

pub mod convert;
pub mod map;

use pluto_base::error::{ErrorClass, ErrorCode};

/// The engine's name in a log's `session.start`.
pub const ENGINE: &str = "claude";

/// A frame on Claude Code's pipe that is not JSON.
pub const FRAME_MALFORMED: ErrorCode = ErrorCode::new(
    "engine-claude-frame-malformed",
    ErrorClass::Outside,
    "a frame from {side} is not JSON: {reason}",
);
