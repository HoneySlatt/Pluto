# 0088. Grok runs through T3's Grok Build

- Status: Accepted; supersedes in part [0003](0003-what-pluto-is-to-become.md) and
  [0022](0022-the-triage-row-by-row.md) (Cursor's driver cut) and
  [0025](0025-agents-sessions-recorded-and-replayed.md) (Grok's sessions replayed)
- Date: 2026-12-24

## Context

The old server drove Grok's own command-line tool, with the sign-in the owner made there. T3 Code
has since retired that driver: its threads can be read, not continued. What T3 now calls Grok Build
is its former Cursor driver, which runs Cursor's SDK inside the server, needs a paid Grok Build plan
and has a sign-in of its own. Pluto had cut that driver, so its client hides it, and Grok could not
be reached at all on the new server.

The owner's database holds 91 turns with Grok in 51 threads, the last on 2026-12-07.

## Decision

Pluto uses T3's Grok Build, the driver `cursor`:

- the client offers it under T3's name and lets the owner sign in to it from its settings;
- the retired driver `grok` is no longer offered; its threads stay readable, and say why they
  cannot go on;
- on an older server that still runs `grok`, it stays usable, as in T3's own client;
- the recordings' replay covers Claude alone. Grok's recordings stay under the tag
  `archive/new-foundation-2026-12-24`.

Cursor stays cut as a name and as a program: no other part of it is offered.

## Alternatives considered

- **Grok's tool as a generic ACP agent**: keeps the owner's sign-in. Rejected: T3's generic adapter
  neither answers Grok's own questions nor follows the turns it starts after background work. It
  remains the way back if the owner's plan does not open Grok Build.
- **T3's retired driver carried in Pluto's layer**: nothing changes for the owner. Rejected: code of
  Pluto's to move at each update, against [0087](0087-pluto-follows-t3-code-with-its-own-client.md).
- **No Grok**: the least work. Rejected by the owner.

## Consequences

- The owner signs in to Grok Build once, after the switch. Whether their present plan opens it is
  not known.
- Grok's old threads go on only by handing the conversation over to another agent, Grok Build
  included.
- Cursor's SDK runs in the server's process group and reads `~/.cursor`, which T3 documents.

## Validation and reconsideration

The first real turn with Grok Build is the owner's. If the plan does not open it, propose the
generic ACP agent.
