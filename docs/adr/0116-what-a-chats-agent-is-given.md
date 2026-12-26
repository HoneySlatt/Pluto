# 0116. What a chat's agent is given

- Status: Accepted; supersedes in part [0020](0020-the-chat.md) (search through a keyed engine, the
  configuration's tool servers in the chat, sessions kept ready)
- Date: 2026-12-26

## Context

A chat goes through coding agents: Claude Code, Codex, OpenCode. It is given a charter of its own, but
also about a hundred tools and T3's instructions for code. By its documentation, Claude Code adds the
owner's coding rules, tool servers and connectors; Codex keeps its own coding instructions. A chat is
then heavy, spends quota, and answers as a developer would
([the figures](../chat.md#what-was-found-on-2026-12-26)).

DeepSeek, Mistral and local models will go through OpenCode
([ADR-0112](0112-deepseek-mistral-and-local-models-through-opencode.md)), which needs a search engine.
The Ollama driver, which leaves, holds a search on Brave and a safe reader of pages.

A session stops after two idle minutes; the next question waits for the agent to start again.

## Decision

**A chat starts clean.** Its agent receives the chat's instructions in place of those for code, the
[memory](0115-one-memory-its-traces-and-who-receives-it.md), and about ten tools: search and reading
on the web, Python, pages in an answer, the memory, the old chats. Every other tool is refused, not only
hidden. The owner's coding rules, tool servers and connectors stay out.

**The owner ticks what they want besides**, among their tool servers and connectors, once, for every
chat.

**The same for every agent**, each through its own door: what one cannot do is written down and said in
the chat.

**The web.** Claude and ChatGPT's models search with their own tools, live. The others use Brave's
search with the owner's key, through Pluto's tool on the server, kept from the Ollama driver. Without
a key, the chat says that it cannot search.

**One agent is kept ready while the chat is used**: the last model's, started when the owner opens the
chat, stopped 15 minutes after their last action. Nothing runs outside. CH2 measures its cost and may
change the duration.

## Alternatives considered

- **None of the owner's tools, ever**: lighter still, and never a mail nor a calendar in a chat.
- **All of the owner's tools, without the coding rules**: nothing to set, and every chat stays heavy.
- **Exa or Tavily**, which OpenCode knows by itself: a new account, for results that a test of
  December 2026 does not tell apart from Brave's
  ([the survey's figures](../chat.md#search-engines)).
- **Search on the owner's Claude plan**, which OpenCode offers: no key, but it spends the Claude quota
  and sends a local model's questions to Anthropic.
- **SearXNG**: free, but the owner finds its results poor even when well set up.
- **An agent always ready**: the first question fast at any hour, for about 250 MB held at rest, against
  the rule that nothing runs with nothing to do.

## Consequences

- Three files of T3's, already changed by Pluto's layer, change a little more.
- `webTools.ts` and the short list of tools leave the Ollama driver's package before it is deleted.
- Claude Code's switches for this, and Codex's and OpenCode's, are checked at each update.
- A chat holds about 250 MB of memory while it is used, by Claude's documentation.
- Brave gives 5 dollars of searches a month, about a thousand; past that, it is billed.

## Validation and reconsideration

CH2 measures, with the real programs on a fake model, what each agent receives. Reconsider Brave if the
owner finds its results poor, or if its free allowance ends.
