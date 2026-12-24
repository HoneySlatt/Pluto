//! Every committed recording, in CI: it reads at its version, the scan finds nothing in it or in
//! its reference, and it replays with a client other than the fork's
//! (docs/adr/0025-agents-sessions-recorded-and-replayed.md). The harness's synthetic recordings
//! pass the same checks, and so does one of an ACP agent, written here; they have no reference,
//! since a reference comes from a live run.

#![expect(
    clippy::unwrap_used,
    reason = "a test's helpers stop it on a failed step; clippy.toml's allowance reaches only tests"
)]

mod support;

use std::path::{Path, PathBuf};

use pluto_recording::{format, replay, scan};

fn recordings_in(folder: &str) -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(folder);
    let mut found = Vec::new();
    for agent in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        if !agent.path().is_dir() {
            continue;
        }
        for file in std::fs::read_dir(agent.path()).unwrap().flatten() {
            let path = file.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "jsonl")
            {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn check_recording(path: &Path) {
    let text = std::fs::read_to_string(path).unwrap();
    check(&path.display().to_string(), &text);
}

fn check(name: &str, text: &str) {
    let recording = format::read(text).unwrap_or_else(|error| panic!("{name}: {error}"));
    let findings = scan::recording(&recording);
    assert!(findings.is_empty(), "{name}: {findings:?}");
    replay::with_another_client(&recording).unwrap_or_else(|error| panic!("{name}: {error}"));
}

#[test]
fn every_recording_reads_scans_clean_and_replays_with_another_client() {
    for path in recordings_in("recordings") {
        check_recording(&path);
        let reference = path.with_extension("thread.json");
        let text = std::fs::read_to_string(&reference)
            .unwrap_or_else(|error| panic!("{}: {error}", reference.display()));
        let value = serde_json::from_str(&text).unwrap();
        let findings = scan::document(&value);
        assert!(findings.is_empty(), "{}: {findings:?}", reference.display());
    }
}

#[test]
fn every_synthetic_recording_passes_the_same_checks() {
    let synthetic = recordings_in("fork-harness/synthetic");
    assert_eq!(synthetic.len(), 5, "the harness's scenarios, for Claude");
    for path in synthetic {
        check_recording(&path);
    }
}

/// Grok's recordings live beside the archived driver that replays them. One of them is a real
/// session: a detector added to the scan must read it too.
#[test]
fn the_acp_drivers_recordings_pass_the_same_checks() {
    let mut paths = recordings_in("../pluto-engine-acp/tests/recorded");
    assert_eq!(paths.len(), 1, "Grok's real session");
    let reference = std::fs::read_to_string(paths[0].with_extension("thread.json")).unwrap();
    let findings = scan::document(&serde_json::from_str(&reference).unwrap());
    assert!(findings.is_empty(), "its reference: {findings:?}");
    paths.extend(
        recordings_in("../pluto-engine-acp/tests/synthetic")
            .into_iter()
            .filter(|path| path.parent().is_some_and(|agent| agent.ends_with("grok"))),
    );
    assert_eq!(paths.len(), 7, "and its scenarios");
    for path in paths {
        check_recording(&path);
    }
}

#[test]
fn an_acp_recording_passes_the_same_checks() {
    check("the ACP recording", support::ACP);
}
