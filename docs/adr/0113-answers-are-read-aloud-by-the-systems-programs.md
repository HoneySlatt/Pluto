# 0113. Answers are read aloud by the system's programs, off until a voice is chosen

- Status: Accepted; carries out the reading aloud of
  [0092](0092-workflows-issues-and-webhooks-before-uwui.md)
- Date: 2026-12-26

## Context

T3 Code reads a finished answer aloud: its server makes the sound, with a model of its own or
through a service with a key, and its web client plays it, with the browser's own voices as one more
choice. A native client has neither a browser's player nor its voices, and the owner wants no
dependency that few people use.

## Decision

- Pluto uses T3's server for the sound: a model on it, Grok TTS, OpenRouter or ElevenLabs. It is off
  until chosen. The settings say which services receive an answer's text and bill for it.
- `ffmpeg` decodes the sound as it comes, and `pw-play` plays it, or `ffmpeg` on PulseAudio without
  it. The samples pass through the client, which so knows the word being heard. The programs run only
  while something is heard: pausing stops them, and they never outlive the client.
- Reading stops when its thread leaves the screen, when dictation starts and when the server changes.
- The browser's *System voices*, chosen in another client, show as not available here and are kept.

## Alternatives considered

- **A sound library linked in the client**: smoother in theory, and a dependency that decodes what
  comes from the network inside the client's own process.
- **The voices of the system** (`speech-dispatcher`): free and offline, but poor on Linux, and
  without the time of each word.
- **Reading on when the thread changes**, as T3 can: a voice that goes on for a page out of sight,
  with no control in view.

## Consequences

- Hearing answers needs `ffmpeg`, and PipeWire or PulseAudio. The settings say what is missing.
- Pausing, moving to another word and changing the speed each start the programs again, which takes
  about a tenth of a second.
- At most 64 MiB of sound are kept in memory for one request.

## Validation and reconsideration

Tests play into made-up players: the position, the pause, the end, a program that dies or hangs, the
client killed. No test plays a real sound, so the quality and the delay before the first word are
judged by the owner. Reconsider with uwui, which plans audio of its own
([uwui-needs](../uwui-needs.md)).
