# The corpus

A file of every version of each format Pluto has ever written, and later of each revision of the
protocol, so that every version stays readable for good
([ADR-0065](../docs/adr/0065-the-session-logs-lasting-rules.md),
[ADR-0070](../docs/adr/0070-updates-and-migrations.md)). Each format's own tests read every file
of its folder, and `scripts/check.sh` runs them.

- A file here is never changed or removed: a new version adds a folder beside the others.
- A format's reader is tested against each version of its folder, and fails when a version it
  writes has no file here.

| Folder | Format | Read by |
|---|---|---|
| `data-layout/<version>/layout` | The data root's layout ([ADR-0071](../docs/adr/0071-the-data-layouts-compatibility.md)) | `pluto-platform`'s `layout` module |
| `session-log/<version>/<case>/log/` | A session's log ([ADR-0076](../docs/adr/0076-the-session-logs-format.md)): a log closed cleanly, a torn segment and the one after it, a log with every header field this version writes (`written`); `session-log/future/`, logs from a later version, one readable and one refused | `pluto-log`'s `tests/corpus.rs` |
