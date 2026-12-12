#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| pluto_core::fuzzing::core_http(data));
