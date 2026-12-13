# Plan

What is being worked on now: the milestones of the current stage, their status, how each one is
checked. Direction beyond this stage is in [`ROADMAP.md`](ROADMAP.md); decisions are in
[`adr/`](adr/README.md); the stages done are in [`history.md`](history.md); the known debt is in
[`debt.md`](debt.md). A *stage* is a step of the roadmap; a *milestone* is a small, verifiable step
of a stage.

Every milestone ends with the definition of done in [`AGENTS.md`](../AGENTS.md#definition-of-done).

## Current

- **On 2026-11-15 Pluto became a harness**: [ADR-0030](adr/0030-pluto-becomes-a-harness.md) and
  the ADRs after it; the new stages are in the [ROADMAP](ROADMAP.md#4-stages).
- **Stage 1 is closed by its [audit of 2026-11-18](audits/2026-11-18-stage-1.md)**: its fixes,
  the owner's decisions, the debt triaged; its fixes,
  [M1.7](history.md#m17--the-fixes-of-stage-1s-audit), are done.
  [M2.0](#m20--the-new-foundations-architecture) runs in four milestones: M2.0a, M2.0b and
  M2.0c are done, M2.0d is next.
- The owner's desktop is out of order since 2026-12-12: work goes on on a Steam Deck, where the
  fork is absent. What needs the fork or the desktop waits for its return
  ([`debt.md`](debt.md#waits-for-the-owners-desktop)).
- The egui client and the Android app are frozen except fixes, and the fork changes only on the
  owner's word, until the end of Stage 5
  ([ADR-0038](adr/0038-a-new-foundation-beside-the-fork.md)). DeepSeek Harness is a provider of
  the fork ([ADR-0021](adr/0021-deepseek-harness-in-todays-pluto.md)).
- What Pluto asks of uwui is in [`uwui-needs.md`](uwui-needs.md). The owner expects uwui to be ready
  before Stage 3.
- **The owner's steps**, none of which an agent can take:
  - switch to the NixOS change that sets `T3CODE_TELEMETRY_ENABLED=false` for `pluto-server`
    (prepared on 2026-11-18; the fork's own default is off since its commit `ba942f93b7`);
  - turn on GitHub's private vulnerability reporting, which `SECURITY.md` sends reports to;
  - copy off the machine the fork's branch `pluto`, pushed nowhere, whose bundle of 2026-11-18
    sits on the same disk, and back up the history in `~/.pluto` before Stage 5's import;
  - the HP's figures, before M2.1 ([`measurements.md`](measurements.md#the-hp));
  - allow only squash merges in the repository's settings
    ([ADR-0055](adr/0055-outside-contributions-under-a-dco.md)).
- Before the first line copied from Codex's sandbox, under Apache-2.0 alone: the sandbox written
  after reading Codex's, or in a crate under Apache-2.0 alone
  ([audit of 2026-11-17](audits/2026-11-17-architecture-and-contribution.md#findings), finding 6).

## Status

| Milestone | Goal | Status |
|---|---|---|
| Stage 1's audit | The whole project examined at Stage 1's end ([audit](audits/2026-11-18-stage-1.md)) | Done |
| [M1.7](history.md#m17--the-fixes-of-stage-1s-audit) | The defects Stage 1's audit found, fixed | Done |
| [M2.0a](#m20a--the-repositorys-base) | The frozen client apart, the dependencies' direction checked, the way in for contributors | Done |
| [M2.0b](#m20b--the-parts-and-their-seams) | The crates, their seams as contracts, a recipe to add a provider, a tool or an engine | Done |
| [M2.0c](#m20c--the-data-and-the-protocol) | The data's folders, identifiers, the durable write, the protocol's versions | Done |
| [M2.0d](#m20d--trust-and-what-pluto-loads) | Permissions, the trust gate, what Pluto loads, its Nix packages | Planned |
| [M2.1](#m21--the-session-logs-format) | One versioned format holds any session; the context is a view of it | Planned |
| [M2.2](#m22--the-benchs-tasks-and-budget) | The owner has chosen what the bench runs and what it may spend | Planned |
| [M2.3](#m23--the-benchs-runner) | One command runs a task with an engine and a model, sandboxed, and grades it | Planned |
| [M2.4](#m24--a-subset-of-terminal-bench) | A public reference through the same runner | Planned |
| [M2.5](#m25--the-vendors-harnesses-measured) | The figures Pluto's loop must reach | Planned |

## Stage 2 — The bench and the session log

Pluto measures any harness on the owner's own work and on a public benchmark before it builds its
own loop ([ADR-0037](adr/0037-how-the-harness-is-judged.md)), and fixes the format every session
writes from Stage 3 on ([ADR-0033](adr/0033-one-pluto-agent-process-per-session.md)).

### M2.0 — The new foundation's architecture

- **Goal.** The new foundation's parts, their boundaries and the ways to extend it are written and
  checked before its first crate, so that the harness can change easily and newcomers can
  contribute (the owner's request of 2026-11-16). Taken already: sessions survive a restart or an
  update of the server, each in its own unit
  ([ADR-0043](adr/0043-each-session-in-its-own-unit.md)).
- **In four milestones** (the owner's decision of 2026-12-13), so that each is checked in one
  session, with its own review. M2.0c is done before M2.1 fixes a path or a format, M2.0d before
  M2.3 runs agents in a sandbox; M2.2, which writes no code, may run beside M2.0d.
- **How each decides.** A design session, without code: how Codex, goose, Zed and OpenCode handle
  what it settles; the options; a challenger; the decisions put to the owner one at a time, then
  ADRs. Its topics come from a survey of 2026-11-16 of what harnesses had to redo late (primary
  sources in the [audit of 2026-11-17](audits/2026-11-17-architecture-and-contribution.md#sources)),
  a review of the same day, that audit, and Stage 1's audit. The ROADMAP's guarantees and
  scenarios are its contracts' criteria.
- **By hand.** The owner's decisions.

#### M2.0a — The repository's base

- **Goal.** The new foundation builds and is checked apart from the frozen code, and is open to
  contributors.
- **Decided first.**
  - Which workspace each existing crate joins.
  - The workspace's rules: shared lints (no `unwrap` outside tests, `unsafe` forbidden where
    unused), dependency versions shared, public items documented, a toolchain file so that cargo
    builds without Nix; jiff or time in place of chrono.
  - How outside contributions are accepted: a DCO or a CLA.
- **Delivers.**
  - The frozen egui client and its crates in a workspace of their own, out of the repository's
    root, so that the root builds the new foundation.
  - A check in `scripts/check.sh` that refuses a dependency against the direction, and `cargo
    deny`'s `wrappers` beside it, so that no third-party type enters a persisted format or the
    protocol.
  - The crates that need no platform built and tested on Windows and macOS in CI
    ([ADR-0044](adr/0044-five-platforms-at-going-public.md)).
  - CI on pull requests; `CONTRIBUTING.md`: the environment, the commands, where to start, how to
    run the fake model.
- **Done when.** The ADRs are accepted. The dependency check fails on a test crate that breaks the
  direction and passes on `main`. The new foundation's checks run without building eframe.
- **How to test.** `scripts/check.sh`.
- **Measured.** The check's duration, locally and in CI, before and after the split.
- **Done** on 2026-12-13.
  - Decided: the frozen code in `frozen/`, a workspace of its own
    ([ADR-0053](adr/0053-the-frozen-code-in-a-workspace-of-its-own.md)); the root's rules, no
    `unwrap` or `expect` outside tests, one toolchain file, jiff for time
    ([ADR-0054](adr/0054-the-root-workspaces-rules.md)); outside contributions under the DCO
    ([ADR-0055](adr/0055-outside-contributions-under-a-dco.md)); the checks and CI stated whole
    ([ADR-0056](adr/0056-the-checks-and-ci.md)).
  - The direction check fails on throwaway workspaces that break each rule, and on a tool given a
    dependency on `pluto-core`, which `cargo deny` refuses too; it passes on `main`. The root's
    checks never build eframe.
  - CI runs on pull requests; the root's portable crates pass on Windows and macOS, but for one
    pacing test of the fake model left out on macOS by the owner's decision
    ([issue #1](https://github.com/HoneySlatt/Pluto/issues/1), [`debt.md`](debt.md)).
  - On the way: `cargo deny` now checks the Android core's graph too, and the frozen code takes
    `serde_json` 1.0.157, past three advisories, now that its lock is its own.
  - Figures in [`measurements.md`](measurements.md#before-and-after-the-split-m20a): 28 s before,
    52 s after on the Steam Deck, warm; 1 min 26 s before, 1 min 49 s after for CI's script.
  - Not verified: the sign-off job on a real pull request (its script is tested on throwaway
    repositories); `scripts/fuzz.sh` from `frozen/`, which needs the nightly shell; the client run
    against a server, which waits for the owner's desktop.

#### M2.0b — The parts and their seams

- **Goal.** A newcomer finds where each part lives, and adds a provider, a tool or an engine in one
  place.
- **Decided first.**
  - The crates of Stages 2 to 5 by name, what each holds, the direction of their dependencies, and
    each one's public surface.
  - The execution model, decided once: an async runtime (tokio, which `rmcp` and iroh use) or
    threads. Formats, the protocol and the loop's logic do no I/O, so that they replay, fuzz and
    port; I/O stays at the edges. Platform code (paths, shells, sandbox backends) behind one
    boundary.
  - Who owns each state, how each task is cancelled and stopped, every queue and cache bounded
    with its behaviour at the limit.
  - Typed errors with stable codes, in reserved ranges that the interface translates later;
    bounded, structured diagnostics with no secret; a clock and randomness injected for tests.
  - The interface's languages: English only, or texts kept apart from the code from the first
    screen; bidirectional text asked of uwui in [`uwui-needs.md`](uwui-needs.md).
  - The engines' chain of ADRs superseded by one, each rule stated whole with its validation
    section, ADR-0011's place in ADR-0003's and ADR-0006's statuses included.
- **Delivers.** In [`ARCHITECTURE.md`](ARCHITECTURE.md), the target. The seams as contracts: the
  provider client, the engine, the tool; a recipe to add each, in one place.
- **Done when.** The ADRs are accepted, and the newcomer test passes.
- **How to test.** A newcomer test: a fresh agent, given only the README, `CONTRIBUTING.md` and
  `ARCHITECTURE.md`, finds where a provider, a tool and an engine are added.
- **Done** on 2026-12-13, a design session without code.
  - Decided by the owner, after a survey of Codex, goose, Zed and OpenCode and a challenger: a crate
    per part in five checked layers, the core pure
    ([ADR-0057](adr/0057-the-new-foundations-crates-in-five-checked-layers.md)); tokio at the
    edges, a current-thread runtime per session ([ADR-0058](adr/0058-tokio-at-the-edges-a-pure-core.md));
    one owner per state, cancellation stopped by the kernel's boundaries, every queue bounded
    ([ADR-0059](adr/0059-ownership-cancellation-and-limits.md)); errors with stable string codes
    ([ADR-0060](adr/0060-errors-with-stable-string-codes-and-diagnostics.md)); English until
    going public, messages from the first screen ([ADR-0061](adr/0061-the-interfaces-languages.md));
    the engines' chain in one ADR, with the engine, host-services, provider and tool contracts
    ([ADR-0062](adr/0062-engines-plutos-loop-and-their-seams.md)).
  - Delivered: the target in [`ARCHITECTURE.md`](ARCHITECTURE.md#the-new-foundations-target); the
    recipes in [`CONTRIBUTING.md`](../CONTRIBUTING.md#adding-an-engine-a-provider-or-a-tool); the
    five layers in `dependency-direction.toml`; bidirectional text in
    [`uwui-needs.md`](uwui-needs.md).
  - The public surfaces of Stage 4's and Stage 5's crates are left to their stage, and the Copilot
    engine until its SDK is known to be drivable from Rust.
  - The newcomer test passed: a fresh agent given only the README, `CONTRIBUTING.md` and
    `ARCHITECTURE.md` found where an engine, a provider and a tool are added, in about 15 minutes.
    What it found unclear was fixed: the order in which the engines' crates are built, the first
    rank, where permissions live, the fake model's wire modules, and a pointer from the README.
  - A challenger attacked the draft and a closing review checked the result; their findings are in
    the ADRs. Not verified: no code exists, so none of the decisions is measured yet; each ADR
    names the checks that will.

#### M2.0c — The data and the protocol

- **Goal.** Every format and the protocol can change for years without losing data or breaking an
  older peer.
- **Decided** on 2026-12-13 by the owner, after a survey of Codex, goose, Zed and OpenCode and a
  challenger:
  - the name stays Pluto; each platform's folders, `PLUTO_HOME` to move them; one server per data
    root ([ADR-0063](adr/0063-plutos-name-and-its-data-folders.md));
  - identifiers in UUID v7, made in the core from inputs ([ADR-0064](adr/0064-identifiers-uuid-v7.md));
  - the log's lasting rules, which M2.1 writes: versions per segment, entries' classes, costs as
    billed, no deletion of Pluto's own accord, secrets masked before the log
    ([ADR-0065](adr/0065-the-session-logs-lasting-rules.md));
  - one durable write and one writer's lock on every platform, the other ways refused by clippy
    ([ADR-0066](adr/0066-the-durable-write-and-the-one-writer-lock.md));
  - the protocol, negotiated at connection, on JSON-RPC 2.0, Kotlin through UniFFI, in one ADR that
    supersedes ADR-0005 ([ADR-0067](adr/0067-plutos-protocol.md)); the command line's channel to
    `pluto-agent` ([ADR-0068](adr/0068-the-command-line-and-pluto-agent.md));
  - who may connect ([ADR-0069](adr/0069-authentication-and-authorization.md)): this plan asked for
    a token per child agent; the owner chose none at Stage 3, the caller named by the kernel;
  - no updater of Pluto's own; migrations with a copy and a way back
    ([ADR-0070](adr/0070-updates-and-migrations.md)).
  - The branch `stage2-design`, named as prior art, is on neither this machine nor `origin`: it
    waits for the desktop's disk ([`debt.md`](debt.md#waits-for-the-owners-desktop)).
- **Delivers.**
  - `pluto-base` (the error code type, the identifiers) and `pluto-platform` (the folders and their
    layout's version file, the durable write, the lock), the first crates of the core and the
    edges. The time type comes with M2.1's entries, `Secret` with its first caller at Stage 3.
  - The direction check's two new rules, each failing on a test crate that breaks it: no tokio,
    hyper, rusqlite, rmcp or iroh in a core crate's closure, and no disk, network, process,
    environment, clock or randomness in the core's sources
    ([ADR-0057](adr/0057-the-new-foundations-crates-in-five-checked-layers.md)); CI checks each
    core crate alone.
  - The registry of error codes, generated from the source and checked, with the first codes
    ([ADR-0060](adr/0060-errors-with-stable-string-codes-and-diagnostics.md)).
  - The clippy rule that refuses the other ways to write, with its test crate; `strace` in the
    development shell.
  - The corpus, read by `scripts/check.sh`, with its first file, the data root's layout; where the
    new foundation's fuzzing targets live, and the rule that every reader of outside input is
    fuzzed from its first line ([ADR-0048](adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md)).
- **Done when.** The ADRs are accepted. The durable write passes its tests, a write cut midway
  included, on Linux, Windows and macOS in CI.
- **How to test.** `scripts/check.sh`; CI's Windows and macOS jobs.
- **Measured.** The durable write's time, `fsync` included, labelled with its machine.
- **Done** on 2026-12-14.
  - Delivered as listed: `pluto-base` and `pluto-platform`; the direction check's purity rules,
    which also refuse std's randomly seeded hash maps and a renamed or globbed std, and read each
    core crate's dependencies with its own features alone; clippy's refused ways to write, the bench
    tools linted apart; `strace` checking the durable write's order of calls; the registry of 11
    error codes, a crate's prefix its name's part or one its manifest names; the corpus; `fuzz/` for
    the new foundation's targets, which call public readers and are replayed by each crate's tests.
  - The closing review's finding on the layout became the owner's decision: the layout names the
    oldest version it stays compatible with, so that a rollback after an additive change still
    opens the data root ([ADR-0071](adr/0071-the-data-layouts-compatibility.md)).
  - Precisions: a lock's holder writes when it took the lock, not when its process started; a
    command id is a UUID v7, as every id, so a client in another language makes a v7.
  - Verified: `scripts/check.sh`; CI on Linux, Windows (21 tests of `pluto-platform`) and macOS
    (22), the write killed before each step and the killed lock holder included; fuzzing, 60 s per
    target, the layout's again for 30 s after its change, no failure. Measured on the Steam Deck: a
    durable write of 4 KiB in 1.56 ms at the median
    ([`measurements.md`](measurements.md#the-durable-write-m20c)).
  - Not verified: power loss (by reasoning only; on Windows the rename is atomic, not durable); a
    frozen lock holder; the HP's and the desktop's figures; the branch `stage2-design`.
  - Left as debt: stale temporaries, folder creation's sync, network file systems
    ([`debt.md`](debt.md#paid-by-the-new-foundation-stage-2-to-stage-5)).

#### M2.0d — Trust and what Pluto loads

- **Goal.** Nothing a project, a tool or a model brings runs, or reaches a secret, without the
  owner's go.
- **Decided first.**
  - Permissions as typed actions, never parsed shell strings; a trust gate before a project's
    files are read or run; the sandbox denying the network, the session bus and the keyring;
    content's provenance kept, tool output never taken as instructions.
  - What Pluto loads from files ([ADR-0046](adr/0046-what-pluto-loads-from-files.md)): every file
    pinned by digest, a repository's files inactive until trust, layers that restrict and never
    grant, hooks from the owner alone with defined outcomes, skills in the open format, an
    inventory before anything is enabled, and Pluto's own features through its contracts.
  - Pluto's own Nix packages and module; its engines' CLIs pinned in its flake, with contract
    tests against each CLI version Pluto drives; the owner's rules and skills read from a path its
    Nix module gives, never guessed among the agents' own copies.
  - The chain of ADRs on secrets and the sandbox superseded by one, each rule stated whole with its
    validation section.
- **Delivers.**
  - A one-page trust map: a tool process per call; the sandbox without the session bus, keyring
    and systemd sockets; where tool code can and cannot reach an engine's credentials.
  - `AGENTS.md`, the ROADMAP and this PLAN brought back under their word limits.
- **Done when.** The ADRs are accepted. The trust map is written, and its challenger finds no path
  it leaves out. The documents are under their limits.
- **How to test.** By reading, with a challenger; the documents' word counts.

### M2.1 — The session log's format

- **Goal.** One versioned format holds any session from any engine, and the context a model
  receives is a view of it.
- **Decided first.** The encoding, the entries, the provenance of content, and how a torn write is
  repaired: options put to the owner, then an ADR. The entries must hold, from the first line
  ([audit of 2026-11-17](audits/2026-11-17-architecture-and-contribution.md)): an intent before
  each effect Pluto runs and its outcome after, paired by the intent entry's sequence number
  ([ADR-0065](adr/0065-the-session-logs-lasting-rules.md)), an interruption appended
  on resume and nothing run again by itself; the id a client chose, and a gapless sequence per
  session; each entry's class, so that an unknown critical one is refused; the parent session and
  its time limit, and who gave each approval under which grant (ADR-0043); the digest of each
  method file read; an engine's unknown event kept raw.
- **Delivers.**
  - `crates/pluto-log`, pure: the entries (messages, tool calls and results, usage, context
    edits, fetched pages, provenance), versioned from the first line; the repair of a torn last
    entry; the context view and the thread view
    ([ADR-0057](adr/0057-the-new-foundations-crates-in-five-checked-layers.md)).
  - `crates/pluto-session`: the log's one writer under its lock, whose appends are atomic and never
    cut by a cancel ([ADR-0059](adr/0059-ownership-cancellation-and-limits.md)); a torn last
    entry repaired on opening; a reader from a sequence number.
  - A converter from Stage 1's recordings (Claude Code's `stream-json`, Grok's ACP) into logs, the
    first code of `pluto-engine-claude` and `pluto-engine-acp`.
  - Decided with the format: whether a message's streamed pieces enter the log; either way, a
    client that lags mid-stream catches up, and compressing a segment never breaks an open reader.
- **Done when.** Each recording, real or synthetic, converts into a log whose view gives the
  scenario's reference exactly. The tests cover an empty log, a huge one, malformed and torn
  entries, a second writer refused, a newer version refused with a plain message, entries from a
  future version kept and shown, and a session killed between an intent and its outcome.
- **How to test.** `cargo test -p pluto-log -p pluto-session`, and the converters' tests, in
  `scripts/check.sh`.
- **Measured.** An append's time, its `fsync` included, on the desktop and on the HP's disk; a
  log's size per turn on the recordings, against the storage budget of 25 MiB a day
  ([ROADMAP](ROADMAP.md#quality-bar)).

### M2.2 — The bench's tasks and budget

- **Goal.** The owner has chosen what the bench runs and what it may spend.
- **Delivers.**
  - A survey of the owner's saved briefs and their hidden checks: how many, from which projects,
    which kinds of work, which still replay at their base commit, how long their checks run.
  - A proposal: the task set; the subset of Terminal-Bench and its size against the noise (how
    many tasks resolve which difference); runs per task; the models; the monthly budget; which
    account each frontier run uses, under each provider's terms.
  - What of the briefs may sit in this public repository: a manifest of ids and hashes with the
    briefs kept on the machine, tasks from public repositories only, or another way.
  - The decisions put to the owner one at a time, then an ADR.
- **Done when.** The ADR is accepted.
- **How to test.** By reading, and by a check of each chosen task: its hidden checks fail at its
  base commit and pass on the commit that closed it.
- **Measured.** Each candidate set's resolution, estimated from its size; a run's cost per model,
  estimated at list prices.
- **By hand.** The owner's choices.

### M2.3 — The bench's runner

- **Goal.** One command runs one task with one engine and one model, in a sandbox, and grades it.
- **Delivers.**
  - `pluto-bench`: the task's workspace at its base commit, in bubblewrap, with no network but the
    model's endpoint: on the fake model, an empty network namespace with the model inside; on a
    local model, one forwarded port; on a frontier model (M2.5), an allowlist of hosts that never
    decrypts TLS ([ADR-0062](adr/0062-engines-plutos-loop-and-their-seams.md)). Each run in its own unit, which
    dies with the runner ([ADR-0043](adr/0043-each-session-in-its-own-unit.md)), its processes in a
    PID namespace of their own ([ADR-0059](adr/0059-ownership-cancellation-and-limits.md)), in a
    new crate, `pluto-sandbox`. Results written
    through M2.0c's durable-write function.
  - The engines run headless: Claude Code (`claude -p --output-format stream-json`), Codex
    (`codex exec --json`) and OpenCode (`opencode run`), each also on local models through Ollama.
    Pluto's own loop joins in Stage 3.
  - The hidden checks run after the agent stops, outside its sandbox, out of its reach.
  - A versioned results file per run: the grade, tokens in, cached and out, the cost at list
    prices, the time, turns and tool calls, and a fingerprint of the environment (engine, model,
    versions, machine, load). Repeats summed with their confidence intervals.
  - Each run's transcript kept; Claude Code's converted into a log by M2.1's converter.
- **Done when.** In CI, each engine runs a task end to end on the fake model; a passing and a
  failing task are graded right; the same run twice gives the same grade; the fingerprint changes
  with the engine's version; a task whose process starts a grandchild that calls `setsid`, then is
  cancelled, leaves no process behind ([ADR-0059](adr/0059-ownership-cancellation-and-limits.md)).
  If the runner writes diagnostics, it does so through the size-capped writer
  ([ADR-0060](adr/0060-errors-with-stable-string-codes-and-diagnostics.md)), with its test.
- **How to test.** `cargo test -p pluto-bench`, and the fake model's runs, in `scripts/check.sh`.
- **Measured.** The runner's own cost per run, in time and memory, so that it biases no figure.

### M2.4 — A subset of Terminal-Bench

- **Goal.** A public reference, through the same runner and results.
- **Delivers.** The subset chosen in M2.2, run through Terminal-Bench's own harness, Harbor, or by
  the runner directly; its results in M2.3's format. Harbor and the containers its tasks need are
  new dependencies, asked of the owner first.
- **Done when.** One task of the subset runs in CI on the fake model, and a run on a local model
  gives Harbor's own grade.
- **How to test.** The runner's tests; one run by hand on a local model.
- **Measured.** A run of the subset's time and resources on the desktop.

### M2.5 — The vendors' harnesses measured

- **Goal.** The figures Pluto's loop must reach, on frontier, cheap and local models.
- **Delivers.**
  - Campaigns of Claude Code, Codex and OpenCode on the bench and the subset, on M2.2's models.
    Agents run the local models through Ollama, by hand. The frontier models are the owner's runs,
    within the month's budget.
  - For the owner's method, the efforts of its roles compared on their own briefs, for its table of
    models.
  - The figures, with their intervals, in [`measurements.md`](measurements.md), and the ROADMAP's
    harness rows given their reference.
- **Done when.** Each engine and model of M2.2's list has its figures, or a written reason.
- **How to test.** The results files and their summary.
- **Measured.** Score, tokens, cache hits, cost and time per task; the machine's load checked
  before and during each timed run, a disturbed run marked so.
- **By hand.** The frontier runs, the owner's.

## Ideas

- The code editor of [ADR-0019](adr/0019-a-code-editor-in-pluto.md), out of the plan since
  [ADR-0040](adr/0040-out-of-the-plan.md); the architecture must not rule it out.
- Office editors: agents write documents as files, and Pluto previews them.
- Joining calls; actions on a smart home.
- OpenDesign's catalog of design systems.
- A Nix build without the web client.
- The fork exists on one disk only: its branch `pluto` is pushed nowhere. A private copy would
  protect it; the owner's call.
- For the chat's memory at Stage 6 ([ADR-0020](adr/0020-the-chat.md)), read on 2026-11-17:
  [Hindsight](https://github.com/vectorize-io/hindsight) (MIT) keeps facts, experiences and
  beliefs apart, each with its time and its evidence, and recalls by fusing keyword, semantic,
  graph and time searches. Its ideas fit; its server does not (Python and PostgreSQL, a model call
  at each memory kept, consolidation in the background). LongMemEval or LoCoMo in the bench would
  show whether a memory earns its place
  ([ADR-0037](adr/0037-how-the-harness-is-judged.md)).
- Two weeks of local, private counts of which features the owner uses. Kept on the machine, never
  sent; ask before building.
- Features from other harnesses' add-ons that the owner left for later on 2026-11-17
  ([ADR-0045](adr/0045-features-from-other-harnesses-add-ons.md); those kept are in the
  [specification](specification.md#8-features-from-other-harnesses-add-ons)). Each would be built
  by Pluto itself, its source adapted only under MIT or Apache-2.0:
  - **the loop**: a map of the repository in a token budget (Aider); feedback after each edit
    (cargo check, clippy, tests and the language server, parsed); a hash-anchored edit format; a
    context compactor with no model call; terse or simple answer profiles, measured;
  - **the delegation**: a graph of tasks with waves, claims and a converge step (Kiro, Beads,
    spec-kit); a price limit before each call and a budget reserved for parallel children (Vibe,
    LiteLLM); the owner's rules in a few lines, proposed after a correction (hookify); hard tasks
    checked by fresh agents with a ledger (Claude's math-proof); a debug mode with a local log
    sink and a checked cleanup (Cursor); a filter of endpoints by their data policy (OpenRouter);
    "consult agent X" in the composer; a reminder before a quota resets (code-notify);
  - **the command line and sessions**: `pluto ask` and a shell key, and `cmd | pluto` (shell_gpt,
    aichat, llm); a worktree command (Worktrunk); cost by branch, task and pull request with a
    waste finder (CodeBurn); a session replayed as one file without secrets (claude-replay); a
    two-pass review with a simplify pass (Claude's code-review and code-simplifier); checkpoints
    linked to commits (Entire); the running app annotated from a code thread (Cursor); a
    repository wiki with evidence (openwiki); a learning mode;
  - **notifications and voice**: sounds per event and a spoken line (peon-ping); spoken approvals
    and dictation for a coding session; dictation into any app, offline (Handy);
  - **forges**: a ticket starts a thread; a pull request's template filled; issues triaged with a
    rationale and a confidence;
  - **the desktop and creative work**: a private desktop session as a tool, with takeover; the
    owner's desktop driven through Niri and AT-SPI, on the owner's leave (computer-use-linux); LFS
    and Perforce, edits refused on unlocked files (p4mcp-server); Figma and Penpot read; audio,
    MIDI and score viewers in the files panel; MusicBrainz tag proposals and voice control for
    Opium;
  - **the chat and the assistant**: the library's chunks and a query console (Msty); a model
    matchmaker from the owner's bench; chat with the open page; saved actions on a selection;
    meeting notes without a bot (against ADR-0040's calls, the owner's call); related notes by
    meaning; a compiled wiki of notes (Karpathy's LLM wiki); an inbox of documents and links
    (Paperless-AI, Karakeep);
  - **outside the rules today, ideas only**: cloud sandboxes, optional and off by default; usage
    limits read from browser cookies, against ADR-0009; the smart home through Home Assistant's
    MCP server, out of the plan by ADR-0040.
- A code mode for Pluto's loop, read on 2026-11-19 in Claude Code's experimental
  [Code Mode](https://code.claude.com/docs/en/code-mode): the model writes a short script that
  makes several tool calls at once (in parallel, one result feeding the next) and returns only what
  it needs to read. Codex has a similar mode. It could save turns and context
  ([ADR-0062](adr/0062-engines-plutos-loop-and-their-seams.md)), but Anthropic publishes no
  figures: it earns its place only on the bench ([ADR-0037](adr/0037-how-the-harness-is-judged.md)).
  Its limits:
  - Pluto has no Node, so an interpreter embedded in Rust: a new dependency, the owner's call and
    an ADR.
  - Each call the script makes passes the sandbox's checks
    ([ADR-0035](adr/0035-the-sandbox-and-the-vault.md)), not only the script: a review of the
    script cannot see values computed while it runs.
  - It is switched per model profile, since small local models write such scripts badly.
  - It does not reach the Claude Code engine ([ADR-0062](adr/0062-engines-plutos-loop-and-their-seams.md)):
    Claude Code's Code Mode refuses `-p` and mods that check tool calls.

## Known debt

In [`debt.md`](debt.md), each item with why it stays and what follows it.
