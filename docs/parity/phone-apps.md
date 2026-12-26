# Pluto's Android app and T3 Code's mobile app

Read from the sources on 2026-12-24: Pluto's `android/` and `frozen/crates/pluto-ffi`, T3's
`apps/mobile` at v0.1.17. Nothing was run on a phone. The decision taken from it is
[ADR-0090](../adr/0090-the-android-app-stays-plutos-own.md).

| Part | Pluto | T3 |
|---|---|---|
| Connection | A QR code scanned or a link pasted (since 2026-12-25, [ADR-0105](../adr/0105-the-phone-scans-the-pairing-code-itself.md)), or an address and a token typed; one machine | A QR code or a link, several machines and routes |
| Threads | List, search, "needs you" | The same, snooze, groups, search in messages |
| A thread | Messages, tools, plans, images | The same, pages and MCP apps, mathematics, video, read aloud |
| Composer | Photos, files, models, modes | The same, sharing from another app, dictation |
| Queue | Shown | Steered, removed, reordered |
| Requests | All of them; a link or a move can only be declined, and a refusal takes no words | All of them |
| Files in an answer to a question, a tool server's sign-in | None | Both |
| Stop, fork | Yes | Yes |
| Side chats, subagents | A subagent's request only | Both |
| Diff | Read only | Commented line by line |
| Files, terminal, browser | None | All three |
| Git, pull requests, issues | The branch only | All three |
| Projects | Listed, edited, deleted | Added, cloned and created too |
| Scheduled tasks | Yes | Yes |
| Usage | Cost, tokens, limits, the question of access | The same, a widget |
| Offline | Nothing kept | Threads kept, messages queued |
| Tablet, themes, languages | None, two, English | Its own layout, many, 11 |
| Chat space and its memory | Yes, but the space cannot be created there | None |
| Every agent T3 or Pluto drives | Its name; a mark for most | Unknown to the store's app |
| Notifications | Direct, from a service on the phone | T3 Connect and Google's services only |

## What the switch waited for

Repaired on 2026-12-24: reconnection for as long as it takes, every request of an agent shown, an
approval's reason and hooks, usage access, an expired token said. Left:

- Nothing warns before the access token expires, 30 days after it was issued unless `--ttl` said
  longer.
- Reopening the app while its service runs replaces a live connection: an answer on its way is then
  said to be lost, though the server may have taken it.
- What is typed, a message or an answer, is lost when Android ends the app; T3's keeps it.
- A scheduled task that a rule of the server blocks does not say it.
- The network, the alarms and Doze were never tried on a phone
  ([PLAN](../PLAN.md)).
