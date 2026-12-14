# 0080. A vendor's session resumes from its own file; the log stays the record

- Status: Accepted; supersedes in part [0033](0033-one-pluto-agent-process-per-session.md) (what
  the log is to a session, and how a session resumes)
- Date: 2026-12-14

## Context

[ADR-0033](0033-one-pluto-agent-process-per-session.md) made each session's append-only log its
truth, the context sent to a model a view of it, and had an idle process resume from its log. It
rejected each vendor's own session files as the truth: one format per vendor, each changing with
its CLI.

[ADR-0079](0079-pluto-drives-the-vendors-agents-first.md) puts the vendors' agents first. None of
them takes its context from Pluto: Claude Code resumes from its own session file (`--resume`,
`--fork-session`), Codex from its thread (`thread/resume`, `thread/fork`), an ACP agent from its
own store (`session/load`, `session/resume`). Feeding one Pluto's whole history instead would drop
its own state (its compaction, its subagents' work, its prompt cache) and cost many tokens at each
resume. Pluto's loop alone builds its context from the log.

The log's format is [ADR-0076](0076-the-session-logs-format.md)'s; `pluto-log` already holds the
thread view and the context view.

## Decision

The owner's decision of 2026-12-14.

**The log is the session's record.** Every engine writes the same log: what the owner sees, the
costs, the approvals, the effects Pluto ran, the proofs. A thread looks the same whatever ran it.
Nothing about a session is known to Pluto that is not in its log.

**A vendor's session file is its engine's working state.** The engine writes it in its home, one
per engine, that Pluto owns ([ADR-0075](0075-plutos-nix-packages-and-the-engines-clis.md)); every
write there but the sign-in lands in the session's own overlay
([ADR-0081](0081-the-engines-sandboxes-and-what-leaves-the-machine.md)), so the file lives in the
session's folder, is kept with the log and deleted with it, and counts in the storage budget of
25 MiB a day. Pluto never parses it as a source of truth and never migrates it.

**How a session resumes.**
- A vendor's engine resumes through its vendor's own resume, from that file.
- If the file is lost, refused by a newer version, or the vendor cannot resume, Pluto starts a new
  session with the same engine, given a handoff built from the log's context view. Some of the
  engine's context is lost; the history never is. The log records the handoff.
- Pluto's loop resumes from the log, its context a view of it, as ADR-0033 decided.

**A thread moves between engines by the same handoff**: the switch between a vendor's agent and
Pluto's loop, or a change of vendor, opens a session on the new engine from the log's view.

The rest of ADR-0033 holds: one `pluto-agent` process per session, the same code as a library, the
context a view of the log for Pluto's loop, a change to it a new entry.

## Alternatives considered

- **The log as the only source, the whole history fed to the engine at each resume**: one truth.
  But a vendor's agent loses its own state, and each resume costs the whole context in tokens.
- **A vendor's session files only, no log of Pluto's**: nothing to write. But one format per vendor,
  each changing with its CLI, no common thread, and no way to hand a thread to another engine
  (ADR-0033's reason, still true).
- **The vendor's files left in the vendor's own folders**: nothing to move. But outside the
  session's folder, its storage and its deletion, and shared between the owner's own use of the
  CLI and Pluto's.

## Consequences

- The converters of M2.1 and of each engine turn a vendor's stream into the log; the vendor's file
  beside it is opaque to Pluto.
- The storage budget counts the vendors' files; their size per turn is measured with each engine
  (Stage 3).
- A handoff summary is a component of the engine contract: built by code from the context view,
  never by a model, until the bench shows a model's summary pays.
- The ROADMAP's guarantee "an idle agent's resume within 2 s" is measured per engine, the vendor's
  resume included.

## Validation and reconsideration

Reviewed reasoning; the vendors' resume methods from their pages of 2026-12-14
([`vendors.md`](../vendors.md)). Checked as the engines come: a resume after a kill, after a version
change of the CLI, and after the vendor's file is deleted, each ends with the thread whole in the
log (Stage 3).

A new decision would be proposed to the owner if the vendors' files outgrow the storage budget, or
if a vendor offers to take its context from a client's history.
