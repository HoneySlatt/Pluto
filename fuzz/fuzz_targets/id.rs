//! An id's parser, which reads ids from outside (docs/adr/0064-identifiers-uuid-v7.md): it never
//! panics, and what it accepts is written back as it was read. pluto-base's
//! tests/fuzz_regressions.rs replays fuzz/regressions/id/ with the same check.
#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data)
        && let Ok(id) = pluto_base::id::SessionId::parse(text)
    {
        assert_eq!(id.to_string(), text);
    }
});
