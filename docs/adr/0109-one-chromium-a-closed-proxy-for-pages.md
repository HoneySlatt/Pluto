# 0109. One Chromium for pages and tabs, a closed proxy for the pages

- Status: Accepted
- Date: 2026-12-25

## Context

[ADR-0106](0106-agents-pages-reach-a-short-list-of-hosts.md) says what an agent's page may load, and
that this is enforced on requests and by a header. It leaves open how. The client draws agents'
pages, MCP apps and the owner's browser tabs with one headless Chromium, driven over DevTools
(`frozen/src/preview.rs`). Trials in a network namespace of their own, with every packet recorded,
on Chromium 159 and Brave on the same version, found what each means misses:

- `Fetch.continueResponse` accepts an added header and ignores it.
- DevTools' `Fetch` sees neither WebRTC, nor a preconnection, nor a page prepared in advance
  (speculation rules), nor what another process of the page asks: a frame of another site, a worker,
  a window it opens.
- The header sees neither a navigation, nor a new window, nor WebRTC (`webrtc 'block'` does nothing).

## Decision

**One Chromium stays, and each kind of page gets a browser context of its own, with a proxy that
leads nowhere.** Only the hosts the page may reach bypass it. What a check misses therefore finds no
way out. Above it:

- every request is held before it leaves, and refused unless the rule allows it;
- each document is read by the client and handed to the page with its policy header
  (`Fetch.fulfillRequest`); a page's way to elsewhere is answered "no content" (204), which leaves
  the page in place where a refusal would show an error;
- a tab's page goes to its address only once Chromium has answered every setting: sent along with
  them, the first document can load before they hold it;
- the page's other processes are held before they run (`Target.setAutoAttach`), under the same rule;
  a window it opens is refused everything, then closed;
- the throwaway profile forbids WebRTC beside the proxy and preparing pages, and a script removes
  WebRTC from the page;
- a link or a window is offered to the owner only within two seconds of their click or key, in a card
  that names the host and shows the whole address.

A document handed over this way counts as public for Chromium, which then refuses it the local
server's files (Local Network Access): the page's context alone is allowed them. A server reached
over plain HTTP on another machine is besides declared safe when the browser starts, so the browser
starts again when the owner changes server.

An MCP app that declares frames (`frameDomains`) has no closed proxy: those frames load what their
own site wants.

Chromium itself asks Google, each time it starts, for the updates of its parts and the accounts
signed in: two switches stop it (`--disable-component-update`, `--gaia-url`).

## Alternatives considered

- **A second Chromium for pages, with a closed proxy for all of it.** The simplest wall; about
  180 MB more, against 40 for a context
  ([measurements](../measurements.md#agents-pages-held)). Rejected for the memory.
- **The checks on requests and the header, without a proxy.** Rejected: WebRTC, preconnections and
  prepared pages went out in the trials.
- **A filtering proxy inside the client.** Rejected: a server to write and to keep running, for hosts
  that a bypass list names already.
- **A network namespace around the browser.** Rejected: Linux only, and it needs a process to carry
  what is allowed.

## Consequences

- The owner's browser tabs keep the whole internet, in the browser's default context.
- A document goes through the client, whole: a page of tens of megabytes is held in memory once.
- The rules rest on behaviours of Chromium that its documentation does not promise. The test below is
  what tells when one changes.

## Validation and reconsideration

`frozen/src/preview/reach_tests.rs` opens pages that try each way out in a real Chromium, with local
servers in place of the internet, and fails on any arrival outside the list; CI runs it. Reconsider
if a Chromium version lets one through, or for the client on uwui, whose web engine is another.
