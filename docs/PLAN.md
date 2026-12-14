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
  (in [`history.md`](history.md#stage-2--the-bench-and-the-session-log-in-progress));
  M2.1 is being built; M2.2, which writes no code, may run beside it.
- **On 2026-12-14 the owner chose to drive the vendors' agents first**, Pluto's own loop second
  ([the session below](#the-engines-design-session-of-2026-12-14)): Stage 3 now moves the owner's
  work onto Claude Code, Codex and Antigravity under Pluto; the loop comes at Stage 4.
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
| M2.0d | Permissions, the trust gate, what Pluto loads, its Nix packages | Done |
| [M2.1](#m21--the-session-logs-format) | One versioned format holds any session; the context is a view of it | Built; closing |
| [M2.2](#m22--the-benchs-tasks-and-budget) | The owner has chosen what the bench runs and what it may spend | Paused; resumes on ADR-0082 |
| [M2.3](#m23--the-benchs-runner) | One command runs a task with an engine and a model, sandboxed, and grades it | Planned |
| [M2.5](#m25--the-reference) | Claude Code's, Codex's and Antigravity's figures: the gate's baseline, the first routing table | Planned |

## Stage 2 — The bench and the session log

Pluto measures any engine on the owner's own work, to gate the vendors' versions and choose the
engines ([ADR-0082](adr/0082-what-the-bench-is-for.md)), and fixes the format every session writes
from Stage 3 on ([ADR-0033](adr/0033-one-pluto-agent-process-per-session.md)). M2.4, a subset of
Terminal-Bench, left the stage for [`ideas.md`](ideas.md)
([ADR-0083](adr/0083-the-order-of-the-stages-from-stage-2.md)).

### The engines' design session of 2026-12-14

- **Why.** M2.2 found that a Claude plan runs only inside Claude Code; Pluto is built to run on
  plans, not on API keys bought for Claude or GPT, so its own loop could carry little of the work.
- **Done**, without code: surveys of every engine the owner wants from the vendors' pages of the
  day ([`vendors.md`](vendors.md)), a challenger, then the owner's eight decisions:
  [ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md) (the vendors' agents first, a small
  loop of Pluto's second, its growth rules, the switch, the Claude gateway as a measured experiment,
  Claude Code as shipped, Codex's own sandbox nested, Antigravity through ACP, the fallback if `-p`
  turns bare), [ADR-0080](adr/0080-a-vendors-session-resumes-from-its-own-file.md) (resume),
  [ADR-0081](adr/0081-the-engines-sandboxes-and-what-leaves-the-machine.md) (the engines' sandboxes
  and telemetry), [ADR-0082](adr/0082-what-the-bench-is-for.md) (the bench),
  [ADR-0083](adr/0083-the-order-of-the-stages-from-stage-2.md) (the stages). The trust map follows.
- **Not verified**, for want of a real turn: the gateway, the interactive fallback, the nesting of
  Claude Code's sandbox; each is a test of its stage.
- **The owner's step**: a written question to Anthropic on the gateway, if the owner chooses.

### M2.0 — The new foundation's architecture

The new foundation's parts, boundaries and ways to extend it, written and checked before its
crates, in four milestones, each a design session ending in ADRs, all done: they are in
[`history.md`](history.md#stage-2--the-bench-and-the-session-log-in-progress).

### M2.1 — The session log's format

- **Goal.** One versioned format holds any session from any engine, and the context a model
  receives is a view of it.
- **Decided** on 2026-12-14 by the owner, after a survey of Codex, OpenCode, goose, Zed and Claude
  Code and a challenger: checksummed JSON Lines, one entry per finished block, the effects Pluto
  runs apart from those an engine reports, a torn segment sealed and never changed, streamed
  pieces out of the log, blobs by SHA-256 over 32 KiB, zstd's form fixed and its compressor left
  to Stage 3, a resume point in each segment's header
  ([ADR-0076](adr/0076-the-session-logs-format.md)); a command's id recognised for 24 hours
  ([ADR-0078](adr/0078-commands-recognised-for-24-hours.md)).
- **Delivers.**
  - `crates/pluto-log`, pure: the line and its CRC, the envelope, the kinds, the header, the
    validation, the context view and the thread view
    ([ADR-0057](adr/0057-the-new-foundations-crates-in-five-checked-layers.md)).
  - `crates/pluto-session`: the one writer under its lock, its batches and syncs, never cut by a
    cancel ([ADR-0059](adr/0059-ownership-cancellation-and-limits.md)); the repair on opening; the
    blobs; a reader from a seq; the redaction.
  - A converter from Stage 1's recordings (Claude Code's `stream-json`, Grok's ACP) into logs of
    origin "converted", the first code of `pluto-engine-claude` and `pluto-engine-acp`; what both
    share (the mapper's output, the recordings' reader) in `pluto-engine`, created early for it.
- **Precision** of 2026-12-14, after ADR-0080: each segment's resume point also carries the
  engine's own session id, from which a vendor's engine resumes; an absent field reads as none.
- **Where it stands.** Built and checked by two fresh reviews, whose findings are fixed; the
  figures, the documents, the closing review and the push remain. Version 1 has no kind yet for a
  vendor's per-turn cost, a quota or a handoff: Stage 3 defines them ([`debt.md`](debt.md)).
- **Done when.** Each real recording converts into a log whose thread view gives its reference
  exactly. Each synthetic recording passes its scenario's assertions, ported from
  `scenarios.ts`, and matches a reference written before the converter by an agent that never saw
  it, marked provisional: "exactly" stays unverified for them until the fork returns
  ([`debt.md`](debt.md)). The tests cover what ADR-0076 lists.
- **How to test.** `cargo test -p pluto-log -p pluto-session`, and the converters' tests, in
  `scripts/check.sh`.
- **Measured.** An append's time, its `fsync` included, on the Steam Deck; the desktop's and the
  HP's wait for those machines. A log's size per turn on the converted recordings, against the
  storage budget of 25 MiB a day ([ROADMAP](ROADMAP.md#quality-bar)).

### M2.2 — The bench's tasks and budget

- **Goal.** The owner has chosen what the bench runs and what it may spend.
- **Paused** on 2026-12-14 for the engines' design session; its survey and a draft ADR-0077 are on
  the branch `m2.2-bench-tasks`. Next: rewrite the draft on
  [ADR-0082](adr/0082-what-the-bench-is-for.md)'s roles (the gate's canaries, Claude's paid from a
  plan's included API credits; the routing; the loop's reference), apply its open list, have it
  reviewed again, merge.
- **Delivers.**
  - A survey of the owner's saved briefs and their hidden checks: how many, from which projects,
    which kinds of work, which still replay at their base commit, how long their checks run.
  - A proposal: the task set and its size against the noise (how many tasks resolve which
    difference); runs per task; the models; the monthly budget; which account each frontier run
    uses, under each provider's terms.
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
  - The engines run headless, as shipped: Claude Code (`claude -p --output-format stream-json`),
    Codex (`codex exec --json`) and OpenCode (`opencode run`), each also on local models through
    Ollama; Antigravity (`agy -p`), on the fake model or Ollama if its custom endpoint reaches them,
    otherwise on the owner's runs only, said so.
    Pluto's own loop joins in Stage 4.
  - The hidden checks run after the agent stops, in a fresh sandbox, with the base commit's
    configuration and no network, out of the agent's reach ([trust map](trust-map.md)).
  - A versioned results file per run: the grade, tokens in, cached and out, the cost at list
    prices, the time, turns and tool calls, and a fingerprint of the environment (engine, model,
    versions, machine, load). Repeats summed with their confidence intervals.
  - Each run's transcript kept; Claude Code's converted into a log by M2.1's converter.
- **Done when.** In CI, each engine that takes a chosen endpoint runs a task end to end on the
  fake model; a passing and a failing task are graded right; the same run twice gives the same grade; the fingerprint changes
  with the engine's version; a task whose process starts a grandchild that calls `setsid`, then is
  cancelled, leaves no process behind ([ADR-0059](adr/0059-ownership-cancellation-and-limits.md)).
  If the runner writes diagnostics, it does so through the size-capped writer
  ([ADR-0060](adr/0060-errors-with-stable-string-codes-and-diagnostics.md)), with its test.
- **How to test.** `cargo test -p pluto-bench`, and the fake model's runs, in `scripts/check.sh`.
- **Measured.** The runner's own cost per run, in time and memory, so that it biases no figure.

### M2.5 — The reference

- **Goal.** Claude Code's, Codex's and Antigravity's figures on the owner's tasks: the gate's
  baseline and the first routing table ([ADR-0082](adr/0082-what-the-bench-is-for.md)).
- **Delivers.**
  - Campaigns of Claude Code, Codex and Antigravity as shipped, and OpenCode on cheap and local
    models, on M2.2's tasks and models. Agents run the local models through Ollama, by hand. The
    frontier models are the owner's runs, within the month's budget.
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
