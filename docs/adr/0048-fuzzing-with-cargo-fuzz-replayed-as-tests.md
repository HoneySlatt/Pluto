# 0048. Fuzzing with cargo-fuzz, what it finds replayed as tests

- Status: Accepted; superseded in part by [0053](0053-the-frozen-code-in-a-workspace-of-its-own.md) (where the fuzzing targets live, and what they share)
- Date: 2026-12-12

## Context

M1.7 fuzzes the egui client's text functions: the functions that slice, parse and transform text
from agents, servers and the owner's clipboard. Stage 1's audit wrote a fuzz module for about 70
of them that never ran, its build having filled the disk
([audit](../audits/2026-11-18-stage-1.md)). M2.0 then asks every reader of outside input in the
new foundation to be fuzzed: the session log, the protocol, the CLIs' output. The project had
chosen no fuzzing tool. The checks run on stable Rust 1.100, in `scripts/check.sh` and in CI.

## Decision

**Fuzzing uses cargo-fuzz, on libFuzzer.** It mutates inputs guided by the code each one reaches,
which finds deep cases that random inputs miss, and it is the common tool of the Rust ecosystem.
Its targets live in `fuzz/`, a crate outside the workspace with its own lock file, built by a
nightly toolchain pinned in the flake's `fuzz` shell (`nix develop .#fuzz`). The stable shells
and the workspace's builds never see the nightly toolchain or `libfuzzer-sys`.

**A fuzzing run is bounded and done by hand.** `scripts/fuzz.sh` runs each target for a time and
under a memory cap given on its command line; nothing fuzzes in CI or in `scripts/check.sh`.

**What fuzzing finds is replayed on stable.** Each input that made a target fail is kept,
minimised, under `fuzz/regressions/<target>/`, with a few seeds of each kind of input. A test in
the fuzzed crate feeds every one of them to the same entry point as the target, so
`scripts/check.sh` and CI keep each finding fixed without the nightly toolchain. The corpus a run
grows is not committed.

**A fuzzed crate exposes its entry points only to fuzzing and tests.** Its `fuzzing` module,
compiled under a `fuzzing` feature that only `fuzz/` turns on, and in the crate's tests, holds
one entry point per target. A function private to its module is reached through a `fuzz`
function of that module, compiled the same way. No function becomes public for the sake of
fuzzing. `pluto_core::fuzzing` holds what every fuzzed crate shares: reading the fuzzer's bytes
as arguments, and the replay. A feature rather than the `cfg(fuzzing)` cargo-fuzz sets, so that
the client's tests can turn on the core's helpers through a dev-dependency.

## Alternatives considered

- **proptest**: random inputs in ordinary tests, on stable, run in CI at each commit. Its inputs
  are not guided by coverage, so it finds less in parsers, and it is a dependency of every
  fuzzed crate.
- **A generator written in the tests**: no dependency, but the weakest search, and redone for
  the new foundation.
- **bolero or AFL**: bolero wraps several engines behind more dependencies; AFL brings its own
  toolchain and compiler wrappers. Neither is needed while libFuzzer serves.

## Consequences

- A nightly toolchain enters the flake, in its own shell only, pinned to a date like the stable
  one is to a version.
- `fuzz/`'s dependencies are checked by `cargo deny` as the workspace's are. `libfuzzer-sys`
  holds LLVM's libFuzzer, under NCSA beside MIT OR Apache-2.0: a permissive license, allowed in
  `deny.toml` for that crate alone, which no program of Pluto's ships.
- A fuzz build instruments the whole client, eframe included: it is large, and a run checks the
  disk's free space first.
- Findings stay fixed in CI, but new findings come only when someone fuzzes. A scheduled fuzzing
  job in CI is left for later.
- M2.0's new crates fuzz their readers of outside input the same way.

## Validation and reconsideration

A target must find a defect planted for the check, and the replay test must fail when a
regression input meets the defect it found. Reconsider if cargo-fuzz stops being maintained, if
a stable fuzzing engine of the same strength appears, or if the nightly toolchain's cost to the
flake outgrows what the fuzzing finds.
