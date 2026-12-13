# 0064. Identifiers are UUID v7, made in the core from inputs

- Status: Accepted
- Date: 2026-12-13

## Context

Sessions, delegation trees, commands, approvals and devices need identifiers that stay unique
across machines and years, and that never depend on where or how Pluto runs
([ADR-0044](0044-five-platforms-at-going-public.md)). The core is pure: it reads no clock and no
random source ([ADR-0058](0058-tokio-at-the-edges-a-pure-core.md)).

The field, read on 2026-12-13:
- **Codex** makes its thread ids with UUID v7 ("some use cases rely on that").
- **Zed** uses UUID v4, but keys remote threads on a container's id: threads are lost when the
  container is rebuilt (zed-industries/zed#56576, open).
- **OpenCode** has its own scheme, `ses_` and 26 characters, ordered by time.
- **goose** counts sessions per day per database (`YYYYMMDD_N`), so two machines make the same
  ids.
- A client that numbers its commands from 1 would collide with another client doing the same, and
  a retried command would be taken for another's.

## Decision

The owner's decision of 2026-12-13.

**UUID v7** (RFC 9562): 48 bits of milliseconds, then 74 random bits. Ids sort by creation time,
which serves listings and the index.

**Typed per kind** in `pluto-base`: a session's id and a command's id are distinct types and never
mix. They are written in canonical lowercase text; the field says the kind, not a prefix.

**Made in the core from inputs**: the time in milliseconds since the Unix epoch and 10 random bytes,
given by the caller. Through the `uuid` crate (MIT OR Apache-2.0), without its features that read
randomness.

**Never derived** from a path, a host, a user, a container, or a path's case.

**A log's entry has no id of its own**: it is named by its session's id and its sequence number.

**A command's id is a UUID, chosen by its client.** The command line makes one for each call and
accepts one given for a retry. A free string is refused.

**For people, the end.** Short forms shown to people use the id's last characters: the first eight
change only every 65 seconds.

**Imported ids.** The fork's history, imported at Stage 5, gets v7 ids built from each item's
original time and a digest of the fork's id, so that the import can resume and finds the same ids.

## Alternatives considered

- **UUID v4**: reveals nothing. But listings and the index lose the order of creation.
- **An own scheme or ULID**: shorter, a readable prefix. But not a standard every language parses,
  and each client must learn it.
- **A counter per machine**: short and readable. But it collides as soon as there are two
  machines.
- **Writing the UUID code by hand**, about 40 lines: no dependency. But parsing and formatting are
  where hand-made ids go wrong, and the crate builds a v7 from given inputs.

## Consequences

- `uuid` enters `pluto-base`, its default features off.
- A v7 reveals when it was made; the bench's public outputs and exports may rewrite ids.
- The id parser reads outside input, so it is fuzzed from its first line (ADR-0048).

## Validation and reconsideration

Reviewed reasoning. Tests in `pluto-base`: an id from given inputs is the same on every platform;
parsing refuses uppercase, braces and other versions where a v7 is expected; the parser's fuzzing
target finds no panic.

A new decision would be proposed to the owner if a supported platform or a peer protocol requires
another identifier form.
