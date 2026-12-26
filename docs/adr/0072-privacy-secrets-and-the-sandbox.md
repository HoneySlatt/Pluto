# 0072. Privacy, secrets and the sandbox: an empty root, nothing of the session reachable

- Status: Accepted; supersedes [0009](0009-secrets-privacy-and-the-sandbox.md) and
  [0035](0035-the-sandbox-and-the-vault.md); supersedes in part
  [0016](0016-uwuis-decisions-of-2026-11-07-taken-by-pluto.md) (uwui's applications as a right of
  the sandbox), [0018](0018-the-markets-features-and-the-triage.md) (computer use in an isolated
  session; triggers run locked), [0019](0019-a-code-editor-in-pluto.md) and
  [0040](0040-out-of-the-plan.md) (when the sandbox reaches Windows), and
  [0022](0022-the-triage-row-by-row.md) (the safe images and icons of answers); superseded in part by [0081](0081-the-engines-sandboxes-and-what-leaves-the-machine.md) (the engines' sandboxes; the bench's engines; what leaves the owner's machines), [0077](0077-the-benchs-tasks-runs-models-and-budget.md) (the keys and tokens handed to an engine for the bench) and
  [0121](0121-an-agent-acts-on-the-owners-desktop-under-a-lasting-leave.md) (computer use)
- Date: 2026-12-14

## Context

Pluto runs code it did not write: tools a model calls, scripts a skill brings, MCP servers, hooks,
and the vendors' CLIs. The rules on privacy, secrets and the sandbox were spread over seven ADRs,
[ADR-0009](0009-secrets-privacy-and-the-sandbox.md) and six that amended it. This one states them
whole, with what M2.0d decided on the sandbox's boundary. Who may approve what, and the provenance
of content, are [ADR-0073](0073-permissions-approvals-and-provenance.md); what Pluto loads is
[ADR-0074](0074-what-pluto-loads-and-the-trust-gate.md); the engines' homes and CLIs are
[ADR-0075](0075-plutos-nix-packages-and-the-engines-clis.md).

What the field shows, read on 2026-12-14 (sources in
[the audit of 2026-11-17](../audits/2026-11-17-architecture-and-contribution.md#sources) and the
M2.0d research, summed up here):

- On Linux, `/run/user/<uid>` holds the session bus, through which systemd starts anything outside
  a sandbox; systemd's private socket (`systemd-run --user` is an escape); the keyring, whose
  Secret Service is only on D-Bus; ssh's and gpg's agents; Wayland; podman. Abstract Unix sockets
  (X11's, older buses) ignore the file system and are reachable unless the network namespace is
  separate (`network_namespaces(7)`).
- Codex binds `/` read-only and filters system calls; with the network on, a user reached the
  systemd user manager's socket (Codex issue #51295). Claude Code masks `/run/user` with a tmpfs.
  Zed forbids every new Unix socket. goose and OpenCode have no sandbox, and say so.
- Claude Code's sandbox could create its own settings file and plant hooks that run on the host
  (GHSA-ff64-7w26-62rf). Zed's agent edited its own settings to allow everything.
- M2.0d's first challenger reproduced two escapes on the owner's machine: with `.git/config` and
  `.git/hooks` read-only inside a writable `.git`, a tool renamed `.git` and wrote a new config
  whose `core.fsmonitor` ran a script at the next `git status` outside; and `git init sub` with
  the same setting ran it when git ran in `sub/`.
- A bubblewrap start cost about 4.9 ms, 5.8 ms with its own network namespace
  ([`measurements.md`](../measurements.md#a-sandboxs-start-m20d)).

Sources, read on 2026-12-14: [bubblewrap](https://github.com/containers/bubblewrap#readme);
[`network_namespaces(7)`](https://man7.org/linux/man-pages/man7/network_namespaces.7.html);
[Landlock](https://docs.kernel.org/userspace-api/landlock.html); Codex's
[linux-sandbox](https://github.com/openai/codex/tree/main/codex-rs/linux-sandbox) and
[issue #51295](https://github.com/openai/codex/issues/51295); Claude Code's
[sandboxing](https://code.claude.com/docs/en/sandboxing) and
[advisories](https://github.com/anthropics/claude-code/security/advisories); Zed's
[sandboxing](https://zed.dev/docs/ai/sandboxing). The research's saved pages stay on the owner's
machine.

## Decision

The owner's decisions of 2026-11-06 to 2026-12-14; the sandbox's boundary of 2026-12-14. The rules
the challenges added (credential stores never bound even under a grant, `.env` files hidden, the
bench's exception) are the lead's implementation choices, shown to the owner on 2026-12-14 and kept.

**Nothing leaves the owner's machines but the models' own traffic.** No telemetry. Crash reports
and diagnostics stay on the machine. No update is checked without consent. The relay is the
owner's own, never a third party's, and sees only encrypted bytes. One exception: an answer's
image or link icon loads by itself only when its exact URL appears, byte for byte, in content the
model did not shape (a cited source, a fetched page, an MCP result), without a query string when
it comes from a tool's or an MCP server's result, never from a special-purpose address, and only
from a host the thread's sandbox profile allows; such a URL was chosen by its page's author, not the
model, so it holds even in an exposed session. Any other loads on a click. Nothing goes through a
third party.

**Secrets.**
- They are entered by the owner and live in the system's keyring: Secret Service on Linux, the
  Keystore on Android. How the keyring works without a graphical session is decided at Stage 3.
- A vault outside every sandbox holds the owner's keys and the delegation's hidden checks. A tool
  that needs a secret (a push, an API call) runs in the vault's profile: a sandbox of its own, the
  secret through a pipe read once, only to the targets the owner named. That sandbox runs one
  program Pluto chose (git, for a push), with no hook, no project code and no repository
  configuration; the owner's hooks run in the step before, which holds no secret; its output is
  filtered for the secret and its usual encodings. The model and sandboxed code never see a
  secret.
- A secret is never in an environment variable, a log, an export, a capture, a notification or a
  model's context; it is masked before a log entry is written
  ([ADR-0065](0065-the-session-logs-lasting-rules.md),
  [ADR-0069](0069-authentication-and-authorization.md)).
- Secrets agents meet are masked by their known shapes on screen, in exports and in notifications;
  one action of a person reveals one on screen. The patterns live in one place, with tests; false
  positives are accepted.
- Each paired device has its own key, revoked alone.
- Pluto never looks for, reads or keeps another program's credentials. Each vendor's CLI keeps its
  own sign-in, in a home Pluto gives it
  ([ADR-0075](0075-plutos-nix-packages-and-the-engines-clis.md)).

**Everything Pluto runs that it did not write runs in a sandbox**: a tool's call, a skill's script,
an MCP server, a hook, a vendor's CLI. One process tree per call, in its own PID namespace, killed
whole ([ADR-0059](0059-ownership-cancellation-and-limits.md)).

**On Linux, the sandbox starts from an empty root; only what is bound exists.** It is built with
bubblewrap for files and namespaces, seccomp for system calls, and Landlock where the kernel has
it.
- Bound: the store paths of the profile's closure, read-only (and the parts of `/usr` and `/etc` a
  profile names off NixOS); the project read-write, except its protected paths, read-only as a
  whole: its `.git`, every `.git` file or folder at any depth (a submodule's), the top-level folder
  of the project that holds the folder its `core.hooksPath` names, and every file its git
  configuration includes, the chain followed whole, `includeIf` included. Every path that git's
  configurations name as a program or a file to read (`core.fsmonitor`, a filter's `clean` or
  `process`, a `textconv`, a hooks folder, an include), in every configuration git reads at the
  project's root and in each submodule, nested ones included, is protected too; so is every
  submodule path of every index, its folder read-only while it is not checked out. A protected path
  that does not exist yet is bound as an empty read-only placeholder for the sandbox's life, never
  left writable. Every folder between the project's root and a protected path is bound onto itself,
  still writable, so that no tool can move a protected path away with its parent: a mount point
  cannot be renamed.
- Also bound: a `/tmp` per session (an engine's its own) and a runtime folder of the sandbox's own,
  never the session's control folder; named sub-folders of the home, read-only unless the profile
  says otherwise; the owner's caches, each by its exact sub-folder, read-only under a writable
  overlay of the session's own, where the build outputs the profile names (`target/`) go too, never
  into the owner's checkout. A project's own secrets files are hidden unless the profile names them:
  `.env`, `.envrc`, its `.npmrc`, `.netrc` and `.git-credentials`, and key files (`*.pem`, `*.key`,
  `id_*`). Any other secret a project holds in a file a tool reads is readable, and the trust map
  says so.
- Sockets and FIFOs: where Landlock restricts Unix sockets (ABI 9), a sandbox connects to none but
  its channel and the proxy's; where it cannot, Pluto masks every socket and FIFO it finds in a
  bound folder when the sandbox starts, and one created there later by a program outside stays
  reachable, which the trust map states.
- Never bound: `/run/user/<uid>` (the session bus, systemd's socket, the keyring, ssh's and gpg's
  agents, the display, PipeWire, podman), `/run/dbus`, `/run/systemd`, the Nix daemon's socket, the
  host's `/proc`, Pluto's own control sockets
  ([ADR-0069](0069-authentication-and-authorization.md)); the owner's credential stores (`~/.ssh`,
  `~/.gnupg`, `~/.config/gh`, `~/.netrc`, `~/.git-credentials`, `~/.npmrc`, `~/.docker/config.json`,
  a cache's credentials file, the keyring's files, browsers' profiles, each agent's own home) and
  Pluto's config and data roots, even under a grant, with one exception: an engine's own home, in
  its engine's sandbox. A grant of the whole home, or of a folder that holds other programs'
  configuration or state (`~/.config`, `~/.local`, `~/.cache`), is refused: a grant names an exact
  sub-folder, and never one a program runs from by itself (systemd's units, autostart entries,
  direnv's allow list).
- No descriptor is handed in but pipes and the session's channel: a read passes content; a write is
  done by `pluto-agent` itself, beneath the project, refusing every symbolic link and `/proc`'s
  magic links (`openat2` with `RESOLVE_BENEATH` and `RESOLVE_NO_SYMLINKS`), and never to a protected
  file, compared by its identity (device and inode), not its path. Landlock's file-system rules
  mirror the binds as a second wall where the kernel has them.
- Always a network namespace of its own, even with network granted, so no abstract socket is
  reachable. The network goes only through Pluto's proxy, reached by one socket bound in. The proxy
  checks a name against the profile's hosts before any lookup; it refuses every special-purpose
  address of IANA's registries (loopback, private, link-local, shared, `0.0.0.0`, in any spelling,
  IPv4-mapped forms included) and the machine's own addresses unless the owner names one, and for
  a plain-HTTP local service the
  owner names (a local Ollama) only its inference paths. Package hosts are allowed by role where
  the host separates them (an index, not a publishing endpoint); npm's registry, which serves both,
  only when the profile names it; a vendor's API host is never in a tool's grant. It never
  decrypts TLS, so a host it allows can still receive data in a request: hosts that accept uploads
  are not open to tools by default. Pluto's own connections (its provider clients, a remote MCP
  server, an OAuth discovery) refuse the same addresses.
- The environment is an allowlist: no `DBUS_SESSION_BUS_ADDRESS`, `SSH_AUTH_SOCK`, `DISPLAY`,
  `WAYLAND_DISPLAY` or host `XDG_RUNTIME_DIR`.
- seccomp is an allowlist, so a system call the filter does not know is refused: no `ptrace`,
  `process_vm_*`, `pidfd_getfd`, `io_uring`, `bpf`, `perf_event_open`, `userfaultfd`, the kernel
  keyring's calls, `AF_VSOCK`, or new user namespaces; `clone3` answers "not supported";
  `--new-session` against terminal injection. Landlock adds its scopes on abstract sockets and
  signals (ABI 6) and on Unix sockets by path (ABI 9) where the kernel has them; each run records
  which walls it had.
- A session's unit caps its memory and its tasks; every tmpfs has a size.
- Without unprivileged user namespaces, tools are refused, never run bare, and Pluto says why.

**Git.** A repository is read by a library that runs nothing. The git CLI runs only in a sandbox;
commits, branches and pushes are typed actions Pluto runs in a sandbox of their own, with the
owner's global git configuration and hooks read-only and the owner's hooks folder named explicitly,
never the repository's `core.hooksPath`, so the owner's commit hook runs and the repository's do
not. In a git action's sandbox, where only git runs, `.git` stays read-only but for the refs, the
index, the objects and the logs the action needs; git runs with `core.fsmonitor` off, never entering
a submodule (`--ignore-submodules=all`), and filters only from the owner's global configuration.
After each call, Pluto walks the project itself, submodules included, and flags to the owner a new
`.git` entry or bare repository under the project; every changed file git does not track, outside
the build outputs the profile names; every changed name that starts with a dot, at any depth (other
agents' files: `.claude/`, `.codex/`, `.opencode/`, `.vibe/`, `.cargo/config.toml`, `.envrc`,
`.husky/`, `.lfsconfig`, …); and the files tools run by themselves (`flake.nix`, `flake.lock`,
`rust-toolchain.toml`, `lefthook.yml`, the folder `core.hooksPath` names). A nested repository is
refused when the session's work is merged into the owner's branch. The owner is told that a shell
prompt running git in a flagged folder runs that folder's configuration.

**The engines.** Each vendor's CLI runs in a sandbox of its own, with its home. Each agent, and
later the assistant, has its own connections, never one set shared by all.
- Its project and instruction files (`.claude/`, `.mcp.json`, `.codex/`, `CLAUDE.md`, `AGENTS.md`,
  `.env` and the like) are masked there always, whatever the trust: what a trusted repository
  brings reaches an engine only through Pluto's loading
  ([ADR-0074](0074-what-pluto-loads-and-the-trust-gate.md)).
- What an engine writes in its home, besides its sign-in, lives in an overlay of the session's own.
- Its sandbox connects to no Unix socket but its channel, where Landlock can hold it (ABI 9). A
  call on a channel bound into a sandbox is refused unless it matches a tool call in the engine's
  own stream.
- Claude Code is driven only through the mod, every built-in tool that reads, writes, runs or
  fetches replaced by Pluto's: its tools run in another sandbox, which never sees its home, and its
  own sandbox holds neither the project nor git.
- An ACP agent's tools run through Pluto's terminal where it asks; what it runs alone, and its own
  git, run in its sandbox, beside its sign-in.
- Codex runs its own commands: its sandbox may create Codex's own nested namespace, whose commands
  keep Pluto's walls and the proxy's list but get user namespaces and Codex's whole network grant;
  Codex's profile denies its home to them, and Codex's own git reads what tools wrote.

**The bench** (M2.3, M2.5) measures vendors' harnesses as they are (`claude -p`, `codex exec`,
`opencode run`): they run their own tools in their engine's sandbox and read the task's
instruction files, which are not masked there, the task's repository trusted by its entry. On the
fake model each runs with a throwaway home. On real models, the owner's runs by hand, the task's
code can reach the engine's sign-in: the tasks come from the owner's repositories, and this is the
one place tool code meets a vendor's sign-in by design.

**Profiles, not modes.** ADR-0009's modes, from free to locked, become profiles: what is bound,
which hosts, which rights of their own. The widest never binds what the list above forbids.
Unattended tasks and triggers run in the locked profile. Rights of their own, closed in the locked
profile, opened by the owner per project or per thread:
- an application on uwui's agent endpoint, with uwui's own consent on top; that application runs
  outside the sandbox, so the right opens whatever its declared actions do;
- the project's browser, in a sandbox of its own, driven through CDP over a pipe, never a debugging
  port, its logins encrypted with a key Pluto passes through a pipe read once; an exposed session
  never drives a browser profile that holds logins, and one that becomes exposed stops driving it at
  once;
- computer use, in an isolated session by default (a headless compositor or a virtual machine)
  holding only the applications opened for it, each sandboxed; the owner's own desktop only with
  the owner's leave for one task, never unattended, with an emergency stop on the keyboard.

**Running outside the sandbox** is a typed grant for one call, given by a person shown the exact
action, never in an unattended run ([ADR-0073](0073-permissions-approvals-and-provenance.md)).

**What the sandbox does not guard, stated plainly.** Another agent the owner starts in the project
(OpenCode, goose, a CLI run by hand) runs outside any sandbox and loads its own project files; the
flags above show what changed. Code an agent writes runs when the owner builds or runs it, and so do
the project's files when the owner commits (its hooks), enters the folder (direnv), opens it in an
editor (a language server builds it) or starts a binary built there; the owner's review is that
barrier, helped by the flags above, and the sandbox guards against what runs without the owner
choosing to. The owner's own git, run at the project's root, enters every checked-out submodule and
runs the configuration it finds there; Pluto keeps every `.git` read-only to tools and flags what
changed, but cannot stop git from running a configuration the owner kept. Programs of the same user
outside any sandbox (the owner's other agents, the fork) can do what the owner can; only a separate
system user, as Stage 7 gives the assistant, would keep them out.

**Platforms.** macOS, Windows and Android get their sandbox when Pluto goes public (Stage 8).
Codex's sandbox code is read and copied only into a crate under Apache-2.0 alone, with its notice
in `NOTICE.md`, or the sandbox is written after reading it.

## Alternatives considered

- **ADR-0009's free mode**, an agent unsandboxed by the owner's choice, which ADR-0009 kept against
  "always sandboxed": no friction; but nothing would hold a model misled by what it reads. Running
  outside the sandbox stays possible, per call, given by a person.
- **Claude Code's way, `/` read-only with `/run/user` masked**: simpler, more tools work unchanged;
  but every other socket and secret in the home stays reachable.
- **Codex's way, `/` read-only and `connect` refused without network**: proven; but with the
  network on, systemd's socket was reached.
- **No new Unix socket at all, as Zed**: one rule; but Pluto's own tests, and many builds, open
  Unix sockets inside.
- **`.git/config` and `.git/hooks` read-only inside a writable `.git`**: commits work inside; the
  challenger's rename escape defeats it.
- **Each vendor's own sandbox**: nothing to build; unequal, absent for Pluto's loop and ACP agents,
  and Claude Code has none on Windows.
- **Permission prompts only**, as OpenCode and Pi: a prompt is not a boundary, and an unattended
  task cannot be asked.
- **MicroVMs** (libkrun) or **containers**: stronger or more familiar; heavier on the HP, a daemon
  to run. A microVM tier stays possible later if a need shows.
- **Secrets in an encrypted file opened by a passphrase**, or **in memory only**: a passphrase at
  each start, or no unattended task.
- **Showing what agents saw, unmasked**: faithful, but a key can end in a phone's notification.

## Consequences

- `pluto-sandbox` (M2.3) builds this boundary for the bench first; its dependencies (`seccompiler`,
  `landlock`, a git library) are asked of the owner then. The bench's network per kind of run
  (none, a local Ollama's port, a list of hosts) is M2.3's
  ([audit of 2026-11-17](../audits/2026-11-17-architecture-and-contribution.md#findings),
  finding 10).
- Every profile names what it binds: a tool that needs more fails, visibly, until its profile says
  so. The owner's development shell is built outside the sandbox, for a trusted project, by a step
  the owner approves after seeing the diff, since the last build, of every file its evaluation
  reads; fixed-output fetches can reach any address their Nix code names, which that diff shows.
  Its closure is bound read-only.
- Each call pays a sandbox's start: its budget is set at Stage 3 with `pluto-agent`'s, from the
  HP's figure.
- The trust map, [`trust-map.md`](../trust-map.md), states what each process reaches; each of its
  "cannot" lines becomes a test.

## Validation and reconsideration

Reviewed reasoning, with sixteen escapes reproduced and one cost measured; nothing is built. Five
challenges attacked the draft and the trust map on 2026-12-14, and two more read the final rules on
`.git` and submodules without running anything; they reproduced on the owner's machine, among
others, a renamed `.git`, a nested repository, hooks in the working tree and in a
moved folder, a descriptor reopened through `/proc`, a write through a link, a file git's
configuration includes, a submodule's `.git`, and a secret's pipe read by a neighbour; their
findings shaped every rule above on paths, descriptors, engines, caches, credential stores, the
proxy's addresses and the vault's sandbox.

The checks, from M2.3's sandbox on, each a test on throwaway data: inside, `busctl --user`, a
connect to `systemd/private`, to the Nix daemon and to X11's abstract socket all fail; the
environment holds none of the forbidden variables; renaming `.git` fails; a nested repository is
flagged; a hook written in the repository's `core.hooksPath` never runs in Pluto's git actions; a
read-only descriptor reopened through `/proc/self/fd` cannot write; `0.0.0.0`, `127.9.9.9`,
`2130706433` and `::ffff:127.0.0.1` are refused by the proxy; a write through a symbolic link to
`.git/config` is refused; moving the folder that holds a nested hooks folder, an included file or a
submodule's `.git` fails; a submodule's `.git` file cannot be rewritten, nor one created for a
submodule not checked out; a git action never enters a submodule, runs no `core.fsmonitor` and no
filter from the repository's configuration; Pluto's walk flags a change inside a submodule; another
process in the vault's sandbox cannot read the secret's pipe; a Codex command without network cannot
reach the proxy; `ptrace` and an unknown system call are refused; the memory cap stops a runaway;
without user namespaces the tool is refused; a tool run for an engine cannot read that engine's
home.

A new decision would be proposed to the owner if a common tool cannot work without something this
list forbids, if a kernel or bubblewrap change removes a wall, or when Pluto goes public.
