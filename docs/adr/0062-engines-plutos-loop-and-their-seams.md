# 0062. The engines, Pluto's loop, and the contracts to add an engine, a provider or a tool

- Status: Superseded by [0079](0079-pluto-drives-the-vendors-agents-first.md); supersedes [0006](0006-agents-drivers.md),
  [0031](0031-three-kinds-of-engine.md), [0032](0032-plutos-loop-and-its-provider-clients.md) and
  [0052](0052-gemini-through-the-official-antigravity-cli.md); supersedes in part
  [0003](0003-what-pluto-is-to-become.md) (Pluto's own agent loop, which
  [0011](0011-plutos-own-harness-minimal-and-measured.md) had amended) and
  [0020](0020-the-chat.md) (Gemini's path, which 0052 had superseded); superseded in part by [0075](0075-plutos-nix-packages-and-the-engines-clis.md) (how the agents' CLIs are
  pinned)
- Date: 2026-12-13

## Context

The rule on engines was spread over a chain: [ADR-0006](0006-agents-drivers.md) (the drivers),
amended by [ADR-0011](0011-plutos-own-harness-minimal-and-measured.md) (later superseded by
[ADR-0032](0032-plutos-loop-and-its-provider-clients.md)), by
[ADR-0021](0021-deepseek-harness-in-todays-pluto.md) and by
[ADR-0031](0031-three-kinds-of-engine.md), itself superseded in part by
[ADR-0052](0052-gemini-through-the-official-antigravity-cli.md). This ADR states the whole rule, so
that one record is read, and adds the contracts a newcomer implements. Their evidence stands and
is not repeated here; the main facts:

- **The providers' terms**, read on 2026-11-15 and 2026-12-13 ([`vendors.md`](../vendors.md)):
  a Claude subscription drives only the unmodified `claude` binary, signed in by the user, and
  third parties may not route requests through its credentials; ChatGPT's plan reaches an
  open-source local application through Sign in with ChatGPT and the Responses API, and Codex's
  app-server; Google forbids Gemini CLI's sign-in in third-party software, and allows the
  unmodified Antigravity CLI to be driven through its supported interfaces, never as a raw model
  proxy; Copilot's SDK drives GitHub's runtime with the user's login; Z.ai's plan works only in its
  supported tools; Kimi forbids tampering with the client identifier.
- **Claude Code's mods**, official since 2026-10-01, change its prompt, answer its tool calls with
  the host's result, read its usage and limits, without modifying its binary; they cannot replace
  its loop.
- **The harness matters most for small models** (up to 27 points, against 3 to 8 among frontier
  models); at 30B and 32K of context, context management, a plan tool and file tools pay; failures
  on local models come from fit; the edit format depends on the model; a heavy base prompt costs
  (ADR-0011, ADR-0032).
- **The CLIs change fast**: the fork's Claude driver changed 288 times in six months; ACP's crate
  went from 3.6 to 5.3 in 17 days. No official Rust SDK exists from Anthropic or OpenAI.
- **The field, read on 2026-12-13.** Zed puts its native agent behind the same `AgentConnection`
  trait as external ACP agents, on purpose. OpenCode and goose treat Claude Code and Codex as
  providers whose tool calls they run themselves. None of Codex, goose, Zed and OpenCode writes a
  recipe for adding a provider or a tool.

## Decision

The owner's decision of 2026-12-13, restating what ADR-0006, ADR-0031, ADR-0032 and ADR-0052
decided, with the contracts added.

### One thread model, three kinds of engine

An *engine* runs a thread's turns. Every engine writes the same session log
([ADR-0033](0033-one-pluto-agent-process-per-session.md)), so threads look and behave alike.

1. **Pluto's loop**, for everything the terms allow it: local models, DeepSeek's models, API keys
   and credits, ChatGPT's plan through Sign in with ChatGPT.
2. **Vendors' engines**, each unmodified, signed in by the owner through the vendor's own flow:
   - Claude Code, through a mod of Pluto's own;
   - Codex, through its app-server;
   - Copilot, through its SDK, once its SDK is known to be drivable from Rust (Stage 4);
   - Antigravity, for Gemini, through its ACP server (`agy acp`), in code and in the chat; it lives
     in `pluto-engine-acp`, with recorded scenarios and a place on the bench of its own.
3. **ACP** for the other agents.

A vendor's engine or a native driver is kept only where it brings what ACP lacks; each keeps a
written list of what it gives beyond the agent's ACP mode, and one whose list empties moves to ACP.
Cursor is dropped. **The main work stays on Claude Code with the mod**; Pluto's loop takes over a
kind of work only where the bench shows it matches or beats it
([ADR-0037](0037-how-the-harness-is-judged.md)).

### What the terms rule out

Pluto honours each provider's terms, read again at each stage's end in
[`vendors.md`](../vendors.md). Among them:
- Pluto never reads, copies or refreshes another program's credentials.
- Pluto never puts a proxy that decrypts, reads or alters a vendor's traffic on its way; a filter of
  hosts that never decrypts TLS, as the bench's runs use, is not one.
- Antigravity is never a model behind Pluto's own loop or the assistant; its usage is shown only
  from what `agy` reports through its supported interfaces. Gemini through an API key stays open
  to Pluto's loop.
- Pluto's loop sends its own client identifier.
- Kimi's plan is for personal interactive use: it runs only in threads the owner drives, never in
  unattended tasks, delegations or the bench.

### The engine contract, in two halves

An engine runs inside one `pluto-agent` process, for one session.
- **Commands in, entries out.** It takes a message, a steer, an interrupt, an approval, and a
  resume from the log; it emits log entries. A vendor's unknown event is kept raw.
- **Host services, which the engine calls**: run a tool, through the permissions and the sandbox;
  ask for an approval ([ADR-0043](0043-each-session-in-its-own-unit.md)); read and write files and
  open terminals, for ACP agents; declare a child session; report usage, costs and quotas.
- **It declares its capabilities**: steering, interrupt, resume, checkpoints, approvals, the plan,
  usage, quotas.
- **The first rank** is every agent [ADR-0003](0003-what-pluto-is-to-become.md) names (Claude Code,
  Codex, OpenCode, Kimi Code, Mistral Vibe, Z Code, Grok, Antigravity, Pi, Muse, DeepSeek Harness,
  local models through Ollama), and Pluto's loop. A first-rank engine has steering, interrupt,
  resume, checkpoints, approvals, the plan and its usage, native or supplied by Pluto (checkpoints
  by its own snapshot, resume from the log); what can be neither is marked impossible in the grid
  of recorded sessions, as the [specification](../specification.md#1-what-holds-everywhere) says,
  and shows as absent. An engine outside the first rank shows what it lacks as absent.
- **Usage and quotas come only through the engine's own supported interface**
  ([ADR-0022](0022-the-triage-row-by-row.md)), never another way; where it gives none, they show
  as absent.
- **Its subagents stop with it**, and its children with their parent
  ([ADR-0059](0059-ownership-cancellation-and-limits.md)).
- Every contract here carries the outcomes of the hooks that ran, the capability a part declares,
  and its cost ([ADR-0046](0046-what-pluto-loads-from-files.md)).

**Pluto's loop is an engine behind the same contract**, `pluto-engine-loop`, never a special path.

### Claude Code under the mod

- Pluto appends to Claude's system prompt by default; it replaces it only per thread, on the
  owner's choice, both ways measured.
- Pluto serves its tools to Claude over MCP, from its own process, and uses Claude Code's hooks. The
  mod's channel belongs to `pluto-engine-claude`, versioned with Claude Code. The mods' features
  date from Claude Code 2.1.289 to 2.1.323.
- A replay test fails the day `claude -p` turns bare by default.
- Pluto's own code has no Node. `claude` is a Node program and the mod a small TypeScript one; both
  remain while Claude Code is an engine.

### Pluto's loop

- **A crate**, `pluto-loop`, used by `pluto-agent`, later the TUI and the phone; a state machine
  without I/O
  ([ADR-0057](0057-the-new-foundations-crates-in-five-checked-layers.md)). In: log entries, model
  events with their call's id, tool results, "entry N is durable", the time. Out: requests to send,
  tool calls to run, entries to append, "cancel call X", and its next deadline.
- **Its core is small**: a short system prompt; read, write, edit and bash, with grep, glob and ls
  for small models; steering and interrupt; context managed in two steps (old tool outputs replaced
  by a stub, then a summary under fixed headings near the limit), the real context length checked,
  silent truncation refused; tool output truncated; a plan tool; loop detection; tolerant edits
  checked for syntax.
- **Each model has a profile**: the edit format, tool names' aliases, a parser for tool calls
  written as text, the native message format where one exists, the effort, and which components
  are on. A component whose effect changes sign between models is switched per profile.
- **Every component earns its place on the bench** and is removed when a model no longer needs it.
- The OpenCode companion stays until the loop beats it on the bench, on the owner's local models.

### The provider contract

- **Four provider clients of Pluto's own**, one per wire API: Anthropic's Messages, OpenAI's
  Responses, Chat Completions, Ollama's native API.
- **A provider on an existing wire API is data**: an entry of the registry, a row of the quirks
  table (cache breakpoints, reasoning blocks, `store`, roles, limits), a profile.
- **The registry** is a snapshot of models.dev, a versioned data file in the repository, refreshed
  only on the owner's go.
- A client turns a request into its wire's form, and the wire's stream into events with usage and
  cost; its errors map to codes
  ([ADR-0060](0060-errors-with-stable-string-codes-and-diagnostics.md)). It is tested against the
  fake model, and on a real provider's exchanges only as the owner records them, masked
  ([ADR-0025](0025-agents-sessions-recorded-and-replayed.md)).

### The tool contract

- A tool has a name, a description and an input schema.
- Before it runs, a call becomes a typed action, which the permissions classify (M2.0d).
- It runs in a process per call, in the sandbox; its output is capped and marked as a tool's.
- Pluto's own tools are native. Outside tools come through MCP, with the official Rust SDK, `rmcp`,
  as untrusted tools.
- Extensions are text files (skills, hooks, named agents); no WebAssembly extension until a second
  concrete use exists.

### Tested without a real turn, frugal with the machine

- Every engine is tested on recorded sessions or a fake agent; CI never starts a real provider
  session ([ADR-0025](0025-agents-sessions-recorded-and-replayed.md)).
- The agents' CLIs are pinned in the Nix shell; a CLI version no test has covered is refused.
- `rmcp` and `agent-client-protocol`, like every new dependency, are asked of the owner when their
  milestone comes; once taken, they are pinned, and their upgrades are planned work.
- An idle session's process stops after a few idle minutes, on the one timer
  [ADR-0058](0058-tokio-at-the-edges-a-pure-core.md) allows at rest, and resumes from its log on
  the next turn, once what a resume costs is measured for its engine.
- A new session waits while the machine lacks memory; each agent may have a memory ceiling, set
  with its sandbox.

### Where a newcomer adds each

The recipes are in [`CONTRIBUTING.md`](../../CONTRIBUTING.md#adding-an-engine-a-provider-or-a-tool);
the contracts in [`ARCHITECTURE.md`](../ARCHITECTURE.md#the-seams). An engine: a crate
`pluto-engine-<name>`, one line in `pluto-agent`'s table of engines, its recorded scenarios. A
provider on a known wire: data. A tool: a module of `pluto-tools`, one line in its table, a test.

### Still open

- DeepSeek's models run in Pluto's loop from Stage 3; until then, through the fork's drivers and
  the OpenCode companion. DeepSeek Harness as an engine of the new
  foundation is open until Stage 4 ([ROADMAP](../ROADMAP.md#open)); the fork's driver stays
  (ADR-0021).
- Whether Sign in with ChatGPT covers a general application with its own loop is settled by a
  first test on the owner's account, or by OpenAI's interest form.

## Alternatives considered

- **Two contracts, one for Pluto's loop and one for vendors' engines**: each simpler. But two paths
  for the thread, the log and the interface, and a bench that no longer compares like with like;
  Zed removed that gap.
- **A one-way engine contract** (commands in, entries out): simpler. But Claude Code's mod asks
  Pluto for its tools' results, and ACP agents ask for files and terminals.
- **Capabilities shown as absent for every engine**: less to build. But it breaks the ROADMAP's
  guarantee that every first-rank engine has them.
- **Native everywhere, or ACP wherever it exists** (from ADR-0006): the first the heaviest to
  maintain; the second loses steering, plan review, rollback and usage where natives give them.
- **Pluto's loop only, Claude through an API key** (from ADR-0031): full control, but Claude Code's
  lead lost, at 10 to 40 times a subscription's price by users' reports.
- **A proxy on the vendors' addresses**, to feed the inspector: forbidden by Anthropic's terms and
  by Pluto's rule on credentials.
- **genai or rig-core under the loop; embedding codex-rs or goose; driving Pi over RPC** (from
  ADR-0011 and ADR-0032): too shallow for the depth the harness lives in, a framework that breaks
  at each release, cores that change weekly, or Node back.
- **Gemini by an API key only, or through Gemini CLI** (from ADR-0052): paid on top of the plan, or
  not allowed by its terms. **Google's pilot of the Ultra plan in third-party apps**: a closed list
  without Pluto. **Antigravity behind ACP like any other agent**: the same protocol, but without the
  recorded scenarios and the bench's place the owner wants for it.
- **Claude Code relayed bare, with no mod; two kinds of engine without ACP; Codex only where the
  loop falls short** (from ADR-0031): no control of Claude's prompt or tools and a subscription
  that stops the day `-p` turns bare; the plans that work only in official tools lost; OpenAI's own
  engine on ChatGPT's plan given up.
- **async-openai and ollama-rs; WebAssembly extensions now** (from ADR-0032): typed wires for two
  providers and nothing for Anthropic's; no second use yet, and wasmtime's monthly majors.

## Consequences

- One ADR to read for engines; the superseded ones stay for their history.
- Four provider clients and a quirks table to maintain; their churn is the providers' APIs.
- The contracts are written before the crates that implement them: Stage 3 builds the loop's and
  the tools', Stage 4 the vendors'.
- The fork's Antigravity probe, which reads that CLI's credentials, stays debt until the fork stops
  at Stage 5, and is never ported.

## Validation and reconsideration

Reviewed reasoning; the facts behind each superseded decision are in those ADRs and in
[`vendors.md`](../vendors.md), checked again at each stage's end. A challenger attacked the
contracts on 2026-12-13; its findings added the host services, the capabilities supplied by Pluto,
and the hooks, capabilities and costs carried by each contract.

The checks, as the parts come: each engine's grid of recorded sessions (Stage 4); the bare-mode
replay test (Stage 4); the loop against the OpenCode companion on the bench (Stage 3); the
newcomer test of M2.0b, which finds where each is added.

A new decision would be proposed to the owner if a provider's terms change, if an engine leaves
its supported interface, if the bench shows a vendor's engine beaten everywhere by Pluto's loop,
or if a first-rank engine's missing capability cannot be supplied by Pluto.
