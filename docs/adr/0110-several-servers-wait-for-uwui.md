# 0110. Several servers on screen wait for uwui; the core is ready for them

- Status: Accepted; postpones a part of [0007](0007-several-servers-and-a-relay.md) (one view of
  every server) and [0099](0099-the-servers-keys-live-in-the-keyring.md) (the keys in the keyring)
- Date: 2026-12-25

## Context

Row 3.17 of the [inventory](../parity/t3-v0.1.17.md) is the threads of several servers in one list.
The desktop client holds one connection, and a change of server forgets everything of the one left:
some 208 of its 274 fields belong to one server. Three ways were weighed, with tests and a
prototype. The owner does not expect a second machine to run a Pluto server before the client on
uwui.

## Decision

The egui client keeps one server at a time. What a client on uwui will need, and that does not
depend on a framework, is built in `pluto-core`:

- **one connection object** for each server: its address, its key in memory, the server's own id
  (`environmentId`), and when a lost server is tried again. The desktop and the phone both use it, in
  place of a version each;
- **the list of several servers' threads**, merged, which names the servers that did not answer.

For the client on uwui: **each server has a whole state of its own, and the window draws one.** No
thread, folder or draft then needs to say which server it is of. Its files on disk are apart by
`environmentId`, never by address: one server may have several.

## Alternatives considered

- **One server in hand, the others only watched.** Cheaper to describe, but opening a row would run
  the change of server that exists: failing tests showed messages lost and a file of one machine
  written on another.
- **T3's way, each thing naming its server.** It touches 183 of the client's 287 files, collides
  with every other work, and goes with egui.
- **All of it now, on egui**, by one whole state for each server: a prototype ran, at 18 MiB for a
  server of 2,300 threads. Not chosen by the owner: no second server is expected before uwui.

## Consequences

- Row 3.17 leaves the inventory: Stage B no longer waits for it.
- A key pasted in the connection screen is still kept in memory only.
- The desktop tries a server that is down every few minutes in the end, not every 15 seconds.

## Validation and reconsideration

Both clients pass their reconnection tests on the shared object. Reconsider if a second machine runs
a Pluto server before uwui: the prototype's way is then built on egui, files on disk first.
