//! Replays fuzz/regressions/layout/, the inputs kept from fuzzing the layout file's parser, with
//! the check of its target, fuzz/fuzz_targets/layout.rs
//! (docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md).

use std::path::Path;

use pluto_platform::layout;

#[test]
fn every_kept_input_passes_the_targets_check() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/regressions/layout");
    let mut replayed = 0;
    for entry in std::fs::read_dir(&folder).unwrap() {
        let data = std::fs::read(entry.unwrap().path()).unwrap();
        if let Some(version) = layout::parse(&data) {
            assert_eq!(layout::encode(version), data);
        }
        replayed += 1;
    }
    assert!(replayed > 0, "{} holds no input", folder.display());
}
