# 0126. The Bot, in two steps: watches before uwui, the rest after

- Status: Accepted; supersedes [0041](0041-the-assistant-on-every-plan-opened-to-third-parties.md);
  supersedes in part [0119](0119-what-the-phone-gains-before-uwui.md) (the order after A3, and what ends
  Stage B)
- Date: 2026-12-26

## Context

The owner wants one agent that never closes: it follows their threads, watches things for them, reminds, and
talks with a memory of them. Claude Duet, OpenAI's Dot and Grok's bot do it on their makers' computers.
Personal assistants left the plan with the harness
([ADR-0087](0087-pluto-follows-t3-code-with-its-own-client.md)).

T3's server already has scheduled tasks, tools on threads and a chat space. It has no wake on an event of a
thread, no cap on wakes, no list of rights for one agent.

## Decision

**A package on Pluto's server, not a program apart.** One Bot for each profile. "Bot" is a name the owner may
change.

**The first step has no model, and comes before uwui, right after A3** (BT1): the events of the threads it
follows, watches of fixed kinds (a page, a price, a release, tests), reminders, alerts on the computer, and one
stop for everything. Its screen in today's client stays small.

**The Bot itself comes after uwui** (BT2), once CH2, CH3 and PH3 are done: the conversation without end, its
notebook, wakes by itself, rights.

**When it writes first** is a setting of three levels: what was entrusted to it; suggestions, one or two a day;
free.

**Who pays for its wakes** is a setting too: any model the owner has, a plan's or a key's, with its terms and its
effect on their limits said beside it, and a cap a day held by the server. Nothing wakes by itself before the
owner has chosen.

**In code threads** it reads. Writing to a thread or starting one asks, but in the projects entrusted to it.
**It never answers another agent's request.**

**Pause is the server's**: it ends the work under way and withdraws the rights, whatever the model does.

**The order, whole**: A3; BT1; then two agents at once, the chat and Design for one (CH2, CH3, CH4, DW3, CH5,
DW4), the phone for the other (PH2, PH3, PH4), PH4 never beside CH4; PH5 last. **Stage B ends** when no row of
the inventory waits, BT1, CH1 to CH5 and DW1 to DW4 are done, and PH1 to PH5 are done or given to uwui; then its
audit.

How it works, its milestones and its limits are in [The Bot](../bot.md).

## Alternatives considered

- **Everything after uwui**, the owner's first answer: nothing to draw twice, and no watch for as long as uwui
  takes.
- **The whole Bot before uwui**: 8 to 10 sessions, before the chat's instructions and memory it stands on, and a
  conversation, a face and settings drawn twice.
- **A program apart, under a user of its own**: true isolation, and 12 sessions or more to write again a loop, a
  history and the sync of two clients. Kept for the day it reads mail and calendars.
- **Another project's agent behind Pluto's window** (OpenClaw, Hermes): its memory, its rules and its updates.
- **A cheap route imposed for wakes**, as the session proposed: the owner prefers to choose, warned.

## Consequences

- Stage B grows by 2 to 3 sessions, a rough estimate, and what follows A3 moves by as much.
- BT1's server part is kept by uwui; its small screen is drawn again.
- A plan's limits can be eaten by wakes; the cap and the warning are the only guard.
- A code agent with a shell runs as the owner and can read the Bot's files: it holds no mail before the program
  apart exists.

## Validation and reconsideration

Nothing was built. BT1 is judged after two weeks: the alerts received, those that were useful, those missed.
Reconsider BT2 if T3 brings a lasting agent of its own.
