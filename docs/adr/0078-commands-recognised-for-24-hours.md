# 0078. A command's id is recognised for 24 hours

- Status: Accepted; supersedes in part [0068](0068-the-command-line-and-pluto-agent.md) (how long
  a command's id is remembered)
- Date: 2026-12-14

## Context

[ADR-0068](0068-the-command-line-and-pluto-agent.md) gives each command a UUID its client chose.
`pluto-agent` keeps each id with the entry it caused. The same id again returns the first result;
the same id with other content is refused. The set of ids seen "is rebuilt from the log when the
agent starts, bounded by it". The bound is therefore the whole log.

An idle agent stops and resumes from its log, within 2 seconds on the high tier
([ROADMAP](../ROADMAP.md#quality-bar)). A session of 100,000 entries weighs 0.4 to 0.7 GB, going by
Codex's and Claude Code's sizes per entry. Reading all of it to rebuild the ids would break that
budget. Codex could not resume a 3 GB rollout whose useful part was 20 MB (openai/codex#25215).
[ADR-0076](0076-the-session-logs-format.md) puts a resume point in each segment's header. That
point needs a bounded set of commands to carry.

A client retries a command after a dropped connection, within seconds or minutes.

## Decision

The owner's decision of 2026-12-14.

**Each command's id is unique to its client, a UUID**, given by the client and never derived. The
command line makes one per call and accepts one given for a retry.

**`pluto-agent` records each command it accepts** as a `command` entry: its id and the SHA-256 of
its content. The entries it causes name the id.

**For 24 hours after that entry**:
- the same id with the same content returns the first result, never a second effect;
- the same id with other content is refused with `protocol-command-id-reused`.

**After 24 hours**, the id is no longer looked up, and the command is taken as a new one.

**At start**, the set is rebuilt from the last segment's resume point, which lists the commands of
the last 24 hours with their digests, and from the entries after it.

## Alternatives considered

- **Every id since the session's start** (ADR-0068 as written): a retry is recognised however late
  it comes. But the set grows without end. Either it is copied into each header, or the whole log
  is read at each resume.
- **No resume point**: the format stays simpler. But version-1 logs, which are never migrated,
  would be read whole forever.

## Consequences

- A client that retries more than 24 hours after its first attempt acts twice. The command line
  says so in its documentation of retries.
- The rest of ADR-0068 stands: the socket, following a session by its log, the approvals.

## Validation and reconsideration

Reviewed reasoning. Tested at Stage 3, on fakes:
- a command retried after a dropped connection acts once;
- an id reused with other content is refused;
- after a restart, both still hold within the 24 hours;
- an id older than 24 hours is taken as new.

A new decision would be proposed to the owner if a client needs to retry across a longer outage,
such as a device offline for days at Stage 5.
