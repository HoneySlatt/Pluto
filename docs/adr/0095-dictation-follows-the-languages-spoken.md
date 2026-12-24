# 0095. Dictation follows the languages spoken, and says where the sound goes

- Status: Accepted; carries out the dictation of [0018](0018-the-markets-features-and-the-triage.md)
- Date: 2026-12-24

## Context

The owner dictates in French and in English, and changes from one message to the next. They wanted
each provider to use its own dictation, but few open it to another program (below). T3 Code turns
speech into text on its server, with a model of its catalogue, or through a cloud service with a
key. It proposes the best model for the system's language: on a system in English, one that knows
English alone and writes French as English.

## Decision

- Pluto uses T3's server for it: a local model, or a cloud service with the owner's own key, off
  until chosen.
- *Automatic*, the language set at first, means a model that recognises several languages by itself.
  Pluto proposes Parakeet V3 (25 languages), then Whisper Turbo. It never proposes a model that
  tells five languages or fewer apart, and proposes one of a single language only for that language.
- A model is downloaded only by a button that says its size and where it comes from.
- On a server of the same computer, the first press is the choice to dictate. No sound goes to
  another computer or to a service before it was chosen in the settings, and the recording says
  where it goes.
- The client records with `pw-record`, or `ffmpeg` without it. A crash leaves no microphone open.

## Alternatives considered

- **Each provider's own dictation**: Claude Code and Codex keep theirs to themselves. Mistral Vibe
  and OpenCode have a way in, undocumented for one and experimental for the other; Vibe's also
  records on the server's machine. Two agents out of all would have made two ways to dictate.
- **T3's choice of model**: simpler, and wrong for whoever speaks two languages.
- **A sound library linked in the client**: a dependency, for a button that few press.
- **A model inside the client**: the phone and a second computer would each need theirs.

## Consequences

- A person who only dictates in English gets a model of 705 MB where a smaller choice would do,
  unless they choose English.
- An address on `localhost` counts as this computer, a tunnel to another one included.

## Validation and reconsideration

Tests hold the choice of a model and the rule on where the sound goes. The quality in French and in
English, and the time from the last word to the text, are judged with the owner's own voice.
Reconsider if Claude Code or Codex opens its dictation to other programs.
