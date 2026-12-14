# Plan

What is being worked on now: the milestones of the current stage, their status, how each one is
checked. Direction beyond this stage is in [`ROADMAP.md`](ROADMAP.md); decisions are in
[`adr/`](adr/README.md); the stages done are in [`history.md`](history.md); the known debt is in
[`debt.md`](debt.md). A *stage* is a step of the roadmap; a *milestone* is a small, verifiable step
of a stage.

Every milestone ends with the definition of done in [`AGENTS.md`](../AGENTS.md#definition-of-done).

## Current

- **On 2026-11-15 Pluto became a harness** ([ADR-0030](adr/0030-pluto-becomes-a-harness.md) and
  after); Stage 1 is closed by its [audit](audits/2026-11-18-stage-1.md) and its fixes.
- **Stage 2 runs.** [M2.0](#m20--the-new-foundations-architecture)'s four milestones are done
  (M2.0a to M2.0c in [`history.md`](history.md#stage-2--the-bench-and-the-session-log-in-progress));
  M2.1 is next; M2.2, which writes no code, may run beside it.
- The owner's desktop is out of order since 2026-12-12: work goes on on a Steam Deck, without the
  fork. What needs either waits ([`debt.md`](debt.md#waits-for-the-owners-desktop)).
- The egui client and the Android app are frozen except fixes, the fork changes only on the
  owner's word, until Stage 5 ([ADR-0038](adr/0038-a-new-foundation-beside-the-fork.md)).
- What Pluto asks of uwui is in [`uwui-needs.md`](uwui-needs.md); the owner expects uwui before
  Stage 3.
- **The owner's steps**, which no agent can take: switch to the NixOS change that turns the fork's
  telemetry off (prepared on 2026-11-18); turn on GitHub's private vulnerability reporting; copy the
  fork's branch `pluto` off the machine and back up `~/.pluto` before Stage 5's import; the HP's
  figures, before M2.1 ([`measurements.md`](measurements.md#the-hp)); allow only squash merges
  ([ADR-0055](adr/0055-outside-contributions-under-a-dco.md)).
- Codex's sandbox code is copied only into a crate under Apache-2.0 alone, or the sandbox is
  written after reading it ([ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md)).

## Status

| Milestone | Goal | Status |
|---|---|---|
| M2.0a | The frozen client apart, the dependencies' direction checked, the way in for contributors | Done |
| M2.0b | The crates, their seams as contracts, a recipe to add a provider, a tool or an engine | Done |
| M2.0c | The data's folders, identifiers, the durable write, the protocol's versions | Done |
| [M2.0d](#m20d--trust-and-what-pluto-loads) | Permissions, the trust gate, what Pluto loads, its Nix packages | Done |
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

The new foundation's parts, boundaries and ways to extend it, written and checked before its
crates, in four milestones, each a design session ending in ADRs. M2.0a to M2.0c are in
[`history.md`](history.md#stage-2--the-bench-and-the-session-log-in-progress).

#### M2.0d — Trust and what Pluto loads

- **Goal.** Nothing a project, a tool or a model brings runs, or reaches a secret, without the
  owner's go.
- **Done** on 2026-12-14, a design session without code.
  - Decided by the owner, after a survey of Codex, goose, Zed, OpenCode and Claude Code and a
    challenger: the sandbox from an empty root, `.git` read-only and git as typed actions, never the
    user's runtime folder, the buses, systemd or the Nix daemon, the network only through Pluto's
    proxy, the engines apart from their tools
    ([ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md), which supersedes ADR-0009's chain);
    permissions as typed actions, the sandbox the boundary of a script, outward actions only to
    targets the owner named, provenance set by code
    ([ADR-0073](adr/0073-permissions-approvals-and-provenance.md)); a trust gate the engines
    included, `AGENTS.md` only and a fixed order, hooks in Pluto's format that fail closed, the
    declaration of a skill's or server's reach as its sandbox
    ([ADR-0074](adr/0074-what-pluto-loads-and-the-trust-gate.md), which supersedes ADR-0046); a
    home-manager module, and Pluto's own pinned copy of each engine's CLI
    ([ADR-0075](adr/0075-plutos-nix-packages-and-the-engines-clis.md)).
  - Delivered: the [trust map](trust-map.md), through seven challenges of the design and the map;
    `AGENTS.md`, the ROADMAP and this PLAN under their limits; the ideas moved to
    [`ideas.md`](ideas.md).
  - The challenges reproduced sixteen escapes on the Steam Deck, which shaped ADR-0072 to
    ADR-0074. The owner chose after them: engines' project files masked always, images only from
    an exact URL in content the model did not shape. A sandbox's start: about 5 to 6 ms
    ([measured](measurements.md#a-sandboxs-start-m20d), disturbed).
  - Not verified: no code exists, so nothing is measured but that start; each ADR names its
    checks, and the trust map lists them by step. The seventh, read-only review's four paths
    (sockets in bound folders, programs git's configuration names, a project's other secrets, broad
    home grants) are closed in the text, not reviewed again: each round found finer cases, so the
    owner closed the milestone there, and M2.3's sandbox tests check them.

### M2.1 — The session log's format

- **Goal.** One versioned format holds any session from any engine, and the context a model
  receives is a view of it.
- **Decided first.** The encoding, the entries and how a torn write is repaired: options put to
  the owner, then an ADR. The entries hold, from the first line, what
  [ADR-0065](adr/0065-the-session-logs-lasting-rules.md) lists (intent and outcome paired, the
  client's id, a gapless sequence, classes, the parent and its time limit, an engine's unknown
  event kept raw), and what M2.0d added: the engine's CLI's store path, the sandbox's walls each
  run had, each typed action with its class, provenance and
  approval, a session's exposure ([ADR-0073](adr/0073-permissions-approvals-and-provenance.md)),
  each loaded file's digest ([ADR-0074](adr/0074-what-pluto-loads-and-the-trust-gate.md)).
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
  - Which tasks grade from outside the agent's process, so that its code cannot fool a check
    ([trust map](trust-map.md)).
  - What of the briefs may sit in this public repository: a manifest of ids and hashes with the
    briefs kept on the machine, tasks from public repositories only, or another way.
  - The decisions put to the owner one at a time, then an ADR.
- **Done when.** The ADR is accepted.
- **How to test.** By reading, and by a check of each chosen task: its hidden checks fail at its
  base commit and pass on the commit that closed it.
- **Measured.** Each candidate set's resolution, estimated from its size; a run's cost per model.
- **By hand.** The owner's choices.

### M2.3 — The bench's runner

- **Goal.** One command runs one task with one engine and one model, in a sandbox, and grades it.
- **Delivers.**
  - `pluto-bench`: the task's workspace at its base commit, in `pluto-sandbox`'s first form, as
    [ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md) draws it, its checks those of the
    [trust map](trust-map.md) marked M2.3; no network but the model's: the fake model inside, a
    local Ollama's port named, or for frontier models (M2.5) a list of hosts. Each run in its own
    unit, which dies with the runner ([ADR-0043](adr/0043-each-session-in-its-own-unit.md)), each
    engine with its own home and the task's trust entry
    ([ADR-0074](adr/0074-what-pluto-loads-and-the-trust-gate.md)). Results written durably.
  - The engines run headless: Claude Code (`claude -p --output-format stream-json`), Codex
    (`codex exec --json`) and OpenCode (`opencode run`), each also on local models through Ollama.
    Pluto's own loop joins in Stage 3.
  - The hidden checks run after the agent stops, in a fresh sandbox, with the base commit's
    configuration and no network, out of the agent's reach ([trust map](trust-map.md)).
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

Ideas outside the current work are in [`ideas.md`](ideas.md).

## Known debt

In [`debt.md`](debt.md), each item with why it stays and what follows it.
