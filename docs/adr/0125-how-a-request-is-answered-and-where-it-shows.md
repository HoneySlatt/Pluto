# 0125. How a request is answered, and where it shows

- Status: Accepted
- Date: 2026-12-26

## Context

An agent that waits for a yes is the moment that matters most, and the most dangerous: a wrong press runs a
command. The first drawings let words typed outside a field allow one, a double click answer two, and a
command be allowed before its end had been on screen.

The owner also wants to be told while Pluto is behind other windows. A small surface above them, the
*capsule*, is possible only where the system allows it: Niri and other compositors with a layer shell,
not GNOME. Such a surface is not told when something covers it. uwui brings them after its 1.0.

## Decision

**No answer by accident**, in the client on uwui:

- a card that has just come, or has just moved, takes no press for 600 ms; the second press of a double
  click and a key held down do nothing;
- allowing works once every line of the command has been on screen; a refused press says why;
- by the keyboard, `Ctrl Enter` alone allows; a letter goes to the request and never answers it;
- a new request never replaces the field or the card in use;
- without the server, nothing is said to be done: an answer is refused, and never kept for later.

**One card** says the same thing everywhere: who asks, and for whom when it is a subagent; what, whole; what
it will do; Decline, "Do this instead", Allow.

**The system's notification is the base, on every system.** It bears Open and Decline, and Allow only when the
whole command fits in it. **The capsule takes its place where the system can hold it.** Both leave when
nothing waits.

**In a game, full screen or borderless, nothing shows and nothing sounds.** What waits is found on leaving it.
Where the system cannot say that a game is in front, its own "do not disturb" decides.

**The microphone of a live conversation turns off** as soon as Pluto cannot be sure that its sign is seen.

## Alternatives considered

- **The capsule alone**: nothing on GNOME, nothing before uwui's layer surfaces.
- **The notification alone**: the same everywhere, but the system decides its size and its buttons, and a
  long command does not fit.
- **Allow always in the notification**: one press less, on a command that may be cut.
- **Requests over a game too**: the owner wants no interruption there.

## Consequences

- A long command always takes one more step: open, read, allow.
- During a game an agent may wait for hours; the phone tells it, by its own rules
  ([ADR-0118](0118-the-phones-notifications-are-pushed.md)).
- The notification needs the request's words, which the server's list does not carry.
- uwui has to give actions in notifications, and layer surfaces for the capsule
  ([its needs](../uwui-needs.md)).
- Left open: who draws the capsule once Hollow is the owner's shell.

## Validation and reconsideration

Each rule has a test on the design's pages, which the client's tests take over: a double click, a held key, a
sentence typed outside a field, forty lines on a small screen, two requests at once, the server cut. Read and
not tried: Windows says that a full-screen game is in front. Not studied: macOS.
