# Design and Web

What is built on the two parts of Pluto that show web pages, and in which order. Why is in
[ADR-0107](adr/0107-the-essentials-of-design-and-web-before-uwui.md). The status is in the
[plan](PLAN.md).

- **Design**: design projects, their studio, and the pages agents publish in a conversation.
- **Web**: the browser in the right panel, which runs on the server, and the tools agents drive it
  with.

## What was found on 2026-12-25

On a server of its own with synthetic threads, the client at a scale of 1.5. The machine was busy
(load 15 to 40): the figures compare, they are not a reference.

| Fault | Proof |
|---|---|
| A page was drawn at two thirds of its size at scale 1.5 | Repaired the same day |
| Agents' pages reach the whole internet | An outside script ran ([ADR-0106](adr/0106-agents-pages-reach-a-short-list-of-hosts.md)) |
| The browser is slow, and blurred in motion | 13 to 14 frames a second scrolling, 125 to 145 ms from a click to its frame; half the definition, JPEG quality 50 |
| Letters reach a page without a `keydown`; Ctrl+B acts on Pluto | A page that shows its keys |
| Drop-down lists, file choosers and downloads do nothing | The server sends them, the client ignores them |
| Words typed in the address bar do nothing, though it says "Search" | `normalize_preview_url` refuses them |
| Tabs are lost when the server restarts | The client keeps a tab's id, not its address |
| The studio cuts a page wider than its panel | No zoom to fit |
| A published page scrolls inside 2,000 px | The server allows 20,000 |

**What bounds the browser's speed.** The server starts Chromium with `--disable-gpu` and draws at
twice the size, whatever the screen. Chromium alone, in the same conditions but for the change
named:

| In motion | Frames a second | Click to its frame |
|---|---|---|
| As T3 does: halved, no GPU | 16 to 18 | 74 to 117 ms |
| The same, with the GPU | 30 | 51 to 95 ms |
| Nearly whole, no GPU | 11 to 14 | 101 to 181 ms |
| Nearly whole, with the GPU | 24 to 29 | 44 to 100 ms |

Then a wait of 33 ms between frames caps it at 30 a second (`SCREENCAST_ACK_INTERVAL_MS`).

## Milestones

A session is one agent's work on one milestone; the sizes are rough.

### DW1 — The browser and the pages, in the client (2 sessions)

- **Delivers.** ADR-0106's rule on requests, WebRTC and windows; real key events, and Pluto's
  shortcuts kept out of a page that has the keyboard; lists, file choosers, downloads; a search from
  the address bar; tabs that come back by their address; pages at their full height; a wide page
  zoomed to fit; "Open in my browser" always in sight.
- **Touches.** `frozen/src/preview.rs`, `frozen/src/server_browser.rs`,
  `frozen/src/ui/{preview,server_browser,html_render,design,mcp_apps}.rs`,
  `frozen/crates/pluto-core/src/{html_render,mcp_app}.rs`, the saved tabs in `frozen/src/app.rs`.
- **Measured.** What leaves a page that tries each way out: nothing beyond the list. Frames and
  wake-ups at rest with a page and a browser tab open: 0.

### DW2 — The browser and the pages, on the server (1 to 2 sessions)

- **Starts with a trial**, on a quiet machine: the GPU for the server's Chromium, through the
  browser the Nix package names, and frames asked at the screen's scale. T3's code is patched only
  if the target needs it, and then in that one constant.
- **Delivers.** What the trial keeps; ADR-0106's rule where the server runs a page; the charter's
  and the tools' texts; the owner's profile shown, and cleared
  ([ADR-0108](adr/0108-one-browser-profile-for-the-owner.md)); for agents, one check of a page at
  three widths, with its errors, its overflows and captures at full definition, and local styles and
  scripts taken in as images are.
- **Touches.** The Nix package, `designCharter.ts`, `apps/server/src/htmlRender/`, the `html` tools,
  additions of Pluto's own.
- **Measured.** Scrolling at 30 frames a second or more, a click to its frame in 60 ms or less, at
  the panel's full definition, on the owner's machine; the memory of the server with a tab open, and
  five minutes after the last one closed.
- **Where it stands.** Built on the server's branch `dw2-browser-and-pages`, which waits for A3; the
  client's part is in this repository, and works with a server that has not that branch. Its figures
  are in the [measurements](measurements.md#the-servers-browser-on-the-graphics-card), what differs
  from T3's in the server's `PLUTO.md`.
- **After A3**, in the server's worktree of `pluto-0.1.17`: `git merge dw2-browser-and-pages`, then
  `apps/server/src/provider/agentContextBudget.json` set to what its test measures if both sides
  changed a tool's text, a Chromium named for the tests (`T3CODE_TEST_HEADLESS_SHELL`), step 4 of `PLUTO.md`'s *Taking T3's next release*, a build of the Nix
  package, and `git push backup pluto-0.1.17`. The owner's server gets it at the next switch of the
  NixOS configuration. No migration of the database comes with it. Going back is the package before
  it.

### DW3 — Versions, comments, export, the list of designs (2 sessions)

- **Versions** are the hidden Git references the server already keeps after each turn. Two are shown
  side by side or under a slider, each with its own images and styles. Restoring writes the old
  files as a new version: nothing is deleted, and the conversation is not rewound.
- **Comments** gather on elements or regions and leave in one message. Each keeps its element, its
  text and a crop, and says whether it is to send, sent, or lost its element. They are kept on the
  server, outside the design's folder, where an agent could change them.
- **Export**: one HTML file, PDF, picture, ZIP.
- **The list of designs**: each with a picture and its date.
- **Measured.** Two versions shown within 300 ms; no comment lost over a restart, a new version and a
  change of width.

### DW4 — Three directions (1 session)

- One agent, one request, three named directions; stills side by side at the same width, one page
  live at a time; one kept, the others still found.
- **Measured.** Nothing drawn and nothing waking with the stills on screen.

## What waits for uwui

- The board of proposals by several agents. Each needs a folder, a Git repository and a thread of its
  own, as "New design" makes: tasks delegated in one folder would mix their versions.
- "Build it": a mock-up opens a thread in a code project, then is compared with what was built.
- A project's colours, fonts and components read into its `DESIGN.md`; OpenDesign's catalog.
- Text and styles edited on the page, without a turn.
- Beyond 30 frames a second: the web component of
  [ADR-0098](adr/0098-the-heavy-components-are-plutos-own-on-uwui.md), for pages on the client.
