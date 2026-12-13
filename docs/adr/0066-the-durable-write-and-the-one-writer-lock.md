# 0066. One durable write and one writer's lock, on every platform

- Status: Accepted
- Date: 2026-12-13

## Context

The bar promises that power lost or a full disk during a write leaves what was written before, and
a draft whole ([ROADMAP](../ROADMAP.md#quality-bar)). The egui client writes files at seven places
with a temporary file and a rename, none with an `fsync` ([`debt.md`](../debt.md)). The session log
has one writer, under a lock whose holder's death the kernel ends
([ADR-0043](0043-each-session-in-its-own-unit.md)). Both are portable now
([ADR-0044](0044-five-platforms-at-going-public.md)).

What holds on 2026-12-13:
- **None of the four projects surveyed writes durably throughout.** Zed and the `tempfile` crate
  sync nothing; goose never syncs the folder; Codex syncs its logs only for some items.
- **Linux.** `fsync(2)` does not make a file's directory entry durable; the folder must be synced
  too. A failed `fsync` must never be retried into a success: the kernel reports a write-back error
  once and may drop the data (PostgreSQL's finding of 2018, which now stops on such a failure).
- **macOS.** Rust's `File::sync_all` and `sync_data` call `fcntl(F_FULLFSYNC)`, which flushes the
  drive's cache.
- **Windows.** No documented call flushes a folder without administrator rights; NTFS journals the
  rename. Since Rust 1.85.1, `std::fs::rename` tries `MoveFileExW` first, then a rename with POSIX
  semantics; std opens files sharing delete by default.
- **Locks.** `std::fs::File::try_lock` (Rust 1.89) uses `flock` on Linux and macOS and
  `LockFileEx` on Windows; the kernel releases the lock when its process dies, Windows after a delay
  that "depends upon available system resources". Windows' locks are mandatory and an append-only
  handle cannot be locked. Codex takes one lock file per thread, waits a bounded time, and names a
  possibly suspended holder in its error.

## Decision

The owner's decision of 2026-12-13.

**One function writes a whole file**: `pluto-platform`'s durable write. A temporary file is created
exclusively, under a unique name, in the target's folder; the bytes are written and synced
(`sync_all`); the temporary is renamed over the target; on Unix the folder is synced. On Windows no
folder flush exists, and the documentation says so. A sharing violation on Windows, from another
program holding the file, is retried for at most a second, then reported. Line endings are the
format's, never the platform's.

**A failed sync is never retried.** The error, with its code, is returned; the temporary is
removed; the caller treats the data as not durable. The log's writer stops at its first failed
sync; reopening the log repairs it.

**The log's append** (opened for append, written, synced) is `pluto-platform`'s second primitive,
built by M2.1. Entries waiting at the same time are synced together.

**The lock is a separate file**, `lock`, beside what it guards, never the guarded file itself,
taken with `File::try_lock`. A taker waits a bounded time, about 2 seconds, before it reports the
resource in use. The holder writes its pid, unit, boot id and start time beside the lock, and the
error names them: a frozen holder looks alive. Listing sessions never probes every lock: the index
knows which have ended, and a probe takes a shared lock. No child process keeps a lock: std opens
files close-on-exec, and a test checks it.

**Clippy refuses every other way to write a file** in the new foundation:
`std::fs::write`, `std::fs::rename`, `std::fs::copy`, `File::create`, `File::create_new`,
`File::options`, `OpenOptions::new`, and their tokio forms. `pluto-platform` uses them, each place
marked with its reason. Crates that write files on their own (tempfile, fs-err, atomicwrites and
the like) may enter only through `pluto-platform` (`deny.toml`'s `wrappers`). The bench tools, which
predate the rule and one of which cannot change before the fork's next replay, are linted apart
without it; a new crate is under the rule by default. A test crate that calls each refused
function must fail clippy.

**Tests, each said for what it proves**, on Linux, Windows and macOS in CI:
- atomicity: a child process killed between each step leaves the old or the new content;
- the order of system calls, on Linux, under `strace` (write, sync, rename, folder sync), which a
  kill cannot prove;
- errors, through a fault hook compiled only for tests: a full disk, a failed sync, a failed
  rename leave the target untouched and no temporary;
- on Windows, a reader holding the target open;
- the lock refused to a second process, released when its holder is killed.
Power loss is not tested in CI; on macOS and Windows, durability rests on reasoning.

**Measured**: the durable write's time, its sync included, labelled with its machine.

## Alternatives considered

- **`tempfile`'s `persist`**: common. But it syncs neither the file nor the folder.
- **`atomicwrites`**: it syncs both. But under MIT alone, last released in 2024, and nothing the
  standard library lacks.
- **Syncing only at chosen moments**, as Codex does: faster. But a write reported done can vanish.
- **The lock on the log itself**: one file fewer. But on Windows it blocks the log's readers, and
  an append-only handle cannot be locked.
- **A kill test alone**: simple. But it passes with no sync at all, since a killed process's writes
  stay in the page cache.

## Consequences

- `strace` enters the development shell, for the checks only.
- M2.1's log, M2.3's results files and every later format use these two primitives.
- The egui client's seven sites stay debt until the client is replaced.

## Validation and reconsideration

Reviewed reasoning, from the platforms' documentation and Rust's source read on 2026-12-13. The
tests above run in `scripts/check.sh` and in CI's Windows and macOS jobs; the figures go to
[`measurements.md`](../measurements.md).

A new decision would be proposed to the owner if a platform offers no sync or no lock that the
kernel releases, or if the sync's cost at each append breaks a budget of Stage 3.
