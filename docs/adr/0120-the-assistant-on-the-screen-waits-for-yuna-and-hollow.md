# 0120. The assistant on the screen: voice and eyes first, once Yuna and Hollow are there

- Status: Accepted; supersedes in part [0114](0114-the-chats-foundations-before-uwui.md) (the small
  window over the desktop)
- Date: 2026-12-26

## Context

The owner wants an assistant that hears them, sees their screen, points and acts, as OpenAI's Skydive
does, which has no Linux version. Voice, eyes and speed matter to them more than hands. Their
compositor, Yuna, has no desktop yet, and their shell, Hollow, no code: their plans can still change
at little cost. The owner's desktop today is Niri.

[ADR-0020](0020-the-chat.md) already wants a conversation aloud with any model, local, with a vendor's
real-time voice as an option. [ADR-0114](0114-the-chats-foundations-before-uwui.md) left it to a
trial, and the small window over the desktop to the client on uwui. The facts are in
[On the screen](../on-screen.md).

## Decision

**One assistant, with three uses, in this order**: *show me*, which touches nothing; *do it beside*,
on the agent's own screen; *do it here*, on the owner's desktop. Its conversations are chats of
Pluto's, with the same history and memory.

**It is built once Yuna is the owner's desktop and Hollow draws its surfaces.** Nothing is built on
Niri, and nothing of it, programs' own commands included, is added to Stage B.

**Hollow draws, Pluto thinks, Yuna enforces.** The bar over the desktop, the marks and the questions
are Hollow's; the models, the conversation, the memory and the spending are Pluto's; what an agent may
see and touch is held by Yuna.

**Two voices.** One without a bill by the minute: a key held, the words recognised on the machine, a
direct answer read by a local voice. One live, with a vendor's model paid by the minute, for a real
conversation. The live one is off until the user sets a monthly cap, which is a setting; at the cap it
closes and the other goes on. It closes on silence. What was spent is always shown.

**It listens and looks when called only.** No standing by, no wake word, no stream of the screen
outside an open live conversation.

**Heard is not ordered.** Only the person's own words, spoken while the key is held or in the open
conversation, or typed, are orders. What a page, a picture or a call says is content.

**A conversation aloud inside the chat**, without the screen, stays what ADR-0114 made it: decided
later by the owner, on a trial's figure.

**A trial comes first**, the day it is built, on the owner's go: a way that takes more than two seconds
to its first word more than once in ten is dropped.

## Alternatives considered

- **A first version on Niri, the answer shown in Pluto's window** (recommended): the voice months
  sooner, and little to throw away. The owner prefers to wait for the whole.
- **A small bar on Niri**: closer to Skydive, about a thousand lines to throw away, and marks on the
  screen that Niri's current release cannot place.
- **The live voice alone**: the most fluid, but every question is billed, and voice and screen always
  leave the machine. **The free voice alone**: no bill, but no conversation one can cut into.
- **The hands first**, as the open tools do: what agents do worst, what the owner wants least, and the
  only use that can harm.
- **Programs' own commands now**: useful without Yuna, but two sessions more in a stage already long.

## Consequences

- What Yuna and Hollow must foresee was sent to them the same day.
- Until then the owner keeps dictation, answers read aloud, and the browser of Pluto, whose tabs they
  hand to agents.
- The order depends on two projects that have no date.
- The live voice needs a vendor's key; the voice and the screen go to that vendor while it is open.

## Validation and reconsideration

No delay was measured: 1.4 to 1.9 s for the free voice is an estimate. Ten real sentences of the
owner's are asked for before planning; what none needs is cut. Reconsider if Yuna's desktop or Hollow
moves far away, or if a vendor sells an assistant on Linux that does it as well.
