//! Replays fuzz/regressions/log_line/ and fuzz/regressions/log_segment/, the inputs kept from
//! fuzzing the log's readers, with the checks of their targets, fuzz/fuzz_targets/log_line.rs and
//! log_segment.rs (docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md).

use std::path::Path;

fn inputs(target: &str) -> Vec<Vec<u8>> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fuzz/regressions")
        .join(target);
    let inputs: Vec<Vec<u8>> = std::fs::read_dir(&folder)
        .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
        .map(|entry| {
            std::fs::read(entry.map(|entry| entry.path()).unwrap_or_default()).unwrap_or_default()
        })
        .collect();
    assert!(!inputs.is_empty(), "{} holds no input", folder.display());
    inputs
}

#[test]
fn every_kept_line_passes_the_targets_check() {
    for data in inputs("log_line") {
        pluto_log::fuzzing::line(&data);
    }
}

#[test]
fn every_kept_segment_passes_the_targets_check() {
    for data in inputs("log_segment") {
        pluto_log::fuzzing::segment(&data);
    }
}
