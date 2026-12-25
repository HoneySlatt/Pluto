# 0101. Ctrl+Tab goes to the thread used last

- Status: Accepted
- Date: 2026-12-25

## Context

T3 Code v0.1.17 has two ways to change thread from the keyboard. One walks the sidebar in its order
(`thread.next`, `thread.previous`). The other goes back through the threads in the order they were
used, with a list shown while Ctrl is held (`thread.recent.next`, `thread.recent.previous`). T3
gives Ctrl+Tab and Ctrl+Shift+Tab to the first, leaves the second without a shortcut, and at each
start takes a saved Ctrl+Tab from the second back to the first.

The owner expects Ctrl+Tab to do what it does in a browser or an editor: go to what was used last.

## Decision

In Pluto, Ctrl+Tab and Ctrl+Shift+Tab are the defaults of the recent threads. The sidebar's order
keeps its other shortcuts, Ctrl+Shift+] and Ctrl+Shift+[. Both can be changed in the settings, as
any shortcut.

The default is set where the shortcuts live, in the server, by its Nix package: two lines of T3's
defaults, and T3's step that would move a saved Ctrl+Tab back. The build fails if T3 changes those
lines, so the choice cannot be lost silently at an update.

## Alternatives considered

- **Keep T3's default and let the owner rebind.** Rejected: T3's start-up step undoes that very
  rebinding once, and a default that surprises its only user is the wrong default.
- **Change the default in the desktop client alone.** Rejected: the shortcuts are one file on the
  server, which the settings of every client edit. Two sources of defaults would disagree.

## Consequences

- T3's web client, kept as a fallback, gets the same default.
- One more patch for the package to carry at each update.

## Validation and reconsideration

The package is built, a server started on an empty folder, and its shortcuts read: Ctrl+Tab is
bound to the recent threads. The desktop client's list of recent threads is tried with that server.
Reconsider if T3 makes the recent threads its own default.
