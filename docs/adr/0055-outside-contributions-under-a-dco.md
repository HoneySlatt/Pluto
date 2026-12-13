# 0055. Outside contributions under the Developer Certificate of Origin

- Status: Accepted
- Date: 2026-12-13

## Context

Pluto is public, and is to be open to contributors
([ADR-0038](0038-a-new-foundation-beside-the-fork.md), the [audit of
2026-11-17](../audits/2026-11-17-architecture-and-contribution.md)). Its license is MIT OR
Apache-2.0 for new code ([ADR-0003](0003-what-pluto-is-to-become.md)); the frozen crates are MIT.
Before the first outside contribution, Pluto must say how a contributor certifies the right to give
the code.

On 2026-12-13: Zed asks a contributor license agreement; Codex accepts no outside code; Rust, Tokio
and Bevy rely on a sentence of their README (a contribution is under the project's license); the
Linux kernel and many others use the [Developer Certificate of
Origin](https://developercertificate.org/).

## Decision

**Every commit of a pull request carries `Signed-off-by:`**, by which its author certifies the
Developer Certificate of Origin 1.1: the right to submit it under the license of the code it
touches. A CI job on pull requests checks it, with no third-party application: a trailer at the
message's end, as `git commit -s` writes it, with a name and the author's e-mail address. Merge
commits are left out, such as the one GitHub makes to bring a branch up to date: the pull request
is merged by squash, and the owner reads the whole change, a merge's own lines included.

**A contribution enters under the license of the code it touches**: MIT in `frozen/`, MIT OR
Apache-2.0 elsewhere, or the license a crate's manifest states if it differs.

**A known identity suffices.** The sign-off names the commit's author; a pseudonym the contributor
is known by is accepted.

**Only a person signs off.** A contribution written with a coding agent is signed off by the person
who submits it, who takes responsibility for it; an agent never adds the line itself.

**Pull requests are merged by squash.** The owner writes the final message; it keeps every
sign-off, and no credit to an AI, which the project's history never carries.

## Alternatives considered

- **The README's sentence alone** (Rust, Tokio, Bevy): no friction. But no certification per
  contribution, so a weaker record if copied code is ever in question.
- **A contributor license agreement** (Zed): it would allow relicensing later. But it needs a
  legal text, a bot, and the signers' names, and it deters contributors; the license is settled.
- **No outside code** (Codex): no question of origin. But against the goal of opening Pluto.

## Consequences

- `CONTRIBUTING.md` explains the sign-off (`git commit -s`) and these rules.
- The owner's own commits, pushed to `main`, are outside the check.
- The job runs the pull request's own copy of the script, as CI runs a pull request's own copy of
  its workflow: the owner reads a change to either before merging it.

## Validation and reconsideration

- The CI job fails a pull request with a commit lacking the line.
- A new decision would be proposed to the owner if relicensing became necessary, or if the
  sign-off turned contributors away.
