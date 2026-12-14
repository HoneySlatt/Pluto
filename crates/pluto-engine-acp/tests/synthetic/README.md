# The synthetic recordings' references, for Grok over ACP

Each `grok/<scenario>.thread.json` is the thread a person would see in T3 Code for the synthetic
recording `crates/pluto-recording/fork-harness/synthetic/grok/<scenario>.jsonl`, in the format
`pluto-thread-reference` version 1 (`pluto_engine::reference`).

They were written by hand, before any converter existed, by an agent that never saw a converter's
output. They are provisional: the fork computed these references and never committed them, and
they stay provisional until the fork computes its own again and the two are compared
([`docs/debt.md`](../../../../docs/debt.md)). A difference then is a defect of the converter or of
the hand-written reference. The tests compare each converted recording with its reference exactly,
through the shape in `../support/t3.rs`, which follows the same assumptions.

The assumptions, which the recordings do not settle:

- **T3's tool titles.** A tool call is titled with the last title Grok gave it, such as
  ``Write `<workspace>/hello.txt` `` or `[bg] sleep 3; echo tock (0a1b2c3d)`.
- **The inputs and outputs.** A file change's input is its path and its output the new text of its
  diff; a command's input is its command line and its output its text.
- **The details left null.** A file change's details have `diff`, `changes`, `additions` and
  `deletions` all `null`; a command's have `exitCode` `null` unless Grok gave one, and
  `outputIndicatesFailure` `null`. A real adapter may fill them.
- **The statuses.** An approval stays `pending` with no answer, as T3's adapter reported no
  decision; a question too. A tool its cancelled turn cut short is `stopped`, without output or
  details. A turn cancelled is `cancelled`.
- **The question's own tool call.** `ask_user_question` is no tool item: the question card takes
  its place.
- **The prompt.** T3 wrapped the person's text in `<user_request>`: the prompt shown is what it
  wrapped.
- **The wake.** The update a background task sends after its call was reported does not change the
  first turn's tool, which stays `completed`; the turn the agent starts by itself is `from: agent`,
  without a prompt.
