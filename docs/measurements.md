# Measurements

The figures measured against the budgets, with how each was taken. The product's budgets are in
the [ROADMAP](ROADMAP.md)'s quality bar, a milestone's own in its [PLAN](PLAN.md) entry; this file
holds what was measured, and when.

## The check

Budget: `scripts/check.sh` takes at most 20 minutes, locally and in CI with its cache
([M1.1](history.md#m11--under-the-method)). A CI run without the cache, the first of a branch or after
GitHub drops a cache unused for a while, may take longer: the owner accepted about 30 minutes on
2026-11-07.

| Where | Build | Duration | Date |
|---|---|---|---|
| The owner's desktop, 16 threads | cold: an empty `target/`, crates already downloaded | 5 min 50 s | 2026-11-07 |
| The owner's desktop, 16 threads | warm: nothing changed since the last run | 7.8 s | 2026-11-07 |
| The owner's desktop, 16 threads | `--apk` in `nix develop .#mobile`: the Kotlin tests and the APK added, the desktop's build warm | 3 min 56 s | 2026-11-07 |
| CI, `ubuntu-24.04`, private repository | cold: no cache | 30 min 07 s, accepted | 2026-11-07 |
| CI, `ubuntu-24.04`, private repository | cold: the first run on `main`, no cache for it | 23 min 01 s; the job 23 min 46 s | 2026-11-07 |
| CI, `ubuntu-24.04`, private repository | warm: the cache of the run before | 1 min 51 s; the job 3 min 00 s | 2026-11-07 |
| CI's Android job, `ubuntu-24.04` | cold: no cache, `--apk` in `nix develop .#mobile` | 29 min 03 s; the job 29 min 53 s | 2026-12-13 |
| CI's Android job, `ubuntu-24.04` | warm: the cache of the run before | 6 min 12 s; the job 7 min 38 s | 2026-12-13 |

How: the wall time of `nix develop --no-update-lock-file --command scripts/check.sh`, the Nix
shell already built; cold with `CARGO_TARGET_DIR` set to an empty directory. In the cold run,
clippy's build took 2 min 13 s, and most of the rest went to building the tests. cargo-deny
fetches the advisory database each time, which needs the network.

In CI, the script's step of the workflow, from its log
([run 42337377344](https://github.com/Slime-Corp/Pluto/actions/runs/42337377344), commit
`8d3761a`): the Nix shell 35 s, clippy 8 min, building and running the tests 21 min 30 s, cargo-deny
and the links 3 s. Saving the cache took 35 s more. Most of the time goes to the dependencies,
built at `opt-level = 2` (`[profile.dev.package."*"]`, then in the one `Cargo.toml`, now in each
workspace's) on a runner far smaller than the desktop.

The first run on `main` ([run 42340373676](https://github.com/Slime-Corp/Pluto/actions/runs/42340373676),
commit `d0d79f5`) restored no cache: a run restores only those of its own branch and of the default
branch, and every run before it was on another branch.

The warm run ([run 42339784714](https://github.com/Slime-Corp/Pluto/actions/runs/42339784714),
commit `c0d0671`): restoring the cache 59 s, the Nix shell 38 s, clippy 17 s, the tests 54 s,
cargo-deny and the links 2 s.

CI's Android job ([ADR-0049](adr/0049-the-android-app-checked-in-ci.md)), its first run
([run 49047646417](https://github.com/Slime-Corp/Pluto/actions/runs/49047646417), commit
`2f2498e`), no cache: the mobile Nix shell, with the SDK and the NDK, 3 min 25 s; clippy 4 min;
the tests 11 min; the Kotlin tests 6 min 22 s, most of it Gradle's first downloads; the APK
3 min 49 s; saving the cache 40 s. It fits the job's limit of 60 minutes by half.

Its first warm run ([run 49052268591](https://github.com/Slime-Corp/Pluto/actions/runs/49052268591),
commit `3004ee3`): restoring the cache 1 min 10 s; the mobile Nix shell 1 min 54 s, the SDK and
the NDK fetched again since the Nix store is not cached; clippy 11 s; the tests 41 s; the Kotlin
tests 1 min 03 s; the APK 2 min 16 s.

### Before and after the split (M2.0a)

The frozen code moved to a workspace of its own
([ADR-0053](adr/0053-the-frozen-code-in-a-workspace-of-its-own.md)): `scripts/check.sh` now checks
two workspaces in turn, and CI gained jobs on Windows and macOS
([ADR-0056](adr/0056-the-checks-and-ci.md)).

| Where | Build | Before | After | Date |
|---|---|---|---|---|
| Steam Deck, 8 threads | warm: nothing changed since the last run | 28 s, disturbed: the load rose from 2.9 to 8.3 | 52 s, the load from 2.9 to 3.8 | 2026-12-13 |
| CI, `ubuntu-24.04` | warm: a cache of the run before | the script 1 min 26 s; the job 3 min 11 s | the script 1 min 49 s; the job 5 min 22 s | 2026-12-13 |
| CI's Android job, `ubuntu-24.04` | warm: a cache of the run before | the script 7 min 45 s; the job 8 min 52 s | the script 6 min 33 s; the job 7 min 49 s | 2026-12-13 |
| CI, `windows-2025` | the root's portable crates, cold | none | the tests 42 s; the job 43 s | 2026-12-13 |
| CI, `macos-15` | the root's portable crates, cold | none | the tests 27 s; the job 45 s | 2026-12-13 |

How: on the Steam Deck, the wall time of `nix develop --no-update-lock-file --command
scripts/check.sh`, the build warmed first and the run started once the load fell under 3; other
sessions loaded the machine meanwhile, so the figures are an order of size, not a comparison to the
second. The after run adds a second clippy and test pass and two more `cargo deny` runs, each
fetching the advisory database. In CI, before: [run
49102716324](https://github.com/Slime-Corp/Pluto/actions/runs/49102716324) and [run
49102716320](https://github.com/Slime-Corp/Pluto/actions/runs/49102716320), commit `09861c0`; after:
[run 49109305542](https://github.com/Slime-Corp/Pluto/actions/runs/49109305542) and [run
49109305520](https://github.com/Slime-Corp/Pluto/actions/runs/49109305520), commit `83526ad`, whose
caches came from `main`'s through their keys' prefix, and, for Windows and macOS, [run
49131962621](https://github.com/Slime-Corp/Pluto/actions/runs/49131962621), commit `022d0a0`. All
fit the budget of 20 minutes. The run after the root's build profile came back took 9 min for the
script: the caches' keys held the lock files alone, so a cache built with the old profile was
restored and rebuilt at every run. The keys hold both workspaces' manifests since.

## How the client and the fork are measured

`scripts/measure.sh`, in `nix develop .#measure`, with `scripts/fixture-server.sh` running, takes
every figure below except the database's ([ADR-0014](adr/0014-how-today-is-measured.md)). Its head
says what each step does; it writes its raw output to `/tmp/pluto-measure`. The client runs in a
headless Yuna that draws on the card (`agent-headless --gpu`), 1920 × 1080 at 60 Hz and scale 1,
which gives its window its place, with a throwaway home and session bus; turns are blocked. The
figures dated before 2026-12-25 come from a headless weston, in the window's own size, 1440 × 900.
The frame bench, `frozen/examples/bench.rs`, runs without a window, in a screen of 1440 × 900 points
at scale 1, and counts each frame's CPU time only: neither the GPU's work nor the compositor's. A
window of the high tier's 3840 × 2160 lays out more rows a frame, so the costs there are likely
higher than these.

The fixture, since M1.2: the threads of before, plus "Fil de 5 000 messages" (2,500 turns of a
prompt, a command and a Markdown answer with a list, a code block and a table), and "Flux 01" to
"Flux 15", three turns each, for the streams (`scripts/seed-fixture.mjs`).

Every figure of the sections below, unless dated otherwise: the owner's desktop, the high tier,
2026-11-07, the client at `d0d79f5` with M1.2's measuring hooks. **Those dated 2026-12-26** are the
script's whole run on the repaired client, `903af15`, against the server on T3 v0.1.17
(`628be0b76c3`), under Yuna. The machine was not at rest, its load average going from 5 to 16 on
account of other work: the memory and the wake-ups hold, the times are indicative and may be too high.

## The client at rest

Budget: 0 frames and 0 wake-ups of its own a second; at most 100 MB resident with 15 threads open.
At rest here: the 15 "Flux" threads and the 5,000-message one opened in turn, 5 seconds to settle,
then 60 seconds counted (12 to settle since 2026-12-25: the composer's text cursor blinks for ten).
The long thread is held as it opens, on its last ten turns. Timers of a longer period, such as the
core's five-minute retention of threads left, fall outside the 60 seconds.

| What | Today |
|---|---|
| Frames | 4 in 60 s, one of them the measurement's own: 0.05 a second |
| Wake-ups | 3.2 a second: AccessKit's D-Bus thread `blocking-1` 2.0, the core's connection thread 1.1, the clipboard's 0.07, the interface's thread 0.05 |
| Resident | 143 MB: 95 MB of mapped files, 48 MB anonymous |
| The heap, live | 34 MB (32.1 MiB), split below |

Of the 4 frames, one is the measurement's own timer; which of the client's 46
`request_repaint_after` calls (counted in `frozen/src/`) asked for the 3 others is not known. The
connection thread's wake-up a second is gone since 2026-12-25: it woke 3 times in 32 s, a thread open
on the fixture's server v0.1.17 (`/proc`'s voluntary switches, a debug build). `blocking-1` belongs to
zbus, which only AccessKit, egui's accessibility, brings in; it woke as often in the first runs,
before the sandbox had a session bus of its own, as with one.

On 2026-12-25, under Yuna, at the commit that moved the measure there, 20 seconds of rest on a loaded
machine: 4 frames, 2.7 wake-ups a second (`blocking-1` 2.0, the clipboard's 0.28, the connection 0.22,
the interface's thread 0.22), 147 MB resident.

On 2026-12-26, 60 seconds: 7 frames, 2.7 wake-ups a second (`blocking-1` 2.0, the interface's thread
0.36, the connection 0.19, the clipboard's 0.19), 149 MB resident with 20 threads (102.5 MB of
mapped files, 46.7 MB anonymous), 31.4 MiB of live heap split as below within 0.3 MiB a row. The
features added since November cost nothing at rest; the 100 MB budget is still missed.

The mapped files are the binary, 74.5 MB unstripped, and the libraries, the GPU driver's among
them. The anonymous memory is the heap, plus the allocator's slack, the threads' stacks and the
driver's own mappings.

The heap at rest, by what holds it (heaptrack, `heap_split` in the script):

| What holds it | MiB | Share |
|---|---|---|
| Fonts: their files, read and copied, and the glyph atlas | 12.69 | 39.6 % |
| Syntax highlighting: syntect's syntaxes and their compiled expressions | 8.12 | 25.3 % |
| The GPU driver and wgpu, their CPU side | 6.35 | 19.8 % |
| Text laid out (egui's galleys) | 1.84 | 5.8 % |
| The timeline and the server's state | 1.65 | 5.1 % |
| Images and icons | 1.04 | 3.2 % |
| The rest | 0.37 | 1.1 % |
| In all | 32.05 | |

The fonts' share holds the same bytes several times: `install_fonts` (`frozen/src/theme.rs`) reads
font files, then egui copies each one again (`blob_from_font_data`, 4.9 MiB). The timeline's share
is small because each thread opens on its last ten turns.

## The start

Budget: the first useful frame warm in 100 ms, cold in 500 ms, high tier. The first useful frame is
the first one drawn with the server's projects and threads; its time ends when its painting does,
before the compositor presents it.

| Part | Warm | Cold |
|---|---|---|
| Before `main`: the binary loaded and linked | 2.0 ms | 11.4 ms |
| From `main`: the window and the GPU ready | 66 ms | 125 ms |
| From `main`: the first useful frame painted, median of 10 | 123 ms | 184 ms |
| In all | 125 ms | 195 ms |

Warm is a start after the last one, every file cached. Cold drops from the page cache every file the
client maps, those other programs map excepted; it is not a reboot. Files the client reads without
mapping them stay cached: the system's symbol fonts read by `frozen/src/theme.rs`, the `fc-match` it
runs, fontconfig's caches. The cold figure is therefore optimistic. Between the GPU ready and the
useful frame, the frame bench's `startup` lines put 19.5 ms in `App::new` and 31 ms more until the
shell is shown: the connection and the server's first answers. (In the run before, the frame bench
ran before anything had filled the throwaway home's font cache: `App::new` took 212 ms. The script
now starts the client once first.) In each of two runs of the script, two warm starts of ten painted
it near 330 to 365 ms, and one cold start once. Their likely cause, not proven: a probe of the
frames' times found the frame after the useful one beginning 183 ms after it, its own CPU work done
in 5 ms, which points at that headless weston's pacing. The median is not moved by them.

On 2026-12-26: the first useful frame 158 ms after `main` warm, 183 ms cold; before `main` 2.5 ms
and 12.7 ms; `App::new` 21 ms, the shell shown at 46 ms. Warm is 35 ms slower than in November. The
load, the change of compositor or the client may each be the cause: not separated.

## A long thread and streams

Budget: 5,000 messages scroll at the display's rate, p99 within 4.17 ms on the high tier and 16.7
ms on the HP; 15 threads streaming at once, no frame over budget at p99. The frame bench's figures
are each frame's UI pass in milliseconds, at 1440 × 900; tessellation adds 0.1 to 0.4 ms.

| Scenario | p50 | p99 | max |
|---|---|---|---|
| The 60-turn thread, scrolled | 0.47 | 0.88 | 1.84 |
| The 5,000-message thread, its pages loading | 2.76 | 15.27 | 28.09 |
| The 5,000-message thread, scrolled at 120 points a frame | 7.07 | 8.52 | 14.16 |
| 15 streams, the open thread "Flux 01" | 0.49 | 2.41 | 3.24 |
| 15 streams, scrolling meanwhile | 0.47 | 3.63 | 7.14 |
| 15 streams, the 5,000-message thread open | 0.51 | 1.74 | 2.40 |
| 15 streams, the 5,000-message thread open and scrolled | 0.54 | 3.54 | 5.53 |

The streams replay what a server sends while 15 threads run: the open thread's answer grows ten
times a second to 15,000 characters, and the 14 others' sidebar rows change as often, 150 events a
second in all. The owner's busiest day averaged about one event a second
([the database](#the-forks-database)). The frame bench resident at its end: 256 MB, the 5,000
messages loaded. Loading all their pages took 22.4 s in this run and 5.0 s in the one before; where
that time goes, the fork or the client, is not known. The loading row's p99 also depends on how
many cheap frames fall between two pages.

The long thread misses its budget: scrolling it costs 7 to 8.5 ms a frame, against 0.5 ms for the
60-turn thread; loading its pages costs up to 28 ms a frame. The streams stay within it.

On 2026-12-26 the long thread scrolls within its budget, some five times faster, and all its pages
load in 1.3 s; only the frames that load them go over it:

| Scenario | p50 | p99 | max |
|---|---|---|---|
| The 60-turn thread, scrolled | 0.32 | 0.72 | 0.79 |
| The 5,000-message thread, its pages loading | 0.82 | 11.74 | 13.36 |
| The 5,000-message thread, scrolled at 120 points a frame | 1.26 | 1.70 | 2.11 |
| 15 streams, the open thread "Flux 01" | 0.31 | 2.10 | 2.32 |
| 15 streams, scrolling meanwhile | 0.28 | 3.73 | 4.01 |
| 15 streams, the 5,000-message thread open | 0.32 | 1.65 | 1.99 |
| 15 streams, the 5,000-message thread open and scrolled | 0.33 | 2.33 | 3.08 |
| 15 streams, two threads side by side, scrolled | 0.49 | 4.46 | 7.41 |

Two threads side by side miss 4.17 ms by a little at p99 when scrolled; alone they stay at 1.93. The
frame bench ends at 457 MB resident, against 256 in November; it now runs more scenes (settings, a
diff, a file, two threads side by side), and what holds the rest is not known.

Until 2026-11-07 the bench turned the wheel to each thread's end before measuring it, to work
around a fault of the client since fixed ([CHANGELOG](../CHANGELOG.md)). It no longer does. Run
alternately three times on the desktop at rest, with the fix, the long thread scrolled at a p50 of
7.60 to 7.68 ms with that step and 7.50 to 7.67 ms without: no difference. Without the step, the
streams' answer is on screen in 594 of 600 frames, and was in none before the fix; why the 6 others
miss is not known. The streams' times stay within the table's.

### Mathematics in an answer

Measured on 2026-12-25 on the owner's machine, in the tests' harness (no window), an optimised build,
load average 8: provisional. The words are drawn in both cases; "off" is with "Render math" off.

| Formulas new to a frame | Off | On, that frame | On, the next |
|---|---|---|---|
| 20 | 0.94 ms | 1.68 ms | 0.06 ms |
| 100 | 2.2 ms | 5.1 ms | 2.6 ms |
| 500 | 6.7 ms | 12.6 ms | 13.1 ms |

The worst single formula found (`\cancel` over a rule, 5 KB of LaTeX, 3840 x 2160) takes 4.4 ms of a
frame, against 190 ms before drawing had a budget. What draws the formulas is held to 32 MB.

## A frame of a long-time user

2,600 threads, about what the owner's server holds after three months, and a 1440 x 900 window. The
processor time of a frame without its drawing on the card: the best of five rounds' medians, in
release, on 2026-12-25, on a desktop loaded by other builds.

```sh
cargo test --release --manifest-path frozen/Cargo.toml -p pluto --lib long_time_user -- \
    --ignored --nocapture
```

| Page | Before, at `046e83e` | After |
|---|---|---|
| A new thread | 25.6 ms | 0.13 ms |
| A new thread, a thread changing before each frame | 25.7 ms | 0.86 ms |
| An open thread | 0.97 ms | 0.13 ms |
| An open thread, a thread changing before each frame | 1.4 ms | 0.87 ms |

The new-thread page looked for the last project used in every thread, 57 times a frame. A changed
thread has the index of the threads and the sidebar's rows made again: 0.7 ms.

While an agent thinks and nothing comes from the server, the window draws 14 times a second, the
pace of its label. It asked for about 27 before, as the owner's client was seen to draw (28 a second,
35 to 40 % of a core); while a worktree is made, 60, against the screen's 240.

## Agents' pages held

What keeping an agent's page to its hosts costs
([ADR-0109](adr/0109-one-chromium-a-closed-proxy-for-pages.md)), on 2026-12-25: Chromium 159, headless,
its processes' own share of memory (PSS) summed.

| Where the pages live, beside a browser's tab | One page | Five pages |
|---|---|---|
| In the tab's own context | 438 MB | 474 MB |
| Each in a context of its own, with a closed proxy | 477 MB | 665 MB |
| In a second Chromium | 620 MB | 657 MB |

The client is between the first two lines: agents' pages of one server share a context, and each MCP
app that declares other hosts has its own.

## A tall page

A page of 800 x 20,000 CSS pixels at a scale of 1.5, on 2026-12-25, on a machine loaded by other
builds (load 20): the figures compare, they are not a reference. The client has the browser draw a
part of the page, twice the height of what is seen (`frozen/src/preview/window.rs`).

| What | The whole page | The part around what is seen |
|---|---|---|
| Pixels in a frame | 36 million | 1.6 to 3.2 million |
| A still (`Page.captureScreenshot`) | 849 ms | 56 to 75 ms |
| The first frame after a jump elsewhere in the page | not measured | about 40 ms |

## At rest, with a page and a browser tab open

The client in Yuna, 3840 x 2160 at 240 Hz and a scale of 1.5, its server a disposable one, on
2026-12-25, 15 to 20 seconds each, on a machine loaded by other builds. The composer's caret, which
blinks twice a second while it has the keyboard, is left out: the page has it.

| What is open | Frames | Wake-ups of the client | Wake-ups of its Chromium |
|---|---|---|---|
| A page of 13,000 pixels in the chat | 0 in 15 s | 3.7 a second: AccessKit 2.2, the connection 1.2, others 0.3 | 14 a second |
| The same page and a tab of the server's browser | 1 in 20 s | 5.2 a second: AccessKit 3.3, the connection 1.7, others 0.3 | 4 a second |
| The same, the tab on an animated page and its panel closed | 0 in 10 s | 1.2 a second: the connection | 6.5 a second |

Neither the page nor the tab adds a wake-up: the client's are those of [the client at
rest](#the-client-at-rest), more on a loaded machine, and the threads that follow Chromium and the
server's browser have none. On screen, that animated page draws 7.6 frames a second, as many as the
server sends; closed, its stream is paused. The one frame is the age of the threads in the sidebar. Chromium's are
its own timers.

## The server's browser on the graphics card

The browser that the server runs, before and after DW2's branch of the server
([Design and Web](design-and-web.md#dw2--the-browser-and-the-pages-on-the-server-1-to-2-sessions)), on
2026-12-25: `scripts/server-browser-bench.mjs` against two disposable servers, in turn, for a panel of
1000 x 1300 points at a scale of 1.5, which is 1500 x 1950 pixels. Budget: 30 frames a second or more
in a scroll and 60 ms or less from a click to its frame, at the panel's full definition.

| What | Processor idle during the run | Scroll, frames a second | Its definition | Click to its frame, median and 95th percentile | Animated page, frames a second |
|---|---|---|---|---|---|
| Before | 76 % | 26.8 | 831 x 1080 | 47 and 85 ms | 30.2 |
| Before, frames asked at the panel's definition | 71 % | 24.0 | 1500 x 1950 | 45 and 62 ms | 26.3 |
| After: the same, on the graphics card | 73 % | 30.3 | 1500 x 1950 | 44 and 49 ms | 30.3 |
| Before | 51 % | 25.1 | 831 x 1080 | 64 and 114 ms | 30.0 |
| Before, frames asked at the panel's definition | 41 % | 21.3 | 1500 x 1950 | 56 and 114 ms | 14.8 |
| After: the same, on the graphics card | 47 % | 30.1 | 1500 x 1950 | 51 and 95 ms | 30.3 |

The budget is met. The machine was never at rest, since other sessions built on it: the first three
rows are the calmest runs, one after the other, the last three are disturbed. With the processor busy
throughout, the browser misses the budget after as before: 6.6 frames a second and 221 ms in the
worst run. T3 sends no more than one frame every 33 ms (`SCREENCAST_ACK_INTERVAL_MS`), so 30 is also
the ceiling; 16 ms gave 47 frames a second in one run, and was not kept, since the budget does not
need it.

| Memory (PSS), in one run each | Before | After |
|---|---|---|
| A tab open: the server, and its browser | 86 and 386 MB | 155 and 267 MB |
| Five minutes after the last tab closed: the server, and its other processes | 158 and 65 MB | 147 and 47 MB |

The server's own share depends on what it did before, not on the browser. Most of what is left after
five minutes is the browser of the owner's profile, which T3 does not stop
([debt](debt.md)); swapped memory is not counted.

## The fork

Budget: at most 80 MB resident at rest, agents' processes and Chromium excluded; 0 wake-ups of its
own.

| Which fork | Resident | Threads | Wake-ups a second |
|---|---|---|---|
| The fixture's, before the client, served nothing since its start | 394 MB | 13 | 4.4 |
| The fixture's, restarted, a minute idle (by hand, before the script read it) | 474 MB | 13 | not counted |
| The fixture's, after serving the measurements | 889 to 892 MB | 13 | 6 to 30 over five readings, the main thread most |
| The owner's service, up an hour, five agents' processes attached | 455 MB | 13 | 228: the main thread 133, libuv's workers 85 |

The fixture's fork keeps the memory of what it served: the 5,000-message thread's pages above all.
Right after the import that builds the fixture it held 300 MB more, which is why
`scripts/fixture-server.sh` restarts it. The owner's service was in use, so its figure is not one at
rest; it was read from `/proc/<pid>/status` and `pidstat` only. Its agents' processes held 1.1 GB
more.

## The fork's database

`statev2.sqlite` of the owner's fork, 2,990,153,728 bytes (2.79 GiB) on 2026-11-07, examined on a
copy taken with `sqlite3 -readonly … ".backup"`, then deleted. Only its tables' sizes and the kinds
and sizes of its rows were read.

| Part | Tables | Indexes | In all |
|---|---|---|---|
| The event log, `orchestration_events` | 1,597 MiB | 318 MiB | 1,915 MiB, 67 % |
| The projections, `orchestration_v2_projection_*` and the turn items' positions | 770 MiB | 157 MiB | 927 MiB, 33 % |
| Everything else | 4 MiB | 4 MiB | 8 MiB |

The event log holds 508,717 events of 596 threads; their payloads weigh 1,035 MiB, their metadata
104 MiB. By kind:

| Event | Events | Payloads | Average |
|---|---|---|---|
| `turn-item.updated` | 222,462 | 708 MiB | 3.3 KB |
| `node.updated` | 132,501 | 123 MiB | 1.0 KB |
| `provider-turn.updated` | 70,971 | 67 MiB | 1.0 KB |
| `message.updated` | 23,049 | 57 MiB | 2.6 KB |
| `subagent.updated` | 17,778 | 25 MiB | 1.5 KB |
| `context-handoff.updated` | 128 | 14 MiB | 112 KB |
| The other kinds | 41,828 | 42 MiB | |

What fills it:

- **Every update repeats the whole item.** The 104,891 turn items were written 222,462 times: an
  item's states before its last weigh 299 MiB, its last 409 MiB. The projections then keep the last
  state a second time, 554 MiB of turn items.
- **Tools' output.** Command runs, MCP tools and file changes are 313 MiB of the projected turn
  items; one MCP tool's output weighs 1 MiB.
- **Reasoning while it runs**: 126 MiB of `reasoning` items in their running states, superseded by
  their final text.

Its growth: nearly every event was written in the last 12 days of use, since the fork imported
the history (3,670 are older). Those days wrote about 95 MiB of payloads and metadata a day, 198
MiB on the busiest. The whole file laid over them, indexes and projections included, is about 240
MiB a day. The threads hold 17,053 messages; the longest thread 3,785.

## The server on T3 v0.1.17

The server's next version, `pluto-0.1.17` at `efe4a1f126`, on 2026-12-24 ([A1](PLAN.md#a1--the-server-on-v0117)),
on a migrated copy of the owner's database, cut off from the network and with no agent reachable.

| What | Before | After |
|---|---|---|
| The database | 18.97 GB, read from the live file's size the same day, not from the copy | 19.30 GB: about 2 % more |
| The package in the Nix store | 379 MB | 604 MB; 997 MB before other platforms' libraries and the web client's maps were left out |

- **The migration**: 102 steps, from 62 to 164, in 1,096 s, the copy on the network disk and the
  machine loaded by builds. It is an upper bound for the switch, not its duration.
- **The start**: ready in 12.9 s the first time after the migration, 1.3 to 1.4 s the next times.
- **Memory**: 353 MB resident for its first 25 seconds, 278 MB after 45 s, and 2 MB for T3's resource
  monitor. That is under the old server's figures [above](#the-fork), and far over the budget of
  80 MB, which this architecture does not reach: Node and T3's code are most of it.
- **At rest on the fixture**, on 2026-12-26 at `628be0b76c3`: 298 MB resident before the client, 323
  MB after serving every measurement, where the old server went from 394 to about 890. The Node
  process that starts its commands holds 65 MB more, then 80. 17 threads, 10 to 11 wake-ups a second
  for a budget of 0, half of them the main thread's (the old server: 4.4).
- **What it adds to the package**: T3's local speech, `onnxruntime-node` and `transcribe-cpp`,
  111 MB on Linux.
- **The client's decoding**: the 15 projects and 2,294 threads of the shell, then 57 threads of ten
  provider instances opened: no failure, and none of their 1,901 items unknown.

How: the server and a program that opens threads with `pluto-core` run in one `bwrap --unshare-all`
sandbox whose home is the copy; the time is from the start of the process to the first answer of
`/.well-known/t3/environment`; the memory is `VmRSS`.

### What fills the database

The same migrated copy, read on 2026-12-25: 17.98 GiB, no free page. Its oldest thread is of
2026-10-04: it grew that much in under three months.

| What | Size | Rows |
|---|---|---|
| The event log, `orchestration_events` | 9.9 GiB, and 2.2 GiB of indexes | 2,779,753 events of 2,602 streams |
| The items of the conversations, `orchestration_v2_projection_turn_items` | 2.9 GiB, and about 1.3 GiB of indexes | 570,961 |
| The nodes of the runs, `orchestration_v2_projection_nodes` | 0.9 GiB, and 0.25 GiB of indexes | not counted |
| The items' positions and the messages | 0.5 GiB with their indexes | not counted |

The items' text by kind of thread: 1,285 MiB for the 1,811 threads of subagents, 570 MiB for the
483 others, 222 MiB for the 286 deleted threads, whose content the old server never removes.
Commands' output is 1,019 MiB of it, reasoning 392 MiB.

- **What the new server's pruning would keep of the event log**: about 14,000 events and 17 MiB of
  the 6,645 MiB of their text, counted with the rule of `ProjectionMaintenance.ts` (the last event
  of each stream, a thread's creation, a run still running), without the prompts it also keeps. So
  about 12 GiB of the 18 would go, and the database would be near 6 GiB once the space is given
  back. This is an estimate: the pruning and the reclaim were not run.
- `pluto-server doctor --dry-run` on the copy says "17.98 GiB, 0 KiB reclaimable": it counts the
  pages already free, not what the pruning will free.
- Not checked: whether deleting a thread removes its subagents' threads in the new server.

How: `sqlite3` on the copy opened read-only and immutable; sizes from `dbstat`, text from
`length(payload_json)`.

## The cuts of M1.4

The client before and after [M1.4](history.md#m14--the-cuts) removed what the triage cut, on the
desktop, by `scripts/measure.sh` on the fixture, as above: before at `86a601b`, after at `d688416`,
on 2026-11-10. The code loses about 7,500 lines of Rust net (9,089 removed, 1,628 added).

| What | Before | After |
|---|---|---|
| Frames at rest | 4 in 60 s | 4 in 60 s |
| Wake-ups at rest | 3.25 a second: `blocking-1` 2.03, the connection 1.10 | 3.28 a second: `blocking-1` 2.00, the connection 1.07 |
| Resident at rest | 139.5 MB: 92.8 MB mapped files, 46.6 MB anonymous | 139.4 MB: 92.8 MB mapped files, 46.5 MB anonymous |
| The heap at rest | 32.09 MiB | 32.19 MiB |
| The binary | 74,669,104 bytes | 73,913,504 bytes, 58,967,912 stripped |

The cuts leave memory and wake-ups where they were: what they removed was code never run at
rest, and the heap is the fonts, syntax highlighting and the GPU driver's, as before. The binary
loses 0.76 MB, 1 %. The wake-ups differ within the noise of one run.

The start is not compared. On the second run the machine was loaded by other builds, and the
first useful frame came after 1.7 s in the median, against 150 ms before. Run in turn in the same
sandbox, the client of `86a601b` and that of `d688416` both took 0.7 to 2.3 s, a start of the one
as slow as a start of the other. That shows the load dominated, not that the cuts left the start
unchanged. The start is to be measured again on an idle machine. The binary's stripped size before
the cuts was not taken.

## The rivals' bench, M1.6a

Pluto and two rivals measured in the rivals' bench on 2026-11-11, on the desktop, by
`scripts/rivals/run.sh` at `5448eb6` ([its README](../scripts/rivals/README.md),
[ADR-0026](adr/0026-the-rivals-measured-how.md)): each run in a sandbox of its own, a headless sway
at 3840 × 2160 on the GPU, the fake model's workload (`workload.json`), `pluto-measure` sampling
the subject from outside once a second. By the owner's choice of 2026-11-11, three runs a figure
rather than ADR-0026's five, the later ones resting 5 minutes rather than 10: the first runs'
figures varied by less than 1 %. The median, then the range in brackets; a run left out is
counted beside the runs kept.

| Subject | Version | What runs |
|---|---|---|
| Pluto | client `04087f4` (sha256 `5f6e1b236f488fae`), the fork `pluto-server` 0.1.0 | the egui client and the fork; Claude Code 2.1.311 as its agent; Codex 0.164 writes the threads' titles |
| T3 Code | 0.1.8, the vendor's AppImage (sha256 `e117698be4cc59e5`), through nixpkgs' `appimage-run` | Electron, its bundled server; Claude Code 2.1.311 as its agent |
| Zed | 1.27.0, the vendor's archive (sha256 `719f6bf649ea8d87`), in the same FHS environment | Zed's own agent, on an Anthropic-compatible provider |

The machine: kernel 7.3.1, Mesa 26.2.6, governor `powersave` with `balance_performance`. Every
subject's defaults are kept, except: telemetry off where a documented switch exists (T3 Code, the
fork, Claude Code, Zed), Zed's tools allowed without asking and its worktrees trusted, and two
shortcuts of the bench's own in Zed's keymap. Every run kept rendered on the GPU. The runs'
folders are kept on the desktop, under `/tmp/pluto-rivals/`, gathered in `m16a-final/`.

### At rest

15 threads each ran a short turn of the script (a command, a file read, a Markdown answer of
about 1 KB), then the subject rested, 10 minutes in the first two runs, 5 in the third. Each
run's `measured.png` shows its window: Pluto, its new-thread view with the composer focused and
the 15 threads in its sidebar; T3 Code, its "What should we work on?" view; Zed, its agent panel
with the last thread. Memory is the headline figure: private memory, swap and GPU memory, summed
over every process ([ADR-0026](adr/0026-the-rivals-measured-how.md)); PSS beside it. A run is left
out when the rest of the machine used more than 0.6 of a core meanwhile.

| Subject | Runs kept (left out) | Its memory, MiB | Its PSS, MiB | Its wake-ups a second | Its processor, cores | The agents' memory, MiB | The agents' wake-ups a second | Frames a second |
|---|---|---|---|---|---|---|---|---|
| Pluto | 2 (1) | 703 (703–704) | 397 (397–398) | 36.5 (36.4–36.5) | 0.0086 | 1,450 | 323 (323–324) | 4.85 |
| T3 Code | 3 (0) | 800 (796–802) | 676 (663–679) | 34.5 (34.2–35.8) | 0.0026 | 1,453 (1,451–1,531) | 327 (306–329) | 0 |
| Zed | 2 (1) | 514 (512–516) | 222 (212–233) | 181 (180–182) | 0.0017 | none apart | none apart | 0 |

Frames are counted in runs of their own (`FRAMES=1`, 120 s), one a subject.

Read beside it:

- Pluto's share is its client, 399 MiB (337 of it GPU memory, 62 private; resident 123 MiB) and
  30.7 wake-ups a second, and the fork, 303 MiB private (resident 341 MiB) and 5.8 wake-ups a
  second. The client's resident memory is near M1.2's 143 MB ([the client at
  rest](#the-client-at-rest)); the fork's is below M1.2's 394 to 892 MB ([the fork](#the-fork)),
  which served the fixture's larger history. They do not calibrate the bench against M1.2: the
  states differ, M1.2's client having no text field focused and a fixture of 5,000 messages.
- The client is the only subject that draws at rest, about 5 frames a second: the logo's moon,
  found and made still by [M1.6b1](#the-rivals-bench-m16b1-provisional).
  Its wake-ups are its main thread, 14.8 a second, and its clipboard thread (`smithay-clipboard`),
  12.8; then AccessKit's 2.0 and the connection's 1.1, as in M1.2.
- GPU memory weighs most: Pluto's client 337 MiB, T3 Code 287, Zed 325.
- Every Claude Code session stays alive at rest, in Pluto as in T3 Code: 15 sessions, about
  1.45 GiB and 325 wake-ups a second, most of them a thread named `HeapHelper`.
- Zed's own wake-ups are its main thread, about 102 a second, and a thread named `Timer`, 28.

### 15 threads streaming

15 threads started the script's long turn (about three minutes of Markdown at 60 tokens a second,
after a command); once the fifteenth had started, the subject was measured for 45 seconds while
all of them streamed, which every run's journal confirms. Pluto and T3 Code launched their threads
through their server, so their windows showed no streaming thread; Zed's showed its last thread
streaming, about 24.5 frames a second. Zed's second run failed: two of its fifteen typed prompts
were lost, so its driver stopped it. The noise check of these runs counted the bench's own
compositor and fake model as the rest of the machine, so it marked them noisy wrongly; they are
kept (`KEEP_NOISY=1`), and the check is fixed for later runs.

| Subject | Runs | Its memory, MiB | Its PSS, MiB | Its wake-ups a second | Its processor, cores | The agents' memory, MiB | The agents' wake-ups a second | Frames a second |
|---|---|---|---|---|---|---|---|---|
| Pluto | 3 | 790 (779–842) | 486 (480–543) | 277 (271–278) | 0.034 (0.032–0.042) | 1,817 (1,811–1,818) | 3,025 (2,980–3,122) | 5.8 |
| T3 Code | 3 | 799 (798–802) | 653 (647–686) | 275 (275–276) | 0.018 (0.017–0.020) | 1,814 (1,812–1,817) | 3,101 (3,013–3,102) | 0 |
| Zed | 2 | 547 (541–552) | 258 (246–271) | 6,821 (6,719–6,923) | 0.577 (0.540–0.613) | none apart | none apart | 24.5 |

Pluto's share splits into the client, about 375 MiB, 35 wake-ups a second and 0.01 of a core,
and the fork, about 410 MiB private, 240 wake-ups a second and 0.025 of a core, while it relays
15 streams. Zed parses the 15 streams in its own process, its `Timer` thread waking about 1,100
times a second, the main thread 870 and its tokio workers about 680; in Pluto and T3 Code, the
agents' processes parse them.

### What each request carries

From the fake model's journal of a first campaign's rest runs, the same day at `04087f4`, in
bytes, which stand for tokens until a tokenizer is added ([ADR-0026](adr/0026-the-rivals-measured-how.md)).
That campaign's resource figures were not kept (its review found a browser counted in T3 Code's,
and unequal streams). A turn's first request; then every other request of the 15 short turns,
titles and summaries among them. The counts of other requests are wrong for Pluto and T3 Code:
the fake model then answered a title asked as JSON with plain text, so each title failed and was
asked again of other models. [M1.6b1's counts](#what-each-request-carries-m16b1) replace them.

| Subject | A turn's first request | Of it: instructions | Of it: tools | Tools offered | Other requests for 15 turns |
|---|---|---|---|---|---|
| Pluto (Claude Code through the fork) | 62,595 | 14,618 | 33,859 | 13 | 135 requests, 3,366,871 bytes |
| T3 Code (Claude Code) | 61,722 | 11,640 | 35,529 | 14 | 90 requests, 1,174,185 bytes |
| Zed (its own agent) | 47,092 | 15,993 | 30,884 | 16 | 15 requests, 13,960 bytes |

Pluto's other requests are 45 asked of Codex, which writes the fork's titles, about 54 KB each,
three a thread; and 90 asked of Claude Code, about 10 KB each, six a thread, which T3 Code's 90
(about 13 KB each) match. Those 90 offered only Claude's structured-output tool: they were titles
failing and asked again, not turns. Zed asks one title of about 0.9 KB a thread. This column
counts side requests only; M1.6b1's comparable column is its 15 titles.

### The packages

| Subject | Download | On disk |
|---|---|---|
| Pluto | the client's binary, 58,967,144 bytes stripped; the fork's package, 367,246,223 bytes in the Nix store | 426 MB, Node in the fork's 2.8 GB closure |
| T3 Code | AppImage, 214,364,906 bytes | 612,654,994 bytes unpacked |
| Zed | archive, 90,705,601 bytes | 239,519,318 bytes unpacked |

### What is not measured yet

- The start to the first frame and the profile's growth: taken since M1.6b1
  ([below](#the-rivals-bench-m16b1-provisional)).
- Frames on time: the headless compositor's clock is no display's
  ([ADR-0026](adr/0026-the-rivals-measured-how.md)); frames are counted only.
- Energy: it waits for the root sampler of M1.6c, moved to Stage 5.

## The durable write (M2.0c)

The time of one `pluto_platform::durable::write_durably`, its two syncs included (the file's and
the folder's), replacing one file again and again
([ADR-0066](adr/0066-the-durable-write-and-the-one-writer-lock.md)). No budget yet: M2.1 sets the
log's append budget, which this primitive's sibling serves.

| Where | Size | Min | Median | p99 | Max | Date |
|---|---|---|---|---|---|---|
| Steam Deck, its NVMe, ext4 | 4 KiB | 1.36 ms | 1.56 ms | 1.89 ms | 2.21 ms | 2026-12-13 |
| Steam Deck, its NVMe, ext4 | 64 KiB | 1.52 ms | 1.69 ms | 2.30 ms | 3.34 ms | 2026-12-13 |
| Steam Deck, its NVMe, ext4 | 1 MiB | 2.98 ms | 24.4 ms | 39.8 ms | 45.6 ms | 2026-12-13 |

How: `cargo build --release -p pluto-platform --example durable-write`, then
`target/release/examples/durable-write measure <folder> 500 <bytes>` into a folder of `target/`, on
the same disk as the home; the load over one minute stayed between 1.7 and 1.8, other sessions
running. The 1 MiB writes' median is far above their minimum: the kernel's write-back of the
earlier writes competes with each sync. The HP's and the desktop's figures wait for those machines.

## The session log's append (M2.1)

Appending one line to a file opened for append, then syncing it, the cost every gated entry pays
([ADR-0076](adr/0076-the-session-logs-format.md)). First a throwaway prototype, in Python, which
decided the design; `pluto-session`'s own figures follow when it exists.

| Where | What | Size | Median | p90 | p99 | Max | Date |
|---|---|---|---|---|---|---|---|
| Steam Deck, its NVMe, ext4 | write only | 1 KiB | 2 µs | 5 µs | 11 µs | 46 µs | 2026-12-14 |
| Steam Deck, its NVMe, ext4 | write and `fdatasync` | 1 KiB | 0.72 ms | 0.83 ms | 0.96 ms | 2.49 ms | 2026-12-14 |
| Steam Deck, its NVMe, ext4 | write and `fsync` | 1 KiB | 0.73 ms | 0.88 ms | 1.11 ms | 5.76 ms | 2026-12-14 |
| Steam Deck, its NVMe, ext4 | write and `fdatasync` | 64 KiB | 0.82 ms | 0.92 ms | 1.21 ms | 2.27 ms | 2026-12-14 |

How: 2,000 appends (500 at 64 KiB) to one file in a folder on the home's disk, timed each; the load
over one minute stayed between 1.0 and 1.2, other sessions running. The desktop's and the HP's
figures wait for those machines; a slow disk is expected to cost 10 to 20 ms per sync (estimated).

Then `pluto-session` itself, a release build, its writer appending to a new session's log in a
folder of `target/` on the home's disk, on 2026-12-14
(`cargo build --release -p pluto-session --example append`, then
`target/release/examples/append measure <folder> <count> <bytes>`):

| Where | What | Count, size | Min | Median | p99 | Max | Load (1 min) |
|---|---|---|---|---|---|---|---|
| Steam Deck | one gated append, waited until synced | 2,000 of 1 KiB | 0.58 ms | 0.75 ms | 0.95 ms | 2.27 ms | 2.7 before and after |
| Steam Deck | the same, disturbed | 100,000 of 300 B | 0.53 ms | 0.74 ms | 13.7 ms | 267 ms | 2.7, then 5.4: disturbed |

- Sent at once, the entries are grouped into batches: 7.4 µs an entry for 2,000 of 1 KiB, 6.9 µs
  for 100,000 of 300 bytes (disturbed).
- Reopening a log reads it from the resume point, the whole log until compaction exists: 17.5 ms
  for 4,000 entries, 539 ms for 200,000 (disturbed); `pluto-session`'s own test measured 232 to
  275 ms for 100,000, also disturbed. Reading the last 1 % from its seq: 14.3 ms of 4,000, 8.4 ms
  of 200,000.

zstd at level 3 on Stage 1's recordings, raw agents' traffic and not logs, as a first idea of the
gain: the Claude Code turn 17,517 to 4,826 bytes, the Grok turn 67,340 to 8,492, all thirteen
205,661 to 18,572 (gzip -6: 23,958).

## The session log's size (M2.1)

Stage 1's recordings converted into logs by M2.1's converters, every line counted in bytes, against
the storage budget of 25 MiB a day ([ROADMAP](ROADMAP.md#quality-bar)), on 2026-12-14. The two real
turns are short ("Reply with exactly: pluto turn ok"); the synthetic ones were written by hand. Most
of each log is the vendor's control frames kept raw ([`debt.md`](debt.md)).

| Log | Entries | Bytes of lines | On disk | Turns | Bytes a turn | Of it `engine.raw` |
|---|---|---|---|---|---|---|
| Claude Code, real turn | 20 | 16,944 | 17,268 | 1 | 16,944 | 88 % |
| Claude Code, turn | 14 | 4,504 | 4,828 | 1 | 4,504 | 62 % |
| Claude Code, approval | 21 | 7,283 | 7,607 | 1 | 7,283 | 55 % |
| Claude Code, question | 22 | 8,932 | 9,256 | 1 | 8,932 | 55 % |
| Claude Code, interrupt | 20 | 6,478 | 6,802 | 1 | 6,478 | 61 % |
| Claude Code, resume | 26 | 8,528 | 8,852 | 2 | 4,264 | 66 % |
| Grok, real turn | 51 | 74,001 | 74,325 | 1 | 74,001 | 95 % |
| Grok, turn | 21 | 8,953 | 9,276 | 1 | 8,953 | 66 % |
| Grok, approval | 28 | 12,039 | 12,363 | 1 | 12,039 | 62 % |
| Grok, question | 28 | 12,021 | 12,345 | 1 | 12,021 | 60 % |
| Grok, interrupt | 28 | 12,020 | 12,344 | 1 | 12,020 | 65 % |
| Grok, resume | 40 | 17,432 | 17,756 | 2 | 8,716 | 68 % |
| Grok, wake | 39 | 18,167 | 18,491 | 2 | 9,083 | 70 % |

"On disk" is the segment the converters' tests write through `pluto-session` and read back, its
header and its `segment.closed` included; these logs hold no blob.

How: the converters' tests print each log's entries and bytes
(`cargo test -p pluto-engine-claude -p pluto-engine-acp -- --nocapture`). Without its raw frames, a
turn's log is 2.0 KB (Claude Code) to 3.4 KB (Grok); the budget then holds several thousand turns a
day before tool outputs, which blobs store once.

## The log's fuzzing (M2.1)

The fuzzing targets of the session log and of the converters
([ADR-0048](adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md)), each for 120 seconds under
2,048 MB (`scripts/fuzz.sh --time 120`, in `nix develop .#fuzz`), on the Steam Deck on 2026-12-14,
the load at 10 to 14 from other sessions, which slows the runs but changes no verdict.

| Target | Runs | Coverage | Found |
|---|---|---|---|
| `log_line` | 2,286,125 | 3,509 edges | nothing |
| `log_segment` | 1,016,456 | 1,601 edges | nothing |
| `convert_claude` | 8,767 | 6,715 edges | nothing |
| `convert_acp` | 2,860 | 6,172 edges | nothing |

- An earlier run of `log_line` found a defect: an unknown kind's body read with spaces was written
  again compact, its checksum moved, and a line holding a raw line feed passed the check. Fixed; its
  input is kept in `fuzz/regressions/log_line/`.
- Each log target found a defect planted for the check, in a throwaway copy: an encoder writing a
  branch one off (`log_line`), a torn tail's length one byte long (`log_segment`). The converters'
  targets were not given one.

## A sandbox's start (M2.0d)

What one tool call would pay to start a bubblewrap sandbox, `true` run inside, mean of 200 runs
([ADR-0072](adr/0072-privacy-secrets-and-the-sandbox.md)). No budget yet: Stage 3 sets it with
`pluto-agent`'s.

| Where | No sandbox | bubblewrap, PID, user, IPC and UTS namespaces | The same, plus a network namespace | Date |
|---|---|---|---|---|
| Steam Deck, bubblewrap 0.13.1 | 44 µs | 4.86 ms | 5.77 ms | 2026-12-14 |

Disturbed: the load over one minute was 3.2 to 5.0, other sessions running, so these are upper
figures. A throwaway script of M2.0d's challenge, not kept in the repository; M2.3 measures the
real sandbox with its seccomp filter and Landlock. The HP's figure waits for that machine.

## The bench's resolution (M2.2)

The smallest difference in score between two harnesses on the same tasks that a campaign detects,
at 80 % power and a 5 % two-sided test, estimated before any task exists
([ADR-0077](adr/0077-the-benchs-tasks-runs-models-and-budget.md)). Estimated, not measured.

| Tasks | 1 run | 3 runs | 5 runs |
|---|---|---|---|
| 20 | beyond 40 points | 25 | 20 |
| 30 | 35 | 19 | 15 |
| 50 | 28 | 14 | 11 |
| 89 | 19 | 10 | 8 |

How: a throwaway simulation, not kept, of 400 campaigns a cell. Each task's success rate is drawn
from Beta(0.5, 0.5), as agents' tasks mostly pass or fail every time; the second harness adds the
difference to each rate, clipped at 0 and 1; a paired test on the per-task difference. It leaves
out any interaction between task and harness, so it is a best case. A fit to Terminal-Bench 4.1's
board (task correlation 0.8) gives close figures: 15 points need 38 tasks at 3 runs, 10 points 86,
5 points about 345. At 60 tasks, going from 3 to 5 runs moves the detectable difference from about
12 to 11 points.

The gate's power, from a second throwaway simulation of the same kind, made by M2.2's challenger:
the share of campaigns in which a paired sign test at 5 % finds a fall in every task's success rate.

| Fall | 20 tasks, 1 run | 20 tasks, 3 runs | 60 tasks, 1 run |
|---|---|---|---|
| none (false alarm) | 0.4 % | 1.1 % | 1.5 % |
| 20 points | 12 % | 52 % | 59 % |
| 40 points | 47 % | — | — |

Ten tasks the pinned version always solved, run once against those figures, fail about 1.3 of them
with no change at all, and a test on them caught a 40 % fall in success rate one time in three.
A rule failing a version whose median tokens per task rise by over 20 % fails an unchanged version
1 %, 9 % and 17 % of the time if tokens vary between runs by 20, 36 and 53 %; their real variation
is not yet measured. Hence ADR-0077's gate fails on breakage and only warns on score.

Two figures of ADR-0077, derived by hand from the same assumptions:
- **A difference in tokens between two arms**, at 60 tasks and 3 runs, if a run's tokens vary by
  36 % (a standard deviation of 0.35 in their logarithm): a task's mean over 3 runs varies by
  0.35/√3 ≈ 0.20, the difference of two arms' means by 0.20 × √2 ≈ 0.29, the mean of 60 such
  differences by 0.29/√60 ≈ 0.037, so its 95 % interval is about ±7.5 %.
- **The routing rule's chance to pass an arm as good as the best**, at 60 tasks and 3 runs: a
  detectable difference of about 12 points at 80 % power and a 5 % two-sided test means a standard
  error of about 12/2.8 ≈ 4.3 points; a one-sided test at 5 % against a 10-point margin then passes
  an equal arm when the observed gap stays under 10 − 1.645 × 4.3 ≈ 2.9 points, about 75 % of the
  time, and less when the best is the top of several arms.

What one run of one Terminal-Bench 4.1 task costs on average at list prices, each model in the
harness its [board](https://hub.harborframework.com/datasets/terminal-bench/terminal-bench/latest)
lists for it, read on 2026-12-14, as a scale for the owner's own tasks: Opus 5.5 $14.30, Sonnet
5.5 $22.22, Haiku 5.5 $2.89, GPT-6.2 Sol $1.06, DeepSeek V4.1 Flash $0.56, GPT-6 Luna $0.22. A run of the owner's own tasks is not measured: a pilot of five
tasks, before M2.5's first campaign, measures its cost and its share of each plan's weekly window.

## The rivals' bench, M1.6b1 (provisional)

Pluto, its two other agents, T3 Code and Zed measured again on 2026-11-11 by
`scripts/rivals/run.sh` from `b4c4a9d` on, each run from a frozen profile, with the start to the
first window, the profile's growth and, streaming, one streaming thread open in the window
([the bench's README](../scripts/rivals/README.md)). The subjects and their versions are
[M1.6a's](#the-rivals-bench-m16a), with Pluto's client after the logo's moon was made still
(sha256 `4d9927632be35328`, built from the tree committed as `5ab98e1`), and two more:

| Subject | What runs |
|---|---|
| Pluto with Codex | the fork and the egui client; Codex 0.164 as its agent, over Responses |
| Pluto with OpenCode | the fork and the egui client; OpenCode 2.1.4 as its agent, over Chat Completions |

**These figures are provisional.** Other sessions loaded the machine during the whole campaign: of
31 resource runs, 7 are calm (the rest of the machine under 0.6 of a core). By the owner's
decision of 2026-11-14, M1.6b1 closes with them, and the three calm runs a figure are taken again
with M1.6b2, moved to Stage 5, on a resting machine. The tables give the median of every run,
noisy ones included, then the range, and the calm runs among them. Noise weighs on processor time, and memory too: in
some rest runs the loaded machine pushed pages to swap or reclaimed them (Zed 57 to 73 MiB of
swap, Pluto 21 MiB), so the low ends of the memory ranges are a loaded machine's. The noise check
reads processor time only. Memory is private, swap and GPU memory; PSS beside it.

T3 Code has no stream figure: in its campaign stream runs, `mod+1` opened no thread (its sidebar
showed its working threads folded). Its driver now opens one through its command palette, which
worked in a trial run, not yet in a campaign. One of its rest runs failed. The profiles were
prepared offline, against ADR-0026's "prepared once with the network"; ADR-0028 prepares them
online from M1.6b2, moved to Stage 5. The runs are on the desktop, gathered in
`/tmp/pluto-rivals/m16b1-final/`.

### At rest, 5 minutes

| Subject | Runs (calm) | Its memory, MiB | Its PSS, MiB | Its wake-ups a second | Its processor, cores | The agents' memory, MiB | The agents' wake-ups a second | Frames in 120 s |
|---|---|---|---|---|---|---|---|---|
| Pluto | 4 (1) | 710 (685–715) | 374 (359–391) | 13.3 (11.2–13.8) | 0.0033 | 1,520 (1,515–1,528) | 279 (266–303) | 4 |
| Pluto with Codex | 4 (0) | 707 (695–709) | 386 (373–388) | 11.8 (11.5–12.0) | 0.0028 | 317 (304–348) | 15.5 (14.5–17.7) | 4 |
| Pluto with OpenCode | 4 (0) | 738 (698–744) | 414 (396–420) | 15.3 (15.2–15.9) | 0.0029 | 322 (313–340) | 21.6 (21.6–22.2) | 4 |
| T3 Code | 3 (0) | 777 (776–778) | 645 (637–647) | 47.1 (46.8–48.2) | 0.0062 | 1,520 (1,520–1,527) | 282 (275–310) | 0 |
| Zed | 4 (0) | 517 (432–526) | 180 (58–216) | 184 (182–186) | 0.0025 | none apart | none apart | 0 |

Frames are counted in one run of their own a subject (`FRAMES=1`), not in the runs above.

- The logo's moon made still, Pluto's client wakes 3.3 times a second at rest, down from 30.7
  ([M1.6a](#at-rest)), and draws 4 frames in 2 minutes, its 30-second tick of relative times,
  down from about 580. Its memory did not move: 405 MiB, 340 of it GPU memory.
- With Codex or OpenCode as its agent, Pluto's agents at rest weigh a fifth of Claude Code's,
  whose 15 sessions all stay alive ([M1.6a](#at-rest)).
- T3 Code wakes 47 times a second at rest, against 34.5 in M1.6a, on the same version; the cause
  is not looked into.

### 15 threads streaming, 45 seconds

| Subject | Runs (calm) | Its memory, MiB | Its PSS, MiB | Its wake-ups a second | Its processor, cores | The agents' memory, MiB | The agents' wake-ups a second | Frames a second |
|---|---|---|---|---|---|---|---|---|
| Pluto | 3 (2) | 850 (844–866) | 537 (536–548) | 314 (305–320) | 0.041 (0.039–0.058) | 1,814 (1,787–1,820) | 2,964 (2,805–3,011) | 18.0 |
| Pluto with Codex | 3 (2) | 843 (840–866) | 534 (532–547) | 352 (320–358) | 0.064 (0.064–0.081) | 314 (310–315) | 2,167 (2,094–2,238) | 19.9 |
| Pluto with OpenCode | 3 (1) | 1,048 (1,047–1,067) | 739 (739–749) | 374 (369–395) | 0.189 (0.174–0.214) | 373 (359–381) | 760 (754–762) | 23.9 |
| Zed | 3 (1) | 548 (543–549) | 254 (253–255) | 6,464 (6,444–6,734) | 0.489 (0.471–0.504) | none apart | none apart | 24.8 |

Frames, again, come from one run of their own a subject. The streaming thread open in the window
does not show the same work everywhere: Claude Code and Codex give a segment's text only when the
segment ends, so in Pluto with either, the open thread showed "Running ls" and none of the long
answer while it was measured; Pluto with OpenCode and Zed showed the answer streaming. Pluto's
18.0 and 19.9 frames a second are therefore not text being drawn; OpenCode's 23.9 and Zed's 24.8
are.

Pluto weighs 60 MiB more than in [M1.6a's stream](#15-threads-streaming): about 30 to 40 MiB in
the client, which now shows a thread, and 20 to 30 MiB in the fork; the profile, the titles and
the client also changed since. With OpenCode as its agent, Pluto's extra 200 MiB is in the fork:
624 to 644 MiB, against 433 to 459 MiB with Claude Code or Codex.

### The start and the profile

The start is from the subject's start to the first window the compositor maps. **Pluto's is not
comparable with the others' yet:** it holds the fork's start (about 1.3 s), then the bench's own
step, a token issued by a second `pluto-server` process and a check every 0.5 s, then the
client's start; from the fork's readiness to the client's window takes 1.1 to 1.7 s, where M1.2
measured the client alone at 125 ms warm. M1.6b2, moved to Stage 5, measures it without the bench's step. T3 Code's
and Zed's hold the start of `appimage-run`'s environment.

The profile's growth is what a run added to its home, the project left out: 15 short turns at
rest, 15 long turns streaming, cut while they streamed, the agents' own data included. Every
profile also holds a 68 KB `.zcompdump`, written by the sandbox's login shell.

| Subject | Start to the first window, ms | Profile's growth at rest, KiB | Profile's growth streaming, KiB |
|---|---|---|---|
| Pluto | 2,528 (2,493–2,757) | 12,380 | 10,400 |
| Pluto with Codex | 2,535 (2,463–13,430) | 20,640 | 21,430 |
| Pluto with OpenCode | 2,554 (2,495–2,591) | 12,880 | 40,250 |
| T3 Code | 893 (874–1,586) | 25,940 | – |
| Zed | 463 (338–618) | 4,012 | 3,991 |

Start figures are at rest, over the same runs as above. One start of Pluto with Codex took
13.4 s, during a noisy run; its cause is not looked into.

### What each request carries, M1.6b1

From each subject's first rest run's journal, in bytes. "Other requests" are every model request
after the first: for every subject, 44 of the turns' own and 15 titles, one a thread (M1.6a's
column counted side requests only: compare it with the titles). Pluto with OpenCode also sends
12 Ollama listings a run (`GET /api/tags` every 30 s, one `POST /api/show`), not counted
here. The titles are side requests; Pluto's go to Codex, whatever its agent.

| Subject | A turn's first request | Of it: instructions | Of it: tools | Tools offered | Other requests, bytes | Of them: 15 titles, bytes |
|---|---|---|---|---|---|---|
| Pluto (Claude Code) | 62,689 | 14,467 | 34,158 | 13 | 3,589,834 | 815,863 |
| Pluto with Codex | 152,873 | 0 | 117,687 | 13 | 7,570,135 | 815,863 |
| Pluto with OpenCode | 35,204 | 21,390 | 13,600 | 12 | 2,663,841 | 815,585 |
| T3 Code (Claude Code) | 61,816 | 11,489 | 35,828 | 14 | 2,927,629 | 192,030 |
| Zed (its own agent) | 47,092 | 15,993 | 30,884 | 16 | 2,102,798 | 13,960 |

Codex's requests carry no `instructions` field, so their instructions part is 0: what Codex
sends as instructions is counted in its history. Pluto's title costs about 54 KB, T3 Code's 12.8 KB, Zed's 0.9 KB.

## The budgets M1.2 set

Six budgets of the [quality bar](ROADMAP.md#quality-bar) had no figure; M1.2 set them, and the owner
validated them on 2026-11-07 ([ADR-0015](adr/0015-the-budgets-set-from-todays-figures.md)). Today:

| Budget | Today |
|---|---|
| Input to photon | not measured: the client does not ask for the compositor's presentation times |
| The binary's size | the client, 73.9 MB, 59.0 MB stripped, its icons and fonts within ([M1.4](#the-cuts-of-m14)) |
| An event's latency, server to client | not measured: the fixture runs no turn |
| The history's import | 2.79 GiB, 596 threads, 508,717 events; the final states, which [ADR-0008](adr/0008-storage-and-the-history-moved.md) imports, are 927 MiB of it |
| An idle agent's resume | not measured: it needs a real agent |
| The database's growth | about 240 MiB a day of use, 95 MiB of it events ([the database](#the-forks-database)) |

## The HP

The owner runs these on the HP Laptop 17-ca2xxx; the figures go in the sections above, one row
each, marked HP. The first two steps download and build much (the fixture's server is 3.5 GB);
with 4 GB of memory, build with one job at a time. `scripts/fixture-server.sh` needs `node` and
`pluto-server` on the PATH, as on the desktop.

```sh
nix develop .#measure                        # the tools, once
scripts/fixture-server.sh                    # the fixture, on :3999
CARGO_BUILD_JOBS=1 SKIP_HEAP=1 scripts/measure.sh /tmp/pluto-measure-hp
```

Then the budget "the client, a server and three agents without swap", by hand, in a working
session: the owner's server, the client, and three agents running turns.

```sh
grep -E '^(MemTotal|MemAvailable|SwapTotal|SwapFree)' /proc/meminfo   # before
vmstat 5 120 > /tmp/hp-vmstat.txt                                     # ten minutes of work
awk 'NR > 3 { si += $7; so += $8 } END { print "swapped in", si, "out", so, "(KiB/s, summed)" }' /tmp/hp-vmstat.txt
grep -E '^(MemAvailable|SwapFree)' /proc/meminfo                      # after
```

And what the quality bar does not know of it yet, its display and its storage:

```sh
for m in /sys/class/drm/card*-*/modes; do echo "$m: $(head -1 "$m")"; done
lsblk -d -o NAME,ROTA,TRAN,MODEL,SIZE
```

None of these has been run yet: they were not tried on the HP.
