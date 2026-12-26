# 0107. The essentials of Design and Web are built before uwui

- Status: Accepted; supersedes in part [0102](0102-stage-b-ends-when-the-inventory-is-empty.md)
  (the inventory alone ends Stage B); superseded in part by
  [0114](0114-the-chats-foundations-before-uwui.md) (what ends Stage B, and the order of its last
  milestones)
- Date: 2026-12-25

## Context

The owner uses Design for mock-ups of applications, pages and sites, pages in the conversation, and
documents. Pages render badly, the browser is slow and loses its tabs, and what surrounds a page is
missing: versions compared, several proposals, export, finding a design again.

[ADR-0022](0022-the-triage-row-by-row.md) decided most of it, for a client on uwui. No stage held
it: T3 has no Design, so its inventory has no row for it, and the current client stops growing when
that inventory is empty.

What is drawn in the current client is drawn again on uwui. What the server keeps, and the script a
page runs for the client, are not.

## Decision

**The essentials are built now, in the current client, beside Stage B's lots**, and Stage B ends
once they are done too:

1. the browser and the safety of pages, first;
2. versions compared and restored, comments sent together, export, the list of designs;
3. three directions proposed by one agent, one kept.

**The rest waits for the client on uwui**: a board of proposals by several agents, a mock-up handed
to a code project and compared with what was built, a design system read from a project, text and
styles edited on the page, OpenDesign's catalog.

What lasts goes where it outlives the client: the data on the server, in Pluto's own packages; the
picking and marking of elements in the page's script. The client's part stays thin.

The milestones, their files and their measures are in [Design and Web](../design-and-web.md).

## Alternatives considered

The owner chose among the first three and this one, then the order.

- **Everything now**, 9 to 12 sessions: every visible part would be written twice.
- **Repairs only**, 2 to 3 sessions: what is missing around a page would wait for uwui.
- **The studio as a web page that Pluto serves**, for the client, a browser, then uwui and the
  phone. Written once, but less native, seen through a stream of pictures in the current client, and
  a page that holds rights beside pages that must have none.
- **The studio before the browser**: the slow browser and the open pages would last longer.

## Consequences

- Stage B grows by 6 to 7 sessions, a rough estimate.
- The versions, comments and directions views are drawn again on uwui.
- The server's part reaches the owner with the switch to the new server.

## Validation and reconsideration

Each milestone has its measures. Reconsider if the client on uwui starts before the second one: what
is left then goes to it.
