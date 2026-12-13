"""Tests of scripts/dependency-direction.py, on throwaway workspaces that cargo reads without the
network: the check passes on a workspace that follows its table, and fails on each way of breaking
it.

    python3 -I -m unittest discover -s scripts -p 'test_*.py'
"""

import contextlib
import importlib.util
import io
import shutil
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



# Two layers again, `base` marked pure, with a crate it must never reach.
PURE_RULES = """
[[layer]]
name = "base"
pure = true
crates = ["low", "tokio"]

[[layer]]
name = "top"
crates = ["high"]

[pure]
forbidden-crates = ["tokio"]
"""


class PureLayer(unittest.TestCase):
    # The same throwaway workspace, without DependencyDirection's own tests.
    run_check = DependencyDirection.run_check

    def setUp(self):
        DependencyDirection.setUp(self)
        self.rules.write_text(PURE_RULES)
        write_crate(self.workspace / "crates/high", "high", 'low = { path = "../low" }\n')
        # A stand-in named after a forbidden crate: the rule reads names, wherever a crate comes
        # from, and the test needs no network.
        write_crate(self.workspace / "crates/tokio", "tokio")

    def write_low(self, source, dependencies=""):
        write_crate(self.workspace / "crates/low", "low", dependencies)
        (self.workspace / "crates/low/src/lib.rs").write_text(source)

    def test_a_pure_crate_that_does_no_io_passes(self):
        self.write_low(
            "//! Names std::fs and SystemTime::now() in a comment, and\n"
            "/* std::net in a block */\n"
            'pub const TEXT: &str = "std::process::Command and println!";\n'
            "pub const RAW: &str = r#\"std::env\"#;\n"
            "pub fn duration() -> std::time::Duration { std::time::Duration::ZERO }\n"
            "pub fn first<'a>(text: &'a str) -> char { text.chars().next().unwrap_or('x') }\n"
        )
        self.assertEqual(self.run_check(), (0, ""))

    def test_a_pure_crate_reaching_a_forbidden_crate_fails(self):
        write_crate(self.workspace / "crates/middle", "middle", 'tokio = { path = "../tokio" }\n')
        self.rules.write_text(PURE_RULES.replace('"low", "tokio"', '"low", "middle", "tokio"'))
        self.write_low("", 'middle = { path = "../middle" }\n')
        code, errors = self.run_check()
        self.assertEqual(code, 1)
        self.assertIn("low is pure but reaches tokio, which pure crates never do: low -> middle -> tokio", errors)

    def test_features_another_crate_turns_on_do_not_count(self):
        # `extra` turns on `middle`'s feature that pulls in the forbidden crate; `low` does not.
        write_crate(self.workspace / "crates/middle", "middle", 'tokio = { path = "../tokio", optional = true }\n')
        with open(self.workspace / "crates/middle/Cargo.toml", "a") as manifest:
            manifest.write('\n[features]\nruntime = ["dep:tokio"]\n')
        write_crate(self.workspace / "crates/extra", "extra", 'middle = { path = "../middle", features = ["runtime"] }\n')
        # `middle` sits in a lowest layer that is not pure, so that only its use by `low` counts.
        self.rules.write_text(
            '[[layer]]\nname = "deps"\ncrates = ["middle", "tokio"]\n\n'
            '[[layer]]\nname = "base"\npure = true\ncrates = ["low"]\n\n'
            '[[layer]]\nname = "top"\ncrates = ["high", "extra"]\n\n'
            '[pure]\nforbidden-crates = ["tokio"]\n'
        )
        self.write_low("", 'middle = { path = "../middle" }\n')
        self.assertEqual(self.run_check(), (0, ""))

    def test_a_dev_dependency_on_a_forbidden_crate_is_allowed(self):
        self.write_low("")
        with open(self.workspace / "crates/low/Cargo.toml", "a") as manifest:
            manifest.write('\n[dev-dependencies]\ntokio = { path = "../tokio" }\n')
        self.assertEqual(self.run_check(), (0, ""))

    def test_each_impure_use_in_a_pure_crate_fails(self):
        for source, what in [
            ('pub fn f() { let _ = std::fs::read("x"); }', "std::fs"),
            ("use std::{fmt, net::TcpStream};", "std::net"),
            ("use std::{\n    collections::HashMap,\n    process,\n};", "std::process"),
            ('pub fn f() -> Option<std::ffi::OsString> { std::env::var_os("X") }', "std::env"),
            ("pub fn f() { std::thread::sleep(Default::default()); }", "std::thread"),
            ("pub fn f() -> std::time::SystemTime { std::time::SystemTime::UNIX_EPOCH }", "the clock (SystemTime)"),
            ("pub fn f() -> std::time::Instant { std::time::Instant::now() }", "the clock (Instant)"),
            ("pub fn f() { let _ = std::io::stdout(); }", "the standard streams (stdout)"),
            ('pub fn f() { println!("x"); }', "printing (println!)"),
            ("pub fn f() -> u8 { rand::random() }", "rand"),
            ('unsafe extern "C" { fn getpid() -> i32; }', "foreign calls (extern)"),
            ("pub fn f(x: &T) { x.now(); }", "the clock (now())"),
            ("pub fn f() { let _: std::collections::HashMap<u8, u8> = Default::default(); }", "a randomly seeded hash (HashMap)"),
            ("use std::*;", "a glob import of std"),
            ("use std as platform;", "std renamed"),
            ("use std::{self as s, fmt};", "std renamed"),
            ("pub fn f() { let read = std::io::stdin; }", "the standard streams (stdin)"),
        ]:
            with self.subTest(what=what):
                self.write_low(source)
                code, errors = self.run_check()
                self.assertEqual(code, 1, source)
                self.assertIn(f"low is pure but src/lib.rs:", errors)
                self.assertIn(f"names {what}:", errors)
                shutil.rmtree(self.workspace / "crates/low")

    def test_the_layer_option_prints_a_layers_crates(self):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            code = direction.main(["--layer", "bench tools"])
        self.assertEqual(code, 0)
        self.assertIn("pluto-recording\n", output.getvalue())


if __name__ == "__main__":
    unittest.main()
