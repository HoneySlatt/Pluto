# Glossary

Terms this project uses in a sense of its own.

- **Agent**: a coding agent's program that Pluto drives, such as Claude Code, Codex or Mistral Vibe,
  usually its official CLI.
- **To supervise a session**: to start, find, watch and stop it, never to be its parent process;
  each session runs in its own unit ([ADR-0043](adr/0043-each-session-in-its-own-unit.md)).
- **The kernel**: the pieces of Pluto that both its products stand on: the session log, Pluto's
  loop, the engines, tools in a sandbox, the delegation object, a scheduler and the bench
  ([ADR-0030](adr/0030-pluto-becomes-a-harness.md)).
- **The two products**: the work (code, chat, design, orchestration) and, later, the personal
  assistant, a daemon of its own on the same kernel ([ADR-0030](adr/0030-pluto-becomes-a-harness.md)).
- **Pluto's loop**, or Pluto's own agent: Pluto's own small harness, a crate whose core starts
  with bash and edit, its wires added as routes need them; second to the vendors' agents, and grown
  only by its rules ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)).
- **An engine**: what runs a thread's turns: a vendor's agent (Claude Code as shipped, Codex's
  app-server, Antigravity over ACP), another agent over ACP, or Pluto's loop ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)).
- **The mod**: Pluto's plugin for Claude Code, in TypeScript, running inside its unmodified binary;
  its additions (prompt, tools, the gateway) come one at a time, each kept only while the bench
  shows its gain ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)).
- **The switch**: moving a thread between a vendor's agent and Pluto's loop, by a handoff from the
  log, where the provider's terms allow a route for the loop ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)).
- **The Claude gateway**: Pluto's loop calling Claude on a Claude plan through the mod's model
  calls; an experiment at the owner's risk, measured against Claude Code ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)).
- **The gate**: the bench's check of a new version of an engine, or of a change to Pluto's loop,
  before it reaches the owner's work; its last step, **the canary**, runs a few of the owner's tasks
  on a frontier model, the pinned version beside the new one
  ([ADR-0082](adr/0082-what-the-bench-is-for.md),
  [ADR-0077](adr/0077-the-benchs-tasks-runs-models-and-budget.md)). **The gate set**: the 20 tasks
  its second step runs.
- **A kind of work**: one of the classes the bench, the routing table and the loop's growth rules
  count by, from the role the owner's method gives a task: code, review, reading, and the lead's
  own work ([ADR-0077](adr/0077-the-benchs-tasks-runs-models-and-budget.md)).
- **A campaign**: a planned series of the bench's runs comparing **arms**, each an engine, a model,
  an effort and Pluto's additions, on the **development set** (about 60 tasks per graded kind);
  the **held-out set**, about 20 more, runs only for a stage's claims. **The bench's margin**: the
  10 points by which an arm may score below another and still count as not worse; not to be
  confused with the rivals' margin below
  ([ADR-0077](adr/0077-the-benchs-tasks-runs-models-and-budget.md)).
- **An oracle run**: a bench task run with its known solution, which must pass, and its unchanged
  base, which must fail, with no model, to check the bench's own environment
  ([ADR-0077](adr/0077-the-benchs-tasks-runs-models-and-budget.md)).
- **The routing table**: for each kind of work, the engine and model Pluto proposes by default,
  from the bench's figures, validated by the owner ([ADR-0082](adr/0082-what-the-bench-is-for.md)).
- **A route**: a way a provider's terms allow to reach its models (its own agent, a sign-in it
  offers, a key, a plan key) ([`vendors.md`](vendors.md)).
- **A handoff**: a session opened on an engine from another session's log, its context built by
  code from the log's view ([ADR-0080](adr/0080-a-vendors-session-resumes-from-its-own-file.md)).
- **The reference** (M2.5): the first figures of Claude Code, Codex and Antigravity as shipped on
  the owner's tasks, the gate's baseline; not to be confused with Pluto's loop as the bench's fixed
  reference ([ADR-0082](adr/0082-what-the-bench-is-for.md)).
- **`pluto-agent`**: the process that runs one agent session, whatever its engine, and writes its
  log; its command line starts and follows sessions; also a library for the TUI and the phone
  ([ADR-0033](adr/0033-one-pluto-agent-process-per-session.md)).
- **The session log**: a session's append-only, versioned events on disk; the session's truth, of
  which the context Pluto's loop sends and a handoff to another engine are views; a vendor's engine
  resumes from its own session file ([ADR-0080](adr/0080-a-vendors-session-resumes-from-its-own-file.md)).
- **The delegation object**: one record of a delegated task: its brief, base commit, hidden checks,
  proofs, report and ledger line ([ADR-0034](adr/0034-the-methods-mechanisms-native.md)).
- **A brief**: the written task a delegated agent receives: its goal, scope, what it must not do,
  when it is done, and what it reports.
- **A hidden check**: a test of a delegated task that its agent never sees, run after it stops.
- **Provenance**: who a piece of content comes from, set by code: the owner, Pluto, an agent, a
  tool, or an untrusted source ([ADR-0073](adr/0073-permissions-approvals-and-provenance.md)).
- **An exposed session**: one that has read untrusted content; no MCP app's origin loads by itself
  in it, and its exposure passes to its children and the files it wrote
  ([ADR-0073](adr/0073-permissions-approvals-and-provenance.md)).
- **A typed action**: what a tool call becomes before it runs: a kind with typed fields, never a
  command string; the permissions classify it
  ([ADR-0073](adr/0073-permissions-approvals-and-provenance.md)).
- **A named target**: a remote, a host or a recipient in the owner's lists; outward actions go only
  there without a person's approval ([ADR-0073](adr/0073-permissions-approvals-and-provenance.md)).
- **The trust gate**: what keeps a repository's files inactive, in Pluto and in the engines, until
  a person trusts it ([ADR-0074](adr/0074-what-pluto-loads-and-the-trust-gate.md)).
- **A profile** (of the sandbox): what a sandbox binds, which hosts it reaches and which rights of
  its own it has; a skill's, an MCP server's or a hook's is its declared reach
  ([ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md),
  [ADR-0074](adr/0074-what-pluto-loads-and-the-trust-gate.md)).
- **An engine's home**: the folder Pluto gives a vendor's CLI, where it keeps its own sign-in;
  Pluto never reads it ([ADR-0075](adr/0075-plutos-nix-packages-and-the-engines-clis.md)).
- **The vault**: where Pluto keeps secrets and hidden checks, outside the sandbox, out of the
  model's reach ([ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md)).
- **The inspector**: the view of what a model receives at each turn, part by part, with its tokens
  and cost; changes append by default ([ADR-0036](adr/0036-the-inspector-appends-by-default.md)).
- **The quirks table**: the data that says how each provider differs from the wire format Pluto's
  client speaks to it ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)).
- **The new foundation**: the crates of the harness Pluto was to become, built from 2026-12-13 and
  archived on 2026-12-24 ([ADR-0087](adr/0087-pluto-follows-t3-code-with-its-own-client.md)).
- **The root workspace** and **the frozen workspace**: the repository's two Cargo workspaces, the
  tools' and the new foundation's at the root, the clients' in `frozen/`
  ([ADR-0053](adr/0053-the-frozen-code-in-a-workspace-of-its-own.md)).
- **A layer**: a group of the root workspace's crates in `dependency-direction.toml`; a crate
  depends only on crates of its own layer or a lower one. Five, lowest first: the core, the bench tools,
  the edges, the services, the programs
  ([ADR-0057](adr/0057-the-new-foundations-crates-in-five-checked-layers.md)).
- **The core layer**: the crates that do no I/O and read neither the clock nor randomness, such as
  the log's format and the loop; not to be confused with *the kernel*, nor with the frozen
  `pluto-core` ([ADR-0057](adr/0057-the-new-foundations-crates-in-five-checked-layers.md)).
- **The edges**: the layer that holds the platform's code and the one crate through which each
  third-party I/O crate enters ([ADR-0057](adr/0057-the-new-foundations-crates-in-five-checked-layers.md)).
- **Host services**: what an engine asks of Pluto: to run a tool, ask an approval, read files, open
  a terminal, declare a child, report usage ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)).
- **A root**: one of Pluto's four folders (config, data, state, cache), each platform's own or all
  under `PLUTO_HOME`; **the data root** is the one that holds the truth
  ([ADR-0063](adr/0063-plutos-name-and-its-data-folders.md)).
- **A segment**: one file of a session's log, its header naming its format's version; a closed one
  may be compressed ([ADR-0065](adr/0065-the-session-logs-lasting-rules.md)).
- **A critical entry**: a log entry that whatever enforces must understand, or refuse; the writer
  marks each entry critical or informational
  ([ADR-0065](adr/0065-the-session-logs-lasting-rules.md)).
- **A torn tail**: the end of a segment that a crash left incomplete; the segment is sealed as it
  is and a new one starts ([ADR-0076](adr/0076-the-session-logs-format.md)).
- **A reported effect**: a model call or a tool call that an engine ran by itself and reported,
  as opposed to an effect Pluto ran behind a durable intent
  ([ADR-0076](adr/0076-the-session-logs-format.md)).
- **A log's origin**: native (written by its session), converted (from a recording) or imported;
  only a native log is resumed ([ADR-0076](adr/0076-the-session-logs-format.md)).
- **The resume point**: what a segment's header records so that a resume reads from the
  compaction in effect, not the whole log ([ADR-0076](adr/0076-the-session-logs-format.md)).
- **A blob**: content over 32 KiB stored once in the session's folder, named by its SHA-256
  ([ADR-0076](adr/0076-the-session-logs-format.md)).
- **The durable write**: `pluto-platform`'s one way to write a whole file: a temporary, synced,
  renamed over the target, its folder synced
  ([ADR-0066](adr/0066-the-durable-write-and-the-one-writer-lock.md)).
- **A revision**: the protocol's version, an integer raised only by a breaking change, negotiated
  at connection ([ADR-0067](adr/0067-plutos-protocol.md)).
- **The corpus**: a file of every past version of each format and of the protocol, read by the
  checks, so that every version stays readable
  ([ADR-0065](adr/0065-the-session-logs-lasting-rules.md)).
- **An error code**: the stable string that names an error, `<part>-<name>`, such as
  `log-torn-entry`; never reused ([ADR-0060](adr/0060-errors-with-stable-string-codes-and-diagnostics.md)).
- **A message** and **a literal**: the two kinds of text Pluto shows: a message is an identity and
  its arguments, which the interface turns into text in its language; a literal is shown as it is,
  such as a file's name or a vendor's own text ([ADR-0061](adr/0061-the-interfaces-languages.md)).
- **Harness**: the loop, tools, prompts and context management around a model that make it a coding
  agent.
- **Pluto's bench**: the owner's tasks replayed and graded by checks the agent never saw, which gate
  the vendors' versions, choose the engines and measure Pluto's loop
  ([ADR-0082](adr/0082-what-the-bench-is-for.md)); not to be confused with the rivals' bench.
- **The owner's set**: the bench's private tasks, each from a delegated task's brief with the hidden
  behaviour test or the exact answers its lead wrote; **the history set**: tasks drawn from commits
  of the owner's public repositories ([ADR-0077](adr/0077-the-benchs-tasks-runs-models-and-budget.md)).
- **A rival**: a program of the market that Pluto is measured against, named only to be measured,
  with its version and date ([ADR-0017](adr/0017-pluto-measured-against-the-market.md)).
- **The fake model service**: a scripted service that streams the same workload to Pluto and its
  rivals as a model would, so that they compare with no quota spent; it counts the bytes it
  receives, by part, which stand for tokens until a tokenizer is added;
  `crates/pluto-fake-model` ([ADR-0017](adr/0017-pluto-measured-against-the-market.md),
  [ADR-0026](adr/0026-the-rivals-measured-how.md)).
- **The margin**: how much better than the best rival Pluto must be on a family of criteria, such
  as twice on resources ([ADR-0017](adr/0017-pluto-measured-against-the-market.md)).
- **A recording**: an agent's raw stdio traffic during one scripted scenario, masked, in
  `crates/pluto-recording/recordings/` ([ADR-0025](adr/0025-agents-sessions-recorded-and-replayed.md)).
- **A scenario's reference**: the thread a person would see, taken from a recording's live run;
  every replay must give it exactly.
- **The fake agent**: `pluto-replay-agent`, which plays a recording in an agent CLI's place.
- **The stamp**: the hashes of what a replay reads, written in `recordings/` when the owner's
  machine replays the recordings into the fork; CI compares them to show nothing it covers
  changed without that replay.
- **The rivals' bench**: `scripts/rivals/`, which runs Pluto or a rival in a sandbox of its own on
  the fake model's workload and measures it from outside with `pluto-measure`
  ([ADR-0026](adr/0026-the-rivals-measured-how.md)).
- **A subject**: what one run of the rivals' bench measures: Pluto, or a rival.
- **A control subject**: a subject that measures no application, only what a rival runs on: the
  same Chromium on an empty page, beside the web rivals
  ([ADR-0028](adr/0028-the-open-rivals-and-the-web-chats-measured.md)).
- **Chat mode**: the fake model's mode for chat applications, which send no tool: a prompt that
  begins with `[turn N]` gets that turn's texts, without its tool calls
  ([ADR-0028](adr/0028-the-open-rivals-and-the-web-chats-measured.md)).
- **The input tool**: `pluto-input`, the bench's one virtual keyboard and pointer for a whole run,
  which drivers send commands to ([ADR-0028](adr/0028-the-open-rivals-and-the-web-chats-measured.md)).
- **A valid run**: a run of the rivals' bench whose workload was the one measured: one window of
  the subject when it is ready and when the measure ends, a process in each of its parts, its 15
  threads at rest, or, streaming, its 15 answers in flight throughout and, where the bench opens a
  thread in its window, its screen changed by that opening ([ADR-0028](adr/0028-the-open-rivals-and-the-web-chats-measured.md),
  `scripts/rivals/validity.sh`). A calm run is also on the GPU, with no browser asked for and no
  early end; `summary.sh` keeps only runs both calm and valid.
- **A frozen profile**: a subject's home after its first start (`prepare`), from which every run
  starts ([ADR-0026](adr/0026-the-rivals-measured-how.md)).
- **A part**: a cgroup of a subject's (its server, its browser, its Xwayland), measured apart and
  in the whole.
- **The headline memory**: a program's private memory, swap and GPU memory, summed over all its
  processes; the quality bar's memory figure since [ADR-0026](adr/0026-the-rivals-measured-how.md).
- **The frame bench**: `frozen/examples/bench.rs`, which measures each frame's CPU cost of the
  client against a server; not to be confused with the bench above.
- **uwui's agent bench**: the fixed tasks that uwui gives the same agents with uwui and with its
  rivals, to measure how well agents build applications on it (SlimeEngine's ADR-0213); not to be
  confused with Pluto's bench.
- **Declared action**: an action that an application on uwui declares once for agents, with its
  name, typed parameters, description, permission and family (SlimeEngine's ADR-0218).
- **Kept for a person**: an action that no agent may run, whatever consent it holds, such as
  approving an agent's request or trusting a repository
  ([ADR-0073](adr/0073-permissions-approvals-and-provenance.md)); it comes through **the person's
  channel**, which agents cannot reach (designed at Stage 3).
- **An outward action**: one that sends something out: a network request, a push, a message
  ([ADR-0073](adr/0073-permissions-approvals-and-provenance.md)).
- **A protected path**: a path a sandbox holds read-only inside a writable project: `.git`, the
  hooks' folder, the files git's configuration includes
  ([ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md)).
- **uwui's look**: the one sober look that uwui ships, light, dark and of high contrast; every other
  look belongs to its program.
- **Heavy component**: a large part of the interface that Pluto builds on uwui in a crate of its own,
  such as the terminal or Markdown
  ([ADR-0098](adr/0098-the-heavy-components-are-plutos-own-on-uwui.md)).
- **Model profile**: the harness's settings for one model: its edit format, tool names, message
  format, and which components are on.
- **Driver**: the fork's code that speaks one agent's protocol and turns it into threads; in the new
  foundation, an engine. *Native* when written for that agent, *ACP* when it goes through the Agent
  Client Protocol.
- **At rest**: a client or a server with nothing to do: no input, no turn running. The quality bar
  asks it to draw nothing and wake for nothing.
- **First useful frame**: the first frame the client draws with the server's projects and threads;
  the start's budget ends when it is painted ([ADR-0014](adr/0014-how-today-is-measured.md)).
- **The fixture**: the disposable server of synthetic threads that `scripts/fixture-server.sh`
  builds, on which every automated measurement runs, never on the owner's data.
- **The fork**: `pluto-server`, T3 Code's latest stable server with Pluto's thin layer of additions,
  in TypeScript ([ADR-0087](adr/0087-pluto-follows-t3-code-with-its-own-client.md)). Until 2026-12-24
  it was a frozen copy of T3 Code v0.1.0.
- **The relay**: the owner's own server through which devices reach each other away from home,
  built on iroh; it sees only encrypted traffic.
- **The triage**: the owner's marking of every feature as keep, cut or rethink; its result is the
  specification.
- **A row**: one feature of [`features.md`](features.md) that the owner marked on its own, numbered
  by its family (`7.3`).
- **The dashboard**: the client's home screen, a grid of thread cards with a strip of quotas,
  machines and scheduled tasks ([ADR-0022](adr/0022-the-triage-row-by-row.md)).
- **The live line**: the one line on which a running turn shows what its agent does, and for how
  long.
- **The turn's summary**: the head of a finished turn: its duration, files changed, commands run
  and result, its details folded below.
- **The artifacts panel**: the surface where agents' pages, MCP apps and designs open whole.
- **The one configuration**: the MCP servers, skills and instructions declared once in Pluto and
  given to each agent in its own format
  ([ADR-0018](adr/0018-the-markets-features-and-the-triage.md)).
- **A zone**: a part of the window (the thread, the composer, the review, the terminal…) whose keys
  are bound together.
- **First-rank agent**, or **first-rank engine**: Claude Code, Codex, Antigravity and Pluto's loop;
  it has steering, interrupt, resume, checkpoints, approvals, the plan and its usage, native or
  supplied by Pluto ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)).
- **Settle**: to put a finished thread aside, out of the live ones; *auto-settle* does it after its
  pull request merges or after some days. To *snooze* hides a thread until a time.
- **A sweep**: pressing a thread's action and dragging along the list to apply it to every thread
  passed over.
- **A surface**: one kind of tab of the panel beside a thread: review, files, terminal, browser,
  artifacts.
- **The layers icon**: the mark beside a setting that says where its value comes from (default,
  machine, project, thread) and resets it to inherit.
- **The lineage card**: a thread's parent, forks, subagents, context transfers and a workflow's
  phases, in its details.
- **A side question**: a question asked beside a thread that neither turns its agent from its work
  nor fills its context ([ADR-0018](adr/0018-the-markets-features-and-the-triage.md)).
- **A living artifact**: a page, diagram, chart or small application an agent makes, run in the
  conversation, isolated, with its versions ([ADR-0020](adr/0020-the-chat.md)).
- **Thread**: one conversation with one agent, in a project, on one server.
- **Chat space**: the project where chats live, apart from code projects, with its memory.
- **A profile** (of a person): a Pluto server with a folder of its own, its threads, memory, agents'
  accounts and browser sign-ins read by no other ([ADR-0123](adr/0123-a-profile-is-a-server-of-its-own.md)).
- **What waits for you**: the one list of the requests that only the owner can answer, over every
  profile ([ADR-0125](adr/0125-how-a-request-is-answered-and-where-it-shows.md)).
- **The capsule**: the small surface above other windows that shows what waits while Pluto is behind
  them, where the system allows it ([ADR-0125](adr/0125-how-a-request-is-answered-and-where-it-shows.md)).
- **The Dashboard**: the view of every agent at once, the only one with a window of its own
  ([ADR-0124](adr/0124-the-desktops-interface-on-uwui.md)).
- **The Bot**: the one agent of a profile that never closes: it follows threads, watches and reminds
  ([The Bot](bot.md)).
- **Tier**: a class of machine the quality bar names: the high tier (the owner's desktop) and the
  lowest (the owner's HP laptop).
