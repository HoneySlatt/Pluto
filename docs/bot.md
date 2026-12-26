# The Bot

One agent that never closes: it follows the owner's threads, watches things for them, reminds, and later talks with
them. **Nothing of it is built.** Why, and in which order: [ADR-0126](adr/0126-the-bot-in-two-steps.md). There is one
for each [profile](adr/0123-a-profile-is-a-server-of-its-own.md).

## The need

Asked on 2026-12-26, in this order: follow their code threads; watch things (a page, a price, a release, tests); talk
without end and know them; later, their mail and calendar. On the computer and the phone, in Pluto alone.

What the field shows, read the same day: one endless thread is hard to search, so what it follows has a list of its own;
trust is lost by stale messages, and by a stop that does not stop.

## BT1: watches, without a model (2 to 3 sessions, server and a small screen)

- **Delivers.**
  - Events of the threads it follows: finished, failed, waits. The server writes the line itself.
  - Watches of fixed kinds, a page, a price, a release, tests, each a form and never a script. Each look answers *same*,
    *changed* or *could not look*, the three told apart.
  - Reminders.
  - Alerts on the computer, a journal of what was looked at, one Pause that stops everything.
- **Touches.** A package of Pluto's on the server beside `ScheduledTaskService.ts`; a small page in today's client.
- **Waits** for A3.
- **Watch for.** After a sleep: wait for the network, look once at each watch, say it in one message. A page's address
  comes from the owner; its text is content, never an order.
- **Measured.** At rest, no process and no timer but the server's scheduler; two weeks of alerts: useful, useless, missed.

## BT2: the Bot (6 to 7 sessions)

- **Delivers.** Its conversation; the notebook the owner reads and corrects; the three levels of initiative; wakes with a
  cap; rights by project; its face; the phone.
- **Waits** for the client on uwui, CH2, CH3 and PH3.
- **How.**
  - **One history on screen, short sessions behind it.** A wake starts from the instructions, the memory, the notebook and
    the last messages, not from the whole history: it costs the same on the first day and a year later.
  - **Wakes have a thread of their own**, hidden, on the model chosen for them; it is also the journal. The conversation
    receives the result, or nothing.
  - **Who reads outside knows nothing of the owner.** The server fetches a page; one call without tools returns fixed fields.
  - **What needs a yes is stored by the server** and sent exactly as shown. Paying, publishing, deleting for good and
    changing an account always ask.
  - **One gate for every wake**: a reserve taken first, a limit of calls and time, everything counted.
  - "Free" gives more wakes, never more rights.
- **Estimated, not measured.** 2 to 4 US cents for a watch's wake on a cheap key.

## Later

Mail and calendar, read by a program apart, under a user of its own, which cannot send. Whether the assistant on the
screen ([Stage D](on-screen.md)) is this same Bot, with a voice and eyes, is decided when that stage opens.
