# 0053. The frozen code in a workspace of its own, under `frozen/`

- Status: Accepted; supersedes in part [0048](0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md) (where the fuzzing targets live, and what they share)
- Date: 2026-12-13

## Context

Until M2.0a, one Cargo workspace at the repository's root held everything: the frozen egui client
(the root package `pluto`, about 100,000 lines), the frozen shared core `pluto-core`, the Android
app's Rust core `pluto-ffi` and its `uniffi-bindgen`, and Stage 1's four tools
(`pluto-fake-model`, `pluto-input`, `pluto-measure`, `pluto-recording`). The frozen crates leave
at Stage 5 ([ADR-0038](0038-a-new-foundation-beside-the-fork.md)); the tools serve Stage 2's
bench.

So every check built eframe, every crate shared one lock file and one `cargo deny` policy, and the
frozen code's exceptions (chrono, unmaintained; bincode, ttf-parser, rustybuzz and zbus through
egui's graph) covered any new crate too. A newcomer opening the repository landed on frozen code.

One constraint shapes the split. `pluto-recording`'s recordings carry a stamp that only a replay
through the fork can write again ([ADR-0025](0025-agents-sessions-recorded-and-replayed.md)). It
covers the crate's manifest, its source, `scripts/fork-replay.sh` and the crate's resolved
dependencies, which the script reads with `cargo tree` from the root. Since 2026-12-12 the fork is
out of reach ([`debt.md`](../debt.md#waits-for-the-owners-desktop)): the crate cannot move, its
manifest and source cannot change, and its dependencies keep their versions.

## Decision

**The frozen code moves to `frozen/`, a workspace of its own.** `frozen/Cargo.toml` is the egui
client's package and the workspace, as the root's was; beside it are its own `Cargo.lock` (today's
versions, unchanged), its own `deny.toml` (today's policy and exceptions), `src/`, `tests/`,
`examples/`, `crates/` (`pluto-core`, `pluto-ffi`, `uniffi-bindgen`) and `fuzz/`. At Stage 5,
`frozen/` is deleted whole.

**The root is the new foundation's workspace.** A virtual manifest whose members are the crates in
`crates/`: today Stage 1's four tools, which stay where they are, and from M2.0b the new crates.
Its `deny.toml` holds no exception of the frozen code's, and refuses eframe, egui, chrono and the
frozen crates in its graph.

**What outlives the frozen code stays at the root**: `android/`, which reaches the new foundation
at Stage 5 (ADR-0038), and `assets/`, which the uwui client reuses.

**One `target/` folder for both.** The root's `.cargo/config.toml` sets it, so cargo uses it from
any folder; the egui client's binary stays at `target/release/pluto`, where the owner's launcher
starts it, and CI caches one folder.

**The direction is checked.** `scripts/dependency-direction.py` reads `cargo metadata` and fails
when a root crate depends on a path crate outside `crates/` (cargo would make a frozen crate a
member of the root's workspace, since it lies in its folder), or on a crate of a higher layer, or
when a root crate is missing from its table, `dependency-direction.toml`. Layers are listed lowest first; a crate depends only on crates of its
own layer or a lower one. M2.0b fills the table with the new crates. `cargo deny`'s `wrappers`
name, beside it, the one crate through which a third-party crate may enter (as Codex does for
`reqwest`); entries come with the crates that wrap them.

**Fuzzing.** The frozen code's targets live in `frozen/fuzz/` and keep ADR-0048's rules, with
`pluto_core::fuzzing`'s helpers. The new foundation never depends on them: where its targets live
and what they share is set with its first reader of outside input, at M2.0c. The rest of ADR-0048
holds for both.

## Alternatives considered

- **The frozen code at the root, the new foundation in a subfolder**: almost nothing moves today.
  But a newcomer lands on frozen code, and Stage 5 moves everything again.
- **One workspace, the new crates as `default-members`**: the smallest change. But one lock file
  and one `deny` policy, so the frozen code's exceptions cover the new code, and `--workspace`
  still builds eframe.
- **A target folder for each workspace**: simpler to reason about, but the owner's launcher and
  CI's cache would change path, and a stale binary would stay where the launcher looks.

## Consequences

- About 230 files move with `git mv`; their history follows. Paths change in the scripts, CI,
  the Android build and the documents.
- Until the fork's next replay, the root's lock keeps `pluto-recording`'s dependencies at their
  versions, `serde_json` 1.0.154 under three advisories among them: a new crate cannot raise them
  before then ([`debt.md`](../debt.md#waits-for-the-owners-desktop)). The stamp's mechanism must
  be replaced before the fork stops at Stage 5, since no replay can rewrite it after that.
- A root binary named `pluto` would overwrite the egui client's in the shared `target/`: the new
  foundation names its crates and binaries otherwise until Stage 5, and the root's `deny.toml`
  refuses a crate named `pluto`.
- A path dependency across workspaces is legal for cargo: only the direction check refuses one.

## Validation and reconsideration

- `scripts/check.sh` runs the direction check; its tests build a workspace that breaks each rule
  and expect a failure.
- The root's checks never build eframe: `cargo tree` of the root workspace holds no `eframe`.
- A new decision would be proposed to the owner if the frozen code had to change much before
  Stage 5, or if a second consumer of `assets/` or `android/` needed another layout.
