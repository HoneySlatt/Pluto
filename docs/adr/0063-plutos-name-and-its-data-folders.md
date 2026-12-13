# 0063. Pluto keeps its name; its data in each platform's folders

- Status: Accepted; superseded in part by [0071](0071-the-data-layouts-compatibility.md) (the data
  root's layout version)
- Date: 2026-12-13

## Context

The new foundation writes its first lasting files at M2.1, the session log. Before a path is fixed,
the ROADMAP asked for the public name and the data's folders, since a later rename reaches crate
and binary names, the folders and every path recorded in them.

What holds on 2026-12-13:

- **The name is in use.** The logo is Pluto's ([ADR-0013](0013-plutos-logo.md)). The frozen
  client writes `.pluto/*.json` inside the owner's projects (`frozen/src/ui/chat_mode.rs`). In
  nixpkgs, the package and binary `pluto` are another project's, a Kubernetes tool; on crates.io
  the crate `pluto` is a 2016 project, while `pluto-agent`, `pluto-base`, `pluto-log` and
  `pluto-protocol` are free.
- **`~/.pluto` is the fork's.** The owner's NixOS starts it with `--base-dir %h/.pluto` until
  Stage 5.
- **The field.** Codex keeps everything in one folder, `~/.codex`, moved by `CODEX_HOME`; an open
  issue asks to split it (openai/codex#66425). Zed follows each platform's conventions (XDG on
  Linux, `~/Library` on macOS, `%APPDATA%` and `%LOCALAPPDATA%` on Windows); goose too, through the
  etcetera crate, with `GOOSE_PATH_ROOT` moving all of them; OpenCode uses XDG's layout on every
  platform. goose kept its vendor's name in its paths because "changing this would orphan existing
  installations". Codex's locks on a network file system fail (openai/codex#30957, #38150).
- **What the folders hold**: the sessions' logs, Pluto's truth
  ([ADR-0033](0033-one-pluto-agent-process-per-session.md)); the server's own records
  ([ADR-0008](0008-storage-and-the-history-moved.md)); an index derived from the logs; caches;
  each session's control socket ([ADR-0043](0043-each-session-in-its-own-unit.md)).

## Decision

The owner's decision of 2026-12-13.

**The public name stays Pluto.** It lives in one constant of `pluto-platform`, from which the
folders' names come; no persisted format and no protocol message holds it, so that a rename stays a
move of folders. Binaries keep the `pluto-` prefix; no package installs a bare `pluto`. The
application's identifier, which names its folder on macOS, a Flatpak and its D-Bus names, is
`io.github.HoneySlatt.Pluto`.

**Each platform's conventions, one variable to move them.**

| Kind | Linux | macOS | Windows |
|---|---|---|---|
| config | `$XDG_CONFIG_HOME/pluto` | `~/Library/Application Support/io.github.HoneySlatt.Pluto/config` | `%APPDATA%\Pluto\config` |
| data | `$XDG_DATA_HOME/pluto` | `~/Library/Application Support/io.github.HoneySlatt.Pluto/data` | `%LOCALAPPDATA%\Pluto\data` |
| state | `$XDG_STATE_HOME/pluto` | `~/Library/Application Support/io.github.HoneySlatt.Pluto/state` | `%LOCALAPPDATA%\Pluto\state` |
| cache | `$XDG_CACHE_HOME/pluto` | `~/Library/Caches/io.github.HoneySlatt.Pluto` | `%LOCALAPPDATA%\Pluto\cache` |

XDG's defaults apply when a variable is unset or not absolute. `PLUTO_HOME`, when set, puts the four
under one root (`config/`, `data/`, `state/`, `cache/`), for tests and profiles; it must be an
absolute path, or Pluto refuses to start.

**What goes where.**
- config: the owner's settings.
- data: the truth. The sessions' folders, and the server's own records (devices, projects,
  triggers, read state, deletions), versioned and migrated.
- state: what is derived or belongs to this machine: the index, rebuilt from the logs; diagnostics.
- cache: what may be deleted at any time.
- Sockets go in a short runtime folder per session (`$XDG_RUNTIME_DIR/pluto/` on Linux), never
  under `PLUTO_HOME`, with short names whose length is checked against the platform's limit (108
  bytes on Linux, 104 on macOS); their path is recorded in the session's folder.

**The roots are resolved once.** Whoever starts a session's unit passes it the resolved roots;
the unit never reads them again from its own environment, which differs from the owner's terminal
(ADR-0043).

**The data root's layout is versioned.** A version file at the data root names its layout; an
older Pluto refuses a newer layout. It is the corpus's first file
([ADR-0048](0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md)).

**One server per data root.** The server holds a lock file in the data root it guards (the
mechanism is [ADR-0066](0066-the-durable-write-and-the-one-writer-lock.md)'s); a second one
exits with `platform-root-in-use`. A data root on a network file system is unsupported, and said
so.

**Files and paths.** Folders are created 0700 and files 0600, whatever the umask. Paths inside
Pluto's records are relative to their root. Files named by a digest are in lowercase hex, the
algorithm in the name, so that a file system that ignores case never confuses two.

## Alternatives considered

- **Another name now**: the last free moment. But the logo and the name already in the owner's
  projects would be lost, for a clash that the `pluto-` prefix avoids.
- **The name deferred to Stage 8**: nothing decided now. But the application identifier and the
  folders would move with the owner's data in them.
- **One folder, `~/.pluto`**, Codex's way: easy to find and copy. But it is the fork's folder until
  Stage 5; truth, derived data and caches mix, so a backup copies caches.
- **XDG's layout on every platform**, OpenCode's way: one code path. But foreign on macOS and
  Windows, where backups and cache exclusions follow the platform's folders.

## Consequences

- `pluto-platform` resolves the roots and is their only reader.
- A session's unit receives its roots as arguments; ADR-0068 starts it.
- M2.1 adds the sessions' folder to the layout, sharded if their number needs it, with the
  layout's next version.
- A rename later moves four folders and the application identifier, by a migration with a backup
  ([ADR-0070](0070-updates-and-migrations.md)).

## Validation and reconsideration

Reviewed reasoning; the field's facts were read in the four projects' sources on 2026-12-13.
Checked by `pluto-platform`'s tests on Linux, Windows and macOS in CI: the roots on each platform,
`PLUTO_HOME` absolute and relative, the layout's version refused when newer, the lock refused to a
second holder.

A new decision would be proposed to the owner if the name meets a legal claim, or if a packaging
format (a Flatpak, the Mac App Store) demands another layout.
