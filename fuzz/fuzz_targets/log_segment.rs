//! A segment of a session's log, read from the disk (docs/adr/0076-the-session-logs-format.md,
//! docs/adr/0085-a-torn-tail-is-a-last-line-never-finished.md): its scan never panics, a torn tail
//! lies inside the bytes, and the bytes before it scan whole. pluto-log's
//! tests/fuzz_regressions.rs replays fuzz/regressions/log_segment/ with the same check,
//! `pluto_log::fuzzing::segment`.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| pluto_log::fuzzing::segment(data));
