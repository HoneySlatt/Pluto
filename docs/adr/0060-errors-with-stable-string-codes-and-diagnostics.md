# 0060. Errors with stable string codes, and diagnostics that stay on the machine

- Status: Accepted
- Date: 2026-12-13

## Context

An error crosses many hands in Pluto: a provider's answer, a CLI's event, the session log, the
protocol, a script or an agent that reads the command line, and an interface that will translate
it ([ADR-0061](0061-the-interfaces-languages.md)). The audit of 2026-11-17 asked for typed errors
with stable codes, in reserved ranges, that the interface translates later, and for bounded, structured diagnostics with
no secret ([audit](../audits/2026-11-17-architecture-and-contribution.md#decisions-to-take-early)).

Read on 2026-12-13:

- **The protocols** (JSON-RPC, MCP, ACP, LSP) carry integer codes in reserved ranges, such as
  -32001 "overloaded" in Codex's app-server and -32800 "cancelled" in ACP and LSP, with a free
  English message.
- **Codex** names its own turn errors with strings, such as `contextWindowExceeded`; none of the
  four projects surveyed translates an error from its code.
- **Diagnostics.** goose's log files have no size cap; Codex prunes its log database on a 30-minute
  timer; Zed rotates at 1 MB and sends telemetry by default. Only Codex masks secrets in logs, by a
  best-effort pattern.
- **Fluent**, the translation system uwui plans to bring
  ([ADR-0061](0061-the-interfaces-languages.md)): its message identifiers allow letters, digits, `-` and `_`; a `.` names an attribute.

## Decision

The owner's decision of 2026-12-13.

**Typed errors per library crate.** Each library crate returns its own error types. A catch-all
error type is allowed only in a binary's `main`.

**Every error a person, a script or another part may meet has a stable code, a string.**
- Written `<part>-<name>` in kebab case, such as `log-torn-entry` or `provider-rate-limited`: a
  reserved prefix per part, and a valid Fluent message id.
- Each code has its typed arguments, its English text (which the command line prints before
  Fluent exists), and its class: try again, needs a person's action, failure outside Pluto, or a
  defect of Pluto's.
- A code is never reused. A retired code stays in the registry.
- The registry of every code is generated from the source and checked in CI, so that it never
  drifts.
- A code and its arguments cross the protocol; the interface builds the text. If the protocol's
  envelope is JSON-RPC (decided at M2.0c), its integer code carries one of a few classes, and
  Pluto's code goes in its `data`.

**Diagnostics stay on the machine, bounded, without secrets.**
- Structured, through `tracing`.
- Written by a small writer of Pluto's own that caps each file's size and rotates by size, never on
  a timer (`tracing-appender` rotates only by time).
- Kept in each session's folder, with a cap; the server's and the client's in their own folders,
  capped too.
- A provider's request or answer body is never logged, at any level: the diagnostic names a
  position in the session log instead.
- A `Secret` type prints `<secret>`.
- The client writes without its interface's thread ever waiting.
- No telemetry; crash reports stay on the machine.

**Time, randomness and fresh ids are inputs**, as [ADR-0058](0058-tokio-at-the-edges-a-pure-core.md)
sets; tests provide fixed ones.

## Alternatives considered

- **Integer codes in reserved ranges per part**, JSON-RPC's way: compact, the protocols' norm.
  But unreadable in a log kept for years, a table needed for each, ranges that run out or overlap.
- **Dotted string codes** (`log.torn_entry`): readable. But not valid as Fluent ids.
- **No codes, an English message**: the least work. But nothing to translate from, and scripts
  that parse sentences.
- **`tracing-appender`'s files**: no writer to write. But rotation only by time, and no size cap.

## Consequences

- `tracing` (MIT) is asked of the owner as a dependency when its first crate comes; an error
  derive such as `thiserror` too, if hand-written impls cost more.
- The Kotlin and TypeScript consumers get a union of codes, with an "unknown" variant for codes
  newer than they are.
- An error shown with a vendor's own free text carries it as a literal with its provenance
  (ADR-0061).

## Validation and reconsideration

Reviewed reasoning. The checks, as the parts come: the registry check in `scripts/check.sh` with the
first code; a test that a newer code reaches an older reader as unknown; a test that no secret and
no provider body reaches a diagnostic file; a test that the writer keeps its cap.

A new decision would be proposed to the owner if Fluent's successor in uwui asks for ids the codes
cannot be, or if a protocol Pluto must speak requires integer codes throughout.
