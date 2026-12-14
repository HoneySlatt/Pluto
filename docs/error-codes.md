# Error codes

Every stable error code Pluto's new foundation declares: its class, its English text, and where it
is declared ([ADR-0060](adr/0060-errors-with-stable-string-codes-and-diagnostics.md)). Written by
`scripts/error-codes.py --write` from the crates' sources, and checked by `scripts/check.sh`. A
code is never reused: one no longer declared moves to *Retired* and stays there.

| Code | Class | English text | Declared in |
|---|---|---|---|
| `base-id-malformed` | outside Pluto | `{text} is not a {kind}: an id is a UUID v7 in lowercase, such as 0193d4a1-7c2e-7b3f-9a1d-5e8f2c4b6a10` | `crates/pluto-base/src/id.rs` |
| `engine-acp-frame-malformed` | outside Pluto | `a frame from {side} is not JSON: {reason}` | `crates/pluto-engine-acp/src/lib.rs` |
| `engine-acp-response-malformed` | outside Pluto | `the agent's response to a prompt cannot be read: {reason}` | `crates/pluto-engine-acp/src/lib.rs` |
| `engine-claude-frame-malformed` | outside Pluto | `a frame from {side} is not JSON: {reason}` | `crates/pluto-engine-claude/src/lib.rs` |
| `engine-entry-inline-too-long` | a defect of Pluto's | `the mapper made an entry of kind {kind} at line {line} of the recording holding long content inline, which only a blob may hold: its frame is kept raw` | `crates/pluto-engine/src/lib.rs` |
| `engine-entry-unwritable` | outside Pluto | `an entry of kind {kind} made at line {line} of the recording cannot be written ({reason}): its frame is kept raw` | `crates/pluto-engine/src/lib.rs` |
| `engine-recording-line-malformed` | outside Pluto | `line {line} of the recording is not a record: {reason}` | `crates/pluto-engine/src/lib.rs` |
| `engine-recording-refused` | outside Pluto | `the file is not a recording of {speaker} that this Pluto reads: {reason}` | `crates/pluto-engine/src/lib.rs` |
| `log-entry-damaged` | a person must act | `the log of session {session} is damaged at entries {ranges}: it is shown, but not resumed until each range is acknowledged` | `crates/pluto-log/src/lib.rs` |
| `log-entry-too-large` | a defect of Pluto's | `an entry of kind {kind} would take more than a line's 1 MiB: its long content should have been a blob` | `crates/pluto-log/src/lib.rs` |
| `log-header-malformed` | outside Pluto | `{path} does not start with a session log's header` | `crates/pluto-log/src/lib.rs` |
| `log-version-newer` | a person must act | `{path} was written by a newer Pluto (format version {version}, readable from version {readable_by}): update Pluto to read it` | `crates/pluto-log/src/lib.rs` |
| `platform-append-failed` | outside Pluto | `{path} could not be appended to, at the step {step}: {reason}` | `crates/pluto-platform/src/append.rs` |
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
| `session-blob-damaged` | outside Pluto | `{path} does not hold the blob {digest} its entry names: it was changed or damaged` | `crates/pluto-session/src/error.rs` |
| `session-entry-invalid` | a defect of Pluto's | `an entry for session {session} was refused: {reason}` | `crates/pluto-session/src/error.rs` |
| `session-entry-not-found` | a person must act | `session {session} holds no whole entry {seq}` | `crates/pluto-session/src/error.rs` |
| `session-entry-unknown` | a person must act | `entry {seq} of session {session} is of kind {kind}, which this Pluto does not know: update Pluto to resume the session` | `crates/pluto-session/src/error.rs` |
| `session-header-too-large` | a defect of Pluto's | `the header of segment {segment} of session {session} would take more than a line's 1 MiB: {open} entries are still open, more than a header holds` | `crates/pluto-session/src/error.rs` |
| `session-io-failed` | outside Pluto | `{path} could not be read or created: {reason}` | `crates/pluto-session/src/error.rs` |
| `session-kind-not-written` | a defect of Pluto's | `an entry of kind {kind} for session {session} was refused: this Pluto never writes a kind it does not know` | `crates/pluto-session/src/error.rs` |
| `session-layout-old` | a person must act | `{path} holds layout {found}, older than this Pluto's {current}: the program that holds the data root's lock raises it before a session is made` | `crates/pluto-session/src/error.rs` |
| `session-log-exists` | a defect of Pluto's | `{path} already holds a session log: a new session needs a new id` | `crates/pluto-session/src/error.rs` |
| `session-log-missing` | a person must act | `{path} holds no session log` | `crates/pluto-session/src/error.rs` |
| `session-log-read-only` | a person must act | `{path} was written by a newer Pluto (format version {version}): this one shows it but never continues it; update Pluto to resume the session` | `crates/pluto-session/src/error.rs` |
| `session-not-native` | a person must act | `the log of session {session} is {origin}: it is shown, never resumed; a new session may refer to it` | `crates/pluto-session/src/error.rs` |
| `session-redaction-invalid` | a defect of Pluto's | `the edit of entry {seq} of session {session} is not a redaction: {reason}` | `crates/pluto-session/src/error.rs` |
| `session-redaction-refused` | a person must act | `entry {seq} of session {session} cannot be redacted: {reason}` | `crates/pluto-session/src/error.rs` |
| `session-writer-closed` | a defect of Pluto's | `the log of session {session} is closed: the entry was not written` | `crates/pluto-session/src/error.rs` |
| `session-writer-panicked` | a defect of Pluto's | `the writer of session {session} panicked: nothing more is written until the log is opened again` | `crates/pluto-session/src/error.rs` |
| `session-writer-stopped` | outside Pluto | `the log of session {session} stopped writing after a failure ({cause}): nothing more is written until it is opened again` | `crates/pluto-session/src/error.rs` |

## Retired

Codes no longer declared, never to be used again.

None yet.
