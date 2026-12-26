# The phone

What Pluto's Android app must do, how it is organised, and in which order it is built until it moves
to uwui. The status is in the [plan](PLAN.md); why is in:

- [ADR-0117](adr/0117-how-the-phone-reaches-the-computer.md): reaching the computer from outside;
- [ADR-0118](adr/0118-the-phones-notifications-are-pushed.md): notifications;
- [ADR-0119](adr/0119-what-the-phone-gains-before-uwui.md): what is built in today's app, what
  waits, and the order;
- [ADR-0018](adr/0018-the-markets-features-and-the-triage.md): the whole of what the app is to
  become.

## The need

Asked on 2026-12-26, the owner uses the phone outside, at home away from the desk, and with the
computer off. They chat, follow and unblock agents, start and steer them, and read again. **One
priority: a really good chat.** Of code, they read the summary only.

What hurts: notifications missing or late, a reconnection at each opening, writing, and finding
things. Outside, nothing works: the server answers on the home network alone, and the phone's
always-on VPN holds the one place Android gives. No machine is always on for now.

What they want of notifications: an agent blocked, work finished, a failure or a limit; a chat's
answer by a switch on each chat, off by default. While they are at the desk the phone stays silent,
and takes over after a few minutes without an answer. The locked screen says that an agent needs
them, nothing more. They approve from the notification, the phone unlocked.

Aloud: dictate, listen to an answer, hold a conversation, in French and English. Ways in: sharing to
Pluto, a shortcut. Neither a widget nor the phone's assistant.

## What was found on 2026-12-26

On an emulator (Android 14), the app of `b7ee832`, a server 0.1.17 of its own and a scripted agent in
place of Claude Code. Battery, deep sleep, a mobile network and the feel are not judged here.

**Repaired the same day**, on the owner's go: a notification lost when Android stopped the app; none
after a restart of the phone; none for a request that came just before leaving; a draft lost; a sent
message out of view; a composer that promised files and commands.

**Left:**

| Fault | Proof |
|---|---|
| A message can go twice: after a cut, or a receipt later than 30 s, its text comes back, and sending it again makes a new message | Read: new ids at each send (`pluto-core/src/commands.rs`); the server recognises a command sent again under its id (`Orchestrator.ts`) |
| Each opening asks for the whole list of threads, about 1.6 KB each: some 3.7 MB for 2,300 threads | Read (`protocol.rs`, `ShellChangeLog.ts`) and multiplied, not measured. T3's own clients ask for a trimmed list, or for what changed |
| The phone must be paired again after 30 days, from the computer | Read (`SessionStore.ts`): only a device paired with a proof key is renewed |
| Without the server nothing can be read | Seen |
| A connection that dies in silence while the phone sleeps is noticed at its waking | Read |
| A request in Chat shows nowhere in Code, and the reverse; the app opens on an empty page, not on the last conversation | Seen |
| Mathematics as raw LaTeX; no copy or redo under an answer; an agent's page "opens on the computer"; search in titles alone | Seen |
| No project can be created from the phone; the keyboard stays over the drawer; the "Continue" chip is cut at the edge | Seen |
| Icon buttons, Send among them, have no name for a screen reader | Read, and seen in the accessibility tree |

**What holds**: reconnection when the network returns, notifications while the app lives, the
approval card with its hidden characters shown, text at 1.6 times its size.

## What the field does

ChatGPT's, Claude's, Gemini's and Grok's apps, and those that drive agents (T3 Code, Happy, Orca,
Paseo, Copilot, Codex, Claude's Remote Control), read in their documentation, code and users'
reports.

**To take**
- One place for what needs the owner, cleared from any device; the first answer wins everywhere.
- The exact command on an approval, and "do this instead" beside Approve and Decline.
- No ring while the owner is at the machine; separate switches for "finished" and "needs you".
- Open from what the phone holds, then catch up. A message kept until the server has it.

**To avoid**
- A dead connection shown as alive; a push trusted without a sign when it fails.
- Approve taken out of notifications; questions answered by themselves; "sent" for what waits.
- Notifications that depend on one company's cloud and on Google's services.
- Dictation sent at the first pause.

We found none that approves from a locked phone today, nor one that pushes without Google's services.

## Principles

1. **What decides is in Rust**, in `pluto-core` or on the server: today's app and the app on uwui take
   it as it is. Kotlin draws it plainly.
2. **The phone never says more than it knows**: sent, waiting, not delivered, connected.
3. **A message is sent once.** What cannot leave waits, in sight, and can be taken back. An approval
   never waits: it is given to the request on screen, or not at all.
4. **The home network's path always stays**, whatever is added beside it.

## What both apps share

Where the design sessions of the desktop's and the phone's interfaces start from. What it looks like
is theirs.

- **Two places, Chat and Code**, the same words and the same conversations on both. The owner leans
  towards a bar at the bottom of the phone, with the side panel kept for memory, projects, scheduled
  tasks, usage and settings. The phone's interface session settles it.
- **What waits for you**: one list for both places, above everything: an approval, a question, a secret,
  a limit, from subagents too. Each row says what is asked, by which conversation, and since when.
  Answered on one device, it leaves the others.
- **A conversation** has one state among: works, waits for you, failed, finished and unread, at rest.
  The same rules give it on both (`pluto_core::notifications::status`).
- **A chat** shows the question, the answer, then one line: what it used and kept
  ([CH4](chat.md#ch4--an-answer-that-shows-what-it-did-2-sessions-both-clients)). Versions of a chat are
  one chat.
- **A thread of code** shows on the phone the request, the answer and a summary of the changes; the
  desktop adds the diff, the files, the terminal.
- **A request** is one card with the same content in the thread, in the list and in the notification:
  what exactly would run, why it is asked, the choices. On a small surface it may say less only if it
  then opens the whole.
- **A message** is typed, waiting, sent, or refused with its text back.
- **Reading above** is never disturbed: a view follows the end only for one who is there.
- **What stays apart**: density, shortcuts, panels side by side and drag on the desktop; one column, the
  thumb's reach, the share sheet and notifications on the phone.

## Milestones

A session is one agent's work on one milestone; the sizes are rough.

### PH1 — Sent once, opened light (1 to 2 sessions, core and app)

- **Delivers.** A message sent again under its own ids until its receipt; the list of threads trimmed
  and resumed as T3's clients ask for it; *What waits for you* above both places; the app that opens on
  the last conversation; names for screen readers on every control.
- **Touches.** `pluto-core` (`protocol.rs`, `commands.rs`, both shared with the desktop), `pluto-ffi`'s
  session and views, `Home.kt`, `Drawer.kt`, `Widgets.kt`.
- **Waits** for A2's lots on the client (`a2-kept`, `a2-timeline`, `a2-states`): the same files of the
  core.
- **Measured.** Bytes and time from opening to a list that can be read, with 2,300 threads, before and
  after. The connection cut at each step of a send: one message on the server, never two.

### PH2 — The computer reached from outside (2 sessions)

- **Before it, a trial without code**, with the owner: [below](#checked-by-hand). If it fails behind the
  phone's VPN, the decision comes back to the owner.
- **Delivers.** `pluto-link`, a small Rust program beside the server, which takes paired devices by their
  key and passes their connection on, reading nothing; the same transport in the app; the pairing code
  that carries both; a device removed at once from both; a session renewed while the phone is used.
- **Touches.** A new crate; where `pluto-core` opens its connections; the pairing (`pairing.rs`,
  `Scanner.kt`, the desktop's Connections page); the Nix package.
- **Waits** for A3.
- **Measured.** From opening to connected, at home and on a mobile network; from Wi-Fi to mobile without
  losing the thread; the app's size; a stranger's key refused; `pluto-link` at rest.

### PH3 — Alerts that arrive (2 sessions, server and app)

- **Delivers.** [ADR-0118](adr/0118-the-phones-notifications-are-pushed.md): the server's package that
  pushes, encrypted, on T3's own events; the desk's presence, the delay, the switch on each chat;
  Approve, Decline and a reply from the notification; the last lines of an answer in it; the alerts that
  never came named at the next opening; a test button. The kept connection leaves the app.
- **Touches.** A package of Pluto's on the server with one marked line; `pluto-ffi`'s `notices.rs`,
  `Notifications.kt`, `ConnectionService.kt`.
- **Waits** for A3; for PH2 to answer from outside.
- **Measured.** On the owner's phone: alerts sent and received over a week, their delay, the battery with
  and without. On the bench: the push service down, the phone away for a day, an alert answered on the
  desktop first.

### PH4 — Read and prepared without the computer (2 to 3 sessions, core and app)

- **Delivers.** The last 30 days, 500 MB at most, encrypted on the phone, read and searched at once
  while the connection is made; messages and new chats that wait, in order, with their files, and leave
  by themselves; drafts under the same encryption, with their attachments and the answers typed to a
  question.
- **Watch for.** A refused id stays refused; a file sent more than a day ago is gone from the server and
  must be sent again; a new thread waits for a fresh list; a temporary chat is never kept.
- **Touches.** A new store in `pluto-core`; the session, `Thread.kt`. An encryption library, to ask the
  owner for.
- **Waits** for PH1; never beside CH4, which changes the same screen.
- **Measured.** From a cold start to the last conversation readable; the store's size; the app killed at
  each step: nothing lost, nothing twice.

### PH5 — The chat's screens and the voice (2 to 3 sessions, app)

- **Delivers.** The organisation that the phone's interface session settles; actions under an answer
  (copy, redo, listen); an agent's page opened; the chat space and its projects created from the phone;
  sharing to Pluto and the shortcut; dictation; a conversation aloud
  if [the trial](chat.md#what-waits) says it is worth it.
- **Waits** for that session, for CH4, and for the desktop's reading aloud.
- **Drawn again on uwui**: kept plain for that reason. If uwui's phone work is near by then, it goes there
  instead.

The rest of the chat on the phone (mathematics, search in messages, versions grouped, sources,
memories, research) comes with [CH3 to CH5](chat.md#what-the-chat-asks-of-the-phone).

## Order

PH1 once A2's lots are merged, before the switch (A3). After A3, two tracks at once: the chat (CH2 to
CH4, then as [planned](chat.md#order)) and the phone (PH2, PH3, PH4). PH4 and CH4 follow each other. PH5
comes last.

## Today's app or uwui

| Wish | Where | Kept by uwui |
|---|---|---|
| Sent once, light opening, what waits for you | `pluto-core` | All but the drawing |
| From outside | `pluto-link` and `pluto-core` | All |
| Alerts | Server; Android's part in Kotlin | The server's part, the rules |
| Offline, messages that wait | `pluto-core` | All but the drawing |
| Organisation, actions, sharing, shortcut | Kotlin, plain | Nothing but the choices |
| Motion, glass, two panes on large screens, live notifications refined | uwui alone | — |

## What waits

- **Chatting with a model while the computer is off**: the owner wants nothing built for it. An
  always-on machine of theirs, a rented one perhaps, would run the whole server instead.
- A widget, models on the phone, the fingerprint asked for sensitive actions, files and a terminal on
  the phone: in ADR-0018, for the app on uwui.
- What the phone could ask of an agent that drives the computer: to see its screen and to stop it.

## Checked by hand

What no emulator tells, for the owner:

1. **The trial of PH2.** `dumbpipe`, iroh's ready-made pipe, between the computer and the phone's
   Termux, the VPN on: does Pluto open on `127.0.0.1` from a mobile network, how fast, and still after
   an hour of sleep? Its ticket opens the server's port to who holds it: it is ended after the trial.
2. **After an update**: a restart of the phone, then an agent's request with Pluto never opened.
3. **A night** with notifications on: the battery used, and a request made at the end of it.
4. The feel: the thread that follows its end, the keyboard, one hand.
5. The pairing code read by a real camera ([debt](debt.md)).
