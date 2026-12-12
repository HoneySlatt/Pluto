#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| pluto::fuzzing::client_text(data));
