# 0052. Gemini through the official Antigravity CLI, an engine like Claude Code and Codex

- Status: Superseded by [0062](0062-engines-plutos-loop-and-their-seams.md); supersedes in part [0020](0020-the-chat.md) (Gemini's path) and
  [0031](0031-three-kinds-of-engine.md) (the vendors' engines)
- Date: 2026-12-13

## Context

[ADR-0020](0020-the-chat.md) gave Gemini an API key "until Google says plainly that driving its
CLI is allowed": Google called the use of Gemini CLI's sign-in from third-party software a
violation, and said nothing of driving its CLI. [ADR-0031](0031-three-kinds-of-engine.md) named
three vendors' engines, Claude Code, Codex and Copilot, and put the other agents, Antigravity among
them, behind ACP.

The vendors' table read on 2026-12-13 ([`vendors.md`](../vendors.md#google)) found Google's answer
for Antigravity, the CLI that replaced Gemini CLI for unpaid and Google One users on 2026-06-18:

- Its terms: "running the unmodified Antigravity harness through its supported interfaces—such as
  wrapping it with a third-party user interface (e.g., via agent client protocol), calling it as a
  tool or subagent from another harness, using the Antigravity CLI in headless mode […]—is
  permitted" ([terms](https://antigravity.google/terms)); its FAQ says the same of `agy -p`
  ([FAQ](https://antigravity.google/docs/faq/)).
- `agy acp` starts its ACP server, which "reuses the cached credentials" of a sign-in made once in
  an interactive `agy` session ([ACP](https://antigravity.google/docs/cli/acp/)).
- The same terms forbid "using entitlements or credentials (such as OAuth tokens) provided by the
  Antigravity service directly within third-party software", and "repurposing the Antigravity
  harness to act as a raw model proxy for an external agent loop or inference backend"; a
  violation may suspend the owner's Antigravity access.

Gemini CLI's own page still says nothing of being driven, and Google's pilot that opens a Google
AI Ultra plan to third-party apps lists seven apps, not Pluto.

## Decision

The owner's decision of 2026-12-13.

**Gemini runs through the unmodified Antigravity CLI, signed in by the owner**, in code and in the
chat, as Claude Code runs Claude. The owner signs in once in an interactive `agy` session, through
Google's own flow.

**Antigravity is a vendors' engine, driven through its ACP server (`agy acp`).** The vendors'
engines are now:

- Claude Code, driven through a mod of Pluto's own, the binary unmodified, signed in by the owner;
- Codex, through its app-server;
- Copilot, through its SDK;
- Antigravity, through its ACP server.

The other agents stay behind ACP. As a vendors' engine, Antigravity gets what the others get: its
own recorded scenarios, its threads in the same session log, and its place on the bench
([ADR-0037](0037-how-the-harness-is-judged.md)).

**What the terms rule out stays out.** Pluto never reads, copies or refreshes Antigravity's
credentials, and never uses Antigravity as a model behind Pluto's own loop or the assistant: it
runs Antigravity's harness, never its plan as a raw model. Its usage is shown only from what `agy`
reports through its supported interfaces. An API key for Gemini stays open to Pluto's own loop.

## Alternatives considered

- **An API key only, as ADR-0020 said**: no question of terms, but paid per token on top of the
  owner's plan, and Antigravity's harness unused.
- **Gemini CLI**: its terms do not say it may be driven, and it no longer serves unpaid and Google
  One accounts.
- **Google's pilot of the Ultra plan in third-party apps**: a closed list without Pluto, a plan the
  owner may not hold, and requests that may be logged to train Google's models.
- **Antigravity behind ACP like the other agents**: the same protocol, but without the recorded
  scenarios and bench place the owner wants for it.

## Consequences

- The Rust server's engines (Stage 4) include Antigravity beside Claude Code, Codex and Copilot;
  its recordings join theirs ([ADR-0025](0025-agents-sessions-recorded-and-replayed.md)).
- The fork's Antigravity probe, which reads that CLI's credentials and calls Google's internal
  API, breaks this decision as it broke ADR-0031's rule; it stays debt until the fork leaves at
  Stage 5, and the Rust server never ports it ([ADR-0022](0022-the-triage-row-by-row.md)).
- Pluto's interface says plainly what Antigravity's engine cannot give, as for every engine.
- ADR-0020's other rules stand: Claude through Claude Code, ChatGPT through Sign in with ChatGPT
  or Codex, the others through their official program or a key.

## Validation and reconsideration

Google's terms and FAQ, read on 2026-12-13, are the evidence; `vendors.md` is checked again at
each stage's end. A change in those terms, `agy acp` going away, or an engine on the bench that
falls short of Antigravity's own results would justify proposing a new decision to the owner.
