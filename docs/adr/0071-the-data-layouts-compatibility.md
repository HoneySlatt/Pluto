# 0071. The data root's layout names the oldest version it stays compatible with

- Status: Accepted; supersedes in part [0063](0063-plutos-name-and-its-data-folders.md) (the data
  root's layout version)
- Date: 2026-12-14

## Context

[ADR-0063](0063-plutos-name-and-its-data-folders.md) put a version file at the data root, its
layout, and had an older Pluto refuse a newer layout. M2.0c's closing review found what that does
to a rollback: M2.1 adds the sessions' folder, an additive change that raises the layout; a Pluto
rolled back after it would then refuse the whole data root. NixOS rollbacks are routine on the
owner's machine. That contradicts [ADR-0065](0065-the-session-logs-lasting-rules.md) (an older
Pluto shows a newer log read-only) and [ADR-0070](0070-updates-and-migrations.md), which rejected
refusing to start after a rollback.

File systems and databases meet the same problem with a second number: SQLite's header keeps a
read version and a write version, ext4 marks each feature compatible, compatible for reading only,
or incompatible. No data root exists yet outside tests, so the file's form can still change.

## Decision

The owner's decision of 2026-12-14.

**The layout file names two versions**: the one that wrote the root, and the oldest that can still
use it, `layout 2 compatible 1` and a line feed.

**A Pluto uses a root when it knows at least the compatible version**, whatever version wrote it.
One older than that refuses the root with `platform-layout-newer`, which says to update Pluto.

**Each change of the layout chooses its compatible version honestly**: it stays where it was when
an older Pluto can read and write the new layout without misreading or damaging it (a folder it
does not know, which it leaves alone); it rises to the new version when an older Pluto would
misread or damage the root.

The rest of ADR-0063's rule on the layout holds: the file at the data root, read bounded, fuzzed,
each version in the corpus, a root with files but no layout refused.

## Alternatives considered

- **One number, raised only by a change an older Pluto cannot read**: the file unchanged. But
  nothing in the file then stops an older Pluto from writing a layout it does not know, and every
  future change rests on its author's judgement alone.
- **Three levels, as ext4's features** (compatible, compatible for reading, incompatible): an older
  Pluto could open a root read-only. But a third state to build and test before any need; the
  session logs already give an older Pluto its read-only view (ADR-0065).

## Consequences

- `pluto_platform::layout` reads and writes both numbers; the corpus's layout 1 is
  `layout 1 compatible 1`.
- M2.1's layout 2 states whether it stays compatible with 1.

## Validation and reconsideration

Reviewed reasoning. Tested in `pluto-platform`: a newer layout compatible with this Pluto's is used;
one that is not is refused; the parser refuses a compatible version above the written one; the
parser is fuzzed.

A new decision would be proposed to the owner if a change needs an older Pluto to open the root
read-only, which the third level would give.
