# 0074. What Pluto loads: a trust gate engines included, few sources in a fixed order, hooks that fail closed

- Status: Accepted; supersedes [0046](0046-what-pluto-loads-from-files.md)
- Date: 2026-12-14

## Context

Pluto loads behaviour from files: the owner's rules and method, skills, hooks, named agents, MCP
servers, and the same files inside the repositories it works in
([ADR-0034](0034-the-methods-mechanisms-native.md)). [ADR-0046](0046-what-pluto-loads-from-files.md)
set seven rules for them; M2.0d decided the trust gate, the sources and their order, the hooks'
format and the inventory. This ADR states the whole. Who approves is
[ADR-0073](0073-permissions-approvals-and-provenance.md); the sandbox
[ADR-0072](0072-privacy-secrets-and-the-sandbox.md).

What other harnesses had to fix, read on 2026-11-17 and 2026-12-14:
- **A repository's files acting before trust.** About nine of Claude Code's advisories: a Yarn
  configuration run before the dialog, a repository's settings sending API requests elsewhere or
  skipping the dialog, a forged git `commondir` making a repository look trusted. Under `claude -p`
  a project's hooks and `.mcp.json` servers still run without asking. Codex reads a project's
  `AGENTS.md` unless it is marked untrusted. Zed's Restricted Mode is the strictest gate, and was
  still passed by a `.git/config` and by task files. OpenCode and goose have no gate.
- **Files that changed after review.** Cursor's MCPoison: an approved server swapped without a new
  question. Codex alone pins hooks, by the hash of their declaration, not of the script they run.
  Claude Code reloads hooks mid-session.
- **Layers that could grant.** Gemini CLI forbids an extension's policy to allow anything;
  OpenCode's policies only tighten; Codex's `requirements.toml` cannot be loosened.
- **Hooks that let everything through.** Claude Code, Codex and goose let a tool run when a hook
  fails or times out, unless told otherwise; Claude Code's timeout is 600 s.
- **Skills.** The agentskills.io format (`SKILL.md`, a name and a description, loaded in three
  steps) is read by Claude Code, Codex, Zed, goose and OpenCode; Claude Code reads its
  `allowed-tools` as permission granted.
- **MCP servers fetched at each start** (`npx -y`, `uvx`) can be neither pinned nor started
  offline.

## Decision

The owner's decisions of 2026-11-17 (the seven rules) and 2026-12-14 (the rest).

**1. Pinned by digest.** Everything Pluto loads from a file (a rule, the method, a skill, a hook, a
named agent, an MCP server's configuration, its tools' list and descriptions) is recorded with its
digest. Each file is read once, hashed, and those bytes are used; nothing is reloaded mid-session.
A file that changed is shown to the owner and reviewed again before it is used. A digest is checked
on the file as read, never on a name or a reference.

**2. A repository's files inactive until a person trusts it, in Pluto and in the engines.**
- Before trust, nothing of the repository runs or steers: no `.env`, settings, hooks, MCP
  configuration, skills, named agents or tasks; its `AGENTS.md` is untrusted content. Names and
  descriptions are cleaned of invisible characters and markup before a model or a screen shows
  them.
- The vendors' engines are held to the same gate: each runs with a home Pluto owns and settings
  read-only, started with the options that refuse a project's own sources; their project and
  instruction files (`.claude/`, `.mcp.json`, `.codex/`, `CLAUDE.md`, `AGENTS.md`, `.env`, and the
  like) are masked always, whatever the trust: what a trusted repository brings reaches an engine
  only through Pluto's own loading. The bench alone, which measures vendors' harnesses as they are,
  leaves a task's files unmasked ([ADR-0072](0072-privacy-secrets-and-the-sandbox.md)). An engine
  whose loading Pluto cannot control is refused.
- Trust is a person's action ([ADR-0073](0073-permissions-approvals-and-provenance.md)), recorded in
  the owner's data, outside every sandbox's reach. It is keyed on the canonical path of the
  repository's main checkout, and on the digests of the files it enables. A worktree shares it only
  if the main repository's record of that worktree points back to it.
- Trust enables the repository's `AGENTS.md` as instructions, its skills, named agents and MCP
  servers, each through the inventory (rule 7). It never grants a permission, never loads a hook,
  never widens the sandbox.
- A run with no one to ask treats a repository never trusted as untrusted, and never asks. The
  bench's task definitions carry their trust, reviewed once by the owner.
- A change an agent wrote to `AGENTS.md`, `.agents/` or a tool's configuration is shown to the
  owner with the session that wrote it, and never loaded in that session.

**3. A lower layer restricts, never grants.** The layers, highest first: Pluto's built-in policy
(the person-only actions, what is never bound: nothing loosens it); the owner's files, at the paths
Pluto's configuration names ([ADR-0075](0075-plutos-nix-packages-and-the-engines-clis.md)); the
session's brief, within the owner's policy; the trusted project. A lower layer may forbid a tool,
cut the network or narrow a profile; it never opens what a higher layer closes. A skill's
`allowed-tools` grants nothing; the inventory shows it.

**4. What is read, and in which order.**
- The project's instructions are its `AGENTS.md` files alone, from the repository's root to the
  working folder; no other tool's file names, and no `@` import is followed.
- Skills come from the owner's path and the project's `.agents/skills/`, never from the agents' own
  copies (`~/.claude/skills`, `~/.agents/skills`). On a name shared by both, the owner's wins and
  the project's is shown with its origin.
- A rules file holds at most 32 KiB; one over its cap is refused with a message, never cut
  silently, and an unattended session does not start.
- The prompt's order is fixed, so that the cache holds: Pluto's prompt and the model's profile, the
  owner's rules, the project's from root to working folder, the skills' names and descriptions
  sorted by name. An `AGENTS.md` met later in a sub-folder is appended
  ([ADR-0036](0036-the-inspector-appends-by-default.md)).

**5. Hooks.**
- From the owner's configuration alone, never from a repository.
- Pluto's own versioned schema, strict: an unknown field fails the load. Five events, named after
  Claude Code's where they match: `session-start`, `tool-before`, `tool-after`, `turn-end`,
  `session-end`.
- In: one JSON object on standard input, carrying the typed action, never a raw command string.
  Out: one JSON object: allow, refuse with a reason, change the input, or supply the result; a
  notification hook answers nothing. Exit 0 with valid JSON is the only success.
- Anything else, and the timeout (10 s unless the hook sets its own), is a failure: a policy hook's
  failure refuses the call; a notification hook's does not.
- Order: rules, then hooks, then the rules again on an input a hook changed, then the approval of
  the final action; a hook's allow never beats a deny or an ask.
- A hook runs in a sandbox with the reach it declares, and gets no secret. It is pinned by its
  store path, which covers everything it runs, or without Nix by the digest of its declaration and
  its files.
- Pluto's own enforcement inside Claude Code installs its hooks to block on failure
  (`onFailure: "block"`, Claude Code 2.1.295 and later); an older version is refused. Codex's hooks
  are never relied on.

**6. Skills in the open format.** A skill is a folder with `SKILL.md`, per agentskills.io, read
unchanged: a skill written for Claude Code loads as it is. It loads in three steps: its name and
description at the start, its body when used, its other files on demand. A renamed identifier
keeps a map from the old name.

**7. An inventory before anything is enabled, and the declaration is the sandbox.**
- Each skill, MCP server and hook has a declaration of what it reaches (commands, hosts, paths,
  environment variables), kept in Pluto's configuration beside it, not in `SKILL.md`.
- The declaration is its sandbox profile: a program gets a skill's profile only if it is one of the
  skill's files whose digest was pinned at its review, and a project's skill folders are read-only
  inside every sandbox; an MCP server and a hook run in theirs. What it does not declare, the
  sandbox refuses, and the refusal is logged and flagged.
- An MCP server comes from a store path, or a lockfile with hashes; one fetched at each start is
  refused. Its tools' list and descriptions are pinned; a change is reviewed again. Servers start
  when first used and stop when idle.
- Before enabling, Pluto shows the declaration, what code found (a skill's scripts and the
  commands they name; an MCP server's tools, read by starting it once, after trust, in its sandbox
  without network or secret), and what
  it costs in tokens at every turn and at each use, computed by code without a model.

**8. Pluto's own features use its contracts.** Pluto's built-in tools, engines and provider
clients go through the same contracts as any other (the tool, the engine, the provider client,
[ADR-0062](0062-engines-plutos-loop-and-their-seams.md)), with no shortcut. No plugin system is
built ahead of need.

## Alternatives considered

- **Codex's gate**: project configuration skipped until trust, `AGENTS.md` read at once; less
  friction, but a cloned repository steers the agent, and the engines are not covered.
- **No gate**, as OpenCode and goose: the ROADMAP's scenario "an untrusted repository opened" fails.
- **Every vendor's file names read** (`CLAUDE.md`, `.cursorrules` and others, as Zed) **and imports
  followed**: works on more repositories at once; far more to pin, review and order, and imports
  that leave the repository.
- **Claude Code's hook format as it is**: the owner's Claude hooks unchanged; but it fails open,
  and its hooks see raw strings.
- **An inventory as a report**, from a static scan: simpler; nothing stops a skill from reaching
  beyond what it shows.
- **Declarations in `SKILL.md`'s `metadata`**: one file; but the format allows only strings there,
  and a skill would no longer load unchanged in other agents.
- **Pinning extensions only**, **a plugin interface designed now**, **a skills format of Pluto's
  own** (from ADR-0046): less to check, an interface ready early, a format that fits; but silent
  changes in the owner's and repositories' files, an interface with no user, and skills the other
  agents could no longer read.

## Consequences

- The contracts carry the hooks' outcomes, each part's declared reach and its cost; the session
  log records each loaded file's digest (M2.1).
- Stage 3 builds the loader, the gate, the layers, the review of changed files and the inventory.
  The method's files, given by the owner's NixOS, are pinned like any other: a rebuild that
  changes them asks for one review in Pluto.
- Each engine needs its own home, signed in once by the owner
  ([ADR-0075](0075-plutos-nix-packages-and-the-engines-clis.md)), and a fixture repository whose
  files must never load, replayed in its tests.
- A repository with only a `CLAUDE.md` gives Pluto no instructions until it has an `AGENTS.md`.
- The client's language servers and formatters, which run a project's code, join the gate with the
  uwui client (Stage 5).

## Validation and reconsideration

Reviewed reasoning; nothing is built. A challenger attacked the draft on 2026-12-14; its findings
brought the engines under the gate, the worktree's check, the file read once, the declarations
outside `SKILL.md`, and MCP servers pinned with their tools.

The checks, from Stage 3: a changed file is refused until reviewed; a repository's hook is never
loaded; a project's setting that tries to allow what the owner forbids is refused; a policy hook
that crashes or hangs blocks its call; a skill written for Claude Code loads unchanged; each
engine, started on the fixture repository, loads none of its files; a forged worktree record is
refused; an MCP server whose tools changed is held for review.

A new decision would be proposed to the owner if the skills specification breaks compatibility, if
the review of changed files proves too heavy in daily use, or if an engine can no longer be kept
from a project's files.
