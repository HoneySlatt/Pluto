//! A recording of an ACP agent's traffic, converted into a session log
//! (docs/adr/0025-agents-sessions-recorded-and-replayed.md): the conversion never panics, and
//! every entry it makes is written as a line that reads back the same.
//! pluto-engine-acp's tests/fuzz_regressions.rs replays fuzz/regressions/convert_acp/ with the
//! same check, `pluto_engine::fuzzing::conversion`.
#![no_main]

use pluto_engine_acp::convert::PROTOCOL;
use pluto_engine_acp::map::Mapper;
use pluto_log::kinds::Answerer;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    pluto_engine::fuzzing::conversion(data, &PROTOCOL, Mapper::new(Answerer::Recording));
});
