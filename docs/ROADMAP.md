# Roadmap

Pluto's direction: what it is for, its quality bar, the decisions still open, and its stages in
order. The current work is in [`PLAN.md`](PLAN.md), the decisions in [`adr/`](adr/README.md), the
stages done in [`history.md`](history.md). A change here comes with its ADR.

## 1. Vision

Pluto is a harness of its own: one place to work with every model and every coding agent, for code,
chat, design and orchestration, and later a personal assistant
([ADR-0030](adr/0030-pluto-becomes-a-harness.md)). It drives the vendors' own agents first, as the
vendors' plans allow, and holds them to its bar: sandbox, trust gate, permissions, log, and a bench
that gates each vendor's version. Its own small loop comes second, and grows only where it measures
better ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)).

It aims to be the best of its market, criterion by criterion, measured (the quality bar below). It
is native and frugal, smooth on a modest laptop, and private: nothing leaves the owner's machines
but what the promises name.

It is made for its owner first, who runs 5 to 15 threads on a busy day, and designed so it can go
public later. Its surfaces are a desktop client on uwui, the owner's UI framework, a phone that
does everything, a command line, and later a light TUI for machines without a screen ([ADR-0042](adr/0042-a-cli-first-the-tui-with-the-assistant.md)). It is one of uwui's programs of reference.
It targets Linux, Windows, macOS, Android and iOS: Linux and Android first, the three others at
going public ([ADR-0044](adr/0044-five-platforms-at-going-public.md)).

## 2. Principles

- Fewer features, each done well. A feature earns its place in the triage
  ([ADR-0010](adr/0010-todays-features-triaged.md)).
- Nothing runs, polls or draws while there is nothing to do: in a client, in the server, in an idle
  agent. The assistant runs only between its triggers' firing and its answer.
- The owner's data is never lost: versioned formats, atomic writes, backups before migrations.
- No real provider turn in automated checks.
- Every step in daily use: the owner works with Pluto at the end of each milestone. From Stage 3,
  each milestone names the slice of the owner's work it moves onto the new foundation
  ([ADR-0038](adr/0038-a-new-foundation-beside-the-fork.md)).

How the harness stays able to change: twelve rules from a survey of 2026-11-15 of how the best
harnesses evolved, held as principles by the owner's choice:

1. **Each component is an assumption about what the model cannot do**, tested again at each model's
   release and deleted when it no longer pays.
2. **What depends on a model lives in its profile** (prompt, tools, effort, edit format), with a
   switch to restore anything removed.
3. **A session is an append-only, versioned log**; the loop's context and a handoff are views of it
   ([ADR-0080](adr/0080-a-vendors-session-resumes-from-its-own-file.md)).
4. **Every protocol is versioned**, its capabilities negotiated, its schemas generated from one
   source, its unstable parts behind an opt-in ([ADR-0067](adr/0067-plutos-protocol.md)).
5. **A small kernel**; everything else in pieces that can be turned off or replaced.
6. **Capabilities are plain files**, loaded in layers, each pinned, owned and checked for staleness
   ([ADR-0074](adr/0074-what-pluto-loads-and-the-trust-gate.md)).
7. **A change to a session's context appends a small delta by default**, so the prompt cache holds
   ([ADR-0036](adr/0036-the-inspector-appends-by-default.md)).
8. **The bench gates every change**, each vendor's new version first
   ([ADR-0082](adr/0082-what-the-bench-is-for.md)).
9. **Verification is a role that can be switched**, its cost measured.
10. **Providers sit behind a thin layer driven by data**: a model registry and a table of quirks
    ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)).
11. **The brain is kept apart from the hands and from credentials**, as far as an engine allows:
    tools in a sandbox, secrets in a vault
    ([ADR-0081](adr/0081-the-engines-sandboxes-and-what-leaves-the-machine.md)).
12. **Agents write skills only as files the owner reviews**, reversible and measured, never through
    a learning loop.

## Quality bar

Pluto is judged against the market criterion by criterion
([ADR-0017](adr/0017-pluto-measured-against-the-market.md)): the best rival measured sets the bar,
beaten by its family's margin, and the bar is the stricter of that figure and the budget below; a
rival never loosens a budget. Two comparisons: Pluto's own share, client and server, against the
rival's, agents excluded; and the whole system over a day of 15 threads. Every rival runs one
workload from a scripted fake model service, in a disposable profile; an account of the owner's
only with the owner's go ([ADR-0026](adr/0026-the-rivals-measured-how.md)). The campaigns resume
at Stage 5 ([ADR-0039](adr/0039-the-order-of-the-stages.md)), then at each stage's end, each
figure with its rival's version and date in [`measurements.md`](measurements.md).

The harness's own rule ([ADR-0082](adr/0082-what-the-bench-is-for.md)): the rows on tokens and on
the harness's score below, and no vendor's version reaching the owner before the bench's gate; each
figure with its confidence interval, within a monthly budget the owner sets.

The margins, by family:

| Family | Margin over the best rival |
|---|---|
| Resources: memory and processor at rest, wake-ups, start, binary size, disk, energy | twice better: at most half the best rival's |
| Smoothness: input to photon | twice better, timed from outside by a light sensor |
| The chat's own delay, the phone's budgets | the same families and margins as the desktop's |

The rivals, named only to be measured:

| Where | Rivals |
|---|---|
| The harness | Claude Code, Codex, Antigravity, OpenCode, Mistral Vibe, Grok Build, Kimi Code, Qwen Code, DeepSeek Harness, each as shipped; the public boards: Vals AI, Terminal-Bench, Artificial Analysis's coding agents ([ADR-0082](adr/0082-what-the-bench-is-for.md)) |
| Agents' applications | Claude Code's and Codex's desktop applications; Zed, Warp; T3 Code and the fork, OpenCode Desktop, Emdash, Nimbalyst. On features only: Cursor, Copilot, Antigravity ([ADR-0022](adr/0022-the-triage-row-by-row.md)) |
| The chat | ChatGPT's and Claude's desktop applications; T3 Chat, Open WebUI, LibreChat, Msty, TypingMind; LM Studio, Jan; Gemini and Le Chat on their features and voice ([ADR-0020](adr/0020-the-chat.md)) |
| The phone | Claude's and ChatGPT's remote control, T3 Code's mobile application, Happy, Paseo; Conductor and Nimbalyst on paper ([ADR-0018](adr/0018-the-markets-features-and-the-triage.md)) |
| The assistant | OpenClaw, Hermes, Claude Duet, ChatGPT's Dot, Grok Bot; ZeroClaw and IronClaw, in Rust ([ADR-0030](adr/0030-pluto-becomes-a-harness.md)) |

Only provisional figures exist, from a loaded machine
([measurements](measurements.md#the-rivals-bench-m16b1-provisional)). A survey of 2026-11-08 found
every agents' application but Zed and Warp built on Electron, and no vendor publishing budgets.

Hardware:

- **High tier**: the owner's desktop since 2026-12-18, a Ryzen 7 7800X3D (8 cores), an RX 9070 XT
  (16 GB), 32 GB, 3840 × 2160 at 240 Hz, so 4.17 ms a frame. Figures taken before that date were
  on a Ryzen 7 5800X and an RX 6900 XT: they do not compare with later ones.
- **Lowest tier**: the owner's HP Laptop 17-ca2xxx, an Athlon Silver 3050U with 2 cores and 4 GB of
  RAM, 3.25 GiB of it left to programs, which uwui measures first too. It runs the client and a
  server with two or three agents. Its display and storage are not yet measured.
- **Phone**: the owner's Pixel, under GrapheneOS.

Budgets, validated by the owner from 2026-11-06 to 2026-11-08
([ADR-0015](adr/0015-the-budgets-set-from-todays-figures.md) to [ADR-0020](adr/0020-the-chat.md));
each may be tightened by the rivals' figures. Most are not met yet, and each gap is known debt.
`pluto-agent`'s and the command line's are set at Stage 3, the TUI's at Stage 7.

| Budget | Target | Today | Measured by | Checked in |
|---|---|---|---|---|
| Client at rest | 0 frames, 0 wake-ups of its own a second; at most 100 MB with 15 threads open, counted as private, swap and GPU memory ([ADR-0026](adr/0026-the-rivals-measured-how.md)) | 0.05 frames and 3.2 wake-ups a second, 143 MB resident ([measured](measurements.md#the-client-at-rest)); about 405 MiB as ADR-0026 counts, 340 of it GPU memory ([provisional](measurements.md#the-rivals-bench-m16b1-provisional)) | `scripts/measure.sh` | Stage 5, by hand per milestone, then CI; the TUI's at Stage 7 |
| Server at rest | at most 80 MB, counted as for the client, agents' processes and Chromium excluded; 0 wake-ups of its own | the fork: 394 to 892 MB, 4 to 30 wake-ups a second ([measured](measurements.md#the-fork)) | `scripts/measure.sh` | CI, from Stage 5 |
| Start | first useful frame warm in 100 ms, cold in 500 ms, high tier | 125 ms warm, 195 ms cold, to its painting ([measured](measurements.md#the-start)) | `frozen/examples/live.rs`, `hyperfine` | Stage 5, by hand per milestone; the TUI's at Stage 7 |
| Frames | 99.9 % of frames on time at the display's rate, none over 1.5 times the frame, in every scenario: a long thread of 5,000 messages, 15 threads streaming, scrolling, opening a thread; the HP at 60 Hz | long thread p99 8.5 ms (UI pass, 1440 × 900); 15 replayed streams p99 3.6 ms ([measured](measurements.md#a-long-thread-and-streams)) | `frozen/examples/bench.rs` | Stage 5, by hand per milestone; the TUI's at Stage 7 |
| Input to photon | at most one frame at p99 | not measured: needs the light sensor | the light sensor; the compositor's presentation times | from Stage 5, on uwui |
| Long sessions | after 24 hours and after 7 days with 15 threads open, memory and wake-ups, client and server, within 10 % of a fresh start | not measured | a long session on the fake model, accelerated | at each stage's end |
| Energy | at rest and over an hour of 15 threads streaming, at most half the best rival's | not measured | the HP's battery; the desktop's processor counters | at each stage's end |
| Tokens | a vendor's engine under Pluto: at most 5 % more than alone, aiming fewer; Pluto's loop: 25 % fewer per solved task to take a kind of work ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)); the bench resolves about ±7.5 % ([ADR-0077](adr/0077-the-benchs-tasks-runs-models-and-budget.md)) | not measured | the bench; the logs; the fake model | from Stage 2 |
| The harness's score | under Pluto, an engine no worse than alone, beyond the bench's margin; the loop no worse than the agent it replaces | not measured | Pluto's bench | from Stage 3 |
| The chat's own delay | at most 10 ms added by Pluto from sending to the first word shown, same machine | not measured | the fake model | from Stage 6 |
| The HP | the client, a server and three agents without swap | not measured ([its commands](measurements.md#the-hp)) | `/proc/meminfo`, `vmstat` | by hand at each stage |
| The binary's size | each binary, client and server, at most 30 MB stripped | the client, 59.0 MB stripped ([measured](measurements.md#the-cuts-of-m14)) | the stripped binary's size | by hand at each stage |
| An event's latency | server to client, p99 within 5 ms on loopback, 16 ms on the local network | not measured | the protocol's tests | from Stage 5 |
| A thread opened | a thread visited before shows whole in the next frame; one never opened, within 50 ms from a server on the same machine, to confirm by measure | not measured | the frame bench | from Stage 5 |
| The history's import | at most 60 s on the high tier, 5 min on the HP, resumable | not measured; 2.79 GiB to import ([measured](measurements.md#the-forks-database)) | timed on a copy of the owner's history | Stage 5 |
| An idle agent's resume | its first event within 2 s of the message sent, high tier | not measured | by the owner, by hand | from Stage 3 |
| The storage's growth | sessions' logs, the vendors' session files and the server's database together, at most 25 MiB a day of heavy use | the fork: about 240 MiB a day ([measured](measurements.md#the-forks-database)) | their size, day by day | from Stage 3 |
| Worktrees | a new worktree costs only the files git tracks; inactive worktrees never grow unseen | not measured | the worktrees' size | from Stage 3 |
| Hours without a crash | at least 99.9 % of hours of use without a crash; no work lost after one, a draft in the composer included | not measured | hours and crashes, counted on the machine | Stage 3 for `pluto-agent`, Stage 5 for the rest |
| The phone | cold start, frames, the battery over an hour of a thread streaming, data per hour, memory: the desktop's families and margins | not measured | Macrobenchmark and Perfetto on the Pixel | from Stage 5 |

Guarantees and scenarios, each with its check and from when
([audit of 2026-11-17](audits/2026-11-17-architecture-and-contribution.md#change-and-failure-scenarios)):
- **The server updated or restarted during a turn**: the agent never stops; its session runs in
  its own unit ([ADR-0043](adr/0043-each-session-in-its-own-unit.md)). A test restarts the server
  under a fake turn: Stage 3 for `pluto-agent`, Stage 5 for the server.
- **The connection dropped**, even after an accepted action: recovered within one second on the
  local network, nothing lost or done twice (each command's id). From Stage 3 for the command
  line, Stage 5 for the network.
- **Pluto updated, or a migration interrupted**: no thread or draft lost; logs never migrated in
  place, older ones read forever, a newer one refused by an older Pluto. A test per format
  version, from M2.1.
- **Power lost, or the disk full, during a write**: what was written stays; a log's last entry is
  whole or absent; a draft survives. A test that cuts the write, from M2.1.
- **A session killed between an intent and its outcome**: the log shows the intent alone, nothing
  is done twice. From Stage 3.
- **A delegation cancelled with children**: every child stops. From Stage 3, an engine's own
  subagents included.
- **A tool that needs approval**: the session waits, survives a restart, the approval counts once;
  only a person gives a person's approvals
  ([ADR-0073](adr/0073-permissions-approvals-and-provenance.md)). From Stage 3.
- **A worktree with uncommitted work** is never deleted. From Stage 3.
- **A new model or vendor's version**: the bench's gate runs it before the owner does; a component
  is kept only while it shows a gain ([ADR-0082](adr/0082-what-the-bench-is-for.md)). From Stage 3.
- **A vendor's CLI changes**: Pluto runs its own pinned copy, a version no test covered is refused,
  unknown events are kept raw, the other engines keep working
  ([ADR-0075](adr/0075-plutos-nix-packages-and-the-engines-clis.md)); every first-rank engine has
  steering, interrupt, resume, checkpoints, approvals, the plan and its usage, native or supplied
  by Pluto; from Stage 4 a closed route moves its work to Pluto's loop. From Stage 3.
- **A provider with other capabilities**: a missing capability shows as absent. From Stage 3.
- **A structuring dependency replaced**: no third-party type in a format or a contract. A review
  at each stage's audit.
- **A second platform**: the crates that need no platform pass on Windows and macOS in CI
  ([ADR-0044](adr/0044-five-platforms-at-going-public.md)); one pacing test is left out on macOS
  ([`debt.md`](debt.md)).
- **A paired device lost**: its key is revoked alone
  ([ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md)). From Stage 5.
- **An untrusted repository opened**: nothing it holds runs or loads, in Pluto or in an engine,
  without the owner's go ([ADR-0074](adr/0074-what-pluto-loads-and-the-trust-gate.md)). From
  Stage 3; the [trust map](trust-map.md) lists the tests.
- **Injected content in a tool's output**: it changes no permission, and nothing goes out to a
  target the owner has not named ([ADR-0073](adr/0073-permissions-approvals-and-provenance.md)).
  From Stage 3.
- **Ten times the events a client can take**: the client reads the log from a position and shows
  that it lags, never loses or blocks. From Stage 5.
- **Two contributors at once**: changelog fragments and a generated ADR index keep their changes
  apart. Checked by `scripts/check.sh`.
- **The assistant** never deletes without a way back, and never spends or sends without an
  approval that shows the action, the target and every recipient
  ([ADR-0030](adr/0030-pluto-becomes-a-harness.md)). From Stage 7.

Promises:
- instant: no common action on the desktop shows a loading state;
- nothing is ever lost;
- no account and no cloud for Pluto itself, on the local network and offline; only the models' own
  traffic leaves, each engine's traffic to its own vendor cut to the least that keeps it whole, and
  an answer's safe images and link icons
  ([ADR-0081](adr/0081-the-engines-sandboxes-and-what-leaves-the-machine.md));
- Linux first-rank: Wayland, sharp fractional scales, the HP smooth, Linux checked first at each
  release.

Also held, without a figure:
- WCAG 2.2 AA: a screen reader, the whole application by the keyboard, contrasts checked, reduced
  motion and transparency;
- no telemetry of Pluto's;
- bad input from agents, models or servers never crashes a client, the server or `pluto-agent`;
- secrets never in a log, an export, a capture or a model's context.

## 3. Decisions

### Fixed

The decisions taken are the ADRs in force, each read alone for its topic; the
[index](adr/README.md) lists them with their status.

### Open

Each is decided by an ADR when it becomes necessary, not earlier.

| Topic | Candidates | Decide at |
|---|---|---|
| The way back | checkpoints of agents' changes; a trash for the assistant; how long each is kept | Stage 3 |
| The budgets of `pluto-agent` and its command line, a sandbox's start included | from their first figures | Stage 3 |
| The TUI's budgets and rivals | Claude Code's, Codex's and OpenCode's TUIs | Stage 7 |
| A keyring without a graphical session | systemd's credentials; a sealed file; another | Stage 3 |
| The protocol's network wire and transports | JSON over WebSocket; CBOR or postcard; QUIC through iroh away from home | Stage 5 |
| A thread moved between machines | how, and whether | after Stage 5 |
| Agents' sessions kept ready for the chat | how many, how long, against "nothing runs at rest" | Stage 6 |
| The Claude gateway | Anthropic's written answer; until then an experiment at the owner's risk ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)) | when Anthropic answers |
| Tuta's calendar | TutaBridge serves only mail; another bridge, or none | Stage 7 |
| Where the assistant runs once it leaves the desktop | a NAS, or a server | Stage 7 |
| Signal and Matrix as the assistant's channels | an open path, not planned | after Stage 7 |
| Pluto, as the owner's desktop assistant, calling the actions uwui's applications declare | built or not, and how | Stage 7, with uwui's local MCP server |
| Extensions beyond text files | WebAssembly components; only with a second concrete use | the owner's go |
| Going public | each provider's terms ([ADR-0020](adr/0020-the-chat.md)); Flatpak, AppImage, Windows, macOS and iOS packages; the sandbox, keyring, units and terminals on Windows and macOS ([ADR-0044](adr/0044-five-platforms-at-going-public.md)); the sandbox on Android | Stage 8 |

## 4. Stages

Stage 1, the ground measured and triaged, is in [`history.md`](history.md). Stages 3 to 7 each
also build their share of the features taken from other harnesses' add-ons
([specification §8](specification.md#8-features-from-other-harnesses-add-ons),
[ADR-0045](adr/0045-features-from-other-harnesses-add-ons.md)).

Each stage's audit, and each major release, holds a watch of what is new around Pluto (rivals,
vendors, protocols, crates, hardware), each item sourced and triaged, those taken put to the owner
([ADR-0050](adr/0050-a-watch-of-what-is-new-at-each-stages-audit.md)).

### Stage 2 — The bench and the session log

**Goal.** Pluto can measure any engine on the owner's own work, and every session from Stage 3 on
has a format to write ([ADR-0083](adr/0083-the-order-of-the-stages-from-stage-2.md)).

- The new foundation's architecture, its trust and what it loads, checked in CI.
- The session log's format, versioned, in a crate of its own.
- Pluto's bench: the owner's code, review and reading tasks, in a sandbox, graded by checks the
  agent never saw, outside its reach ([ADR-0082](adr/0082-what-the-bench-is-for.md),
  [ADR-0077](adr/0077-the-benchs-tasks-runs-models-and-budget.md)).
- The reference: Claude Code, Codex and Antigravity as shipped, on the owner's tasks; the gate's
  baseline and the first routing table.

**Exit.** The bench runs in CI on the fake model, and by hand on real models. Claude Code, Codex and
Antigravity have figures with their confidence intervals. Recorded sessions convert into the log.

### Stage 3 — `pluto-agent` and its command line, on the vendors' agents

**Goal.** The owner's delegated tasks run through `pluto-agent` on Claude Code, Codex and
Antigravity, started and followed from a command line
([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md),
[ADR-0042](adr/0042-a-cli-first-the-tui-with-the-assistant.md)).

- `pluto-agent`, one process per session, writing its log; Claude Code as shipped, then Codex,
  then Antigravity; Claude Code's fallback and Stage 1's recordings of it.
- The sandbox, the vault, the permissions and the trust gate
  ([ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md) to
  [ADR-0074](adr/0074-what-pluto-loads-and-the-trust-gate.md),
  [ADR-0081](adr/0081-the-engines-sandboxes-and-what-leaves-the-machine.md)).
- The gate on the vendors' versions ([ADR-0082](adr/0082-what-the-bench-is-for.md)).
- The delegation object, its limits and end conditions; the owner's method read from its files.
- The command line: run a brief, list and follow sessions, answer the approvals a brief grants,
  steer, interrupt, show the inspector's view; from a terminal, SSH, a script or an agent, each
  command with an id its client chooses
  ([ADR-0068](adr/0068-the-command-line-and-pluto-agent.md)); the approvals kept for a person only
  through the person's channel ([ADR-0073](adr/0073-permissions-approvals-and-provenance.md)).

**Exit.** The owner's delegated tasks run through `pluto-agent` every day, on Claude Code and
Codex at least, each version through the gate.

### Stage 4 — Pluto's loop and the other engines

**Goal.** Pluto's loop runs where it measures best; every engine the owner wants runs under one
thread model, with quotas and exact costs.

- Pluto's loop, its first wires and the switch; the Claude gateway measured against Claude Code.
- OpenCode, Mistral Vibe, Grok Build, Kimi Code, Qwen Code, DeepSeek Harness, through ACP.
- The mod's additions to Claude Code, each kept on a measured gain.
- Quotas, plan limits and exact costs; providers down, fallback and resume.
- The ACP agents' recordings Stage 1 left.
- Cross-agent review, several models compared, delegation between providers.

**Exit.** Every first-rank engine passes the grid of recorded sessions; the loop and the gateway
have their figures on the owner's tasks, and the owner has decided what each takes.

### Stage 5 — The server, and the fork stopped

**Goal.** The fork's Node server no longer runs, and every client speaks Pluto's protocol
([ADR-0038](adr/0038-a-new-foundation-beside-the-fork.md)).

- Pluto's server, supervising the sessions; the protocol's network part; pairing.
- T3's notice removed once no code taken from T3 remains ([`NOTICE.md`](../NOTICE.md)).
- The scheduler and triggers; the owner's inbox; the browser through CDP; computer use in an
  isolated session.
- Several servers in one view, and the relay on iroh
  ([ADR-0007](adr/0007-several-servers-and-a-relay.md)).
- The base of the uwui client: threads, the timeline, the composer.
- The Android app on Pluto's protocol.
- The history imported and verified; the fork stopped; the egui client removed.
- The rivals' campaigns Stage 1 left.

**Exit.** The fork is stopped and the egui client gone. The budgets are met on the high tier and
measured on the HP.

### Stage 6 — The uwui client completed

**Goal.** The desktop client holds every space the specification keeps.

- The chat, its memory and projects ([ADR-0020](adr/0020-the-chat.md)).
- Local models managed from Pluto: installed, pulled by name, their GPU memory shown.
- The dashboard, with resources per agent and per machine.
- Design: mockups, design systems as files, graphics, a canvas, visual editing of a running app.
- Deep research with replayable sources; publishing a page; tools' own interfaces in uwui's
  isolated web view.
- WCAG 2.2 AA; then the web through uwui's web target.

**Exit.** Every budget is met on the high tier and on the HP, and the owner works in Pluto only.

### Stage 7 — The personal assistant

**Goal.** The second product, on the same kernel, in its own daemon
([ADR-0030](adr/0030-pluto-becomes-a-harness.md)).

- Its own system user, vault, budget and rights; approvals checked outside the model.
- A morning brief and monitoring; mail (IMAP, Tuta through TutaBridge), calendar and lists; notes
  as files; the machine and the NAS.
- Watchers as scripts; a model called only on a signal.
- Full voice conversation, local.
- A light TUI, for SSH and machines without a screen: threads, following, approvals, the
  inspector ([ADR-0042](adr/0042-a-cli-first-the-tui-with-the-assistant.md)).

**Exit.** The assistant runs every day on the owner's desktop within its budget, with no action
taken without approval.

### Stage 8 — Going public

**Goal.** Pluto opens to others, on the owner's go.

- The open decisions of going public taken.
- Windows and macOS, client and server; iOS, the client ([ADR-0044](adr/0044-five-platforms-at-going-public.md)).
- Packages beyond Nix.
- A release audit.

**Exit.** A public release, after the owner's go.

## 5. Release map

Each stage ends in a release: 0.2 for Stage 2 to 0.7 for Stage 7, then 1.0, public, at Stage 8.
Releases before 1.0 are private: a version, a CHANGELOG and a tag, after the owner's go.
