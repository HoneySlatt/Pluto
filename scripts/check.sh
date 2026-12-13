#!/usr/bin/env bash
# Every automated check of the definition of done, in one command; CI runs it unchanged
# (.github/workflows/ci.yml, docs/adr/0012-the-checks-and-ci.md). Run it in `nix develop`, which
# provides the toolchain, cargo-deny and lychee:
#
# - formatting, then clippy with warnings as errors, over the whole workspace: the desktop client,
#   pluto-core, the Android app's Rust core pluto-ffi and its uniffi-bindgen, and Stage 1's tools
#   (pluto-fake-model, pluto-input, pluto-measure, pluto-recording);
# - the workspace's tests; those that need a systemd user manager only where one answers, said
#   skipped otherwise (as on CI's runner);
# - the dependencies: their licenses, the advisories against them and where they come from
#   (cargo deny, policy in deny.toml; it fetches the advisory database, so it needs the network),
#   the workspace's and the fuzzing targets' in fuzz/;
# - the links between the Markdown files that git tracks or has been told to add, and their
#   anchors, offline (lychee);
# - the ADRs' index, which docs/adr/README.md must hold as the ADRs' own statuses give it, and
#   the changelog's fragments' names and form (scripts/adr-index.py, scripts/changelog.py), and
#   those scripts' own tests (scripts/test_*.py);
# - the recordings of agents' sessions: their stamp still matches what a replay reads
#   (scripts/fork-replay.sh --check-stamp, whose head lists it); the crate's own tests read, scan
#   and replay each recording;
# - the rivals' bench's validity checks, on made-up runs (scripts/rivals/test-validity.sh).
#
# With --apk, in `nix develop .#mobile`, the Android app's Kotlin unit tests and its build too; CI
# runs it so when what the app is built from changes, and weekly
# (.github/workflows/android.yml, docs/adr/0049-the-android-app-checked-in-ci.md).
#
# With --fork, on the owner's machine only, first every recording replayed through the fork's own
# adapters, which writes the stamp (scripts/fork-replay.sh; PLUTO_FORK names the fork, by default
# ~/Projects/pluto-server); CI cannot reach the fork
# (docs/adr/0025-agents-sessions-recorded-and-replayed.md).
set -euo pipefail
cd "$(dirname "$0")/.."

apk=false
fork=false
for option in "$@"; do
  case "$option" in
    --apk) apk=true ;;
    --fork) fork=true ;;
    *)
      echo "usage: scripts/check.sh [--apk] [--fork]" >&2
      exit 2
      ;;
  esac
done

step() { printf '\n== %s\n' "$1"; }

if $fork; then
  step "Recordings replayed through the fork"
  scripts/fork-replay.sh --fork "${PLUTO_FORK:-$HOME/Projects/pluto-server}"
fi

step "Formatting"
cargo fmt --all --check

step "Clippy, warnings as errors"
cargo clippy --workspace --all-targets --locked -- -D warnings

step "Tests"
cargo test --workspace --locked --quiet

# The tests ignored for needing a systemd user manager, which CI's runner lacks: run here when one
# answers, where they must pass; skipped, and said so, when none does.
step "Tests that need a systemd user manager"
if systemd-run --user --scope --quiet -- true 2>/dev/null; then
  cargo test --locked --quiet -p pluto-measure --test runs -- --ignored
else
  echo "skipped: no systemd user manager answers here (as on CI's runner)"
fi

step "Dependencies (licenses, advisories, sources)"
cargo deny --locked check --hide-inclusion-graph
# The fuzzing targets' own lock (docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md).
cargo deny --locked --manifest-path fuzz/Cargo.toml check --hide-inclusion-graph

step "Links between documents"
mapfile -d '' markdown < <(git ls-files -z --cached -- '*.md')
lychee --offline --include-fragments --no-progress "${markdown[@]}"

step "ADRs' index and changelog fragments"
python3 -I scripts/adr-index.py
python3 -I scripts/changelog.py
# The tests of the scripts that check the documents.
python3 -I -B -m unittest discover --start-directory scripts --pattern "test_*.py"

step "Recordings' stamp"
scripts/fork-replay.sh --check-stamp

step "The rivals' bench's validity checks"
scripts/rivals/test-validity.sh

if $apk; then
  step "Android unit tests"
  (cd android && gradle --no-daemon --quiet testDebugUnitTest)

  step "Android build"
  scripts/android-apk.sh
fi

step "All checks passed"
