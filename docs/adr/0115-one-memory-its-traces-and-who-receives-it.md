# 0115. One memory: the server writes it, shows it, and says who receives it

- Status: Accepted; supersedes in part [0020](0020-the-chat.md) (the memory) and
  [0112](0112-deepseek-mistral-and-local-models-through-opencode.md) (the chats' memory and Python
  leave T3's files for an outside program); superseded in part by
  [0123](0123-a-profile-is-a-server-of-its-own.md) (one memory for the owner)
- Date: 2026-12-26

## Context

One memory serves every model. The owner wants it to know who they are, their tastes, their code and
design projects and their old chats, by itself, and to show always what it used and kept.

Today:

- a chat in a project does not receive the owner's memory;
- 90 seconds after a chat falls quiet, a model reads it again and adds, rewrites or deletes memories,
  leaving only a line in the log;
- a memory does not say where it comes from;
- the memory's tools share a lock, but the background writer and the clients' file writes do not: one
  can erase the other's change;
- a change does not reach a chat already open with Claude.

[ADR-0112](0112-deepseek-mistral-and-local-models-through-opencode.md) wanted the memory and Python in
a program outside the server. Looked at closely, they add ten lines to one file of T3's; outside, the
program would run once for each agent, without a lock between them, without always knowing which chat
calls it, and the server would still have to put the memory into the prompt.

## Decision

**The memory and Python stay on the server, in Pluto's own packages.** The rest of ADR-0112's rule
stands: what else an outside program can give, or a setting hold, leaves T3's files when next touched.

**The server is the only writer.** Agents, clients and the background writer ask it for a change. A
change names the version it replaces, is refused if another came first, and is announced to every
client. Files are how it is stored and exported.

**It learns by itself, and shows it.** Each memory added, changed or deleted is marked in the chat it
comes from, with the message behind it, and undone in one gesture. What is deleted is kept 30 days. A
memory guessed rather than said is marked so. The background reading goes to the provider of the chat
that is read, and its cost is shown. A local model's chat is read by a local model only.

**What each chat knows**:

- the owner's memory, in the main space and in every project of the chat;
- a project's own memory, in that project alone;
- the names and dates of the code and design projects under way, from Pluto's database, without a
  model;
- an old chat or a thread, only when the agent looks it up for the question asked;
- a temporary chat, nothing, and it leaves nothing.

At most 1,500 tokens of it come with a chat; a stated rule selects them. A change made reaches an open
chat with its next message.

**Who receives it.** Every provider the owner allows receives the short memories: one switch for
each. The text of an old chat or of a project leaves for a provider only when its model looks it up,
and it is shown under the answer. A project marked private never leaves: neither its name, its text,
nor a memory drawn from it. Code agents do not receive the memory by default; a thread can ask for it.

**It starts from what others know.** The owner pastes what another assistant says of them, then keeps
or refuses each line.

**It is the owner's**: read, edited and exported whole.

## Alternatives considered

- **Everything to every model**: nothing to set, and any text may reach any provider.
- **No provider until allowed**, or **each provider only what was said with it**: more careful, but
  most models stay strangers, or there is no longer one memory.
- **The owner approves each memory**: no false memory, and a chore that, left undone, teaches nothing.
- **Memories kept during the chat only**: no hidden reading and no quota, but fewer things kept.
- **A program of Pluto's own over MCP**, with files as the contract: rejected for the reasons above.
- **Summaries of the code projects written by a model**: quota spent in the background, for a text
  soon out of date.
- **The whole histories of ChatGPT and Claude imported with it**: later, on the owner's word
  ([ADR-0114](0114-the-chats-foundations-before-uwui.md)).

## Consequences

- An update of T3 still carries the memory's and Python's few lines in its files.
- The phone reads today's `memory.json`: it stays written until the phone reads the new form.
- The background reading costs a little of the quota of the chat's own provider.
- A page of the web read in a chat could ask an agent to look up private text and send it out. CH3
  states and tests the guard for a chat that does both; until then, looking up old threads stays as it
  is.

## Validation and reconsideration

CH3's measures are in [The chat](../chat.md). The faults above were read in the code of the server's
next version, and the project's was seen on a scripted agent. That 1,500 tokens suffice is an
assumption; CH3's rule of selection is tested on questions whose answer is in the memory.
