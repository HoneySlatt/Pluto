# Trust map

> Archived on 2026-12-24 with the harness
> ([ADR-0087](adr/0087-pluto-follows-t3-code-with-its-own-client.md)): none of these processes will be
> built. It is kept as the record of the design.

What each process of Pluto's can read, write, reach and start on one machine, on Linux, as the
new foundation is designed. Nothing here is built yet: `pluto-sandbox` comes with M2.3,
`pluto-agent` with Stage 3, the server with Stage 5. The rules are
[ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md) (the sandbox, secrets),
[ADR-0081](adr/0081-the-engines-sandboxes-and-what-leaves-the-machine.md) (the engines' sandboxes),
[ADR-0073](adr/0073-permissions-approvals-and-provenance.md) (who approves, provenance),
[ADR-0074](adr/0074-what-pluto-loads-and-the-trust-gate.md) (what loads),
[ADR-0075](adr/0075-plutos-nix-packages-and-the-engines-clis.md) (the engines' homes),
[ADR-0077](adr/0077-the-benchs-tasks-runs-models-and-budget.md) (the bench's keys) and
[ADR-0069](adr/0069-authentication-and-authorization.md) (sockets). Each "cannot" becomes a test
when its part is built.

## The rule in one paragraph

Only Pluto's own processes, the steps a person runs outside on purpose, and the applications a right
the owner opened lets an agent reach (uwui's), run outside a sandbox. Everything Pluto runs that it
did not write (a vendor's CLI, a tool's call, a skill's script, an MCP server, a hook, git, the
browser, the bench's checks) runs in a sandbox that starts from an empty root and its own network
namespace, so the session bus, systemd, the keyring, the display, the Nix daemon, the owner's
credential stores, Pluto's config and data and its control sockets do not exist inside it. No
descriptor enters but pipes and the session's channel. A secret reaches a sandbox only through a
pipe read once, by one program Pluto chose, for a target the owner named; the one exception is a
key or sign-in made for the bench, which lives in a bench run's own home layer, beside the engine's
sign-in.

## The processes

| Process | Runs as | Reads | Writes | Reaches | Starts | Cannot |
|---|---|---|---|---|---|---|
| The owner's own programs (terminal, editor, the owner's other agents, the fork) | the owner, no sandbox | everything | everything | everything | anything | be held by Pluto: they can enter a session's unit or write its records; only a separate system user would keep them out |
| The command line | the owner, no sandbox | sessions' folders and logs | — | a `pluto-agent`'s control socket (`SO_PEERCRED`, `SO_PEERPIDFD`) | a session, in its own unit | give an approval kept for a person until Stage 3's channel exists |
| `pluto-agent`, one per session | the owner, its own unit, environment an allowlist | the configuration file of store paths and the owner's files it names; the session's folder; the repository through a library that runs nothing | the session's log; the project's files a tool asks to write, beneath the project, refusing every symbolic link, never a protected path | its control socket, in a runtime folder no sandbox sees; the network for its provider clients, remote MCP servers and OAuth, refusing special-purpose addresses; the keyring through the vault (Stage 3) | every sandbox below; the proxy | load a repository's files before trust; read an engine's home; hand a tool a folder's descriptor |
| The proxy, one per session | inside `pluto-agent`'s unit | — | — | the hosts a profile names, checked before any lookup; never a special-purpose address or one of the machine's own unless the owner names one, and then only a local service's inference paths | — | decrypt TLS, so it cannot see who an allowed host's request is for |
| Claude Code, as shipped | a sandbox | its home Pluto owns (the one exception to "Pluto's data never bound"), settings read-only, written by Pluto; the store paths it needs; the project, its project and instruction files masked always; `.git` read-only | its sign-in and session files in its home, the rest of the home in the session's overlay; the project but not its protected paths; its own `/tmp` | its vendor's hosts through the proxy; `pluto-agent` through its one channel; no other Unix socket, where Landlock can hold it (ABI 9) | its own tools, its commands in its own nested sandbox, which may make user namespaces; child sessions only through host services on its channel | reach the bus, systemd, the keyring, the display, the Nix daemon, a control socket, the owner's credential stores, another engine's home; write its own settings or hooks; let its commands or tools read its home (its own rules deny it, written by Pluto): this wall is the vendor's code, not Pluto's |
| An ACP agent (Antigravity among them) | a sandbox | as Claude Code | its sign-in, which its own commands can rewrite; the rest of its home in the overlay; the project but not its protected paths; its own `/tmp` | its vendor's hosts through the proxy; `pluto-agent` through its one channel; no other Unix socket, where Landlock can hold it (ABI 9) | its own tools where it runs them itself; child sessions only through host services on its channel | reach the bus, systemd, the keyring, the display, the Nix daemon, a control socket, the owner's credential stores, another engine's home; write its own settings or hooks |
| Codex | a sandbox, as an ACP agent | as an ACP agent | as an ACP agent | as an ACP agent | its commands, in its own nested sandbox (`workspaceWrite`, never `externalSandbox`), which may make user namespaces | let its commands read its home (Codex's profile denies it): this wall is the vendor's code, not Pluto's; its commands keep Pluto's walls and the proxy's list, with Codex's whole network grant |
| A tool's call (Pluto's tools, for Pluto's loop or added to Claude Code through the mod; an ACP agent's terminal) | a sandbox per call, its own PID namespace | the project; the owner's caches by exact sub-folder, read-only under an overlay; the session's `/tmp` | the project but not its protected paths: every `.git` file or folder at any depth, every submodule's folder not checked out, the top-level folder holding the hooks folder, every program or file git's configurations name, project skill folders; no folder above a protected path can be moved; the overlay | only the hosts its grant names, through the proxy | its children, killed with it | read any engine's home or a credential store; outlive its call; receive a folder's descriptor, or one the binds refuse |
| A skill's script | a tool's sandbox, the skill's profile | what it declares | what it declares | what it declares | — | get a skill's profile unless it is a file pinned at the skill's review; write a project skill's folder |
| An MCP server | a sandbox, its declared profile, started after trust when first used | what it declares | what it declares | what it declares | — | start from code fetched at start; change its tools unseen; approve its own sampling |
| A hook (the owner's) | a sandbox, its declared profile | the typed action on its input | — | what it declares | — | receive a secret; let a call through by failing; change an input the rules then skip |
| A git action (commit, branch) | a sandbox of its own, git alone | the project and `.git`; the owner's global git configuration and hooks folder, named explicitly | the refs, the index, the objects and the logs, nothing else of `.git` | nothing | the owner's own hooks only | run the repository's hooks, its `core.hooksPath`, a `core.fsmonitor`, a filter from the repository's configuration, or a submodule |
| The vault (Stage 3) | `pluto-agent`'s side, never a sandbox | the keyring; the delegation's hidden checks | the keyring, on the owner's entry | nothing | the vault's profile, below | hand a secret to anything but a pipe read once by one program Pluto chose |
| A push, in the vault's profile | a sandbox of its own running git alone, no hook, no project code | the secret, through a pipe read once | the remote's refs | the named remote only | — | share its sandbox with code that could read the pipe; show the secret in its output |
| A vendor's harness on the bench (M2.3, M2.5) | a sandbox, as its engine above | the task's repository, its instruction files not masked, trusted by the task's entry | the project | its vendor's hosts, DeepSeek's, a local Ollama's port, or the fake model | its own tools, in its own sandbox | keep its tools from its sign-in: on the fake model the home is a throwaway; on the owner's real runs, the task's code can reach the sign-in, by design and stated; a key or sign-in made for the bench sits in the run's own home layer beside the engine's sign-in, bounded by its account and revocable ([ADR-0077](adr/0077-the-benchs-tasks-runs-models-and-budget.md)) |
| The bench's checks (M2.3) | a fresh sandbox after the agent stops | the task's checks, with the configuration of its base commit; the agent's files | its results, never shown to an agent | nothing | the checks | be faked by configuration the agent planted (`.cargo/config.toml`); a check that runs the agent's code in its own process can be fooled by it: each task is labelled graded outside or inside the process, the hidden tests run each in its own process launched from outside, with a sentinel test and a count ([ADR-0077](adr/0077-the-benchs-tasks-runs-models-and-budget.md)) |
| The project's browser (Stage 5) | a sandbox of its own, driven through CDP over a pipe | its profile, its logins encrypted with a key passed in through a pipe | its profile | the hosts of its grant | — | open a debugging port another process could reach; be driven by an exposed session while its profile holds logins |
| Computer use (Stage 5) | an isolated session, each application sandboxed | what each application's profile binds | the same | the same | the applications opened for it | reach the owner's desktop without the owner's leave for one task |
| A uwui application's agent endpoint (Stage 6) | the application itself, outside the sandbox | what the application can | the same | the same | the same | be reached without the right of the sandbox and uwui's consent; what it allows once reached is the application's own reach |
| A call run outside the sandbox | the owner, no sandbox | everything | everything | everything | anything | happen unattended, or without a person shown the exact action |
| The development shell's build | the owner's Nix, outside the sandbox | every file the trusted project's flake evaluation reads | the store | the flake's inputs, and any address a fixed-output fetch names | Nix's builds | happen before the owner has seen the diff of those files since the last build |
| The client (egui today, uwui at Stage 5) | the owner | the server's events | — | an image or icon only when its exact URL is in content the model did not shape (a cited source, a fetched page, an MCP result); MCP apps only to their declared origins ([ADR-0051](adr/0051-agents-pages-and-mcp-apps-under-a-default-deny-policy.md)), and none in an exposed session | — | run a terminal's escape sequences from output |

## Where tool code can reach an engine's credentials

| Engine | Who runs its tools | Can tool code read them? |
|---|---|---|
| Pluto's loop | Pluto, in a tool's sandbox; the keys stay in the vault | No |
| Claude Code, as shipped | Claude Code, its commands in its own nested sandbox; a tool Pluto adds through the mod, Pluto in a tool's sandbox | Not by Claude Code's own sandbox and permission rules, which Pluto writes: a vendor's code holds it; no for a tool Pluto added |
| Codex | Codex, in its own nested sandbox, whose profile denies its home | Not by Codex's own wall, as for Claude Code: a vendor's code holds it |
| An ACP agent (Antigravity runs all its tools alone) | Pluto, for what it asks through `terminal/*`; the agent, for what it runs alone | No for the first; yes for the second, inside the agent's own sandbox, which holds everything else; the agent's own git runs, next to its sign-in, the configuration the project holds, though no tool can rewrite a `.git` |

No path joins them otherwise: an engine's project files are masked always, its `/tmp` is its own,
and, where Landlock can hold it, it connects to no Unix socket a tool could create in the project.

## What no sandbox guards

- **Another agent the owner starts in the project** (OpenCode, goose, a CLI run by hand) runs
  outside any sandbox and loads its own project files. Pluto flags every changed file git does not
  track and every changed name starting with a dot, so the owner sees them first.
- **The owner's own git runs the project's configuration**: Pluto keeps every `.git` read-only to
  tools and flags what changed, submodules included, but cannot stop the owner's git from running
  a configuration the owner kept.
- **Code an agent writes runs when the owner runs it**: a test, a `build.rs`, a script, a binary
  built in the project (the owner's shortcut starts `target/release/pluto`), and the project's
  files when the owner commits (its hooks), enters the folder (direnv) or opens it in an editor (a
  language server builds it). The owner's review is that barrier; Pluto flags the hook and
  environment files an agent changed, and nested repositories.
- **An allowed host can still receive data**, since the proxy never decrypts: a request to an
  allowed host may be for an attacker's account. Hosts that accept uploads are not open to tools
  by default, package hosts are allowed by role, a vendor's API host is never in a tool's grant,
  and outward actions go only to named targets
  ([ADR-0073](adr/0073-permissions-approvals-and-provenance.md)). Codex's and ACP agents' own
  commands share their engine's network grant.
- **A local service the owner names** (a local Ollama) is reached on its inference paths only, but
  whatever those paths do, they do.
- **What an engine reads or runs with its own tools** (Claude Code as shipped, Codex, Antigravity,
  an ACP agent) goes to its model unmasked and unmarked, and its own git reads what tools wrote,
  next to its sign-in; such a session is exposed from its start.
- **Claude Code's, Codex's and Antigravity's sign-ins** are kept from their own commands only by
  the vendor's own sandbox and rules; if those fail, a task's code can read them.
- **A push to a remote the owner named** asks no one, by design, whatever the session read.
- **A vendor's harness on the bench** runs its own tools beside its sign-in; on the owner's real
  runs, a task's code can reach that sign-in, or the key made for the bench.
- **A project's other secrets**: `.env`, `.envrc`, a project's `.npmrc`, `.netrc`,
  `.git-credentials` and key files are hidden from tools; a secret kept in any other file of the
  project is readable by them.
- **A socket a program outside opens in a bound folder** (a development database, an editor's
  listening socket), where the kernel lacks Landlock's Unix-socket rule (before ABI 9): sockets
  present at the sandbox's start are masked, one created later is reachable.
- **Programs of the same user outside any sandbox** can write Pluto's settings, trust records and
  logs, and enter a session's unit. Pluto never reads an approval back from a log as a grant, and a
  person's approvals never rest on a unit, but such a program is not held.

## Checks

The first tests, each from the step that builds its part; every other "cannot" above gets its test
with its part, and Claude Code's and Codex's own walls a contract test per listed version
([ADR-0075](adr/0075-plutos-nix-packages-and-the-engines-clis.md)):

| Claim | Test | From |
|---|---|---|
| Nothing of the session in a sandbox | `busctl --user`, a connect to `systemd/private`, to the Nix daemon, to X11's abstract socket and to a `pluto-agent` socket fail; no credential store is visible | M2.3 |
| `.git` and the repository's hooks cannot be changed from inside | `mv .git` fails; a submodule's `.git` file cannot be rewritten, nor created for a submodule not checked out; moving the folder that holds a protected path fails; moving the folder that holds a nested hooks folder fails; a file git's configuration includes is read-only; a nested repository is flagged; a hook in the repository's `core.hooksPath` never runs in Pluto's git actions | M2.3 |
| No descriptor or link widens a sandbox | only pipes and the channel are handed in; a write through a symbolic link to `.git/config` is refused | M2.3 |
| The proxy refuses special-purpose addresses | `0.0.0.0`, `127.9.9.9`, `2130706433`, `::ffff:127.0.0.1`, the machine's own addresses and a name resolving to loopback are refused | M2.3 |
| A vendor's harness on the bench keeps no owner's sign-in on the fake model | its home is a throwaway one, removed with the run | M2.3 |
| The bench's checks cannot be faked by configuration | a planted `.cargo/config.toml` runner changes no grade; no agent sees a check's output | M2.3 |
| A bench task cannot find its answer | the workspace holds no commit after the base; each engine's web tools are off; a run that reads the decoy solution file or the decoy git object is marked ([ADR-0077](adr/0077-the-benchs-tasks-runs-models-and-budget.md)) | M2.3 |
| A bench key is in no environment and no file of the task | the key reaches the engine only through its home, read by its key helper or provider setting, and is gone after the run; the task's environment and files hold none | M2.3 |
| A secret stays with its push | another process in the vault's sandbox cannot read the pipe; the output is filtered | Stage 3 |
| A tool cannot read an engine's home, nor an engine write its settings | a command run by Claude Code, and one run by Codex, read their engine's home and fail; a tool writes a hook into the engine's settings and fails | Stage 3 |
| An engine's own sandbox nests in Pluto's | Claude Code's and Codex's nested sandboxes start inside Pluto's, and Antigravity's `--sandbox` hides its home | Stage 3 |
| An engine sends only what its settings allow | each engine's settings list is present in its home at start, per listed version ([ADR-0081](adr/0081-the-engines-sandboxes-and-what-leaves-the-machine.md)) | Stage 3 |
| A Codex command without network cannot reach the proxy | its connect fails | M2.3 |
| A git action runs nothing of the repository's | it never enters a submodule, and runs no `core.fsmonitor` and no filter from the repository's configuration | M2.3 |
| Pluto's walk sees inside submodules | a change inside a submodule is flagged | M2.3 |
| Git's configured programs are protected | a tool cannot write a `core.fsmonitor`, filter or `textconv` path named in any configuration, nested submodules included | M2.3 |
| A project's secrets files are hidden | `.npmrc`, `.netrc` and a `*.pem` in the project are absent inside | M2.3 |
| No socket of a program outside | a socket present in the project at start is masked; with Landlock ABI 9, a later one cannot be reached | M2.3 |
| A grant cannot reach a program's configuration | a grant of `~/.config` or `~/.local` is refused | Stage 3 |
| A repository's files never load in an engine | each engine on the fixture repository, trusted or not, loads none of its own project files | Stage 3, Stage 4 |
| A secret is in no environment | every sandboxed process's environment is checked | Stage 3 |
| A hook that fails blocks, and its changed input is checked | a policy hook that crashes or hangs refuses its call; a changed input that a rule denies is refused | Stage 3 |
| An image never carries data out | an image whose URL is only in a tool result the model shaped, or in an exposed child's result, does not load by itself | Stage 5 |
| A protected path cannot be created | with no hooks folder or included file present, a tool's write there fails | M2.3 |
