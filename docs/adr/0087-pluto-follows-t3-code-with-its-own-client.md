# 0087. Pluto follows T3 Code's server, with a client of its own

- Status: Accepted; supersedes [0030](0030-pluto-becomes-a-harness.md),
  [0038](0038-a-new-foundation-beside-the-fork.md),
  [0079](0079-pluto-drives-the-vendors-agents-first.md),
  [0082](0082-what-the-bench-is-for.md) and
  [0083](0083-the-order-of-the-stages-from-stage-2.md); supersedes in part
  [0003](0003-what-pluto-is-to-become.md) (a server and a protocol of Pluto's own) and
  [0010](0010-todays-features-triaged.md) (the egui client frozen);
  amended by [0090](0090-the-android-app-stays-plutos-own.md) (the Android app stays Pluto's own)
  and [0091](0091-workflows-issues-and-webhooks-wait-for-uwui.md) (workflows, issues and webhook tasks
  wait for uwui)
- Date: 2026-12-24

## Context

Since 2026-11-15 Pluto was to become a harness of its own: its own server, protocol, session log,
sandbox, bench and agent loop, in Rust, beside a frozen fork of T3 Code's server. Five weeks later
the new foundation holds the session log and its tools; nothing of it is in the owner's daily use,
and the stage that would have replaced the fork was three stages away.

Meanwhile the agents, and the ways of working with them, change every week. One person cannot
follow them all and build a harness too. T3 Code does follow them: between the fork's base
(v0.1.0) and v0.1.17, its database alone gained 102 migrations. The frozen fork received none of
it.

The fork had also grown dear to update. It deleted T3's desktop and marketing applications,
renamed the command, and patched T3's own tests and seven of its instruction texts, so that each
update met conflicts that protected nothing the owner uses.

What the owner does value in Pluto is its native client, light and in their own taste, and a few
additions T3 does not have: DeepSeek Harness, Kimi Code, Mistral Vibe, Z Code, local models through
Ollama, the chat with its memory, the design projects.

## Decision

**The server is T3 Code's, followed.** `pluto-server` is T3's latest stable release with Pluto's
additions on top. It never follows T3's development branch. Each update starts from the new
release's tag and re-applies the additions; the history of T3 is never merged into them.

**The fork stays thin.** An addition is kept only if the owner uses it and T3 does not have it; when
T3 gains its equal, Pluto's is dropped. An addition lives in packages and files of its own, reached
from T3's code by the smallest call, marked `Pluto:`. Its tests are in files of their own. Nothing
of T3's is deleted or renamed: a name or a default Pluto changes is set by its Nix package.

**An update is proved before the owner receives it**: types and tests pass, the database migrates on
a copy, and Pluto's client works against the new server. The owner's database is backed up before
the switch, which is the owner's step.

**The client is Pluto's own.** It speaks T3's protocol. The egui client is no longer frozen: it is
repaired against the followed server, then gains the features of T3 it lacks, before the client
moves to uwui ([ADR-0001](0001-a-native-client-on-egui-until-uwui.md)), which speaks the same
protocol.

**The new foundation stops.** Its code is kept as it is under the tag
`archive/new-foundation-2026-12-24`. The tools of it that serve the client and the server stay in use
(the recordings, the fake model, the measures). The ADRs that only describe it (0033 to 0037, 0039
to 0047, 0057 to 0060, 0062 to 0078, 0080, 0081 and 0085) remain the record of the archived code and
bind nothing worked on now, except where a living document cites one for a rule it keeps.

**What stays in force**: no telemetry of Pluto's, and nothing sent of its own accord; other
programs' credentials never read by Pluto's code; no real provider turn in automated checks; the
client's budgets and its place against the market
([ADR-0017](0017-pluto-measured-against-the-market.md)).

**The Android app stays frozen** until the owner chooses between it and T3's own mobile
application.

## Alternatives considered

- **Go on with the harness**: independence, a sandbox and a log of Pluto's own. Rejected: it spends
  the owner's effort on what others build faster, for a first daily use months away.
- **T3 Code as shipped, its own clients included**: no work at all. Rejected: the owner wants a
  native client, and T3 lacks the additions above.
- **Merge T3's branch into the fork**: keeps the fork's history. Rejected: measured on this update,
  the conflicts fall on patches that are no longer wanted; starting from the release forces each
  addition to earn its place again.
- **Offer the additions to T3, or write them as ACP agents outside the server**: the thinnest fork.
  Not rejected: each addition that can leave the fork this way should, when it is next touched.

## Consequences

- New agents, models and ways of working arrive with T3's releases, at the cost of one update each.
- Pluto depends on T3's direction, protocol and quality. Its server's memory and wake-ups are T3's:
  the budgets for a server of Pluto's own no longer apply.
- T3's code reads some providers' sign-in files for usage. Since v0.1.17 it does so only for an
  instance whose owner allowed it (`usageAccess`), and Pluto never turns that on by itself.
- The sandbox, the trust gate and the permissions designed for the harness are not built; agents run
  under their vendors' own protections and T3's runtime modes.
- The licence and `NOTICE.md` keep T3's notice for good.
- The stages numbered in earlier ADRs are those of the harness; the stages from now on carry
  letters ([`ROADMAP.md`](../ROADMAP.md)).

## Validation and reconsideration

Tried on v0.1.17 before this decision was closed: 55 files of T3's are touched instead of 111, and
the types and the tests of every part touched pass. The state of the update is in
[`PLAN.md`](../PLAN.md).

To propose a new decision to the owner: T3 stops publishing stable releases, changes its licence,
or closes its protocol; or two updates in a row cost more than the features they bring.
