//! Replays fuzz/regressions/convert_acp/, the recordings kept from fuzzing the ACP converter, with
//! the check of its target, fuzz/fuzz_targets/convert_acp.rs
//! (docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md).

use std::path::Path;

use pluto_engine_acp::convert::PROTOCOL;
use pluto_engine_acp::map::Mapper;
use pluto_log::kinds::Answerer;

#[test]
fn every_kept_recording_passes_the_targets_check() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/regressions/convert_acp");
    let mut count = 0;
    for entry in
        std::fs::read_dir(&folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
    {
        let data = std::fs::read(entry.unwrap().path()).unwrap();
        pluto_engine::fuzzing::conversion(&data, &PROTOCOL, Mapper::new(Answerer::Recording));
        count += 1;
    }
    assert!(count > 0, "{} holds no input", folder.display());
}
