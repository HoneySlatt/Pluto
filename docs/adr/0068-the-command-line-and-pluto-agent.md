# 0068. The command line reaches `pluto-agent` by its socket, and follows it by its log

- Status: Accepted; superseded in part by [0073](0073-permissions-approvals-and-provenance.md) (how
  an approver is named) and [0078](0078-commands-recognised-for-24-hours.md) (how long a command's id
  is remembered)
- Date: 2026-12-13

## Context

At Stage 3, `pluto-agent`'s command line runs a brief, lists and follows sessions, answers
approvals and shows the inspector ([ADR-0042](0042-a-cli-first-the-tui-with-the-assistant.md)),
from a terminal, a script or a lead agent. Each session runs in its own systemd unit, never the
command line's child; its log's lock says it is live; its control socket's path is recorded in its
folder; only a person gives the approvals a person keeps
([ADR-0043](0043-each-session-in-its-own-unit.md)). An idle session's process stops after a few
minutes and resumes from its log ([ADR-0062](0062-engines-plutos-loop-and-their-seams.md)), so
most sessions are stopped at any moment. A resumed agent's first event comes within 2 seconds
([ROADMAP](../ROADMAP.md#quality-bar)). The log is the buffer of every reader
([ADR-0059](0059-ownership-cancellation-and-limits.md)).

Codex's command line speaks the same protocol as its GUI, over a control socket of mode 0600 in a
folder of mode 0700, and rejects approvals when not interactive. OpenCode deduplicates a prompt
sent twice by its id.

## Decision

The owner's decision of 2026-12-13.

**One Unix socket per session**, with a short name, in the session's own runtime folder
([ADR-0063](0063-plutos-name-and-its-data-folders.md)), mode 0600 in a folder of mode 0700. It
speaks the protocol's agent part ([ADR-0067](0067-plutos-protocol.md)). Windows' and macOS' forms
come at Stage 8.

**A stopped session is started by whoever sends it a command**, as a service unit of type
`notify`: the start returns once the agent listens, with no polling. Its start is measured against
the resume budget.

**Following a session reads its log**, at the follower's own pace. The socket carries commands, a
coalesced notice that the log's head reached a sequence number, and, if M2.1 keeps a message's
streamed pieces out of the log, those pieces, which a follower that lags simply misses. A stopped
session is read from its files alone. No file watcher is needed.

**Each command carries a UUID its client chose.** The command line makes one per call and accepts
one given for a retry. `pluto-agent` keeps each command's id with the entry it caused; the same id
again returns the first result; the same id with other content is refused with
`protocol-command-id-reused`. The set of ids seen is rebuilt from the log when the agent starts,
bounded by it.

**Approvals.**
- One that an agent's brief grants it is accepted within that grant, bound to one call and to the
  hash of its typed action, and used once.
- One that only a person may give is not taken on the socket until Stage 3's person channel exists:
  the session waits, and the command line exits with its "a person must act" code
  ([ADR-0061](0061-the-interfaces-languages.md)).
- Who approved is named from the caller's pid and unit, which the kernel gives (`SO_PEERCRED` and
  the caller's control group), never from what the caller says.

## Alternatives considered

- **A subscription pushed over the socket to each follower**: more immediate. But the agent keeps
  a queue per follower and cuts those that lag, while the log already holds everything.
- **Following by a file watcher**: no socket needed for following. But one API per platform, and
  commands need the socket anyway.
- **The command line as the session's parent**: no unit to start. But ADR-0043 rejected it: a
  closing terminal or a returning script would end the session.
- **Free-form command ids**: any client may name its commands. But two scripts that number from 1
  would take each other's commands for retries.

## Consequences

- `pluto-agent` is a `notify` service; its start's cost is measured with Stage 3's budgets.
- The inspector and the follower are readers of the log, in `pluto-session`.
- The socket's notices cost nothing at rest: none is sent when the log does not change.

## Validation and reconsideration

Reviewed reasoning. The checks, at Stage 3: a command to a stopped session starts it and is answered
within the resume budget; ten followers do not slow the agent; a follower that stops reading never
blocks it; a command retried after a dropped connection acts once; an id reused with other content
is refused; a person-only approval is refused on the socket; the approver is named from the kernel.

A new decision would be proposed to the owner if the unit's start exceeds the resume budget, or if
following by reading the files lags behind the model's stream.
