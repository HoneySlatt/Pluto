# 0061. The interface's languages: English until going public, messages from the first screen

- Status: Accepted
- Date: 2026-12-13

## Context

The ROADMAP left open whether Pluto's interface is in English only, or keeps its texts apart from
its code from the first screen so that French and others can follow
([ROADMAP](../ROADMAP.md#open)). The audit of 2026-11-17 asked for bidirectional text to be asked of
uwui now, since it costs most to add late to a text engine.

uwui has decided its part (SlimeEngine's ADR-0284, 2026-11-16): a text an application shows is a
*message*, an identity and its arguments, or a *literal* marked as one; an application has a
locale; a pseudo-language for tests runs in CI; until Fluent comes, before uwui's 1.0, a message shows
its English source. uwui's requirements already hold every writing system and layouts mirrored for
right-to-left (SlimeEngine's ADR-0190).

Read on 2026-12-13:

- Three of the four projects surveyed added translation late, in one large mechanical change:
  goose's desktop 172 files, OpenCode 63; Zed's attempt of 390 files was refused for its size, and
  Zed is still not translated.
- Command lines are rarely translated: not cargo, ripgrep, jj or uv, nor the terminal interfaces of
  Codex, goose and OpenCode. rustc removed its Fluent translation effort, which had no translator.
- Bidirectional text added late is still incomplete in Codex's terminal interface and in Zed.
- MCP is adding a per-request language preference, and warns that translating what a model reads
  changes its behaviour.

## Decision

The owner's decision of 2026-12-13.

**The client follows uwui's model from its first screen.** Every text it shows is a message or a
literal; the pseudo-language runs in its CI.

**The protocol carries messages, not sentences.** The server and `pluto-agent` send a code and its
arguments ([ADR-0060](0060-errors-with-stable-string-codes-and-diagnostics.md)); the interface
builds the text. A vendor's free text (an English error from a provider, say) travels as a literal
marked with its provenance.

**The command line writes its own text in English.**
- Its errors come from the codes' English text.
- Its machine output, for scripts and agents, is JSON Lines of the protocol's types, versioned,
  without a locale, colours or isolation marks.
- Its exit codes are stable; one of them means "a person must act"
  ([ADR-0043](0043-each-session-in-its-own-unit.md)).

**What a model reads is never translated**: prompts, tool results, the method's files.

**English only until going public, at Stage 8.** Other languages come then, as asked; the messages
make them a catalogue to add, not a change to the code.

**Bidirectional text.** What Pluto needs beyond uwui's general requirement is written in
[`uwui-needs.md`](../uwui-needs.md): the direction of each paragraph in streamed Markdown, stable
while it grows; mixed directions in the composer and its chips; code and diffs left to right, their
bidirectional control characters shown and flagged (the Trojan Source attack); a message's
arguments isolated; the terminal's base left to right with its implicit bidirectional text; copy in
logical order; selection across a virtual list of mixed directions. Stage 7's terminal interface
runs the bidirectional algorithm itself.

## Alternatives considered

- **English only, texts written in the code**, Zed's way: nothing now. But uwui's model rules it
  out for the client, and the retrofit is what goose, OpenCode and Zed paid.
- **French as soon as uwui brings Fluent**: the owner works in their language sooner, and the model
  is tested before others use it. But a catalogue kept up to date at every change of text, for
  years before going public.
- **The question reopened at Stage 6**: decided with the real interface in view. But one more
  decision, for little gain, since the messages keep every option open.
- **The command line translated too**: consistent. But scripts and agents need stable output, and
  the tools Pluto is measured against do not translate theirs.

## Consequences

- Writing a text in the client costs a message's identity, or a literal said to be one.
- The command line's human output may change between versions; its machine output is a versioned
  contract.
- The ROADMAP's open decision on the interface's languages is closed.

## Validation and reconsideration

Reviewed reasoning; uwui's model is accepted on its side and not yet built. The checks: the fake
language in the client's CI from Stage 5; a test that the command line's machine output carries no
locale, colour or isolation mark (Stage 3).

A new decision would be proposed to the owner if Pluto is to be used daily in another language
before Stage 8, or if uwui's model of messages changes.
