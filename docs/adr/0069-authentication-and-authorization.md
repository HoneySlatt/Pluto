# 0069. Who may connect: sockets on the machine, keys between devices, no secret in the environment

- Status: Accepted
- Date: 2026-12-13

## Context

The fork listens on every address (`--host 0.0.0.0`) and gives several of its children their
tokens in environment variables. Pluto's own programs start at Stage 3 (`pluto-agent`) and Stage 5
(the server). Devices are paired with their own key and rights (read-only, no push, no approval),
revoked alone ([ADR-0007](0007-several-servers-and-a-relay.md),
[ADR-0009](0009-secrets-privacy-and-the-sandbox.md), [`specification.md`](../specification.md)
§2.11). A device reaches a machine by the fastest path that answers: the local network, iroh
directly, the owner's relay, Tailscale where installed
([ADR-0018](0018-the-markets-features-and-the-triage.md)); the transports are Stage 5's. Agents run
as the owner, so nothing on the machine tells an agent from the owner; a person-only approval waits
for Stage 3's channel ([ADR-0043](0043-each-session-in-its-own-unit.md)).

The field, read on 2026-12-13:
- OpenCode's local server ran without authentication and with CORS open to every origin: a web page
  could run commands (CVE-2026-22812, January 2026); three more advisories followed, the last on
  2026-12-12, each from a missing origin or password check.
- goose refuses to serve without a secret unless told it is dangerous; Codex refuses a non-loopback
  listener without authentication, and refuses every request that carries an `Origin`.
- goose's desktop gives its server's secret in an environment variable. `/proc/<pid>/environ` is
  readable by every process of the same user, and an environment is inherited by every grandchild.
- systemd's `LoadCredential=` gives a service unit a secret in a folder only it reads (systemd 247;
  user managers too).

## Decision

The owner's decision of 2026-12-13.

**On the machine, sockets.** Until Stage 5, Pluto's programs listen only on Unix sockets, mode 0600
in folders of mode 0700, and check the caller's user from the kernel (`SO_PEERCRED`). A socket
proves the same user, not a person.

**Between devices, keys at both ends.** Any listener another device can reach authenticates both
ends by their keys, never by a bearer token alone. Each paired device has its own key and its own
rights, revoked alone. ADR-0018's paths all stay; their transports are decided at Stage 5.

**An HTTP or WebSocket listener**, if one ever exists (a web client): any request whose `Origin` is
not the application's own is refused, the `Host` is checked against DNS rebinding, and a key or
token is always required.

**Channels into a sandbox** are inherited file descriptors, or one socket bound in alone. Control
sockets are never visible inside a sandbox; M2.0d's trust map checks it. The channel that serves an
engine's tools (Claude Code's MCP, [ADR-0062](0062-engines-plutos-loop-and-their-seams.md)) serves
only its own session's host services: it cannot steer, approve or reach another session.

**No token per child agent at Stage 3.** It would run as the same user and could read the token,
so it adds no protection; the caller of an action is named from its pid and unit, which the kernel
gives ([ADR-0068](0068-the-command-line-and-pluto-agent.md)). Tokens come with devices (Stage 5)
and with the assistant's own system user (Stage 7).

**A secret never in an environment variable.** A session's unit, a service, receives one through
`LoadCredential=` from a file of mode 0600, removed once the unit has started; a tool's process
through a pipe read once. A process may keep its memory from the same user (not dumpable); a file
cannot be kept from it, and the documentation says so. The vendors' own sign-ins stay theirs:
Pluto passes none ([ADR-0009](0009-secrets-privacy-and-the-sandbox.md)).

The bench tools' own loopback listeners, such as the fake model's, are test tools outside this
rule.

## Alternatives considered

- **No TCP listener at all, other devices only through iroh**: the smallest surface. But it drops
  the local network and Tailscale, which ADR-0018 keeps.
- **A bearer token for every connection**: one mechanism. But a token copied once works anywhere,
  and a device's rights then rest on keeping it secret.
- **A token per child agent from Stage 3**, as M2.0c's plan first said: a label for each child. But
  no barrier against a process of the same user, which reads it as easily as the owner.
- **Secrets in environment variables**: what most CLIs accept. But readable by every process of the
  same user and inherited by every grandchild.

## Consequences

- `pluto-agent` runs as a service unit, never a scope, so that `LoadCredential=` applies.
- The rights per device and their revocation are built with the server, at Stage 5.
- M2.0d's trust map states what each sandbox sees.

## Validation and reconsideration

Reviewed reasoning, with the advisories and sources read on 2026-12-13. The checks, as each part
comes: a socket refuses another user; no listener of Pluto's on an address other devices reach
accepts a connection without a paired key (Stage 5); a request with a foreign `Origin` is refused;
no secret appears in any process's environment (Stage 3); a sandboxed tool sees no control socket
(Stage 3).

A new decision would be proposed to the owner if the person channel of Stage 3 needs a token after
all, or if a transport of Stage 5 cannot authenticate both ends by keys.
