# 0097. The interface stays in English

- Status: Accepted; amends [0087](0087-pluto-follows-t3-code-with-its-own-client.md) (the features the client gains)
- Date: 2026-12-24

## Context

T3 Code can show its interface in other languages. The inventory listed it as a feature that Pluto's
client lacks. The owner writes to agents in French and wants Pluto's own words in English alone.

## Decision

The client has one language, English, on uwui too. What people and agents write is shown as they
wrote it, in any language, and dictation follows the language spoken
([ADR-0095](0095-dictation-follows-the-languages-spoken.md)).

## Alternatives considered

- **Every word of the interface in files of translations**, as T3 does. Rejected: each feature would
  cost more to write, to check in narrow windows and to keep right, for a language nobody asked for.

## Consequences

- Words stay in the code, beside what draws them.

## Validation and reconsideration

Reconsider if someone who does not read English is to use Pluto.
