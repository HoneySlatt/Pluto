//! One line of a session's log, read from the disk (docs/adr/0076-the-session-logs-format.md): its
//! reader never panics, and an entry it accepts is written again as an entry that reads back the
//! same. pluto-log's tests/fuzz_regressions.rs replays fuzz/regressions/log_line/ with the same
//! check.
#![no_main]

use pluto_log::entry::{read_line, EncodeFault};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    if let Ok((entry, _)) = read_line(data) {
        match entry.encode() {
            Ok(line) => assert_eq!(read_line(&line.bytes).map(|(again, _)| again), Ok(entry)),
            // Escaping a few characters again may lengthen a line already near the limit.
            Err(fault) => assert_eq!(fault, EncodeFault::TooLong),
        }
    }
});
