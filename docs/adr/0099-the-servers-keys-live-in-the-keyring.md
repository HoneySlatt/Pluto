# 0099. The servers' keys live in the system's keyring

- Status: Accepted
- Date: 2026-12-25

## Context

The desktop client connects to one server. Its access key is pasted in the connection screen or
read from a file (`--token-file`), and is kept in memory only: the client asks for it again at each
start, unless the owner's launcher gives the file.

The client is to show the threads of several servers in one list
([inventory](../parity/t3-v0.1.17.md), row 3.17). Each server has a key of its own, and typing
several at every start is not usable. The keys must then be kept between runs.
[ADR-0072](0072-privacy-secrets-and-the-sandbox.md) already says where a secret lives: in the
system's keyring.

## Decision

The desktop client keeps each saved server's access key in the system's keyring, through the Secret
Service that GNOME Keyring and KWallet offer on Linux, under the server's address.

- A key is written when the owner saves a server, and deleted when the owner forgets it.
- `--token-file` keeps working and wins over the keyring for the server it is given with.
- Without a keyring, or with one that stays locked, the client says so and keeps the key in memory
  for the run, as it does today. It never falls back on a file of its own.
- The Secret Service is reached over D-Bus. One small, maintained library for it may be added; its
  name, license and the alternative weighed are recorded in `NOTICE.md` when the feature is built.
- On Windows and macOS, the key stays in memory only until each has its own store.

The Android app is unchanged: it seals its key with the Android Keystore.

## Alternatives considered

- **A file readable by the owner alone**, beside the client's settings. Rejected: a key in clear on
  the disk, which every program of the session and every backup can read.
- **A file encrypted with a password.** Rejected: one more password to type at each start, for what
  the keyring already does once the session is open.
- **Ask at each start.** Rejected: it is today's behaviour, and it does not hold with several
  servers.

## Consequences

- One dependency more in the desktop client.
- A new failure to show: a keyring absent, locked, or refusing.
- The client's test runs have no keyring: they keep to memory, and the keyring's code is tested
  against a fake Secret Service.

## Validation and reconsideration

Checked when row 3.17 is built: a server saved is reconnected after a restart without typing, a
server forgotten leaves nothing in the keyring, and the client starts without a keyring. Reconsider
if the client is packaged for a system without a Secret Service.
