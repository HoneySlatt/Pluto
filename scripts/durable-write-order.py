#!/usr/bin/env python3
"""Checks, on Linux, that the durable write makes its system calls in the order that makes it
durable (docs/adr/0066-the-durable-write-and-the-one-writer-lock.md): the temporary file created
exclusively, written, synced, renamed over the target, then the folder synced. A test that kills
the writer proves the write atomic, but would pass with no sync at all, since a killed process's
writes stay in the page cache: this one sees the syncs.

It runs pluto-platform's `durable-write` example under strace, once, into a throwaway folder.

    scripts/durable-write-order.py EXAMPLE      the example's built binary
"""

import re
import subprocess
import sys
import tempfile
from pathlib import Path

CALLS = "openat,write,fsync,fdatasync,rename,renameat,renameat2,close"


def events(trace, folder):
    """The calls that touch the folder or a descriptor opened in it, as (call, what) in order."""
    names = {}  # descriptor -> path, while open
    found = []
    for line in trace.splitlines():
        match = re.match(r"(?:\d+\s+)?(\w+)\((.*)\)\s+=\s+(-?\d+)", line)
        if not match:
            continue
        call, arguments, result = match.group(1), match.group(2), int(match.group(3))
        if call == "openat" and result >= 0:
            path = re.search(r'"([^"]*)"', arguments).group(1)
            if path.startswith(folder):
                names[result] = path
                kind = "folder" if path == folder else ("temporary" if path.endswith(".tmp") else "other")
                exclusive = "O_EXCL" in arguments
                found.append(("open", kind, exclusive))
        elif call in ("write", "fsync", "fdatasync", "close"):
            descriptor = int(arguments.split(",")[0])
            if descriptor in names:
                path = names[descriptor]
                kind = "folder" if path == folder else ("temporary" if path.endswith(".tmp") else "other")
                found.append((call, kind))
                if call == "close":
                    del names[descriptor]
        elif call.startswith("rename") and folder in arguments and result == 0:
            found.append(("rename", "temporary to target"))
    return found


def check(found):
    """The errors in the order of calls, empty when it is the durable one."""
    expected = [
        ("open", "temporary", True),
        ("write", "temporary"),
        ("fsync", "temporary"),
        ("close", "temporary"),
        ("rename", "temporary to target"),
        ("open", "folder", False),
        ("fsync", "folder"),
        ("close", "folder"),
    ]
    if found != expected:
        return [f"the durable write's calls were {found}, not {expected}"]
    return []


def main(arguments):
    if len(arguments) != 1:
        print(__doc__.strip().splitlines()[-1], file=sys.stderr)
        return 2
    with tempfile.TemporaryDirectory() as folder:
        trace_file = Path(folder) / "trace"
        target = Path(folder) / "target-folder"
        target.mkdir()
        subprocess.run(
            ["strace", "-f", "-qq", "-e", f"trace={CALLS}", "-o", str(trace_file),
             arguments[0], "write", str(target / "file")],
            check=True,
        )
        errors = check(events(trace_file.read_text(), str(target)))
    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    if errors:
        return 1
    print("durable write: created exclusively, written, synced, renamed, folder synced, in that order")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
