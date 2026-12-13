"""Tests of scripts/dependency-direction.py, on throwaway workspaces that cargo reads without the
network: the check passes on a workspace that follows its table, and fails on each way of breaking
it.

    python3 -I -m unittest discover -s scripts -p 'test_*.py'
"""

import contextlib
import importlib.util
import io
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent


def load(name, file):
    """The script `file` as a module, loaded by its path: the scripts are no package, and
    `python3 -I` puts none of their folders on the path."""
    spec = importlib.util.spec_from_file_location(name, SCRIPTS / file)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


direction = load("dependency_direction", "dependency-direction.py")

# Two layers, `base` below `top`, as the real table writes them.
RULES = """
[[layer]]
name = "base"
crates = ["low"]

[[layer]]
name = "top"
crates = ["high"]
"""


def write_crate(folder, name, dependencies=""):
    """A library crate with the given lines under [dependencies]."""
    folder.mkdir(parents=True)
    (folder / "src").mkdir()
    (folder / "src" / "lib.rs").write_text("")
    (folder / "Cargo.toml").write_text(
        f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2024"\n\n'
        f"[dependencies]\n{dependencies}"
    )


class DependencyDirection(unittest.TestCase):
    def setUp(self):
        self.folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.workspace = self.folder / "workspace"
        self.workspace.mkdir()
        (self.workspace / "Cargo.toml").write_text(
            '[workspace]\nresolver = "3"\nmembers = ["crates/*"]\n'
        )
        self.rules = self.workspace / "dependency-direction.toml"
        self.rules.write_text(RULES)

    def run_check(self):
        """The script's exit code and what it printed on its error output."""
        subprocess.run(
            ["cargo", "generate-lockfile", "--offline", "--manifest-path",
             str(self.workspace / "Cargo.toml")],
            check=True, capture_output=True,
        )
        errors = io.StringIO()
        with contextlib.redirect_stderr(errors), contextlib.redirect_stdout(io.StringIO()):
            code = direction.main([str(self.workspace / "Cargo.toml"), str(self.rules)])
        return code, errors.getvalue()

    def test_a_crate_may_depend_on_a_lower_layer(self):
        write_crate(self.workspace / "crates/low", "low")
        write_crate(self.workspace / "crates/high", "high", 'low = { path = "../low" }\n')
        self.assertEqual(self.run_check(), (0, ""))

    def test_a_dependency_on_a_higher_layer_fails(self):
        write_crate(self.workspace / "crates/low", "low", 'high = { path = "../high" }\n')
        write_crate(self.workspace / "crates/high", "high")
        code, errors = self.run_check()
        self.assertEqual(code, 1)
        self.assertIn("low (base) depends on high (top) (normal)", errors)

    def test_a_dev_dependency_on_a_higher_layer_fails_too(self):
        write_crate(self.workspace / "crates/low", "low", "")
        with open(self.workspace / "crates/low/Cargo.toml", "a") as manifest:
            manifest.write('\n[dev-dependencies]\nhigh = { path = "../high" }\n')
        write_crate(self.workspace / "crates/high", "high")
        code, errors = self.run_check()
        self.assertEqual(code, 1)
        self.assertIn("low (base) depends on high (top) (dev)", errors)

    def test_a_crate_missing_from_the_table_fails(self):
        write_crate(self.workspace / "crates/low", "low")
        write_crate(self.workspace / "crates/high", "high")
        write_crate(self.workspace / "crates/new", "new")
        code, errors = self.run_check()
        self.assertEqual(code, 1)
        self.assertIn("new is in no layer", errors)

    def test_a_crate_the_table_names_that_is_gone_fails(self):
        write_crate(self.workspace / "crates/low", "low")
        code, errors = self.run_check()
        self.assertEqual(code, 1)
        self.assertIn("names high, which is not a crate of the workspace", errors)

    def test_a_path_crate_outside_the_workspace_fails(self):
        write_crate(self.folder / "frozen/core", "core")
        write_crate(self.workspace / "crates/low", "low", 'core = { path = "../../../frozen/core" }\n')
        write_crate(self.workspace / "crates/high", "high")
        code, errors = self.run_check()
        self.assertEqual(code, 1)
        self.assertIn("low depends on core (normal), a path crate outside the workspace", errors)

    def test_a_path_crate_inside_the_workspace_folder_but_outside_crates_fails(self):
        # Cargo makes such a crate a member, as the frozen code would be from the root.
        write_crate(self.workspace / "frozen/core", "core")
        write_crate(self.workspace / "crates/low", "low", 'core = { path = "../../frozen/core" }\n')
        write_crate(self.workspace / "crates/high", "high")
        code, errors = self.run_check()
        self.assertEqual(code, 1)
        self.assertIn("low depends on core (normal), a path crate outside the workspace", errors)
        self.assertNotIn("core is in no layer", errors)

    def test_a_member_outside_crates_fails(self):
        (self.workspace / "Cargo.toml").write_text(
            '[workspace]\nresolver = "3"\nmembers = ["crates/*", "xtask"]\n'
        )
        write_crate(self.workspace / "crates/low", "low")
        write_crate(self.workspace / "crates/high", "high")
        write_crate(self.workspace / "xtask", "xtask", 'high = { path = "../crates/high" }\n')
        code, errors = self.run_check()
        self.assertEqual(code, 1)
        self.assertIn("xtask is a crate of the workspace outside crates/", errors)

    def test_a_crate_in_two_layers_fails(self):
        self.rules.write_text(RULES + '\n[[layer]]\nname = "again"\ncrates = ["low"]\n')
        write_crate(self.workspace / "crates/low", "low")
        write_crate(self.workspace / "crates/high", "high")
        code, errors = self.run_check()
        self.assertEqual(code, 1)
        self.assertIn("low is in two layers", errors)


if __name__ == "__main__":
    unittest.main()
