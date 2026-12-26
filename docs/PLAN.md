# Plan

What is being worked on now: the milestones of the current stage, their status, how each one is
checked. Direction beyond this stage is in [`ROADMAP.md`](ROADMAP.md); decisions are in
[`adr/`](adr/README.md); the stages done are in [`history.md`](history.md); the known debt is in
[`debt.md`](debt.md). A *stage* is a step of the roadmap; a *milestone* is a small, verifiable step
of a stage.

Every milestone ends with the definition of done in [`AGENTS.md`](../AGENTS.md#definition-of-done).

## Current

- **On 2026-12-24 the owner changed Pluto's direction**: it follows T3 Code's server, with a thin
  layer of additions, and keeps its own client
  ([ADR-0087](adr/0087-pluto-follows-t3-code-with-its-own-client.md)). The harness of 2026-11-15
  is archived under the tag `archive/new-foundation-2026-12-24`.
- **Stage A runs.** The server is moved onto T3 v0.1.17 in a worktree of its own,
  `~/Projects/pluto-server-next`, branch `pluto-0.1.17`. The owner's live server stays on the old
  fork until A3. Both branches have a private copy on GitHub, pushed after each change (the
  server's `PLUTO.md`).
- The egui client is worked on again: repairs first (A2). T3's missing features, Stage B of the
  [roadmap](ROADMAP.md), are already being added alongside, by several agents at once. That stage
  ends when no row of the inventory waits, BT1, CH1 to CH5 and DW1 to DW4 are done, and PH1 to PH5 are done or given to uwui, then its audit.
- **Design and Web are planned**, by a design session of 2026-12-25: their essentials are built in
  this client before uwui, beside Stage B's lots
  ([ADR-0107](adr/0107-the-essentials-of-design-and-web-before-uwui.md)). The milestones DW1 to DW4
  are described in [Design and Web](design-and-web.md). DW1 is done. DW2 is built: the client's part
  is on `main`; the server's waits for A3 on its branch `dw2-browser-and-pages`.
- **The chat's foundations are planned**, by a design session of 2026-12-26: built before uwui
  ([ADR-0114](adr/0114-the-chats-foundations-before-uwui.md)), in the milestones CH1 to CH5 of
  [The chat](chat.md).
- **The order, decided by the owner**: CH1 and PH1, done; the end of A1 and A2; A3; BT1. Then two agents at once: CH2, CH3,
  CH4, DW3, CH5, DW4 for one, PH2, PH3, PH4 for the other, PH4 never beside CH4. PH5 last.
- **The desktop's interface is designed**, by a session of 2026-12-26, for the client on uwui
  ([The desktop](desktop.md), [ADR-0123](adr/0123-a-profile-is-a-server-of-its-own.md) to
  [ADR-0127](adr/0127-images-are-drawn-by-the-agents-plans.md)). Before uwui, today's client takes from it
  only BT1, the first step of [the Bot](bot.md)
  ([ADR-0126](adr/0126-the-bot-in-two-steps.md)). The phone's interface session is under way. An agent that drives the owner's computer is decided and waits for Yuna and
  Hollow: it is Stage D ([On the screen](on-screen.md)).
- The Android app is the owner's daily client on the phone, used a great deal. It stays Pluto's own
  and moves to uwui after the desktop client
  ([ADR-0094](adr/0094-the-android-app-moves-to-uwui-too.md)). Until then it takes fixes, and the
  additions the owner asks for: on 2026-12-26, what makes it work outside, with the computer off, and
  sure to notify, in the milestones PH1 to PH5 of [The phone](mobile.md)
  ([ADR-0119](adr/0119-what-the-phone-gains-before-uwui.md)). The switch (A3) waits until it works with the new server
  ([what is left](parity/phone-apps.md#what-the-switch-waited-for)).
- **On 2026-12-26 the owner decided that DeepSeek's, Mistral's and the local models go through
  OpenCode**, and that Pluto's three drivers leave the server ([ADR-0112](adr/0112-deepseek-mistral-and-local-models-through-opencode.md)):
  part of A1. T3 is updated about once a month from then on.
- **Until A3 the owner has two clients**: the one used every day, of 2026-12-14 with one repair, and
  beside it `main`'s latest, on settings and drafts of its own (`--settings-file`), brought up to date
  after each lot. Both run on the old server.
- **The owner's steps**, which no agent can take: before A3, enter the keys for DeepSeek and
  Mistral in OpenCode, and set the Ollama service's context length in the NixOS configuration; switch
  that configuration at A3; turn on GitHub's private vulnerability reporting.

## Status

| Milestone | Goal | Status |
|---|---|---|
| [A1](#a1--the-server-on-v0117) | The fork's additions run on T3 v0.1.17 | In progress: built, with the three lots of its closing review. Its memory at rest is [measured](measurements.md#the-server-on-t3-v0117), over its budget, which this architecture does not reach. Left: nothing before A3 |
| [A2](#a2--the-client-repaired) | The client understands what the new server sends | In progress: built, with the three lots of its closing review, tried on the fixture and [measured](measurements.md#the-client-at-rest). Left: the owner's trial of the Android app on their phone |
| [A3](#a3--the-switch) | The owner's daily server is the new one | Planned |
| [A4](#a4--the-next-update) | An update is a written procedure, used once more | Planned |
| [DW1](design-and-web.md#dw1--the-browser-and-the-pages-in-the-client-2-sessions) | The browser and agents' pages, repaired and safe, in the client | Done. Agents' pages and MCP apps are held to their hosts ([ADR-0109](adr/0109-one-chromium-a-closed-proxy-for-pages.md)), and open no tab, window or mail program; the browser's keys, shortcuts, dialogs, lists, files, downloads, search and tabs after a restart are repaired; pages show at full height, wide ones fitted in the studio. Lists, file choosers and downloads show once A3 has switched the server |
| [DW2](design-and-web.md#dw2--the-browser-and-the-pages-on-the-server-1-to-2-sessions) | The same on the server's next version: speed, definition, checks for agents | Built; the server's branch waits for A3, and the owner has none of it until then. How to bring it in: Design and Web, DW2 |
| [CH1](chat.md#ch1--small-repairs-1-session-client) | The chat's small faults in the client gone | Done |
| [BT1](bot.md#bt1-watches-without-a-model-2-to-3-sessions-server-and-a-small-screen) | The Bot follows threads, watches and reminds, without a model | Planned, right after A3 |
| [CH2](chat.md#ch2--a-chat-of-its-own-2-to-3-sessions-server) | A chat with its own instructions and tools, live search, a ready agent | Planned, after A3 |
| [CH3](chat.md#ch3--one-memory-that-knows-the-owner-2-sessions-server-then-both-clients) | One memory that knows the owner | Planned, after CH2 |
| [CH4](chat.md#ch4--an-answer-that-shows-what-it-did-2-sessions-both-clients) | An answer that shows what it used and kept | Planned, after CH3 |
| [DW3](design-and-web.md#dw3--versions-comments-export-the-list-of-designs-2-sessions) | Versions, comments, export, the list of designs | Planned |
| [CH5](chat.md#ch5--research-whose-quotes-are-checked-2-sessions-both) | Research whose quotes are checked | Planned, after DW3 |
| [DW4](design-and-web.md#dw4--three-directions-1-session) | Three directions proposed, one kept | Planned |
| [PH1](mobile.md#ph1--sent-once-opened-light-1-to-2-sessions-core-and-app) | A message is sent once, the phone opens light, what waits shows in one place | Done; the owner's phone has it at A3 |
| [PH2](mobile.md#ph2--the-computer-reached-from-outside-2-sessions) | The phone reaches the computer from outside | Planned after A3; the owner's trial first |
| [PH3](mobile.md#ph3--alerts-that-arrive-2-sessions-server-and-app) | Alerts pushed by the server | Planned after A3 |
| [PH4](mobile.md#ph4--read-and-prepared-without-the-computer-2-to-3-sessions-core-and-app) | Reading and preparing without the computer | Planned, never beside CH4 |
| [PH5](mobile.md#ph5--the-chats-screens-and-the-voice-2-to-3-sessions-app) | The chat's screens and the voice on the phone | Planned after the phone's interface session |

## Stage A — On T3's current release

### A1 — The server on v0.1.17

- **Goal.** The additions the owner uses run on T3's v0.1.17, as a layer thin enough to move again.
- **Delivers.**
  - No driver of Pluto's own: Kimi Code and Z Code are gone
    ([ADR-0100](adr/0100-of-the-agents-t3-lacks-mistral-vibe-stays.md)); DeepSeek Harness, Mistral
    Vibe and Ollama leave once OpenCode is shown to take their place
    ([ADR-0112](adr/0112-deepseek-mistral-and-local-models-through-opencode.md)), their threads still read.
  - The chat space and its memory; the design projects; `code_run`; the files the client writes and deletes; a delegated task's
    limits, tokens and cost.
  - Pluto's tests in files of their own; `PLUTO.md` lists what differs and why.
  - The Nix package.
- **Done when.** Types and tests pass; the package builds; the server starts on an empty folder and
  on a migrated copy of the owner's data, with no agent reachable.
- **Measured.** The migration's time and the database's size before and after; the server's memory
  at rest.

### A2 — The client repaired

- **Goal.** Nothing the new server sends is lost, mislabelled or destroyed by the client. The faults
  are the first group of the [inventory](parity/t3-v0.1.17.md), read in the sources and to be
  reproduced first.
- **Delivers**, in this order:
  - a "Once" scheduled task edited in Pluto stays a "Once" task (1.4): the only fault found that
    destroys data;
  - "Edit from here" rewinds to the turn before the message (1.6);
  - usage asks the owner for each agent's access instead of looking empty (1.1);
  - an agent's requests always have an answer: links (1.2), secrets of several values (1.3),
    optional questions (1.12); an approval shows its reason and the hooks a push runs (1.13);
  - Grok Build under its new identity (1.5); side chats and workflow steps out of the thread list
    (1.7); the remaining rows of the group;
  - what the Android app [got wrong](parity/phone-apps.md#what-the-switch-waited-for).
- **Done when.** Each fault has a test that failed before its repair, or a written reason; the
  client was run against the new server on the fixture and seen to behave.
- **How to test.** `scripts/fixture-server.sh` with the new server; `scripts/check.sh`.

### A3 — The switch

- **Goal.** The owner's daily server is the new one.
- **Delivers.** The steps of the server's `PLUTO.md`, *Moving the owner's server to a new version*:
  the server stopped, `~/.pluto` copied and checked, the branch the NixOS configuration follows
  moved. The way back restores that copy first: **the old server does not refuse a migrated
  database**, it opens it and writes in it. A day later at least, the database's space given back
  with the server stopped (`pluto-server doctor --fix`; T3's "Reclaim" cannot do it here) and its
  size read again: about 12 of its 18 GiB are an event log the new server prunes
  ([the figures](measurements.md#what-fills-the-database)).
- **Before it.** The Android app, built from the same commit, was run against the new server on the
  fixture: connection, threads, a request answered, a diff.
- **Tidied.** The settings and drafts of the trial client taken back into `~/.config/pluto`, its folder and
  its launcher entry removed.
- **Done when.** The owner has worked a day on it, on the desktop and on the phone.
- **By hand.** The switch is the owner's.

### A4 — The next update

- **Goal.** T3's next stable release is taken by a procedure any agent can follow.
- **Delivers.** The procedure in `PLUTO.md`, corrected by its first use; the additions T3 has gained
  meanwhile dropped.
- **Measured.** The time it takes, and the conflicts it meets.

## Ideas

Ideas outside the current work are in [`ideas.md`](ideas.md).

## Known debt

In [`debt.md`](debt.md), each item with why it stays and what follows it.
