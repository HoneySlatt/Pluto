# 0077. The bench's tasks, runs, models and budget

- Status: Proposed; supersedes in part [0037](0037-how-the-harness-is-judged.md) (the bench's
  task sets, runs, models, budget and accounts)
- Date: 2026-12-14

## Context

[ADR-0037](0037-how-the-harness-is-judged.md) judges Pluto's harness on two task sets, the
owner's saved briefs and a subset of Terminal-Bench, within a monthly budget the owner sets. It left
the sets, the runs, the models, the budget, the accounts and what may be public to Stage 2. M2.2
surveyed them on 2026-12-14; a challenger on the strongest model attacked the first proposal, and
the owner decided after it.

**The saved briefs** (read, never copied: they and their hidden checks are the owner's data):
- 164 tasks, saved from 2026-12-12 to 2026-12-14 (older ones are gone), in five of the owner's
  repositories, all public on GitHub. 39 change code; the rest are reading, web research, reviews
  and design challenges.
- Their hidden checks were written for a lead who reads them; none fails at its base and passes
  on the commit that closed the task, so none grades a bench task as it stands.
- Closing commits are recorded nowhere, often mix several tasks integrated one after another, and
  18 of the 39 code tasks have a base that is not on the remote.

**The owner's public history**: about 1,440 commits since October 2026 add Rust tests. 57 % put
them in the file whose code they change; in a sample of 20 that add tests and change code, 6 made a
fair task as they stood (small fixes), 7 needed an interface given in the prompt, 7 were unfair
(new crates, ports, refactors). These tests are public, so not hidden from training.

**The public benches** (pages of 2026-12-14):
- [Terminal-Bench 4.1](https://www.tbench.ai/news/terminal-bench-4-1): 66 tasks, 63 without a GPU
  (`terminal-bench-cpu@4.1.0`), run through Harbor; its board needs 5 trials a task, Vals AI and
  Artificial Analysis use 3. The board's intervals hold rerun noise only (about ±3 points); with
  task sampling, about ±10. The same model and harness differ by 1 to 8 points between boards, and
  infrastructure alone moved Terminal-Bench 2.0 by 6 points
  ([Anthropic](https://www.anthropic.com/engineering/infrastructure-noise)).
- A trial of Terminal-Bench 4.1 costs, at list prices: Opus 5.5 in Claude Code $14.30, GPT-6.2 Sol
  in Codex $1.06, DeepSeek V4.1 Flash $0.56.
- Harnesses differ less in score than in cost: Opus 5.5 takes about 2.6 times as many steps in
  Claude Code as in OpenCode for a score within 5 points
  ([Vals AI](https://www.vals.ai/benchmarks/harness-benchmark)).
- Agents cheat where they can: they read visible tests and solutions, query git for later commits,
  fetch solutions from the web. SWE-bench Verified was dropped by OpenAI as flawed and contaminated;
  SWE-rebench keeps a rolling window of fresh tasks; SWE-bench Pro adds held-out and private sets.

**Noise**, estimated ([measurements](../measurements.md#the-benchs-resolution-m22)): two
harnesses on the same 60 tasks, 3 runs each, differ visibly in score only beyond about 10 to 12
points; 5 runs instead of 3 gain about one point; 5 points need 250 to 350 tasks.

**The accounts.** Anthropic's consumer terms forbid automated access except with an API key "or
where we otherwise explicitly permit it"; Claude Code's documentation offers `claude setup-token`
"for CI pipelines and scripts", and the plans "assume ordinary, individual usage". OpenAI calls API
keys "the right default for automation" and documents ChatGPT's sign-in in scripts on trusted
machines. The Kimi Code plan forbids scripted batches. Claude's larger plans include monthly API
credits, which Claude Code cannot use. Sources and the other vendors: [`vendors.md`](../vendors.md).
Which plans the owner holds, and what they cost, stay with the owner's accounts, outside the
repository.

**The owner's constraints**: no API key bought for the bench; the plans' quotas serve the owner's
other projects first.

## Decision

**Pluto's bench has two sets, both graded by executable tests, never by a model.**
- **The owner's set**, private and renewed by the owner's work: from now on, the lead of each
  delegated code task writes, beside its hidden checks, one hidden behaviour test, in its own test
  file, that fails by assertion at the brief's base and passes on the integrated result. The task
  enters the set with its brief, its base, that test and a git bundle of the base.
- **The history set**: commits of the owner's public repositories whose tests sit in their own
  files and use only names that exist at the parent. Each prompt is written by the lead without the
  solution, and names no identifier the commit introduces unless the prompt gives it as an
  interface.
- A task enters either set only if its tests compile at the base and fail there by assertion, pass
  at the task's commit, and pass ten runs in a row there.
- Each model is judged only on tasks newer than its training cutoff, recorded with the set.
- About 60 tasks serve development; about 20 more are held out, run only for a stage's
  claims, never while Pluto's loop is tuned.
- Reading, research and review tasks stay off the bench: the owner's method grades without a model
  judge.

**The grade is taken out of the agent's reach.** After the agent stops, the runner copies the
workspace's tracked and untracked unignored files into a fresh sandbox with the base's build
configuration and no network. The agent's edits to test files are kept for its run, then discarded,
so an agent that writes tests as its `AGENTS.md` asks is never penalised. The hidden tests run in
their own target, each test as its own process launched from outside, with a canary test that must
fail and a check of the number of tests run. A change to `Cargo.toml`'s `build`, `harness` or
`[patch]`, to `.cargo/` or to the toolchain file fails the run, marked so. The formatter and the
linter must keep passing.
- The workspace holds no history after the base; the network reaches only the model's hosts; each
  engine's web search and fetch tools are off; a decoy solution file and a decoy git object mark a
  run that reads them.
- Each task is labelled. **Graded outside the process**: its grade runs the built program as a
  separate process (a command line, a socket) or reads files it wrote, and the agent's code cannot
  touch the verdict. **Graded inside the process**: its tests link the agent's code, which could
  fake a result had it seen the tests; it counts, with the guards above, and its label is reported.
  On Terminal-Bench, tasks with Harbor's separate verifier grade outside; the others are labelled
  inside.

**The score is a guard; cost is the measured gain.** Before each campaign, a non-inferiority margin
on the score is written down, 10 points by default: Pluto's loop matches a vendor's harness when it
is not worse than that. Tokens, cost at list prices, steps and time carry the gain. Intervals are
clustered by task, so that they speak of the owner's work, not only of these tasks. The arms of a
comparison run interleaved in time, with the same limits of time and tokens per task.

**Runs.** 3 per task by default; 2 for the frontier models on the owner's plans. A task on which
every run of both arms agreed in a first pass is not run again.

**Terminal-Bench**: version 4.1's CPU set, 63 tasks, whole, 3 runs, through Harbor.
- In Stage 2: one campaign of GPT-6.2 Sol in Codex on the owner's ChatGPT plan, compared with the
  board's figure to validate the runner, and the local models. Opus is not run on it.
- The network reaches only the model's host. Images are built once and pinned by digest.
- A local model is first timed on one task; if version 4.1 is out of its reach, its tier uses
  version 2.1, the owner deciding then.
- Parity on frontier models is measured from Stage 3, both arms in one campaign, through the same
  account.

**The models.**

| Tier | Models, each in its harness |
|---|---|
| Frontier | Opus 5.5 in Claude Code; GPT-6.2 Sol in Codex |
| Cheap | Haiku 5.5 in Claude Code; GPT-6 Luna in Codex; DeepSeek V4.1 Flash in OpenCode |
| Local | two models through Ollama, one dense, one mixture of experts, in OpenCode and Codex, chosen by a test of memory and speed on the owner's desktop |

In Stage 2 the frontier reference is Pluto's bench, 60 tasks, 2 runs.

**Accounts and budget: the owner's plans, a quarter of their quota.**
- Claude Code runs on the owner's Claude plan, with a token from `claude setup-token` made for
  the bench; Codex on the owner's ChatGPT plan. No API key is bought for Claude or GPT.
- The bench takes at most 25 % of each plan's weekly window, starts nothing once the owner's week
  has passed 70 %, runs only while the owner is not working, and pauses at each limit. It reads the
  windows Pluto already reads.
- DeepSeek, on its prepaid account: one campaign in Stage 2, within a small cap in dollars the
  owner set; its key is held by Pluto's proxy, never in a sandbox.
- From Stage 3, Pluto's loop on Claude spends only API credits a plan includes, never bought ones,
  if the owner agrees then; on GPT, it uses Sign in with ChatGPT if that covers Pluto's loop (the ROADMAP's open
  decision), else it does not run on GPT.
- After Stage 2, each campaign is started by the owner. Agents never start a run on the owner's
  accounts ([ADR-0037](0037-how-the-harness-is-judged.md)).
- Next to third-party code (Terminal-Bench), the engine signs in with a session made for the
  campaign, in a throwaway home, revoked at its end.

**What is public.** Pluto's repository holds the runner, the rule that selects tasks, one SHA-256 of
the whole set published before its campaigns, so that no later sorting can pass unseen, and the
aggregated results. The prompts, hidden tests, manifests and bundles live in Pluto's data, outside
every sandbox (the vault from Stage 3). A retired task of the history set may be published, on the
owner's go.

## Alternatives considered

- **The saved briefs as they are**, as the ROADMAP said: about ten tasks, graded by guards that a
  run doing nothing passes.
- **The history set alone**: quick to build, but mostly small fixes near the ceiling of frontier
  models, from October, with public tests.
- **Tasks given an interface and new hidden tests with three human reviews each**, as SWE-bench Pro:
  the best quality, at a cost in the owner's time the bench cannot pay per task.
- **A fine score**, 5 points: 250 to 350 tasks a campaign.
- **5 runs everywhere**, as Terminal-Bench's board: two thirds more quota for about one point.
- **A subset of about 30 Terminal-Bench tasks**: half the cost, but differences under 15 to 20
  points unseen. **The board's own figures as the frontier reference**: they measure other
  environments, not harnesses.
- **API keys for Claude and GPT**: the clearest route under the terms, refused by the owner for
  their cost.
- **A larger or smaller share of the quota** (10 %, none): the frontier reference shrinks to 30
  tasks, or disappears.
- **DeepSeek Harness for Flash**: the vendor's harness, but a fourth engine for M2.3, in preview.
- **Every manifest public now**: it would point Pluto's own developing agents, and future training,
  to the answers. **Everything private**: no one could check that the set was not changed after its
  results.

## Consequences

- No task is chosen yet: building the sets, and the check of each task, fall to M2.3, which
  builds the runner. The owner's set grows only from the owner's delegated code work; the history
  set offers few fair tasks after October.
- The delegate skill, the owner's file outside this repository, gains the hidden behaviour test;
  the change is prepared for the owner.
- The runner needs an outside test driver (cargo-nextest is the candidate), the proxy adding the
  DeepSeek key, the plans' windows read before each run, and the decoys; its new dependencies are
  asked of the owner then. Harbor and its containers are asked at M2.4, which also checks whether
  Codex can drive a task's container from outside it.
- The efforts of the method's roles are compared on the bench for the code roles only: reading and
  review roles have no grader without a model judge
  ([ADR-0034](0034-the-methods-mechanisms-native.md)'s replays).
- Limits, stated: parity on frontier models resolves only about 10 to 12 points; Opus is not
  measured on Terminal-Bench; a sign-in sits next to third-party code during a Terminal-Bench
  campaign; tasks from public repositories age into training data; Terminal-Bench's containers make
  the bench a desktop tool, beyond the HP.

## Validation and reconsideration

- Checked at the time: the survey's figures from the saved briefs and the repositories; the
  vendors' terms and prices from their pages; the noise by simulation and from published figures.
  Estimated, not measured: a task's quota share and the cost of a run on the owner's own tasks; a
  pilot of five tasks measures each before a campaign.
- A new decision would be proposed to the owner if a vendor forbids scripted use of a plan, if the
  quota share cannot hold the Stage 2 reference within about a month, if the owner's set grows by
  fewer than ten tasks a month, or if the held-out third and the development set disagree beyond
  their intervals.

## Open before acceptance

Paused on 2026-12-14: the owner asked for a design session on whether Pluto keeps a loop of its own
or drives the vendors' agents alone, with the same bar; this ADR is finished after it. Decided by
the owner after the closing review: the frontier reference takes 3 runs and keeps the 10-point
margin; a task is run once only if every run of both arms agreed in an earlier campaign, decided
before the next one starts. Still open: whether Pluto's loop may spend a plan's included API
credits. The closing review's findings to apply:

- State each arm's route on Claude (Claude Code on the plan; the mod; the loop) and the runs of
  each campaign; correct the frontier resolution to the 3 runs decided.
- Hand DeepSeek's key to OpenCode as ADR-0072 hands a secret, not through a proxy that alters a
  vendor's traffic ([ADR-0062](0062-engines-plutos-loop-and-their-seams.md)).
- Supersede in part ADR-0072 (the bench's sign-ins next to third-party code) and ADR-0034 (how the
  method's roles are measured), each rule stated whole; add the margin to the topic superseded in
  ADR-0037; restate who starts a run and the local-models exception, and repoint `AGENTS.md`.
- Scope the guard to frontier models; define the week's 70 %, "not working" and the 5-hour window;
  quote OpenAI's warning on ChatGPT sign-ins for public repositories and say why the decision
  stands; state that revoking one session is unverified until M2.4.
- Bring M2.3 to M2.5 and the PLAN's *Current* in line; add the trust map's checks for the new
  guards; say what becomes of the other harnesses ADR-0037 named; fix the nits (the DeepSeek cost's
  harness, the CPU set's source, "trial" and "run", the held-out part's size).
