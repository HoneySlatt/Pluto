# 0051. Agents' pages and MCP apps under a default-deny Content-Security-Policy

- Status: Accepted; superseded in part by [0073](0073-permissions-approvals-and-provenance.md)
  (an MCP app's origins in an exposed session) and by
  [0106](0106-agents-pages-reach-a-short-list-of-hosts.md) (an agent's page reaches nothing outside
  itself)
- Date: 2026-12-13

## Context

The egui client shows two kinds of web content an agent hands it, in its headless preview browser
(`src/preview.rs`): a page an agent publishes with `html_render`, in the thread and on the Design
surface, and an MCP app, a tool call's `ui://` document framed by a host page. Stage 1's audit
found both loaded with no Content-Security-Policy, so a page could reach any server, and the
owner decided on 2026-11-18 on a default-deny policy for both, in M1.7
([audit](../audits/2026-11-18-stage-1.md#decisions)). The MCP Apps specification of 2026-01-26
lets an app declare, in `_meta.ui.csp`, the origins it needs for each use, and asks the host to
allow those and nothing more. Pluto's rule on what loads without a click (ADR-0022) leaves an
image of an answer's sources free and everything else to a click.

## Decision

**Each document a render tab loads gets a Content-Security-Policy header on its way in**, through
DevTools' `Fetch` domain at the response stage. A policy the document sent itself stays, so it can
only narrow Pluto's.

**An agent's page reaches nothing outside itself:** its own document, its inline scripts and
styles, `data:` images, fonts and media; no network, no frames, no forms
(`html_render::PAGE_POLICY`). A page that loads a script or a style from a CDN shows without it.
This was the owner's choice, of three put to them during M1.7; the two others were not recorded,
and the owner no longer recalls them.

**An MCP app reaches only the origins its `_meta.ui.csp` declares**, each for the use declared, as
the specification requires (`mcp_app::content_security_policy`); with nothing declared, no network.
A declared value that is no plain origin (a keyword, a wildcard alone, a path, a host without a
dot) is dropped, so a declaration never widens the policy beyond named origins. The Pluto server is
no origin an app declared, so it is not allowed either, unlike the `'self'` of the specification's
example.

**The page that frames an app runs its relay script and the app's frame alone.**

## Alternatives considered

This record weighs these, the owner's two other options being lost:

- **A page may load from well-known CDNs**: more pages would show whole, but every page could then
  reach servers the owner never chose, and tell them it was opened.
- **No policy, as before**: every page and app shows as its author meant, and any of them can send
  what it shows anywhere.

## Consequences

- An agent writing a page for Pluto inlines its code and styles; one that relies on a CDN shows
  unstyled or without its scripts.
- What CSP cannot do stays as debt, with the egui client ([`debt.md`](../debt.md)): a page may
  still navigate itself or open a window to a URL that carries data out; the client neither warns
  when an app declares external origins nor offers a click to load a page's external content; the
  injection has no automated test, only M1.7's check in a real browser; an app's policy sets no
  `form-action`.
- The client on uwui, at Stage 5, sets its own policy for its web view; this decision is its
  starting point.

## Validation and reconsideration

Checked once in a real browser with a probe page (M1.7): without the policy, a spy server saw an
image, a script and a fetch; under it, nothing, while inline code ran and an app reached the one
origin it declared. Pages agents publish that the owner needs whole, and that this policy breaks,
would justify proposing a click to load their external content, as ADR-0022 does for images.
