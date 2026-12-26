# 0123. A profile is a server of its own

- Status: Accepted; supersedes in part [0108](0108-one-browser-profile-for-the-owner.md) (one lasting
  browser profile for everything) and [0115](0115-one-memory-its-traces-and-who-receives-it.md) (one
  memory for the owner)
- Date: 2026-12-26

## Context

The owner wants profiles in the client on uwui: work and personal life, for example, each with its
projects, chats, memory, accounts and browser sign-ins. T3's server knows no profile. Its tasks, its
events and the reading of threads are for the whole server: an agent reads any thread by its id.

[ADR-0110](0110-several-servers-wait-for-uwui.md) already gives each server a whole state of its own in
the client, and builds in `pluto-core` the list of several servers' threads.

## Decision

**A profile is a Pluto server with a folder of its own.** Its threads, chats, projects, scheduled tasks,
memory, agents' accounts and browser sign-ins are never read by another profile. The window draws one at
a time.

**Pluto alone joins what waits.** One list shows the requests of every profile and names the profile when
it is another one. The answer is given from there, without changing profile.

**What is shared is the client's**: the look, the keys, the voice, what concerns the machine.

**One memory for each profile.** ADR-0115's rules hold inside it whole: the server alone writes it, it says
where each line comes from, it is given to every provider that the profile allows.

**One lasting browser profile for each profile.** The tabs the owner opens share it, in every project of
that profile. A private tab keeps nothing. An agent's tab stays isolated, and reaches the sign-ins only
in a tab handed over; it may look at one, as in [ADR-0111](0111-agents-may-look-at-the-owners-tabs.md).

**A server runs only while its profile needs it**: it is on screen, something works or waits there, or a
task or a watch is planned. Otherwise it stops, and starts again when the profile is opened.

**It comes with the client on uwui.** Until then there is one server and one profile.

## Alternatives considered

- **One server, and labels** on threads, chats and memories: lighter and sooner. The separation would be
  drawn only: an agent of one profile could read the threads of the other, and each addition to T3's code
  would have to sort by label, at every update.
- **A user of the system for each profile**: the only true wall between their files. It needs the
  administrator at each creation, and programs that would not share the screen, the keyring or the sound.
- **No profile, projects only**: memory and sign-ins stay common, which is what the owner wants apart.

## Consequences

- Each server that runs takes memory: 86 to 158 MB alone in
  [one run each](../measurements.md), on a floor machine of 4 GB. Hence the rule above.
- A phone is paired with each profile it follows, and follows as many connections.
- An update migrates one database for each profile, each saved first.
- **It is no wall against an agent with full access**: it runs as the same user and can read any file of
  theirs. The interface says so where a profile is made.

## Validation and reconsideration

Nothing was tried. To prove before building: two servers of the same version side by side, each with its
folder, its port, its agents' accounts and its browser; a task that falls due in a stopped one, which
something must start; what both take at rest. Reconsider if T3 gains accounts or spaces of its own, or if a
second server does not fit on the floor machine.
