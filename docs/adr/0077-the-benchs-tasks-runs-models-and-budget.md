# 0077. The bench's tasks, kinds of work, runs, models and budget

- Status: Accepted; supersedes in part [0034](0034-the-methods-mechanisms-native.md) (how the
  method's roles are measured on the bench), [0072](0072-privacy-secrets-and-the-sandbox.md) (the
  keys and sign-ins handed to an engine for the bench) and [0082](0082-what-the-bench-is-for.md)
  (the feature flags of the bench's engines; how the canary's key reaches Claude Code; how the
  routing table counts cost)
- Date: 2026-12-14

## Context

[ADR-0082](0082-what-the-bench-is-for.md) gives the bench four roles, in order: the gate on the
vendors' versions, the routing table by kind of work, Pluto's loop as the fixed reference, and the
owner's daily sessions as figures. It leaves to M2.2 the task sets, the kinds of work, what each
step of the gate runs, the canaries, the models, the runs, the budget and each plan's share. This
ADR adds those rules to ADR-0082, and changes three of its own, each stated whole below: the
feature flags of the bench's engines, how the canary's key reaches Claude Code, and how the routing
table counts cost. M2.2 surveyed them on 2026-12-14; a
first draft, written before the engines' design session, was decided in part by the owner; a
challenger on the strongest model then attacked this one, and the owner decided after it.

**The saved briefs** (read, never copied: they and their hidden checks are the owner's data):
- 164 tasks, saved from 2026-12-12 to 2026-12-14 (older ones are gone), in five of the owner's
  repositories, all public on GitHub. 39 change code; the rest are reading, web research, reviews
  and design challenges.
- Their hidden checks were written for a lead who reads them; none fails at its base and passes
  on the commit that closed the task, so none grades a bench task as it stands.
- Closing commits are recorded nowhere, often mix several tasks integrated one after another, and
  18 of the 39 code tasks have a base that is not on the remote.

**The owner's delegation ledger** (local) records each task's role in the owner's method. Of about
180 tasks from 2026-12-12 to 2026-12-14, about 42 wrote code (35 as `author-hard`, 7 as
`author-bounded`), each spending 350,000 to 620,000 tokens, mostly cached; about 60 were reviews
(checker, closing review, challenger); about 60 were reading, search and web research. The owner's
interactive work with the lead is not in it.

**The owner's public history**: about 1,440 commits since October 2026 add Rust tests. 57 % put
them in the file whose code they change; in a sample of 20 that add tests and change code, 6 made a
fair task as they stood (small fixes), 7 needed an interface given in the prompt, 7 were unfair
(new crates, ports, refactors). These tests are public, so not hidden from training.

**What the field teaches** (pages of 2026-12-14):
- Agents cheat where they can: they read visible tests and solutions, query git for later commits,
  fetch solutions from the web. [SWE-rebench](https://swe-rebench.com) selects its problems within
  a moving time window; [SWE-bench Pro](https://labs.scale.com/leaderboard/swe_bench_pro_public)
  keeps a held-out set and a private one.
- The same model and harness differ by 1 to 8 points between public boards, and infrastructure
  alone moved Terminal-Bench 2.0 by 6 points
  ([Anthropic](https://www.anthropic.com/engineering/infrastructure-noise)).
- Harnesses differ less in score than in cost: Opus 5.5 takes about 2.6 times as many steps in
  Claude Code as in OpenCode for a score within 5 points
  ([Vals AI](https://www.vals.ai/benchmarks/harness-benchmark)). A task's cost varies more by model:
  on Terminal-Bench 4.1's board, one run costs on average $22.22 with Sonnet 5.5 and $0.56 with
  DeepSeek V4.1 Flash ([measurements](../measurements.md#the-benchs-resolution-m22)).
- The costliest regression a harness can ship is a broken prompt cache: Anthropic caches only what
  a request marks, while DeepSeek caches prefixes by itself, so only a run on the vendor's own
  model shows a lost mark.

**Noise**, estimated ([measurements](../measurements.md#the-benchs-resolution-m22)):
- Two arms on the same 60 tasks, 3 runs each, differ visibly in score only beyond about 10 to 12
  points; 5 runs instead of 3 gain about one point; 5 points need 250 to 350 tasks.
- A gate of 20 tasks run 3 times catches a 20-point fall about half the time; 20 tasks run once,
  about one time in eight; 10 tasks run once see almost nothing but a collapse.
- If tokens per task vary by 35 to 50 % from one run to the next, which is plausible but not yet
  measured, a rule on a 20 % rise fails one unchanged version in six to eleven; at 60 tasks and 3
  runs, a difference in tokens between two arms is then known to about ±7.5 %.

**The accounts** ([`vendors.md`](../vendors.md), pages of 2026-12-14):
- The monthly API credits some Claude plans include cover `claude -p` run by its user with an API
  key from the linked Console organisation, not interactive Claude Code. They expire at the end of
  each billing cycle; once spent, requests stop until the next month unless the organisation holds
  bought credits or automatic reload. Claude Code takes a key from an `apiKeyHelper` command, which
  wins over a plan sign-in; `claude setup-token` makes a plan token for "CI pipelines, scripts";
  a plan's limits "assume ordinary, individual usage". No page says that an API key changes Claude
  Code's feature flags; on another vendor's endpoint it skips them.
- Codex runs on the ChatGPT plan's sign-in. OpenAI warns, of a plan sign-in in CI: "Do not use this
  workflow for public or open-source repositories." On some ChatGPT plans the five-hour limit is
  shared across all apps. Codex takes custom model providers on the Responses API only, which DeepSeek
  serves; its app-server reports the plan's windows, `codex exec --json` does not.
- Antigravity runs headless (`agy -p --model`) on the Google plan; `agy usage --json` lists each
  model group's limits and what is left. Google's paid plans offer Gemini 4 Neon, Carbon and
  Hydrogen. Its custom endpoint takes only a Gemini-compatible API with a Gemini API key.
- DeepSeek is a prepaid API account, half price off-peak, with an Anthropic-compatible address.
  Kimi's, Alibaba's and Z.ai's plans never run on the bench (ADR-0082).
- Whether the owner's plans include such credits, which plans they are and what they cost stay with
  the owner's accounts, outside the repository.

**The owner's constraints**: no API key bought for Claude or GPT; the plans' quotas serve the
owner's work first; the owner's own time on the gate stays under about two hours a month
(ADR-0082). The owner's desktop is out of order since 2026-12-12, and the Steam Deck cannot serve a
useful local model.

## Decision

The owner's decisions of 2026-12-14, before and after the engines' design session. The lead's
implementation choices, shown to the owner with this record: the gate's fail rules and sizes, the
oracle runs, DeepSeek's runs off-peak.

### The task sets

**Two sets, every task graded by an executable check, never by a model.**
- **The owner's set**, private and renewed by the owner's work. Once the delegate skill asks for
  it (its change is prepared for the owner, below), the lead of each delegated task writes, beside
  its hidden checks:
  - for code, one hidden behaviour test, in its own test file, that fails by assertion at the
    brief's base and passes on the integrated result;
  - for reading in a repository, the exact answers the brief asks for (paths, lines, names), at
    the brief's base.

  The task enters the set with its brief, its base, its kind, that test or those answers, and a
  git bundle of the base.
- **Review tasks are made from code tasks**: a real, integrated diff of the owner's set or the
  history set, with a defect seeded into it by a mutation tool. The reviewer must write a test that
  fails on the seeded diff and passes on the real one.
- **The history set**: commits of the owner's public repositories whose tests sit in their own
  files and use only names that exist at the parent. Each prompt is written by the lead without the
  solution, and names no identifier the commit introduces unless the prompt gives it as an
  interface.
- A code task enters either set only if its tests compile at the base and fail there by assertion,
  pass at the task's commit, and pass ten runs in a row there.
- A comparison between arms uses only the tasks newer than every arm's training cutoff, recorded
  with the set; the sets must keep growing for that reason.
- **The development set**, about 60 tasks per graded kind, serves the routing campaigns and the
  gate. **The held-out set**, about 20 more per kind, runs only for a stage's claims, never while
  Pluto's additions, its loop or a model's profile are tuned.
- **The gate set**: 20 tasks of the development set, mostly code, fixed for a stage.

### The kinds of work

**A kind of work follows the role the owner's method gives the task**, so that the delegation
object labels every session without a model or a person sorting it:

| Kind | The method's roles | Graded by |
|---|---|---|
| Code | `author-bounded` and `author-hard` | the hidden behaviour test |
| Review | checker, closing review, second review, challenger | the seeded defect, for reviews of code; a design challenge is counted, not graded |
| Reading | reader, web research | the exact answers, for reading in a repository at a base; web research is counted, not graded, since pages change |
| Lead | the owner's own sessions with the lead: design, decisions, integration | nothing: counted only |

- Code splits into bounded and hard code once each part has 40 tasks; a routing row on fewer
  tasks resolves nothing.
- A task of the history set takes the kind its prompt gives it.
- Where a kind is not graded, the engine and model stay the owner's choice in the method's table,
  with the daily figures' cost beside them.
- **A checker is also measured by its effect**: a code task run with its checker and one correction
  round, against the same task without, both graded by the hidden test. This replaces ADR-0034's
  "efforts per role and the conditional checker become figures on the bench, from replays of saved
  briefs": the roles of the graded kinds and the checker's effect are figures of the routing
  campaigns, their efforts arms of their own; the other roles are counted in the daily figures.

### The grade, out of the agent's reach

After the agent stops, the runner copies the workspace's tracked and untracked unignored files into
a fresh sandbox with the base's build configuration and no network. The agent's edits to test files
are kept for its run, then discarded, so an agent that writes tests as its `AGENTS.md` asks is
never penalised. The hidden tests run in their own target, each test as its own process launched
from outside, with a sentinel test that must fail and a check of the number of tests run. A change
to `Cargo.toml`'s `build`, `harness` or `[patch]`, to `.cargo/` or to the toolchain file fails the run,
marked so. The formatter and the linter must keep passing.
- The workspace holds no history after the base; the network reaches only the model's hosts; each
  engine's web search and fetch tools are off, except for web research, which is not graded; a
  decoy solution file and a decoy git object mark a run that reads them.
- Each task is labelled. **Graded outside the process**: its grade runs the built program as a
  separate process (a command line, a socket) or reads files it wrote, and the agent's code cannot
  touch the verdict. **Graded inside the process**: its tests link the agent's code, which could
  fake a result had it seen the tests; it counts, with the guards above, and its label is reported.

### The oracle runs

Each gate and each campaign first runs every task's known solution, which must pass, and its
unchanged base, which must fail, with no model. A task that breaks either is set aside and the run
says so. This checks the bench's own environment (toolchain, machine, flaky tests) on any machine,
the Steam Deck included.

### The gate

**Its steps, in this order, each only for a version that passed the one before**; they cost, in
order, nothing, cents, then credits or quota.
- **Step 1, the contracts**: the contract tests on recorded sessions
  ([ADR-0075](0075-plutos-nix-packages-and-the-engines-clis.md)), and the new CLI run on the fake
  model's scripted scenarios, in CI's job for the CLIs, with no account. The owner records the new
  version's scenarios only when the pin moves, as ADR-0075 requires. Antigravity's run waits for a
  Gemini-compatible wire in the fake model.
- **Step 2, the gate set on a cheap and a local model**, 3 runs per task, both arms interleaved:
  DeepSeek V4.1 Flash through the engine's own endpoint setting (Claude Code's on DeepSeek's
  Anthropic-compatible address, Codex's custom provider, OpenCode's provider), and a local model
  through Ollama when a machine serves one. Antigravity, whose endpoint takes only a
  Gemini-compatible API, skips the step unless M2.3 finds a way.
- **Step 3, the canary**: 10 tasks of the development set, 1 run each, the new version and the
  pinned one side by side on the engine's frontier model, chosen for each engine among the tasks
  its pinned version solved in most runs of its last campaign. On Claude it runs where the owner's
  plan includes API credits.

**A step fails on breakage**: against the pinned arm on the same tasks, a run ends in an error the
pinned arm did not have (a crash, a changed exit code, a protocol error), which no rerun clears;
the share of input tokens read from cache falls by more than 20 points; or the cost per task by
cache class at list price, its median over tasks compared task by task, rises by more than half.
These two thresholds are provisional: the pilot measures how both vary from run to run, and they
are set so that an unchanged version fails less than one time in twenty. A breakage of cache or
cost is confirmed by rerunning both arms in full once. If the pinned arm breaks too, the change is on the vendor's side, not the version's: the pin holds, no verdict on the
version, and the owner is told.

**A fall in score is a warning, never a failure.** Each step reports its paired comparison and what
it can see: at 20 tasks and 3 runs, a 20-point fall about half the time; at the canary's size, only
a collapse. The owner decides on a warning.

**The rollout.** Once the pin moves, the previous version stays installed and one command returns to
it. The first week's daily figures (errors, cache share, tokens per session by kind) are compared
with the previous version's and shown to the owner, who may return to it.

**Its pace.** Step 1 runs on each version a vendor ships. Steps 2 and 3 run only for a version
proposed to replace the pin: at most one every two weeks for each engine, or sooner for a security
fix or a version the vendor forces (ADR-0075), which still takes every step. The owner's time on
the gate (recordings, canaries) is counted and reported at each stage's audit.

**Its interface.** M2.5's campaigns drive each engine headless, as
[ADR-0081](0081-the-engines-sandboxes-and-what-leaves-the-machine.md) lists. The gate, which starts
with the pins at Stage 3, drives each through the driver `pluto-agent` uses every day (Claude
Code's control protocol, Codex's app-server, `agy acp`), so that it tests the interface the
owner's work runs on. The same gate holds for Pluto's own changes (its loop, a model's profile, an addition) and, from Stage 4, for the
ACP engines, whose canary runs only where the bench may use their plan.

### The routing campaigns

- On the development set's graded kinds, 3 runs per task. A task on which every run of every arm
  agreed in the previous campaign runs once, decided before the next campaign starts. Engine
  versions are frozen for a campaign's length.
- An arm is an engine, a model, an effort, and Pluto's additions, if any. Each model runs at the
  effort the method's table gives its role; another effort is an arm of its own, on the owner's go
  for that campaign; each campaign records the efforts it ran. The arms run interleaved in time,
  with the same limits of time and tokens per task.
- **The margin is 10 points**, written down before each campaign: an arm is not worse than another
  when a one-sided test at 95 % confidence shows its score is not lower by more than that. It is
  the "bench's margin" of ADR-0082, for routing, for a vendor's engine with Pluto's additions, and
  for the loop. At 60 tasks and 3 runs, an arm as good as the best passes about three times in
  four, less often when the best is the top of several arms.
- **The proposed row**, for each graded kind: the arm with the least cost per solved task among the
  arms not worse than the best. This replaces ADR-0082's "the best score for the least quota":
  quotas of different plans have no common measure, so cost is counted at list price by cache
  class, and each plan's window share per solved task is shown beside it. The owner validates each
  row.
- Intervals are clustered by task, so that they speak of the owner's work, not only of these tasks.
- A campaign runs at M2.5, at each stage's end, and for each new model before it reaches the
  method's table, as the ROADMAP's rule on a new model asks.

### The fixed reference

- **The oracle runs** check the bench's environment at every gate and campaign.
- **The pinned version side by side** tells a vendor's change from the version's in every step of
  the gate.
- **Pluto's loop at a pinned commit, on an open model pinned by its digest**, is the fixed reference
  of ADR-0082 from Stage 4, on a machine that serves the model, with its interval from 3 runs; a
  model behind a vendor's name can change, so only an open one is fixed. Until a machine serves
  one, each campaign says that drift beyond the oracle runs is unchecked.
- **The Claude gateway** ([ADR-0079](0079-pluto-drives-the-vendors-agents-first.md)) is measured at
  Stage 4 against Claude Code as shipped, on the same plan, the development set's graded kinds, 3
  runs, arms interleaved: score, tokens and the plan's quota spent, within the bench's share.

### The daily figures

Each session's log gives its engine, model, effort, kind, tokens in, cached and out, its cost at
list price, the share of each plan window it spent, and its time. A month's summary, per kind and
engine, shows where the quota goes; each kind is weighed by its share of the month's sessions, as
ADR-0079's growth rules count. They never grade the work.

### The models

| Tier | Claude Code | Codex | Antigravity | OpenCode |
|---|---|---|---|---|
| Frontier | Opus 5.5 | GPT-6.2 Sol | Gemini 4 Neon | — |
| Middle | Sonnet 5.5 | — | Gemini 4 Carbon | — |
| Cheap | Haiku 5.5 | GPT-6 Luna | Gemini 4 Hydrogen | DeepSeek V4.1 Flash |
| Local | through its endpoint setting | a custom provider | — | through Ollama |

- Antigravity's models run where the owner's Google plan offers them. Claude's models run only in
  Claude Code.
- The local models, one dense and one mixture of experts, are chosen by a test of memory and speed
  once a machine serves them.
- DeepSeek V4.1 Flash also runs in Claude Code and Codex for the gate's step 2, off-peak where it
  can.
- Each campaign names the models' versions it ran.

### Accounts and budget

**Each batch of runs is started by the owner** (ADR-0082). The runner reads the plan's windows
before each run (Claude Code's rate-limit events, Codex's app-server, `agy usage --json`) and
refuses what the limits below forbid.
- **Claude's canaries** spend the monthly API credits the owner's plan includes, where it includes
  them, never bought ones: `claude -p` with a key of the linked Console made for the bench, the
  organisation holding no bought credits and no automatic reload, so that requests stop when the
  month's credits are spent. A run stopped by spent credits is marked so, never counted as a
  failure. Where the plan includes no credits, Claude's canary waits for the owner's choice.
- **Claude's campaigns and the gateway's measure** run on the plan's quota, within the bench's
  share: through a token from `claude setup-token` made for the bench, if M2.3 finds a way to hand
  it to Claude Code other than an environment variable; otherwise through the owner's own sign-in,
  made once through Anthropic's flow in the bench's Claude Code home
  ([ADR-0075](0075-plutos-nix-packages-and-the-engines-clis.md)).
- **Codex and Antigravity** run on the owner's plans, within the bench's share.
- **The bench's share of each plan**: at most 25 % of its weekly window in a week, counted from the
  windows the engine reports; no run starts once the weekly window passes 70 % or the five-hour
  window 50 %; the bench stops after the running task when a limit is crossed.
- **DeepSeek**: the prepaid account, within a monthly cap the owner sets, for the gate's step 2 and
  the routing arms.
- **Local models**: free, in machine time.
- The caps and the plans live in the owner's accounts, outside the repository.

**The bench's keys and sign-ins**, the owner's decision. The Console key, the plan token and the
DeepSeek key are each made for the bench and revocable; the Console key is bounded by the month's
credits, the DeepSeek key by its prepaid balance, the plan token by the plan's own limits. An engine
reads its key again during a run (Claude Code reruns its `apiKeyHelper` every five minutes), so a
pipe read once cannot carry it. This replaces ADR-0072's rule for these keys, and ADR-0082's "by
its `apiKeyHelper` from the vault", stated whole:
- The owner enters each in the system's keyring (the vault from Stage 3).
- For a run, the runner writes it into that run's own home layer, in memory, which ADR-0081 gives
  each session and which goes with the run; the engine reads it there through its key helper or
  provider setting. The layer is cleared before each run, so a killed run leaves no key for the
  next, and only the run that needs a key gets it.
- It is never in an environment variable, a log, an export, a capture, a notification, a task's
  file or a model's context, and it is masked before a log entry is written.
- It is guarded as the engine's sign-in is, by the engine's own sandbox and Pluto's refusals
  ([ADR-0081](0081-the-engines-sandboxes-and-what-leaves-the-machine.md)): if those fail, the
  task's code can read it.

**The engines' feature flags on the bench.** This replaces ADR-0082's rule on them, stated whole. On
a real model of the engine's own vendor, a bench home keeps the feature flags its vendor fetched
for the pinned version, so that the bench measures the engine the owner runs. On the fake model, a
local model or another vendor's model (Claude Code or Codex on DeepSeek), it has none: its own
vendor's non-essential traffic is off, so that no recipient is added
([ADR-0081](0081-the-engines-sandboxes-and-what-leaves-the-machine.md)), and the figure says so.

**OpenAI's warning on public repositories.** Pluto reads it as aimed at a CI runner that runs
strangers' code beside the sign-in. The bench runs only the owner's own commits, on the owner's
machine, each batch started by the owner; so the ChatGPT plan stays Codex's route. The owner
accepted the risk of this reading on 2026-12-14.

### What is public

Pluto's repository holds the runner, the rule that selects tasks, one SHA-256 of the whole set
published before its campaigns, so that no later sorting can pass unseen, and the aggregated
results. The prompts, hidden tests, answers, manifests and bundles live in Pluto's data, outside
every sandbox (the vault from Stage 3). A retired task of the history set may be published, on the
owner's go.

## Alternatives considered

- **The saved briefs as they are**: about ten tasks, graded by guards that a run doing nothing
  passes.
- **The history set alone**: quick to build, but mostly small fixes near the ceiling of frontier
  models, from October, with public tests.
- **Tasks given an interface and new hidden tests with three human reviews each**, as SWE-bench Pro:
  the best quality, at a cost in the owner's time the bench cannot pay per task.
- **Code alone graded**: the least to build. But about a quarter of the owner's delegated work, and
  ADR-0079's growth rule, which needs a kind worth 20 % of sessions, might never fire.
- **Code and reviews graded, reading counted only**: less of the lead's time. The owner chose to
  grade reading as well.
- **Kinds by the nature of the change** (a fix, a feature, a refactor): familiar from the public
  benches. But each session would need sorting by a person or a model, and 60 tasks split five ways
  resolve nothing. **Code split into bounded and hard now**: about 10 bounded tasks for a row.
- **A gate that fails on score**: it would catch a 20-point fall one time in eight at 20 tasks run
  once, and raise false alarms on tokens.
- **Step 2 on local models alone**: nothing sent to DeepSeek. But no machine serves one today, and
  a small local model fails most tasks in both arms. **No step 2**: each candidate would spend
  credits or quota.
- **The canary before step 2**: a verdict sooner, but credits or quota spent on versions step 2
  would refuse. **A canary against the last campaign's figures**: half the cost, but a pin moved by
  the gate has no campaign, and a vendor's change would pass for the version's.
- **The pin moved each week**: fresher versions, about twice the owner's time.
- **Claude's campaigns on the credits too**: the quota untouched, and the clearest reading of
  Anthropic's terms, but campaigns would wait on the credits. **Everything on the plan's quota**: the
  credits free for the loop at Stage 4, but the canaries taken from the owner's quota.
- **Spending the share in the last day before the weekly reset**: what would be lost anyway. The
  owner chose to keep the bench usable all week. **A share of 10 %**: the reference on Codex and
  Antigravity shrinks, and its resolution with it. **No Codex on the plan**: no reference on GPT.
- **Opus and Sonnet in Antigravity, on Google's quota**: another source of Claude, but more arms;
  the owner kept Claude in Claude Code.
- **The best score proposed, with no margin**: the owner would weigh every row. **A 5-point
  margin**: 250 to 350 tasks a kind.
- **OpenCode on a pinned local model as the reference until Stage 4**: a fixed reference sooner,
  but no machine serves one, and a weak model hides regressions.
- **The bench's keys asked of Pluto through a channel into the engine's sandbox**: the key never on
  a disk, but a new channel against ADR-0081's rule on sockets, and the key still in the engine's
  memory. **No key on the bench**: ADR-0072 intact, but no Claude canary on the credits and no
  DeepSeek in step 2.
- **Every manifest public now**: it would point Pluto's own developing agents, and future training,
  to the answers. **Everything private**: no one could check that the set was not changed after its
  results.
- **Terminal-Bench in Stage 2**: left for [`ideas.md`](../ideas.md) by
  [ADR-0083](0083-the-order-of-the-stages-from-stage-2.md).

## Consequences

- No task is chosen yet: building the sets, the review tasks and the check of each task fall to
  M2.3, which builds the runner. The owner's set grows only from the owner's delegated work; the
  history set offers few fair tasks after October.
- The delegate skill, the owner's file outside this repository, gains the hidden behaviour test,
  the exact answers of reading tasks and the task's kind in each brief; the change is prepared for
  the owner, uncommitted in the owner's configuration.
- The runner needs an outside test driver (cargo-nextest is the candidate), a mutation tool
  (cargo-mutants is the candidate), the plans' windows read before each run, the keys written into
  the engine's home, the decoys, the oracle runs, and each engine's endpoint setting; its new
  dependencies are asked of the owner then. M2.3 finds how each engine takes the DeepSeek key
  without an environment variable; one that takes it only from its environment skips DeepSeek in
  step 2.
- Antigravity's gate is, until the fake model speaks a Gemini-compatible wire, the contract tests
  and the canary.
- Step 2's local arm and the loop's reference wait for a machine that serves local models; until
  then step 2 runs on DeepSeek alone.
- [ADR-0034](0034-the-methods-mechanisms-native.md), [ADR-0072](0072-privacy-secrets-and-the-sandbox.md)
  and [ADR-0082](0082-what-the-bench-is-for.md) are superseded in part; the glossary, the trust
  map, the ROADMAP's open decision and the PLAN's M2.3 and M2.5 follow this ADR.
- Limits, stated: a routing row resolves about 10 to 12 points at best; the gate sees breakage, not
  a drift of a few points; ADR-0082's 5 % token bar is finer than the bench's ±7.5 %, so a rise is
  reported only beyond its interval; a seeded defect is not a real bug; web research and the lead's
  work are not graded; tasks from public repositories age into training data; a task's code can
  reach a sign-in or a bench key on real runs; the tasks' code goes to DeepSeek in step 2, their
  hidden tests never.

## Validation and reconsideration

- Checked at the time: the survey's figures from the saved briefs, the ledger and the repositories;
  the vendors' terms and prices from their pages; the noise and the gate's power by simulation and
  from published figures. Estimated, not measured: a task's cost and quota share on the owner's own
  tasks; a pilot of five tasks measures each before the first campaign.
- Scenarios: a version that breaks `-p`'s exit code (step 1 refuses it); a version that breaks the
  prompt cache on Anthropic's models (the cache share fails the canary; step 2, on DeepSeek, does
  not see it); a vendor that changes the model behind a name
  (the pinned arm breaks too, the pin holds); a stale toolchain in the bench (the oracle runs set
  tasks aside); credits spent mid-month (the canary waits, marked).
- A new decision would be proposed to the owner if a vendor forbids scripted use of a plan or of
  its included credits, if the shares cannot hold a campaign within about two months or the credits
  a month's canaries,
  if the owner's set grows by fewer than ten tasks a month, if the held-out and development sets
  disagree beyond their intervals, if the gate lets through a regression the owner meets in daily
  work, or if the owner's time on it passes about two hours a month (ADR-0082).
