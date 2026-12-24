# 0098. The heavy components are Pluto's own, on uwui

- Status: Accepted; amends [0001](0001-a-native-client-on-egui-until-uwui.md) (what moving to uwui
  asks), [0094](0094-the-android-app-moves-to-uwui-too.md) (what is measured before the Android app
  moves) and [0016](0016-uwuis-decisions-of-2026-11-07-taken-by-pluto.md) (no theme Glass; Pluto's
  look is its own)
- Date: 2026-12-24

## Context

On 2026-12-24 the owner set uwui's road to its 1.0 again (SlimeEngine's ADR-0353 to ADR-0357): it is
for the owner's own projects, on Linux, Windows and Android phones, and each of its stages ends when
a program runs on it. Pluto's desktop client is no longer one of the four programs of a first stage,
but the program of the fourth.

uwui was to hold one crate for each heavy component. Read that day against the owner's eight
programs, Pluto alone asks nearly all of them, and already draws its own on egui.

## Decision

The owner's decisions of 2026-12-24, taken for uwui, as they bind Pluto.

**Pluto builds its heavy components itself:** the terminal, the view of code with its small edits,
differences, Markdown, conversations, the composer with its chips, web pages and PDF. Each is a crate
of this repository, on uwui's public API alone and under uwui's licences (MIT OR Apache-2.0), so that
it can move. It joins uwui when a second program asks it, the owner deciding. uwui gives the hard
parts that they share ([`uwui-needs.md`](../uwui-needs.md#the-heavy-components)).

**The desktop client moves at uwui's Stage 4,** begun beside the owner's launcher (its Stage 3), after
its common base (Stage 1) and a game's interface (Stage 2). **The Android app moves at its Stage 5.**
Each is measured before its port, and is at least as good after it on every figure.

**Pluto's look is its own.** uwui ships one sober look, and no theme Glass. Glass stays a material of
uwui's, from its Stage 2, which Pluto may lay on its panels.

**Pluto chooses its web engine and its reader of PDF,** by a trial at Stage C: CEF everywhere, or WPE
on Linux with WebView2 on Windows. PDFium is recommended for PDF.

## Alternatives considered

- **Every component in uwui**, as before: less code in Pluto, but some twenty milestones more before
  uwui's 1.0, shaped by one program's needs.
- **Markdown and conversations in uwui, the rest here**: the two most likely to serve again, but one
  program to try them.

## Consequences

- Stage C is larger: it holds the components, not the screens alone.
- A component copied into a second program instead of moved into uwui is a fault.
- The egui client's parsers and models that draw nothing are worth keeping apart from egui: the
  components take them over.

## Validation and reconsideration

The port passes the bar of [Stage C](../ROADMAP.md#stage-c--the-client-on-uwui). Reconsider if a
component needs what uwui's public API does not give, and no other program would use it.
