//! Replays fuzz/regressions/id/, the inputs kept from fuzzing the id's parser, with the check of
//! its target, fuzz/fuzz_targets/id.rs (docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md).

use std::path::Path;

use pluto_base::id::SessionId;

#[test]
fn every_kept_input_passes_the_targets_check() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/regressions/id");
    let mut replayed = 0;
    for entry in std::fs::read_dir(&folder).unwrap() {
        let data = std::fs::read(entry.unwrap().path()).unwrap();
        if let Ok(text) = std::str::from_utf8(&data)
            && let Ok(id) = SessionId::parse(text)
        {
            assert_eq!(id.to_string(), text);
        }
        replayed += 1;
    }
    assert!(replayed > 0, "{} holds no input", folder.display());
}
