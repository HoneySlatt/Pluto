# 0083. The order of the stages from Stage 2: the vendors' agents before Pluto's loop

- Status: Superseded by [0087](0087-pluto-follows-t3-code-with-its-own-client.md); supersedes in part [0039](0039-the-order-of-the-stages.md) (the order of the
  stages; where Stage 1's recordings go), and [0038](0038-a-new-foundation-beside-the-fork.md),
  [0057](0057-the-new-foundations-crates-in-five-checked-layers.md) and
  [0075](0075-plutos-nix-packages-and-the-engines-clis.md) (the stage each names for a piece of
  work)
- Date: 2026-12-14

## Context

[ADR-0039](0039-the-order-of-the-stages.md) ordered the stages: the bench and the log (2),
`pluto-agent` with Pluto's loop (3), the vendors' engines (4), the server (5), the uwui client (6),
the assistant (7), going public (8). [ADR-0042](0042-a-cli-first-the-tui-with-the-assistant.md) gave
Stage 3 a command line and moved the TUI to Stage 7.

[ADR-0079](0079-pluto-drives-the-vendors-agents-first.md) drives the vendors' agents first and
Pluto's loop second, and [ADR-0082](0082-what-the-bench-is-for.md) gives the bench new roles. Where
Stage 2 stands on 2026-12-14: M2.0 is done; M2.1 (the log) is being built, `pluto-log` holding its
line, envelope, kinds, header, scan and views; M2.2 (the bench's tasks) is paused with a draft ADR;
M2.3 to M2.5 are planned.

## Decision

The owner's decision of 2026-12-14. **The stages, in order:**

1. **Stage 1**, the ground measured and triaged: closed.
2. **Stage 2, the bench and the session log.**
   - M2.1, the log's format: unchanged.
   - M2.2, the bench's tasks and budget: resumed on ADR-0082's roles.
   - M2.3, the bench's runner: unchanged, but for Antigravity added beside Claude Code, Codex and
     OpenCode; it drives the engines as shipped.
   - M2.4, a subset of Terminal-Bench: out of Stage 2, to the ideas.
   - M2.5 becomes the reference: Claude Code, Codex and Antigravity as shipped, on the owner's
     tasks; the gate's baseline and the first routing table.
3. **Stage 3, `pluto-agent` and its command line, on the vendors' agents**: Claude Code, then Codex,
   then Antigravity; the sandbox, the vault, the permissions, the trust gate, the delegation object;
   the gate on the vendors' versions; the fallback for Claude Code driven interactive. Its exit: the
   owner's delegated tasks run through it every day.
4. **Stage 4, Pluto's loop and the other engines**: the loop, the switch and the Claude gateway
   measured against Claude Code; the ACP engines (OpenCode, Mistral Vibe, Grok Build, Kimi Code,
   Qwen Code, DeepSeek Harness); the mod's measured additions; quotas and exact costs; cross-agent
   review.
5. **Stage 5**: the server, the protocol, pairing, the scheduler, the owner's inbox; the base of the
   uwui client and the Android app on them; the history imported; the fork stopped.
6. **Stage 6**: the uwui client completed: the chat, the dashboard, design.
7. **Stage 7**: the personal assistant, and the TUI.
8. **Stage 8**: going public.

**Stage numbers in ADRs written before this one**, as
[ADR-0047](0047-stage-numbers-in-adrs-before-the-reordering.md) did for an earlier order: where an
ADR names Stage 3 for Pluto's loop or its crates (`pluto-model`, `pluto-loop`, `pluto-providers`,
`pluto-engine-loop`), read Stage 4; where it names Stage 4 for Claude Code, Codex or Antigravity,
their drivers and crates, `engines.toml`, or the recordings Stage 1 left for them, read Stage 3. A
crate for an engine [ADR-0079](0079-pluto-drives-the-vendors-agents-first.md) drops is not built.

The rest of ADR-0039 holds: Stage 1 closed and what it left moved, the rivals' campaigns from
Stage 5.

## Alternatives considered

- **ADR-0039's order**: the loop before the engines. But the loop cannot carry work on a Claude
  plan, which would wait a stage longer.
- **The loop and the Claude gateway in Stage 3, Antigravity in Stage 4**: the owner's idea measured
  sooner. But a heavier Stage 3, and the gateway built before Claude Code as shipped is steady.
- **Terminal-Bench's subset kept in Stage 2**: a public check of the runner. But quota spent on a
  reference neither the gate nor the routing needs.

## Consequences

- The ROADMAP's stages and the PLAN's milestones follow this ADR.
- M2.1 resumes as it was; M2.2 resumes on ADR-0082.
- Stage 3 grows: three engines on three interfaces beside the sandbox and the permissions. Its
  milestones are planned at its start; Codex needs a converter into the log, which M2.1 does not
  build.
- Terminal-Bench's subset waits in [`ideas.md`](../ideas.md), for when the loop's growth asks for a
  public reference.

## Validation and reconsideration

Reviewed reasoning. A new decision would be proposed to the owner if Stage 3 cannot reach daily use
on Claude Code and Codex, or if a vendor's change makes the loop the only route for a large share
of the owner's work before Stage 4.
