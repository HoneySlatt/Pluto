# 0073. Permissions as typed actions, who approves them, and the provenance of content

- Status: Accepted; supersedes in part [0016](0016-uwuis-decisions-of-2026-11-07-taken-by-pluto.md)
  (what only a person may do), [0034](0034-the-methods-mechanisms-native.md) (the provenance of
  content), [0043](0043-each-session-in-its-own-unit.md) (who approves) and
  [0068](0068-the-command-line-and-pluto-agent.md) (how an approver is named) and
  [0051](0051-agents-pages-and-mcp-apps-under-a-default-deny-policy.md) (an MCP app's origins in an
  exposed session); superseded in part by [0081](0081-the-engines-sandboxes-and-what-leaves-the-machine.md) (an engine that runs its own tools; which sessions are exposed from their start)
- Date: 2026-12-14

## Context

A model asks for actions; Pluto decides which run, who must approve them, and what a model's or a
tool's text may change. [ADR-0062](0062-engines-plutos-loop-and-their-seams.md) has every tool call
become a typed action that the permissions classify. The rules on approvals were in three ADRs:
[ADR-0016](0016-uwuis-decisions-of-2026-11-07-taken-by-pluto.md) (four actions kept for a person),
[ADR-0043](0043-each-session-in-its-own-unit.md) (an agent approves only what its brief grants),
[ADR-0034](0034-the-methods-mechanisms-native.md) (provenance set by code). This ADR states them
whole, with M2.0d's decisions. The sandbox is [ADR-0072](0072-privacy-secrets-and-the-sandbox.md).

What the field shows, read on 2026-12-14:
- Every harness that matches rules on shell command strings has had bypasses: about fourteen
  advisories for Claude Code (parsing of `echo`, `rg`, `sed`, `find`, `$IFS`, symlinks), three for
  Zed (`PAGER=curl git diff` passing a `git` rule, `${var@P}`, `$(( $(curl …) ))`), issues for
  OpenCode (`/bin/sh -c` where `sh -c` was denied) and Codex (a renamed `argv[0]`, long `&&`
  chains). Claude Code's and OpenCode's documentation say their rules are no security boundary.
- Agents have granted themselves: Zed's edited its settings to allow every tool; goose ran
  approvals forged in an imported session.
- No harness separates instructions from data reliably. Willison's "lethal trifecta": private
  data, untrusted content and a way to send data out, together, let injected text exfiltrate.
  Spotlighting (delimiting and marking untrusted text) cut attacks from over 50 % to under 2 % in
  its paper (arXiv 2403.14720); CaMeL (arXiv 2503.18813) separates control from data with a
  guarantee, at 77 % of tasks solved against 84 %. Claude Code's auto mode judges actions with a
  classifier that never sees tool output.

## Decision

The owner's decisions of 2026-11-07, 2026-11-17 and 2026-12-14. The rules the challenges added
(triggers held for a person, links over `https` only, exposure passed to readers and to files) are
the lead's implementation choices, shown to the owner on 2026-12-14 and kept.

**A call is a typed action, never a string.** A closed, versioned set of kinds, each with typed
fields: read a path, write a path, run a program with its arguments as a list, run a shell script,
fetch a URL, call an MCP tool, start a child session, a git action (commit, branch, push to a named
remote), a sandbox grant, trust a repository.
- A path is resolved once, beneath the project, refusing every symbolic link and `/proc`'s magic
  links (`openat2`): never a check on a path string, then a use. A read hands the tool the content;
  a write is done by `pluto-agent` itself, never to a protected path; no descriptor but pipes and
  the session's channel is ever handed in
  ([ADR-0072](0072-privacy-secrets-and-the-sandbox.md)).
- A program is named by its name within allowed roots, since store paths move at each update; a
  rule may match a prefix of its arguments. A call's working folder never chooses what is bound.
- A shell script is never parsed to grant anything. It runs in the session's sandbox and is
  allowed as "this script, in this sandbox". More reach (a host, a folder outside the project) is a
  sandbox grant for that call, approved as such: a brief may give one within the owner's
  allowlists (a host on the project's list, a folder the profile may add); one outside them is a
  sandbox change, which only a person gives. A parser may show a script and propose a rule,
  never allow one.
- An engine that runs its own tools: its approval requests are mapped to typed actions where they
  carry enough, otherwise to an opaque action that only asks; where it asks nothing, the sandbox
  and the proxy are the only guard, and Pluto routes the engine's tools through itself wherever the
  engine allows.

**Rules.** A rule is a kind, a pattern on typed fields, and allow, ask or deny. Deny wins, then
ask, then allow. Rules are checked first, then the owner's hooks, then the rules again on any input
a hook changed, then the approval of the final action; a hook's allow never beats a deny or an ask
([ADR-0074](0074-what-pluto-loads-and-the-trust-gate.md)). A lower layer only restricts.

**Each action has a class**: a read; an edit inside the project; outward (network, push, a
message); irreversible; a child session; a sandbox change; trust; revealing a secret.

**Only a person gives these**, whatever a brief, a rule or an agent's consent says; they are never
offered to agents, and uwui is asked for a mark that keeps them from every agent
([`uwui-needs.md`](../uwui-needs.md)):
- approving an agent's request outside what its brief grants;
- changing a sandbox profile, or running a call outside the sandbox;
- trusting a repository;
- an outward action to a target the owner has not named;
- a trigger or a scheduled task a session creates;
- revealing a masked secret;
- pairing a device.

**An agent approves only what its brief grants.** Its approval counts within that grant, bound to
one call and to the hash of the typed action, and is used once. A brief grants at most what its
author holds. Who approved is named from the caller's pid and unit, which the kernel gives, never
from what the caller says ([ADR-0068](0068-the-command-line-and-pluto-agent.md)), through the
caller's pid descriptor (`SO_PEERPIDFD`) so that a reused pid names nobody. This names a process of
the owner's user, never proves a person: any such process outside a sandbox can enter a unit. A
person's approvals come through a channel agents cannot reach, which never rests on a unit,
designed with the vault at Stage 3; until it exists, an approval only a person may give is not
offered, and the session waits.

**Approvals are records, not grants to reread.** An approval survives a restart as an entry its
session's writer appended, and counts once. Nothing read from another log, an imported session or
a file becomes an approval. An "always" rule is the owner's setting, written through a typed
command, never by a model.

**Content keeps its provenance, set by code**, never by a model: the owner's, Pluto's, an agent's,
a tool's, or untrusted: a web page, an MCP result, an untrusted repository's files, dependencies'
files, an issue's or a pull request's text, and anything an engine reads with its own tools.
- A tool's result goes only in the provider's role for tool results.
- Untrusted content reaches the model inside a delimiter carrying a marker drawn per session; text
  in it that imitates Pluto's own markup is neutralised.
- Terminal escape sequences in output shown to the owner (a clipboard write, a title) are
  neutralised.
- An MCP server's sampling request is a model call under the session's rules, its result
  untrusted; an elicitation is shown to the owner with the server's name as its provenance.

**Nothing a model or a tool writes changes Pluto's state by itself.** Approvals, permissions,
trust, settings and the method's files change only through typed commands, the person-only ones
through the person's channel.

**Outward actions go only to targets the owner named**: a remote by its URL, a host, a recipient,
in the owner's lists per project. Any other target needs a person, always. A push is a typed action
to a named remote, with credentials from the vault, never from content.

**A session that read untrusted content is exposed**, and one whose engine reads by itself (Codex,
an ACP agent) is exposed from its start. Exposure passes to its child sessions, to a session that
reads an exposed child's result, and to the files an exposed session wrote, until the owner has
reviewed them. Its log records it and the interface shows it. Links open only over `https`. In an
exposed session no MCP app's declared origin loads by itself. In any session, an image or a link
icon loads by itself only if its exact URL appears in content the model did not shape (a cited
source, a fetched page, an MCP result), which holds in an exposed session too, since the page's
author chose that URL, not the model ([ADR-0072](0072-privacy-secrets-and-the-sandbox.md)).

**A classifier may come later** as a component of Pluto's loop, kept while the bench shows its gain
([ADR-0037](0037-how-the-harness-is-judged.md)): it may refuse or ask a person, never approve
([ADR-0045](0045-features-from-other-harnesses-add-ons.md)).

**A limit stated plainly**: masking and delimiting cannot reach what an engine reads with its own
tools into its own model's context (Codex, an ACP agent).

## Alternatives considered

- **Codex's argument-prefix rules, with simple scripts split by a shell parser**: proven, finer
  per command; but parsing then grants, and its issues show a renamed program and long chains
  passing.
- **Patterns on command strings**, as Claude Code, OpenCode and Zed: familiar; the longest record
  of bypasses.
- **Exposure that holds every outward action for a person**: stricter; but nearly every session
  reads something untrusted (a build that fetches), so it would ask all day and be bypassed.
- **Provenance recorded only**: no friction; an injected page could push or post anywhere a brief
  allows.
- **CaMeL**: a guarantee; a second model and an interpreter, fewer tasks solved.
- **Approvals open to any caller of the command line**: nothing to build; a tool's output could
  lead a lead agent to approve in the owner's place.

## Consequences

- M2.1's log records each typed action, its class and provenance, its approval with who gave it and
  under which grant, and a session's exposure
  ([ADR-0065](0065-the-session-logs-lasting-rules.md)).
- Stage 3 builds the kinds, the rules, the person's channel and the owner's lists of targets; the
  lists start empty, so the first push to a remote asks once.
- Engines that run their own tools (Codex) get less from these rules than Pluto's loop does; the
  [trust map](../trust-map.md) shows the difference.

## Validation and reconsideration

Reviewed reasoning; nothing is built. A challenger attacked the draft on 2026-12-14; its findings
added the descriptors, the programs by name, the classes, and the targets in place of a rule on
every exposed session.

The checks, from Stage 3, on fakes and recorded sessions: a link swapped between check and use is
refused; no folder's descriptor is handed to a tool; `PAGER=curl git diff` in a script gains no
network; a hook's changed input is checked by the rules again; a reused pid is never taken for an
approver; an approval used twice, or outside its
brief, is refused; a person-only approval from an agent is refused; an approval found in an
imported log does nothing; an injected page cannot push to an unnamed remote; an image whose URL
the model shaped never loads by itself.

A new decision would be proposed to the owner if the lists of targets prove too heavy in daily
use, or if a classifier on the bench shows a safe way to ask less.
