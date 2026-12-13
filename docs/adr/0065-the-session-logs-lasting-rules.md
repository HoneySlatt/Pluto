# 0065. The session log's lasting rules

- Status: Accepted
- Date: 2026-12-13

## Context

A session is an append-only log on disk, its truth
([ADR-0033](0033-one-pluto-agent-process-per-session.md)). M2.1 writes its format: the encoding,
the entries, the repair of a torn write. Some rules must hold whatever that format is, and must be
fixed before it, because a log already written cannot gain them.

Already decided:
- one writer per session, under the log's lock
  ([ADR-0043](0043-each-session-in-its-own-unit.md), [ADR-0059](0059-ownership-cancellation-and-limits.md));
- an intent entry before each effect Pluto runs, an outcome entry after; on resume, an intent
  without an outcome is closed as "interrupted, outcome unknown" and never run again; a cancel never
  cuts an append (ADR-0059; the [audit of 2026-11-17](../audits/2026-11-17-architecture-and-contribution.md#findings),
  finding 3);
- a gapless sequence per session; each child's parent and time limit; who gave each approval,
  under which grant (ADR-0043); the client's id of the command that caused an entry; provenance; a
  vendor's unknown event kept raw ([ADR-0062](0062-engines-plutos-loop-and-their-seams.md)).

What the field showed, read on 2026-12-13:
- Codex writes JSON Lines and repairs a torn last line by starting a new one; it rarely syncs.
  Zed and goose rewrite rows in SQLite. OpenCode's move to its V2 storage dropped 6,238 messages and
  marked itself done (anomalyco/opencode#52226).
- Anthropic's usage record bills more than tokens: cache writes by lifetime (5 minutes, 1 hour),
  web searches and fetches, a speed and a region. Ollama's tool calls may have no id; tool calls
  parsed from a model's text never do.
- An unknown entry that an enforcer skips can be a revocation (RFC 5280's critical extensions).

## Decision

The owner's decision of 2026-12-13.

**Versions per segment.** A log is a numbered series of segment files, its sequence continuous
across them. Each segment's header names its format version. A writer never appends to a segment
of another version: after an upgrade, a resumed session opens a new segment. A log is never
migrated in place. Every past version stays readable forever, held by the corpus
([ADR-0048](0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md)). An older Pluto shows a newer log
read-only, and never appends to it nor resumes it.

**Entries name their kind and their class.** The writer marks each entry *critical* or
*informational*. A viewer shows an entry of an unknown kind as unknown and keeps its bytes. Whatever
enforces (a policy, a permission, a budget) refuses an unknown critical entry. Resuming a session
needs every entry known: an unknown entry would silently leave the context.

**A new meaning is a new kind**, never a new field in an existing kind, which an older reader would
ignore without knowing it.

**An intent and its outcome are paired by the intent entry's sequence number.** A provider's call
id, when there is one, is data.

**Costs are recorded once, where they happen.** For each model call, an entry holds the billed
quantities as the provider reports them (a name, an amount, a unit), kept raw; the billing route
(an API key, a plan, a gateway, a local model); and the cost, priced by a versioned price table
named in the entry. A provider's cumulative counters are stored as per-call deltas, marked so. A
vendor engine's figures are marked as reported. Totals are views, never entries.

**Pluto never deletes a log of its own accord.** Only the owner deletes: by a command, or by a
retention rule the owner wrote, shown before it acts. Each deletion is recorded in the server's own
records, never only in the index, which is rebuilt.

**Secrets are masked before an entry is appended**, so that neither the log nor a model's context
holds them ([ADR-0009](0009-secrets-privacy-and-the-sandbox.md)). If one slips through, a
redaction entry allows one rewrite of a closed segment, on the owner's command only, after a
backup. It is the only rewrite a log ever receives.

**Integrity.** Each entry carries a checksum, so that corruption is found anywhere, not only at
the tail. Entries are ordered by their sequence, never by their time. Encryption at rest is left
to the disk, and said so.

**Room kept now**, each a kind M2.1's format reserves, built at its stage:
- checkpoints of the files agents change (Stage 3);
- at each turn, the digests of the profile, the system prompt and the tool set, their contents
  stored once by digest in the session's folder (the bench);
- sessions with no repository, their workspace optional (the chat, the assistant);
- closed segments compressible: the compressed copy written durably, then the old file removed;
  readers that hold it keep reading on every platform (the storage budget);
- large content, such as fetched pages and long tool outputs, stored once by digest in the
  session's folder and named by it; M2.1 sets the threshold.

## Alternatives considered

- **One version in the log's header**: simpler. But a session resumed after an upgrade would mix
  versions under one header, and an older Pluto after a rollback would resume it.
- **Only unknown critical entries refused at resume**: more sessions resume. But an unknown
  informational entry that feeds the context would vanish from it unseen.
- **Fixed cost fields** (tokens in, out, cache read, cache write, reasoning): simpler to sum. But
  they cannot hold what providers already bill.
- **A default retention**, such as 90 days: bounded storage. But it breaks "nothing is ever lost";
  compression of closed segments serves the storage budget instead.
- **No rewrite, ever**: the log's promise kept absolute. But a leaked key could then be removed
  only by deleting its whole session.
- **A hash chain**: proves order. But it stops no writer that runs as the same user; a checksum per
  entry finds the damage that happens.

## Consequences

- M2.1's format holds segments with versioned headers, entry kinds and classes, checksums, the
  reserved kinds, and blobs by digest.
- The masker runs in the writer's path; its patterns stay in one place, with tests.
- The price table is a versioned data file; a price change is a new version, never a rewrite.
- The corpus holds a log of every past version, and logs from the future (unknown kinds, both
  classes).

## Validation and reconsideration

Reviewed reasoning; no log exists yet. The checks come with M2.1: the corpus read by every version
since; an unknown critical entry refused by an enforcer and shown by a viewer; a resume refused on
an unknown entry; a session resumed after an upgrade opens a new segment; a torn tail repaired; a
corrupted entry in the middle found by its checksum; the redaction's backup and single rewrite.

A new decision would be proposed to the owner if the storage budget cannot be met with compressed
segments, or if a format requirement of a later stage cannot fit a reserved kind.
