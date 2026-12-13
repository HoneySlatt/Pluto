# 0056. The checks in one script over both workspaces; CI on Linux, Windows, macOS and Android

- Status: Accepted; supersedes [0012](0012-the-checks-and-ci.md) and [0049](0049-the-android-app-checked-in-ci.md)
- Date: 2026-12-13

## Context

[ADR-0012](0012-the-checks-and-ci.md) put every check in `scripts/check.sh`, run by CI in the Nix
shell on every push and weekly; [ADR-0025](0025-agents-sessions-recorded-and-replayed.md) added the
recordings' stamp, and [ADR-0049](0049-the-android-app-checked-in-ci.md) the Android app's
workflow. M2.0a changes four things at once: the repository holds two workspaces
([ADR-0053](0053-the-frozen-code-in-a-workspace-of-its-own.md)); the crates that need no platform
are built and tested on Windows and macOS ([ADR-0044](0044-five-platforms-at-going-public.md)),
where Nix does not run; CI runs on pull requests, and checks their sign-off
([ADR-0055](0055-outside-contributions-under-a-dco.md)). This ADR states the whole rule, so that one
ADR is read for the checks.

The repository is public: GitHub's standard runners, Linux, Windows and macOS, cost the owner
nothing.

## Decision

**One script.** `scripts/check.sh` runs, in order: the root workspace's formatting, clippy with
warnings as errors, tests, dependencies and their direction; the frozen workspace's formatting,
clippy, tests and dependencies, its fuzzing targets' dependencies included; the documents' links;
the ADRs' index and the changelog's fragments; the recordings' stamp; the rivals' bench's validity
checks. Its head lists them. The root's checks never build eframe. `--apk` adds the Android app's
Kotlin unit tests and its build; `--fork`, on the owner's machine alone, first replays every
recording through the fork and writes the stamp.

**cargo-deny for the dependencies, one policy per workspace.** The root's `deny.toml` and
`frozen/deny.toml` list the licenses accepted, fail on any advisory but those they name with their
reason, refuse crates from unknown registries or git, and list duplicate versions without refusing
them. The root's refuses the frozen code's crates and its exceptions. The frozen one runs over the
whole workspace (`--workspace`): its manifest is also the client's package, which would otherwise
be the graph's only root and leave out the Android core. It fetches the RustSec database at each
run, so this step needs the network.

**lychee for the links**, offline, with anchors, over every Markdown file git tracks.

**The recordings' stamp.** A replay reads the recordings, the crate's code and manifest, the fork's
harness, its script, and the crate's resolved dependencies; `--fork` writes their hashes, and
`scripts/check.sh` fails on any difference, so that what CI cannot replay is still held.

**The Nix shell for the script, the toolchain file outside it.** `nix develop` provides the
toolchain, cargo-deny, lychee and the libraries eframe loads; its Rust version is read from
`rust-toolchain.toml`. Where Nix does not run, rustup reads the same file.

**CI on GitHub Actions**, actions pinned to commit SHAs, permissions read-only:
- `ci.yml` runs `nix develop --no-update-lock-file --command scripts/check.sh` on every push, on
  every pull request, and every Monday. Its cache holds the crates and `target/`, keyed by both
  workspaces' manifests and lock files, `flake.lock` and `rust-toolchain.toml`, saved even when a check fails. Its limit, 45
  minutes, lets a run without the cache finish.
- In the same workflow, a job on `windows-2025` and one on `macos-15` build and test the root
  workspace with the toolchain file, every crate but those the workflow excludes for needing Linux,
  so that a new crate is covered by default.
- On pull requests, a job checks that every commit carries `Signed-off-by:` (ADR-0055).
- Pull requests run with `pull_request`, never `pull_request_target`, and no secret.
- `android.yml` runs `nix develop .#mobile --no-update-lock-file --command scripts/check.sh --apk`
  on a push or a pull request that changes what the app is built from: `android/`, `assets/`,
  `frozen/crates/pluto-ffi`, `frozen/crates/pluto-core`, `frozen/crates/uniffi-bindgen`,
  `frozen/Cargo.toml`, both lock files, `flake.nix`, `flake.lock`, `rust-toolchain.toml`,
  `.cargo/config.toml`, `LICENSE-MIT`, `scripts/check.sh`, `scripts/android-apk.sh` and the workflow
  itself; and every Monday, half an hour after `ci.yml`. Its own cache, keyed by both manifests and
  both lock files too, adds Gradle's downloads.

**The rule of `AGENTS.md` stays.** A commit that touches the app's paths passes `--apk` locally
before it is pushed; CI catches what slips through, and the weekly drift.

## Alternatives considered

- **cargo-audit and cargo-about**, rejected by the owner for cargo-deny (ADR-0012): two tools and
  two policies, and nothing on the crates' sources.
- **One `deny` policy for both workspaces**: one file. But the frozen code's exceptions would
  cover the new code, and a ban for the new code would fail the frozen crates.
- **Windows and macOS in the Nix shell**: Nix does not run on Windows; the toolchain file gives the
  same Rust version.
- **The frozen workspace checked only when its paths change**, as Android is: shorter runs. But
  two entry points to keep in step, and the frozen code still changes for fixes; on a public
  repository, the time costs no money.
- **A third-party DCO application**: no workflow to keep. But another party with access to the
  repository, for a check of a few lines.
- **Caching the Nix store**, for Android: faster runs, but a third-party action and several
  gigabytes of cache (ADR-0049).

## Consequences

- CI runs what a contributor runs, with the same pinned tools; its runner is slower, cargo-deny
  needs the network, and `nix develop` keeps the host's `PATH` behind its own.
- The weekly runs happen on `main` only, as GitHub schedules them there.
- The paths of `android.yml` follow the code: a crate `pluto-ffi` comes to depend on, or a file
  its build reads, is added to the list.
- The advisories each `deny.toml` ignores are debt, followed in [`debt.md`](../debt.md).

## Validation and reconsideration

- Each check's duration, locally and in CI, before and after the split, is in
  [`measurements.md`](../measurements.md#the-check); the budget is 20 minutes with the cache.
- A run that grows past its limit would justify proposing a cache of the Nix store, or the frozen
  checks filtered by path, to the owner.
