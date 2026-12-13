"""Tests of the root clippy.toml's refused ways to write a file
(docs/adr/0066-the-durable-write-and-the-one-writer-lock.md): a throwaway crate, linted with the
root's settings, calls each refused function, and clippy must flag every call. A refused path that
no longer resolves (a rename in std) would otherwise pass unseen.

    python3 -I -m unittest discover -s scripts -p 'test_*.py'
"""

import os
import re
import shutil
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# One call to each refused std function; tokio's resolve only in a crate that depends on tokio.
CALLS = {
    "std::fs::write": 'let _ = std::fs::write("a", b"");',
    "std::fs::rename": 'let _ = std::fs::rename("a", "b");',
    "std::fs::copy": 'let _ = std::fs::copy("a", "b");',
    "std::fs::File::create": 'let _ = std::fs::File::create("a");',
    "std::fs::File::create_new": 'let _ = std::fs::File::create_new("a");',
    "std::fs::File::options": "let _ = std::fs::File::options();",
    "std::fs::OpenOptions::new": "let _ = std::fs::OpenOptions::new();",
}


class ClippyRule(unittest.TestCase):
    def test_every_refused_std_function_is_flagged(self):
        with open(ROOT / "clippy.toml", "rb") as file:
            refused = {entry["path"] for entry in tomllib.load(file)["disallowed-methods"]}
        std_refused = {path for path in refused if path.startswith("std::")}
        self.assertEqual(std_refused, set(CALLS), "each refused std function has its call here")

        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        shutil.copy(ROOT / "clippy.toml", folder / "clippy.toml")
        (folder / "src").mkdir()
        (folder / "Cargo.toml").write_text(
            '[package]\nname = "refused"\nversion = "0.1.0"\nedition = "2024"\n\n[workspace]\n'
        )
        body = "\n    ".join(CALLS.values())
        (folder / "src/lib.rs").write_text(f"pub fn writes() {{\n    {body}\n}}\n")
        environment = dict(os.environ, CARGO_TARGET_DIR=str(folder / "target"))
        result = subprocess.run(
            ["cargo", "clippy", "--offline", "--quiet", "--", "-D", "clippy::disallowed_methods"],
            cwd=folder, capture_output=True, text=True, env=environment,
        )
        self.assertNotEqual(result.returncode, 0, "clippy accepted the refused calls")
        flagged = set(re.findall(r"use of a disallowed method `([^`]+)`", result.stderr))
        self.assertEqual(flagged, set(CALLS), result.stderr)


if __name__ == "__main__":
    unittest.main()
