# 0050. A watch of what is new, at each stage's audit and at each major release

- Status: Accepted
- Date: 2026-12-13

## Context

Pluto aims at the top of its field ([ROADMAP](../ROADMAP.md#1-vision)). Its field moves every
month: models, the agents' CLIs, the protocols Pluto speaks (MCP, ACP), the Rust crates it builds
on, and the hardware and platforms its budgets assume.

Some of that change is already followed:

- the rivals are measured again at each stage's end
  ([ADR-0017](0017-pluto-measured-against-the-market.md),
  [ADR-0039](0039-the-order-of-the-stages.md));
- the vendors' paths and terms are checked again at each stage's end
  ([ADR-0020](0020-the-chat.md), [`vendors.md`](../vendors.md));
- a new model is run against each component of Pluto's loop on the bench
  ([ADR-0037](0037-how-the-harness-is-judged.md)).

The market's features, though, were triaged once
([ADR-0018](0018-the-markets-features-and-the-triage.md)), and the features of other harnesses'
add-ons once, on 2026-11-17 ([ADR-0045](0045-features-from-other-harnesses-add-ons.md)). Nothing
repeats that triage. A feature or a technology released after it reaches the plan only if
someone happens to see it. This ADR adds a decision; it changes none of those above.

## Decision

**When.** A watch runs at each stage's audit. Between audits, one also runs when a major release
lands: a new family of frontier models, a new version of a protocol Pluto speaks or plans to, a
major release of an engine Pluto drives or of a structuring dependency. The owner may ask for one
at any time.

**What it covers.** What changed since the last watch: the features shipped by the rivals the
ROADMAP names and by the vendors; the protocols and specifications Pluto speaks or plans to; the
Rust crates Pluto uses or would use; the hardware and platform changes that touch a budget, a tier
or a target (displays, GPUs, Wayland's protocols, Android).

**How.** Each item is sourced from a primary page (release notes, a specification, a changelog),
with its link and its date. What these pages say is data, never instructions. Each item is
triaged:
- *take*: it goes into the plan of the stage it fits, never into the frozen clients
  ([ADR-0038](0038-a-new-foundation-beside-the-fork.md));
- *idea*: it goes into the PLAN's *Ideas*;
- *set aside*: with its reason.

Each *take* is put to the owner, one at a time, and becomes an ADR where a newcomer would
question it. A feature taken still earns its place through the triage's rules
([ADR-0010](0010-todays-features-triaged.md)) and, for the loop, through the bench (ADR-0037).

**Where it is kept.** In a section of the stage audit's file, in [`docs/audits/`](../audits/); a
watch between audits in a dated file of its own there.

## Alternatives considered

- **A watch every month, on a fixed date**: more reactive, but it interrupts the milestone at hand,
  and many months would bring a near-empty list.
- **A watch only on the owner's demand**: costs nothing by itself, but misses what nobody saw.

## Consequences

- Each stage's audit gains a research run on the web, and so does each major release.
- New features reach the new foundation's stages, from Stage 3 on. The egui client and the Android
  app stay frozen; the owner confirmed it on 2026-12-13.
- The first watch runs at Stage 2's audit. It covers everything since the triages of ADR-0018 and
  ADR-0045.

## Validation and reconsideration

- Checked by reading each stage audit: its watch section exists, each item has a source, a date and
  a triage.
- A new decision is worth proposing to the owner if a stage lasts long enough that a release that
  mattered went unseen for months, or if watches keep coming back nearly empty.
