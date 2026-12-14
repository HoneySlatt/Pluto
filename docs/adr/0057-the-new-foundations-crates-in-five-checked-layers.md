# 0057. The new foundation's crates, in five checked layers

- Status: Accepted; superseded in part by [0083](0083-the-order-of-the-stages-from-stage-2.md) (the stage it names for a piece of work)
- Date: 2026-12-13

## Context

The new foundation grows in the root workspace from Stage 2
([ADR-0053](0053-the-frozen-code-in-a-workspace-of-its-own.md)). M2.0b decides its crates before
the first one, so that a newcomer finds where each part lives and the harness can change without a
rewrite. `scripts/dependency-direction.py` already refuses a dependency on a higher layer of
`dependency-direction.toml`; until now the table held one layer, Stage 1's tools.

What the field shows, read on 2026-12-13 (sources in the
[M2.0b survey](#validation-and-reconsideration)):

- **Codex**, 176 crates. Its `codex-core` "has become bloated"; its guidance said "resist adding
  code to codex-core", and config, tools, skills and plugins were pulled out of it late (PRs
  [#11389](https://github.com/openai/codex/pull/11389),
  [#15923](https://github.com/openai/codex/pull/15923)). Its protocol crate asks for "minimal dependencies" yet depends on tokio. It
  checks direction only through `deny.toml`'s bans with `wrappers` (reqwest).
- **Zed**, 246 crates, no layering check; it inverted its provider dependencies twice
  ([#25503](https://github.com/zed-industries/zed/pull/25503),
  [#53270](https://github.com/zed-industries/zed/pull/53270)).
- **goose**, 15 crates; it moved its provider contract and its loop into reusable crates in
  2026-08 to 11.
- **OpenCode** writes its layering (schema, protocol, core, server) in its `AGENTS.md` and enforces
  part of it with import-boundary tests.

Pluto's own rules ask that the formats, the protocol and the loop's logic do no I/O, so that they
replay, fuzz and port ([`history.md`](../history.md#m20b--the-parts-and-their-seams)), and that no
third-party type enters a format or the protocol ([ROADMAP](../ROADMAP.md#quality-bar)).

## Decision

The owner's decision of 2026-12-13.

**A crate per part that has its own reason**: its own dependencies, its own contract, or a
dependency it fences. About 30 by Stage 5. **A crate is created with its first code, never
before.** Names keep the `pluto-` prefix until the public name is decided (M2.0c); a rename is
mechanical while no path is fixed.

**Five layers, lowest first.** A crate depends only on crates of its own layer or a lower one.

1. **The core layer, pure.** No I/O, no async runtime, no reading of the clock, no randomness, no
   fresh identifier: the time, randomness and new ids come in as inputs.
   - `pluto-base` (M2.0c): Pluto's time type over jiff ([ADR-0054](0054-the-root-workspaces-rules.md)),
     the error-code type ([ADR-0060](0060-errors-with-stable-string-codes-and-diagnostics.md)),
     `Secret<T>`.
   - `pluto-log` (M2.1): the session log's format and the only persisted types of a session;
     encode, decode, the repair of a torn tail as a function of bytes; the context view and the
     thread view (the log as a person reads it).
   - `pluto-protocol` (designed at M2.0c, created at Stage 3): the protocol's types, versions and
     capabilities.
   - `pluto-model` (Stage 3): model profiles, the quirks table, the request and stream types the
     providers and the loop work with, never persisted, and the provider client's contract. The models.dev registry is a versioned
     data file read at start, never compiled in.
   - `pluto-engine` (Stage 3): the engine, host-services and tool contracts, in plain types.
   - `pluto-loop` (Stage 3): Pluto's loop as a state machine
     ([ADR-0062](0062-engines-plutos-loop-and-their-seams.md)).
   - `pluto-client` (Stage 5): the client's model, built from the protocol.
2. **The bench tools**: Stage 1's `pluto-fake-model`, `pluto-input`, `pluto-measure`,
   `pluto-recording`, unchanged. They sit above the core so that the core never depends on them.
3. **The edges**: the one platform boundary, and the wrappers of third-party I/O crates.
   - `pluto-platform` (M2.0c): the data folders; the durable write and the log's one-writer lock,
     portable now and tested on Windows and macOS
     ([ADR-0044](0044-five-platforms-at-going-public.md)); processes, units and shells, Linux's
     side alone until Stage 8, the others a typed "unsupported" error.
   - `pluto-sandbox` (M2.3, for the bench's runs; grown at Stage 3).
   - `pluto-http`, `pluto-mcp`, `pluto-vault` (Stage 3); `pluto-store` (SQLite) and the relay's
     iroh wrapper (Stage 5).
4. **The services.**
   - `pluto-session` (M2.1): a session's folder, its log's one writer under the lock, its reader.
   - `pluto-engine-claude` and `pluto-engine-acp`: created at M2.1 with their pure mapping of the
     vendors' events into the log, which converts Stage 1's recordings; their drivers at Stage 4.
   - `pluto-engine-loop` (Stage 3): Pluto's loop, its providers and its tools, wired as an engine.
   - `pluto-providers` and `pluto-tools` (Stage 3); `pluto-engine-codex` (Stage 4); a Copilot
     engine once Copilot's SDK is known to be drivable from Rust (Stage 4).
5. **The programs.** `pluto-bench` (M2.3); `pluto-agent` (Stage 3), the session's process and the
   command line ([ADR-0042](0042-a-cli-first-the-tui-with-the-assistant.md)); at Stage 5 the
   server, named apart from the fork's `pluto-server` while both run, the relay, the import of the
   fork's history (which leaves with the fork), the uwui client and the Android bindings.

**Public surfaces.** Each crate's root documents its contract; items are `pub(crate)` unless
another crate uses them; no crate is published. The surfaces of Stage 4's and Stage 5's crates are
decided at their stage.

**The direction is checked by machine.**
- `scripts/dependency-direction.py` keeps its rules, and gains two with the first crate of the
  core layer: no third-party crate of a list (tokio, mio, hyper, reqwest, rusqlite, rmcp, iroh and
  the like) anywhere in a core crate's dependency closure; and a scan of the core's sources that
  refuses the disk, the network, processes, the environment, the clock and random sources.
- `deny.toml`'s `wrappers` name, for each third-party crate whose types could leak (the HTTP
  client, rusqlite, rmcp, iroh, agent-client-protocol), the one crate through which it enters.
  They are not used for tokio, which many crates use directly.
- CI checks each core crate alone, so that a feature another crate turns on never hides a defect.

## Alternatives considered

- **A few broad crates** (base, formats, core, platform, agent, server): little to learn. But the
  core grows as Codex's did, nothing keeps I/O out of the formats, and the split comes later at a
  higher price.
- **Very fine crates, Zed's way** (one per provider and per tool, hundreds in all): the best
  incremental builds on a large machine. But hundreds of manifests, slow cold builds on the HP and
  the Steam Deck, and a map no newcomer reads.
- **Discipline by module inside fewer crates**: fewer manifests. But a crate that depends on tokio
  lets every module reach it, and features cannot be kept apart.
- **Stage 1's tools as the lowest layer**, where they were: nothing moves. But every crate may
  depend on the lowest layer, so the core could reach crates that do I/O, and a test build of the
  workspace would turn on their features in the core (`preserve_order` changes the order of a JSON
  object's keys).
- **The log's writer in `pluto-log`**, as M2.1 first planned: one crate for the log. But the writer
  needs the disk and the lock, so the format would leave the pure core.
- **The sandbox at Stage 3 only**: one crate fewer in Stage 2. But M2.3's runs already need
  bubblewrap and a boundary that kills a whole tree.
- **The rule on tokio through `deny.toml`'s `wrappers`**: no script to write. But a wrapper allows
  only a direct dependency; tokio-util, hyper-util, rmcp and iroh use tokio directly, so each would
  be a wrapper, and a core crate could reach tokio through any of them.

## Consequences

- M2.1 delivers `pluto-log` (the format and its views) and `pluto-session` (the writer under its
  lock), and the converter as the first code of `pluto-engine-claude` and `pluto-engine-acp`.
- M2.3 creates `pluto-sandbox`.
- `dependency-direction.toml` holds the five layers now, the layers without crates yet empty; the
  order of crates inside a layer is written in its comments, which review reads.
- More manifests to keep, and one test binary per crate to link, which costs most on the HP.
- `pluto-fake-model`'s and `pluto-recording`'s `serde_json` feature `preserve_order` never reaches
  a core crate's own build or test, since the core never depends on the bench tools.

## Validation and reconsideration

Reviewed reasoning; no crate of the new layers exists yet. Sources, read on 2026-12-13 in the
projects' own repositories: Codex's `codex-rs/Cargo.toml`,
`deny.toml`, its former `AGENTS.md` (commit 5e96aabd) and PRs #11389 and #15923; Zed's
`Cargo.toml`, PRs #25503 and #53270; goose's `crates/` and its oi-kit READMEs; OpenCode's
`AGENTS.md` and `packages/schema/AGENTS.md`. A challenger attacked the first draft; its findings
changed the bench tools' place, the check's mechanism, and the homes of the writer, the sandbox
and the converter.

Living checks: `scripts/dependency-direction.py` in `scripts/check.sh`, with its tests; from the
first core crate, the closure rule and the source scan, each with a test crate that breaks it.

A new decision would be proposed to the owner if a crate's split costs more in build time on the HP
than it saves, measured, or if a part keeps needing changes in several crates at once.
