# 0081. The engines' sandboxes, and what leaves the machine

- Status: Accepted; supersedes in part [0072](0072-privacy-secrets-and-the-sandbox.md) (the
  engines' sandboxes; the bench's engines; what leaves the owner's machines) and
  [0073](0073-permissions-approvals-and-provenance.md) (an engine that runs its own tools; which
  sessions are exposed from their start)
- Date: 2026-12-14

## Context

[ADR-0072](0072-privacy-secrets-and-the-sandbox.md) drove Claude Code only through Pluto's mod, every
built-in tool that reads, writes, runs or fetches replaced by Pluto's, so that tool code never ran
beside Claude Code's sign-in. It promised that nothing leaves the owner's machines but the models'
own traffic, with no telemetry.

[ADR-0079](0079-pluto-drives-the-vendors-agents-first.md) runs Claude Code as shipped first, the mod
added later one measured piece at a time: a mod hook that throws or overruns is skipped and the
built-in tool runs, and `--bare` or Anthropic's remote switch stops installed mods. Claude Code then
runs its own tools.

What the vendors' pages say, read on 2026-12-14 ([`vendors.md`](../vendors.md)):
- Claude Code fetches feature flags from Anthropic. `DISABLE_TELEMETRY`, `DO_NOT_TRACK` and
  `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` also stop that fetch, which removes flag-gated
  features: the advisor, MCP tasks from subagents, skills from MCP servers, the subagent that reads
  web pages. Its OpenTelemetry export is off unless enabled.
- Claude Code has a sandbox of its own for its commands, with filesystem and network rules, and
  permission rules that deny its tools paths.
- Antigravity runs its own tools (`agy acp`: "The agent, its tools, and your settings come from
  Antigravity CLI"); its hooks fail open; its terms let Google's staff review interactions unless
  the user turns that off.
- Codex runs its commands in a sandbox of its own; `externalSandbox` skips it.
- Qwen Code sends usage statistics by default.

## Decision

The owner's decisions of 2026-12-14.

**What leaves the owner's machines: the models' own traffic, and each engine's traffic to its own
vendor, cut to the least that keeps the engine whole.** Pluto itself sends nothing.
- No telemetry of Pluto's. Crash reports and diagnostics stay on the machine. No update is checked
  without consent. The relay is the owner's own, never a third party's, and sees only encrypted
  bytes. Nothing goes through a third party.
- An engine's own traffic goes only to the vendor whose model the thread already uses: no new
  recipient. Each engine's setting that sends data without serving the engine is off: Google's
  review of Antigravity's interactions, Qwen Code's usage statistics, any OpenTelemetry export, and
  every setting of the kind found as engines are added. A setting whose removal costs a feature
  stays as the vendor ships it: today, Claude Code's telemetry, which carries its feature flags.
  Each engine's crate lists its settings, and a contract test checks them per version.
- One exception: an answer's image or link icon loads by itself only when its exact URL appears,
  byte for byte, in content the model did not shape (a cited source, a fetched page, an MCP result),
  without a query string when it comes from a tool's or an MCP server's result, never from a
  special-purpose address, and only from a host the thread's sandbox profile allows; such a URL was
  chosen by its page's author, not the model, so it holds even in an exposed session. Any other
  loads on a click.

**The engines' sandboxes.** Each vendor's CLI runs in a sandbox of its own, with its home that Pluto
owns ([ADR-0075](0075-plutos-nix-packages-and-the-engines-clis.md)). Each agent, and later the
assistant, has its own connections, never one set shared by all.
- Its project and instruction files (`.claude/`, `.mcp.json`, `.codex/`, `CLAUDE.md`, `AGENTS.md`,
  `.env` and the like) are masked there always, whatever the trust: what a trusted repository
  brings reaches an engine only through Pluto's loading
  ([ADR-0074](0074-what-pluto-loads-and-the-trust-gate.md)).
- Every `.git` is read-only in it; commits and pushes are Pluto's typed actions
  ([ADR-0073](0073-permissions-approvals-and-provenance.md)).
- What an engine writes in its home, besides its sign-in, lives in an overlay of the session's own,
  its session files included ([ADR-0080](0080-a-vendors-session-resumes-from-its-own-file.md)). Its
  settings are Pluto's, read-only to it.
- Its sandbox connects to no Unix socket but its channel, where Landlock can hold it (ABI 9). A call
  on a channel bound into a sandbox is refused unless it matches a tool call in the engine's own
  stream.
- **Claude Code**, as shipped: the project bound, its own sandbox on for its commands, nested in
  Pluto's, with its home denied to its commands and its tools by its own rules, which Pluto writes;
  every permission prompt answered through Pluto; its session exposed from its start. Its sign-in
  sits in the same sandbox as its tool code, guarded only by Claude Code's own sandbox and rules
  and by Pluto's refusals. A tool of Pluto's added through the mod runs in a sandbox per call that
  never sees the engine's home.
- **Codex** runs its own commands in its own sandbox (`workspaceWrite`), nested in Pluto's, whose
  commands keep Pluto's walls and the proxy's list but get user namespaces and Codex's network
  grant; Codex's profile denies its home to them. Never `externalSandbox`.
- **Antigravity** runs its own tools, with its own sandbox on and its hooks off; its session is
  exposed from its start ([ADR-0073](0073-permissions-approvals-and-provenance.md)).
- **An ACP agent**'s tools run through Pluto's terminal where it asks; what it runs alone, and its
  own git reads, run in its sandbox, beside its sign-in.
- The nested sandboxes of Claude Code and Codex are the one place an engine's sandbox may create
  user namespaces.

**An engine that runs its own tools.** Its approval requests are mapped to typed actions where they
carry enough, otherwise to an opaque action that only asks; where it asks nothing, the sandbox and
the proxy are the only guard. Pluto routes an engine's tools through itself where the engine allows
it and the bench shows the addition holds: Claude Code's, one tool at a time through the mod
([ADR-0079](0079-pluto-drives-the-vendors-agents-first.md)).

**Sessions exposed from their start**: every session whose engine reads by itself, Claude Code as
shipped, Codex, Antigravity and every ACP agent. The rest of ADR-0073's rule on exposure holds: it
passes to child sessions, to a session that reads an exposed child's result, and to the files an
exposed session wrote, until the owner has reviewed them.

**The bench** (M2.3, M2.5) measures vendors' engines as they are shipped (`claude -p`, `codex exec`,
`agy -p`, `opencode run`): they run their own tools in their engine's sandbox and read the task's
instruction files, which are not masked there, the task's repository trusted by its entry. On the
fake model each runs with a throwaway home. On real models, the owner's runs by hand, the task's
code can reach the engine's sign-in if the engine's own sandbox fails; the tasks come from the
owner's repositories.

The rest of ADR-0072 and ADR-0073 holds.

## Alternatives considered

- **Every telemetry off, as ADR-0072 promised**: the promise intact. But Claude Code then runs
  without features Anthropic turns on remotely, and the bench measures an engine nobody else runs.
- **Each engine as its vendor ships it, telemetry included**: the engines whole. But data leaves
  that serves no feature, Google's review of interactions among it.
- **A choice per engine, put to the owner as each is added**: finer. But the rule above already
  answers each case the same way.
- **Claude Code's tools all replaced by Pluto's from the start** (ADR-0072): its sign-in never
  beside tool code. But fragile, failing open on a skipped hook, and stopped with the mods
  ([ADR-0079](0079-pluto-drives-the-vendors-agents-first.md)).
- **Codex with `externalSandbox`**: one sandbox. But its sign-in readable by every command.

## Consequences

- The trust map's rows for Claude Code, Codex and Antigravity, and its table of where tool code can
  reach an engine's credentials, follow this ADR; their checks are Stage 3's.
- A task's code can reach Claude Code's, Codex's and Antigravity's sign-ins if their own sandboxes
  fail. Stated in the trust map, tested at Stage 3 (a command that reads the home and fails).
- Claude Code's sessions are exposed from their start, the owner's main work included: no MCP app
  loads by itself there, and what Claude Code reads is not delimited. The owner accepted it on
  2026-12-14, as the price of running Claude Code as shipped; it lifts only where Pluto's own tools
  replace Claude Code's reading ones.
- Each engine's crate keeps the list of its vendor's settings, and the contract tests check them.
- The privacy promise in the ROADMAP and the specification is restated.

## Validation and reconsideration

From the vendors' pages of 2026-12-14. Not verified: that Claude Code's sandbox nests in Pluto's and
denies its home; that `agy --sandbox` hides Antigravity's home; Codex's analytics settings. Each is
a test at Stage 3, and a failure is shown to the owner before the engine runs a task.

A new decision would be proposed to the owner if a vendor's telemetry starts carrying the owner's
content beyond its model's traffic, if a vendor lets flags be fetched with telemetry off, or if an
engine's own sandbox cannot keep its sign-in from its tools.
