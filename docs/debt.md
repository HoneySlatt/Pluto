# Known debt

What is known to fall short, each item with why it stays and what follows it. The PLAN's
[*Known debt*](PLAN.md#known-debt) links here. The debt of the harness archived on 2026-12-24
([ADR-0087](adr/0087-pluto-follows-t3-code-with-its-own-client.md)) left this list with it: it is in
this file under the tag `archive/new-foundation-2026-12-24`. Stage 1's audit triaged the rest
([`audits/2026-11-18-stage-1.md`](audits/2026-11-18-stage-1.md#debt-triaged)).

## Waits for the owner's desktop

What could not be done without the desktop, back since 2026-12-18. The recordings' stamp is written
only by a replay through the server, on that machine (`scripts/check.sh --fork`): a change to
`crates/pluto-recording/src/` or to its dependencies needs that run.

- The client has not run against a server since M1.7, whose server, the fork, is on the desktop:
  once it is back, run it against the fixture server and check each fix of M1.7 on screen (the
  paste, the drafts during a queued edit, the toasts of a failed write, the CSP on a real page,
  the palette unchanged), and the lightbox's texture limit on a real GPU.
- The root workspace's rules in two steps
  ([ADR-0054](adr/0054-the-root-workspaces-rules.md)): `pluto-recording` has two `expect` outside
  tests (`format.rs`) and public items without documentation, and keeps its own package fields
  and dependency lines. To do: bring it to the rules, move `missing_docs`, `unsafe_code`
  and `clippy::expect_used` into the root's lint table, remove each crate's own line for them, and
  give `pluto-recording` the workspace's fields and versions.
- The masker's limits that mutation testing brought out (M1.7): a secret key's value that starts
  with `<masked:` and ends with `>` is left whole, since `is_masked` checks only both ends; two
  learned values that overlap in a text are not both masked whole, a character of one stays.
- The scan reports a web token followed by a sentence's full stop one character too long, the
  stop included (found by M1.7's review of the mutation tests).

## The clients and the tools

- Tests that measure time fail now and then on a loaded machine, and pass when run again:
  `pluto-fake-model`'s `many_pieces_take_the_paced_time_without_drift` took 660 ms for a paced
  500 ms (15 % allowed) on GitHub's macOS machine on 2026-12-25, on a commit of documents alone;
  in the client, `ui::voice`'s `the_shortcut_is_the_active_threads` and `side_by_side`'s
  `two_answers_that_grow_together_take_turns` failed once each under many builds. Their bounds
  are not loosened: each needs a clock of its own, or a measure that a slow machine cannot bend.
- The egui client and the Android app keep ADR-0022's rule for an answer's images and icons (any
  URL from the hosts of the turn's searches, fetches and MCP tools), where
  [ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md) now loads by itself only an exact URL
  from content the model did not shape. The uwui client applies
  the new rule from its first screen; until then a model can still carry data out in an image's path.
- `pluto_core::durable::write`, which the clients use today, flushes a folder's entry by opening
  the folder, which works on Linux and Android alone; M2.0's durable write is designed for
  Windows and macOS too.
- The answers typed for a question of a deleted thread stay in `drafts.json`.
- The JSON sent with a secret answer is not erased from memory after sending, where the typed value is.
- An approval's command is drawn whole, however long: one of a megabyte slows its frames. T3 cuts the
  middle of a text past 100,000 characters.
- The words left in a thread deleted elsewhere are found by the lists this client has read
  (`ui/deleted_threads.rs`): drafts and panels of threads that none has shown since stay where they
  are, and the side chats of a thread deleted here still leave their words in the stash.
- T3 waits five seconds, or for a monitor's end, before it notifies the end of a run that background
  work woke; Pluto and its Android app notify at once.
- An open terminal's Ctrl+V pastes on Linux, where T3's leaves it to the program.
- The upload of images or a new thread that the server never answers waits for a cut or for "Take
  back", and holds what is written after it in its thread.
- Messages that wait for the server live in memory: the desktop writes them back as drafts when it
  closes, Android stopping the app loses them. A secret, a link's answer or the deletion of a
  temporary chat that a cut took is not sent again.
- `checkpoint_rollback_row` in the desktop client's `ui/chat.rs` is dead: the timeline skips every
  checkpoint item.
- `frozen/deny.toml` ignores eight advisories of unmaintained crates with no maintained release
  their parents accept: bincode (syntect), ttf-parser and rustybuzz (resvg 0.45, which egui_extras
  requires), zvariant, zvariant_derive and zbus_names (AccessKit's zbus 5), all still required by
  their newest parents at Stage 1's audit; basic-toml, through uniffi 0.32's code generator, which
  the policy saw first at M2.0a, when it began to check `pluto-ffi`'s graph; and chrono,
  unmaintained since 2026-11-17, a direct dependency of the egui client, `pluto-core` and
  `pluto-ffi`, ignored by the owner's decision of 2026-11-18. The others leave with the egui
  client.
- The HP's figures wait for the owner's hand: its commands are in
  [`measurements.md`](measurements.md#the-hp) (M1.2).

## The egui client and the Android app

- The Android app keeps on the phone what is typed in a composer (`pluto-ffi`'s `texts.rs`), but not
  its attachments, nor an answer typed to an agent's question: both go when Android stops the app.
  The texts are plain in the app's private files; they are to be encrypted with the offline copy
  ([ADR-0018](adr/0018-the-markets-features-and-the-triage.md)). A message on its way when Android
  stops the app is lost too: an outbox would keep it.
- A run that ended, but whose background work went on, is not notified on Android when the app was
  stopped meanwhile and another run ended after it (`pluto_core::notifications::Heard`).
- Pairing a phone by a QR code has never run on a phone: the camera, its permission, a real
  keyboard's paste and HTTPS wait for the owner's trial. A pairing code pasted alone in the app's
  Token field is sent as a token, since nothing tells one from the other, and refused. On the
  desktop, a code that was used stays shown until it expires when the server cannot say so.
- What the composer's files leave open: a HEIC picture is not converted, and a WebP or an animated
  image over 2,000 pixels a side goes whole when it is under 10 MiB, as in T3; a picture that cannot
  be drawn is attached as a file when dropped or chosen, but refused when pasted; a read that never
  ends (a lost mount) can be taken back but not stopped, its thread stays until the disk answers,
  which is why at most 16 files are read at once for a window. The time and the memory of making a
  picture smaller were not measured. A subagent's row shows the `**` of its Markdown. At 360 pixels
  of width the title bar, a toast and the settings are cut.
- Files added to an answer: a question of a side chat that is deleted leaves its files being read
  and uploaded to the end; `/side` alone opens an empty side chat while a file is still read; the
  notice that an answer waits for a file names neither the file nor the question it is on. A slow
  file dropped on a queued message being edited shows nothing until it is read or the edit ends.
  The bound of 100 waiting files is for one queue, and picking an option starts a new one.
- Fuzzing ([ADR-0048](adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md)) leaves out what needs
  more than text to call: mermaid's renderer (`md_mermaid::render`, five seconds a diagram),
  syntect's highlighting, the preview's screencast frames (`preview::decode_frame`, from the
  client's own Chromium), the copy of a selection (`md_copy`, which needs a laid-out galley) and the
  decoding of the server's JSON into the model (`pluto-core`'s `model`). The `terminal` target runs
  some 40 inputs a second, a new Alacritty terminal each. No fuzzing runs in CI, and
  `scripts/check.sh` never builds `frozen/fuzz/`.
- Two long answers growing at once, one in each thread on screen, while scrolling: the frame bench
  gave 5.5 ms at p99 for a budget of 4.17. The two threads now take turns, which halves the most
  that one frame lays out; the bench has not run again on a quiet machine.
- A request waits before it takes a press (`frozen/src/ui/request_wait.rs`) when it comes or when
  another request moves it, not when the rows of an answer that grows push its card under a pointer
  at rest. Once the last question is submitted, the composer's Stop may come under a second click:
  it stops the turn, but answers nothing. The phone's wait ran on an emulator, never on a phone.
- Context menus (`frozen/src/ui/context_menu.rs`) open from the keyboard but take no arrow keys: an
  entry is chosen with the pointer.
- The client does not warn when an MCP app declares external origins, which the MCP Apps
  specification recommends, and offers no click to load the rest of a page's external content
  (ADR-0022's rule), which the owner left to the client on uwui.
- An MCP app that declares frames of its own (`frameDomains`) keeps the network without the closed
  proxy of [ADR-0109](adr/0109-one-chromium-a-closed-proxy-for-pages.md): what those frames load is
  their site's affair, so only its requests and its policy hold it.
- The browser: a title that a script changes after the page has loaded is not shown, since Chromium
  does not tell of it; a PDF does not show; the search engine is T3's, DuckDuckGo, with no setting; a
  window opened by a page of the client's own browser is not followed; a link to write a mail shows
  an error there, since the profile it shares with agents' pages forbids `mailto:`.
- The server's browser, by the server: a key let go comes without its `keyCode` and a repeated key
  without `repeat`, so a game that counts on them believes the key still down; a tab may be opened
  twice when the answer to its opening is lost; a tab that opened another may keep a wrong size until
  a reload. DW2's branch of the server repairs them, and waits for A3
  ([Design and Web](design-and-web.md#dw2--the-browser-and-the-pages-on-the-server-1-to-2-sessions)).
  Even then, a new tab that the owner asks for may open twice when that answer is lost: only a tab
  opened again after a restart is told apart.
- The server's browser of the owner's profile goes on running once its last tab is closed
  ([its memory](measurements.md#the-servers-browser-on-the-graphics-card)): T3 stops only the agents'
  one, after five minutes. Stopping it would sign the owner out of the sites whose log-in lasts as
  long as the browser.
- A site over plain `http` opens in neither browser, `localhost` apart: Chromium 159 refuses it, with
  `ERR_BLOCKED_BY_CLIENT` and no way on. Its own notice, with a button to go on, would show if its
  automatic HTTPS were turned off and the client drew the page of that error. The machine's own
  Chromium policies apply to both browsers, and refuse more.
- The server's browser, rare and not repaired: an animated tab may stay on its first picture when it
  opens in a new browser (5 times in 424), until the page is reloaded; a tab that opens while the
  profile is cleared may stay on "Loading". Both are in T3's code too.
- The test of T3's `ServerBrowserPage.test.ts` whose browser call is refused fails on a machine whose
  Chromium policies ask for HTTPS, before DW2 as after.
- An agent's page whose own files are put in it (DW2, `pageFiles.ts` on the server) has no file that
  a script of its imports by a relative path.
- The server's browser, by the client: a download is held whole in memory, up to 1 GiB, before it is
  saved; an animated page goes on costing while Pluto's window is hidden behind others; what an
  input method is composing is not shown in the page, only what it writes; AltGr is told to a page as
  Alt, and a dead circumflex as `[`; the notice of a finished download covers a corner of the box
  that says a page asks for a file.
- In an agent's page, a link marked `download` shows the file in place of the page.
- A tall page in the chat scrolled faster than the browser draws shows its background for a moment.
  An earlier version of a file in the studio keeps the fit measured on the present one.
- The desktop client's settings file carries no version.
- The egui client misses every accessibility need of the bar: its text is painted, many
  controls outside the settings have no name, most draw no focus ring, a thread is renamed, archived or deleted only by
  the pointer, its primary button's label is at 2.7:1, reduced motion is not followed. The Android
  app's switches and radio buttons do not announce their state and its toasts are not read. The
  uwui client meets the bar ([`uwui-needs.md`](uwui-needs.md)), by the owner's decision of
  2026-11-18.
- The budgets M1.2 found missed ([`measurements.md`](measurements.md)), kept as debt by the owner's
  decision of 2026-11-07: the client at rest, 143 MB against 100 and 3.2 wake-ups a second against
  0; its warm start, 125 ms against 100; the 5,000-message thread, p99 8.5 ms a frame against 4.17;
  the fork at rest, 394 to 892 MB against 80 and 4 to 30 wake-ups a second against 0. M1.4's start
  and Stage 1's audit's figures were taken on a loaded machine and wait for an idle one.
- The desktop does not learn that the machine's network came back: a lost server is then tried at the
  next delay, five minutes at most, or as soon as the window gets the focus. The phone does learn it.
- Before several servers show on the desktop, the sidebar's order (`ui/sidebar.rs`,
  `thread_groups/order.rs`) moves to the core: it is keyed by the thread's id alone, which two
  servers may share.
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
- The settings' dialogs and buttons are drawn by two sets of parts, `tools_settings/parts.rs` and
  `settings_parts.rs`, and by `providers/text_generators/dialogs.rs`: lots built side by side. To
  merge when one of them next changes.
- Three windows of the settings have a fixed width and are cut in a very narrow window: the usage
  prices (768 px), "Publish" and the task editor (576 px).
- `pluto-core` sends a `POST` with a token in two places, `http.rs` and `access/calls.rs`.
- The commit dialog and the question about the default branch have a fixed width, 512 and 576 pixels: a
  narrower window cuts them.
- One Git action runs at a time for the whole client. A repository's result, in a project of several,
  offers no "next action" button: its state is followed only while the details card shows it.
- Runs of empty lines are named in a worktree command to approve, but not in the chat's approval card
  nor on Android.
- A pull request's merge dialog reads the forge again as it opens, and blocks when the target branch
  changed. One that changes while the dialog stays open is not seen: the merge then goes where the
  forge says, since the server never checks the target. The picks of reviewers and labels that wait
  for another write are lost when the page is left. GitLab's tool gives no reason for most
  failures: a refused approval reads "not known". Seen on screen against a Forgejo made for the
  trial only, never against a real forge.
- The code of a pull request: unchanged lines do not expand and images are not previewed. Neither
  the reading nor the merge of a stack was tried on a real forge. A mark or a pending comment made
  less than a second before a crash is lost. Pending comments are kept for 256 pages and never
  pruned when a pull request is merged; past that the oldest go, with a notice. In a narrow panel
  the reason why a comment is held is cut before its commit.
- Issues: read and written against a made-up tracker only, never a real one. GitHub seems to drop,
  without a word, the labels and people of a new issue whose author may not set them: the form says
  "may". A title or a description edited over an issue read long ago goes without a new read, as in
  T3; the characters that a description hides are named for a new issue, not while an existing one is
  edited. A comment on its way when Pluto stops comes back as a draft, without a word that it may have
  been sent. A field that a later version adds to a saved issue or pull request tab is lost when this
  one saves the panel (`ui/issues/opened.rs`).
- A pull request's page still names the threads that a tag hides (`ui/pull_requests/view.rs`), and
  the link of one whose source is not known reads "Linked by you" (`ui/linked_pull_requests.rs`).
  The issues do neither.
- Force stop: a task that begins between the press and the kill ends too, unnamed, since the
  server's request holds only the thread and the run.
- A task sent to a linked machine is a row that opens nothing, and does not say when work began again
  there: the client holds one connection (inventory, 3.17). The Agents panel shows its last task
  rather than the one at work (`ui/subagents/overview.rs`).
- Mathematics: a frame that brings 100 formulas never seen takes 5.1 ms, over the 4.2 ms of a
  240 Hz frame; of it the words take 2.2 ms ([figures](measurements.md#mathematics-in-an-answer)).
  Past 160 KB of LaTeX in one paragraph, or in all, the rest stays as it was written. One short
  formula among the slowest takes 2 to 5 ms: RaTeX cannot be stopped midway. Checked on Linux only.
- A selection dragged past a block of code leaves it out when the line it starts on is narrower than
  the code's indentation, such as a lone "i": egui extends a selection only to texts in the same
  column.
- Long texts are heavy, with mathematics or without: some 400 bytes a character, 2.4 GB for an
  answer of 6.3 MB. Part of it is `center_rows` (`ui/widgets.rs`), which keeps up to 256 old layouts
  whatever they weigh.
- A key pasted in the middle of a sentence is not recognised, as in T3: only one alone on its line,
  or as `NAME=key`. Keys pasted in a message are kept out of it in the composer alone: not in the design brief, the
  comments on a quote or a diff, a pull request's or an issue's fields, a commit message, the
  settings or the Android app. A server that never answers "Secure key" leaves the chip waiting. The
  copies that egui, the socket and the clipboard made of a key are freed, not wiped. A large paste
  still being searched when Pluto quits is lost, and two found in one frame may bear the same name.
  The search of 384 KiB takes 0.1 to 1.3 ms, taken on a busy machine: to measure at rest.
- A screen reader hears the state of answers and requests, the toasts and a thread's error, as T3's
  "Status only"; not yet the messages and steps themselves (a setting of T3's), nor most errors
  inside dialogs and forms. Some controls have neither a name nor a focus ring. No real screen
  reader has been listened to.
- The keys of the older server bind none of F6, Shift+F6, the previous and next turn, and "Cite the
  selection": until the new one, only the palette reaches them.
- The commands shown before an agent's program is installed are copied from T3 v0.1.17's sources: a
  later server that changes a script would run another than the one shown. An addition to
  `pluto-server` that sends the command would settle it.
- What is typed in a sign-in's terminal is wiped where Pluto holds it; the copies of egui, the
  clipboard, the request's JSON and the socket are not. A browser sign-in, or one whose server was
  left before it began, runs until the server's limit. No real sign-in or installation was tried,
  only a made-up agent's.
- When an agent's own sign-in program fails, T3's server says why with the last lines it printed. A
  code that the program showed as it was typed is then in that message, on the page until the next
  try, and in the server's trace (`logs/server.trace.ndjson`).
- After "Change server", a terminal opened on the first server stays still once back on it, and a
  file attached to words not sent yet keeps the upload of the server left. What was typed in a file
  and not saved waits for its own server in memory only: quitting loses it, as it loses what was
  typed in the last 500 ms.
- The client's settings file holds every key, the ones never touched included
  (`save_client_settings`). A default that changes later reaches new installs only: an install
  that saved its settings once keeps the old value, as if chosen. Seen with the follow-up
  behaviour, which became "Steer" on 2026-12-25. To fix by saving only what differs from the
  defaults.
- Reading aloud was never heard: it was tried with stand-ins for the voice service and for
  `pw-play`. What an output may hold and not have played yet (0.15 s for `pw-play`, 0.6 s for
  PulseAudio, `read_aloud/player.rs`) is reasoned, not measured: were it wrong, the marked word
  would run ahead of the voice or trail it. To do: a listen by the owner, then a measure of both.
- Find in thread counts and steps through what the server's search reads (messages, plans,
  questions): a word that is only in a text the agent sent with `send_to_user` is highlighted but not
  counted. The repair is the server's (`ThreadFind.ts`).
- The folds do not follow T3 v0.1.17 on "Continued for…" after a steer, nor on stopped and failed
  turns, which stay open; a cancelled interrupt request still shows; a subagent's wake run stands as
  a turn of its own, where T3 folds it into the turn that launched the subagent.
- "Fork from this response" is not offered under a turn that only sent a text; `/fork` works.
- A turn's diff over 10 MB comes cut from the server, and neither app says so; T3's web app does.
- The phone's lists do not show a failed thread, and it cannot ask for a new title. What waits names the
  kind of request, not its content. Older threads are searched by title only.
- The check of the names for screen readers (`NamesTest.kt`) reads the sources: it skips text fields
  and selected states.
- The alarm that wakes the phone for a finished thread has never run on a phone. After a restart the
  phone remembers only the last request told per thread: an earlier one that comes back is told again.
- A damaged file of the chat space that holds bytes that are no text, or over 1 MB, cannot be copied
  through the server: Pluto never replaces it, and it must be moved by hand.
- Changes of the chat space's files that wait to be saved are lost when Pluto closes. The server has
  no conditional write: two clients that write one file at the same instant can lose a change. A
  rename that the server refuses still reaches the chat project's `project.json`.
- A file edited in the panel, or a ticked task, overwrites what an agent wrote meanwhile, as in T3.
- Terminals marked to stop when the thread settles are forgotten when the client restarts: another
  action may then be typed in one.
- On the phone, an answer that starts a run ignores the agent picked, and its own damaged files are
  replaced without a copy (`pluto-ffi/src/store.rs`).
- The desktop's settings still hold the forms of the agents that left (Ollama's addresses and Brave
  key, two paths), and both clients Ollama's OpenCode companion: the older server runs them. They go
  once the switch (A3) is made.
- A message search that the server refuses shows as nothing found.
- A terminal left open in a chat keeps running on the server, unseen, until the chat is deleted.
- After a restart, a chat that only ever asked for images goes on with a new chat's default model.
- A version of a chat taken back while its message may have arrived stays in the list on a server
  without `sideChats`; one launched just before the client is killed shows as a separate chat, one
  killed between its fork and its message stays, cut short, and the text of one that waits is lost
  with the client, as that of any message being edited.
- A search in the titles of threads tells accents apart: "theme" does not find "Thème sombre". Seen on
  the phone; the desktop's lists compare in the same way, in lower case only.

## The server

- The fork claims Claude's banked resets by reading the OAuth token and account file Claude Code
  stores, under Claude Code's own user agent (`apps/server/src/provider/claudeResetCredits.ts`),
  and its Antigravity probe reads that CLI's client secret and refresh token, mints tokens at
  Google and calls Google's internal API as the client (`antigravityUsageLimits.ts`). Both break
  the rule on other programs' credentials, and the providers' terms forbid such intermediation
  ([ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)): the risk is the owner's accounts. Kept by the
  owner's decision of 2026-11-18; the Rust server ports neither
  ([ADR-0022](adr/0022-the-triage-row-by-row.md)).
- The fork listens on every address, and the ACP and Pi children receive their tokens in
  their environment, readable by the owner's other processes.
- The fork checks the providers' CLIs every 5 minutes, even at rest, and the egui client can no
  longer change the interval (row 19.10 cut its field). The owner chose on 2026-11-10 to keep the
  checks, which show whether each CLI is installed and signed in.
- A Cursor instance already configured on the fork is hidden from the Providers page since M1.4,
  so it can no longer be turned off there, and the fork keeps checking it.
- Pluto's interface shows a native subagent's effort as the parent thread's, not the effort its
  definition sets, which its requests to the model carry.
- The rivals' bench found in today's Pluto at rest after 15 threads
  ([`measurements.md`](measurements.md#the-rivals-bench-m16a)): the egui client wakes 3.3 times a
  second since M1.6b1; every Claude Code session the fork started stays alive, about 1.45 GiB and
  325 wake-ups a second for 15; the fork's titles go through Codex, about 54 KB sent per title
  request.

## The recordings

- The replay into the fork runs only on the owner's machine, held in CI by a stamp
  ([ADR-0025](adr/0025-agents-sessions-recorded-and-replayed.md)). The scenarios' scripted order
  (approve, then interrupt once the tool runs) is checked only on synthetic recordings until the
  owner's real ones exist, and only Claude's sessions are replayed
  ([ADR-0088](adr/0088-grok-through-t3s-grok-build.md)). The agents' CLIs are not yet pinned as
  [ADR-0075](adr/0075-plutos-nix-packages-and-the-engines-clis.md) decides (from Stage 3):
  recordings use the CLIs on the owner's PATH, and their versions are read from the frames. The roadmap's grid of tests on recorded sessions also
  wants steering, the plan and usage, which no scenario records yet. The scan misses an opaque token longer than
  200 characters under an ordinary key, and a `password=` split across streamed deltas.
- Mutation testing has run over `crates/pluto-recording`'s `mask.rs` and `scan.rs`, each left
  with only equivalent mutants, named in their tests, and over `wait_for_agent` (M1.7); the
  crate's other files, about 430 mutants, have not run.
- `shellcheck` is not in the Nix shell, so the recording, replay and bench scripts are not linted.

## The rivals' campaigns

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

## Windows and macOS

- On macOS, the fake model's stream drifts from its pace when an answer leaves in pieces: the
  Anthropic and Chat Completions answers of a tool-only segment take 550 to 790 ms where the
  script asks about 350, the others about 400
  ([issue #1](https://github.com/Slime-Corp/Pluto/issues/1)). The test that measures it,
  `a_segment_with_only_a_tool_takes_the_same_time_on_every_api`, is ignored on macOS alone, by the
  owner's decision of 2026-12-13. To fix before the bench runs on macOS (Stage 8), the test then
  run there again.
  A second test, `many_pieces_take_the_paced_time_without_drift`, failed once on CI's macOS on
  2026-12-14 (commit 43c7f31) and passed when the job ran again: the same drift, not ignored, which
  the owner decides.

