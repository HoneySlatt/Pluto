<p align="center">
  <img src="assets/logo/pluto.svg" alt="Pluto's logo: an amber planet with rounded lobes, circled by a ring" width="192">
</p>

# Pluto

Pluto is a native client for coding agents, on [T3 Code](https://t3.codes)'s server: one place for
code, chat, design and orchestration, with Claude Code, Codex, Antigravity, OpenCode and every
other agent T3 Code drives. DeepSeek's, Mistral's and local models are used through OpenCode. It is
native, frugal and private, in Rust, for Linux first.

T3 Code follows the agents week after week; Pluto follows T3 Code's stable releases, with a thin
layer of additions, and puts its effort into the client
([ADR-0087](docs/adr/0087-pluto-follows-t3-code-with-its-own-client.md)). What exists today:

- a native desktop client on [egui](https://github.com/emilk/egui) (`frozen/src/`), until the
  client on uwui, the owner's UI framework, replaces it;
- an Android app in Kotlin and Compose (`android/`) over the same Rust core
  (`frozen/crates/pluto-core`), which takes fixes only;
- both speak T3 Code's protocol (Effect RPC envelopes, orchestration protocol 2) to
  `pluto-server`, T3 Code's server with Pluto's additions, which lives outside this repository;
- a fake model service, recorded agent sessions and the tools that measure the client and its
  rivals (`crates/`).

The clients are a Cargo workspace of their own, `frozen/`, named when they were frozen for a harness
of Pluto's own that has since been archived; the root's workspace holds the tools and what is left
of that harness ([ADR-0053](docs/adr/0053-the-frozen-code-in-a-workspace-of-its-own.md)).

How the code fits together is in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md); the direction in
[`docs/ROADMAP.md`](docs/ROADMAP.md); the current work in [`docs/PLAN.md`](docs/PLAN.md); how to
contribute in [`CONTRIBUTING.md`](CONTRIBUTING.md). The sections from *What is ported* on describe
the desktop client as it is.

## Running

```sh
# NixOS: the toolchain, and the Vulkan/Wayland/X11 libraries eframe loads at runtime.
nix develop --command cargo run --release --manifest-path frozen/Cargo.toml -- --server http://127.0.0.1:3774
```

The connection screen asks for the server address and an access token. Issue a
token on the server machine with `pluto-server auth session issue`. `--token-file PATH`
reads it from a file at startup instead; it is kept in memory only. `--settings-file PATH`
keeps the settings in that file, and the drafts, the stash and the window's size beside it:
another version is tried without touching the files of the one used every day.

## What is ported

| Area | State |
|---|---|
| Theme | The owner's Carbonfox, flat gray on near-black with a light gray accent ([ADR-0084](docs/adr/0084-carbonfox-and-the-amber-logo-in-the-frozen-apps.md)); Pluto's amber logo in the sidebar, the new-thread page, the replies and the notifications; Geist fonts, Lucide 0.564 icons, pierre file-type icons |
| Sidebar | Wordmark, project scope filter, thread cards (project monogram, Approval/Input/Working/Failed/Done/Woke status, time, branch, provider glyph), active/pinned ordering, snoozed and settled shelves, settle/snooze/wake/un-settle actions, inline rename; multi-select (Ctrl+click toggles, Shift+click selects a range, Escape, a plain click on a row or a new draft clears it; the selection menu unpins, settles, snoozes, regenerates titles, marks unread or deletes them (deleting asks first when enabled)), file drops on a row (a ring while files hover it; the drop opens the thread with the images in its composer; the row is found from the last pointer position the platform reported); row indicators: the current pull request's state glyph linking to it (`resolveThreadCurrentPullRequestLink` over the thread's synced links), the worktree glyph and the pulsing terminal glyph while a terminal runs a subprocess (`subscribeTerminalMetadata`); thread jumps (Ctrl+1…9) follow the rendered rows |
| Thread menu | The full context menu with Snooze, Auto-settle and Copy submenus, mark unread, filter by project, archive, delete with confirmation; the custom snooze dialog (date with the month calendar and segmented time, or a duration) from the menu and the card snooze button |
| Command palette | Ctrl+K actions and recent threads, project and thread search, new thread in project, add project with folder browsing, "Go to file" (Ctrl+P: `projects.searchEntries` with fuzzy highlights, opening the file in the right panel and revealing it in the tree), "Search project contents" (Ctrl+Shift+F: `projects.searchContents` with case, whole-word and regex options, results grouped by file with sticky headers, highlighted lines and match marks; opening a match centers and selects its line), settings results while typing (ranked like `filterCommandPaletteGroups`), and the pull requests, usage (Ctrl+U) and settings screens; threads found by their messages too (`orchestration.searchThreads` once typing pauses, the matching message under the title as "You:" or "Agent:" and its excerpt, `ThreadSearchMatchExcerpt`) |
| Header | Breadcrumb, Add action, Open, git quick action from live VCS status, Initialize Git, panel toggles; the thread details card (`ThreadDetailsPanel` as its popover, Mod+Shift+B or the header's toggle): the thread's checkout and branch, the automations bound to it (`ThreadAutomationsPanel`: each task's schedule and next run, Edit in Settings, Run now and its pause switch), and its lineage (`ThreadRelationshipsControl`: parent thread, forks, subagents and context transfers with their status, opening their thread, settled agents folded under "Previous agents", six rows at a time) with a fork's "Merge back" (`thread.merge_back` from its latest finished run), and a working child's stop button on hover (`subagent.stop` for Claude's own children, the child thread's run for app-owned ones, `orchestration.stopWorkflow` for a running workflow) |
| Timeline | User bubbles with their image attachments, their text as markdown with its line breaks (`UserMessageBody`; the bubble fits its text, though a code block or table widens it to the full 80% where upstream fits their content), citations, context references (a terminal excerpt opens its captured lines), file links and known `$skills` as chips, long messages folded to 11rem behind a fade with "Show full message" / "Show less" (signed asset URLs fetched over HTTP or HTTPS, cropped to their cells; a click opens the expanded preview: fitted image and name, click or wheel zoom up to 8x, drag to pan, arrows or side buttons between images, Escape or a click beside it closes; also from the composer's thumbnails), assistant markdown, proposed plans (`ProposedPlanCard`: the Plan badge and the plan's heading as title, its text without that heading or a Summary heading, folded to 26rem behind a fade with "Expand plan" past 900 characters or 20 lines, the actions menu: Copy to clipboard, Download as markdown through the desktop portal's save dialog, Save to workspace with `projects.writeFile`), settled-turn folds ("Worked for…"), tool rows and group summaries, changed-files card, working indicator, hover meta (time, copy); generated images, a deliberate addition upstream lacks: protocol 2 currently omits Codex's native image-generation items, so the client polls `$CODEX_HOME/generated_images/<native thread>/` on a background thread and shows the saved PNGs after their response, outside its work fold, with the expanded preview and image menu; the native thread reference comes from this conversation's provider projection, so another conversation's directory is never scanned. CODEX_HOME defaults to `~/.codex`; a provider instance's custom Codex home is not looked up. This recovery works only when the server is on this machine (a loopback address); assistant citations (`AssistantSelectionToolbar`, `AssistantCitationChip`, `AssistantCitationSource`): a drag or a double click ending inside one assistant message offers Cite at the release point ("Shorten selection" past 8,000 characters; the quote is read through egui's copy and its selector computed over the message's rendered text, joined between blocks like upstream's stream), citation links in user bubbles and assistant text show as their chips ("View source"), and a chip opens the cited thread, scrolls the message into view (opening its folded turn) and pulses the quote; the quote is marked paragraph by paragraph, not inside code blocks, and the Cite button takes no Tab focus; a selection in rendered markdown copies back as markdown (`markdown-clipboard.ts`: headings, emphasis, links, code spans, chips' markdown, lists, quotes, fences and tables; a selection inside one code block stays plain code), its ranges rebuilt from where it started and the text egui copied, since egui keeps its range private (when they cannot be accounted for, egui's plain text is kept; no `text/html` flavor is written); rows are drawn only near the viewport, like upstream's `LegendList`: each keeps its height from when it was last drawn (estimated from its text before), height changes above the viewport move the scroll offset with them so what is on screen stays put, the view follows the end while it is there, rows holding a selection's ends stay drawn, and the wheel moves the view in the frame it arrives (egui would apply it a frame later); pages agents publish with `html_render` (`HtmlRenderFrame`) where the call happened, outside turn folds: the signed page, drawn by the headless preview browser at the page's reported height (the server's measurement first), interactive, paused off screen, with "Open in Design" and "Open in browser" on hover (upstream opens a full-screen dialog) and links leaving for the system browser; find in thread (`ThreadFindBar`, `useThreadFind.ts`: Mod+F on a server thread opens "Find in thread" at the chat's top right, counted by `orchestration.searchThreadStream` with "1/…" while the server counts, "Searching…", "Search failed" and Retry, the count red without results; Enter, Shift+Enter and the arrows step locally within the answer's navigation window and ask the server past it; the results refresh within 300ms as the thread changes; every drawn occurrence in messages, plans and code blocks is marked like `::highlight(t3-thread-find)`, the active one stronger, its turn fold, collapsed message or collapsed plan opened and older history paged in through it (`throughEntryId`), then scrolled just into view above the composer; Escape closes it and returns to the composer); images a tool returned (`V2ItemInspector`'s `ToolOutput`: a screenshot, an image file the agent read): a call whose output the timeline withheld opens, fetches its item with `orchestration.getTurnItem` ("Loading output…", "Couldn't load output: …"), and shows the raster images of its output (`toolOutputImages`, at most 8) as `tool-output-image` assets within 16rem of height, a click expanding one); opened command runs and tool calls show the inspector's body (`ToolCallBody`, `toolCallLines`, `turnItemOutputText`): the full command or the arguments as `key value` lines, the result as text blocks or indented JSON (fetched when withheld, "No output." when empty) scrolled past 20rem, and a non-zero exit code; not ported: the command's and JSON's token colors, and the other item types' inspector panels (file changes, searches, checkpoints keep their plain body); the model picker keeping a started thread on its provider's driver unless its session can hand the context over (`deriveLockedProvider`, `threadSupportsProviderHandoff`; other instances stay on the rail, inert), so a switch to another provider is a server handoff; a completed answer's fork button (`AssistantForkButton`, `canForkProjectedAssistantItem`: `thread.fork` from its run, opening "<title> fork"; Pluto's chats branch through their versions instead); a failed workspace preparation's Retry (`prepared-run.retry`, `workspacePreparationRetryRunIds`); lifecycle cards (`V2LifecycleRow.tsx`, `TimelineSystemDivider.tsx`): "Run interrupted" and "Context handoff" (the providers and models it went from and to) dividers, a fork's pill opening the other conversation, subagent cards (provider tile with its status dot, title, status, the result or progress as one plain line, elapsed time, opening the child thread) with their live status from the thread's subagents, adjacent subagents of a provider turn grouped as "N subagents" with their states counted (`V2SubagentGroup`), and subagents folding with their turn once none of the batch works (`liveSubagentCardEntryIds`); the live activity row (`LiveWorkEntryTimelineRow`, `ThinkingTimelineRow`): a working turn's trailing calls collapse into one row naming the running call ("Running cargo") or the last one in past tense, under the latest thought's first sentence (`liveThoughtLine`), with upstream's sweeping highlight, "Thinking" when nothing runs (or after a failed call, opening its group), a click opening the calls; the "Working for" header with its bottom border; context compactions as dividers (`ContextCompactionTimelineRow`, sweeping while the active run compacts); the output of an attempt a steer cut off folded behind "Superseded attempt · Cut off by a steer" (`deriveSupersededAttemptFolds`, an answer that finished before the steer staying out, `completeSupersededReplyEntryIds`); MCP apps (`McpAppFrame`, `client-runtime/mcpApps/host.ts`): a tool call's `ui://` app inline where the call happened, in the preview browser: a host page the browser serves at the server's origin frames the app in a sandboxed iframe and relays the MCP Apps bridge (initialize, the call's input and result, `tools/call` and `resources/read` through `mcpApps.*`, model context, links, the app's height and close), asking first in a bar above the app before a tool its server does not mark read-only runs or the app sends a chat message |
| Markdown | Paragraphs, headings, nested lists, inline code chips, links, quotes (muted text), tables, fenced code with the pierre-dark theme, highlighted on a worker thread (plain until its colors arrive, as upstream's Shiki highlights asynchronously); images alone in their paragraph (`ChatMarkdownImage`, `classifyMarkdownImageSource`: host files, absolute or workspace-relative, through a signed `media-file` asset URL and framed; `data:` images, and `https:` and `//` ones from a site the answer's web searches and fetches returned, without a query string and never from a local or private address, loaded by themselves; any other remote image waits behind a "Load image from host" chip, on the phone too (ADR-0022); at their natural size within 30rem, a 16:9 slot or the server's reported size while loading, "Image unavailable · alt" when they fail; a click expands them, a right click opens `MediaActions`: Copy full path, Copy relative path or Copy URL, Open in file viewer, Save image through the desktop portal, Copy image as PNG with `wl-copy` or `xclip`; the same menu on the expanded preview and on generated images, whose path is Codex's saved file); images within a line of text keep their alt text, and videos are not ported; file references (path-shaped inline code and links to files) as file chips with their file-type icon and "name · parent · L12" labels, opening workspace files in the right panel; external links lead with GitHub's mark, the site's own favicon when the site is among the answer's sources, under the same rule as images, or a globe; copy buttons swap to a check once copied (1.2s on code and tables, 1s on messages, where the button rests disabled under the anchored "Copied!" toast), the table copy menu ("Copy as Markdown", "Copy as CSV"); text selection across message text, headings, table cells, code and user bubbles (drag, double click, Ctrl+C), copied back as markdown (see Timeline); the desktop app's text menu on right click (Copy Link over a link, then Cut, Copy, Paste and Select All enabled like Chromium's edit flags; a right click keeps the selection, and Select All highlights and copies every message text); the "Cite" popover is described under Timeline |
| Composer | Prompt editor, message context (`composerContextReferences.ts`, `composerContextLegacySend.ts`): the terminal's "Add to chat" (selection and right-click menus) inserts a terminal excerpt at the caret as a `t3-context:` reference shown as a chip whose popover shows the captured lines; it is sent as the message's `context` records, or as the legacy text and `<terminal_context>` block when the server lacks `inlineMessageContext`; ported from source, the gesture itself not captured (the harness cannot drive a terminal session); the suggestion menu (`ComposerCommandMenu`: "#" lists the project's pull requests (`pullRequests.list`; by number while the query is digits, else searched and ranked like `rankPullRequestMatches`, 12 at most) and inserts a pull request reference (a `review-comment` context chip by the pull request's state; ported from source, the fixture has no pull requests); "/" at a line's start lists `/model` (opening the model picker), `/plan` and `/default` with plan mode, the provider's commands at the prompt's start and its skills, ranked like `searchSlashCommandItems`; "@" searches the workspace's files and folders and inserts a file link, shown in the prompt as a mention chip (`ComposerMentionNodeView`: entry icon and basename, the path as tooltip, a click opening the file) like a typed `@"path"` or `@name`; "$" lists the provider's skills with their source badges, a picked or typed `$name` shown as a skill chip (its display name; a click opens its description and "View instructions"); the first item highlighted, arrows, Enter or Tab, Escape, hover and click), the running turn's tasks (`ComposerTasksBadge`: while a turn runs with a plan from `turn.plan.updated`, the Tasks tab above the composer with the current step, the count and the step segments, opening the drawer of steps with their status icons and durations), plan mode (with "Plan mode" enabled in the settings and a provider offering it: the Plan/Build toggle after the runtime picker, sent as the turn's interaction mode; after a settled plan-mode turn proposed a plan not yet implemented, the "Plan ready" banner and placeholder, Refine with feedback (staying in plan mode), Implement on an empty composer (the plan as the prompt, back in build mode, linked with `sourceProposedPlan`) and "Implement in a new thread"), prompt recall (`composerPromptHistory.ts`: ArrowUp on an empty composer, or from the first row of a recalled prompt, brings back the open thread's earlier prompts without their send-time context blocks or context chips, ArrowDown walks forward and empties the composer past the newest; not while images are attached), image attachments (pasted with Ctrl+V, read with `wl-paste` or `xclip` since egui only pastes text, or dropped on the composer, or picked with the attach button through the desktop portal's file chooser; GIF, JPEG, PNG or WebP up to 10 MiB, shown as removable thumbnails and sent as data URLs), model picker (each instance's models without the ones hidden in Settings → Providers, in the saved order, favorites first; every enabled provider instance on the rail with its mark, the server order grouped by driver with defaults first, instances not ready dimmed; favorites, legacy models, the New tag, `modelPicker.jump.N` shortcut chips and jumps, the previous/next provider shortcuts (Favorites then the ready instances, wrapping; checked in the harness), rail tooltips with the unavailable reason, instances that can be installed or signed in staying selectable with their setup notice (`getProviderStatusMessage` and "Open provider setup", which opens Settings → Providers on the instance; checked in the harness only), and "No models found"), traits and runtime menus, send (`thread.turn.start`), stop, follow-ups during a turn (`ComposerPrimaryActions.tsx`: Stop while the composer is empty, else the send button queues or steers by the follow-up behavior, Ctrl flipping it; the server queues the message, and the queued messages list in the banner above the composer (`QueuedRunsControl.tsx`): drag a grip to reorder, the pencil edits one in the composer (the check button saves it, Cancel or the run leaving the queue brings the draft back, with upstream's toasts), Steer, remove, collapse; Mod+Shift+Enter steers the first and Alt+Up edits the last; Stop holds the queue and the play button resumes the thread (`queue.resume`, after "Continue where you left off." for an interrupted or usage-limited run); ported from source, not compared with the reference, which cannot run a turn on the fixture), new-thread drafts (`bootstrap.createThread`) and the hero's project picker (`DraftHeroHeadline`: the project name opens "No project", the logical projects, the draft's first, and Add project; a choice retargets the draft, which starts on the project's default model, `resolveProjectSettings`), threads without a project (`useScratchProject`: "or start without a project", the picker's "No project", the palette's "New thread without a project" and its "New thread in..." entry, and Ctrl+Alt+N ask `projects.ensureScratch` for the environment's Scratch project and use it once the shell has it; such a draft asks "What should we work on?" with the picker below), the checkout strip only for repositories, checkout strip (a draft's workspace selector, `BranchToolbarEnvModeSelector`: "Current checkout" (or "Current worktree"), "New worktree", and "Previous worktree (<branch>)" for the project's latest other thread worktree (`resolvePreviousWorktreeSeed`), defaulting to the project's `defaultThreadEnvMode`; a server thread shows "Worktree" or "Local checkout"; the ref picker, `BranchToolbarBranchSelector` and `BranchPicker`: "Search refs..." over `vcs.listRefs` pages of 100 (the next one loaded near the list's end, "Showing N of M refs"), each ref with its current, worktree, remote or default badge; in New worktree mode it picks the base, "From <ref>" (the repository's default branch until picked, `origin/` shown when "Start from origin" is on, the switch defaulting to `newWorktreesStartFromOrigin`), launched as `workspaceStrategy: worktree`; otherwise a pick checks the ref out with `vcs.switchRef` or moves to the worktree that has it (a draft then launches as `existing_worktree`), "Create new ref" creates and switches with `vcs.createRef`, a server thread records the branch and worktree with `thread.metadata.update` and detaches its provider sessions when its worktree changes, failures toasting; right-click copies a ref's name; ported from source and checked in the harness, not against a real repository; not ported: the "Checkout pull request" item for a typed reference and the pull request badge beside the picker); citation chips: Cite inserts the citation at the caret (a space before it when needed, one after) as an atomic chip with its comment pencil, and opens the comment editor under the quote, the quote marked while it is open (Enter saves, Ctrl+Enter saves and sends, Shift+Enter breaks the line, Escape or Cancel removes a fresh citation, a press elsewhere keeps a changed comment; the label shows the comment, else the quote); the chip's link reveals its source; copies out of the editor carry the citation links and pasted links become chips; the editor stays where it opened if the timeline scrolls, and its glass is opaque (egui has no backdrop blur) |
| Requests | Approval banner (approve/decline) and user-input questions (options, multi-step answers) |
| Header | Git actions (`GitActionsControl`): the quick action `resolveQuickAction` suggests (commit, commit & push, commit/push & create the pull or merge request, push, pull, view the request, or a hint), the menu of Commit, Push and Create or View the request (`buildMenuItems`), the "Commit changes" dialog (branch, files with Edit to leave some out, totals, an optional message, Commit or Commit on new branch, files opening in the preferred editor), the confirmation before acting on the default branch (Abort, continue, or check out a feature branch), each action a `git.runStackedAction` stream whose progress events (phases, hooks and their output, elapsed time) drive a loading toast settled with the server's toast and its follow-up button, pulls through `vcs.pull`, and a created feature branch becoming the thread's; the disabled items' reasons beside them on hover (`getMenuActionDisabledReason`) and the menu's detached-HEAD and behind-upstream notes; "Publish repository" (`PublishRepositoryDialog`, from the quick action or the menu for a repository without a remote: the Provider, Repository and Summary wizard over the source control discovery, hosts not signed in asking for setup, the path prefilled with the account, visibility, remote and protocol under Advanced, `sourceControl.publishRepository`; the summary step is ported from source only, since publishing creates a real repository); toasts (`toast.tsx`): cards at the top right with the type's icon or a spinner, title, description, action and the corner dismiss orb, the newest in front and two older ones peeking (spread on hover), closing after 5s (paused on hover; loading ones stay), status messages included; "Open in" (`OpenInPicker`): the Open split button opens the workspace with `shell.openInEditor` in the editor last used (kept in the UI state file; else the first installed in upstream's order), its chevron lists the editors the server found (`availableEditors`) with the Ctrl+O favorite shortcut, and Ctrl+O opens the favorite; the Files surface's compact one opens the shown file; editors without a bundled mark show none, and remote SSH links are not ported |
| Chat mode | Pluto's own (not upstream, after LibreChat): the sidebar header's Code \| Chat switch splits the app in two, each mode keeping the thread it showed last; chats live in a hidden project, the chat space (`chats` beside the server's Scratch folder, with `.pluto/chat.json`, so the server gives its sessions the chat charter, and Claude only web search, web fetch and read); Chat lists its threads by day (Today, Yesterday, Previous 7 and 30 days, Older) with search, a new chat button and the thread menu, opens new chats on a "How can I help?" draft, shows a chat's title alone in the header, runs chats in approval-required mode with no runtime or interaction picker, and keeps the last chat model as the chat space's default; Code, the palette and the settings scope leave the chat space out; memories and custom instructions, versions of a question or an answer, projects with their files, formulas, export |
| Right panel | Per-thread panel with the "Open a surface" launcher (letter shortcuts), surface tabs and the "+" surface menu; the Files surface (project tree from `projects.listEntries`, search, read-only highlighted file view with line numbers, wrapping, the 1 MB truncation notice and the tree toggle; previews (`FilePreviewPanel`): image files (PNG, JPEG, GIF, WebP, ICO, SVG) through a signed `workspace-file` asset URL, centered within their natural size, with the media menu on right click; Markdown rendered with the chat renderer in a centered column, relative images and links resolving beside the file ("Show rendered markdown" / "Show markdown source"); CSV and TSV as a table (`parseDelimitedPreview`: quoted cells, at most 100 rows and 30 columns with the limit notice; sticky header, striped rows, cells wrapping within 20rem; "Show table" / "Show source"); both choices kept in the UI state file, a revealed line showing the source until toggled, and the wrap toggle only over source; "Open file in preview browser" for HTML and PDF files (their signed `workspace-file` URL in a new Browser tab, when a preview browser is installed); AVIF images, the in-place video, audio, PDF and rendered HTML previews and ticking Markdown task boxes are not ported); the Terminal surface (`terminal.attach` stream into a VT screen with scrollback, alternate screen and 16/256/truecolor SGR, Ghostty's default palette, keyboard and paste through `terminal.write`, resizing, new and close, split groups (side by side or stacked, up to four, the active one bordered), the bottom drawer (Ctrl+J, resizable, its groups sidebar with Single, Side by side and Stacked groups), mouse selection with Copy and Paste (Ctrl+Shift+C, the selection and right-click menus); a locally installed Symbols Nerd Font is used for prompt glyphs); the Browser surface (`PreviewView`, `PreviewChromeRow`, `PreviewEmptyState`): upstream's desktop app shows previews in an Electron webview, which egui cannot embed (nor can any native web view sit inside its window on Wayland), so a headless Chromium-based browser found on the PATH (`T3_PREVIEW_BROWSER` names another) renders each tab off screen with a throwaway profile, its frames drawn in the panel at the panel's size and the pointer, wheel, typed text and editing keys sent back over the DevTools pipe (the browser exits with the client); back, forward, refresh or stop, the address field (`normalizePreviewUrl`, Enter opens, Escape reverts, the hover "Open in system browser" button), the loading bar, the tab named after the page title or host, and the empty state listing the live local servers ("Local servers", by port) or "No preview yet"; without such a browser the surface stays unavailable; not ported: browser profiles, the more menu (hard reload, devtools, zoom, clearing data), annotations, screenshots and recording, the floating player, recent URLs, page favicons, the page's cursor shapes, and the system clipboard inside pages (the headless browser keeps its own); the panel's maximize control (`RightPanelMaximizeControl`: the panel takes the chat column's width, "Restore panel size" brings it back); Pluto's Design surface (not upstream): the thread's `html_render` pages in the panel at full height through the same headless browser, following the newest page or pinned to one (the chat page's "Open in Design" button, version arrows across pages that share a title, the design menu), at full, tablet (768px) or phone (390px) width, with reload and "Open in browser"; Pluto's design sessions (not upstream, after OpenDesign's Home and Studio): "New design" (sidebar footer, command palette) takes a brief, the kind of deliverable, the agent and the folder (`~/Designs/<brief>` by default, or browsed), puts the design in the Designs project (`~/Designs`, created by the first design), working in its own folder there as the thread's directory (`existing_worktree`), with the folder's `.pluto/design.json` (whose sessions the server gives its design charter); a folder chosen outside `~/Designs` becomes a project of its own; then it launches the thread; a design project's thread opens in the studio layout, the Design surface beside a narrow chat (its width kept as dragged), its pages including the HTML files agents change, reloaded after each change; the surface's comment mode (after OpenDesign's comment tool) outlines the element under the pointer with its tag, the wheel still scrolling the page, and a click adds it to the message as an `element` context record (upstream's `ElementContextRecord`: the page's project path, the selector, the HTML and the notable computed styles; the legacy `<element_context>` block too); a project file's versions are the ready checkpoints that captured it: the version arrows show its contents at that checkpoint (`review.getDiffFileContents` against the checkpoint's Git ref, put in place of the loaded document so relative assets still resolve), a new change returns to the file as it is now, and a new design folder the screen proposed gets a Git repository (`vcs.init`) so turns are checkpointed |
| Diff panel | Working tree, branch and per-turn scopes (`review.getDiffPreview`, `orchestration.getTurnDiff`), unchanged context expanding from the full files on git previews (`review.getDiffFileContents`), the branch scope's base-ref picker (`vcs.listRefs`, local branches paired with their remote), unified or split view, change blocks realigned by similarity and word-alt emphasis like @pierre/diffs, the file tree, collapse, wrap and whitespace toggles, resizable panel |
| Settings | Settings sidebar and header; the Appearance page's Interface section (Diff colors: red and green or blue and orange across diff rows, stats and change counts; Chat width: comfortable, wide or full for the timeline and composer); the Appearance page's Typography section (interface and monospace fonts picked from the installed families with `fc-list` and loaded through fontconfig in front of Geist, their sizes, the live prompt, diff and terminal previews, word wrap for diffs and files; the interface size zooms the client, the monospace size, which also sizes the terminal, stays absolute; the default family is named after the font in use, Geist, where upstream names its CSS stack's first face); the scope sentence's project and environment pickers (at a project scope, project-scopable rows read and write the project's `projectSettingsOverrides` entry, show it on the layers icon and reset it; environment-wide rows are inert; descriptions switch to the project wording; Archive lists the project's threads; at a project scope, Workspace and Submodules left unset fall back to "Current checkout" and "Recursive"); the layers button's summary tooltip and inheritance popover (project, environment and default layers with the effective one checked; at the environment scope, the projects overriding the row, opening their scope or resetting them; Linux and Mac machines show the monitor icon); the Project page (from the scope, the sidebar's project gear or a thread's "Project settings": the scope hint, renaming, the icon description and reset, "Choose icon" (Lucide icons searched across the whole catalog, emoji, monograms, with their colors; Lucide and emoji project icons are drawn everywhere project icons appear), "Choose file" (the project's image files from `projects.searchEntries`, setting its favicon path; the desktop app's "Open in <file manager>" picker is not ported), project favicons (the server's signed asset URLs, fetched over HTTP or HTTPS), the project's model and workspace defaults, its actions with the Add/Edit Action dialog (icon, name, shortcut written with the keybinding RPCs, command, preview URL, worktree setup options, deletion), and removal after a confirmation); the chat header's project actions (run the last or first action, the actions menu with shortcuts, edit and Add action; running opens the bottom drawer and types the command into its active terminal); the General page (new-thread defaults, organization, behavior, projects & threads, confirmations, text generation, about, diagnostics) saving server settings with `server.updateSettings`, with the model and traits pickers for the default and text generation models; the Source Control page (repository defaults, the Git row's details with the fetch interval (`backgroundActivity` overrides, reset to the profile default), `server.discoverSourceControl` version control and hosting integrations with redacted accounts, text generation style, the writer model switch with its model picker); the Providers page (instance list with status, version and enable switch; the "Add provider instance" wizard (driver, label, instance id, accent color, driver settings; "Continue with ChatGPT" is not ported) and deleting custom instances; the editor's display name with the redacted account, environment variables (name, value, sensitive or plain text; sensitive values are redacted by the server and never shown, a typed replacement is only held until the server's redacted echo), the accent color picker (saturation and brightness plane, hue slider, hex field, Clear color), runtime fields, models with favorites, visibility and order, adding custom models (slug checks like upstream), editing their name and composer options (driver presets, choices with a default, toggles, "Copy from…" a built-in model, validation) and removing them); the Integrations page (agent browser access, the desktop-only browser defaults); the Scheduled Tasks page (`ScheduledTasksSettings`: the live list from `scheduledTasks.subscribe` with each task's schedule, next run and last outcome, its pause switch and its Edit, Run now and Delete actions, kept to the project scope; "New task" and Edit open the editor, `ScheduledTaskEditorDialog`: name, project, workspace with a typed base branch, prompt, model, the schedule at a time on chosen days, every interval or on webhook with an age limit, and whether it runs, saved with `scheduledTasks.upsert`); the Storage page (worktree cleanup and retention rules, and Cleanup's "Delete now" with the last run's summary and entries, `server.runStorageCleanup` and `server.getStorageCleanupReport`); the SnapShots page (unavailable outside the desktop app, like the web client); the Connections page as a session without `access:write` sees it (administrative access notice, empty remote environments); the Archive page (unarchive, delete); the Keybindings page (shortcut recording and Save, Custom badges, Reset to default and Remove, conflict warnings, adding bindings and the header search); settings search (the sidebar field and "/" over the ported catalog, opening the page, centering the row and pulsing it) |
| Keybindings | The server's resolved bindings drive the global shortcuts with their when clauses (the last match wins): palette modes, Usage and its metric and period keys, new threads, the right panel and diff toggles, closing a surface, previous, next and numbered threads, settle and pin |
| Usage | Header with the metric and period groups and refresh; the Cost and Tokens views (`server.getUsageSummary` merged like upstream: provider summary, daily or hourly chart with hover readout, totals, model and period breakdowns); the Limits view (provider quota windows pooled per driver, share left, pace, reset countdown, `server.refreshProviders`); segment popovers (account with its redacted email, plan, environment, share left, reset time and the share it restores); the environments breadcrumb menu and the Model prices dialog (`usagePriceOverrides` edited per cell, reset to automatic, saved as a settings patch) |
| Pull requests | The page with a sort menu; `pullRequests.list` grouped by involvement and sorted like upstream; rows with state, conflict, checks and review glyphs, line counts, author, repository, labels and update time; loading, empty and error states |
| Provider instances | Instance display names; provider logos stay unobstructed in the sidebar, composer, model picker and settings, without overlaid account initials |
| State | Protocol 2 shell and thread subscriptions: shell rows presented like `presentThreadShell` (latest run, runtime, pending requests, subagent requests carried by their parents) and kept like `shellReducer.ts` (archived rows leave the shell); the open thread's projection takes events like `orchestrationV2Projection.ts`; threads open on a bounded snapshot (`acceptBoundedSnapshot` with `acceptCompactTurnItems`: the last ten user turns, local items restored like `boundedSnapshotProjection`), and "Load earlier turns" at the top of the timeline (`TimelineHistoryControl`) pages older turns in over `GET /api/orchestration/threads/:id/history`, merged like `threadHistoryMerge.ts` with the view kept on what it showed, and updates to unloaded items kept out of the window's end (`partialTimeline`); a citation whose source is before the loaded turns pages them in first (`useAssistantCitationTarget`: 20 pages at most, then its warning toasts; upstream's web client does not pass it a history page, so its citations fail on unloaded sources), and a chat export loads every page before saving; ported from source, checked against a fake HTTP server only, since the fixture cannot be rebuilt; threads left in the last five minutes reopen at once from their kept projection while the new subscription catches up (`threadRetention.ts`; upstream's thread cache persisted across restarts is not ported) |

## Protocol 2

The client speaks v0.1.0's orchestration protocol: threads are runs, attempts
and turn items, messages go out as `message.dispatch` (or
`orchestration.launchThread` for a new thread, after `assets.persistChatAttachments`
for its images), the server resolves steering and queueing
(`serverResolvedCommandContext`), requests are answered with
`runtime-request.respond`, Stop sends `run.interrupt`, projects change through
`projects.mutate`, and visits are tracked on the server when it does.

What is not ported yet is listed in `docs/parity/`, an inventory made
against v0.1.0's client sources, one report per area (chat and composer,
settings, pull requests, surfaces, shell), each gap with its upstream files
and its size. The triage decided which of them matter
([`docs/features.md`](docs/features.md), [`docs/specification.md`](docs/specification.md)).
Buttons for features not ported show a "not implemented" notice.

The fixture (`scripts/fixture-server.sh`) seeds protocol 1 events through a
v0.0.45 server and lets v0.1.0 import them, so its threads hold messages only.

The Usage page's metric and period live in memory (upstream: local storage).
Client settings persist in `$XDG_CONFIG_HOME/pluto/client-settings.json`
(upstream: local storage). The project scope lives in memory (upstream persists it in its UI state store);
thread visits, which decide the Done status, persist in `visited.json` beside the
client settings.

Known differences: syntect grammars tokenize differently from Shiki (Rust
keywords, operators and identifiers are recolored to Shiki's scopes; other
languages may still differ);
text is rasterized by epaint, not the browser, so a few text-sized boxes land
1px off (the card snooze menu, the header buttons next to Initialize Git).
`tabular-nums` is emulated with fixed digit cells, so Geist's tabular "1"
sits about 2px right, and "↻" (missing from Geist) comes from egui's fallback
font, smaller than the browser's. Scrollbars stay visible at rest; upstream
fades them in on hover or scroll, and fades the overflowing edge of the question card's options. The usage chart readout has no backdrop blur.

## Android app (`android/`)

A Kotlin and Jetpack Compose app over a Rust core. `frozen/crates/pluto-ffi` holds
the phone's session with the server and builds what each screen shows from
`frozen/crates/pluto-core` (the connection, model, timeline, requests, diff, context
references and Chat | Code spaces the desktop client uses too); UniFFI
exposes it to Kotlin, and Compose draws it, laid out after the validated
mobile prototype (Grok's Android layout, Pluto stock theme). It pairs with a server by
scanning the QR code the desktop client shows in Settings → Connections,
with a scanner of its own (CameraX and ZXing, no Google service), or by an
address and a token typed by hand. Build it in the Nix shell:

```sh
nix develop .#mobile
scripts/android-apk.sh          # arm64; `x86_64` for the emulator
# installable APK: android/app/build/outputs/apk/release/pluto-arm64-v8a.apk
```

Gradle builds the core for the ABI asked with cargo-ndk, generates its
Kotlin bindings, writes the open source notice (cargo-about for the Rust
crates, the Android libraries from Gradle's resolution) and minifies the app.
The APK is signed with Gradle's debug key, for installing by hand.
`nix develop .#emulator` provides a headless x86_64 emulator (the computer's
loopback is `10.0.2.2` there); a debug build opens a demo session from a
JSON file (`adb shell am start … --es demo demo.json`, the file in the app's
files) to look at the timeline without a server.

Wired to the server: the connection screen (plain http for private and
Tailscale addresses only, https through Android's root certificates (not yet
tried against a server), the token
sealed with an Android Keystore key when "Remember on this phone" is on, show
and paste, the token command), the launch with a remembered server (the
splash, then "Can't reach your server" with Try again and Change server),
reconnection after a lost connection (for as long as it takes, the floating bar,
Retry; Send, Stop and the request cards wait while offline); the Chat | Code
tabs; the home drafts (Code: the project sheet, Local checkout or New
worktree with its base ref from `vcs.listRefs`, Continue; Chat: Research and
Image chats, temporary chats, Continue), launched with
`orchestration.launchThread`; the drawer (the server header, the menu,
Code's Needs you, Threads with project, branch and state, Settled, Chat's
chats by day, live search, Settings and New, the edge swipe and pull to
refresh); the thread view (the core timeline: user bubbles with their context
chips and images, work folds and rows, markdown, plans, the changed-files
card, live work, Working for, earlier turns, and the images Codex generated
through the server's `generatedImages.list`), approvals and questions
answered with `runtime-request.respond`, follow-ups and Stop; the model
sheet, the thread actions, the branch sheet, the diff page, Settings,
Projects and a project page, Scheduled tasks and their editor, Usage, and
Personalization, as the desktop's. Images, attached or generated, open full
screen with pinch to zoom.

How the session holds up: commands go out only once the server synchronized,
and a reconnected session follows the open thread and the scheduled tasks
again; a socket silent for 45 s, or a probe unanswered within 6 s when the
app comes back to the foreground or the list is pulled, counts as lost. A
message the server refuses, or whose fate a dropped connection leaves open,
comes back to its composer; a refused launch leaves the thread screen for
the draft. Leaving the server clears its drafts, replies and images.
Temporary chats the phone started are deleted once it leaves them. Request
cards show every option the provider offers with its warning and app, and
the actions that change data wait for the server and show its refusal where
they were asked. Pages, sheets and the drawer follow the finger and the
back gesture (predictive back), rows and cards fade into place, and System
default follows the phone's 12/24-hour clock.

Attachments come from the Attach sheet (Photos, Camera, Files): images the
providers take go inline (a photo they do not take, or over 10 MiB, as a
JPEG of at most 3072 px), other files up to 50 MiB are uploaded when
attached (`attachments.createUploadUrl`) and sent by id; a refused message
brings its attachments back with its text.

Thread notifications (Settings → Notifications) tell when a thread
finishes, fails, or needs an answer while Pluto is in the background; a
foreground service keeps the connection open meanwhile (the phone may have
no push service), and a row asks Android to lift the battery limits that
would close it. The service starts again with the phone, and tells what happened while Pluto was
stopped. Tapping one opens its thread.

Not wired yet: chat projects' own memories, creating the chat space from the phone, the "ask" line of Needs
you, snoozed threads, published pages and MCP apps in the
timeline (a note points to the computer). Code blocks show their language,
a copy button and light syntax colors (the core's `markdown::highlight`).
Checked in the emulator against a disposable server
(connection, drafts, drawer, sheets, Settings, projects, tasks, usage,
Personalization, attachments' images) and a demo thread (timeline, markdown,
request cards); `gradle testDebugUnitTest` runs the Kotlin unit tests; the diff page and generated images were not seen there, and
frame rates, latency and battery remain to be measured on a phone.

## Development

```sh
nix develop --command scripts/check.sh   # every check CI runs; its head lists them
```

[`CONTRIBUTING.md`](CONTRIBUTING.md) says how to set up, where to start, and how a contribution is
accepted.

`scripts/fixture-server.sh` starts a disposable server on :3999 with synthetic threads, for the
bench, the measurements below and the checks on screen. It has a home of its own and sees none of
the machine's agents. Its Claude is a stand-in that calls no model (`scripts/fixture-agent.mjs`): a
word of the prompt, such as `approve`, `ask` or `edit`, chooses what it does. `cargo run -p
pluto-ffi --example against_server`, in `frozen/`, drives the phone's core through a whole
conversation with it, a cut of the network included.

`scripts/fuzz.sh`, in `nix develop .#fuzz`, fuzzes the targets of `fuzz/` (the new foundation's)
and `frozen/fuzz/` for a bounded time and memory each; every input it found failing is kept in its
folder's `regressions/` and replayed by `scripts/check.sh`
([ADR-0048](docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md)).

The toolchain is named in `rust-toolchain.toml`, which the flake reads, and in the manifests'
`rust-version`: a new compiler is its own commit. Cargo takes no version published less than three
days ago (`.cargo/config.toml`). For an urgent fix, such as a security release, take that one
version alone, by name, and say why in its commit:

```sh
CARGO_REGISTRY_GLOBAL_MIN_PUBLISH_AGE=0 cargo update -p <crate> --precise <version>
```

That is the root workspace's lock; add `--manifest-path frozen/Cargo.toml` for the frozen code's.

`scripts/check.sh --fork`, on the owner's machine, also replays the agents' recorded sessions
through the fork's adapters and writes the stamp CI checks. `scripts/record-session.sh` records
those sessions with real agents, so only the owner runs it; its procedure is in
[`crates/pluto-recording/README.md`](crates/pluto-recording/README.md).

`cargo run --release --manifest-path frozen/Cargo.toml --example bench -- http://127.0.0.1:3999
/tmp/t3-egui-fixture/bearer` measures the per-frame CPU cost (idle, hover, scrolling the fixture's
long thread, switching threads, opening settings, the 5,000-message thread, 15 replayed streams)
against the same fixture. `scripts/measure.sh`, in `nix develop .#measure`, takes every figure of
`docs/measurements.md`: the bench, the start, the memory and wake-ups at rest, and the fork's.
`node scripts/server-browser-bench.mjs <server> <bearer file>` measures the browser that the server
runs: its frames, the time from a click to its frame, its memory.

`scripts/gen-icons.mjs` and `scripts/gen-lang-icons.mjs` regenerate the icon
assets from the upstream packages; `scripts/gen-lucide-catalog.mjs` bundles the
whole Lucide catalog (`assets/lucide/catalog.txt`) for project icons.

Emoji project icons are drawn in color from the system's color emoji font
(found with `fc-match`, as the browser's would be); without one they fall back
to egui's monochrome emoji, and ZWJ sequences show their first emoji.

Fonts: Geist (SIL OFL, `assets/fonts/OFL.txt`). Icons: Lucide (ISC,
`assets/icons/LUCIDE-LICENSE`); the `diffs-symbol-*` file status icons come
from @pierre/diffs and the `lang-*` file type icons from @pierre/trees
(Apache-2.0, `assets/PIERRE-DIFFS-LICENSE`). Code theme: pierre-dark (MIT,
`assets/PIERRE-THEME-LICENSE`). `NOTICE.md` lists every bundled asset, the
provider trademarks and the T3 Code notice.

## License

New code is under MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`); the code ported from T3
Code is under MIT, with T3's notice ([`NOTICE.md`](NOTICE.md)). Report a vulnerability privately,
as [`SECURITY.md`](SECURITY.md) says.
