//! Converts a Stage 1 recording of Claude Code into a session log
//! (docs/adr/0025-agents-sessions-recorded-and-replayed.md): `pluto_engine::convert` driving this
//! crate's [`Mapper`], whose client's answers are the recording's, never a person's.

use pluto_engine::convert::{ConvertError, Converted, Protocol};
use pluto_log::kinds::Answerer;

use crate::ENGINE;
use crate::map::Mapper;

/// Claude Code's `stream-json`, as Stage 1 recorded it.
pub const PROTOCOL: Protocol = Protocol {
    speaker: "Claude Code",
    name: "claude-stream-json",
    engine: engine_name,
};

/// The engine is Claude Code whatever the recording names its agent.
fn engine_name(_agent: &str) -> String {
    ENGINE.to_owned()
}

/// Converts the recording `bytes` hold.
pub fn convert(bytes: &[u8]) -> Result<Converted, ConvertError> {
    pluto_engine::convert::convert(bytes, &PROTOCOL, Mapper::new(Answerer::Recording))
}
