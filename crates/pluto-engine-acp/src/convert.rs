//! Converts a Stage 1 recording of an ACP agent into a session log
//! (docs/adr/0025-agents-sessions-recorded-and-replayed.md): `pluto_engine::convert` driving this
//! crate's [`Mapper`], whose client's answers are the recording's, never a person's.

use pluto_engine::convert::{ConvertError, Converted, Protocol};
use pluto_log::kinds::Answerer;

use crate::ENGINE_PREFIX;
use crate::map::Mapper;

/// ACP's JSON-RPC, as Stage 1 recorded it.
pub const PROTOCOL: Protocol = Protocol {
    speaker: "an ACP agent",
    name: "acp-json-rpc",
    engine: engine_name,
};

/// The engine is `acp:<agent>`, such as `acp:grok`.
fn engine_name(agent: &str) -> String {
    format!("{ENGINE_PREFIX}{agent}")
}

/// Converts the recording `bytes` hold.
pub fn convert(bytes: &[u8]) -> Result<Converted, ConvertError> {
    pluto_engine::convert::convert(bytes, &PROTOCOL, Mapper::new(Answerer::Recording))
}
