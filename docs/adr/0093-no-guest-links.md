# 0093. No guest links

- Status: Accepted; amends [0092](0092-workflows-issues-and-webhooks-before-uwui.md) (guest links)
- Date: 2026-12-24

## Context

A guest link shows one thread to one person in their browser, without an account; what they write
waits for the owner's approval. [ADR-0092](0092-workflows-issues-and-webhooks-before-uwui.md) had
them built in Stage B. T3 Code's server only creates such a link on a host name of T3 Connect, its
hosted cloud, which Pluto leaves out ([inventory](../parity/t3-v0.1.17.md), group 6).

## Decision

Guest links are cut, on uwui too. The client has no control for them; what it receives about a
shared thread is kept and never dropped, as for any event it does not use.

## Alternatives considered

- **T3 Connect for this feature alone**: little code. Rejected: an account with T3, and the shared
  thread passes through its servers.
- **A host name of the owner's own**: nothing passes through T3. Rejected: part of the server would
  face the Internet, and the change to T3's code would have to follow each of its releases.

## Consequences

- A thread is shown to someone else by its files or its text, not live.

## Validation and reconsideration

Reconsider if T3 lets a server create guest links on a host name of its own.
