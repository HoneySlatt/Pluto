# History

The stages that are done, each in a few lines, with its release and its ADRs. The current stage is
in [`PLAN.md`](PLAN.md); the detail of each milestone is in the git history of `docs/PLAN.md`.

## Stage 1 — The ground measured and triaged

2026-11-06 to 2026-11-15. No release. ADRs [0003](adr/0003-what-pluto-is-to-become.md) to
[0029](adr/0029-the-benchs-tools-and-what-a-rivals-figure-holds.md). The owner decided on 2026-11-15
to close it ([ADR-0039](adr/0039-the-order-of-the-stages.md)): its milestones are done or moved
to later stages, and it closes with its stage audit, in `docs/audits/`, and the update of its
dependencies.

Pluto came under the owner's method, changed direction away from T3 Code, measured itself and the
fork, triaged every feature with the owner, cut the client and the phone, recorded agents'
sessions, and built a fake model and a bench to measure its rivals. On 2026-11-15 a design session
made Pluto a harness ([ADR-0030](adr/0030-pluto-becomes-a-harness.md)).

### M1.1 — Under the method

`scripts/check.sh` and CI ([ADR-0012](adr/0012-the-checks-and-ci.md)); `docs/ARCHITECTURE.md`.
Done 2026-11-07.

### M1.2 — Today measured

The client, the fork and its database measured on the fixture, in
[`measurements.md`](measurements.md) ([ADR-0014](adr/0014-how-today-is-measured.md)); six budgets
set ([ADR-0015](adr/0015-the-budgets-set-from-todays-figures.md)). Done 2026-11-07; the HP's
figures wait for the owner's hand.

### M1.3 — The triage

Every feature in [`features.md`](features.md), marked by the owner; the
[specification](specification.md) accepted ([ADR-0018](adr/0018-the-markets-features-and-the-triage.md),
[ADR-0022](adr/0022-the-triage-row-by-row.md), [ADR-0023](adr/0023-the-specification-accepted.md)).
Done 2026-11-10.

### M1.4 — The cuts

What the triage cut left the egui client and the Android app, but three cuts kept until uwui
([ADR-0024](adr/0024-cuts-kept-in-the-egui-client-until-uwui.md)). Done 2026-11-10; its start is to
measure again on an idle machine.

### M1.5 — Agents' sessions recorded

The recorder, the fake agent, the masking and the replay into the fork, in
`crates/pluto-recording` ([ADR-0025](adr/0025-agents-sessions-recorded-and-replayed.md)). Built
2026-11-11; 2 of 11 real recordings made. The nine left move to Stage 4, with the Claude Code
engine and an ACP agent.

### M1.6 — The rivals measured

The fake model service and the rivals' bench
([ADR-0026](adr/0026-the-rivals-measured-how.md) to
[ADR-0029](adr/0029-the-benchs-tools-and-what-a-rivals-figure-holds.md)). M1.6a and M1.6b1 done
2026-11-11 and 2026-11-14, their figures provisional: the machine was loaded. M1.6b2 (the open
rivals and the web chats), M1.6b3 (the long thread, real days) and M1.6c (the vendors'
applications, energy, frames, the bar tightened) move to Stage 5. The branch `m16b2b` holds part
of M1.6b2, pushed unreviewed by Stage 1's audit; it is reviewed and merged with Stage 5's
campaigns.

### Stage 1's audit

2026-11-18 ([`audits/2026-11-18-stage-1.md`](audits/2026-11-18-stage-1.md)). Six crashes on input
from outside, two wrong results and a leak fixed; the fork's analytics, sent to T3 by default,
turned off; the license given Pluto's own notice and the Apache text; the dependencies updated, on
Rust 1.100; the owner's decisions on the branches, the abstraction rule, the protocol's version,
Stage 3's channel, the ADRs' chains, the scenarios and the debt
([ADR-0047](adr/0047-stage-numbers-in-adrs-before-the-reordering.md)); the rest planned in M1.7.

### M1.7 — The fixes of Stage 1's audit

What Stage 1's audit found, fixed, each with the test that failed first: the eight client
defects; seven fuzz targets and the six defects they found
([ADR-0048](adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md)); every client file written
durably off the interface's thread (the owner had asked it of the drafts and left the rest to the
agent, who kept it for all, by the rule that writes are atomic); a Content-Security-Policy for
agents' pages and MCP apps ([ADR-0051](adr/0051-agents-pages-and-mcp-apps-under-a-default-deny-policy.md));
CI running `--apk` ([ADR-0049](adr/0049-the-android-app-checked-in-ci.md), 29 minutes cold, 6
warm); `vendors.md`, which led to Gemini through Antigravity's CLI
([ADR-0052](adr/0052-gemini-through-the-official-antigravity-cli.md)); the light theme's dead
paths deleted; the recordings' masker and leak scan held by mutation tests, all but five
equivalent mutants killed. Its closing review found six more defects, fixed. Done 2026-12-13, on
a Steam Deck: the client's run against the fork waits for the owner's desktop
([`debt.md`](debt.md#waits-for-the-owners-desktop)).

## Stage 2 — The bench and the session log (stopped)

2026-12-13 to 2026-12-24. No release. The owner stopped it, and the harness with it, to follow T3
Code ([ADR-0087](adr/0087-pluto-follows-t3-code-with-its-own-client.md)). M2.0 (the architecture),
M2.1 (the session log: `pluto-log`, `pluto-session`, the engines' converters) and M2.2 (the bench's
tasks, decided) were done; M2.3 (the bench's runner) and M2.5 (the reference figures) were never
started. The code and its documents are whole under the tag `archive/new-foundation-2026-12-24`.

### M2.0a — The repository's base

2026-12-13. The frozen code in `frozen/`, a workspace of its own
([ADR-0053](adr/0053-the-frozen-code-in-a-workspace-of-its-own.md)); the root's rules: no `unwrap`
or `expect` outside tests, one toolchain file, jiff for time
([ADR-0054](adr/0054-the-root-workspaces-rules.md)); outside contributions under the DCO
([ADR-0055](adr/0055-outside-contributions-under-a-dco.md)); the checks and CI
([ADR-0056](adr/0056-the-checks-and-ci.md)). The dependency direction checked, CI on pull requests,
the portable crates on Windows and macOS. Not verified: the sign-off job on a real pull request;
`scripts/fuzz.sh` from `frozen/`; the client against a server, which waits for the owner's desktop.

### M2.0b — The parts and their seams

2026-12-13, a design session without code. A crate per part in five checked layers
([ADR-0057](adr/0057-the-new-foundations-crates-in-five-checked-layers.md)); tokio at the edges
([ADR-0058](adr/0058-tokio-at-the-edges-a-pure-core.md)); ownership, cancellation and limits
([ADR-0059](adr/0059-ownership-cancellation-and-limits.md)); errors with stable string codes
([ADR-0060](adr/0060-errors-with-stable-string-codes-and-diagnostics.md)); the interface's
languages ([ADR-0061](adr/0061-the-interfaces-languages.md)); the engines' chain in one ADR, with
the contracts ([ADR-0062](adr/0062-engines-plutos-loop-and-their-seams.md)). The target in
[`ARCHITECTURE.md`](ARCHITECTURE.md#the-new-foundations-target), the recipes in
[`CONTRIBUTING.md`](../CONTRIBUTING.md#adding-an-agent); a newcomer test
passed in about 15 minutes.

### M2.0c — The data and the protocol

2026-12-14. The name and folders ([ADR-0063](adr/0063-plutos-name-and-its-data-folders.md),
[ADR-0071](adr/0071-the-data-layouts-compatibility.md)), UUID v7
([ADR-0064](adr/0064-identifiers-uuid-v7.md)), the log's lasting rules
([ADR-0065](adr/0065-the-session-logs-lasting-rules.md)), the durable write and the lock
([ADR-0066](adr/0066-the-durable-write-and-the-one-writer-lock.md)), the protocol
([ADR-0067](adr/0067-plutos-protocol.md), [ADR-0068](adr/0068-the-command-line-and-pluto-agent.md)),
who may connect ([ADR-0069](adr/0069-authentication-and-authorization.md)), updates
([ADR-0070](adr/0070-updates-and-migrations.md)). Built: `pluto-base`, `pluto-platform`, the
direction check's purity rules, clippy's refused ways to write, the registry of error codes, the
corpus, `fuzz/`. CI green on Linux, Windows and macOS; a durable write of 4 KiB in 1.56 ms at the
median on the Steam Deck ([`measurements.md`](measurements.md#the-durable-write-m20c)). Not
verified: power loss (reasoning only), a frozen lock holder, the HP's and the desktop's figures.

### M2.0d — Trust and what Pluto loads

2026-12-14, a design session without code, after a survey of Codex, goose, Zed, OpenCode and
Claude Code and seven challenges: the sandbox from an empty root, git as typed actions, the network
only through Pluto's proxy ([ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md)); permissions as
typed actions, outward actions only to named targets, provenance set by code
([ADR-0073](adr/0073-permissions-approvals-and-provenance.md)); the trust gate, the engines
included, and hooks that fail closed ([ADR-0074](adr/0074-what-pluto-loads-and-the-trust-gate.md));
a home-manager module and Pluto's own pinned copy of each engine's CLI
([ADR-0075](adr/0075-plutos-nix-packages-and-the-engines-clis.md)). Delivered the
[trust map](trust-map.md). The challenges reproduced sixteen escapes on the Steam Deck; a sandbox
starts in about 5 to 6 ms ([measured](measurements.md#a-sandboxs-start-m20d), disturbed). The
seventh review's four paths (sockets in bound folders, programs git's configuration names, a
project's other secrets, broad home grants) are closed in the text, not reviewed again; M2.3's
sandbox tests check them.
