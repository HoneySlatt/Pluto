# 0067. Pluto's protocol: typed once, negotiated at connection, JSON-RPC

- Status: Accepted; supersedes [0005](0005-plutos-own-typed-protocol.md); supersedes in part
  [0033](0033-one-pluto-agent-process-per-session.md) (what the protocol's agent part carries)
- Date: 2026-12-13

## Context

[ADR-0005](0005-plutos-own-typed-protocol.md) gave Pluto a protocol of its own, typed in Rust,
versioned from its first message, with its versions and capabilities stated at connection;
[ADR-0033](0033-one-pluto-agent-process-per-session.md) made its agent part carry the session log's
events. This ADR states the whole rule, with what M2.0c decided, so that one ADR is read for the
protocol.

Its peers: `pluto-agent` and its command line from Stage 3
([ADR-0042](0042-a-cli-first-the-tui-with-the-assistant.md)); from Stage 5 the server, the uwui
client, the phone, other machines' servers, through the relay or the other paths of
[ADR-0018](0018-the-markets-features-and-the-triage.md); the mod of Claude Code and scripts reading
the command line's JSON Lines ([ADR-0061](0061-the-interfaces-languages.md)). They do not update
together: an update may leave an older `pluto-agent` running beside a newer server or command line.

The field, read on 2026-12-13:
- **At connection**: Codex's app-server, ACP and goose state the version once, in `initialize`;
  Zed's collaboration compares one integer and answers "upgrade required". Codex gates its
  experimental methods behind `capabilities.experimentalApi`.
- **On each message**: MCP's specification of 2026-07-28 removed its handshake; each request
  carries its version and the client's capabilities, for stateless servers.
- **Unknown input**: ACP v2 ignores unknown fields, keeps unknown variants of open unions, refuses
  a request it cannot serve without the variant, and never lets a malformed known variant fall back
  to unknown. OpenCode's Rust client decodes unknown enum values into an `Unknown` variant.
- **Envelopes**: ACP, MCP and LSP use JSON-RPC 2.0; Codex uses it without its `"jsonrpc"` field.
  Codex and goose generate JSON Schema from their types, keep it in the repository, and fail a
  check when it drifts.
- **Retries**: only OpenCode deduplicates a command sent twice, by an id its client chooses.

## Decision

The owner's decision of 2026-12-13.

**Pluto's own protocol, described once in Rust types**, in `pluto-protocol`
([ADR-0057](0057-the-new-foundations-crates-in-five-checked-layers.md)), shared by every peer. No
third-party type enters it.

**Negotiated at connection.** A client offers the revisions it speaks, its capabilities and its
identity; the other side answers with one revision and its own capabilities; each side then uses
only what both have, and a mismatch says plainly what is missing.
- A revision is an integer, raised only by a breaking change. Additions come as capabilities and as
  fields a reader may ignore.
- Every program that talks to a running `pluto-agent`, the command line as much as the server,
  keeps every revision a running agent may speak. Revision 0 is frozen: it can always identify and
  stop any agent.
- Experiments are served only to a client that asked for them at connection, and refused to others
  with their reason.

**JSON-RPC 2.0 is the envelope.** Requests, responses and notifications, one JSON value per line
on sockets and pipes. Batches and null ids are refused. A frame's size is capped. An error carries
its class in JSON-RPC's integer code and Pluto's string code and arguments in its `data`
([ADR-0060](0060-errors-with-stable-string-codes-and-diagnostics.md)).

**Unknown input.**
- An unknown field is ignored.
- An unknown variant of an open enum decodes to an unknown value that keeps its bytes; a malformed
  value of a known variant is an error.
- An unknown method is refused with `protocol-unknown-method`.
- A message the peer did not negotiate is a defect: the connection closes with its code.
- Log entries travel as their raw bytes, so that their unknown fields survive; their critical class
  is the log's ([ADR-0065](0065-the-session-logs-lasting-rules.md)).

**Commands carry an id their client chose**, a UUID
([ADR-0064](0064-identifiers-uuid-v7.md)); the same id again returns the first result, never a
second effect.

**The agent part** is the protocol between `pluto-agent` and its peers: commands, approvals within
their grant, and notices of the log's head. Following a session reads its log
([ADR-0068](0068-the-command-line-and-pluto-agent.md)). Stage 5 adds the network's transport and
encoding, not another protocol; the server serves remote clients the log's entries it reads.

**Several servers.** A client speaks to each server on its own connection, negotiated apart; every
list, search and count says which servers answered
([ADR-0007](0007-several-servers-and-a-relay.md)).

**Schemas.** JSON Schema is generated from the Rust types, kept in the repository, and a check
fails when it drifts. It serves the mod, scripts, and the corpus of every revision.

**Kotlin** gets the protocol through UniFFI over `pluto-client`, the client's model in Rust: the
phone decodes nothing itself, and the model follows it to uwui.

**The network's encoding and transports** (JSON or a binary encoding; WebSocket, QUIC through
iroh) are decided at Stage 5. Authentication is [ADR-0069](0069-authentication-and-authorization.md)'s.

## Alternatives considered

- **The version on each message**, MCP's way: stateless, good for HTTP. But Pluto's connections
  hold subscriptions, which are state anyway; every message pays for it; a capability could change
  in the middle of a stream.
- **Only the server keeps old revisions**: less code in the command line. But after an update the
  newer peer facing an older agent is the command line, from Stage 3.
- **A critical class on protocol messages**: as in the log. But a JSON-RPC notification gets no
  reply, and a message outside what was negotiated is already a defect.
- **An envelope of Pluto's own**: sequence numbers and classes as first fields. But every client
  writes its own framing, and a notification's parameters carry them as well.
- **Kotlin types generated from the schema** (quicktype): the phone tied to the wire alone. But a
  second decoder to keep at parity, and its open enums' fallback is not known to survive.

## Consequences

- `pluto-protocol` is created at Stage 3, with `schemars` asked of the owner then.
- The command line and the server each carry the decoders of old revisions; the corpus holds a
  conversation of each.
- ADR-0005's statement that results from several servers are partial holds here; ADR-0033's other
  decisions hold.

## Validation and reconsideration

Reviewed reasoning, with the field's sources read on 2026-12-13. The checks, from Stage 3: an older
agent driven by a newer command line; revision 0 stops any agent; an unknown method, field, variant
and an unnegotiated message each meet its rule; a command retried after a dropped connection acts
once; the schema check fails on a changed type.

A new decision would be proposed to the owner if the network's transport at Stage 5 needs a
stateless protocol, or if a peer Pluto must serve cannot speak JSON-RPC.
