# 0070. No updater of Pluto's own; logs never migrated, the rest migrated with a way back

- Status: Accepted
- Date: 2026-12-13

## Context

The bar promises that an update or an interrupted migration loses no thread and no draft, that
older logs are read forever and that an older Pluto refuses a newer log
([ROADMAP](../ROADMAP.md#quality-bar)). Nothing leaves the machine without consent, update checks
included ([ADR-0009](0009-secrets-privacy-and-the-sandbox.md)). Pluto is installed by Nix today;
other packages come at Stage 8 ([ADR-0044](0044-five-platforms-at-going-public.md)). Sessions run
in their own units and survive the server's update ([ADR-0043](0043-each-session-in-its-own-unit.md)).

The field, read on 2026-12-13:
- Codex, goose, Zed and OpenCode each update themselves. OpenCode's and goose's updaters work
  against Nix packaging (anomalyco/opencode#52122, aaif-goose/goose#14180); Zed turns its own off
  when a package manager installed it. Codex's daemon kills running turns at each update
  (openai/codex#40969, open).
- None backs up before a migration. OpenCode's move to its V2 storage dropped 6,238 messages and
  marked itself done (#52226); goose orphaned 52 sessions (#8638); Zed migrated no thread through a
  race at load (#54618), and refuses a database a newer Zed migrated.
- Nix keeps the store paths of running processes as runtime roots (`nix-store --gc --print-roots`,
  checked on the Steam Deck on 2026-12-13).

## Decision

The owner's decision of 2026-12-13.

**No updater of Pluto's own.** The system's package manager updates Pluto; no update check is made
without the owner's consent. Stage 8 reconsiders it for Windows and macOS: on request only, never
replacing a binary under a running session.

**A running session keeps its programs.** A `pluto-agent` keeps its binary to its end; it records
the store path of its engine's CLI at its start and uses that one for the whole session. The newer
server and command line speak its revision ([ADR-0067](0067-plutos-protocol.md)).

**Logs are never migrated** ([ADR-0065](0065-the-session-logs-lasting-rules.md)).

**The index is derived.** An additive change to its schema is migrated in place; any other rebuilds
it from the logs, the sessions' list first (from each log's first and last entries), their full
text after. Its budget is the history import's: 60 seconds on the high tier, 5 minutes on the HP.
An older Pluto checks its index against the sessions' folders before it uses it.

**Settings and the server's own records are migrated with a way back.** A copy is made before each
migration; the write is durable ([ADR-0066](0066-the-durable-write-and-the-one-writer-lock.md)); a
migration that skipped an item is never marked done. An older Pluto, after a rollback, falls back
to the copy made before the migration and says so; it never writes data newer than it knows.

## Alternatives considered

- **An updater of Pluto's own, on request**, as Zed: comfort outside Nix. But one more component
  to keep, sign and reconcile with every package manager, for platforms that come at Stage 8.
- **Migrating the index always in place**: no rebuild. But a failed migration of derived data then
  needs a recovery path that a rebuild gives for free.
- **Refusing to start after a rollback**: no risk of mixing versions. But NixOS rollbacks are
  routine, and the copy made before the migration is the state that version knew.

## Consequences

- Each format's reader knows the versions before it, and the corpus holds a file of each.
- The index's rebuild time is measured on a copy of the owner's history when the desktop is back.

## Validation and reconsideration

Reviewed reasoning. The checks, as each format comes: a migration cut midway resumes or leaves the
copy; a downgrade after an upgrade finds its copy; a migration that skips an item is not marked
done; the index rebuilt within its budget on a copy of the history.

A new decision would be proposed to the owner if Pluto ships outside a package manager, or if the
index's rebuild cannot meet its budget.
