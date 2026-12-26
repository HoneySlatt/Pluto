# 0121. An agent acts on the owner's desktop under a lasting leave, application by application

- Status: Accepted; supersedes in part [0072](0072-privacy-secrets-and-the-sandbox.md) (computer use)
- Date: 2026-12-26

## Context

[ADR-0018](0018-the-markets-features-and-the-triage.md), then
[ADR-0072](0072-privacy-secrets-and-the-sandbox.md), allowed an agent on the owner's own desktop for
one task, never unattended. The owner now accepts it in daily use, and wants to be asked less often.

On Linux, a portal's question stops no ordinary program, and an agent with a shell gets round any
rule kept in Pluto's settings. Skydive's pause of a few seconds before sending did not keep two
testers' texts from leaving unwanted.

## Decision

**A leave for each application, lasting, withdrawn in one gesture.** The agent asks the first time.
Yuna keeps the leaves and checks each act; the question and the list are Hollow's. Brave is one
application: a leave for it covers every site open in it.

**On the owner's desktop only when they asked for it**, there or from their phone. With the screens
turned off, the work goes on. Once the session is locked, nothing works, neither sight nor hand.

**Four kinds of act always ask, at the moment they are done**: to pay; to send or publish; to delete
for good; to change an account, a password or a permission. The question shows what will happen: the
amount, the recipient, the text. There is no countdown: without a yes, nothing leaves. "Without
asking" is a setting for each kind, off by default, that only a person can change, never an agent.
What can be undone, the bin and drafts included, does not ask.

**Never, whatever the leave**: Bitwarden's window and secrets. Password fields are masked; the owner
types their secrets.

**Taking over.** The agent stops when the person uses the mouse or the keyboard in the same
application, and goes on by itself once they have stopped. A key of its own, read by Yuna before any
program, stops every agent for good.

**The agent that acts has no shell.** It is given named actions only. A program's command that runs
any code, such as Blender's or Obsidian's, is not behind a leave.

**A sign drawn by Yuna** says that an agent sees or acts; no program can cover it.

## Alternatives considered

- **A leave for each task**: the safest on paper; one ends by accepting without reading. **One leave
  for the whole desktop**: a page that lies would reach everything open.
- **Brave site by site** (recommended): the bank and the mail out of reach of a page that lies. The
  owner prefers one simple leave.
- **A pause that ends only on the person's word** (recommended): never a surprise, one gesture more
  each time.
- **Acting behind the lock**: against the rule of session locks, which give input to no other program,
  and a lost phone would open the desktop.
- **No question at all by default**: a mail sent or a purchase made by mistake is not taken back.

## Consequences

- Yuna's rule, that no agent ever reaches the owner's desktop, changes. It is Yuna's to write; until
  it has, every agent keeps to the present rule.
- A page that lies, open in Brave once it is entrusted, may lead the agent to any other site there.
  The four questions limit the harm.
- A click does not say what it does: the agent asks in doubt, and may be wrong. A program's own
  command declares it.
- Bitwarden's extension, inside Brave, cannot be hidden with certainty; the application of its own can.
- An agent that starts again by itself may do so while the person thinks.

## Validation and reconsideration

Reviewed reasoning; nothing is built. When it is: an act outside a leave refused by Yuna while the
agent insists; each of the four acts asked for in a test page and in a program; the lock ending
everything; the stop key working with a frozen program. Put again to the owner: Brave as one
application, if Yuna or an extension can tell sites apart without another question a day; what "stop"
is, if the agent starts again at the wrong time.
