//! The agents spoken to over ACP as engines
//! (docs/adr/0079-pluto-drives-the-vendors-agents-first.md).
//!
//! Today: [`map`], the mapping of an ACP agent's JSON-RPC traffic into the session log, pure, with
//! Grok's own extensions (`_x.ai/…`); and [`convert`], which turns a Stage 1 recording of that
//! traffic into a log whose origin is `converted` (docs/adr/0076-the-session-logs-format.md). Its
//! driver comes at Stage 3, for Antigravity
//! (docs/adr/0083-the-order-of-the-stages-from-stage-2.md).
#![deny(missing_docs, unsafe_code, clippy::expect_used)]

pub mod convert;
pub mod map;

use pluto_base::error::{ErrorClass, ErrorCode};

/// The prefix of an ACP agent's engine name in a log's `session.start`: `acp:grok`.
pub const ENGINE_PREFIX: &str = "acp:";

/// A frame on an ACP agent's pipe that is not JSON.
pub const FRAME_MALFORMED: ErrorCode = ErrorCode::new(
    "engine-acp-frame-malformed",
    ErrorClass::Outside,
    "a frame from {side} is not JSON: {reason}",
);

/// A response of the agent's to a prompt that cannot be read: its turn ends `failed`, with this
/// code, and the response is kept raw.
pub const RESPONSE_MALFORMED: ErrorCode = ErrorCode::new(
    "engine-acp-response-malformed",
    ErrorClass::Outside,
    "the agent's response to a prompt cannot be read: {reason}",
);
