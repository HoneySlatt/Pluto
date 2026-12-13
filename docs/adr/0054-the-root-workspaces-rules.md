# 0054. The root workspace's rules: lints, toolchain, shared versions, and jiff for time

- Status: Accepted
- Date: 2026-12-13

## Context

The new foundation starts in the root workspace
([ADR-0053](0053-the-frozen-code-in-a-workspace-of-its-own.md)). Its crates are to be read and
changed by newcomers, run on five platforms ([ADR-0044](0044-five-platforms-at-going-public.md)),
and never crash on bad input. Until M2.0a nothing checked that: each crate set its own edition,
Rust version and license, no toolchain file let cargo build without Nix, and only
`unused_dependencies` was shared.

Cargo applies a workspace's `[workspace.lints]` to each member that writes
`[lints] workspace = true`, and refuses a member that adds its own entries beside it (checked with
cargo 1.99 on 2026-12-13). `pluto-recording` inherits the table, and its source and manifest cannot
change until the fork's next replay (ADR-0053): today it has two `expect` outside tests and
public items without documentation.

chrono, which the frozen code uses, is unmaintained since 2026-11-17
([RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543.html), which recommends jiff or
time). On 2026-12-13, jiff was at 1.1.1, stable since 1.0.0 of 2026-11-15, with time zones read from
the system's database and bundled on Windows, and RFC 9557's format; time was at 0.3.55, with no
named time zones without a third-party crate.

## Decision

**No `unwrap` and no `expect` outside tests.** Clippy's `unwrap_used` and `expect_used` are denied;
`clippy.toml` allows both in tests. Where an invariant guarantees a value, the code says so with
`#[expect(clippy::expect_used, reason = "…")]` on the narrowest item, so that every place that can
panic is explicit and found by a search. Clippy's allowance reaches only test functions and
`#[cfg(test)]` modules, not the helpers of an integration test's file: such a file that needs them
says so at its head, `#![expect(clippy::unwrap_used, reason = "…")]`.

**Public items are documented, and `unsafe` is refused unless declared.** `missing_docs` and
`unsafe_code` are denied; a crate or module that needs `unsafe` allows it with its reason, and each
block keeps its `// SAFETY:` comment, which `clippy::undocumented_unsafe_blocks` requires.

**In two steps, because of the stamp.** The workspace's table holds today what every member
passes: `unused_dependencies`, `unwrap_used` and `undocumented_unsafe_blocks`. Until the fork's
next replay, every other crate declares the rest at its root:
`#![deny(missing_docs, unsafe_code, clippy::expect_used)]`. At that replay, `pluto-recording` is
brought to the rules, the rest moves into the table, and the crate-level lines go.

**One toolchain file.** `rust-toolchain.toml` pins the exact Rust version, with rustfmt and clippy.
The flake reads its version, so one place holds it; rustup reads it where Nix does not run
(Windows, macOS, a contributor without Nix).

**Shared versions and fields.** `[workspace.package]` holds the edition, the Rust version, the
license (MIT OR Apache-2.0) and `publish = false`; `[workspace.dependencies]` holds each
dependency used by two crates or more, at a version no lower than the one locked. Members inherit
them; `pluto-recording` keeps its own until the replay.

**Line endings are LF.** `.gitattributes` fixes them, so that a checkout on Windows matches Linux.

**jiff for dates and times.** The first crate that needs them adds it. Formats and the protocol
carry a time type of Pluto's own; jiff stays behind it, so that changing it never touches a
persisted format.

## Alternatives considered

- **`expect` allowed with a message**: the usual Rust practice and lighter to write. But nothing
  checks the message, and the places that can panic blend into the code.
- **Each lint at each crate's root from the start**: no step to come. But a crate-level attribute
  covers one target only, not `src/bin/` or examples, and a new crate that forgets it fails open.
- **No toolchain file, the version in the flake alone**: one less file. But Windows and macOS CI,
  and a contributor without Nix, would build with whatever Rust they have.
- **time**: widely used, MIT OR Apache-2.0. But still 0.x, and no named time zones without
  `time-tz`, which cannot read the system's database.

## Consequences

- Each new crate writes its root's lint line until the replay; the review checks it.
- jiff is under Unlicense OR MIT; MIT is already accepted.
- The pinned version changes in one file; CI's caches are keyed on it.

## Validation and reconsideration

- Clippy with warnings as errors over the root workspace, in `scripts/check.sh`.
- The replay that rewrites the stamp also closes the two steps; [`debt.md`](../debt.md) tracks it.
- A new decision would be proposed to the owner if jiff stopped being maintained, or if a lint
  turned out to cost more than it catches.
