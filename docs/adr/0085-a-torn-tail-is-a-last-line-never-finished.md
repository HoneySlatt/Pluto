# 0085. A torn tail is a last line never finished; any other bad line is damage

- Status: Accepted; supersedes in part [0076](0076-the-session-logs-format.md) (what a torn
  tail is)
- Date: 2026-12-14

## Context

[ADR-0076](0076-the-session-logs-format.md) seals a torn segment unchanged and reports other damage,
which the owner acknowledges before the session resumes. It counted as torn "bad bytes inside the
last batch before an unclean stop": the writer syncs one batch of at most 1 MiB at a time, so only
the last batch can be torn.

But a log does not say where its last batch starts. M2.1 read that rule as "bad bytes inside the
last 1 MiB of the segment". The closing review of M2.1 showed what that does: ten entries
acknowledged durable, the writer stopped without closing, one byte of the fifth changed on disk; on
reopening, entries 5 to 11 were gone, no damage was reported, and the next entry took seq 5 again.
With small entries, the last MiB holds thousands of acknowledged entries, intents whose effects ran
among them.

What can tear a segment:
- A process killed while it writes (SIGKILL, the OOM killer) leaves a prefix of its last write.
  The opener syncs the segment before judging it, so nothing reorders: the bad bytes run to the
  end of the file.
- A power cut may persist the blocks of the unsynced batch in any order: whole lines can follow bad
  bytes, all inside that batch.

## Decision

The owner's decision of 2026-12-14.

**A torn tail is the bytes after the segment's last line feed**: a last line its writer never
finished. It is sealed unchanged, as ADR-0076 says, and the next segment's header records where its
whole lines end.

**Any line that ends with its line feed but does not check is damage**, wherever it is, the last
one included: it was finished, and perhaps acknowledged, so it is never dropped in silence. Damage
is reported with `log-entry-damaged` and its range of seqs; a viewer shows it and goes on; whatever
enforces, and the resume, refuse the session until the owner acknowledges the range, which appends
`damage.acknowledged` (ADR-0076).

**What it costs**: after a power cut that fell inside a batch and reordered or zeroed its blocks,
the owner acknowledges a small range before the session resumes. A crash or a kill never asks: what
it leaves is a prefix of its last write, which ends in an unfinished line or at a line's end. No
acknowledged entry ever vanishes without being reported.

The rest of ADR-0076's rule on a torn tail holds: only the lock's holder judges and repairs it, the
opener syncs the segment first, a segment is continued only after a clean stop, readers act on
nothing past the announced head, and references keep (seq, crc).

## Alternatives considered

- **The last MiB as the window**, M2.1's first reading: no question after a power cut. But it drops
  acknowledged entries, and effects already run, without a word.
- **Each batch marked**, an entry of a kind of its own at each batch's start, so that only the last
  batch's end is torn: exact, no question asked. But one more entry for each grouped write, a rule
  more to test, and the mark itself can be damaged.
- **The window kept, what it drops listed** in an entry and shown: no stop at the resume. But
  acknowledged entries and effects already run still vanish; they are only reported afterwards.

## Consequences

- `pluto_log::scan` loses its window: a scan judges the end of a segment by its last line feed.
- A test cuts a segment's last line at every byte (a tear); others damage a line followed by whole
  ones inside the last MiB after an unclean stop, and a finished last line (damage, refused until
  acknowledged).

## Validation and reconsideration

Reviewed reasoning, and the closing review's probe of M2.1, which becomes a test.

A new decision would be proposed to the owner if power cuts make acknowledgements frequent on a
supported machine, which marks on batches would then answer.
