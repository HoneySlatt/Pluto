# 0119. What the phone gains before uwui, and in which order

- Status: Accepted; amends [0094](0094-the-android-app-moves-to-uwui-too.md) (what is built before the
  move), [0018](0018-the-markets-features-and-the-triage.md) (what waits for uwui) and
  [0114](0114-the-chats-foundations-before-uwui.md) (the order); superseded in part by
  [0126](0126-the-bot-in-two-steps.md) (the order after A3, and what ends Stage B)
- Date: 2026-12-26

## Context

[ADR-0094](0094-the-android-app-moves-to-uwui-too.md) moves the app to uwui after the desktop client, and
gives it fixes only until then, but for what the owner asks. uwui's phone has no date. The owner uses the
app every day, in places where it does not work: outside, or with the computer off.

A design session of 2026-12-26 found why ([the faults and the milestones](../mobile.md)). Most of what is
missing is not drawn.

## Decision

**The app gains, before uwui, what makes it work everywhere**: PH1 to PH4 of [The phone](../mobile.md): a
message sent once, a light opening, one list of what waits for the owner, the computer reached from
outside, alerts pushed, the last 30 days readable and messages that wait without the computer. What
decides is written in Rust, in `pluto-core` or on the server, so that uwui takes it.

**Its screens stay plain.** PH5 draws what the phone's interface session settles; it goes to uwui instead
if that is near.

**Two places, Chat and Code, and one list of what waits above both.** The owner leans towards a bar at the
bottom and the side panel for the rest; the interface session may change it.

**Nothing is built to chat with a model while the computer is off.**

**The order**: PH1 before the switch (A3), after A2's lots on the client. After A3, two agents at once:
the chat (CH2 to CH4) and the phone (PH2 to PH4). PH4 and CH4 follow each other. The rest of ADR-0114's
order stays, and Stage B ends when PH1 to PH5 are done too, or given to uwui.

ADR-0094 stands for the rest: the app moves to uwui, and does not catch up with T3's.

## Alternatives considered

- **Fixes only, all the rest on uwui** (ADR-0094 as it was): nothing drawn twice, and a phone that does
  not work outside for as long as uwui takes.
- **A chat of last resort on the phone**, with a key paid by use: about two sessions for a chat without
  memory or tools, thrown away when a machine is always on.
- **Preparing a question for ChatGPT's or Claude's app**, and the answer shared back: cheap; the owner
  wants neither.
- **A model on the phone itself**: several gigabytes, small models, no figure for their French.
- **The phone first, then the chat**, or the reverse: the owner would wait for one of the two.
- **One mixed list of chats and code**: chats, the owner's priority, lost among agents.

## Consequences

- Stage B grows by 9 to 12 sessions, a rough estimate.
- Two agents work at once on neighbouring code: they say which shared files they take.
- The Kotlin of these milestones is written again on uwui.
- With the computer off, the owner opens other assistants.

## Validation and reconsideration

Each milestone has its measures. After PH4 the owner uses the phone a week outside and says what they
still open another application for. Reconsider the order if uwui's phone work starts before PH4.
