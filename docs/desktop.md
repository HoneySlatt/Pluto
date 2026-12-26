# The desktop

What Pluto's desktop client looks like and how it behaves on uwui, at the [roadmap](ROADMAP.md)'s Stage C.
Nothing of it is built. Why is in:

- [ADR-0123](adr/0123-a-profile-is-a-server-of-its-own.md): profiles;
- [ADR-0124](adr/0124-the-desktops-interface-on-uwui.md): the look, one window, what today's client takes;
- [ADR-0125](adr/0125-how-a-request-is-answered-and-where-it-shows.md): answering an agent, notifications,
  the capsule;
- [ADR-0126](adr/0126-the-bot-in-two-steps.md): the Bot, described in [its own page](bot.md);
- [ADR-0127](adr/0127-images-are-drawn-by-the-agents-plans.md): images.

Working pages and a design system (colours, type, spacing, motion, each part) were drawn with it, in a design
project of the owner's. Where they are kept is not decided yet; this page holds the rules without them.

## The need

Asked on 2026-12-26, the owner wants an interface as refined as Linear's, Raycast's or Apple's recent ones, black
and grey, dense enough to work all day. They hate wasted space, forms in dialogs, and outlines that change
colour while they type. They want nothing that they did not ask for in sight.

## The window

| Place | What it holds |
|---|---|
| The list, at the left | Pluto's name; Code or Chat; search; fold. Then what waits, the Bot, New thread or New chat, Scheduled, Library, the Dashboard (Code), and the projects with their threads. The profile at the foot |
| The content | A conversation, a page, or the settings |
| The panel, at the right | One thing at a time: changes, files, terminal, browser, agents, pull request, page |

- A subagent stands under the one that started it, at any depth, with the mark of its agent.
- The list folds to a rail; under 1240 points an open panel folds it; under 780 there is one column, and a button
  opens the list.
- The Dashboard alone may leave for a second window: tokens per minute over the last hour, every agent in a table
  that sorts, the request of the row chosen.

## The rules

1. **What needs the owner comes first; what does not is not there.** No empty box, no zero, no usage inside a
   conversation.
2. **A colour is a state**, with a shape of its own. The rest is grey.
3. **Nothing moves at rest**; a change takes 110 to 300 ms, and none with reduced motion.
4. **Undo rather than ask.** What can be brought back is done at once; what cannot (a merge) asks for a second
   press, which a double click is not. A stop is immediate.
5. **Pluto never says more than it knows.** Without the server, nothing is said to be done; an unknown value is a
   dash; whether the tests pass is said by the answer, not by a mark.
6. **No key is shown under the pointer.** The settings list them all.

## The states

| State | Mark | From |
|---|---|---|
| Waits for you | Amber disc, an exclamation mark | A request of this thread or of its subagents |
| At work | Blue ring, three quarters drawn, still | The run |
| Failed | Red cross | The run, its error |
| Finished, not read | Green disc | The run's end, the last reading |
| Wakes by itself | A small timer beside the age | `notifications::status`: stopped, with background work |
| At rest | Small grey dot | None of these |

## The main parts

- **A request**: [ADR-0125](adr/0125-how-a-request-is-answered-and-where-it-shows.md). Its page is one list for
  every profile, with the kinds of the server: a command, an edit with its lines, questions, a secret, a limit, a
  message.
- **The composer**: `+` at the left (files, modes, several models at once); the model, the effort and dictation at the
  right. `@` brings files and conversations, `/` commands and skills, `#` pull requests.
- **Under a message**, when the pointer or the focus is there: its hour, a copy, and what can be done from it (change
  it and keep both versions, go back to before it, ask again, go on in a copy). The place is kept, so nothing moves.
- **Under an answer**: what it used and kept
  ([CH4](chat.md#ch4--an-answer-that-shows-what-it-did-2-sessions-both-clients)), then files, commands and time.
- **Changes**: of the thread, not committed, or of one message; a file ticked once read; a piece undone; a remark on a
  line; the reading of another agent.
- **The Library**: a row of kinds in the owner's order (prototype, document, slides, sheets, desktop and mobile
  application, website, 3D, image, motion, game scene, the rest behind "All"). A kind opens a sheet: one sentence,
  a few choices, no form.
- **The settings**: pages by subject with a search; those of the profile and its projects apart from those that every
  profile shares; no Save.

## What the server does not send yet

Read in the contracts of T3 v0.1.17 (`orchestrationV2.ts`). The list of threads gives each thread's title, state,
model, branch, parent, last message, error and the hour a limit ends. The rest is known only by following a thread
whole.

| Shown | Today | Asked of Pluto's layer |
|---|---|---|
| A request's command and reason, in the list, the notification and the phone | Its id, kind, hour and two flags | Its words, bounded, with a mark when they are cut |
| Tokens per minute, over the last hour | Usage by day or by hour | An hour of counts per thread, kept in memory |
| Tokens, context and changed lines of each thread at once | In the thread's own stream | The last values, in the list |
| Rights that a thread keeps and its project no longer gives | `runtimeMode` of each thread | Nothing: the client compares |
| Images an agent can draw | Nothing | What each signed-in agent declares |
| A profile | Nothing | A folder, a port and a start for each server |

Until the layer sends a value the client shows a dash, or follows whole only the threads that wait or work.

## What the phone takes from it

For the design session of the phone's interface, beside [what both apps share](mobile.md#what-both-apps-share).

- **The words, the states and their shapes**, unchanged.
- **The three first rules**, above all the first: what waits comes before everything, and nothing says so when nothing
  waits.
- **The card of a request and its safety**: a card that has just come takes no touch for 600 ms, a double tap answers
  once, a command is allowed once read whole. In a notification, Allow only if the whole command fits.
- **One list for every profile**, the profile named. A phone is paired with each profile it follows.
- **The Library's kinds**, their order, and images by the agents' plans.
- **The Bot**: the same conversation and the same list of what it follows.
- **Undo rather than ask**, with the thumb.
- **What it draws its own way**: where Chat, Code, the Bot and the profile stand; how the list opens; what is under a
  message, without a pointer to show it; two panes on a large screen.
- **What it does not take**: the Dashboard, the panel at the right, the capsule, the keys, several rows chosen at once.

## On a modest machine

Detail goes first, never function: the ground's soft light and grain, then shadows, then changes of size. The floor
is the ROADMAP's lowest machine.

## Not verified

The pages were tried in a headless browser alone. Neither a real graphics card, 240 Hz, the floor machine nor a screen
reader was; two servers side by side were not either. The client is measured on its own.
