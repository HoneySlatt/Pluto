# What Pluto asks of uwui

Pluto's desktop client is drawn with egui today. It will move to uwui, the owner's UI framework,
once uwui runs applications, at the ROADMAP's stage C
([ADR-0001](adr/0001-a-native-client-on-egui-until-uwui.md),
[ADR-0003](adr/0003-what-pluto-is-to-become.md)), and its Android app after it
([ADR-0094](adr/0094-the-android-app-moves-to-uwui-too.md)). Since 2026-12-24 the client aims at
what T3 Code's own client does ([ADR-0087](adr/0087-pluto-follows-t3-code-with-its-own-client.md)):
the needs follow the [inventory](parity/t3-v0.1.17.md), less what the owner cut. SlimeEngine's
M6d.1b3b chose how an application's state changes its interface, signals, from three lists like this
one: Opium's, Pluto's and a DAW's (SlimeEngine's ADR-0205). This file is Pluto's. SlimeEngine's M6d.9a
and M6d.9b design what agents may do in an application.

uwui reaches its 1.0 in six stages, each ended by a program that runs on it
([its roadmap](https://github.com/Slime-Corp/uwui/blob/main/docs/ROADMAP.md#4-stages),
[ADR-0098](adr/0098-the-heavy-components-are-plutos-own-on-uwui.md)):

| uwui's stage | What it gives Pluto |
|---|---|
| 1. Writing an application | the common base: state, text, styles, focus and input; the virtual list; the one look |
| 2. A game's interface | motion, masks, and glass as a material |
| 3. The launcher Slatty | begun before Pluto's port, and beside it |
| 4. Pluto on the desktop | what only a client like Pluto asks: see [the heavy components](#the-heavy-components); a sidebar, tabs, stacked screens, forms, a window's state kept |
| 5. Pluto on Android phones | the phone's host, keyboard, gestures and notifications |

It ships for Linux, Windows and Android phones first. macOS and the web come after its 1.0.

uwui takes an application's need only if it is general, never to win one benchmark (SlimeEngine's
ADR-0170). The needs are therefore split in two: the general ones, which uwui may take, and
Pluto's own, which stay here. **Read a row on a heavy component as a need of the component, which
Pluto builds**; uwui owes only the parts that [its section](#the-heavy-components) names. The third column of the table says whether uwui's requirements
(SlimeEngine's ADR-0190 and ADR-0199, uwui's ROADMAP) already hold the need, as read on 2026-11-06,
and again against SlimeEngine's ADR-0213 to ADR-0220 on 2026-11-07; the rows on bidirectional text
and on messages, against ADR-0190 and ADR-0284 on 2026-12-13. ADR-0353 to ADR-0357 superseded parts of ADR-0190 on
2026-12-24; the rows they change say so:

- *Yes*: they hold it.
- *Precision*: they hold it in general terms, and Pluto says what it needs exactly.
- *New*: they do not mention it.

Rows marked *New (parity)* came on 2026-12-24. Those marked *(design)* came on 2026-12-26 from the
[desktop's interface](desktop.md), and were read against uwui's ROADMAP of that day. The needs come from the egui client as it is
(`frozen/src/`, `frozen/crates/pluto-core`) and from the requirements of 2026-11-06 (ADR-0003).
Module paths are under `frozen/src/` unless they name a crate.

## Pluto's state, for M6d.1b3

These are the changes Pluto makes to its interface, from the most frequent to the rarest. Each must
leave the interface's thread free, and draw nothing once it is over.

- **Every frame while agents work.** Several threads stream at once, up to 15 on a busy day. Each
  one appends text to the last block of a long timeline. The changes arrive from a network thread,
  per server, several times per frame. A terminal's grid changes under a running command. A
  browser tab's screencast replaces a texture 30 to 60 times a second. A spinner and a "Working
  for" timer move.
- **Every second.** Elapsed times and relative times ("2 min ago") in the sidebar and the
  timeline.
- **In bursts, from other threads.**
  - A thread's history loads, thousands of items, page by page.
  - A reconnection replays the events missed.
  - A diff of 200 files lists them all, then loads each patch when it opens
    (`ui/diff_panel.rs`).
  - Search results arrive while the user types (`ui/palette.rs`, `ui/content_search.rs`).
  - Scheduled tasks finish.
  - Several servers send at once.
- **From another device or server.**
  - A thread started or answered from the phone.
  - A thread's state on another machine.
  - A quota that drops.
- **By the user.**
  - Typing in the composer: rich text with inline chips (`ui/composer.rs`,
    `ui/prompt_editor.rs`).
  - Switching thread: the whole timeline replaced within a frame.
  - Filtering the sidebar, opening and closing panels, dragging tabs, selecting text across
    messages.
- **Rarely.** The theme, the density, the language, a setting.

In each case the screen changes in place. A timeline that follows the end stays at the end while
text streams in. A timeline the user scrolled up keeps the item they read in place when content
arrives below or above. The sidebar reorders threads as their state changes, animated, and keeps
the selection by identity.

Two cases are the most likely to separate the state models that M6d.1b compares:
- fifteen streams appending to fifteen timelines, only one of them visible, without building views
  again for the hidden ones;
- a timeline of 5,000 items of variable height that grows at its end while the user reads the
  middle.

SlimeEngine's ADR-0202 does not script either case yet.

## General needs

| Need | Pluto's use | In uwui's requirements |
|---|---|---|
| A virtual list of items of variable height (Markdown, code, images, cards), 5,000 and more, heights measured when first shown; appended at the end at stream rate; anchored to the end while following, to the item read otherwise; jumped to any item at once | The timeline (`ui/chat.rs`, `ui/minimap.rs`) | Yes: ADR-0355, one virtual list with rows of any height, in uwui's Stage 1 |
| Text that streams in: a block appended many times a second, at the cost of the appended part and not of the block; Markdown parsed incrementally, the open code block highlighted as it grows | Every agent's answer (`ui/markdown.rs`, `highlight.rs`) | Precision: ADR-0190 lists "text that streams in" and Markdown shown, not their incremental cost |
| Many streams changing state that is not on screen, at the cost of the change and with nothing built or drawn for hidden views | 15 threads at once, one visible | Precision: the state model |
| State changed from other threads in bursts (one network thread per server), gathered into the next frame, the interface's thread never waiting | Every server connection (`frozen/crates/pluto-core/src/protocol.rs`) | Precision: ADR-0190's two executors; the state model decides how |
| Timers bound to what is visible: a clock that ticks each second only while its text is on screen, and at the granularity it shows ("2 min ago" wakes once a minute) | Elapsed and relative times; today 46 `request_repaint_after` calls | New |
| A list changed in place by key: items reordered, inserted and removed, animated, the selection kept by identity | The sidebar | Precision: Opium asks the same of its table |
| Text selected and copied across many elements, including items of a virtual list that are not built, copied as Markdown or plain text | Selecting part of a conversation | Yes: ADR-0355, a selection that reaches the rows not built |
| Find in a long view: matches highlighted over virtualized content, next and previous, the count | Find in a thread, in a diff, in a file | Yes: uwui's Stage 4, text found across a long list's rows, built or not |
| A rich text input: inline atomic chips (a file, a thread, a skill), a popover of suggestions at the caret, IME, undo across chips, a paste of 100,000 characters without a freeze, images pasted and dropped | The composer | Pluto's own component, on uwui's text with elements within its lines and its popups anchored to a range of text |
| A view of code, read-mostly with light edits: syntax colours, line numbers, a gutter of comments, folding, a small edit saved; cheap in memory when many are open | The Files panel (`ui/file_editor.rs`) | Pluto's own component |
| A diff view: unified and side by side, colours, words changed within a line, thousands of lines, comments anchored to lines, files that load when opened | The diff panel, cross-agent review | Pluto's own component |
| A terminal fed by a stream of bytes from anywhere, not only from a local process: mouse reporting, wide characters, links, the Kitty keyboard; many open, only the visible ones drawn | Terminals whose process runs on a server, maybe another machine (`terminal.rs`) | Pluto's own component, on uwui's grid of glyphs drawn fast |
| A texture replaced at each frame from decoded images, decoded away from the interface's thread, input forwarded from the element | The browser on the server, seen through its screencast (`server_browser.rs`) | Yes: uwui's ROADMAP, "textures updated at each frame" |
| Docking of panels with tabs, splits and tab drag; their layout kept per context (per thread) and across restarts | The right panel: diff, files, terminal, browser | Precision: ADR-0190 has docking and restores panels, not per context |
| A palette of commands with fuzzy matching and results that arrive while typing | Ctrl+K, Go to file, search | Yes: ADR-0190 |
| Shortcuts remapped by the user, with chords, and bound to a context (active only in the composer, in the terminal, in a dialog); written with the primary modifier, which Pluto writes `Mod` | Keyboard first (`ui/keybindings.rs`) | Precision: ADR-0190 has remapping and chords, not contexts; the primary modifier, Ctrl or Cmd, comes with SlimeEngine's M6d.3 (ADR-0220) |
| An optional modal navigation of lists, timelines and panels (j/k, gg, /, a leader key), on the code editor's modal core | Keyboard first, modal navigation outside the editor ([ADR-0022](adr/0022-the-triage-row-by-row.md)) | New |
| Popovers, hover cards, context menus with submenus, toasts with actions, sheets and dialogs | Everywhere | Yes: ADR-0190 |
| Notifications with actions answered from the notification (approve, reply), an icon in the tray, a start with the session, one instance, deep links (`pluto://`), files dropped in and dragged out | The server works while the window is closed | Precision: ADR-0190 has all of it except actions in notifications |
| Charts, live ones | Usage over time, the server's resources | Precision: ADR-0355, one simple chart |
| Embedded web content: an HTML page or an MCP app shown inside a message, sandboxed, sized to its content, and whole in a panel; no network and no files by default | `html_render` pages, MCP apps (`ui/html_render.rs`, `ui/mcp_apps.rs`) | Pluto's own component, on uwui's image from outside; the web engine chosen by a trial |
| SVG, video and audio in place; a PDF in a panel | Mermaid diagrams, files of the workspace (`ui/media.rs`) | Yes: ADR-0190; the PDF is Pluto's own component, PDFium recommended. Video without a copy waits after uwui's 1.0 |
| Every writing system, colour emoji, fallback fonts | Agents answer in Chinese, Japanese, with emoji | Yes: ADR-0190 |
| Bidirectional text in a conversation: each paragraph's direction resolved on the whole paragraph and kept stable while it streams in; mixed directions in a rich text input with its chips; code and diffs laid out left to right, their bidirectional control characters shown and flagged (the Trojan Source attack); a message's arguments isolated from its text; copy in logical order; selection across a virtual list of mixed directions; a terminal's base direction left to right, with its implicit bidirectional text | Answers, the composer, code and diffs in Arabic, Hebrew or Persian ([ADR-0061](adr/0061-the-interfaces-languages.md)) | Precision: ADR-0190 has layouts mirrored for right-to-left, not streamed paragraphs, chips, control characters or a terminal |
| Text as a message or a literal, a locale, a pseudo-language for tests | Every text the client shows; English only until Pluto goes public ([ADR-0061](adr/0061-the-interfaces-languages.md)) | Yes: SlimeEngine's ADR-0284 |
| An element marked sensitive: never in an agent's capture or a screenshot taken by uwui, never in logs, readable by the user's screen reader only on request | Secrets shown masked ([ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md)) | Precision: ADR-0190 keeps secrets out of agents' captures; the mark on an element is new |
| Text that streams announced to screen readers politely, batched by sentence, never flooding | Accessibility of the timeline | New: ADR-0190 has screen readers, not live regions that stream |
| The window's state restored: the open thread, each list's scroll by the item shown, panels and tabs per thread | Pluto reopens where the user was | Precision: Opium asks the same |
| One interface's code for the desktop and the phone, with screens of one platform where needed | The Android app moves to uwui after the desktop client ([ADR-0094](adr/0094-the-android-app-moves-to-uwui-too.md)) | Yes: ADR-0190 |
| A whole Android application in Rust, with notifications pushed through UnifiedPush without Google's service, Android's live notifications answered in place, a widget, two panes on large screens | The phone app ([ADR-0018](adr/0018-the-markets-features-and-the-triage.md)) | Precision: ADR-0190 has whole Android applications; ADR-0213 gives uwui long work, but names neither UnifiedPush nor live notifications |
| Glass, motion interrupted without a jump, effects lightened on low tiers and on battery | Pluto's look (ADR-0003) | Yes: ADR-0190 |
| Themes in files, with a look and a density of Pluto's own; glass as a material on its panels | Pluto's look ([ADR-0098](adr/0098-the-heavy-components-are-plutos-own-on-uwui.md)) | Yes: ADR-0356, one sober look, every other its program's |
| Settings kept where the system keeps them, written atomically, versioned and migrated | Client settings | Yes: ADR-0190; ADR-0213's services of files and settings |
| Every control with a name, a role and its state (a switch on or off, a radio chosen, a toast read), a failing test for any control without them; the whole application by the keyboard, a focus ring drawn; contrasts checked | Today's client fails all four of the bar's needs: its text painted, unread by a screen reader; about 260 controls without a name, the composer's Stop among them; no focus ring; a thread renamed, archived or deleted only by the pointer; its primary button's label at 2.7:1 (Stage 1's audit, [`docs/audits/2026-11-18-stage-1.md`](audits/2026-11-18-stage-1.md#accessibility)) | Precision: uwui's ROADMAP holds WCAG 2.2 AA, the whole application by the keyboard and contrasts checked in CI; a test that fails on a control without its name or state is new |
| Accessibility that wakes nothing at rest | AccessKit's D-Bus thread wakes today's client twice a second, the largest of its wake-ups ([measured](measurements.md#the-client-at-rest)) | Precision: uwui's budget at rest, which AccessKit's adapter must keep too |
| Fonts held once in memory, each loaded when a text first needs it | Today's client holds 12.7 MiB of fonts, some of their bytes twice | Precision: uwui's ROADMAP loads fonts when first needed, and does not say they are held once |
| Microphone capture, and audio played from its first bytes and cut at once, with the microphone's level while it records | Dictation, answers read aloud | New |
| The same view shown twice at once, each with its own state, focus, scroll and shortcuts | A thread and a side chat or a subagent beside it, each with a composer (`app/panes.rs`) | Yes: uwui's Stage 4 |
| Mathematics in Markdown, inline and in blocks, streamed like the rest | Answers with formulas | New (parity) |
| Output with a terminal's colours inside an item of a list: bounded, following its end until scrolled up, resized by a handle | A running command's output in the timeline | New (parity) |
| Content from strangers: remote images that load only on a click, a link that shows where it goes | Issues and pull requests, beside agents' answers (`ui/markdown.rs`) | New (parity) |
| A secret field: masked, and its undo history keeps nothing of it | A provider's keys, an agent's request for a secret | New (parity) |
| Forms that fit any width by themselves: a control goes under its text, nothing is cut or overlaps, what is typed outlives a change of width, the page follows the keyboard | The settings, from 576 points to a 4K window (`ui/settings/layout.rs`) | New (parity) |
| A key's press and its release both seen by a shortcut, a modifier's included | Hold to dictate; a switcher of recent threads open while Ctrl is held | New (parity) |
| A notification that bears two or three actions and tells which was pressed, replaced in place, withdrawn once answered elsewhere *(design)* | What waits, while Pluto is behind other windows ([ADR-0125](adr/0125-how-a-request-is-answered-and-where-it-shows.md)) | Precision: its Stage 3 has notifications with an image, and does not say actions |
| A small surface above the other windows, on Linux's layer shell: it grows with its content, takes the pointer on its shape alone and the keyboard only when a field is entered *(design)* | The capsule | Later: the layer shell comes after its 1.0, with Hollow. The notification stands for it until then |
| To know that the window is behind, covered or hidden, and that a full-screen application or a game is in front, or that the system cannot say *(design)* | When to notify, when to stay silent, when to close the microphone | Precision: its host receives a covered window; nothing on another application |
| A control that takes no press for a moment after it came or moved under the pointer, nor the second press of a double click, nor a key held down *(design)* | A request that appears where the owner was about to press | New |
| To know that a line of a text has been on screen, however the text was scrolled *(design)* | A command is allowed once read whole | New |
| A view that leaves for a window of its own with its state, and comes back; both windows on one state *(design)* | The Dashboard on a second screen | Precision: each window has its own focus and frames; a view that moves is not named |
| A dense table that sorts, its header staying, its rows folding to show others under them *(design)* | The Dashboard's agents and their subagents | Precision: tables are in its Stage 6, after Pluto's port |
| A curve and bars over a time axis, whose last point changes four times a second and draws nothing else again *(design)* | Tokens per minute | Precision: its Stage 4 has one simple chart |
| A very dark radial gradient as large as a 4K window, without visible steps, with a fine grain, drawn once *(design)* | The ground of the window | Yes: dithered radial gradients, its Stage 2; the grain is an image |

All are indispensable but the modal navigation, the capsule's surface and the ground's gradient: the port would lose a function Pluto has or is
gaining, or an ADR asks for it. Three needs left the list on 2026-12-24, as nothing planned asks for
them: the whole code editor ([ADR-0040](adr/0040-out-of-the-plan.md)), the 3D viewport, and the
global shortcut's small window with its captures of the screen.

The phone's rows wait for the Android app's move, at uwui's Stage 5. The rest is needed before the egui client is
removed; these come first, since no screen is usable without them: the sidebar's list, the timeline,
the composer, panels with tabs, the palette and the shortcuts, dialogs and menus, accessibility.

## The heavy components

Pluto builds these itself, each in a crate of this repository, on uwui's public API alone and under
uwui's licences. One joins uwui when a second program asks it
([ADR-0098](adr/0098-the-heavy-components-are-plutos-own-on-uwui.md)).

| Pluto's component | What it takes from uwui |
|---|---|
| The terminal, with its emulation state | a grid of glyphs drawn fast |
| The view of code with small edits; differences | the virtual list; text styled by ranges |
| Markdown; conversations | the virtual list, its selection and its search; text styled by ranges, with elements within its lines |
| The composer with its chips | text with elements within its lines; popups anchored to a range of text; the same view shown twice |
| Web pages; PDF | an image from outside that takes the pointer, the keyboard and an input method, and gives its own tree of meaning |

On Wayland a web page can only come as an image. The engine is CEF, or WPE on Linux with WebView2 on
Windows: Pluto chooses by a trial.

## Pluto as an agent, and as an application driven

Pluto stands on both sides of uwui's core for agents (SlimeEngine's ADR-0213 and ADR-0218). The
agents it drives may attach to any application on uwui that the owner has open. And Pluto's client
on uwui is itself an application that agents may drive, including the agents running inside it.
Pluto's sandbox keeps uwui's applications closed to agents unless the owner opens them, and keeps
what only a person may do from every agent ([ADR-0016](adr/0016-uwuis-decisions-of-2026-11-07-taken-by-pluto.md)).

What Pluto asks of uwui's core for agents, for SlimeEngine's M6d.9a and M6d.9b. All are general
needs:

| Need | Pluto's use | In uwui's decisions |
|---|---|---|
| An action kept for a person: never offered to an agent, never run for one, whatever consent the agent holds | The actions [ADR-0073](adr/0073-permissions-approvals-and-provenance.md) keeps for a person (approving an agent's request, changing a sandbox, trusting a repository, revealing a masked secret, pairing a device, among others): an agent inside Pluto must never approve itself | New: ADR-0213 gives each action the permission it asks, not one that no agent may hold. A password manager or a bank's application needs it too |
| Consent scoped and revocable: given to one session of an agent, or for a time, and withdrawn at once | An overnight task must not inherit the consent given to a session the owner watched | Precision: ADR-0218 has consent agent by agent |
| An identity that names the harness and its session beside the agent, bound to the consent given rather than only declared by the agent | "Claude Code, in Pluto, thread X"; any program on the machine can call itself Claude Code | Precision: ADR-0218's first message names the agent |
| A way to find the applications on uwui that are open and accept agents, on Linux, where the system offers none | An agent in Pluto reaching Opium or SlimeEngine's editor | New: ADR-0213 notes that Linux has no such mechanism |

## Pluto's own

These stay in Pluto. uwui gives them only the general pieces above.

- The server, whole: it draws nothing and has no uwui at all. That covers the protocol, the
  agents' drivers, the storage, the relay, the sandbox, the server's own keyring access, the
  pseudo-terminals and the browser driven through CDP.
- The timeline's model: tool calls grouped into work folds, plans, approvals, questions, subagents,
  checkpoints (`frozen/crates/pluto-core`).
- The [heavy components](#the-heavy-components), Pluto's Markdown among them: thread links, alerts,
  footnotes, prompt links.
- Finding the secrets to mask, and the masking.
- What the usage pages show, and the model proposed when a quota is spent.
- On Android, the foreground service that keeps the connection, and the notifications through a
  push service without Google's, unless uwui's long work comes to cover them. Today both are in
  the Kotlin layer, which the system draws, not uwui.
- Pluto's look, its themes and its density.
