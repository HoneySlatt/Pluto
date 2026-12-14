# Known debt

What is known to fall short, each item with why it stays and the milestone that follows it. The
PLAN's [*Known debt*](PLAN.md#known-debt) links here. Most of it is in the egui client, the Android
app and the fork, which are frozen and leave at Stage 5
([ADR-0038](adr/0038-a-new-foundation-beside-the-fork.md)). Stage 1's audit triaged the whole list
([`audits/2026-11-18-stage-1.md`](audits/2026-11-18-stage-1.md#debt-triaged)).

## Waits for the owner's desktop

What needs the fork, which is on the owner's desktop, out of order since 2026-12-12: the
recordings' stamp is written again only by a replay through it (`scripts/check.sh --fork`), so
`crates/pluto-recording/src/` and its dependencies stay as they are until then.

- The client has not run against a server since M1.7, whose server, the fork, is on the desktop:
  once it is back, run it against the fixture server and check each fix of M1.7 on screen (the
  paste, the drafts during a queued edit, the toasts of a failed write, the CSP on a real page,
  the palette unchanged), and the lightbox's texture limit on a real GPU.
- In the root workspace, `serde_json` stays at 1.0.154, under three advisories, among them a
  stack overflow on untrusted input, and `serde` at a yanked 1.0.229; the root's `deny.toml`
  ignores them, by the owner's decision of 2026-12-12. 1.0.157 fixes them, but `pluto-recording`
  depends on it, and the stamp covers its resolved dependencies, which share the root's lock: no
  crate of the root may raise them, nor any other dependency of `pluto-recording`, until then.
  Once the desktop is back: update both, run `scripts/check.sh --fork`, and remove those lines.
- The root workspace's rules in two steps
  ([ADR-0054](adr/0054-the-root-workspaces-rules.md)): `pluto-recording` has two `expect` outside
  tests (`format.rs`) and public items without documentation, and keeps its own package fields
  and dependency lines. At the replay: bring it to the rules, move `missing_docs`, `unsafe_code`
  and `clippy::expect_used` into the root's lint table, remove each crate's own line for them, and
  give `pluto-recording` the workspace's fields and versions.
- The synthetic recordings' references, which the fork computed and never committed, are written
  by hand for M2.1's converters, by an agent that never saw them, and marked provisional
  ([PLAN](PLAN.md#m21--the-session-logs-format)). Once the desktop is back: generate them through
  the fork and compare; any difference is a defect of the converter or of the hand reference.
- `pluto-log` reads logs, which are outside input, with that `serde_json`: the stack overflow
  reaches it too until the bump above.
- The branch `stage2-design`, prior art for the protocol that M2.0c was to read, was local to the
  desktop: it is neither on the Steam Deck nor on `origin`. Once the desktop is back: read it
  against [ADR-0067](adr/0067-plutos-protocol.md), propose to the owner what it would change, then
  archive it off the machine.
- The masker's limits that mutation testing brought out (M1.7): a secret key's value that starts
  with `<masked:` and ends with `>` is left whole, since `is_masked` checks only both ends; two
  learned values that overlap in a text are not both masked whole, a character of one stays.
- The scan reports a web token followed by a sentence's full stop one character too long, the
  stop included (found by M1.7's review of the mutation tests).

## Paid by the new foundation (Stage 2 to Stage 5)

- The egui client and the Android app keep ADR-0022's rule for an answer's images and icons (any
  URL from the hosts of the turn's searches, fetches and MCP tools), where
  [ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md) now loads by itself only an exact URL
  from content the model did not shape. Frozen clients, so the uwui client (Stage 5) applies the
  new rule from its first screen; until then a model can still carry data out in an image's path.
- `pluto_core::durable::write`, which the clients use today, flushes a folder's entry by opening
  the folder, which works on Linux and Android alone; M2.0's durable write is designed for
  Windows and macOS too.
- The recordings' stamp is written only by a replay through the fork, which stops at Stage 5
  ([ADR-0053](adr/0053-the-frozen-code-in-a-workspace-of-its-own.md)): before then, the
  recordings are replayed through Pluto's own engines and the stamp's mechanism replaced, or no
  update of `pluto-recording`'s dependencies is possible after it.
- `frozen/deny.toml` ignores eight advisories of unmaintained crates with no maintained release
  their parents accept: bincode (syntect), ttf-parser and rustybuzz (resvg 0.45, which egui_extras
  requires), zvariant, zvariant_derive and zbus_names (AccessKit's zbus 5), all still required by
  their newest parents at Stage 1's audit; basic-toml, through uniffi 0.32's code generator, which
  the policy saw first at M2.0a, when it began to check `pluto-ffi`'s graph; and chrono,
  unmaintained since 2026-11-17, a direct dependency of the egui client, `pluto-core` and
  `pluto-ffi`, ignored by the owner's decision of 2026-11-18. The new foundation takes jiff
  ([ADR-0054](adr/0054-the-root-workspaces-rules.md)), and the root's `deny.toml` refuses chrono;
  the others leave with the egui client and the core at Stage 5.
- The ADRs' chains of amendments: each topic is consolidated by the milestone that next decides it,
  as Stage 1's audit plans ([the plan](audits/2026-11-18-stage-1.md#the-adrs-chains)). The engines'
  chain is consolidated in [ADR-0062](adr/0062-engines-plutos-loop-and-their-seams.md) (M2.0b), the
  protocol's in [ADR-0067](adr/0067-plutos-protocol.md) (M2.0c), secrets and the sandbox in
  [ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md) (M2.0d); the others remain.
- `pluto-platform`'s limits, left to the milestones that need them (M2.0c's review):
  - a write killed midway leaves its temporary beside its target; the layout removes its own, and
    each later owner of a folder (M2.1's sessions' folders first) removes its own when it opens it;
  - a folder created by `Roots::create` is not synced into its parent; M2.1's sessions' folders
    are, by the durable write's own folder sync or a primitive of their own;
  - a data root on a network file system is unsupported
    ([ADR-0063](adr/0063-plutos-name-and-its-data-folders.md)) but not yet detected: on macOS such
    a file system may refuse `F_FULLFSYNC` and fail every durable write; detection comes with the
    server's lock of the data root (Stage 5).
- The HP's figures wait for the owner's hand: its commands are in
  [`measurements.md`](measurements.md#the-hp) (M1.2). M2.1's append was measured on the Steam Deck
  alone; its `fsync` time on the HP decides whether gated appends fit Stage 3's budgets there.
- `pluto-session` reads more than a resume or a follower needs (M2.1's review). Until compaction
  exists, the context runs from seq 1, so `Writer::open` reads every entry from `context_from`,
  the whole log: 232 to 275 ms for 100,000 entries in release, measured while other builds loaded
  the machine. And a follower's `Reader::read` rescans the whole segment that holds its starting
  seq, up to 8 MiB, at each call. Compaction (Stage 3) bounds the first; a reader that keeps its
  place between calls, the second.
- Nothing masks secrets before they reach a session's log yet: `pluto-session`'s caller must mask
  every content it appends (its crate documentation says so). The masker comes with Stage 3's
  `pluto-agent`, in the writer's path
  ([ADR-0065](adr/0065-the-session-logs-lasting-rules.md),
  [ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md)); until then a secret that reaches a log
  leaves it only by the owner's redaction.
- The converters of M2.1 keep every vendor frame they do not map as `engine.raw`
  ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)): 88 % of the converted Claude
  Code turn's bytes and 95 % of the Grok turn's, which is 16.9 KB and 74.0 KB a turn
  ([measured](measurements.md#the-session-logs-size-m21)). At the Grok turn's rate, 350 turns fill
  the day's storage budget of 25 MiB. Each engine's driver (Stage 3) states which of its known
  frames say nothing the log needs (model lists, settings, setup phases, command lists) and drops
  them, its size per turn measured against the budget.
- Version 1 of the log has no kind for what a vendor reports per turn (its cost, its totals), for a
  plan's quota, nor for a handoff between engines
  ([ADR-0080](adr/0080-a-vendors-session-resumes-from-its-own-file.md)): the converters keep those
  frames raw. Stage 3 defines each as a new kind, with Claude Code's driver
  ([ADR-0076](adr/0076-the-session-logs-format.md)).
- A converter keeps a mapped frame raw too when one of its fields reaches no entry, unless the
  field is safe to drop; what is safe is judged partly by the field's name (`…_id`, `…uuid`,
  `…timestamp…`), a heuristic (`pluto_engine::map::carries_all`). Each driver checks it against
  its CLI's real frames at Stage 3. An ACP tool call whose agent stops before its final status is
  never written.

## Leaves with the egui client and the Android app (Stage 5)

- Fuzzing ([ADR-0048](adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md)) leaves out what needs
  more than text to call: mermaid's renderer (`md_mermaid::render`, five seconds a diagram),
  syntect's highlighting, the preview's screencast frames (`preview::decode_frame`, from the
  client's own Chromium), the copy of a selection (`md_copy`, which needs a laid-out galley) and the
  decoding of the server's JSON into the model (`pluto-core`'s `model`). The `terminal` target runs
  some 40 inputs a second, a new Alacritty terminal each. No fuzzing runs in CI, and
  `scripts/check.sh` never builds `frozen/fuzz/`.
- The Content-Security-Policy of agents' pages and MCP apps (M1.7) cannot stop a page from
  navigating itself or opening a window to a URL that carries data out: CSP has no rule for
  navigation. The client does not warn when an app declares external origins, which the MCP Apps
  specification recommends, and offers no click to load a page's external content (ADR-0022's
  rule), which the owner left to the client on uwui.
- The Content-Security-Policy's injection through DevTools (`frozen/src/preview.rs`) has no
  automated test, only M1.7's check in a real browser; an MCP app's policy sets no `form-action`,
  while its frame allows forms.
- The desktop client's settings file carries no version.
- The egui client misses every accessibility need of the bar: its text is painted, about 260
  controls have no name, no focus ring is drawn, a thread is renamed, archived or deleted only by
  the pointer, its primary button's label is at 2.7:1, reduced motion is not followed. The Android
  app's switches and radio buttons do not announce their state and its toasts are not read. The
  uwui client meets the bar ([`uwui-needs.md`](uwui-needs.md)), by the owner's decision of
  2026-11-18.
- The budgets M1.2 found missed ([`measurements.md`](measurements.md)), kept as debt by the owner's
  decision of 2026-11-07: the client at rest, 143 MB against 100 and 3.2 wake-ups a second against
  0; its warm start, 125 ms against 100; the 5,000-message thread, p99 8.5 ms a frame against 4.17;
  the fork at rest, 394 to 892 MB against 80 and 4 to 30 wake-ups a second against 0. M1.4's start
  and Stage 1's audit's figures were taken on a loaded machine and wait for an idle one.
- The core's connection thread wakes at least once a second while connected (`wait` in
  `frozen/crates/pluto-core/src/protocol.rs`): 1.1 a second, measured by M1.2. By the owner's
  decision of 2026-11-07, it stays until Pluto's own protocol replaces this code.
- AccessKit's D-Bus thread (`blocking-1`, zbus) wakes the client twice a second at rest, the
  largest of its wake-ups (M1.2). It comes with eframe's accessibility, which the screen reader
  needs.
- The egui client still draws 2 frames a minute at rest, its 30-second tick of relative times
  (`frozen/src/app.rs`). And egui shortens every delayed repaint by a predicted frame, so a
  countdown that asks again on each frame (a tooltip's delay, a draft's save) ends in a burst of a
  few frames rather than one.
- What is left of a wheel step egui spreads over frames reaches whatever the pointer is over next.
  The timeline drops what began before its thread opened (2026-11-07). The terminal
  (`frozen/src/ui/terminal_surface.rs`) and the context menus (`frozen/src/ui/context_menu.rs`) read
  it too and may scroll a terminal or menu shown during the glide; not reproduced. A trackpad's
  kinetic events after a thread opens still stop the view following its end.
- Three cuts of the triage stay in the egui client, by the owner's decision of 2026-11-10
  ([ADR-0024](adr/0024-cuts-kept-in-the-egui-client-until-uwui.md)): the action editor
  (`frozen/src/ui/action_editor.rs`), the evaluation of the bindings' when-clauses
  (`frozen/src/ui/shortcuts.rs`) and the custom model editor's option descriptors
  (`frozen/src/ui/custom_model_editor.rs`).
- A manual connection to the same server does not ask again for the streams the client had open
  (`connect_now` in `frozen/src/app.rs`): the sidebar's running-terminal badge, the scheduled tasks
  and the others stay on the old connection. A dropped connection resumes them; a change of server
  does too since M1.4.

## Leaves with the fork (Stage 5)

- The fork claims Claude's banked resets by reading the OAuth token and account file Claude Code
  stores, under Claude Code's own user agent (`apps/server/src/provider/claudeResetCredits.ts`),
  and its Antigravity probe reads that CLI's client secret and refresh token, mints tokens at
  Google and calls Google's internal API as the client (`antigravityUsageLimits.ts`). Both break
  the rule on other programs' credentials, and the providers' terms forbid such intermediation
  ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)): the risk is the owner's accounts. Kept by the
  owner's decision of 2026-11-18; the Rust server ports neither
  ([ADR-0022](adr/0022-the-triage-row-by-row.md)).
- The fork listens on every address, and the ACP, Pi and Kimi children receive their tokens in
  their environment, readable by the owner's other processes.
- The fork checks the providers' CLIs every 5 minutes, even at rest, and the egui client can no
  longer change the interval (row 19.10 cut its field). The owner chose on 2026-11-10 to keep the
  checks, which show whether each CLI is installed and signed in.
- A Cursor instance already configured on the fork is hidden from the Providers page since M1.4,
  so it can no longer be turned off there, and the fork keeps checking it.
- Pluto's interface shows a native subagent's effort as the parent thread's, not the effort its
  definition sets, which its requests to the model carry.
- The Z Code driver has never run a real turn.
- The rivals' bench found in today's Pluto at rest after 15 threads
  ([`measurements.md`](measurements.md#the-rivals-bench-m16a)): the egui client wakes 3.3 times a
  second since M1.6b1; every Claude Code session the fork started stays alive, about 1.45 GiB and
  325 wake-ups a second for 15; the fork's titles go through Codex, about 54 KB sent per title
  request.

## Paid by the engines (Stages 3 and 4)

- The replay into the fork runs only on the owner's machine, held in CI by a stamp
  ([ADR-0025](adr/0025-agents-sessions-recorded-and-replayed.md)). The scenarios' scripted order
  (approve, then interrupt once the tool runs) and Grok's wake are checked only on synthetic
  recordings until the owner's real ones exist. The agents' CLIs are not yet pinned as
  [ADR-0075](adr/0075-plutos-nix-packages-and-the-engines-clis.md) decides (from Stage 3):
  recordings use the CLIs on the owner's PATH, and their versions are read from the frames. The roadmap's grid of tests on recorded sessions also
  wants steering, the plan and usage, which no scenario records yet. A Grok recording's prompt is
  compared whole, the fork's instructions included. The scan misses an opaque token longer than
  200 characters under an ordinary key, and a `password=` split across streamed deltas.
- Mutation testing has run over `crates/pluto-recording`'s `mask.rs` and `scan.rs`, each left
  with only equivalent mutants, named in their tests, and over `wait_for_agent` (M1.7); the
  crate's other files, about 430 mutants, have not run.
- `shellcheck` is not in the Nix shell, so the recording, replay and bench scripts are not linted.

## Paid by the rivals' campaigns (Stage 5)

- The rivals' bench, as M1.6b1's closing review found it: a frozen profile is checked against the
  subject's binaries only, not its setup; a subject still running 20 s after its stop is only
  logged; a run with no window counts with `first_window_ms: none`, which `summary.sh` skips
  silently; a campaign reads the live checkout and `target/release`, and the fingerprint hashes
  neither the fake model nor `pluto-measure`, and checks `frozen/src/` for no change; Zed's and T3
  Code's retries could double a slow prompt; `summary.sh` prints large numbers as `1.343e+04`; a
  store path is parsed three ways (`run.sh`'s `store_name`, `pluto.sh`'s `package_of`, `t3code.sh`).
  None changed a figure of M1.6b1. The branch `m16b2b` carries more of it, unreviewed.
- The rivals' bench counts frames but cannot judge them on time, and has no energy yet
  ([ADR-0026](adr/0026-the-rivals-measured-how.md)).
- The rivals' figures of M1.6a and M1.6b1 are provisional, taken while other sessions loaded the
  machine ([`measurements.md`](measurements.md#the-rivals-bench-m16b1-provisional)).

## Paid before Windows and macOS (Stage 8)

- On macOS, the fake model's stream drifts from its pace when an answer leaves in pieces: the
  Anthropic and Chat Completions answers of a tool-only segment take 550 to 790 ms where the
  script asks about 350, the others about 400
  ([issue #1](https://github.com/HoneySlatt/Pluto/issues/1)). The test that measures it,
  `a_segment_with_only_a_tool_takes_the_same_time_on_every_api`, is ignored on macOS alone, by the
  owner's decision of 2026-12-13. To fix before the bench runs on macOS (Stage 8), the test then
  run there again.
  A second test, `many_pieces_take_the_paced_time_without_drift`, failed once on CI's macOS on
  2026-12-14 (commit 43c7f31) and passed when the job ran again: the same drift, not ignored, which
  the owner decides.
