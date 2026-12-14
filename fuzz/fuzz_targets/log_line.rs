//! One line of a session's log, read from the disk (docs/adr/0076-the-session-logs-format.md): its
//! reader never panics, and an entry it accepts, as given or sealed with its own checksum, is
//! written again as an entry that reads back the same. pluto-log's tests/fuzz_regressions.rs
//! replays fuzz/regressions/log_line/ with the same check, `pluto_log::fuzzing::line`.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| pluto_log::fuzzing::line(data));
