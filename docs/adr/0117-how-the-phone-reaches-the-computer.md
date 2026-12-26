# 0117. How the phone reaches the computer from outside

- Status: Accepted; amends [0007](0007-several-servers-and-a-relay.md) and
  [0018](0018-the-markets-features-and-the-triage.md) (iroh's public relays before one of the owner's)
- Date: 2026-12-26

## Context

Away from home the phone cannot use Pluto at all: the server is open on the home network alone. The
owner's phone keeps a VPN always on, and Android runs one at a time: Tailscale, the way
[ADR-0007](0007-several-servers-and-a-relay.md) replaced and ADR-0018 kept as one more path, cannot run
beside it. The owner has no machine that is always on, so no place for a relay of theirs yet.

iroh, chosen by ADR-0007, has since reached 1.7. It works inside an application, without the VPN's
place. No one has published how it behaves behind such a VPN.

## Decision

**The transport is inside Pluto, on iroh**, and the VPN stays on. On the computer, `pluto-link`, a
program of its own, takes the connections of paired devices, known by their keys, and passes them on to
the server's port on the loopback. It reads nothing of them, holds no token and opens no other port. A
fault in it does not stop the agents.

**iroh's public relays serve first**, when no direct path is found. They see addresses, times and
volumes, never the content. They carry no guarantee. A relay of the owner's takes their place when a
machine can host it.

**The home network's path stays** and is tried first.

**One pairing** gives the phone its key for the transport and its session on the server, and one
removal cuts both. The session is renewed while the phone is used, with a proof key, as T3's own apps
do.

**It is tried before it is built**: a ready-made pipe of iroh's, on the owner's phone, behind their VPN.

**It is off until the owner turns it on.**

## Alternatives considered

- **Tailscale in the VPN's place**: nothing to build. The owner would switch VPN each time, and users
  report heavy battery use on Pixels.
- **The server open to the Internet**, by the home's router: no third party. A server that runs
  commands would be exposed to scans, and many French lines no longer give an address of their own.
- **Waiting for a rented server**: nothing works outside until then.
- **Iroh inside the TypeScript server**, by its Node bindings: one program less. A native library in the
  server's process, checked again at each of T3's releases, and whose crash would take the agents along.
- **A proxy inside the app that hides all of it from `pluto-core`**: the core's delays, its errors and its
  pairing addresses would all be wrong. The core opens the connection itself.

## Consequences

- A program more to package, update and watch. It must tell the server the device's real origin, or
  every phone would pass for the computer itself.
- iroh is a large dependency, on the phone too; its public relays may drop old versions, so it is updated
  with Pluto.
- "No third party's service is needed" (ADR-0018) is true again only with the owner's own relay.

## Validation and reconsideration

The owner opens Pluto from a mobile network with the VPN on, passes from Wi-Fi to mobile without losing
the thread, and does so for a week. Reconsider if the trial fails behind the VPN, or if the battery shows
it.
