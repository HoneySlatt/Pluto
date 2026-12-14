# Error codes

Every stable error code Pluto's new foundation declares: its class, its English text, and where it
is declared ([ADR-0060](adr/0060-errors-with-stable-string-codes-and-diagnostics.md)). Written by
`scripts/error-codes.py --write` from the crates' sources, and checked by `scripts/check.sh`. A
code is never reused: one no longer declared moves to *Retired* and stays there.

| Code | Class | English text | Declared in |
|---|---|---|---|
| `base-id-malformed` | outside Pluto | `{text} is not a {kind}: an id is a UUID v7 in lowercase, such as 0193d4a1-7c2e-7b3f-9a1d-5e8f2c4b6a10` | `crates/pluto-base/src/id.rs` |
| `log-entry-damaged` | a person must act | `the log of session {session} is damaged from entry {from} to entry {to}: it is shown, but not resumed until the damage is acknowledged` | `crates/pluto-log/src/lib.rs` |
| `log-entry-too-large` | a defect of Pluto's | `an entry of kind {kind} would take more than a line's 1 MiB: its long content should have been a blob` | `crates/pluto-log/src/lib.rs` |
| `log-header-malformed` | outside Pluto | `{path} does not start with a session log's header` | `crates/pluto-log/src/lib.rs` |
| `log-version-newer` | a person must act | `{path} was written by a newer Pluto (format version {version}, readable from version {readable_by}): update Pluto to read it` | `crates/pluto-log/src/lib.rs` |
| `platform-folder-failed` | outside Pluto | `{path} could not be created: {reason}` | `crates/pluto-platform/src/folders.rs` |
| `platform-folder-unknown` | a person must act | `{variable} is unset or not absolute: Pluto cannot tell where its folders go; set PLUTO_HOME` | `crates/pluto-platform/src/folders.rs` |
| `platform-home-not-absolute` | a person must act | `PLUTO_HOME is {value}: it must be an absolute path, or unset` | `crates/pluto-platform/src/folders.rs` |
| `platform-layout-failed` | outside Pluto | `{path} could not be read or written: {reason}` | `crates/pluto-platform/src/layout.rs` |
| `platform-layout-malformed` | a person must act | `{path} does not name a layout: it holds {content}` | `crates/pluto-platform/src/layout.rs` |
| `platform-layout-missing` | a person must act | `{path} holds files but no layout file: it is not Pluto's data, or it was damaged` | `crates/pluto-platform/src/layout.rs` |
| `platform-layout-newer` | a person must act | `{path} holds layout {found}, which needs layout {compatible} at least; this Pluto knows {known}: update Pluto` | `crates/pluto-platform/src/layout.rs` |
| `platform-lock-failed` | outside Pluto | `{path} could not be locked: {reason}` | `crates/pluto-platform/src/lock.rs` |
| `platform-lock-held` | try again | `{path} is held by another process ({holder})` | `crates/pluto-platform/src/lock.rs` |
| `platform-write-failed` | outside Pluto | `{path} was not written durably, at the step {step}: {reason}` | `crates/pluto-platform/src/durable.rs` |

## Retired

Codes no longer declared, never to be used again.

None yet.
