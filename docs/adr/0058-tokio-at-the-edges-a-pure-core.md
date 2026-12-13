# 0058. tokio at the edges, a pure core

- Status: Accepted
- Date: 2026-12-13

## Context

The new foundation waits on models' streams, agents' processes, files, sockets and, later, the
relay. It must stop at once when asked, and wake nothing at rest
([ROADMAP](../ROADMAP.md#2-principles)). Today's shared core, `pluto-core`, uses threads, blocking
calls, `eventfd` and `poll()`, and wakes 1.1 times a second to send its pings
([`ARCHITECTURE.md`](../ARCHITECTURE.md#limits-of-the-code-as-it-is)).

Read on 2026-12-13:

- **The crates Pluto plans to use.** rmcp 3.13 (MCP, [ADR-0062](0062-engines-plutos-loop-and-their-seams.md)),
  iroh 1.7 (the relay, [ADR-0007](0007-several-servers-and-a-relay.md)) and reqwest 0.13 require
  tokio; agent-client-protocol 5.9 and hyper 1.13 work with any runtime.
- **tokio 1.54.2** (MIT, MSRV 1.85) supports Linux, Windows, macOS, Android and iOS. Its source
  shows that an idle runtime parks without a timeout when no timer is pending, and that an idle
  thread of its blocking pool exits after 10 seconds.
- **The field.** Codex and goose run tokio everywhere, without a core free of I/O. Zed runs its own
  executors, with a two-thread tokio runtime beside them. The wake-ups at rest come from the
  applications' own timers: Codex prunes its log database every 30 minutes, Zed sends telemetry
  every 5 minutes.
- **Cores without I/O**, such as quinn-proto and rustls's unbuffered API, are state machines whose
  every function that needs the time receives it; their tests run without sockets or sleeps.

## Decision

The owner's decision of 2026-12-13.

**tokio at the edges; the core never sees it.** The core layer
([ADR-0057](0057-the-new-foundations-crates-in-five-checked-layers.md)) is pure: the time, fresh
ids and randomness are its inputs, and its I/O is done by its callers.

**The runtime's flavour is chosen per program.**
- `pluto-agent` (one session per process), the bench and the command line: a current-thread
  runtime. The agent's tools run as processes of their own, so one thread suffices and costs least.
  - Nothing long runs on the runtime's thread: diffs, syntax checks, token counts and large JSON
    go to the blocking pool, whose size is capped.
  - Long work checks for cancellation as it goes.
  - Child processes are started only from the runtime's thread: a parent-death signal fires when
    the thread that started the child exits, and the blocking pool's threads exit when idle.
- The client: uwui's executors, with uwui's tokio adapter on native targets and the web's own
  loop on the web (SlimeEngine's ADR-0190, uwui's requirements).
  `pluto-client` stays pure; its transport is an edge with a native and a web backend.
- The server: a multi-thread runtime; its thread count is set at Stage 5, measured.

**Nothing wakes at rest.** A timer exists only while work runs (a call's deadline, a grace before a
forced stop), with one exception: an idle session's process sets one timer after its last turn,
which stops it ([ADR-0062](0062-engines-plutos-loop-and-their-seams.md)) and fires once. Upkeep runs at start or on an event, never on a period. A peer's liveness at rest
comes from the socket on the same machine, and from the kernel's TCP keepalive over the network,
never from a ping of Pluto's own; iroh's connection is measured at Stage 5.

**Tests.** The core is tested without a runtime. The edges are tested with tokio's paused time,
except where real processes run, which need real time: paused time jumps the clock whenever the
runtime parks with a timer pending.

## Alternatives considered

- **Threads and blocking calls, tokio only inside the wrappers that need it** (MCP, the relay):
  the least machinery in principle, as `pluto-core` does today. But two models in one program, a
  thread per stream, blocking reads that cannot be cut cleanly when a turn is interrupted, and
  tokio comes in anyway.
- **tokio everywhere, no pure core** (Codex, goose): the least ceremony. But replays, fuzzing and
  deterministic tests then need a runtime, and the core fills with I/O, as Codex's did.
- **Another runtime** (smol, async-std): smaller. But rmcp, iroh and reqwest require tokio.
- **A multi-thread runtime in `pluto-agent`**: no care about long work on the runtime's thread.
  But more threads and memory for one session, on the HP's two cores.

## Consequences

- tokio and tokio-util (cancellation tokens), both MIT, are asked of the owner as dependencies when
  the first crate that needs them comes.
- A newcomer learns which layer may await, and the rule on long work.
- The client's ping and its wake-ups end with the frozen client at Stage 5.

## Validation and reconsideration

Reviewed reasoning, with facts read in tokio 1.54.2's source (the current-thread and multi-thread schedulers' park, the
time and I/O drivers, the blocking pool) and in the crates' manifests on crates.io, on 2026-12-13.
Measured from Stage 3: `pluto-agent`'s wake-ups at rest, by `pidstat -w`, must be zero; its memory
and start against the budgets Stage 3 sets.

A new decision would be proposed to the owner if a current-thread `pluto-agent` misses its
interrupt latency because of work that cannot leave its thread, if tokio stops supporting one of
the five platforms, or if rmcp, iroh and reqwest stop requiring it.
