# 0111. Agents may look at the owner's browser tabs, and act only in one handed over

- Status: Accepted; amends [0108](0108-one-browser-profile-for-the-owner.md)
- Date: 2026-12-25

## Context

ADR-0108 has an agent reach the owner's log-ins only in a tab the owner hands to it. T3 Code
v0.1.17 lets an agent list the tabs a person opened in its thread and read their pages, and act in
them when nobody controls them. Pluto's server refuses the acts in a tab not handed over. Whether to
refuse the look too was left to the owner.

## Decision

An agent may look at a tab of the owner's in its thread without being handed it: its address, its
title, a picture and the text of its page. It acts there, by a click, a key, an address or a script,
only once the owner hands the tab over.

## Alternatives considered

- **Nothing before the tab is handed over**, as ADR-0108 reads. An agent would see none of what the
  owner is signed in to, but "look at what I have open" would ask for one more gesture each time, and
  T3's own behaviour and its test would have to change. Not chosen by the owner.

## Consequences

- What a page shows to the signed-in owner, a mailbox for example, can be read by an agent of the
  same thread, and goes to that agent's provider.
- Nothing more of T3's code changes for it.

## Validation and reconsideration

Tests of the server: an agent reads a tab that is not handed over, and is refused each act in it.
Reconsider if the owner keeps private pages open beside agents.
