# 0112. DeepSeek, Mistral and local models go through OpenCode; T3's releases are taken monthly

- Status: Accepted; supersedes [0021](0021-deepseek-harness-in-todays-pluto.md) and
  [0086](0086-probe-deepseek-harness-compatibility.md); supersedes in part
  [0100](0100-of-the-agents-t3-lacks-mistral-vibe-stays.md) (Mistral Vibe, DeepSeek Harness and
  Ollama stay); superseded in part by
  [0115](0115-one-memory-its-traces-and-who-receives-it.md) (the chats' memory and Python leave T3's
  files for an outside program)
- Date: 2026-12-26

## Context

Pluto's server is T3 Code's, with a layer of additions
([ADR-0087](0087-pluto-follows-t3-code-with-its-own-client.md)). Three drivers of agents make most of
that layer: DeepSeek Harness, Mistral Vibe and Ollama hold about 14,000 of its 19,000 added lines.

T3 moves fast. From v0.1.17 to v0.1.18, one week, it made 2,398 commits. Of the 56 files of T3's that
the layer touches, 53 changed, and replaying the layer meets 17 files in conflict. The drivers suffer
twice: 23 of the 26 internal files of T3's that they import changed in that week. T3's server accepts
only its exact protocol version, so each update is also a check of both clients.

OpenCode, which T3 drives itself, reaches the same models: DeepSeek and Mistral with an API key,
Ollama's local models by finding them on the machine, DeepSeek also through the OpenCode Go plan.

The other bases were compared again: a harness of Pluto's own, OpenCode or Pi as the foundation, and
Paseo.

## Decision

**The three drivers leave the server.** DeepSeek's and Mistral's models and the local ones are used
through OpenCode, by T3's own driver. Each driver leaves once its replacement is shown to work in a
throwaway data folder, against a fake or a local model:

- a turn in a code project, with a tool, an approval and a stop;
- for local models, a chat too: the chat's instructions and memory reach the model, web search
  works or its absence is said, and the context is not cut at Ollama's default length. That length
  becomes a setting of the Ollama service, in place of the models the driver derived.

The threads already there are kept as Kimi Code's and Z Code's were
([ADR-0100](0100-of-the-agents-t3-lacks-mistral-vibe-stays.md)): they are read as before, a saved
instance says that Pluto no longer drives it, and a saved key stays hidden.

**The rest of the layer shrinks where T3 has a door for it.** What an outside program can give
through MCP (the chats' memory, Python) or a setting can hold leaves T3's files, when it is next
touched. The delegated task's limits and cost, the client's file operations and the browser's path
stay.

**T3's stable releases are taken about once a month**, not each as it comes. A release that repairs a
security fault, or an agent that the owner uses, is taken at once.

**No other base for now.** T3 Code stays the server.

## Alternatives considered

- **The three as ACP agents outside the server.** Rejected: programs of Pluto's to write or follow,
  and ACP has no standard way to steer a turn or to report quotas, for models that OpenCode already
  reaches.
- **Paseo as the server.** Its additions are plugins, its protocol keeps old and new versions
  compatible, and it sends no telemetry. Rejected for now: a conversation that changes agent keeps
  only its last 80 items, the agents' browser needs its desktop application, its protocol has no
  pull-request reviews and no issues, it wakes the processor about 100 times a second at rest against about 18, and it
  warns that a client outside its own packages uses the protocol at its own risk.
- **OpenCode or Pi as the foundation.** Rejected: through OpenCode, Claude Code serves only as the model's
  caller, without its hooks, its memory and its agent teams.
- **A harness of Pluto's own.** Rejected as in ADR-0087.

## Consequences

- An update meets fewer conflicts: 6 files instead of 17 in a trial merge onto v0.1.18 with the
  layer reduced to what stays. That reduced layer was neither built nor tested.
- DeepSeek Harness and Mistral Vibe themselves are no longer used in Pluto: their models run with
  OpenCode's tools and instructions.
- These models depend on one program, OpenCode, beside T3.
- Mistral's use through its API is billed by its API's rules, not by Vibe's.
- The usage page keeps counting DeepSeek Harness and Mistral Vibe only while their readers stay; they
  leave with the drivers.
- Tools that name the DeepSeek Harness instance, such as a delegation table, name OpenCode's before
  the switch.

## Validation and reconsideration

Each replacement's check is recorded with the commit that removes the driver. The next update's time
and conflicts are measured, as milestone A4 asks.

Look at the base again on ADR-0087's conditions, or when Paseo documents its protocol as stable for
clients outside its own packages.
