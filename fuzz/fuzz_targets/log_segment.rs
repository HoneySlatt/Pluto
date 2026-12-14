//! A segment of a session's log, read from the disk (docs/adr/0076-the-session-logs-format.md): its
//! scan never panics, a torn tail it finds lies inside the bytes, and the bytes before it scan
//! without a tear. pluto-log's tests/fuzz_regressions.rs replays fuzz/regressions/log_segment/
//! with the same check.
#![no_main]

use pluto_log::scan::{scan, End, Tail};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let _ = scan(data, End::Whole);
    let read = scan(data, End::MaybeTorn);
    if let Tail::Torn { valid_bytes } = read.tail {
        let valid = usize::try_from(valid_bytes).unwrap_or(usize::MAX);
        assert!(valid <= data.len());
        if read.header.is_ok() {
            assert!(matches!(scan(&data[..valid], End::Whole).tail, Tail::Clean { .. }));
        }
    }
});
