//! The data root's layout file, read from the disk (docs/adr/0063-plutos-name-and-its-data-folders.md):
//! its parser never panics, and what it accepts is the encoding of the version it reads.
//! pluto-platform's tests/fuzz_regressions.rs replays fuzz/regressions/layout/ with the same check.
#![no_main]

use pluto_platform::layout;

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    if let Some(version) = layout::parse(data) {
        assert_eq!(layout::encode(version), data);
    }
});
