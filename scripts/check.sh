#!/usr/bin/env bash
# Every automated check of the definition of done, in one command; CI runs it unchanged
# (.github/workflows/ci.yml, docs/adr/0056-the-checks-and-ci.md). Run it in `nix develop`, which
# provides the toolchain, cargo-deny and lychee. The repository holds two workspaces
# (docs/adr/0053-the-frozen-code-in-a-workspace-of-its-own.md), checked in turn:
#
# - the root workspace, the new foundation's, today Stage 1's tools (pluto-fake-model, pluto-input,
#   pluto-measure, pluto-recording), which never builds eframe: formatting; clippy with warnings
#   as errors; the tests, those that need a systemd user manager only where one answers (GitHub's
#   runner does), said skipped otherwise; the dependencies' licenses, advisories and sources
#   (cargo deny, policy in deny.toml; it fetches the advisory database, so it needs the network);
#   the direction of its dependencies (scripts/dependency-direction.py, table in
#   dependency-direction.toml);
# - the frozen workspace, frozen/: the desktop client, pluto-core, the Android app's Rust core
#   pluto-ffi and its uniffi-bindgen: formatting, clippy, tests, and the dependencies of the
#   workspace and of its fuzzing targets in frozen/fuzz/ (policy in frozen/deny.toml);
# - the links between the Markdown files that git tracks or has been told to add, and their
#   anchors, offline (lychee);
# - the ADRs' index, which docs/adr/README.md must hold as the ADRs' own statuses give it, and
#   the changelog's fragments' names and form (scripts/adr-index.py, scripts/changelog.py), and
#   the scripts' own tests (scripts/test_*.py);
# - the recordings of agents' sessions: their stamp still matches what a replay reads
#   (scripts/fork-replay.sh --check-stamp, whose head lists it); the crate's own tests read, scan
#   and replay each recording;
# - the rivals' bench's validity checks, on made-up runs (scripts/rivals/test-validity.sh).
#
# With --apk, in `nix develop .#mobile`, the Android app's Kotlin unit tests and its build too; CI
# runs it so when what the app is built from changes, and weekly
# (.github/workflows/android.yml, docs/adr/0056-the-checks-and-ci.md).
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

step "Root workspace: formatting"
cargo fmt --all --check

step "Root workspace: clippy, warnings as errors"
cargo clippy --workspace --all-targets --locked -- -D warnings

step "Root workspace: tests"
cargo test --workspace --locked --quiet

# The tests ignored for needing a systemd user manager: run when one answers, as on GitHub's runner,
# where they must pass; skipped, and said so, when none does.
step "Root workspace: tests that need a systemd user manager"
if systemd-run --user --scope --quiet -- true 2>/dev/null; then
  cargo test --locked --quiet -p pluto-measure --test runs -- --ignored
else
  echo "skipped: no systemd user manager answers here"
fi

step "Root workspace: dependencies (licenses, advisories, sources)"
cargo deny --locked --config deny.toml check --hide-inclusion-graph

step "Root workspace: the direction of dependencies"
python3 -I scripts/dependency-direction.py

frozen=frozen/Cargo.toml

step "Frozen workspace: formatting"
cargo fmt --manifest-path "$frozen" --all --check

step "Frozen workspace: clippy, warnings as errors"
cargo clippy --manifest-path "$frozen" --workspace --all-targets --locked -- -D warnings

step "Frozen workspace: tests"
cargo test --manifest-path "$frozen" --workspace --locked --quiet

step "Frozen workspace: dependencies (licenses, advisories, sources)"
# --workspace: frozen/Cargo.toml is also the client's package, which would otherwise be the graph's
# only root, leaving out pluto-ffi and uniffi-bindgen.
cargo deny --locked --config frozen/deny.toml --manifest-path "$frozen" --workspace check \
  --hide-inclusion-graph
# The fuzzing targets' own lock (docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md).
cargo deny --locked --config frozen/deny.toml --manifest-path frozen/fuzz/Cargo.toml check \
  --hide-inclusion-graph

step "Links between documents"
mapfile -d '' markdown < <(git ls-files -z --cached -- '*.md')
lychee --offline --include-fragments --no-progress "${markdown[@]}"

step "ADRs' index and changelog fragments"
python3 -I scripts/adr-index.py
python3 -I scripts/changelog.py
# The tests of the scripts that check the repository.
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
