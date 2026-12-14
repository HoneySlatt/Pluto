# Contributing to Pluto

Pluto is one place to work with every model and every coding agent, native, frugal and private
([README](README.md)). This page says how to set up, where to start, and how a contribution is
accepted. Security issues go privately, as [`SECURITY.md`](SECURITY.md) says, never in a public
issue.

## The repository's two halves

- **The root is the new foundation**: a Cargo workspace whose crates are in `crates/`: its first
  crates, `pluto-base` and `pluto-platform`, beside Stage 1's tools (below). New work goes here.
- **`frozen/` is the frozen code**: the egui desktop client, the shared core `pluto-core`, and the
  Android app's Rust core `pluto-ffi`, a workspace of its own. It takes fixes only, and leaves at
  Stage 5 ([ADR-0053](docs/adr/0053-the-frozen-code-in-a-workspace-of-its-own.md)).
- `android/` is the Android app, in Kotlin; `assets/` holds the fonts, icons and logo; `docs/`
  holds the project's memory (below); `scripts/` the checks and the measurements.

## Setting up

With [Nix](https://nixos.org/download/) and flakes, one command gives every tool the checks use:

```sh
nix develop                # the Rust toolchain, cargo-deny, lychee, the libraries eframe loads
nix develop .#mobile       # the same, with the Android SDK and NDK, Gradle and cargo-ndk
```

Without Nix, `rustup toolchain install`, run in the repository, installs with
[rustup](https://rustup.rs/) the toolchain `rust-toolchain.toml` names. That is enough to build and test the root workspace;
`scripts/check.sh` also needs [cargo-deny](https://github.com/EmbarkStudios/cargo-deny),
[lychee](https://github.com/lycheeverse/lychee) and Python 3.11 or later, and the frozen client
needs the Vulkan, Wayland and X11 libraries the flake lists.

## The commands

```sh
scripts/check.sh                          # every check CI runs; its head lists them
cargo test -p pluto-fake-model            # one crate of the root workspace
cargo test --manifest-path frozen/Cargo.toml -p pluto-core   # one crate of the frozen code
cargo run --release --manifest-path frozen/Cargo.toml -- --server URL   # the desktop client
```

Both workspaces build into the one `target/` folder at the root. Builds of the frozen client are
heavy: on a machine with little memory, give cargo `-j2`.

CI runs `scripts/check.sh` on every push and pull request; builds and tests on Windows and macOS
the root workspace's crates that do not need Linux (the fake model, `pluto-base` and
`pluto-platform`); and builds the
Android app when a change reaches it ([ADR-0056](docs/adr/0056-the-checks-and-ci.md)). A pull
request passes when all of it does.

## Where to start

1. [`AGENTS.md`](AGENTS.md): the project's rules, for people as for agents.
2. [`docs/PLAN.md`](docs/PLAN.md): its *Current* section and the current milestone say what is
   being built now.
3. [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md): the parts and how they fit.
4. [`docs/adr/`](docs/adr/README.md): why each decision was taken. Never decide again what an ADR
   decided: propose a new one instead.

A change that is not in the current milestone starts as an issue, so that it can be placed in the
plan first.

## The fake model

Pluto's checks never call a real model: they run `pluto-fake-model`, which streams scripted answers
over Anthropic's, OpenAI's and Ollama's APIs and counts what it receives.

```sh
cargo run --release -p pluto-fake-model -- --script crates/pluto-fake-model/scripts/workload.json
```

It listens on `127.0.0.1:11435` and prints the address it serves. Point a client's model endpoint
there; a prompt that holds `[turn N]` plays turn N of the script. Its options are at the head of
[`src/bin/pluto-fake-model.rs`](crates/pluto-fake-model/src/bin/pluto-fake-model.rs), the script's
format in [`src/script.rs`](crates/pluto-fake-model/src/script.rs).

## Adding an engine, a provider or a tool

The three ways Pluto is most often extended, each in one place. The contracts they implement are in
[`ARCHITECTURE.md`](docs/ARCHITECTURE.md#the-seams); the rule behind them is
[ADR-0079](docs/adr/0079-pluto-drives-the-vendors-agents-first.md). The crates named here are created
at the stages [`ARCHITECTURE.md`](docs/ARCHITECTURE.md#the-layers) lists: the contracts, the tools
and the drivers of Claude Code, Codex and Antigravity at Stage 3; Pluto's loop, its providers and
the other engines at Stage 4, though `pluto-engine-claude` and `pluto-engine-acp` start earlier, at
M2.1, holding only the mapping of their vendors' events into the session log. Today only those two
exist: the rest of the recipes is the plan a change will follow. Where each table they name lives is written in its crate's README when
the crate is created.

**An engine** (an agent Pluto drives, such as a vendor's CLI):

1. Check first that an ACP engine is not enough: a vendor's engine of its own is kept only for what
   it gives beyond the agent's ACP mode, listed in its crate's README; an agent over ACP needs no
   new crate, only its entry in `pluto-engine-acp`'s table of agents.
2. Check the vendor's terms in [`docs/vendors.md`](docs/vendors.md): Pluto drives only the
   unmodified program, signed in by its user, through the interfaces its terms allow.
3. Create `crates/pluto-engine-<name>` in the *services* layer of
   [`dependency-direction.toml`](dependency-direction.toml),
   implementing the engine contract of `pluto-engine`: commands in, log entries out, the host
   services it calls, its capabilities. A first-rank engine lacks no capability: what the vendor
   does not give, Pluto supplies. The first rank is Claude Code, Codex, Antigravity and Pluto's
   loop. The engine's vendor settings that send data are listed in its README and checked
   ([ADR-0081](docs/adr/0081-the-engines-sandboxes-and-what-leaves-the-machine.md)).
4. Add one line to `pluto-agent`'s table of engines.
5. Pin the CLI's version in [`flake.nix`](flake.nix), and record its scenarios
   ([`crates/pluto-recording`](crates/pluto-recording/README.md)): its tests replay them and never
   run a real turn. A new version reaches the owner only through the bench's gate
   ([ADR-0082](docs/adr/0082-what-the-bench-is-for.md)).

**A provider** (a model service, for Pluto's loop):

1. Check that its terms allow a loop other than the vendor's on the route the owner uses
   ([`docs/vendors.md`](docs/vendors.md)). If it speaks a wire API Pluto knows (Anthropic's
   Messages, OpenAI's Responses, Chat Completions), it is data, in `pluto-model`: its entry in the
   registry (a snapshot of models.dev, refreshed on the owner's go), and a row of the quirks table or
   a profile once a measure asks for one.
2. A new wire API is a module of `pluto-providers`, one line in its table, and its tests against
   the fake model; the fake model learns the wire first, in a module of
   [`crates/pluto-fake-model/src/wire/`](crates/pluto-fake-model/src/wire/mod.rs). Recordings of a
   real provider's exchanges, if any, are made by the owner alone and masked, as the agents'
   sessions are ([ADR-0025](docs/adr/0025-agents-sessions-recorded-and-replayed.md)).

**A tool** (something Pluto's loop can do):

1. A module of `pluto-tools`: its name, description and input schema; the typed action a call
   becomes, which the permissions classify (the kinds of action are in `pluto-engine`; how permissions are set and checked is
   [ADR-0073](docs/adr/0073-permissions-approvals-and-provenance.md)); its run, in a process of its own in the
   sandbox; its output capped.
2. One line in its table, and a test that runs it on a throwaway folder.
3. A tool from outside Pluto needs no code: it comes through MCP, as an untrusted tool.

## The rules a change follows

The rules are in [`AGENTS.md`](AGENTS.md), and the checks enforce most of them. In short:

- **Code**: no `unwrap` or `expect` outside tests, public items documented, `unsafe` only where a
  crate declares it, each block with its `// SAFETY:` comment
  ([ADR-0054](docs/adr/0054-the-root-workspaces-rules.md)). A new crate is added to the layer it
  belongs to in `dependency-direction.toml`; a crate depends only on its own layer or a lower one.
  A crate of the core layer does no I/O and reads neither the clock nor randomness, which the
  direction check refuses in its sources and dependencies
  ([ADR-0057](docs/adr/0057-the-new-foundations-crates-in-five-checked-layers.md)).
- **Files**: a whole file is written by `pluto_platform::durable::write_durably` alone; clippy
  refuses the other ways ([ADR-0066](docs/adr/0066-the-durable-write-and-the-one-writer-lock.md)).
- **Errors**: each error a person or a script may meet has a stable code, declared as one
  `ErrorCode::new` constant; `scripts/error-codes.py --write` adds it to
  [`docs/error-codes.md`](docs/error-codes.md)
  ([ADR-0060](docs/adr/0060-errors-with-stable-string-codes-and-diagnostics.md)).
- **Formats**: every format is versioned from its first line, and each version gets a file in
  [`corpus/`](corpus/README.md) that its tests read. Every reader of outside input (a file, the
  protocol, a CLI's output) is fuzzed from its first line: a target in `fuzz/`, its regressions
  replayed by the crate's tests ([ADR-0048](docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md)).
- **Dependencies**: a new one needs a reason, an alternative weighed and a license that
  `deny.toml` accepts; ask in an issue first.
- **Tests**: a bug is fixed with the test that failed first; edge cases are tested.
- **Code and documents** read plainly to a newcomer: names that say what things are, one job per
  function, plain words and short sentences; dead code and unused parameters are deleted.
- **Documents**: a change that leaves a document wrong is not finished. A change users see adds a
  fragment to [`changelog.d/`](changelog.d/README.md); a decision a newcomer would question is an
  ADR.
- **Commits**: one logical change each, in English, the subject in the imperative.

## How a contribution is accepted

Pluto takes contributions under the [Developer Certificate of Origin](https://developercertificate.org/)
([ADR-0055](docs/adr/0055-outside-contributions-under-a-dco.md)):

- **Sign off every commit** with `git commit -s`, which adds
  `Signed-off-by: Your Name <your e-mail>`, the e-mail being the commit's author's. By it you
  certify that you wrote the change, or have the right to submit it, under the project's license.
  `git rebase --signoff main` signs off commits already made. CI checks every commit of a pull
  request.
- **A known identity suffices**: a pseudonym you are known by is accepted.
- **Only a person signs off.** A change written with a coding agent is signed off by the person who
  submits it, who has read it and answers for it.
- **The license is the code's**: MIT in `frozen/`, MIT OR Apache-2.0 elsewhere, as each crate's
  manifest states. A contribution enters under the license of the code it touches.
- **Pull requests are merged by squash.** The maintainer writes the final message; it keeps every
  sign-off, and credits no AI, which the project's history never carries.
