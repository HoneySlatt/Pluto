# 0082. What the bench is for: the vendors' versions gated, the engines chosen, the loop measured

- Status: Superseded by [0087](0087-pluto-follows-t3-code-with-its-own-client.md); supersedes [0037](0037-how-the-harness-is-judged.md); superseded in part by
  [0077](0077-the-benchs-tasks-runs-models-and-budget.md) (the feature flags of the bench's engines;
  how the canary's key reaches Claude Code; how the routing table counts cost)
- Date: 2026-12-14

## Context

[ADR-0037](0037-how-the-harness-is-judged.md) judged Pluto's loop against the vendors' harnesses:
on frontier models, within the error margin for fewer tokens; on local and cheap models, a measured
lead; on the owner's saved briefs and a subset of Terminal-Bench, within a monthly budget the owner
sets. [ADR-0079](0079-pluto-drives-the-vendors-agents-first.md) now drives the vendors' agents
first, and keeps Pluto's loop small and second. The bench must now answer other questions.

Facts behind this decision, from the vendors' pages and the boards of 2026-12-14
([`vendors.md`](../vendors.md)) and M2.2's survey (branch `m2.2-bench-tasks`):
- Vendors ship regressions their own evaluations miss at first (Anthropic's postmortem, quoted in
  ADR-0037). Claude Code, Codex and Antigravity shipped 93 releases in 60 days; Claude Code changed
  the behaviour of `-p` several times in that period.
- Claude Code, Codex and OpenCode take a model endpoint of the user's choice (an LLM gateway, a
  custom provider, Ollama), so a new version can run on the fake model and on local models without
  touching a plan. Antigravity's CLI takes custom models in its settings and a custom
  Gemini-compatible endpoint; whether the fake model or Ollama can serve it is not yet known.
- Some Claude plans include monthly API credits that cover `claude -p` run with an API key from the
  linked Console organisation, and not interactive Claude Code.
- On frontier models the harness moves the score by 2 to 5 points and the cost by up to about 2.4
  times;
  on cheap models the score by 9 to 11 points. Two arms on about 60 tasks, 3 runs each, differ
  visibly only beyond about 10 to 12 points (M2.2's estimate).
- Claude Code fetches feature flags that a throwaway home lacks, so a bench home and the owner's
  differ unless the bench keeps them ([ADR-0081](0081-the-engines-sandboxes-and-what-leaves-the-machine.md)).

## Decision

The owner's decision of 2026-12-14.

**The bench serves four roles, in this order.**

1. **The gate.** No new version of an engine, and no change to Pluto's loop, a model's profile or
   an addition of Pluto's, reaches the owner's work before it passes, in this order:
   - the contract tests on recorded sessions, in CI, with no account
     ([ADR-0075](0075-plutos-nix-packages-and-the-engines-clis.md));
   - the owner's tasks replayed on local or cheap models, wherever the engine takes a chosen
     endpoint;
   - a small canary, a few of the owner's tasks on a frontier model, started by the owner. For
     Claude Code it is paid from the API credits a plan includes, where it includes them, through
     `claude -p` with a key of the linked Console, handed to Claude Code by its `apiKeyHelper` from
     the vault, never in an environment variable; never from the plan's quota unless the owner
     chooses. For the others, from the plan, within the share of its quota the bench may take.

   A version that fails stays out, and the pin holds.
2. **The engines chosen.** For each kind of the owner's work, which engine, model and additions of
   Pluto's (what Pluto loads, its tools, its prompt additions, the mod's pieces) give the best
   score for the least quota. The result is the routing table: for each kind of work, the engine
   and model Pluto proposes by default, which the owner validates.
3. **Pluto's loop measured.** It is the bench's fixed reference, so that a change in a vendor's
   engine is told apart from the bench's own drift. The bench measures the Claude gateway against
   Claude Code as shipped on the same plan, sets the switch's defaults, and supplies the figures of
   the loop's growth rules ([ADR-0079](0079-pluto-drives-the-vendors-agents-first.md)).
4. **The owner's daily sessions as figures.** The logs give tokens, costs and quota spent per
   engine and kind of work. They never grade the work; they show where the quota goes, and weigh
   the bench's kinds of work.

**What holds from ADR-0037.**
- Tasks are graded by executable checks the agent never saw, run out of its reach, never by a
  model.
- Every result carries its confidence interval; the bench's environment is fixed and recorded, as
  part of what is measured.
- Within a monthly budget the owner sets. Runs on the owner's accounts are the owner's alone to
  start. Agents run local models through Ollama by hand during a milestone, never in CI.
- Kimi's, Alibaba's and Z.ai's plans never run on the bench
  ([ADR-0079](0079-pluto-drives-the-vendors-agents-first.md)).

**The bar on a vendor's engine**: with Pluto's additions, it is not worse than the same engine
alone beyond the bench's margin, and spends at most 5 % more tokens on the same task, aiming fewer
([ADR-0017](0017-pluto-measured-against-the-market.md)'s token budget). An addition is kept only
while it shows a gain.

**Engines as the owner runs them.** On real models, a bench home keeps the feature flags its vendor
fetched for the pinned version, so that the bench measures the engine the owner runs; on the fake
model it has none, and the figure says so.

**Measured against** Claude Code, Codex, Antigravity, OpenCode, Mistral Vibe, Grok Build, Kimi Code,
Qwen Code and DeepSeek Harness, each as its vendor ships it, and Pluto's loop; the public boards
(Vals AI, Artificial Analysis, Terminal-Bench) as outside references.

## Alternatives considered

- **ADR-0037 kept**: the loop's parity with the vendors as the bench's aim. But the loop no longer
  carries the main work, and parity on Claude would spend credits on a comparison the owner's work
  does not need first.
- **The gate alone, for now**: the least to build. But the routing table and the loop's figures
  would wait for a later stage, and the switch would have no default.
- **The frontier canaries on the plans' quotas**: no API key at all. But a plan's included credits
  cost nothing more and spare the quota the work needs.
- **Terminal-Bench's subset in Stage 2**: a public reference for the runner. But it costs quota and
  answers neither the gate nor the routing; it moves to the ideas
  ([ADR-0083](0083-the-order-of-the-stages-from-stage-2.md)).

## Consequences

- M2.2 resumes on these roles; ADR-0077's draft, on the branch `m2.2-bench-tasks`, is rewritten on
  them before it is put to the owner again.
- M2.5's figures become the gate's baseline and the first routing table, on the engines as shipped.
- The runner of M2.3 drives each engine headless on the fake model, local models and the owner's
  plans; M2.3 finds whether Antigravity's custom endpoint can reach the fake model or Ollama.
- The gate costs the owner's time: recordings for a contract test, and the canaries. Its cost is
  measured in Stage 3 and reported.
- The ROADMAP's rows on the harness and on tokens follow this ADR.

## Validation and reconsideration

Reviewed reasoning; the noise from M2.2's estimate; the vendors' pages of 2026-12-14. The gate's
first check: a version known to have broken `-p` (a changed exit code) is refused by the contract
tests (Stage 3).

A new decision would be proposed to the owner if the gate lets through a regression the owner meets
in daily work, if its cost in the owner's time passes about two hours a month, or if the routing
table and the daily figures disagree beyond their intervals.
