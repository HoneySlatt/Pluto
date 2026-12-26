# On the screen

An assistant that hears the owner, sees what they show it, answers aloud, points, and acts on their
computer. What it is to be, what it needs of the owner's compositor (Yuna) and desktop shell
(Hollow), and what is built when they are ready. **Nothing of it is built yet.** Why is in:

- [ADR-0120](adr/0120-the-assistant-on-the-screen-waits-for-yuna-and-hollow.md): what it is, its two
  voices, what waits;
- [ADR-0121](adr/0121-an-agent-acts-on-the-owners-desktop-under-a-lasting-leave.md): acting on the
  owner's desktop, the leaves, what always asks, taking over;
- [ADR-0122](adr/0122-an-agent-beside-the-owner-has-a-lasting-space-of-its-own.md): working beside
  the owner, with accounts of its own.

## The need

Asked on 2026-12-26, the owner wants what OpenAI's Skydive does, for their projects, their creative
work (streaming, video, music, images, 3D) and their daily life (purchases, papers, messages, files).
**Voice, eyes and speed matter most; hands much less.** They gave no example yet of a sentence they
would say: ten real ones are asked for before anything is built, and what none of them needs is cut.

## The uses, in order

| Use | What happens | Where |
|---|---|---|
| **Show me** | A key held, a question spoken or typed, the focused window joined; the answer aloud, and the place marked. Nothing is touched | The owner's desktop |
| **Do it beside** | A chore of several minutes, or a program an agent builds and tries, while the owner goes on | The agent's own screen, invisible, opened in a window when the owner wants |
| **Do it here** | An act in an application the owner entrusted to it | The owner's desktop |

For acting, the means are taken in this order: the program's own commands; its accessible actions,
which move no pointer; then the picture, a pointer and keys.

## What was found on 2026-12-26

Read in the makers' pages, the tests of independent people and the code of open tools. Prices and
quotes were checked in the pages; nothing was tried but the last table.

**Skydive and the others**

- The testers' first complaint is the price of [listening in silence](https://learn.chatgpt.com/docs/features/skydive),
  which counts; then that it acts too soon. Two saw it publish or send
  [without asking](https://www.zdnet.com/innovation/openai-skydive-computer-use-agent-hands-on/).
- A voice played in a call made it open a page
  [in 2.6 seconds](https://mlq.ai/news/zoom-researcher-says-an-audio-clip-on-a-call-made-openais-skydive-act/).
- It has no Linux version, and its Pro plan is
  [not sold in the EEA](https://openai.com/index/meet-skydive/).
- No desktop we read about ships a pointer of the agent's own beside the person's.

**What agents do badly**

- Long work: the best model passes 45 % of 40 professional tasks in desktop programs, in about four
  hours each ([Vals AI](https://www.vals.ai/benchmarks/cua_work), 2026-12-21).
- Taste: told exactly what to cut in a video, the best four score 0.79; asked to choose, 0.33
  ([AgenticVBench](https://agenticvbench.com/)). An instruction that can be checked is done well;
  amounts, timing, listening and watching are not.

**The voice**

- A live model hears, sees and speaks at once. None of the subscriptions we read about pays for one.
  [GPT-Live-1.2](https://developers.openai.com/api/docs/pricing) costs $0.07 a minute with the screen,
  the model that thinks behind it apart; its first sound comes in 1.4 s
  ([Artificial Analysis](https://artificialanalysis.ai/speech-to-speech)).
- The other way: the machine transcribes, a model answers a direct question without tools, a local
  voice reads it. Estimated at 1.4 to 1.9 s before the first word, **never measured**. Through a
  coding agent's program, which has to start, it would be longer.

**What programs tell of themselves**, tried in an invisible Yuna, on empty profiles, without network:

| Program | Its accessibility tree |
|---|---|
| Brave 1.101, Firefox 162 | Whole pages: a button is found by its name |
| Kdenlive 26.12, GIMP 3.2 | Buttons, lists and boxes; some icons have no name |
| Ghostty 1.4, Element 1.12 | A tree; the terminal's text and Element's conversations were not checked |
| Zed 1.32, Blender 5.3 | Nothing |

**Programs' own commands.** OBS, Kdenlive, Blender, LibreOffice, Inkscape, REAPER, Ardour, mpv, media
players and Obsidian have some; so have Unreal and Bevy.
[Steam's terms](https://store.steampowered.com/subscriber_agreement/english/) and
[Discord's](https://discord.com/guidelines) forbid a robot on a person's account. The free
DaVinci Resolve has lost its scripts.

## What it needs of Yuna

Sent to Yuna on 2026-12-26; its own documents say what it decides.

| # | Need | When |
|---|---|---|
| 1 | Its rule changes: an agent reaches the owner's desktop through Yuna alone, in the applications entrusted to it, checked at each act, and no more once the session is locked. An agent's own Yuna stays as it is | With the desktop's features |
| 2 | The origin of each input (a person's device, an agent) goes along the whole input chain, so that an agent's input may later go to one application while the person's goes to another. No second `wl_seat` | A sentence in the design of the seat's rules, before they are written |
| 3 | The picture of one window at the size asked, once or when it changes, even covered, hidden, or on a screen turned off; such a window keeps drawing while an agent watches it, and the screen stays off | With captures, then the desktop |
| 4 | A window never captured is not told to agents either: no title, no place in a list | With the desktop's features |
| 5 | A sign that an agent sees or acts, drawn by Yuna, that no program covers | With the desktop's features |
| 6 | A stop key, read before every program, that ends every agent's rights at once; the person's hand in the application pauses the agent | With the desktop's features |
| 7 | An agent's input is not the person's presence: it lights no screen | With the desktop's features |
| 8 | A window's place and its changes given to Hollow, for marks that follow it | With Hollow's interface |
| 9 | For an agent's own Yuna: a lasting home beside the throwaway one, with a keyring, the network and sound; shown in a window of the desktop, where the person signs in | With the test output in a window |
| 10 | In `yuna mcp`: wait until a window has settled; refuse a click aimed at a picture that has changed; say what each tool returns | Any time |

Not asked: a live window moved from one compositor to another, which nothing does (a project is opened
again on the other side, or the agent's screen is shown in a window); a second seat, which Chromium
and Electron ignore; acting behind the lock.

## What it needs of Hollow

1. The bar: called by a key, it listens or takes text, says what it is doing (listens, looks, thinks,
   speaks, acts) and shows the answer. The conversation, the models and the memory stay Pluto's,
   reached over a documented interface.
2. Marks drawn over a window, which let clicks through, follow it, and stay out of captures unless
   the owner wants them there.
3. The question "may it use this application?", the list of the leaves given, each withdrawn there.
4. The question before an act that cannot be undone, with what will really happen.
5. The agents at work, each with its stop.
6. What a password manager copies is hidden from agents, like password fields.

## The owner's applications

SlimeEngine, Magnolia and Opium have already chosen one way for agents to drive them: uwui's core
for agents, where an application declares each action once, for its interface, scripts and agents
([SlimeEngine's ADR-0218](https://github.com/HoneySlatt/SlimeEngine/blob/main/docs/adr/0218-one-core-for-agents-in-uwui.md)).
Pluto asks for nothing else. One thing is missing for the questions above: an action says when it
**leaves the machine or costs money**. Asked of uwui on 2026-12-26.

## What Pluto builds

Once Yuna is the owner's desktop and Hollow draws its surfaces. Sizes are rough; they are planned
again then.

| | What | Checked by |
|---|---|---|
| OS0 | The trial, on the owner's go: from the end of a sentence to the first word heard, in French, with a picture, each way ten times or more | A way that misses 2 s more than once in ten is dropped; if none holds, the design is taken up again |
| OS1 | *Show me*, by the voice without a bill | The delay above; marks on the right place on 30 test windows |
| OS2 | The live conversation, under the user's cap | Closed at the cap and on silence, tested against a fake; the spend shown |
| OS3 | *Do it beside*, in the agent's own space | A sign-in kept from one day to the next; nothing of the owner's home reachable |
| OS4 | Programs' own commands, each ticked: OBS, media players, then what the ten sentences ask | No script and no code behind a leave |
| OS5 | *Do it here* | An act outside a leave refused by Yuna, not by the agent |

**The way to speed.** At the key's press, the microphone, the connection and the picture open
together. A question gets its answer without tools, spoken sentence by sentence; an agent starts only
when there is work to do.

## Limits, stated plainly

- **A button may lie.** A program's own command says what it does; a click on "Continue" does not. The
  agent asks when in doubt, and will sometimes be wrong.
- **Bitwarden's extension lives in Brave.** Yuna can hide the window of Bitwarden's application, not
  the extension's. Pluto drops a picture where it recognises it, which is no guarantee.
- **Accessible actions go through D-Bus, not through Yuna.** Any program of the owner's can use them.
  The agent that acts has therefore no shell and no script: only the actions Pluto gives it.
- **On a stream or a recording**, hidden windows are hidden from what asks Yuna, not from a recorder
  that reads the screen through the kernel. What an agent costs a game or a sound session is not
  measured.
