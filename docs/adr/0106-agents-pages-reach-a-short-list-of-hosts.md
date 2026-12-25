# 0106. Agents' pages reach a short list of hosts

- Status: Accepted; supersedes in part
  [0051](0051-agents-pages-and-mcp-apps-under-a-default-deny-policy.md) (an agent's page reaches
  nothing outside itself)
- Date: 2026-12-25

## Context

ADR-0051 gives an agent's page no network. On 2026-12-25 two facts were found.

- **The policy does not hold.** The client adds it as a header through DevTools'
  `Fetch.continueResponse`, which Chromium 159 accepts and ignores: an outside script ran, in a
  trial and in the client. A page therefore reaches the whole internet. The server, which runs a
  page once to measure it, leaves it the internet too.
- **Enforced as written, it breaks pages the server asks for.** The design charter advises CDN
  scripts and asks some projects for an `index.html` of frames; the tools tell agents that remote
  addresses load.

A page can be written by an agent that read a hostile text. What it shows may be private.

## Decision

**An agent's page may load scripts, styles and fonts from a short list of hosts, and nothing else
from outside.** The list is the one Claude's artifacts use:

- libraries: `cdnjs.cloudflare.com`, `cdn.jsdelivr.net`, `cdn.tailwindcss.com`,
  `code.jquery.com`, `unpkg.com`, `cdn.plot.ly`;
- fonts: `fonts.googleapis.com`, `fonts.gstatic.com`.

`fetch`, WebSocket, WebRTC, forms and outside images stay refused. A link or a new window shows its
address before it opens.

**It is enforced on requests**, which are refused before they leave, and by the header, which a
refused request does not replace: WebRTC and a window opened by a click pass beside `Fetch`. The
server applies the same rule when it runs a page.

**A design's page may frame the pages of its own project.**

An MCP app's policy stays ADR-0051's; its enforcement is repaired the same way.

## Alternatives considered

- **Pluto ships the libraries and fonts, and cuts everything else.** Recommended: nothing leaves,
  and pages work offline; a library outside the list would be missing. The owner chose the list of
  hosts, told of the leak it leaves.
- **The internet open, with a blocker of ads and trackers.** Rejected: a blocker knows public lists,
  and a hostile page sends to a host on none of them.
- **ADR-0051 as written.** Rejected: it breaks charts, web fonts and frames that agents use.

## Consequences

- **A leak remains, and the owner knows it.** The address a page asks for can carry what it shows,
  and the hosts of npm packages serve anyone's.
- Each host of the list learns that a page was opened, and from which address.
- A page that needs a library does not show whole offline.
- The charter and the tools' descriptions say what a page may load.

## Validation and reconsideration

A test in a real Chromium, on both sides, opens a page that tries each way out (script, image,
`fetch`, WebSocket, WebRTC, form, frame, window, navigation) and counts what leaves: only the listed
hosts' scripts, styles and fonts. Reconsider if a page is caught sending data through a listed host,
or if the owner wants pages offline: shipping the libraries is then the way.
