# 0102. Stage B ends when the inventory is empty

- Status: Accepted; superseded in part by
  [0107](0107-the-essentials-of-design-and-web-before-uwui.md) (the inventory alone ends Stage B)
- Date: 2026-12-25

## Context

Stage B gives the desktop client the features of T3's own client that it lacks. Its exit was: "The
owner has not opened T3's client for two weeks." That sentence supposed that the owner went to T3's
client for what Pluto lacked, so that two weeks away from it would prove nothing was missed.

The owner uses Pluto alone, on the desktop and on the phone, and never opens T3's client. The
condition was met before the stage began. It measured nothing and could not say when the stage is
over.

## Decision

Stage B ends when no row of the [inventory](../parity/t3-v0.1.17.md) waits any more: each is done,
or cut by the owner. The stage audit is then held, and its findings answered.

No time of waiting is added. The week of daily use without a loss is already the exit of Stage A,
which the owner's move to the new server opens.

## Alternatives considered

- **Add two weeks of daily use on the new server before the audit.** Rejected by the owner: it
  delays the end by two weeks in which nothing is built, and Stage A already asks for a week of
  use.
- **The owner tries each lot and says it suits them.** Rejected by the owner: about twenty features
  to try one by one, for a judgement the daily use gives anyway.

## Consequences

- The inventory is the list of what is left: a row done is removed from it, a row cut moves to its
  group 5 with its ADR. Nobody but the owner cuts a row.
- A fault the owner meets in a feature of Stage B after its end is an ordinary fix. It does not
  reopen the stage.
- The client then stays as it is, fixes aside, until the client on uwui replaces it (Stage C).

## Validation and reconsideration

At the end of the stage the inventory holds only cut rows, and the audit's report is in
`docs/audits/`. Reconsider if a T3 release adds features before the stage ends: the
inventory is then made again for that release, by the update's procedure (A4).
