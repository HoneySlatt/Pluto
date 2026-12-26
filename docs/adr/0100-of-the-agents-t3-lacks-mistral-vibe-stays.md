# 0100. Kimi Code and Z Code leave the server; Mistral Vibe stays

- Status: Accepted; superseded in part by [0112](0112-deepseek-mistral-and-local-models-through-opencode.md)
  (Mistral Vibe, DeepSeek Harness and Ollama stay)
- Date: 2026-12-25

## Context

Pluto's server adds a few agents to those T3 Code drives. Every one costs work at each update of the
server: its package, its tests, its entries in T3's lists
([ADR-0087](0087-pluto-follows-t3-code-with-its-own-client.md)). The roadmap left open which of
three the owner uses: Kimi Code, Mistral Vibe and Z Code. The Z Code driver had never run a real
turn.

## Decision

Of the three, the owner keeps Mistral Vibe. Kimi Code and Z Code leave the server with its move to
T3 v0.1.17. DeepSeek Harness and Ollama were not in question and stay.

What the owner already has is not lost:

- The threads of both agents stay in the database and are read as before, under the agent's name.
  They cannot be continued with that agent.
- A saved instance of either shows as unavailable and says that Pluto no longer drives it.
- A Z Code key saved in the settings stays hidden from clients, and goes when the owner deletes the
  instance.

The clients keep both agents' names and marks, for the old threads, and stop offering to set them
up.

## Alternatives considered

- **Keep all three.** Rejected: two drivers nobody uses, about 5,400 lines each, carried and tested
  at every update.
- **Keep them through T3's registry of ACP agents.** Rejected as work to do now: nothing is asked of
  them. T3's registry can still install Kimi's ACP agent, as T3 ships it.

## Consequences

- The usage page no longer counts what Kimi Code and Z Code spent: their readers went with the
  drivers.
- Going back to the server before the move still finds both drivers; the removal is undone with
  that server only.
- The text of the two packages stays in the server's history, before the commit that removes them.

## Validation and reconsideration

The server's tests check that neither driver is built in, that both keep their name, that a saved
instance says why it is unavailable, and that a saved key stays hidden
(`removedDrivers.pluto.test.ts`). Reconsider one of them if the owner takes its plan again.
