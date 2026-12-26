# The chat

What the chat space lacks, what is built for it, and in which order. *The chat* is the space where
the owner talks with any model outside code: questions, research, writing, files, images, data. It
is served by the same agents as code. The status is in the [plan](PLAN.md); why is in:

- [ADR-0114](adr/0114-the-chats-foundations-before-uwui.md): what is built now, what waits;
- [ADR-0115](adr/0115-one-memory-its-traces-and-who-receives-it.md): the memory;
- [ADR-0116](adr/0116-what-a-chats-agent-is-given.md): the instructions, tools and search of a chat;
- [ADR-0020](adr/0020-the-chat.md): the whole of what the chat is to become.

## The need

Asked on 2026-12-26, the owner finds the chat superficial in four ways: it does not really know
them; its look and feel; tools are missing around it; its answers are poor.

They use it to ask and learn, research and decide, write, and work on files, images and data, as
much on the phone as at the desk. They open other assistants to search the web, make images, talk
aloud and write a document. They want it to know who they are, their tastes, the code and design
projects under way and their old chats, by itself, and always to show what it used and what it kept.

## What was found on 2026-12-26

On a server of its own (0.1.17) with a scripted agent in place of Claude Code, the client at a scale
of 1.5. No real model was called: nothing here judges a model's answers.

**What the agent is given**

| Fault | Proof |
|---|---|
| A chat is given about a hundred tools, among them worktrees, devices, issues and the browser: 67,406 bytes that the model sees, about 17,000 tokens at four bytes each | The server's tools listed with T3's own budget test. Claude Code gets them all at once: its chat has no `ToolSearch` |
| More than half of a chat's instructions are for code (pull requests, worktrees, delegation) | The prompt the agent received: 10,900 bytes, about 2,700 tokens |
| Claude Code adds the owner's own coding rules, tool servers and connectors by itself | Its documentation, and the options the server passes; not run |
| Codex keeps its coding instructions, ours come beside them; its search is probably its cached index, not the live web | `CodexAdapter.ts`; Codex's configuration reference; not run |
| Python cannot import numpy, pandas or matplotlib | The tool's 2 GiB limit is on address space; 4 GiB passes. To be repaired in A1 |
| A chat in a project does not know the owner | A memory of the main space is absent from the project chat's prompt |
| A memory corrected during a chat with Claude does not reach that chat | `ProviderSessionManager.ts`: a changed memory does not reload the session |
| The background writer adds, rewrites and deletes memories without telling anyone, and may cross another writer | `ChatMemoryReactor.ts`; only the memory tools share a lock |

**What the client shows**

| Fault | Proof |
|---|---|
| What the agent does is hidden: a memory saved, a source read, a calculation or a page that failed all show as "Worked for 418ms" | Seen |
| A web answer lists no sources; a page read counts as a search | Seen; the server sends a search's pages, `timeline.rs` drops them |
| Search misses the chats of projects, wants exact words, and opens a chat without going to the message | "Osaka" found nothing with that chat open |
| Mathematics show as raw LaTeX: a setting, off, on the desktop; always on the phone | Seen; read in the phone's code |
| The panel beside a chat offers a terminal, a diff, pull requests | Seen |
| A project opens on a form of settings; its chats come last | Seen |
| Only the last answer can be asked again; files that Python made are not shown | Seen, and read in the code |
| The phone has no search in messages, and lists each version of a conversation as another chat | Read in its code |

**The delay.** From the server taking a message to a scripted agent receiving it: about 190 ms for a
new chat, 80 ms for the next messages (one run each; neither the client's time nor a real agent's
start is in it). A Claude session stops after two idle minutes, and the next question pays its start.
The [roadmap](ROADMAP.md) allows Pluto 10 ms from sending to the first word shown: not measured yet.

**What holds**: the home screen, streaming, tables, pages in an answer, temporary chats, a message
edited with its versions, the research request with its questions and plan, images made by Codex for
a chat on any model, the export in Markdown, the page of memories.

## What the field does

Read on 2026-12-26 in the vendors' help pages and change logs, and in the documentation and code of
fourteen independent clients. Nothing was tried.

- ChatGPT ([preview](https://learn.chatgpt.com/codex/linux/linux-app)), Claude
  ([beta](https://claude.com/download)) and Le Chat, now
  [Vibe](https://docs.mistral.ai/vibe/code/desktop/linux), have a desktop application for Linux.
- **All six vendors read** (with Gemini, Grok and Perplexity) have cited web answers, long research,
  projects with files, voice, scheduled tasks and connectors to other services. Most export the
  research and let a document be edited beside the chat.
- **What makes them feel deep**: sources, memories and past chats listed under an answer and
  corrected there ([ChatGPT](https://help.openai.com/en/articles/8590148-memory-faq)); a footnote
  that opens its passage ([Vibe](https://docs.mistral.ai/vibe/work/web/libraries)); a selection acted
  on alone; long work that shows its plan and calls back
  ([Gemini](https://support.google.com/gemini/answer/15719111?hl=en)); nothing lost by an edit, a stop
  or a cut network.
- **What we found nowhere**: one memory and one history across every vendor's model, beside the
  owner's code and designs; versions and branches of an agent's chat (Open WebUI cannot ask one
  again).
- Users complain first of limits met without warning, of memory full or lost, of long chats that
  slow down, and of a language that drifts into English.

### Search engines

Prices per 1,000 searches, read on 2026-12-26. Quality:
[a test by AIMultiple](https://aimultiple.com/agentic-search) of 2026-12-19, on 120 questions in
English, whose margins overlap.

| Engine | Price | Free each month | Right answers | Median delay |
|---|---|---|---|---|
| Brave | $5 | $5 | 77.9 % | 0.95 s |
| Exa (Fast) | from $4 | $10 | 82.6 % | 0.47 s |
| Tavily (Advanced) | $16 | 1,000 credits | 70.6 % | 3.61 s |

## Principles

1. **A chat is not a code session.** It has its own instructions and a short list of tools, the same
   for every agent.
2. **What is used or kept is shown** under the answer, and undone there.
3. **What decides is on the server or in `pluto-core`**: the desktop, the phone and the client on
   uwui take it as it is. egui draws it plainly; the look is uwui's.

## Milestones

A session is one agent's work on one milestone; the sizes are rough: 9 to 10 sessions in all. The
phone's part is counted, drawn plainly; its final screens are decided by the mobile application's own
design session.

### CH1 — Small repairs (1 session, client)

- **Delivers.** Search over every chat, those of projects included, that opens the chat at the
  message; mathematics drawn by default in chats; a project page that opens on its chats; any answer
  asked again, as a new version; a side panel without a terminal, a diff or pull requests.
- **Touches.** `frozen/src/ui/{chat_mode,chat_projects,chat_versions,settings}.rs`, the right panel.
- **Starts** at once: it needs nothing of the new server. The owner gets it at A3.
- **Checked.** Each fault has a test that fails first, or is seen gone on the fixture.

### CH2 — A chat of its own (2 to 3 sessions, server)

- **Delivers.**
  - The *chat profile* of [ADR-0116](adr/0116-what-a-chats-agent-is-given.md) for Claude Code, Codex
    and OpenCode: about ten tools, the others refused and not only hidden; instructions without T3's
    text for code; none of the owner's coding rules, tool servers or connectors but those they tick;
    mathematics asked for in the form the clients draw; the answer kept in the owner's language.
  - Live search with Codex; Brave's search and the reading of pages for agents that have none. They
    are written already, in the Ollama driver
    (`packages/provider-ollama/src/server/webTools.ts`): moved **before** that driver leaves.
  - The agent kept ready while the chat is used.
  - PDF, Office and spreadsheet files tried with each agent; what fails is written down.
- **Touches.** `McpHttpServer.ts`, `ClaudeAdapter.ts`, `CodexAdapter.ts`, all three already changed by
  Pluto's layer; the rest in Pluto's packages.
- **Waits** for A1's lots to be merged. The owner gets it after A3.
- **Measured.** With the real programs on `pluto-fake-model`, in a throwaway home that holds stand-ins
  for the owner's rules and for a tool server:
  - tokens before the first message, for each agent, memory apart: 5,000 at most for Claude; the
    figure for Codex and OpenCode is set by the first measure;
  - from sending to the first word shown, ten runs, cold and warm, each part apart;
  - pandas and matplotlib draw a chart.
- **Judged by the owner**, on their go: ten of their own questions to the same model, answered by
  Pluto before, by Pluto after, and by the vendor's own application, noted without knowing which.

### CH3 — One memory that knows the owner (2 sessions, server, then both clients)

- **Delivers.** [ADR-0115](adr/0115-one-memory-its-traces-and-who-receives-it.md): the server as the
  only writer, each memory with its origin, undone for 30 days; the owner's memory known in every
  project; the names and dates of code and design projects under way; old chats and threads looked up
  when they help; the switch for each provider and the private projects; what other assistants know
  of the owner, pasted, then kept or refused line by line.
- **Migration.** `memory.json` stays readable by today's phone until the phone reads the new form; a
  copy is kept.
- **Measured.** At most 1,500 tokens added to a chat, by a stated rule of selection. For each agent: a
  memory corrected is used corrected at the next message of the same chat. Two chats, the background
  writer and the owner writing at once: nothing lost. Nothing of a private project leaves it.

### CH4 — An answer that shows what it did (2 sessions, both clients)

- **Delivers.** Under an answer, one line: sources, memories used and kept, old chats read,
  calculations, files made, what failed. Opened: each source, each memory corrected or undone, each
  file. What the background writer kept, marked in the chat it comes from. On the phone, the same,
  search in messages, and the versions of a conversation grouped as one chat.
- **Where.** What it says is computed in `pluto-core`; each client only draws it.
- **Waits** for CH3 and for A2's lot on the timeline.
- **Measured.** Nothing drawn and nothing waking with it on screen; the frame bench's long thread no
  slower.

### CH5 — Research whose quotes are checked (2 sessions, both)

- **Delivers.** On today's research request: the plan corrected before it starts, with what is left of
  the agent's plan of use; its progress; its report as a document with versions and export, reused
  from [DW3](design-and-web.md#dw3--versions-comments-export-the-list-of-designs-2-sessions). The
  server fetches each page quoted and says: words found, words not found, or page unreadable. It
  never says that a claim is true.
- **Measured.** On saved pages, right, altered and missing quotes each told apart. The client closed
  during a research, and the report there at its return.

## Order

CH1 now; A1, A2 and A3 finished; CH2, CH3, CH4; DW3; CH5; DW4. Stage B ends when they are done too.

## What waits

**Decided later, each by the owner:**
- the whole histories of ChatGPT and Claude imported, about 2 sessions, server work that lasts;
- a trial of a conversation aloud: worth building if the first word comes within about two seconds of
  the end of a sentence.

**For the client on uwui:**
- a document written together beside the chat, a selection changed alone;
- an image changed by a remark on a region, the library of images;
- several models side by side on one question;
- a selected text explained;
- the look: motion, glass, typography;
- a large library of files searched by meaning; chats locked; morning summaries.

**For Yuna's desktop and Hollow**: a small window over the desktop, the screen shown to the model
([On the screen](on-screen.md)).

## What the chat asks of the phone

For the design session of the mobile application, which decides its screens. CH3 to CH5 bring what is
under them:

- mathematics drawn, not shown as code;
- search in messages, and a jump to the message;
- the versions of a conversation grouped as one chat (the grouping goes to `pluto-core`);
- the line under an answer, its sources and memories, with undo;
- the memory's page on the new form, the background writer's marks, the pasted import;
- the chat space created from the phone, and its projects;
- the research's plan corrected, its progress, a notice when it ends.
