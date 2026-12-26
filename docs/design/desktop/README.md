# The desktop's interface, drawn

The working page and the design system of Pluto's desktop client on uwui. It is a model for who builds it,
never the client: its code is not taken over. What was decided is in [The desktop](../../desktop.md) and in
[ADR-0123](../../adr/0123-a-profile-is-a-server-of-its-own.md) to
[ADR-0127](../../adr/0127-images-are-drawn-by-the-agents-plans.md).

- **To see it**, open `capsule.html` in a browser, from the disk. It needs no network. Its address opens a
  screen: `#place=code&open=t1`, a thread at work; `&side=changes`, its changes; `#place=waits`, what waits;
  `#place=chat`, the chat; `&theme=light`, the light look.
- **To change it**, edit `parts/`, then run `python3 docs/design/desktop/build.py`, which writes the page.
  `capsule.html` is never edited by hand.

Values are those of `:root` in `parts/capsule.css`. If the page and this file differ on a size or a colour, the
page is right; on a rule, this file is. Projects bear real names; threads, figures and answers are invented, and
the brands shown only name what an agent or a program is.

## What it is

Pluto is where one person talks with AI and runs many coding agents. The interface is quiet, black
and grey, and close to a well-made editor. Three rules settle most questions:

1. **What needs the owner comes first, what does not is not there.** When nothing waits, nothing
   says so: no empty box, no zero.
2. **Colour is a state.** Everything else is grey.
3. **Depth is for what floats.** A side panel floats once. Nothing floats on something that floats,
   except a menu.

## Colour

Carbonfox's blacks, neutral. No tint in the greys, no gradient but the horizon.

| Role | Name | Dark | Light |
|---|---|---|---|
| Ground | `--bg` | `#161616` | `#f6f6f7` |
| Side panels, panes | `--side` | `#121212` | `#efeff0` |
| Menus, dialogs | `--float` | `#222222` | `#ffffff` |
| Fields, code | `--well` | `#0f0f0f` | `#ececee` |
| Button, and its hover | `--fill`, `--fill-2` | `#252525`, `#323232` | `#e5e5e7`, `#d9d9dc` |
| Lines | `--line` | `#262626` | `#e0e0e2` |
| Text, second, third | `--text`, `--muted`, `--faint` | `#f2f4f8`, `#b6b8bb`, `#a0a2a6` | `#161616`, `#47494d`, `#56585d` |
| Marks that carry no text | `--dim` | `#606266` | `#a2a4a8` |
| Main button and its text | `--main`, `--main-ink` | `#dfdfe0`, `#161616` | `#222325`, `#ffffff` |

**States** keep one colour everywhere, and a shape of their own, so that colour is never alone:

| State | Colour | Dark | Light | Shape |
|---|---|---|---|---|
| Waits for you | `--wait` | `#f0b440` | `#f0b440`, text `#7f5300` | Disc with an exclamation mark |
| At work | `--work` | `#78a9ff` | `#2f62b8` | Ring three quarters drawn, still |
| Failed | `--bad` | `#f77fa9` | `#a81f58` | Cross |
| Finished, not read | `--done` | `#46c880` | `#0f7a41` | Disc |
| At rest | `--faint` | | | Small dot |

- One main button at most in a view. It is grey, not coloured.
- A destructive act is `--bad` at its second press, not before.
- Logos of projects and agents are the only other colours. The Bot's face is grey unless its
  owner chooses a colour in its settings (white, black, yellow, orange, pink, violet,
  blue, green).
- Text meets WCAG AA (4.5:1) on every ground, the horizon included.

## Type

Geist for the interface, Geist Mono for code, commands, paths, times and figures that line up. Geist
Serif only in a page that Pluto writes. All under the SIL Open Font License.

| Size | Use |
|---|---|
| 11 | Counts, marks of a tight table |
| 12 | Captions, code in a row, axes |
| 13 | Secondary text, tables, section titles |
| 15 | The text of the interface and of answers; line height 1.5 to 1.65 |
| 17 | Title of a card or a request |
| 20, 24 | Title in a page, a figure |
| 30 | Title of a page, one a view |

Weights 400, 500, 600. Figures are tabular. A line of an answer holds 45 to 80 characters.

## Space, corners, depth

- **Spacing**: 4, 8, 12, 16, 24, 32, 40. Space groups before a line does, a line before a box.
- **Controls**: 28, 32, 36, 44, 56 high. 32 is the ordinary one; 44 at least under a finger.
- **Corners**: 5 for small marks, 9 for controls, 12 for cards, 16 for panels and menus, 22 to 26 for
  the capsule. A corner inside another is the outer one less the gap.
- **Depth**, two levels: `--lift` for a panel on the ground, `--shadow` for what opens above. No blur
  behind, no glass.
- **Icons**: Lucide, 24 grid drawn at 14 to 18, one stroke. One icon, one meaning.

## The horizon

A grey planet's edge under the whole window, with a fine grain that hides the steps of so dark a
gradient. It never moves and costs nothing at rest. It is a setting: Horizon or Plain. Space is
recalled there, in Pluto's logo and in the Bot's face, nowhere else.

## Motion

| Duration | For |
|---|---|
| 110 ms | Hover, colour, opacity |
| 160 ms | A switch, a menu that opens, a chevron |
| 200 ms | A panel, a width, something that leaves |
| 300 ms | The window's arrival, the capsule that opens |

- One curve: `cubic-bezier(.2, 0, 0, 1)`.
- **Nothing moves at rest.** No spinner turns: a ring three quarters drawn says it. A time on screen
  changes once a second only for what works.
- Reduced motion: every change is immediate.

## The window

- **The list** at the left (284 to 336 wide, dragged from 230 to 460), the **content**, and one
  **panel** at the right (420 to 680, up to 55 % of the window). `Ctrl B` folds the list to a rail.
- Top of the list: the logo, Pluto's name, Code or Chat as two icons, search, fold. Then what waits,
  the Bot, New thread (or New chat), Scheduled, Library, Dashboard (in Code), then the projects.
- Threads are grouped by project, always: no second order to choose. Who waits is said above the list, and the
  Dashboard sorts by state.
- Bottom: the profile. Its menu holds Settings, Usage, Pull requests and the other profiles.
- The panel holds one thing at a time: changes, files, terminal, browser, agents, pull request, page.
  It has no usage or context: the conversation is not a dashboard. In Code, a small ring in the
  composer opens them.
- Under 1240 px an open panel folds the list to its rail; under 780 px there is one
  column, and a button opens the list over the page.
- **Where a system draws its window buttons at the top right**, the header leaves them room.

## The parts

- **Row of a thread**: state, title, age. Bold when it waits. Its live subagents under it, each with
  the icon of its agent.
- **Request** ("Waits for you"): a page, not a pile of dialogs, and one list for every profile. Who asks,
  what, the whole of it, what it will do, then Decline, "Do this instead", Allow. Its kinds are the
  server's: a command, an edit with its lines, one or several questions, a secret, a limit, a message.
  The same card serves the capsule and the Dashboard.
- **No answer by accident.** A card that has just come, or has just moved, takes no press for 600 ms; the
  second press of a double click and a held key do nothing. Allow works once the last line of the
  command has been on screen, each line before it too; a refused press says so. A new request never
  replaces the field or the card in use. `A` goes to the request and `Ctrl Enter` allows it: words typed
  outside a field can never do it. Digits, `J` and `K` belong to the card that has the focus. After an
  answer the focus goes to the next card. An empty key is not given. A new request is said once to a screen reader.
- **"Do this instead"** puts the request above the field: what is sent is its answer.
- **Capsule**: shows what waits when Pluto is not in front. Comes by itself, leaves when nothing
  waits, never over a full-screen application. It shows what waits in every profile and names the
  profile when it is another one; the answer is given from there, without changing profile.
- **The system's notification** is the base, on every system; the capsule comes in its place where the
  system can hold it (a layer surface, as Niri has). It bears Open and Decline, and Allow only when the
  whole command fits in it. In a game, full screen or borderless, nothing shows and nothing sounds: what
  waits is there when one leaves it. The system is asked whether a game is in front; where it cannot say,
  its own "do not disturb" decides.
- **Composer**: one field. The send button appears with the first letter; until then, dictation, and
  in Chat the live conversation. Attachments and modes sit behind one `+`, the same in Chat and Code. The `+` is
  alone at the left; at the right, the agent's mark and its model, the effort, the ring (Code),
  dictation. What an agent may do alone is not there: it is chosen once in the project's settings.
  It shows only when a thread at work keeps a right its project no longer gives, with a way to stop it.
- **Effort**: a slider whose stops are what the agent offers, with a bolt for fast mode where the
  agent has one. In fast mode its fill becomes a sky that streams by, only while the panel is open;
  closed, a small bolt stays beside the effort.
- **Live conversation**: it goes on when its chat is left. A line at the foot of the list, then the
  capsule once Pluto is behind, show that the microphone is open and cut it in one click. As soon
  as Pluto cannot be sure it is seen, the microphone turns off. Changing profile
  ends it.
- **An answer** opens on its first sentence as a title, up to 120 characters; the rest, or a longer
  sentence, is text. Under it, only what the server knows: files, commands, time. Whether the tests
  pass is said by the answer. At its end: see *Under a message*.
- **Under a message**, when the pointer or the focus is on it (always under the last answer, and where there
  is no pointer): its hour, with the full date in its bubble, and a copy. Yours can be changed: in a chat in
  place, with each version kept and a way between them; in a thread, back to before it, with or without its
  files, or in a copy. An answer can be heard, asked again of the same model or of another, or gone on from
  in a copy. The place is kept, so nothing moves. The hour is a clock time, never "3 minutes ago": nothing
  is redrawn while one reads.
- **A piece of the text**, once chosen, offers Quote, Ask beside and Copy. A table is copied as cells, a
  block of code is kept as a file, an image opens large, a step that ran commands opens on what they said.
- **A long conversation** has a mark at the right for each of your messages; `Ctrl` with an arrow goes
  between them.
- **While you write**: `@` brings files and conversations, `/` commands and skills, `#` pull requests; the up
  arrow brings the last messages back; files are dropped anywhere on the conversation or on a row.
- **Several models** can be asked at once: answers side by side in a chat, a thread and a worktree each in Code.
- **In the list**: `Ctrl` or `Shift` and a click choose several rows; a card says more after half a second; a
  thread is put away until a chosen time; a chat can be locked away, out of the list and of the search.
- **Search** reads names, commands and settings, then what was said, the files and the code.
- **A subagent of a subagent** stands under the one that started it, and its page says for whom it works.
- **A thread that will wake by itself** has its own mark: neither at work nor finished.
- **Changes**: of the whole thread, not committed, or of one message. Find a file, tick what was read (it
  folds), undo a piece, press a line's number to write about it. Another agent can read them: its remarks
  stand under the lines, and go to the agent only if you say so.
- **Plan first**, in the `+` of Code, holds for one message: the agent answers with a plan, and
  you agree, change it, or send it to a new thread. It changes nothing before.
- **A limit** names the threads it touches. Paused, they say until when, and resume in one press.
- **Temporary chat**, on the empty page of Chat: it goes when another chat is opened, and nothing in it
  is remembered. Undo brings it back for a few seconds.
- **Above a conversation**: project and name at the left; Run, open elsewhere, the branch or worktree,
  then the next step of Git at the right. The button of that step leaves once nothing is left.
- **Setting**: name, one line when the name is not enough, and one control at the right. No Save
  button: it applies at once.
- **A choice inherited** is grey and without a box; one made here has a box and says what the others
  use. The first line of its menu is "As everywhere".
- **The settings** are pages by subject, with a search: this profile, its projects, then what every profile
  shares. A model is named with the mark of its maker. What a shape already settles has no setting.
- **Library**: one row of kinds, in the owner's order, the others behind "All"; one's own can be added. A
  kind opens a sheet: a sentence, a few choices of its own, empty sheets that stay in place while it draws.
- **Images** are drawn by the agents' own subscriptions (GPT Image, Nano Banana, Grok Imagine). Pluto offers
  those that a signed-in agent declares; an API key is an option, never asked for, and never handed over
  when the subscription is chosen.
- **Memory** is a list in the profile's settings: each line can be corrected or forgotten, with Undo.
- **Creating something** is a sentence to complete or a palette, never a form in a dialog.
- **Undo before asking.** What can be brought back is done at once, with Undo in the message at the
  bottom; it is sent when that message leaves. What cannot (a merge) asks for a second press in the
  same place, which a double click is not. A stop is immediate and offers no Undo: nothing can un-stop an agent.
- **Empty**: one sentence that says what will be there, and the action that starts it.
- **Failed**: what happened, what was kept, Try again, and another agent when there is one.
- **Cut off**: a line above the composer, or at the bottom of a page without one; reading goes on, and
  messages wait to leave. Everything that needs the server is refused and says so; only
  what shows or writes in a field goes on.
- **Keys**: a single letter can be changed or turned off in the settings; two never share one.

## Profiles

Each profile has a server of its own: its threads, chats, memory and sign-ins are never read by
another. Pluto alone joins what waits, to show one list. The look, the keys and the machine are
shared. Two limits are said plainly: an agent with full access can read any file of the same user,
and each server that runs takes memory, still to be measured.

## The Dashboard

Pluto has one window. The Dashboard alone can leave for a window of its own, on another screen.

A desk for whoever runs many agents. Dense on purpose; everything else is not.

- From the top: figures, the hour as a curve with the chosen thread in bars, the agents in a table,
  the ticket of the chosen row, the operations.
- A figure answers a question: who needs me, who works, what is stuck, what is left of my limits.
  Tokens per minute is the last sixty seconds. What a thread did stays in the hour after it stops.
- The curve takes the whole width. No picture stands beside it: a planet that turned there was tried and
  taken out, because it said nothing about the work.
- Live changes are grouped, four a second at most. A figure that changes lights for 230 ms.
- On a window of at least 2200 × 1250, each agent at work has its own strip on the chart's time axis.

## Keyboard

`Ctrl K` everything, `N` new, `1` to `5` the places, `J` `K` the rows, `Enter` opens, `A` goes to a request, `Ctrl Enter` allows it,
`/` writes, `Esc` goes back one step. A letter acts only outside a field. Focus is a 2 px
line, always visible, except in a text field: its caret says it, and its outline never changes.
`Ctrl F` finds in the conversation. Settings, Keyboard lists them all, and no bubble
or row shows a key under the pointer.

## Words

Plain English, short, the same word for the same thing. Say what happens ("Deleted. Its branch
stays."), not what the software feels. No exclamation mark, no "please", no "successfully". An
unknown value is a dash.

## On a modest machine

The floor is an Athlon 3050U with 4 GB. Detail goes first, never function or fluidity.

| Effect | Without it |
|---|---|
| Horizon and grain | The plain ground |
| Shadows | The line alone |
| Panel and capsule that change size | They appear |

## Asked of uwui

The rows marked *(design)* in [what Pluto asks of uwui](../../uwui-needs.md#general-needs).

## Not measured

The page was checked in a headless browser, without a real graphics card: neither 240 Hz, nor the
floor machine, nor a screen reader. The native client has to be measured on its own.

## Before uwui

Today's client takes nothing of this but the first part of the Bot, after the new server is in use. The
rest waits for uwui, and is built once.

## Sources

Icons: Lucide (`parts/LUCIDE-LICENSE`). Fonts: Geist, Geist Mono (`parts/fonts/OFL.txt`).
Logos belong to their owners and only name their products.
