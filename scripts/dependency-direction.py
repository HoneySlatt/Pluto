#!/usr/bin/env python3
"""Checks the direction of the root workspace's dependencies, against dependency-direction.toml
(docs/adr/0053-the-frozen-code-in-a-workspace-of-its-own.md).

The table lists layers, lowest first, and the crates of each. The check fails when:
- a crate of the workspace is outside its `crates/` folder, in no layer, or in two, or the table
  names a crate that is not one;
- a crate depends on a crate of a higher layer;
- a crate depends on a path crate outside the workspace's `crates/` folder, such as the frozen
  code's (cargo makes a path crate inside the workspace's folder a member of it, so the folder,
  not membership, tells them apart);
- a crate of a layer marked `pure` (the core,
  docs/adr/0057-the-new-foundations-crates-in-five-checked-layers.md) reaches, through its normal
  or build dependencies, a crate the table's `[pure]` section forbids (an async runtime, a
  database, the network, randomness);
- a pure crate's sources (`src/`, comments and strings left out) name the disk, the network,
  processes, the environment, threads, the clock, the standard streams, printing, randomness
  (std's randomly seeded hash maps included) or foreign calls, or rename std or import all of it,
  which would hide those names. The scan reads names, not types: it is a tripwire that catches the
  plain forms, and review catches the rest.

Every kind of dependency counts (normal, build and dev), with every feature turned on, so that
nothing turned on later breaks the direction unseen. Third-party crates are cargo deny's (deny.toml).

    scripts/dependency-direction.py                          check the root workspace
    scripts/dependency-direction.py MANIFEST RULES           check another one (the tests do)
    scripts/dependency-direction.py --layer NAME             print the crates of a layer
"""

import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


# What a pure crate's sources may not name, each with what it stands for. Grouped imports such as
# `use std::{fmt, fs};` are caught by the second pattern.
IMPURE_SOURCE = [
    (re.compile(r"\bstd\s*::\s*(fs|net|process|env|thread|os)\b"), "std::{0}"),
    (re.compile(r"\bstd\s*::\s*\{[^;]*?\b(fs|net|process|env|thread|os)\b"), "std::{0}"),
    # The forms that would hide those names from the patterns above.
    (re.compile(r"\bstd\s*::\s*\*"), "a glob import of std"),
    (re.compile(r"\bstd\s+as\b|\bstd\s*::\s*\{[^;]*?\bself\s+as\b"), "std renamed"),
    (re.compile(r"\b(SystemTime|Instant|UNIX_EPOCH)\b"), "the clock ({0})"),
    (re.compile(r"\bnow\s*\("), "the clock (now())"),
    (re.compile(r"\b(stdin|stdout|stderr)\b"), "the standard streams ({0})"),
    # std's hash maps seed themselves from the system, so their order changes from run to run,
    # which replays cannot have: the core uses BTreeMap and BTreeSet.
    (re.compile(r"\b(HashMap|HashSet|RandomState)\b"), "a randomly seeded hash ({0})"),
    (re.compile(r"\b(print|println|eprint|eprintln|dbg)\s*!"), "printing ({0}!)"),
    (re.compile(r"\b(tokio|rand|fastrand|getrandom|libc|rustix|nix)\s*::"), "{0}"),
    (re.compile(r"\bextern\b(?!\s+crate\b)"), "foreign calls (extern)"),
]

# Comments, string and character literals, left out of the scan so that a comment may name what
# the code may not do. Raw strings first, then strings, characters, then comments.
NOT_CODE = re.compile(
    r'r(#*)".*?"\1'
    r'|b?"(?:\\.|[^"\\])*"'
    r"|b?'(?:\\.|[^'\\])'"
    r"|//[^\n]*"
    r"|/\*.*?\*/",
    re.DOTALL,
)


def read_layers(rules_path):
    """Each crate's layer, as its index in the table (0 lowest), the layers' names, the crates of
    the pure layers, the crates a pure crate may never reach, and the errors in the table."""
    with open(rules_path, "rb") as file:
        table = tomllib.load(file)
    layer_of = {}
    pure = set()
    errors = []
    for index, layer in enumerate(table.get("layer", [])):
        for crate in layer.get("crates", []):
            if crate in layer_of:
                errors.append(f"{crate} is in two layers of {rules_path.name}")
            layer_of[crate] = index
            if layer.get("pure", False):
                pure.add(crate)
    forbidden = set(table.get("pure", {}).get("forbidden-crates", []))
    names = [layer["name"] for layer in table.get("layer", [])]
    return layer_of, names, pure, forbidden, errors


def without_comments_and_strings(source):
    """The source with its comments and literals blanked, its lines kept in place."""
    return NOT_CODE.sub(lambda match: re.sub(r"[^\n]", " ", match.group(0)), source)


def impure_uses(source):
    """Each (line, what) a pure crate's source names that it may not."""
    code = without_comments_and_strings(source)
    found = []
    for pattern, what in IMPURE_SOURCE:
        for match in pattern.finditer(code):
            line = code.count("\n", 0, match.start()) + 1
            found.append((line, what.format(*match.groups())))
    return sorted(set(found))


def closure(manifest_path, crate):
    """Each crate `crate` reaches through its normal and build dependencies, on every target, its
    own features all on and no other crate's: cargo tree resolves it alone, where cargo metadata
    would add the features other members turn on. Each with the path that reaches it first."""
    output = subprocess.run(
        ["cargo", "tree", "--locked", "--manifest-path", str(manifest_path), "--package", crate,
         "--edges", "normal,build", "--all-features", "--target", "all", "--prefix", "depth",
         "--format", "{p}"],
        check=True, capture_output=True, text=True,
    ).stdout
    stack, paths = [], {}
    for line in output.splitlines():
        match = re.match(r"(\d+)(\S+)", line)
        if not match:
            continue
        depth, name = int(match.group(1)), match.group(2)
        del stack[depth:]
        stack.append(name)
        paths.setdefault(name, list(stack))
    return paths


def check_pure(manifest_path, report, pure, forbidden):
    """The errors of the pure crates: a forbidden crate in their closure, or an impure source."""
    packages = {package["id"]: package for package in report["packages"]}
    errors = []
    for member in report["workspace_members"]:
        crate = packages[member]["name"]
        if crate not in pure:
            continue
        for name, path in sorted(closure(manifest_path, crate).items()):
            if name != crate and name in forbidden:
                errors.append(
                    f"{crate} is pure but reaches {name}, which pure crates never do: "
                    f"{' -> '.join(path)}"
                )
        source_folder = Path(packages[member]["manifest_path"]).parent / "src"
        for file in sorted(source_folder.rglob("*.rs")):
            for line, what in impure_uses(file.read_text()):
                errors.append(
                    f"{crate} is pure but {file.relative_to(source_folder.parent)}:{line} names "
                    f"{what}: time, randomness and I/O come in as inputs"
                )
    return errors


def metadata(manifest_path):
    """cargo metadata's report on the workspace, its dependencies resolved."""
    output = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--all-features", "--locked",
         "--manifest-path", str(manifest_path)],
        check=True, capture_output=True, text=True,
    ).stdout
    return json.loads(output)


def check(report, layer_of, layer_names, rules_name):
    """The errors in the workspace's dependencies, given each crate's layer."""
    packages = {package["id"]: package for package in report["packages"]}
    crates_folder = Path(report["workspace_root"]) / "crates"

    def in_crates_folder(package):
        return Path(package["manifest_path"]).is_relative_to(crates_folder)

    # The workspace's own crates live in crates/. Cargo also makes a member of any path crate in the
    # workspace's folder that a member depends on, such as the frozen code's: that is reported as a
    # dependency below, and a member outside crates/ here.
    members = {member for member in report["workspace_members"] if in_crates_folder(packages[member])}
    member_names = {packages[member]["name"] for member in members}
    errors = []
    for member in sorted(set(report["workspace_members"]) - members):
        package = packages[member]
        errors.append(
            f"{package['name']} is a crate of the workspace outside crates/: "
            f"{package['manifest_path']}"
        )
    for name in sorted(member_names - layer_of.keys()):
        errors.append(f"{name} is in no layer of {rules_name}: add it to the layer it belongs to")
    for name in sorted(layer_of.keys() - member_names):
        errors.append(f"{rules_name} names {name}, which is not a crate of the workspace")

    for node in report["resolve"]["nodes"]:
        if node["id"] not in members:
            continue
        crate = packages[node["id"]]["name"]
        for dependency in node["deps"]:
            target = packages[dependency["pkg"]]
            kinds = sorted({kind["kind"] or "normal" for kind in dependency["dep_kinds"]})
            how = f"({', '.join(kinds)})"
            if target["source"] is not None:
                continue  # a third-party crate: deny.toml's
            if not in_crates_folder(target):
                errors.append(
                    f"{crate} depends on {target['name']} {how}, a path crate outside the "
                    f"workspace's crates/: {target['manifest_path']}"
                )
                continue
            if crate in layer_of and target["name"] in layer_of:
                if layer_of[target["name"]] > layer_of[crate]:
                    errors.append(
                        f"{crate} ({layer_names[layer_of[crate]]}) depends on {target['name']} "
                        f"({layer_names[layer_of[target['name']]]}) {how}: a crate depends only on "
                        f"its own layer or a lower one"
                    )
    return errors


def main(arguments):
    if len(arguments) == 2 and arguments[0] == "--layer":
        layer_of, layer_names, _, _, _ = read_layers(ROOT / "dependency-direction.toml")
        if arguments[1] not in layer_names:
            print(f"no layer {arguments[1]!r} in dependency-direction.toml", file=sys.stderr)
            return 2
        index = layer_names.index(arguments[1])
        print("\n".join(sorted(crate for crate, layer in layer_of.items() if layer == index)))
        return 0
    if len(arguments) == 2:
        manifest_path, rules_path = Path(arguments[0]), Path(arguments[1])
    elif not arguments:
        manifest_path, rules_path = ROOT / "Cargo.toml", ROOT / "dependency-direction.toml"
    else:
        print("\n".join(__doc__.strip().splitlines()[-3:]), file=sys.stderr)
        return 2
    layer_of, layer_names, pure, forbidden, errors = read_layers(rules_path)
    report = metadata(manifest_path)
    errors += check(report, layer_of, layer_names, rules_path.name)
    errors += check_pure(manifest_path, report, pure, forbidden)
    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    if errors:
        return 1
    print(f"dependency direction: {len(layer_of)} crates in {len(layer_names)} layers, as the table says")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
