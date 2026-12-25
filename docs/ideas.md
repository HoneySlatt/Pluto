# Ideas

Ideas outside the current work, kept until the owner makes one a milestone, moves it to an
issue or drops it. The current work is in [`PLAN.md`](PLAN.md).

- The personal assistant, and going public with packages for other systems: out of the plan since
  2026-12-24
  ([ADR-0087](adr/0087-pluto-follows-t3-code-with-its-own-client.md)).
- The code editor of [ADR-0019](adr/0019-a-code-editor-in-pluto.md), out of the plan since
  [ADR-0040](adr/0040-out-of-the-plan.md); the architecture must not rule it out.
- Office editors: agents write documents as files, and Pluto previews them.
- Joining calls; actions on a smart home.
- OpenDesign's catalog of design systems.
- Old threads deleted by themselves, asked by the owner on 2026-12-25 to keep the database small: a
  setting, off at first, for threads without activity for some months, with their subagents'
  threads, which weigh twice the owner's own. Decided: after the switch (A3) and the reclaim, the
  database is measured again, and the rule is proposed with its figures if it still grows too fast
  ([what fills it](measurements.md#what-fills-the-database)). T3 has no such rule: it would be an
  addition of Pluto's.
- A Nix build without the web client.
- The agents' preview and page tools, needs met on 2026-12-25 while drawing a mock-up of about
  thirty screens. The tools are T3's, unchanged at v0.1.17, so each would be an addition of
  Pluto's, or a request to T3:
  - `preview_snapshot` shrinks its picture to 1,280 px wide (`MAX_SCREENSHOT_WIDTH`,
    `ServerBrowserPage.ts`), so small text and lines of 1 px cannot be judged at 1920 px, let alone
    in 4K. Wanted: the viewport's real size on request, or one region of the page at full size;
  - `html_preview` and `html_render` take in local images, but neither local styles nor scripts;
    their description says so. Wanted: these put into the page before it is published, from
    folders to be bounded. The page would still reach nothing outside itself
    ([ADR-0051](adr/0051-agents-pages-and-mcp-apps-under-a-default-deny-policy.md));
  - `preview_evaluate` stops at 15 s and takes no duration, as `preview_act` does. Wanted: one
    given by the caller, with a ceiling;
  - each `html_preview` reports a console error for `/favicon.ico`, which the page never asked
    for and which hides its own errors (reported, not reproduced).
- For the chat's memory at Stage 6 ([ADR-0020](adr/0020-the-chat.md)), read on 2026-11-17:
  [Hindsight](https://github.com/vectorize-io/hindsight) (MIT) keeps facts, experiences and
  beliefs apart, each with its time and its evidence, and recalls by fusing keyword, semantic,
  graph and time searches. Its ideas fit; its server does not (Python and PostgreSQL, a model call
  at each memory kept, consolidation in the background). LongMemEval or LoCoMo in the bench would
  show whether a memory earns its place
  ([ADR-0082](adr/0082-what-the-bench-is-for.md)).
- A subset of Terminal-Bench as a public reference for Pluto's bench, run through Harbor: M2.4 until
  2026-12-14, left Stage 2 because it costs quota and serves neither the gate nor the routing
  ([ADR-0083](adr/0083-the-order-of-the-stages-from-stage-2.md)). M2.2's survey (branch
  `m2.2-bench-tasks`) sized it: version 4.1's 63 tasks without a GPU, 3 runs. Worth taking again
  when Pluto's loop grows and needs a public figure.
- Dictation as good as Codex's, which the owner named as particularly good on 2026-12-14: Pluto's
  ([ADR-0095](adr/0095-dictation-follows-the-languages-spoken.md)) is to be measured beside it.
- Two weeks of local, private counts of which features the owner uses. Kept on the machine, never
  sent; ask before building.
- Features from other harnesses' add-ons that the owner left for later on 2026-11-17
  ([ADR-0045](adr/0045-features-from-other-harnesses-add-ons.md); those kept are in the
  [specification](specification.md#8-features-from-other-harnesses-add-ons)). Each would be built
  by Pluto itself, its source adapted only under MIT or Apache-2.0:
  - **the loop**: a map of the repository in a token budget (Aider); feedback after each edit
    (cargo check, clippy, tests and the language server, parsed); a hash-anchored edit format; a
    context compactor with no model call; terse or simple answer profiles, measured;
  - **the delegation**: a graph of tasks with waves, claims and a converge step (Kiro, Beads,
    spec-kit); a price limit before each call and a budget reserved for parallel children (Vibe,
    LiteLLM); the owner's rules in a few lines, proposed after a correction (hookify); hard tasks
    checked by fresh agents with a ledger (Claude's math-proof); a debug mode with a local log
    sink and a checked cleanup (Cursor); a filter of endpoints by their data policy (OpenRouter);
    "consult agent X" in the composer; a reminder before a quota resets (code-notify);
  - **the command line and sessions**: `pluto ask` and a shell key, and `cmd | pluto` (shell_gpt,
    aichat, llm); a worktree command (Worktrunk); cost by branch, task and pull request with a
    waste finder (CodeBurn); a session replayed as one file without secrets (claude-replay); a
    two-pass review with a simplify pass (Claude's code-review and code-simplifier); checkpoints
    linked to commits (Entire); the running app annotated from a code thread (Cursor); a
    repository wiki with evidence (openwiki); a learning mode;
  - **notifications and voice**: sounds per event and a spoken line (peon-ping); spoken approvals
    and dictation for a coding session; dictation into any app, offline (Handy);
  - **forges**: a ticket starts a thread; a pull request's template filled; issues triaged with a
    rationale and a confidence;
  - **the desktop and creative work**: a private desktop session as a tool, with takeover; the
    owner's desktop driven through Niri and AT-SPI, on the owner's leave (computer-use-linux); LFS
    and Perforce, edits refused on unlocked files (p4mcp-server); Figma and Penpot read; audio,
    MIDI and score viewers in the files panel; MusicBrainz tag proposals and voice control for
    Opium;
  - **the chat and the assistant**: the library's chunks and a query console (Msty); a model
    matchmaker from the owner's bench; chat with the open page; saved actions on a selection;
    meeting notes without a bot (against ADR-0040's calls, the owner's call); related notes by
    meaning; a compiled wiki of notes (Karpathy's LLM wiki); an inbox of documents and links
    (Paperless-AI, Karakeep);
  - **outside the rules today, ideas only**: cloud sandboxes, optional and off by default; usage
    limits read from browser cookies, against ADR-0072; the smart home through Home Assistant's
    MCP server, out of the plan by ADR-0040.
- A code mode for Pluto's loop, read on 2026-11-19 in Claude Code's experimental
  [Code Mode](https://code.claude.com/docs/en/code-mode): the model writes a short script that
  makes several tool calls at once (in parallel, one result feeding the next) and returns only what
  it needs to read. Codex has a similar mode. It could save turns and context
  ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)), but Anthropic publishes no
  figures: it earns its place only on the bench ([ADR-0082](adr/0082-what-the-bench-is-for.md)).
  Its limits:
  - Pluto has no Node, so an interpreter embedded in Rust: a new dependency, the owner's call and
    an ADR.
  - Each call the script makes passes the sandbox's checks
    ([ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md)), not only the script: a review of the
    script cannot see values computed while it runs.
  - It is switched per model profile, since small local models write such scripts badly.
  - It does not reach the Claude Code engine ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)):
    Claude Code's Code Mode refuses `-p` and mods that check tool calls.
- **The agents' skills listed, and hidden one by one.** T3 v0.1.17 holds the setting
  (`disabledSkills`) and the call that lists them, without a screen for either. Settings → Tools is
  where it would go.
