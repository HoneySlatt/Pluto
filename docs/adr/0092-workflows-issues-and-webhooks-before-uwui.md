# 0092. Everything but 1Password before uwui

- Status: Accepted; supersedes [0091](0091-workflows-issues-and-webhooks-wait-for-uwui.md); amends
  [0087](0087-pluto-follows-t3-code-with-its-own-client.md) (what the client gets before uwui);
  amended by [0093](0093-no-guest-links.md)
- Date: 2026-12-24

## Context

Stage B gives the desktop client every feature of T3's own client that the owner did not cut
([inventory](../parity/t3-v0.1.17.md)). [ADR-0091](0091-workflows-issues-and-webhooks-wait-for-uwui.md)
had put off its largest lot, workflows, issues and webhook tasks, to the client on uwui: the owner
does not use them today, and their screens will be drawn twice. The same day the owner weighed it
again, along with voice, several environments at once and guest links.

## Decision

- Workflows, issues, a webhook task's deliveries and signature, dictation and reading aloud, several
  environments at once and guest links are all built on egui, in Stage B.
- **1Password** (half of row 3.14 of the inventory) is cut, on uwui too: it is the only password
  manager T3 reads, and the owner does not use it. A 1Password reference written elsewhere is named
  and sent back untouched.

The move to uwui then starts from a client that has everything, and compares screen with screen.

## Alternatives considered

- **Leave the features nobody uses today to uwui** (ADR-0091): the least work before the pause, and
  each screen drawn once. Rejected by the owner, who wants nothing left open when the move starts.

## Consequences

- Stage B grows by its largest lots, and their screens will be drawn a second time on uwui. What can
  live in `pluto-core` goes there, so that only the drawing is written twice.

## Validation and reconsideration

Reconsider if a stable release of T3 changes one of them while it is being built.
