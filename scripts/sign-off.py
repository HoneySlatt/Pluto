#!/usr/bin/env python3
"""Checks that every commit of a pull request carries the Developer Certificate of Origin's
sign-off (docs/adr/0055-outside-contributions-under-a-dco.md): a `Signed-off-by:` line whose
e-mail address is the commit author's, as `git commit -s` writes it. CI runs it on pull requests;
merge commits are skipped, as they carry no code of their own.

    scripts/sign-off.py BASE HEAD     check the commits in BASE..HEAD
"""

import re
import subprocess
import sys

SIGN_OFF = re.compile(r"^Signed-off-by: .* <(?P<email>[^>]+)>\s*$", re.MULTILINE)
# Fields of `git log`, split by a byte no commit message holds.
SEPARATOR = "\x1f"
RECORD_END = "\x1e"


def commits(base, head, repository="."):
    """(sha, author's e-mail, message) of each commit in base..head that is not a merge."""
    output = subprocess.run(
        ["git", "-C", repository, "log", "--no-merges",
         f"--format=%H{SEPARATOR}%ae{SEPARATOR}%B{RECORD_END}", f"{base}..{head}"],
        check=True, capture_output=True, text=True,
    ).stdout
    for record in output.split(RECORD_END):
        record = record.strip("\n")
        if record:
            sha, email, message = record.split(SEPARATOR, 2)
            yield sha, email, message


def unsigned(base, head, repository="."):
    """The commits whose message has no sign-off by their author, as `sha subject` lines."""
    missing = []
    for sha, email, message in commits(base, head, repository):
        signed = {match["email"].lower() for match in SIGN_OFF.finditer(message)}
        if email.lower() not in signed:
            subject = message.splitlines()[0] if message else ""
            missing.append(f"{sha[:12]} {subject}")
    return missing


def main(arguments):
    if len(arguments) != 2:
        print(__doc__.strip().splitlines()[-1], file=sys.stderr)
        return 2
    missing = unsigned(*arguments)
    for line in missing:
        print(f"error: no sign-off by its author: {line}", file=sys.stderr)
    if missing:
        print(
            "Each commit needs `Signed-off-by: Name <e-mail>` with its author's e-mail: "
            "`git commit -s`, or `git rebase --signoff` for commits already made (CONTRIBUTING.md).",
            file=sys.stderr,
        )
        return 1
    print("sign-off: every commit is signed off by its author")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
