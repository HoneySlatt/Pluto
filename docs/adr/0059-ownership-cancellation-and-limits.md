# 0059. Who owns each state, how work is stopped, and every queue bounded

- Status: Accepted
- Date: 2026-12-13

## Context

The ROADMAP's guarantees ask that a cancelled delegation leave no child running, that a session
killed between an intent and its outcome do nothing twice, that a client taking ten times the
events it can show lag without losing or blocking, and that no work be lost after a crash
([ROADMAP](../ROADMAP.md#quality-bar)). [ADR-0043](0043-each-session-in-its-own-unit.md) runs each
session in its own systemd unit, a delegation tree in one slice, and makes the session's log the
list of live sessions. [ADR-0035](0035-the-sandbox-and-the-vault.md) puts tools in bubblewrap.

Read on 2026-12-13:

- **Orphaned processes** are reported in Codex
  ([#15379](https://github.com/openai/codex/issues/15379), open since 2026-03-21;
  [#26984](https://github.com/openai/codex/issues/26984)), Zed
  ([#56146](https://github.com/zed-industries/zed/issues/56146): 62 of 63 `codex-acp` processes
  orphaned, the oldest 12 days) and OpenCode
  ([#53564](https://github.com/anomalyco/opencode/issues/53564),
  [#50363](https://github.com/anomalyco/opencode/issues/50363)). Codex gives each child its own process group and a parent-death signal, then kills the
  group. A grandchild that calls `setsid` leaves the group, and the parent-death signal fires when
  the parent *thread* exits.
- **Unbounded queues** grew memory in goose (a shell's output buffered without limit,
  [#12464](https://github.com/aaif-goose/goose/issues/12464)) and OpenCode (its core bus, 494 MiB
  at peak, [#66280](https://github.com/anomalyco/opencode/issues/66280)). The ACP crate keeps unbounded channels by its
  stated contract. Codex bounds its app-server's queues at 128 and answers "overloaded"; OpenCode
  fails a subscriber that overflows its 4,096 frames.

## Decision

The owner's decision of 2026-12-13.

**Each state has one owner.** A session's state belongs to its `pluto-agent` process. Inside a
process, each piece of mutable state has one owning task; other tasks send it messages. No global
mutable state. [`ARCHITECTURE.md`](../ARCHITECTURE.md) keeps the table of each state, its owner and
who may change it.

**A cancel never cuts an append.** One writer task per session appends. A cancel stops the
waiting for an append, never the append, which answers with its durable sequence number. A crash
or a forced kill may still tear the last entry, which opening repairs (M2.1). An effect starts only
once its intent is durable, even when tool calls run in parallel.

**Cancellation is a tree**: the session, its turn, a model call or a tool call, the processes it
started, and the child sessions. Each session's unit sits in a slice nested in its parent's, so
that stopping one delegation's slice stops it and its descendants, never its parent; the tree's
root slice still stops the whole tree and caps its memory (ADR-0043). A cancel is cooperative
for a short grace, then forced. Every cancel ends in an entry of the log.

**The kernel's boundaries stop processes.**
- Each session's unit has `KillMode=mixed`: systemd sends SIGTERM to `pluto-agent` alone, which
  closes its log, then SIGKILL to the unit's whole control group.
- Each tool call, and each engine's tree of processes, runs in bubblewrap in a PID namespace of its
  own: when its first process dies, the kernel kills every other, whether it called `setsid` or not.
- A process group is used only where neither exists, and the command line says that the guarantee
  is weaker.

**Every queue is bounded and names its behaviour at the limit.**
- Inside a process, the producer waits.
- A subscriber that falls behind is cut with a "lagged" signal, and reads the log again from a
  sequence number, never a byte offset: the log is the buffer.
- A command from outside, when its queue is full, is refused with the `protocol-overloaded` code
  ([ADR-0060](0060-errors-with-stable-string-codes-and-diagnostics.md)).
- One exception, stated: the ACP crate's own channels are unbounded. Pluto bounds the pipe instead:
  a frame's size is capped, and an agent's output is read only as fast as the log takes it.
- Every cache is bounded in bytes. A tool's output and every read of outside input are capped.

**A panic stops the process.** `pluto-agent` and the bench abort on a panic; the session resumes
from its log, and the crash is counted for the "hours without a crash" budget. The server's policy
is decided at Stage 5.

**Left to M2.1, with its constraint.** Whether a message's streamed pieces enter the log is M2.1's
to decide; whatever it decides, a client that lags in the middle of a stream catches up, and the
compression of a segment never breaks an open reader (on Windows a file that is open cannot be
renamed over).

## Alternatives considered

- **Process groups and a parent-death signal**, as Codex: simple, without systemd or bubblewrap.
  But it is what leaks there: a `setsid` escapes it, and the signal follows a thread.
- **A supervisor that tracks and kills every process**: portable. But one more daemon, which
  ADR-0043 already rejected: it dies at its own update and runs at rest.
- **Unbounded queues where producers are trusted**: no limit to choose. But memory grows with the
  slowest reader, as goose and OpenCode measured.
- **A panic caught per task in `pluto-agent`**: the session keeps running. But its state may be
  half changed, while the log is the truth to resume from.

## Consequences

- Linux's mechanisms; Windows and macOS get their equivalents at Stage 8
  ([ADR-0044](0044-five-platforms-at-going-public.md)).
- M2.3's runner is the first user of the kill boundary: each run in its unit and its namespace.
- Each queue's bound and behaviour are written beside it in the code; the review checks it.

## Validation and reconsideration

Reviewed reasoning; the facts are from the projects' issues and code read on 2026-12-13, and from
systemd.kill(5) and pid_namespaces(7). The checks, as each part comes:

- a tool that starts a grandchild which calls `setsid`, then is cancelled: no process left (M2.3);
- a session's unit stopped during an append: the log ends whole, with the last accepted entry
  (Stage 3);
- a delegation tree cancelled: every child's unit stopped, each log ending with its stop (Stage 3);
- a subscriber that stops reading: cut with "lagged", reads again from its sequence, the writer
  never blocked (Stage 3 for the command line, Stage 5 for the network);
- one delegation cancelled inside a tree: its slice and its descendants stop, its parent and
  siblings run on (Stage 3);
- a command sent to a full queue: refused with `protocol-overloaded`.

A new decision would be proposed to the owner if a supported platform has no boundary that kills a
whole tree, or if the kernel's boundaries cost more than the start budgets of Stage 3 allow.
