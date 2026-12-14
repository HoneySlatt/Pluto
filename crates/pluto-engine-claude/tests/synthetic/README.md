# The synthetic recordings' references, for Claude Code

Each `<scenario>.thread.json` is the thread a person would see in T3 Code for the synthetic
recording `crates/pluto-recording/fork-harness/synthetic/claude/<scenario>.jsonl`, in the format
`pluto-thread-reference` version 1 (`pluto_engine::reference`).

They were written by hand, before any converter existed, by an agent that never saw a converter's
output. They are provisional: the fork computed these references and never committed them, and
they stay provisional until the fork computes its own again and the two are compared
([`docs/debt.md`](../../../../docs/debt.md)). A difference then is a defect of the converter or of
the hand-written reference. The tests compare each converted recording with its reference exactly,
through the shape in `../support/t3.rs`, which follows the same assumptions.

The assumptions, which the recordings do not settle:

- **T3's tool titles.** A file change (`Write`, `Edit`, …) is titled `File change`, its input is
  the file's path and its output the new text; a command (`Bash`) is titled `Ran command`, its
  input is the command line. The titles are those of `scripts/seed-fixture.mjs`, not read from
  T3's own adapter.
- **The details left null.** A file change's details have `diff`, `changes`, `additions` and
  `deletions` all `null`; a command's have `exitCode` and `outputIndicatesFailure` `null`. A real
  adapter may fill them.
- **The statuses.** An approval stays `pending` with no answer, as T3's adapter reported no
  decision; a question too. A tool its interrupted turn cut short is `stopped`, without output or
  details. A turn interrupted is `interrupted`.
- **The question's own tool call.** `AskUserQuestion` is no tool item: the question card takes its
  place.
- **The order of items.** Tool, then approval, then the reply, in the order the frames create them;
  for a question, the question then the reply.
- **The interrupt's notice.** The text `[Request interrupted by user for tool use]` that Claude
  Code sends after an interrupt is no item.
