# AGENTS.md

Rules for AI agents working in this repository. Read this file fully at the start of every session.

## Project

Pluto is a native client for coding agents, on T3 Code's server
([ADR-0087](docs/adr/0087-pluto-follows-t3-code-with-its-own-client.md)): code, chat, design and
orchestration, with every agent T3 drives and a few it does not. It is native, frugal and private,
in Rust, for Linux first, under MIT.

- **Desktop client**: on egui (`frozen/src/`), its core in `frozen/crates/pluto-core`. It is worked
  on: repaired against the server, then given T3's missing features, until the client on uwui, the
  owner's UI framework, replaces it. The folder keeps the name it had while it was frozen.
- **Server**: `pluto-server`, T3 Code's latest stable release with a thin layer of additions, in
  TypeScript, at `~/Projects/pluto-server` (its `PLUTO.md`). Its next version is prepared in a
  worktree beside it.
- **Android app**: Kotlin and Compose over the core through UniFFI (`android/`,
  `frozen/crates/pluto-ffi`), fixes, and what the owner asks to add, until it moves to uwui
  after the desktop client ([ADR-0094](docs/adr/0094-the-android-app-moves-to-uwui-too.md)).
- **The archived harness**: the crates of `crates/` from 2026-11-15 to 2026-12-24, kept whole under
  the tag `archive/new-foundation-2026-12-24`. Only its tools serve now: `pluto-recording`,
  `pluto-fake-model`, `pluto-measure`, `pluto-input`. Nothing is added to the others.

Agents develop it; the owner sets its direction and validates its decisions. Anyone must understand
it from the repository alone.

## Read before working

- `docs/PLAN.md`, its *Current* section and the current milestone: what to do now.
- When planning, or when the task touches a decision: `docs/ROADMAP.md` (direction, stages, the
  quality bar), `docs/ARCHITECTURE.md` (the code's parts and flows), and `docs/adr/`.
- `docs/uwui-needs.md` before any change to what the client asks of its UI framework.

You remember nothing from earlier sessions. What is not written in these files is lost.

## Scope

- Work on the current milestone of `docs/PLAN.md`, or on what the owner asks. A request that changes
  the plan is written into the PLAN.
- Do not start later stages; build for them only what an accepted ADR asks.
- A feature enters the desktop client from the [inventory](docs/parity/t3-v0.1.17.md), in the order
  the PLAN gives; what the owner cut stays cut
  ([ADR-0022](docs/adr/0022-the-triage-row-by-row.md)). The Android app takes fixes only, unless the
  owner asks for more.
- When experience contradicts the roadmap, propose a change; once accepted, record it in an ADR.

## Commands

```sh
nix develop                   # the toolchain, the checks' tools, eframe's libraries; `.#mobile` for Android
scripts/check.sh              # every check CI runs (its head lists them); `--apk` builds Android too;
                              # `--fork` replays the recordings through the fork, on the owner's machine
scripts/fixture-server.sh     # a disposable server on :3999 with synthetic threads
cargo build --release -j2 --manifest-path frozen/Cargo.toml  # the binary the owner's shortcut starts,
                              # target/release/pluto; more jobs get OOM-killed
```

The README's *Development* section has the rest: the frame bench, the measurements, the icon
generators, and the agents' recordings (`scripts/record-session.sh`, the owner's alone: it runs real agents).

Never, on your own:
- run a real provider turn: sending a message starts a session on the owner's accounts and spends
  their quota. Automated checks use fixtures, fakes and recorded sessions;
- touch the owner's data (`~/.pluto`, `~/.t3`, the agents' own homes): use disposable fixtures,
  and copies for measurements;
- modify the server's branch `pluto`, which the owner's machine runs, nor restart the live server:
  work on the server's next version in its own worktree;
- modify SlimeEngine or uwui, unless the owner asks.

## Definition of done

- `scripts/check.sh` passes.
- The program was run and behaved as expected.
- New behaviour is tested where a test is practical.
- The budgets the milestone touches are measured and met; the figures go to
  `docs/measurements.md`.
- `docs/PLAN.md` gives the new status.
- Every document the change affects is updated and reread as a newcomer would.
- Every decision a newcomer would question is an ADR.

Never report as working what was not verified. Never weaken a check to make it pass without the
owner's go.

## Architecture rules

- **The server follows T3's stable releases, never its development branch.** An addition stays only
  if the owner uses it and T3 lacks it.
- **The server's layer stays thin**: additions in packages and files of their own; the smallest call
  from T3's code, marked `Pluto:`; tests in files of their own (`*.pluto.test.ts`); nothing of T3's
  deleted or renamed; names and defaults set by the Nix package.
- **No version of the server reaches the owner unproved**: its types and tests, the migration on a
  copy of the database, the client run against it.
- The client speaks T3's protocol. What it does not understand it shows as unknown; it never
  rewrites or drops it.
- `pluto-core` never depends on egui. Do not replace the client's framework with a web view.
- The interface's thread never waits on the network or a disk.
- Nothing runs, polls or redraws in the client while there is nothing to do: no timer that wakes
  for nothing.

## Rules the code depends on

- Pluto's own code never discovers, reads, logs or persists other programs' credentials; T3's usage
  readers run only for an agent the owner allowed. Secrets are entered by the owner.
- Nothing leaves the machine of Pluto's own accord: no telemetry, no update check without consent;
  one exception, an answer's safe images and link icons.
- The client's writes are atomic. The owner's database is backed up before a migration.
- Honour each provider's terms: drive their official CLIs, or a sign-in the provider offers to
  third-party applications ([ADR-0020](docs/adr/0020-the-chat.md)); never scrape their web services.
- T3 Code's sources are read in the server's worktree, never vendored here. Code taken from T3 (MIT)
  keeps its notice in `NOTICE.md`.

## Code rules

- No abstraction without a second concrete use, or a benefit an accepted ADR names.
- No reimplementation of the standard library without a measurement.
- A new dependency needs a reason, an alternative weighed and a license checked; ask the owner.
- Every `unsafe` block has a `// SAFETY:` comment.
- Comments say why, not what. No commented-out code.
- Edge cases are tested: empty, huge, malformed, concurrent, interrupted, offline, a server that
  drops.
- Search for an existing helper before writing one. One way to do a thing.
- Report drift from `docs/ARCHITECTURE.md` or an ADR; do not work around it.

## Documentation

- It describes the code as it is now. Wrong documentation is worse than none.
- Limits: this file about 1,500 words, `docs/PLAN.md` 2,000, `docs/ROADMAP.md` 4,000.
- No reference to conversations the reader cannot see. Coined terms go in `docs/glossary.md`.
- Limits and debt are stated plainly.
- Each fact has one home; other documents link to it:
  - the code's documentation: contracts, limits, figures;
  - `docs/ARCHITECTURE.md`: flows across parts;
  - ADRs: why a decision was taken, what was rejected; only their status changes later;
  - `docs/PLAN.md`: status; `docs/debt.md`: known debt; `docs/ideas.md`: ideas;
  - `CHANGELOG.md`: what changed for users.
- A change that leaves a document wrong is not finished.

## Commits

- Commit and push whenever the work needs it, without asking, once `scripts/check.sh` passes;
  then follow CI to the end.
- A commit that touches `android/`, `frozen/crates/pluto-ffi` or `frozen/crates/pluto-core` passes
  `scripts/check.sh --apk` first, in `nix develop .#mobile`.
- One logical change per commit, its subject in the imperative. A check that fails on the main
  branch is fixed before any new work.

## When to stop and ask

Before a decision no ADR covers, a new dependency, a request against the roadmap or an ADR, a plan
that turns out wrong, or deleting or rewriting a large part of the code. Give the options, their
trade-offs in plain terms and a recommendation for the long term, one decision at a time.

## Reporting

A stage ends with a stage audit, and a release is preceded by a release audit; their findings go to
`docs/audits/`. Ideas outside the current work go to `docs/ideas.md`.

At the end of each milestone, after a reviewing agent on the strongest model has checked it against
this file, the ADRs and the quality bar, report: what was done; the choices, why, and the
alternatives rejected; what to read first; the figures measured; shortcuts and debt; the next step,
on the owner's go. The next milestone starts in a new session, unless the owner says to continue.

## Working with several agents

- One milestone per agent, as `docs/PLAN.md` assigns it.
- Shared files (`docs/PLAN.md`, `docs/ARCHITECTURE.md`, the build manifests): one agent at a time.
- Commit your files by their paths, never with `git add -A`.

## Language

Everything in the repository is in English.
