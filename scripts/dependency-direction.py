#!/usr/bin/env python3
"""Checks the direction of the root workspace's dependencies, against dependency-direction.toml
(docs/adr/0053-the-frozen-code-in-a-workspace-of-its-own.md).

The table lists layers, lowest first, and the crates of each. The check fails when:
- a crate of the workspace is outside its `crates/` folder, in no layer, or in two, or the table
  names a crate that is not one;
- a crate depends on a crate of a higher layer;
- a crate depends on a path crate outside the workspace's `crates/` folder, such as the frozen
  code's (cargo makes a path crate inside the workspace's folder a member of it, so the folder,
  not membership, tells them apart).

Every kind of dependency counts (normal, build and dev), with every feature turned on, so that
nothing turned on later breaks the direction unseen. Third-party crates are cargo deny's (deny.toml).

    scripts/dependency-direction.py                          check the root workspace
    scripts/dependency-direction.py MANIFEST RULES           check another one (the tests do)
"""

import json
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def read_layers(rules_path):
    """Each crate's layer, as its index in the table (0 lowest), and the errors in the table."""
    with open(rules_path, "rb") as file:
        table = tomllib.load(file)
    layer_of = {}
    errors = []
    for index, layer in enumerate(table.get("layer", [])):
        for crate in layer.get("crates", []):
            if crate in layer_of:
                errors.append(f"{crate} is in two layers of {rules_path.name}")
            layer_of[crate] = index
    return layer_of, [layer["name"] for layer in table.get("layer", [])], errors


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
    if len(arguments) == 2:
        manifest_path, rules_path = Path(arguments[0]), Path(arguments[1])
    elif not arguments:
        manifest_path, rules_path = ROOT / "Cargo.toml", ROOT / "dependency-direction.toml"
    else:
        print(__doc__.strip().splitlines()[-1], file=sys.stderr)
        return 2
    layer_of, layer_names, errors = read_layers(rules_path)
    errors += check(metadata(manifest_path), layer_of, layer_names, rules_path.name)
    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    if errors:
        return 1
    print(f"dependency direction: {len(layer_of)} crates in {len(layer_names)} layers, as the table says")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
