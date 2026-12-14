# 0075. Pluto's Nix packages and module, and its own pinned copy of each engine's CLI

- Status: Accepted; supersedes in part [0062](0062-engines-plutos-loop-and-their-seams.md) (how the
  agents' CLIs are pinned); superseded in part by [0083](0083-the-order-of-the-stages-from-stage-2.md) (the stage it names for a piece of work)
- Date: 2026-12-14

## Context

Pluto drives vendors' CLIs (Claude Code, Codex, the ACP agents) and reads the owner's rules and
skills ([ADR-0062](0062-engines-plutos-loop-and-their-seams.md),
[ADR-0074](0074-what-pluto-loads-and-the-trust-gate.md)). ADR-0062 said the CLIs are pinned in the
Nix shell and a version no test covered is refused; it did not say how, nor where Pluto finds the
owner's files.

What exists, read on 2026-12-14:
- The development shell `.#measure` holds `claude-code`, `codex` and `opencode` from the pinned
  nixpkgs; no list of tested versions, no contract test, no package or module of Pluto's.
- The owner's NixOS gives one rules file and one skills folder to each agent, through home-manager,
  copied into each agent's own home (`~/.claude/skills`, `~/.agents/skills`, `~/.codex/AGENTS.md`).
  Agents can write there.
- nixpkgs packages `codex`, `opencode`, `goose-cli` and `mistral-vibe` under free licenses, and
  `claude-code` and `github-copilot-cli` as unfree, which nixpkgs' CI neither builds nor caches;
  Kimi Code is absent. `codex` is built from source. Claude Code moved from 2.1.337 to 2.1.346 in
  a week.
- T3 Code keeps a table of each CLI's versions with a status, and replays recorded sessions per
  driver. Codex's app-server generates its JSON schema per version and checks it in its own tests.
  The ACP registry pins exact versions and runs a nightly handshake against each agent.
- Home-manager has modules for Claude Code, Codex, OpenCode and Copilot, with rules, skills, hooks
  and MCP servers as options.

## Decision

The owner's decisions of 2026-12-14.

**Pluto's flake gains, when `pluto-agent` exists (Stage 3), a package and a home-manager
module.** The owner's units are user units, so home-manager, not a NixOS system module, until the
server (Stage 5).
- The module's options: the paths of the owner's rules, skills, hooks, named agents, MCP servers
  and policy; the engines' packages; their homes.
- It writes one configuration file naming store paths. Pluto reads only the paths named there, and
  checks that the file itself is a link into the store.
- Without Nix, the same file is written by hand. Nothing is ever guessed, and nothing is read from
  the agents' own copies.
- The engines stay out of `pluto-agent`'s closure, so that an unfree CLI is never in every build.
- A rebuild that changes the owner's files asks for one review in Pluto, for all of them at once
  ([ADR-0074](0074-what-pluto-loads-and-the-trust-gate.md)).

**Pluto runs its own pinned copy of each engine's CLI**, apart from the owner's own `claude` or
`codex`, so an exact pin holds day to day and moves only when Pluto moves it.
- `engines.toml`, a data file in the repository, lists per engine the exact versions tested, each
  with the sha256 of the vendor's artifact and its status. Any other version is refused, with a
  message naming those that work. Each session's log records the store path of its CLI
  ([ADR-0070](0070-updates-and-migrations.md)).
- The flake takes a version from the pinned nixpkgs where it has it; otherwise it overrides the
  nixpkgs derivation with the vendor's artifact and its sha256. Codex comes from its release
  binaries, never rebuilt from source. No third-party flake input.
- A pin moves when the vendor forces it or the owner asks: the owner records the new version's
  scenarios (`scripts/record-session.sh`), the contract tests pass, the line is added.

**Each engine gets a home Pluto owns**, in Pluto's data root, one per engine. The owner signs in
there once; the CLI keeps its sign-in there, and Pluto never reads it
([ADR-0072](0072-privacy-secrets-and-the-sandbox.md)). The settings Pluto writes there are
read-only inside the engine's sandbox, so no tool can plant a hook or a setting in them.

**Contract tests, for each listed version**, with no account and no model call:
- the recorded sessions replayed against the engine's adapter (no CLI runs);
- where the CLI generates its schema offline (Codex's app-server), the schema generated in a
  throwaway home without network, compared with the committed one;
- for an ACP agent, an `initialize` exchange in a throwaway home without network;
- the fixture repository whose files must never load
  ([ADR-0074](0074-what-pluto-loads-and-the-trust-gate.md)).

## Alternatives considered

- **numtide's llm-agents.nix, pinned by commit**: every agent packaged, updated four times a day;
  one more third party to trust, and every CLI moves together.
- **T3 Code's ranges of versions, on the owner's own CLI**: no second copy; but it runs versions no
  test covered, against ADR-0062, and a table fetched at run time would be an update check without
  consent.
- **Reading the owner's existing copies** (`~/.agents/AGENTS.md`, `~/.agents/skills`): nothing to
  write; but it guesses among copies that agents can change.
- **The CLIs inside `pluto-agent`'s closure**: one package; an unfree binary in every build and
  cache.

## Consequences

- Two copies of each CLI on the machine, the owner's and Pluto's (about 120 MB for Claude Code),
  and Pluto lags a vendor's new features until its pin moves.
- The owner signs in once per engine in Pluto's homes.
- Claude Code's unfree package is fetched from Anthropic's servers by any job that needs it; CI's
  contract tests that run a CLI live in a job of their own, so the main checks do not fetch it.
- `engines.toml` starts at Stage 4 with the vendors' engines, and the recordings Stage 1 left for
  Claude Code and Grok (M2.1) are its first tests.

## Validation and reconsideration

Reviewed reasoning; nothing is built. A challenger attacked the draft on 2026-12-14; its findings
moved the pin from a store hash to the vendor's artifact, kept Codex from being rebuilt on the HP,
kept the engines out of `pluto-agent`'s closure, and brought the engines' homes.

The checks, from Stage 3 and Stage 4: a CLI version not in `engines.toml` is refused with its
message; each listed version passes its contract tests; Pluto starts with only the configuration
file's paths, and refuses one that is not a store link; a tool in an engine's sandbox cannot write
that engine's settings.

A new decision would be proposed to the owner if a vendor forces updates faster than the owner can
record them, or if a vendor's terms forbid running its CLI from another home.
