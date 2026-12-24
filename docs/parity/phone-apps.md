# Pluto's Android app and T3 Code's mobile app

Read from the sources on 2026-12-24: Pluto's `android/` and `frozen/crates/pluto-ffi`, T3's
`apps/mobile` at v0.1.17. Nothing was run on a phone. The decision taken from it is
[ADR-0090](../adr/0090-the-android-app-stays-plutos-own.md).

| Part | Pluto | T3 |
|---|---|---|
| Connection | An address and a token, typed | A QR code or a link, several machines and routes |
| Threads | List, search, "needs you" | The same, snooze, groups, search in messages |
| A thread | Messages, tools, plans, images | The same, pages and MCP apps, mathematics, video, read aloud |
| Composer | Photos, files, models, modes | The same, sharing from another app, dictation |
| Queue | Shown | Steered, removed, reordered |
| Requests | Approvals and questions; neither secrets nor links | All of them, with an approval's reason and hooks |
| Stop, fork | Yes | Yes |
| Side chats, subagents | A subagent's request only | Both |
| Diff | Read only | Commented line by line |
| Files, terminal, browser | None | All three |
| Git, pull requests, issues | The branch only | All three |
| Projects | Listed, edited, deleted | Added, cloned and created too |
| Scheduled tasks | Yes | Yes |
| Usage | Cost, tokens, limits | The same, the question of access, a widget |
| Offline | Nothing kept | Threads kept, messages queued |
| Tablet, themes, languages | None, two, English | Its own layout, many, 11 |
| Chat space and its memory | Yes, but the space cannot be created there | None |
| Kimi, Vibe, Z Code, DeepSeek | Their names and marks | Unknown to the store's app |
| Notifications | Direct, from a service on the phone | T3 Connect and Google's services only |

## What Pluto's app gets wrong

To fix before the switch to the server on v0.1.17:

- After three failed reconnections 1.5 s apart it stops trying
  (`frozen/crates/pluto-ffi/src/session.rs`, `ATTEMPTS`): a short loss of the network ends the
  notifications until the app is opened. Nothing in the app watches the network.
- A link request leaves its thread on "Input" with nothing to answer; a secret request can be neither
  answered nor declined; requests to move a thread or to send a report are not shown.
- An approval hides its reason and the hooks a push runs.
- Agents whose usage waits for the owner's permission look as if they had none.
- Whether the access token expires after 30 days, the server's default, is not checked.
