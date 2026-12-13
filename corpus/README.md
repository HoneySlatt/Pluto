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
| `data-layout/<version>/layout` | The data root's layout ([ADR-0063](../docs/adr/0063-plutos-name-and-its-data-folders.md)) | `pluto-platform`'s `layout` module |
