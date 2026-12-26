# 0118. The phone's notifications are pushed by the server, without a kept connection

- Status: Accepted; supersedes in part [0018](0018-the-markets-features-and-the-triage.md) (the kept
  connection as a fallback; the fingerprint for an approval; the live notifications, left to uwui)
- Date: 2026-12-26

## Context

ADR-0018 chose UnifiedPush, sent by the server, with the connection kept as a fallback. Today's app has
that connection alone: an Android service that keeps it open. The owner receives alerts late, or never. A
phone asleep does not check its connection, and one that must go through a VPN outside is uncertain day
and night.

The phone has no Google services. UnifiedPush needs an application that receives for the others: ntfy or
Sunup.

## Decision

**The server pushes; the app keeps no connection open for it.** A package of Pluto's on the server listens
to T3's own events of waits, ends and failures, and sends them by UnifiedPush, encrypted (Web Push). The
delivery service sees that an alert passes, and when. `ConnectionService` leaves the app once the pushes
are shown to arrive on the owner's phone. The owner chose no fallback.

**What rings**: an agent blocked, work finished, a failure or a limit; a chat's answer when its switch is
on, which it is not by default. While the owner is at the desk the phone waits a few minutes, and stays
silent if the request was answered meanwhile.

**What shows.** On the locked screen: an agent needs you, without a name or a command. Unlocked: the
conversation, the request, the last lines of an answer.

**Approving from the notification** needs the phone unlocked, and is offered only when the whole command
is shown there. A longer one, or one with characters that do not show, opens the app.

**A failure is seen**: the server keeps its last alerts, the app names at its opening those that never
came, and a button sends a test.

**It is off until the owner turns it on.**

## Alternatives considered

- **Push, and the kept connection as a switch**: recommended, until alerts counted on the owner's phone
  showed that none is lost. The owner preferred the simpler one.
- **The kept connection alone**: no other application, no third party. It is what fails today.
- **The alerts sent by `pluto-link`**, a client of the server on the loopback: it would need a token,
  remember what it rang across restarts, and could see neither the command nor whether the owner is at the
  desk.
- **T3's own notifications**: they go through T3 Connect and Google's services.

## Consequences

- The owner installs ntfy or Sunup and lifts Android's battery limits for it. If it stops, nothing rings
  until Pluto is opened.
- Metadata reaches a third party: ntfy's or Mozilla's server, unless the owner hosts one.
- One line marked `Pluto:` in the server's start, checked again at each of T3's releases.
- "Finished" may ring as the computer goes to sleep: the alert therefore carries the answer's last lines.
- The app's own watch, repaired on 2026-12-26, serves until then.

## Validation and reconsideration

A week on the owner's phone: every alert sent is received, with its delay; the battery with and without.
If one in a hundred is lost, the kept connection comes back to the owner as a question.
