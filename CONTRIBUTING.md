# Contributing to Pluto

Pluto is one place to work with every model and every coding agent, native, frugal and private
([README](README.md)). This page says how to set up, where to start, and how a contribution is
accepted. Security issues go privately, as [`SECURITY.md`](SECURITY.md) says, never in a public
issue.

## The repository's two halves

- **`frozen/` holds the clients**: the egui desktop client, the shared core `pluto-core`, and the
  Android app's Rust core `pluto-ffi`, a workspace of its own. New work goes here. Its name dates
  from when it was frozen ([ADR-0053](docs/adr/0053-the-frozen-code-in-a-workspace-of-its-own.md)).
- **The root** is the workspace of `crates/`: the tools still used (the fake model, the recordings,
  the measures), and the crates of the harness archived on 2026-12-24
  ([ADR-0087](docs/adr/0087-pluto-follows-t3-code-with-its-own-client.md)), which take no new work.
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

A debug build keeps only the debug information that a backtrace needs. To read variables in a
debugger, build with `cargo build --profile debugging`, into `target/debugging`.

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

## Adding an agent

Agents are driven by the server, not by this repository. One T3 Code already drives needs only its
name and its logo in the client. One it does not is a package of `pluto-server`, whose `PLUTO.md`
says how; propose it to T3 Code first.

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
