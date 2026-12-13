# 0049. The Android app checked in CI, when what it is built from changes and weekly

- Status: Superseded by [0056](0056-the-checks-and-ci.md); supersedes in part [0012](0012-the-checks-and-ci.md) (Android in CI)
- Date: 2026-12-13

## Context

[ADR-0012](0012-the-checks-and-ci.md) kept the Android app out of CI: CI checked `pluto-ffi` on the
host, with clippy and its tests, and `scripts/check.sh --apk` ran the Kotlin unit tests and the APK
build on the owner's machine alone, until a need such as a release. `AGENTS.md` asks every commit
that touches `android/`, `crates/pluto-ffi` or `crates/pluto-core` to pass `--apk` first, a rule
nothing enforced. Stage 1's audit found the app's build checked only by that discipline, and the
owner decided on 2026-11-18 on a CI job filtered by path
([audit](../audits/2026-11-18-stage-1.md#decisions)); M1.7's plan names its paths, the
app's, the core's and the lock files, and adds a weekly run.

The repository is public, so GitHub's standard runners cost the owner nothing. The mobile shell
(`nix develop .#mobile`) holds the Android SDK and NDK, Gradle and cargo-ndk, and the checks' tools.

## Decision

**A second workflow, `.github/workflows/android.yml`,** runs
`nix develop .#mobile --no-update-lock-file --command scripts/check.sh --apk`, unchanged, as
`ci.yml` runs `scripts/check.sh`: every check, then the Kotlin unit tests and the APK.

**On a push that changes what the app is built from:** `android/`, `crates/pluto-ffi`,
`crates/pluto-core`, `crates/uniffi-bindgen`, `Cargo.lock`, `flake.lock`, the workspace's
`Cargo.toml`, `flake.nix` (which defines the shell and its SDK), `scripts/check.sh`,
`scripts/android-apk.sh` and the workflow itself. GitHub filters a workflow's pushes by path, not a
job's, hence a workflow of its own.

**And every Monday,** half an hour after `ci.yml`'s weekly run, so that an app at rest still learns
of a dependency or an SDK that no longer builds.

**Its own cache,** keyed by the lock files and the app's Gradle files: the crates, `target/` (which
here also holds the core built for Android) and Gradle's downloads. The Nix store is not cached:
the SDK and the NDK come from Nix's substituters or Google's servers at each run.

**The rule of `AGENTS.md` stays.** A commit that touches the app's paths still passes `--apk`
locally before it is pushed; CI catches what slips through, and the weekly drift.

## Alternatives considered

- **Running only the Android steps** (the Kotlin tests and `scripts/android-apk.sh`): shorter, but
  CI would no longer run the one script, and a second entry point would have to be kept in step
  with `--apk`. On a public repository the repeated Rust checks cost time, not money.
- **A job in `ci.yml` behind a path filter action**: one workflow, but a third-party action to pin
  and trust for what GitHub's own path filter does per workflow.
- **`--apk` on every push**: simplest, but every push of the desktop's code or of the documents
  would wait on the SDK and Gradle for nothing.
- **Caching the Nix store** (an action that saves `/nix/store`): faster runs, but another
  third-party action and a cache of several gigabytes; to weigh once the run's duration is known.

## Consequences

- A push touching the core runs both workflows; their checks overlap, and the Android one takes
  longer. Its duration is in [`measurements.md`](../measurements.md#the-check).
- The weekly run happens on `main` only, as GitHub schedules it there.
- The paths listed must follow the code: a new crate that `pluto-ffi` depends on, or a new file the
  build reads, is added to the workflow's list.
- The Android app is frozen, but `pluto-core` still changes for the desktop: each such push builds
  the app again.

## Validation and reconsideration

The workflow runs `scripts/check.sh --apk`, which passes locally on the owner's machines; its first
runs on GitHub's runner give its duration and whether the runner's disk holds the SDK, the NDK and
both builds. A run that grows past its limit, or a runner's disk that no longer holds it, would
justify proposing a cache of the Nix store, or the Android steps alone, to the owner.
