# 0127. Images are drawn through the agents' plans, a key is only an option

- Status: Accepted; supersedes in part [0020](0020-the-chat.md) (how images are generated)
- Date: 2026-12-26

## Context

[ADR-0020](0020-the-chat.md) has images made "through each vendor's permitted path". The Library, where the
owner asks for a prototype, a document or an image, needs to know which one. The owner pays plans whose
agents draw, and does not want a key to be required.

Codex already draws for a chat on any model. Others report the same of Antigravity (Nano Banana) and Grok
Build (Grok Imagine), on their plans. Kimi Code's documentation shows no such tool.

## Decision

**An image is drawn by an agent the owner is signed in to, on its plan**, whatever the model of the
conversation: GPT Image through Codex, Nano Banana through Antigravity, Grok Imagine through Grok Build.

**Pluto offers what an agent declares.** An agent without the tool is not listed; one that gains it appears.

**A key is an option, never asked for.** When the plan is chosen, no key reaches the agent: some programs switch
to paid use as soon as they find one.

**The image says who drew it**, and a plan's limit is said as it is, with the other routes that are left.

A local model stays possible, as in ADR-0020; so does an image changed by region, versions kept.

## Alternatives considered

- **Keys only**, the documented way for a program: a bill for each image, beside plans already paid.
- **One vendor**: simpler, and nothing left once its limit is reached.
- **The vendors' web sites driven by a browser**: against their terms and
  [ADR-0020](0020-the-chat.md).

## Consequences

- Images count in the same limits as the owner's work with that agent.
- The size and quality are what the agent's tool allows, less than the vendor's interface for programs.

## Validation and reconsideration

Only Codex's path is in use. The two others were read in third parties' pages on 2026-12-26 and not tried: each
is tried once, with the owner's go, and its terms read, before it is listed. Reconsider if a vendor closes its
plan to it.
