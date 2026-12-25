# 0103. Issues come from the git hosts alone

- Status: Accepted
- Date: 2026-12-25

## Context

T3 Code v0.1.17 lists issues, shows one and links it to a thread (inventory row 3.2). It reads them
from the git hosts, with the accounts already used for pull requests, and from two trackers of
their own, Linear and Jira. Each of those two needs a key, kept by the server, and screens to
connect it and to bind it to projects.

The owner uses neither Linear nor Jira. Nothing of them can be tried without accounts there.

## Decision

Pluto's client shows the issues of the git hosts it already knows: GitHub, GitLab and Forgejo. It
offers no connection to Linear or Jira.

An issue of Linear or Jira that the server sends anyway, linked to a thread from another client, is
shown with what the client understands of it and is never dropped or rewritten.

## Alternatives considered

- **Everything T3 handles.** Rejected by the owner: two connection screens and two more keys kept
  by the server, about a third more work, for services nobody here can try.
- **The git hosts and Linear.** Rejected by the owner: the same cost for one service, still unused.

## Consequences

- The issues lot needs no new key and no new setting of the server.
- The server keeps T3's code for both trackers: nothing of T3's is deleted. They come back as a
  client change alone if the owner takes up one of them.
- The inventory lists them as cut (row 5.22).

## Validation and reconsideration

An issue of each git host is listed, read, commented and linked to a thread on the fixture.
Reconsider when the owner uses Linear or Jira.
