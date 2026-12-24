# 0091. Workflows, issues and webhook tasks wait for uwui; no 1Password

- Status: Accepted; amends [0087](0087-pluto-follows-t3-code-with-its-own-client.md) (what the
  client gets before uwui)
- Date: 2026-12-24

## Context

Stage B gives the desktop client every feature of T3's own client that the owner did not cut
([inventory](../parity/t3-v0.1.17.md)). Workflows, issues and webhook tasks were its largest lot:
whole surfaces, whose screens would be drawn on egui, then again on uwui. T3's secret sources read
credentials from 1Password, the only password manager they support. The owner uses none of the four
today.

## Decision

- **Workflows, issues, and a webhook task's deliveries and signature** (rows 3.1, 3.2 and 3.6 of the
  inventory) are not built on egui. They come with the client on uwui, Stage C.
- **1Password** (half of row 3.14) is cut, on uwui too.

What the client has already stays: a scheduled task can still be run by a webhook, and a 1Password
reference written elsewhere is named and sent back untouched. The other half of row 3.14 stays in
Stage B: a key pasted into the composer is kept out of the conversation, which needs no password
manager.

## Alternatives considered

- **Build them on egui as planned**: the closest to T3, soonest. Rejected: the largest work left in
  Stage B, for screens the owner would not open, written twice.
- **Cut them for good**: rejected by the owner, who wants them on uwui.
- **Another password manager in place of 1Password**: it would be Pluto's own addition to the
  server, which stays thin. Nobody asked for it.

## Consequences

- Stage B loses its seventh lot, and Stage C gains it.
- The server has these features meanwhile: only their screens are missing.

## Validation and reconsideration

When Stage C is planned, compare the three with T3's version of that day before building.
