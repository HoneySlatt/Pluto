# 0094. The Android app moves to uwui too

- Status: Accepted; amends [0090](0090-the-android-app-stays-plutos-own.md) (what the app is
  written on in the end, and when it catches up); amended by [0098](0098-the-heavy-components-are-plutos-own-on-uwui.md) (what is
  measured before it moves) and [0119](0119-what-the-phone-gains-before-uwui.md) (what is built before
  the move)
- Date: 2026-12-24

## Context

When Pluto began to follow T3 Code
([ADR-0087](0087-pluto-follows-t3-code-with-its-own-client.md)), the phone on uwui left the plan for
the ideas. [ADR-0090](0090-the-android-app-stays-plutos-own.md) then kept Pluto's own Android app,
without saying what it is written on in the end. uwui, the owner's UI framework, now prepares its
1.0 for the owner's own projects, on Linux, Windows and Android phones, and asks which of Pluto's
needs it must hold.

## Decision

The Android app moves to uwui, after the desktop client. What it lacks is written there: the Kotlin
app does not catch up first. Until the move it takes fixes, and an addition only when the owner asks
for it.

On the phone as on the desktop and the server, T3 Code is the starting point, not the model to
copy: the owner adds what T3 lacks and leaves out what they do not want.

## Alternatives considered

- **Kotlin and Compose for good**: the app exists, and Android's own notifications, widget and
  services are at hand. Rejected by the owner: every screen would be written twice, for good.

- **Catch up in Kotlin before the move**: the phone has T3's features sooner. Rejected by the owner:
  the same screens written twice.

## Consequences

- What the phone asks of uwui stays among [its needs](../uwui-needs.md): a whole Android application,
  its notifications without Google's service, a connection that outlives the screen.
- The phone stays far behind T3's app until uwui runs Android applications.

## Validation and reconsideration

The owner uses the app on uwui every day in place of the Kotlin one. Reconsider if uwui's Android
applications cannot notify, or keep the connection, as the Kotlin app does.
