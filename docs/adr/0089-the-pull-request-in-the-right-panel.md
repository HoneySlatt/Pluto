# 0089. The pull request comes back to the right panel

- Status: Accepted; supersedes in part [0022](0022-the-triage-row-by-row.md) (the pull request
  surface cut)
- Date: 2026-12-24

## Context

The triage of ADR-0022 cut the pull request surface: T3 Code's was then a button that was always
unavailable, and Pluto planned a strip in the thread instead. Since then T3 has built a full one:
a summary, a timeline, the checks, the reviews and the actions on them. Pluto now follows T3
([ADR-0087](0087-pluto-follows-t3-code-with-its-own-client.md)) and aims for a client the owner
never has to leave for T3's.

## Decision

The right panel gets T3's pull request surface. It is built after side chats and subagents, which
come first in Stage B: the owner needs them more, and the surface is a large piece of work.

The Device surface stays cut, as do the other cuts of ADR-0022 around pull requests: the search and
the filters of their page, the review guides, Bitbucket and Azure DevOps.

## Alternatives considered

- **Keep the cut**: Stage B is shorter. Rejected by the owner: they would read their pull requests
  in T3's client or in a browser.
- **Build it first**: rejected, since it would hold back what is used every day.

## Consequences

- Stage B grows by a large item. What part of T3's surface comes first is settled when it is
  designed.
- The server already offers what the surface needs: nothing is added to Pluto's layer.

## Validation and reconsideration

The owner follows a pull request from its opening to its merge without leaving Pluto.
