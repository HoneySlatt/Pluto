# 0108. One browser profile for the owner

- Status: Accepted; supersedes in part [0022](0022-the-triage-row-by-row.md) (a browser profile per
  project); amended by [0111](0111-agents-may-look-at-the-owners-tabs.md);
  superseded in part by [0123](0123-a-profile-is-a-server-of-its-own.md) (one lasting browser profile for
  everything)
- Date: 2026-12-25

## Context

ADR-0022 gives each project a browser profile of its own, its log-ins encrypted under the keyring.
T3 Code v0.1.17 keeps one profile for the tabs a person opens, on the server's disk. A tab that an
agent opens is isolated: it sees none of its log-ins. Each lasting profile runs a Chromium of its
own.

## Decision

The owner's tabs share one lasting profile, T3's default one, in every project. A private tab keeps
nothing. An agent's tab stays isolated, and reaches the owner's log-ins only in a tab the owner
hands to it.

The profile is stored as T3 stores it, not under the keyring.

## Alternatives considered

- **A profile per project.** An agent handed a tab would reach that project's accounts alone, and a
  site could have two accounts. It costs signing in again in each project, and one more Chromium in
  memory for each one open. Not chosen by the owner.
- **One profile, and others on request**: one more setting to build and to understand. Not chosen by
  the owner.

## Consequences

- An agent handed one of the owner's tabs can reach every site the owner is signed in to. The client
  says so when the tab is handed over.
- Whoever reads the server's files reads the log-ins' cookies, as with any browser's profile kept
  without a keyring.
- Clearing the profile signs out everywhere.

## Validation and reconsideration

A log-in survives a restart of the server; an agent's tab does not see it. Reconsider if the owner
needs two accounts of one site, or hands tabs to agents often.
