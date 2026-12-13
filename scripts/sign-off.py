#!/usr/bin/env python3
"""Checks that every commit of a pull request carries the Developer Certificate of Origin's
sign-off (docs/adr/0055-outside-contributions-under-a-dco.md): a `Signed-off-by:` trailer, at the
message's end as `git commit -s` writes it, with a name and the commit author's e-mail address.
CI runs it on pull requests. Merge commits are skipped: pull requests are merged by squash, and the
maintainer reads the whole change, a merge's own lines included.

    scripts/sign-off.py BASE HEAD     check the commits in BASE..HEAD
"""

import re
import subprocess
import sys

# A trailer's value: a name, then the e-mail address in angle brackets.
SIGNER = re.compile(r"^(?P<name>\S.*?)\s*<(?P<email>[^<>\s]+)>$")
# Fields of `git log`, split by bytes no commit message holds.
SEPARATOR = "\x1f"
VALUE_END = "\x1d"
RECORD_END = "\x1e"


def commits(base, head, repository="."):
    """(sha, author's e-mail, subject, sign-offs) of each commit in base..head but merges; the
    sign-offs are the values of the message's `Signed-off-by` trailers, as git parses them."""
    trailers = f"%(trailers:key=Signed-off-by,valueonly,separator={VALUE_END})"
    output = subprocess.run(
        ["git", "-C", repository, "log", "--no-merges",
         f"--format=%H{SEPARATOR}%ae{SEPARATOR}%s{SEPARATOR}{trailers}{RECORD_END}",
         f"{base}..{head}"],
        check=True, capture_output=True, text=True,
    ).stdout
    for record in output.split(RECORD_END):
        record = record.strip("\n")
        if record:
            sha, email, subject, values = record.split(SEPARATOR, 3)
            yield sha, email, subject, [value.strip() for value in values.split(VALUE_END)]


def unsigned(base, head, repository="."):
    """The commits with no sign-off by their author, as `sha subject` lines."""
    missing = []
    for sha, email, subject, values in commits(base, head, repository):
        signers = {match["email"].lower() for match in map(SIGNER.match, values) if match}
        if email.lower() not in signers:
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
