# 0076. The session log's format: checksummed JSON Lines, one entry per finished block

- Status: Accepted; superseded in part by [0085](0085-a-torn-tail-is-a-last-line-never-finished.md)
  (what a torn tail is)
- Date: 2026-12-14

## Context

A session's log is its truth ([ADR-0033](0033-one-pluto-agent-process-per-session.md)).
[ADR-0065](0065-the-session-logs-lasting-rules.md) fixed its lasting rules: segments with a
version each, entries with a kind and a class, a checksum per entry, intents paired with their
outcomes, costs recorded once, blobs by digest, a single rewrite for a leaked secret. Other
decisions bear on it:
- [ADR-0066](0066-the-durable-write-and-the-one-writer-lock.md): one writer under a lock file, a
  failed sync never retried.
- [ADR-0059](0059-ownership-cancellation-and-limits.md): a cancel never cuts an append; whether
  streamed pieces enter the log was left to M2.1.
- [ADR-0062](0062-engines-plutos-loop-and-their-seams.md): an engine's unknown events are kept raw.
- [ADR-0068](0068-the-command-line-and-pluto-agent.md): followers read the log.
- [ADR-0073](0073-permissions-approvals-and-provenance.md),
  [ADR-0074](0074-what-pluto-loads-and-the-trust-gate.md) and
  [ADR-0075](0075-plutos-nix-packages-and-the-engines-clis.md): what the log must record.

M2.1 decides the encoding, the entries, the repair of a torn write, the streamed pieces, and the
size rules.

What the field does, read on 2026-12-14 in each project's source and issues:
- **Codex** writes one JSONL rollout per thread and calls no `fsync` on ordinary writes. It ends a
  torn line with a newline and skips the fragment forever. It has no checksum and no format
  version. Its index is a SQLite view it can rebuild. Users report 70 GB to 1.5 TB of sessions,
  mostly history copied in full at each compaction and fork.
- **OpenCode** uses SQLite in WAL mode with `synchronous=NORMAL`. A part is inserted empty when it
  starts and updated once when it ends; streamed pieces are never stored. Its V2 migration dropped
  6,238 messages.
- **goose** stores one SQLite row per message. One unknown content kind fails the whole session,
  and it never refuses a newer database.
- **Zed** keeps one zstd JSON blob per thread and rewrites it whole on each save.
- **Claude Code** writes one JSONL file per session, one line per finished content block. It has no
  checksum and no lock, writes spliced lines (#81843), and deletes after 30 days by default.
- **Storage engines.** LevelDB and RocksDB frame records with CRC-32C. etcd copies a torn tail to a
  `.broken` file and truncates it; a bad CRC in the middle is fatal. journald seals a damaged file
  and starts another.
- **Measured on the Steam Deck** (NVMe, ext4): appending 1 KiB then `fdatasync` takes 0.72 ms at
  the median and 0.96 ms at p99; the same append without a sync takes 2 µs
  ([`measurements.md`](../measurements.md#the-session-logs-append-m21)).

The challenger also found these facts:
- A vendor engine runs its own tools and model calls.
- A converted recording holds approvals that a script gave, not a person.
- Linux cuts a `write` short when the process receives SIGKILL, so a kill can tear a line without
  any loss of power.
- Resuming a session of 100,000 entries cannot read its whole log within the 2 s budget.

## Decision

The owner's decisions of 2026-12-14, one at a time.

**Encoding: JSON Lines with a CRC-32C per line.**
- One entry is one line of UTF-8 JSON, ended by `\n`.
- The writer serialises each line itself, so it always ends with `,"crc":"xxxxxxxx"}\n`. The CRC is
  the lowercase hex CRC-32C (Castagnoli) of every byte before `,"crc"`.
- The line stays valid JSON, so `jq` and `grep` still work.
- A line is whole only if its CRC matches and its `\n` is there. A byte flipped into `\n` splits the
  line into two halves, and both fail their check.
- The writer escapes control characters, U+2028, U+2029 and U+0085, so no text can break a line.
- The CRC is written by hand, checked on the test vectors of RFC 3720.
- A line is at most 1 MiB, its `\n` included. A reader skips a longer line without buffering it,
  and treats it as damaged.

**The envelope is fixed for good; the format grows only by new kinds.** Each line holds:
- `seq`: the gapless sequence, from 1, continuous across segments.
- `kind`: `family.name`.
- `critical`: `true` or `false`, ADR-0065's class.
- `at`: milliseconds since the Unix epoch. It is shown, and never used to order entries.
- `branch` (optional): the seq of the entry that opened a sub-agent's branch. An entry without it
  belongs to the main thread.
- `cause` (optional): the client's command id.
- `refs` (optional): named links to other entries, each by its seq. `intent` pairs an outcome with
  its intent.
- `body`: the kind's own fields.
- `crc`.

How readers treat the envelope and the numbers in it:
- A reader ignores unknown envelope fields.
- These make a line damaged: a duplicate key, a missing field, a `seq` written as a float, or a
  valid CRC over invalid JSON.
- Sequences, times and token counts are integers.
- Pluto's own costs are integers in billionths of their currency, with the currency named.
- An amount a vendor reports is kept as the text it sent.
- A text field holds valid Unicode. Text that was repaired to become valid is marked lossy. Raw
  bytes go to a blob.
- A vendor's raw event is stored as a JSON string, never embedded as JSON.

**A segment's first line is its header.** It holds:
- `format` (`session-log`, without Pluto's name, per
  [ADR-0063](0063-plutos-name-and-its-data-folders.md));
- `version`, the version of the kinds written;
- `readable_by`, the oldest reader that understands the envelope;
- the session's id, the segment's number and its first seq;
- after a torn segment, the previous segment's valid length and the seq the new segment restarts
  from;
- the resume point (below);
- `crc`.

A reader of a version at least `readable_by` and below `version` shows the log read-only, and shows
its unknown kinds as unknown. A reader older than `readable_by` refuses the log with
`log-version-newer`, whose message says to update Pluto. The envelope does not change, so
`readable_by` stays 1.

**Entries: one per finished content block, in two families of effects.**
- **Effects Pluto runs** keep ADR-0065's gate: the intent is durable before the effect starts, and
  its outcome comes after.
  - `model.call` and `model.outcome`. The call holds the digests of the profile, the system prompt
    and the tool set (ADR-0065's per-turn digests) and the context's range. The outcome holds the
    stop reason, the billed quantities raw, the billing route, and the cost with the price table's
    version.
  - `action.intent` and `action.outcome`. The intent holds the typed action, its action class, its
    provenance and the approval it ran under, with `refs.walls` naming the sandbox's walls. The
    outcome holds the content, the status, the details (exit code, diff, counts) and any
    truncation.
  - `hook.intent` and `hook.outcome`.
- **Effects an engine reports** claim no gate and no walls: `model.reported` and `action.reported`.
  They carry the engine's own ids and provenance `engine`. Usage taken from cumulative counters is
  stored as deltas, marked so.
- **`model.block`**: one finished block, either text, reasoning (with its signature, or redacted) or
  a tool use. `refs.call` names its call. A tool use's `action.intent` names its block, since some
  providers give tool calls no id.
- **The session**:
  - `session.start`: its origin (native, converted from a recording named by its digest, or
    imported); its parent and time limit; its engine, with the CLI's store path and version; an
    optional workspace; the model and profile.
  - `session.resume` and `session.stop`.
  - `session.exposed`, with what exposed it.
  - `engine.session`: the engine's own session id, which may change at a resume.
  - `engine.capabilities`.
- **Turns and messages**:
  - `turn.start`, from a person or from an agent; `turn.end`, with its outcome.
  - `message.user` and `message.steer`.
  - `command`: a command's id and the digest of its content.
- **People and the sandbox**:
  - `approval.request` and `approval.answer`. Each answer names who gave it: the person's channel,
    an agent within a named grant, an engine's own report, or a recording. Only a native session's
    person-channel or in-grant answers count as approvals.
  - `question.asked` and `question.answered`.
  - `sandbox.walls`: the walls, stored once and referenced afterwards.
  - `sandbox.refused`, flagged.
- **Context and content**:
  - `context.edit`: a compaction names the range it replaces by seq and never copies it.
  - `loaded`: a file's path from its root, its layer and its digest.
  - `fetch`: a URL, its blob, its provenance.
- **The rest**:
  - `engine.raw` (informational): an unknown vendor event.
  - `error`.
  - `interrupted`: closes an intent or a call left open at resume, "outcome unknown".
  - `damage.acknowledged`.
  - `segment.closed`.
  - `redaction`.

Version 1 defines the shape of the kinds that M2.1's converters and tests write. The other names
above are reserved; the stage that first writes each one defines its shape, as a new kind in a
later version. That stage is Stage 3 for `hook.*`, `sandbox.*`, `loaded`, `fetch`,
`context.edit`, `message.steer` and `engine.capabilities`. A shape fixed now, with nothing writing
it, could never change afterwards.

Room kept for later: `checkpoint` (Stage 3); a session without a workspace.

**Only a native log is resumed.** A converted or imported log is shown, never resumed or continued.
A new native session may reference it by (session, seq, crc). A fork references the same way and
never copies history.

**A torn tail: seal the segment, change nothing.**
- Only the lock's holder judges and repairs a tail.
- When it opens a log, the writer syncs the last segment before validating it. A process killed
  mid-write then leaves its cached bytes durable, and only a power loss can lose an entry a reader
  saw.
- If the tail is torn, the segment stays byte for byte as it is, sealed, and a new segment starts.
  The torn entry was never acknowledged, so its seq is free again.
- A segment is continued only if it ends with `segment.closed`, written by a clean stop, and only
  if its version is the current one and it has room left. After a failed sync or any other unclean
  stop, the writer starts a new segment.
- Group commit writes each batch in one `write` of at most 1 MiB, or of a single entry, with one
  unsynced batch at a time. Bad bytes inside the last batch before an unclean stop are a torn tail.
- A reader never acts on, nor forwards, an entry past the head the writer has announced. Whatever
  keeps a reference to an entry (the index, a parent's log, a remote client) keeps (seq, crc) and
  checks both when it uses it.

**Damage elsewhere** is a line that fails its check before the torn region, or a seq that skips or
repeats.
- It is reported with `log-entry-damaged` and the range of seqs.
- A viewer shows it and goes on.
- Whatever enforces, and the resume, refuse the session until the owner acknowledges the range by a
  command, which appends `damage.acknowledged`.

**Streamed pieces stay out of the log.**
- Pieces travel only over the agent's socket. The agent keeps the open block in memory.
- A follower that lags or connects mid-stream first receives the block's text so far, then the
  pieces. Each is placed by the call's seq, the block's index and a byte offset.
- Each follower's queue of pieces is bounded. At the limit, the queue is cleared and the snapshot
  is sent again.
- A finished block becomes `model.block`. For ACP, which marks no block's end, a block ends when
  the kind of update changes, at a tool call, or at the end of the turn.
- An interrupt, a cancel, a provider's error or a SIGTERM appends the open block, marked partial.
  Only a kill loses it; the call is then closed as interrupted.
- The context view answers a tool use that has no result with a stated "interrupted" result.
- An approval request or a question is not an effect: it stays pending through a resume.

**Who waits for durability.** Only gates wait: an effect's intent, a command's answer, the end of a
turn. The model's stream never waits on a sync. An intent reserves its outcome's place in the
writer's queue, so an outcome never waits on a full queue and a cancel cannot drop it.

**Size.**
- Any text field over 32 KiB, in any kind, becomes a reference to a blob: `blobs/sha256-<hex>` in
  the session's folder, with the byte count and the media type.
- The digest is typed: 64 lowercase hex characters. No path is ever built from an entry's text.
- A blob is synced with the batch that names it. It is verified when read, before a model or an
  enforcer sees it.
- Identical content is stored once.
- SHA-256 comes from the `sha2` crate (RustCrypto, MIT OR Apache-2.0), which also hashes ADR-0074's
  loaded files.

**Segments.**
- A segment rolls at 8 MiB, at a change of version, and after a torn tail. Its name is
  `log/<8 digits>.jsonl`.
- A compressed segment is `<8 digits>.jsonl.zst`. It is made of independent zstd frames that end on
  line boundaries, with the seek table of zstd's seekable format. It is written durably and
  verified by decoding it whole, then the plain file is removed.
- A reader opening a segment by number tries `.zst` first. On Windows it treats a refused plain
  name as absent.
- The compressor and its dependency come at Stage 3, when the storage budget is first measured on
  real sessions.

**The resume point.** Each segment's header records what a resume needs from the segments before
it:
- the seq of the compaction in effect;
- the intents, calls, approval requests and questions still open;
- the commands of the last 24 hours, with their digests
  ([ADR-0078](0078-commands-recognised-for-24-hours.md)).

A resume reads the last header, then from the compaction on.

**Redaction**, the one rewrite:
- The entry keeps its seq and its kind. Each secret span is replaced by a marker, and the CRC is
  computed again.
- A `redaction` entry names the seq, the old CRC and the new one.
- A blob holding the secret is written again under its new digest, and the entry is updated to
  name it.
- The masker runs before content is hashed.
- The segment's backup holds the secret. It stays in the state folder, listed, until the owner's
  command that confirms the redaction removes it.

**The data root's layout 2, compatible with 1** ([ADR-0071](0071-the-data-layouts-compatibility.md)):
- Sessions live in `sessions/<session id>/`, each holding `lock`, `lock.holder`, `log/` and
  `blobs/`. The folder is not sharded.
- Only the holder of the root's lock writes the layout file. An agent reads it without that lock,
  and refuses a root whose compatible version is above its own.

## Alternatives considered

- **Binary frames around JSON** (length and CRC, as etcd and LevelDB do). The framing is exact. But
  text tools can no longer read the files, and a damaged length loses the way unless blocks are
  added.
- **A binary encoding** (CBOR). Smaller before compression. But the content is mostly text and
  vendors' JSON, so compression leaves little gain, and the files are unreadable without Pluto.
- **One entry per whole message.** Fewer entries. But a crash loses the blocks that had already
  finished, and a long message passes the line limit.
- **Each vendor event kept raw, with Pluto's entries as a view.** A mapping bug could be fixed
  afterwards. But the log would differ per engine, against ADR-0033. Its size about doubles, and
  Pluto would depend on each vendor's format forever.
- **Truncating a torn tail after copying it aside**, etcd's way. Tidier files. But it rewrites the
  log, which ADR-0065 keeps for a redaction, and a bug in the validator would cut valid entries.
- **Codex's way**: end the torn line and go on in the same file. Simplest. But a torn tail then
  looks like damage in the middle, and the debris stays forever.
- **Streamed pieces in the log, or regular partial entries.** The partial text survives a kill.
  But it is stored twice, with hundreds of entries per answer, and a slow disk would slow the
  stream.
- **zstd now.** The log is complete from M2.1. But it brings a C dependency before the real size is
  known.
- **BLAKE3.** Faster. But it is not the standard that Nix, git and the vendors publish, and the
  HP's Athlon has SHA instructions.
- **No resume point in version 1.** A simpler format. But logs are never migrated, so every
  version-1 log would be read whole forever.

## Consequences

- `pluto-log` holds the line, the envelope, the kinds, the header, the validation, the context view
  and the thread view. It has no I/O.
- `pluto-session` holds the writer under its lock, the batches and their syncs, the repair, the
  blobs, the reader from a seq, and the redaction.
- `pluto-platform` gains its append primitive (ADR-0066) and lock-free reading of the layout.
- `pluto-base` gains the time type.
- `sha2` is a new dependency.
- The converters of Stage 1's recordings write logs whose origin is converted. A vendor's events
  map to the reported family.
- Each kind's serialisation is held by a golden file per kind. A change to a released kind fails
  the tests.
- The corpus holds a log of version 1, and logs from a future version: unknown kinds of both
  classes, and a `readable_by` above 1.
- `fuzz/` gains targets for the line, the envelope, the header and the repair.
- A follower's snapshot and its pieces are carried by the agent's socket protocol, at Stage 3.

## Validation and reconsideration

The design was surveyed in five projects, challenged once, and then decided. The checks, in
`cargo test -p pluto-log -p pluto-session` and the converters' tests:
- an empty log and a huge one (100,000 entries), its resume and a read from a seq timed;
- malformed lines, damaged lines and torn tails, including a write cut short by SIGKILL;
- a second writer refused;
- a newer `readable_by` refused with its plain message;
- unknown kinds kept and shown;
- an intent without its outcome closed as interrupted;
- the redaction's backup and its single rewrite;
- a segment read while it is replaced by its compressed form.

The figures, an append's time and a log's size per turn, are in
[`measurements.md`](../measurements.md).

A new decision would be proposed to the owner in any of these cases:
- the HP's sync time makes gated appends cost more than Stage 3's budgets allow;
- the storage budget cannot be met with compressed segments;
- a later stage needs a field in the envelope.
