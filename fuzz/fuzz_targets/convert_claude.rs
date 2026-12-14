//! A recording of Claude Code's traffic, converted into a session log
//! (docs/adr/0025-agents-sessions-recorded-and-replayed.md): the conversion never panics, and
//! every entry it makes is written as a line that reads back the same.
//! pluto-engine-claude's tests/fuzz_regressions.rs replays fuzz/regressions/convert_claude/ with
//! the same check, `pluto_engine::fuzzing::conversion`.
#![no_main]

use pluto_engine_claude::convert::PROTOCOL;
use pluto_engine_claude::map::Mapper;
use pluto_log::kinds::Answerer;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    pluto_engine::fuzzing::conversion(data, &PROTOCOL, Mapper::new(Answerer::Recording));
});
