#!/usr/bin/env python3
"""Writes and checks docs/error-codes.md, the registry of every stable error code
(docs/adr/0060-errors-with-stable-string-codes-and-diagnostics.md).

A code is declared in a crate of crates/ as one call, outside the crate's test module:

    pub const LOCK_HELD: ErrorCode =
        ErrorCode::new("platform-lock-held", ErrorClass::TryAgain, "{path} is held by {holder}");

The registry lists each declared code with its class, its English text and its file, and, under
*Retired*, every code once declared and no longer: a code is never reused. The check fails when:
- the registry differs from what --write would make of the sources;
- a code is declared twice;
- a code does not start with its crate's part: the crate's name without `pluto-`
  (`platform-` in pluto-platform, `engine-claude-` in pluto-engine-claude), or the prefix its
  manifest names as `[package.metadata.pluto] error-prefix = "provider"`;
- a retired code is declared again;
- a call to `ErrorCode::new` is not one this script can read, so that none escapes the registry.

Comments (never inside a string), and a file's test module (`#[cfg(test)] mod …`, kept last in a file, as the crates'
tests are), are not read.

    scripts/error-codes.py [ROOT]            check the registry
    scripts/error-codes.py --write [ROOT]    write it
"""

import re
import sys
import tomllib
from pathlib import Path

REGISTRY = Path("docs/error-codes.md")

CLASSES = {
    "TryAgain": "try again",
    "PersonMustAct": "a person must act",
    "Outside": "outside Pluto",
    "Defect": "a defect of Pluto's",
}

DECLARATION = re.compile(
    r'ErrorCode::new\(\s*"([^"\\]*)"\s*,\s*ErrorClass::(\w+)\s*,\s*"((?:\\.|[^"\\])*)"\s*,?\s*\)'
)
CALL = re.compile(r"ErrorCode::new\(")
# A string literal, kept, or a comment, removed: matched together so that `//` in a string stays.
STRING_OR_COMMENT = re.compile(r'("(?:\\.|[^"\\])*")|//[^\n]*|/\*.*?\*/', re.DOTALL)
TEST_MODULE = re.compile(r"#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{")

HEADER = """# Error codes

Every stable error code Pluto's new foundation declares: its class, its English text, and where it
is declared ([ADR-0060](adr/0060-errors-with-stable-string-codes-and-diagnostics.md)). Written by
`scripts/error-codes.py --write` from the crates' sources, and checked by `scripts/check.sh`. A
code is never reused: one no longer declared moves to *Retired* and stays there.
"""


def unescape(literal):
    """A Rust string literal's text: its escapes read, a line continuation joined."""
    literal = re.sub(r"\\\n\s*", "", literal)
    return re.sub(r'\\(["\\n])', lambda match: "\n" if match.group(1) == "n" else match.group(1), literal)


def declarations(root):
    """Each declared code as (code, class, text, file), and the errors met reading them."""
    found, errors = [], []
    for manifest in sorted((root / "crates").glob("*/Cargo.toml")):
        crate = manifest.parent.name
        with open(manifest, "rb") as file:
            metadata = tomllib.load(file).get("package", {}).get("metadata", {}).get("pluto", {})
        part = metadata.get("error-prefix", crate.removeprefix("pluto-"))
        for file in sorted((manifest.parent / "src").rglob("*.rs")):
            source = STRING_OR_COMMENT.sub(lambda match: match.group(1) or "", file.read_text())
            test_module = TEST_MODULE.search(source)
            if test_module:
                source = source[: test_module.start()]
            relative = file.relative_to(root).as_posix()
            read = DECLARATION.findall(source)
            if len(read) != len(CALL.findall(source)):
                errors.append(f"{relative}: a call to ErrorCode::new that this script cannot read")
            for code, class_name, text in read:
                if class_name not in CLASSES:
                    errors.append(f"{relative}: {code} has an unknown class {class_name}")
                    continue
                if not code.startswith(part + "-"):
                    errors.append(f"{relative}: {code} is declared in {crate}, whose codes start with {part}-")
                found.append((code, CLASSES[class_name], unescape(text), relative))
    return found, errors


def cells_of(line):
    """A table row's cells, split on the pipes that are not escaped."""
    return [cell.strip() for cell in re.split(r"(?<!\\)\|", line.strip().strip("|"))]


def retired_in(text):
    """The rows of the registry's *Retired* table, as (code, class, text)."""
    _, _, retired = text.partition("\n## Retired\n")
    rows = []
    for line in retired.splitlines():
        cells = cells_of(line)
        if len(cells) == 3 and cells[0].startswith("`") and cells[0] != "`Code`":
            rows.append(tuple(cells))
    return rows


def active_in(text):
    """The rows of the registry's main table, as (code, class, text)."""
    main, _, _ = text.partition("\n## Retired\n")
    rows = []
    for line in main.splitlines():
        cells = cells_of(line)
        if len(cells) == 4 and cells[0].startswith("`"):
            rows.append(tuple(cells[:3]))
    return rows


def cell(text):
    """A text in a table's cell: in code font, its pipes escaped."""
    return "`" + text.replace("|", "\\|").replace("\n", " ") + "`"


def render(found, retired):
    """The registry for the declared codes and the retired rows."""
    lines = [HEADER, "| Code | Class | English text | Declared in |", "|---|---|---|---|"]
    for code, class_text, text, file in sorted(found):
        lines.append(f"| `{code}` | {class_text} | {cell(text)} | `{file}` |")
    lines += ["", "## Retired", "", "Codes no longer declared, never to be used again.", ""]
    if retired:
        lines += ["| Code | Class | English text |", "|---|---|---|"]
        lines += [f"| {code} | {class_text} | {text} |" for code, class_text, text in sorted(retired)]
    else:
        lines.append("None yet.")
    return "\n".join(lines) + "\n"


def main(arguments):
    write = "--write" in arguments
    rest = [argument for argument in arguments if argument != "--write"]
    if len(rest) > 1:
        print(__doc__.strip().splitlines()[-2], file=sys.stderr)
        return 2
    root = Path(rest[0]) if rest else Path(__file__).resolve().parent.parent
    found, errors = declarations(root)
    registry_path = root / REGISTRY
    previous = registry_path.read_text() if registry_path.exists() else ""

    declared = {code for code, *_ in found}
    seen = set()
    for code, *_rest, file in found:
        if code in seen:
            errors.append(f"{file}: {code} is declared twice")
        seen.add(code)
    retired = retired_in(previous)
    retired_codes = {code.strip("`") for code, *_ in retired}
    for code, *_rest, file in found:
        if code in retired_codes:
            errors.append(f"{file}: {code} is retired and is never used again: choose another name")
    # A code that was in the registry and is no longer declared joins the retired ones.
    for code, class_text, text in active_in(previous):
        if code.strip("`") not in declared and code.strip("`") not in retired_codes:
            retired.append((code, class_text, text))

    expected = render(found, retired)
    if write and not errors:
        registry_path.write_text(expected)
    elif not write and previous != expected:
        errors.append(f"{REGISTRY} is not what the sources declare: run scripts/error-codes.py --write")
    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    if errors:
        return 1
    if not write:
        print(f"error codes: {len(found)} declared, {len(retired)} retired, as {REGISTRY} says")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
