# 0090. The Android app stays Pluto's own, and catches up later

- Status: Accepted; amends [0087](0087-pluto-follows-t3-code-with-its-own-client.md) (the Android
  app's fate); amended by [0094](0094-the-android-app-moves-to-uwui-too.md) (it moves to
  uwui, and catches up there)
- Date: 2026-12-24

## Context

[ADR-0087](0087-pluto-follows-t3-code-with-its-own-client.md) left open whether the phone keeps
Pluto's app or takes T3 Code's. The two were compared by reading their sources
([phone apps](../parity/phone-apps.md)): T3's does far more, and Pluto's alone notifies without
Google's services or an account at T3, on a phone that runs GrapheneOS. The owner uses Pluto's app a
great deal every day and has never used T3's.

## Decision

Pluto keeps its own Android app and gives it T3's missing features, after the desktop client has
them (Stage B). Whether that comes before or after the client on uwui is chosen at the end of
Stage B.

Until then the app takes fixes only, among them what the server's new version requires: it must work
with it before the switch.

## Alternatives considered

- **T3's app from the store**: no work, always up to date. Rejected: its notifications need T3's
  cloud and Google's services, it does not know the agents Pluto adds, and it has no chat space.
- **T3's app built by us**, with direct notifications and Pluto's agents added: nearly every feature
  at once. Recommended for a trial, and rejected by the owner, who keeps the app they know. It
  remains the way back if catching up proves too costly.

## Consequences

- Each feature the phone gets is written a second time, in Kotlin. `pluto-core`, shared with the
  desktop, keeps the protocol and the rules out of that second writing: what can live there goes
  there.
- The gap with T3's app stays wide until Stage B ends.

## Validation and reconsideration

At the end of Stage B, compare the two apps again before building. Reconsider if T3's app gains
notifications without its cloud.
