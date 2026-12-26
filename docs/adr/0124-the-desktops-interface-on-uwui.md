# 0124. The desktop's interface: one direction, drawn once, on uwui

- Status: Accepted
- Date: 2026-12-26

## Context

[ADR-0098](0098-the-heavy-components-are-plutos-own-on-uwui.md) gives Pluto a look of its own on uwui,
and says nothing of it. [ADR-0084](0084-carbonfox-and-the-amber-logo-in-the-frozen-apps.md) chose today's
colours only. A design session of 2026-12-26 drew four directions, then the whole of the one the owner
kept, as pages that work.

## Decision

**The look.** Sober: neutral blacks and greys, light and dark, no glass on systems that have none. A
colour is a state, always with a shape of its own: at work, waits, failed, finished and unread. Nothing
moves at rest.

**What needs the owner comes first; what does not is not there.** No empty box, no zero, no usage or
context inside a conversation.

**One window.** The list at the left, the content, one panel at the right that holds one thing at a time.
The Dashboard, for whoever runs many agents, is the only view that can leave for a window of its own.

**Threads are grouped by project, always.** Who waits is said above the list; the Dashboard sorts by state.

**What an agent may do alone is chosen in the project's settings**, not in the composer. A thread that keeps
a right its project no longer gives says so, and can be stopped.

**It is built once, on uwui**, at the ROADMAP's Stage C. Today's client takes from it nothing but what
[ADR-0126](0126-the-bot-in-two-steps.md) names; a plain fault found on the way is repaired as any other.

The whole is in [The desktop](../desktop.md), and drawn in
[a page that works](../design/desktop/README.md), kept in this repository beside what it decided.

## Alternatives considered

- **Three other directions**, drawn on the same screens: tiles side by side, a page like a document, a
  board by state. The owner kept the one built around what waits.
- **Its rules in today's client too** (how a request is allowed, the hour and a copy under a message),
  which the session recommended: useful sooner, and work in egui to throw away. The owner prefers all the
  effort on uwui.
- **The whole look in egui now**: everything drawn twice.
- **Threads by state, as a choice**: a second order to learn, which the Dashboard gives.
- **Several windows for everything**: nobody asked, and each would need its own list and panel.

## Consequences

- Until uwui has its Stage 4, which has no date, the owner keeps today's look.
- The phone's interface starts from the same words, states and rules
  ([what it takes](../desktop.md#what-the-phone-takes-from-it)).
- Some screens need what the server does not send yet
  ([the list](../desktop.md#what-the-server-does-not-send-yet)).

## Validation and reconsideration

The pages were checked in a headless browser: 3840 × 2160, a laptop, a narrow window, light and dark,
contrasts, the keyboard. Not checked: a real graphics card, 240 Hz, the floor machine, a screen reader.
The client on uwui is measured against the ROADMAP's budgets. Reconsider a rule when a month of use
contradicts it.
