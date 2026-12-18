# 0086. Probe DeepSeek Harness compatibility rather than pin its version

- Status: Accepted; supersedes in part [0021](0021-deepseek-harness-in-todays-pluto.md) (CLI
  compatibility)
- Date: 2026-11-25, recorded on 2026-12-18

## Context

[ADR-0021](0021-deepseek-harness-in-todays-pluto.md) has the fork's `deepseekHarness` driver
accept the tested preview version of the `dsh` executable alone. The exact version check rejected
Harness 0.2.2-rc.1 before Pluto tried its local protocol. Updating an allowlist for every release
would keep interrupting the owner.

## Decision

**A probe of the local protocol decides availability, not the version.** When the provider
refreshes, the driver starts the instance's isolated local server and decodes its model catalog
and account status. A failed check is reported in the provider's settings. The reported CLI
version is kept for diagnostics only.

**Discovery stays read-only.** It opens no session and sends no model request. Streaming,
permissions and cancellation are exercised during a turn.

The rest of ADR-0021 stays in force.

## Alternatives considered

- **An allowlist of tested versions**: each release checked before use, but every update breaks the
  provider until the fork changes, and the fork changes only on the owner's word.
- **A version range**: fewer breaks, but a preview's version says nothing about its protocol.

## Consequences

- A Harness update that keeps the protocol works at once; one that breaks it fails at discovery,
  in the settings, rather than in a turn.
- A change that only a turn exercises (streaming, permissions, cancellation) is seen during the
  turn, not before.

## Validation and reconsideration

Built in the fork at commit `4274687ea4`, which the NixOS configuration pins. On 2026-11-25 the
provider's tests passed, and discovery against 0.2.2-rc.1 reported an empty catalog in a fresh
home and ready with a synthetic API key. A real account's turn is the owner's check.
