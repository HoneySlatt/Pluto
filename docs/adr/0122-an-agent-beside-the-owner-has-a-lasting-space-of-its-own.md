# 0122. An agent that works beside the owner has a lasting space of its own

- Status: Accepted
- Date: 2026-12-26

## Context

An agent can work on a screen of its own, invisible, while the owner goes on: a headless Yuna, which
exists. Its home there is thrown away at the end, so no application is signed in.

The owner's accounts cannot follow. Chromium runs a profile in one session at a time: a second start
opens its window in the first. A copied profile likely loses its sign-ins, which are encrypted with
the session's keyring, and it would hand over everything at once. No tool found moves an open window
from one compositor to another.

For the web, Pluto's own browser already has a lasting profile, whose tabs the owner may hand to an
agent ([ADR-0108](0108-one-browser-profile-for-the-owner.md)).

## Decision

**The agent has a home of its own, kept from one day to the next**, apart from the owner's. The owner
opens its screen in a window and signs in there themselves, only to the accounts they choose. They
sign it out, or erase the whole, when they want.

**Nothing of the owner's is copied into it**: no cookie, no profile, no key. A file goes in when the
owner or their request names it.

**To hand work over**, the agent's screen is shown in a window of the desktop, where the owner may take
the hand; or the same project is opened again on the other side. A live window does not move.

**The four questions of
[ADR-0121](0121-an-agent-acts-on-the-owners-desktop-under-a-lasting-leave.md) hold there too.**
Throwaway spaces stay for building and trying programs.

## Alternatives considered

- **A space for each domain**, purchases, papers, creation: a page that lies in one reaches no other;
  more sign-ins to make and to follow. It can be added later without undoing this.
- **No account beside**: the simplest, but most chores of daily life need one.
- **The owner's profile copied, or its cookies**: likely signed out by the sites, and every account
  handed over.
- **A hidden workspace of the owner's own desktop**: the accounts are there, but the same Brave would
  serve two hands at once.

## Consequences

- The accounts signed in to that space are within reach of whatever the agent reads there: only what
  is worth the risk belongs in it.
- Sites may ask to confirm a new device.
- Yuna is asked for a lasting home, with a keyring, the network and sound, and for the window that
  shows it.
- The space holds sign-ins on disk: it is private to the owner's account, like a browser's profile,
  and is no wall against their other programs.

## Validation and reconsideration

When built: a sign-in found again the next day; nothing of the owner's home readable from there.
Reconsider with a space for each domain if the owner signs in to accounts of very different worth.
