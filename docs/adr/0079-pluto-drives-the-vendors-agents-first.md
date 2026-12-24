# 0079. Pluto drives the vendors' agents first; its own loop comes second, measured

- Status: Superseded by [0087](0087-pluto-follows-t3-code-with-its-own-client.md); supersedes [0062](0062-engines-plutos-loop-and-their-seams.md); supersedes in
  part [0003](0003-what-pluto-is-to-become.md) (the agents Pluto drives, and its first rank) and
  [0030](0030-pluto-becomes-a-harness.md) (the loop's place in the kernel)
- Date: 2026-12-14

## Context

[ADR-0030](0030-pluto-becomes-a-harness.md) put a loop of Pluto's own at the kernel's core, and
[ADR-0062](0062-engines-plutos-loop-and-their-seams.md) built it first (Stage 3), the vendors'
engines after (Stage 4). In M2.2 the owner found that this order serves little of the owner's work:

- Pluto is built to run on the vendors' subscription plans, not on API keys bought for Claude or
  GPT, and a plan's quota also serves work outside Pluto.
- A Claude plan runs only inside Claude Code: Anthropic permits "an end user signing in to the
  unmodified Claude Code binary with their own Claude subscription", and forbids third parties to
  offer Claude.ai's sign-in or to route requests through plan credentials on their users' behalf.
  So a loop of Pluto's own cannot carry work on a Claude plan, except within the API credits some
  plans include.
- At the top, the harness moves the score little and the cost much. On Vals AI's harness benchmark
  of 2026-12-09 (155 tasks), Opus 5.5 scores 63.6 % in Pi, 60.8 % in OpenCode and 58.6 % in Claude
  Code, with 2.6 times OpenCode's steps in Claude Code; GPT-6.2 Sol and Gemini 4 Neon vary by about
  2 points. On cheap models the spread reaches 9 to 11 points (Artificial Analysis).

The survey of 2026-12-14, from the vendors' own pages ([`vendors.md`](../vendors.md)), found:

- **Claude Code** is driven by `claude -p` with stream-json in and out and a control protocol:
  interrupt with a receipt, steering, permission prompts routed to the driver, plan windows in
  `rate_limit_event`, resume and fork, subagents marked. It has no ACP and no app-server. `--bare`
  ignores the plan sign-in and the plan token and "will become the default for `-p` in a future
  release"; it also stops installed mods. Mods run in `-p`, can answer or refuse tool calls, read
  usage, submit prompts and call the model with tools (`$.model.complete`). A mod hook that throws
  or overruns is skipped, and the built-in tool runs. Anthropic can turn installed mods off
  remotely. 40 releases in 60 days. Anthropic's usage policy of 2026-12-08 forbids services that
  "route requests through consumer subscriptions or misrepresent the product or client being used".
  OpenCode ships a "Claude Agent" provider: "Claude Code calls the model, and OpenCode does
  everything else."
- **Codex**'s app-server gives approvals, interrupt, steering, resume, fork, compaction, plan
  windows and typed items, a schema generated per version; OpenAI calls it "experimental and
  [not] supported for production workloads", and removed several methods in six months.
  `sandboxPolicy: externalSandbox` makes Codex "skip its own sandbox enforcement".
- **Sign in with ChatGPT** now names a coding harness with its own loop on the user's plan: "A
  coding harness still needs a way to pay for inference, so offer a clear choice: enable ChatGPT
  plan usage or configure another supported billing path".
- **Antigravity**'s terms permit driving the unmodified harness through ACP, as a tool or subagent
  of another harness, or headless, and forbid it "to act as a raw model proxy for an external agent
  loop". `agy acp` speaks ACP v1 with permissions, steering, fork and resume; Antigravity runs its
  own tools; its hooks fail open.
- **Kimi**'s and Alibaba's plans are "for interactive use only"; Z.ai's plan works only in listed
  tools (OpenCode and Claude Code among them, not Pluto), and ZCode cannot be driven. Mistral Vibe,
  Grok Build, Kimi Code and Qwen Code speak ACP. DeepSeek Harness has an ACP profile, in developer
  preview. OpenCode is driven over ACP, `run --format json` or its server, and reaches DeepSeek,
  local models, the ChatGPT plan and the GLM plan.
- **ACP** v1 is stable for usage, resume, subagents, plans and permissions; quota, fork, rewind and
  steering are drafts. Claude Code and Codex reach it only through adapters that break often. T3
  Code drives Claude through the Agent SDK and Codex through its app-server, the rest through ACP.

The owner's engines, stated on 2026-12-14: first Claude Code, Codex and Antigravity; then
DeepSeek, Mistral Vibe and Grok; also Kimi Code, Z.ai, Qwen Code and OpenCode; no other.

A challenger attacked the first recommendation. Its findings, kept: the mod must not carry the main
work, since `--bare`, a remote switch or a skipped hook stops it or lets a built-in tool run;
`externalSandbox` would remove Codex's wall around its sign-in; a small loop of Pluto's is the
bench's fixed reference and the chat's and the assistant's base; the conditions for growing the
loop must be measurable.

## Decision

The owner's decisions of 2026-12-14, taken one at a time. The lead's implementation choices, shown
to the owner with this record: Antigravity's own sandbox on; the cost rule's move made on the
owner's go; the gateway's signs to stop.

### Pluto conducts the vendors' agents first

Pluto drives the vendors' own agents, each unmodified and signed in by the owner through the
vendor's own flow, and holds the same bar around them as around a harness of its own: its sandbox,
the trust gate, the permissions and approvals, the session log, the delegation object, and the bench
that tests each vendor's version before it reaches the owner. The owner's main work moves onto
Pluto with the vendors' agents, at Stage 3 ([ADR-0083](0083-the-order-of-the-stages-from-stage-2.md)).

**Pluto's loop comes second**: small, measured, and grown only by the rules below. The kernel of
[ADR-0030](0030-pluto-becomes-a-harness.md) keeps its seven pieces; the loop is one engine among
the others, never their precondition.

### The engines

| Engine | How Pluto drives it | Its form |
|---|---|---|
| Claude Code | `claude -p`, stream-json in and out, its control protocol | as shipped, in Pluto's sandbox ([ADR-0081](0081-the-engines-sandboxes-and-what-leaves-the-machine.md)), exposed from its start; every approval through Pluto (`--permission-prompt-tool`); Pluto's mod added later, each addition kept only while the bench shows its gain |
| Codex | its app-server, the pinned version | its own sandbox nested in Pluto's (`workspaceWrite`), never `externalSandbox`; `codex exec --json` the fallback |
| Antigravity | `agy acp` | for Gemini, in code and in the chat; the whole agent in Pluto's sandbox, its own sandbox on, its hooks off; exposed from its start |
| OpenCode | ACP | DeepSeek, local models, the GLM plan |
| Mistral Vibe, Grok Build, Kimi Code, Qwen Code | ACP | as any ACP agent |
| DeepSeek Harness | ACP | as any ACP agent, its pinned version, though every release is a developer preview |
| Pluto's loop | in-process | below |

- **The first rank** is Claude Code, Codex, Antigravity and Pluto's loop. A first-rank engine has
  steering, interrupt, resume, checkpoints, approvals, the plan and its usage, native or supplied
  by Pluto (checkpoints by its own snapshot, a handoff from the log); what can be neither is marked
  impossible in the grid of recorded sessions and shows as absent. Every other engine shows what it
  lacks as absent.
- **The order**: Claude Code, Codex, Antigravity (Stage 3); then Pluto's loop and the ACP engines
  (Stage 4).
- **Rust without Node, with one exception.** Pluto's own code has no Node. `claude` is a Node
  program and the mod a small TypeScript one; both remain while Claude Code is an engine.
- **Kimi's and Alibaba's plans, for interactive use only, and Z.ai's**, held to the same rule: only
  in threads the owner drives, never in unattended tasks, delegations or the bench.
- **Out**: GitHub Copilot, Cursor, Pi, Muse, goose, Gemini CLI.
- A vendor's engine is driven through its own interface while that gives more than its ACP mode;
  each keeps a written list of what it gives beyond ACP, and one whose list empties moves to ACP.

### Pluto's loop

- **Its roles**: the bench's fixed reference, which does not move with vendors' versions or flags
  ([ADR-0082](0082-what-the-bench-is-for.md)); an engine wherever it measures best; the base of the
  model clients the chat and the assistant need.
- **A crate**, `pluto-loop`, a state machine without I/O
  ([ADR-0057](0057-the-new-foundations-crates-in-five-checked-layers.md)). In: log entries, model
  events with their call's id, tool results, "entry N is durable", the time. Out: requests to send,
  tool calls to run, entries to append, "cancel call X", its next deadline. Its driver,
  `pluto-engine-loop`, does the I/O.
- **Its size is capped by its rules**: nothing the growth rules below have not asked for is built.
- **Its core starts small**: a short system prompt, bash and edit, steering and interrupt, tool
  output truncated, the real context length checked and silent truncation refused. Every other
  component (read, write, grep, a plan tool, context managed in two steps, loop detection, profiles,
  a quirks table) is added only when a measure asks for it, and removed when a model no longer
  needs it.
- **Its wires**, each added when a route needs it: Anthropic's Messages, OpenAI's Responses, Chat
  Completions (DeepSeek, Ollama, plan keys). A provider on a known wire is data: an entry of a
  registry, a snapshot of models.dev in the repository, refreshed only on the owner's go. A client
  turns a request into its wire's form and the stream into events with usage and cost; its errors
  map to codes ([ADR-0060](0060-errors-with-stable-string-codes-and-diagnostics.md)). It sends
  Pluto's own client identifier.

**The switch.** Each thread may move between a vendor's agent and Pluto's loop, by a handoff from
the log ([ADR-0080](0080-a-vendors-session-resumes-from-its-own-file.md)), wherever a route allowed
for the loop exists for that provider. Elsewhere the switch shows as absent.

| Provider | Route for Pluto's loop |
|---|---|
| Anthropic | the API credits a plan includes, with an API key from the linked Console; Claude Code's mod as a gateway, below |
| OpenAI | Sign in with ChatGPT |
| DeepSeek | an API key |
| Kimi, Alibaba (Qwen) | a plan key, in threads the owner drives only |
| Local models | Ollama |
| Google, Z.ai, Mistral, xAI | none on a plan: a paid API key only, or forbidden |

**The loop grows only by these rules**, each figure taken by the bench or from the logs:
- **Cost**: for a kind of work worth at least 20 % of a month's sessions on a route the loop can
  use, if the loop is not worse than the agent beyond the bench's margin and spends at least 25 %
  fewer tokens per solved task, two months running, it takes that work, on the owner's go.
- **A route closed**: within 7 days of a change that removes a driven route used by at least 10 %
  of the last month's sessions (a term, a forced version, `-p` turned bare, mods turned off), that
  work moves to the loop where a route remains for it. CI keeps the loop runnable, so the move is
  configuration.
- **A written yes or no** on its growth at each stage's audit, and at least every six months.

### The Claude gateway, an experiment at the owner's risk

Pluto's loop may run on a Claude plan through Claude Code's mod, which calls the model with Pluto's
tools and prompt (`$.model.complete`), the binary unmodified and signed in by its user through
Anthropic's own flow. Pluto reads this as within the permitted path (the unmodified binary, the
user's own sign-in, a documented API of that binary, no credential touched, no access given to
anyone else); Anthropic has not said so, its mods' documentation calls the call fit "for a small
job", and its usage policy of 2026-12-08 names services that route requests through consumer
subscriptions. Pluto is the owner's own tool, used by no one else; the owner accepts the risk to
the account, which Anthropic may limit "without prior notice".
- Built at Stage 4, after Claude Code as shipped, and measured against it on the same plan and the
  same tasks: score, tokens and the plan's quota spent.
- Used for a kind of work only on the owner's go after those figures. One switch returns every
  thread to Claude Code as shipped. It stops on a written refusal from Anthropic, a change of its
  terms or documentation that names such use, or a warning or limit on the account.
- Never offered to anyone else. Before Pluto goes public (Stage 8) it is removed, unless Anthropic
  approves it in writing.

### If Anthropic closes the route

- The owner may ask Anthropic in writing whether a personal tool may drive the owner's signed-in
  Claude Code through `-p`, and run a loop through a mod's model calls.
- **The fallback**, prototyped at Stage 3: Claude Code started interactive, which keeps the plan
  sign-in, driven through the mod (`$.prompt.submit` and its events).
- **The exit**, if nothing holds: work on Claude runs in Claude Code directly, outside
  Pluto, and every other engine keeps working.
- A replay test fails the day `-p` turns bare by default; the pinned version does not move past it
  until the fallback holds.

### What the terms rule out

Pluto honours each provider's terms, read again at each stage's end in [`vendors.md`](../vendors.md):
- It never reads, copies or refreshes another program's credentials, and never holds anyone's
  Claude tokens.
- It never puts a proxy that decrypts, reads or alters a vendor's traffic on its way; a filter of
  hosts that never decrypts TLS, as the bench's runs use, is not one.
- It never passes `--bare` to a Claude Code signed in with a plan.
- It never presents itself as Claude Code or another vendor's product, and never rotates accounts
  at a limit.
- Antigravity is never a model behind Pluto's loop or the assistant.
- The GLM plan runs only through a tool Z.ai lists.
- Codex never runs with `externalSandbox` while its sign-in sits in its sandbox.

### The engine contract, in two halves

An engine runs inside one `pluto-agent` process, for one session.
- **Commands in, entries out.** It takes a message, a steer, an interrupt, an approval, and a
  resume; it emits log entries. A vendor's unknown event is kept raw.
- **Host services, which the engine calls**: run a tool, through the permissions and the sandbox;
  ask for an approval ([ADR-0043](0043-each-session-in-its-own-unit.md)); read and write files and
  open terminals, for ACP agents that ask; declare a child session; report usage, costs and quotas.
- **It declares its capabilities**: steering, interrupt, resume, checkpoints, approvals, the plan,
  usage, quotas, the switch.
- **Usage and quotas come only through the engine's own supported interface**
  ([ADR-0022](0022-the-triage-row-by-row.md)); where it gives none, they show as absent.
- **Its subagents stop with it**, and its children with their parent
  ([ADR-0059](0059-ownership-cancellation-and-limits.md)).
- Every contract carries the outcomes of the hooks that ran, the capability a part declares, and
  its cost ([ADR-0074](0074-what-pluto-loads-and-the-trust-gate.md)).

Pluto's loop is an engine behind the same contract, never a special path.

### The tool contract

- A tool has a name, a description and an input schema.
- Before it runs, a call becomes a typed action, which the permissions classify
  ([ADR-0073](0073-permissions-approvals-and-provenance.md)).
- It runs in a process per call, in the sandbox; its output is capped and marked as a tool's.
- Pluto's own tools are native. Outside tools come through MCP, with the official Rust SDK, `rmcp`,
  as untrusted tools.
- Extensions are text files (skills, hooks, named agents); no WebAssembly extension until a second
  concrete use exists.

### Tested without a real turn, frugal with the machine

- Every engine is tested on recorded sessions or a fake agent; CI never starts a real provider
  session ([ADR-0025](0025-agents-sessions-recorded-and-replayed.md)).
- Each engine's CLI is Pluto's own pinned copy, and a version no test covered is refused
  ([ADR-0075](0075-plutos-nix-packages-and-the-engines-clis.md)); a version reaches the owner only
  through the bench's gate ([ADR-0082](0082-what-the-bench-is-for.md)).
- `rmcp` and `agent-client-protocol`, like every new dependency, are asked of the owner when their
  milestone comes; once taken, they are pinned, and their upgrades are planned work.
- An idle session's process stops after a few idle minutes, on the one timer
  [ADR-0058](0058-tokio-at-the-edges-a-pure-core.md) allows at rest, and resumes on the next turn,
  once what a resume costs is measured for its engine.
- A new session waits while the machine lacks memory; each agent may have a memory ceiling, set
  with its sandbox.

### Where a newcomer adds each

The recipes are in [`CONTRIBUTING.md`](../../CONTRIBUTING.md#adding-an-agent);
the contracts in [`ARCHITECTURE.md`](../ARCHITECTURE.md#the-seams). An engine: a crate
`pluto-engine-<name>`, one line in `pluto-agent`'s table of engines, its recorded scenarios. A
provider on a known wire: data. A tool: a module of `pluto-tools`, one line in its table, a test.

## Alternatives considered

- **The loop first, as ADR-0062 planned**: full control of prompt, tools, context and tokens where
  it runs. But it cannot run work on a Claude plan, which the plan keeps inside Claude Code,
  and it delays the move of that work onto Pluto by a stage.
- **A conductor with no loop ever**: the least to build. But the bench has no fixed reference, the
  chat and the assistant still need model clients, and no fallback is ready when a vendor closes a
  route.
- **The loop on a Claude plan through the gateway, as the main route at once**: the most control
  and the largest saving of quota if it works. But it rests everything on the most fragile route:
  a mod API Anthropic calls fit for "a small job", `--bare`, a remote switch, and the account.
- **Claude Code under the mod from the start, every built-in tool replaced** (ADR-0062): the
  strongest wall around Claude Code's sign-in. But a hook that throws or overruns lets the built-in
  tool run, about fifteen tools' result shapes follow each of 40 releases in 60 days, server tools
  and background commands stay out of reach, and the work stops if mods are off.
- **Codex with `externalSandbox`**, Pluto's sandbox alone: one sandbox to reason about. But every
  command could read Codex's sign-in.
- **Codex through `codex exec` only**: steadier than an experimental app-server. But no approvals
  routed, no steering, no plan windows read live.
- **Claude Code and Codex through ACP adapters**: one protocol. But the adapters sit on the Agent
  SDK and the app-server, break often, and lose what the native interfaces give.
- **Antigravity before Codex**: the same forms; the owner kept Codex second.
- **Copilot through its SDK, Cursor, Pi, Muse and goose** as engines: the owner wants none of them.
- **Gemini through an API key in Pluto's loop**: paid on top of the plan.

## Consequences

- The owner's main work moves onto Pluto at Stage 3; the loop and the gateway follow at Stage 4
  ([ADR-0083](0083-the-order-of-the-stages-from-stage-2.md)).
- Pluto's control of a vendor's brain shrinks to its supported surfaces: what Pluto loads, the
  permissions, the tools Pluto adds, the engine and model chosen per kind of work. Pluto controls
  neither Claude Code's base prompt nor its compaction. This is stated wherever the bar is.
- Pluto depends on vendors' churn, contained by pinned copies, contract tests and the bench's gate,
  not removed. Claude Code, Codex and Antigravity shipped 93 releases in 60 days.
- Codex needs a converter into the log at Stage 3, which M2.1 does not build.
- `pluto-engine-claude` starts without the mod. The mod's channel, versioned with Claude Code,
  comes with the mod's first measured addition.
- The trust map, the ROADMAP, the PLAN, the architecture, the recipes, the glossary, the
  specification and [`vendors.md`](../vendors.md) follow this ADR.
- The fork's Antigravity probe, which reads that CLI's credentials, stays debt until the fork stops
  at Stage 5, and is never ported.

## Validation and reconsideration

Checked at the time: the vendors' pages of 2026-12-14 and the boards' figures, quoted in
[`vendors.md`](../vendors.md); reviewed reasoning and a challenger's report. Not verified, for want
of a real turn: the gateway's behaviour (`$.model.complete` with tools over a whole loop), the
interactive fallback, the resume cost of each engine, Codex's memory per session.

Scenarios: `-p` turned bare (the fallback, then the exit); mods turned off (Claude Code as shipped
keeps working, the gateway stops); the app-server broken (the pin holds, `codex exec` takes over);
a vendor's regression (the gate holds the pin back); a plan's terms narrowed (the switch moves the
work where a route remains).

A new decision would be proposed to the owner if a provider's terms change, if an engine leaves its
supported interface, if the growth rules give the loop most of a provider's work, if Anthropic
answers the written question, or if a first-rank engine's missing capability cannot be supplied
by Pluto.
