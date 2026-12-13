"""Tests of scripts/error-codes.py, on throwaway trees: the registry is written from the
declarations, a code no longer declared is retired, and each way of breaking the rules fails.

    python3 -I -m unittest discover -s scripts -p 'test_*.py'
"""

import contextlib
import importlib.util
import io
import tempfile
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent

spec = importlib.util.spec_from_file_location("error_codes", SCRIPTS / "error-codes.py")
error_codes = importlib.util.module_from_spec(spec)
spec.loader.exec_module(error_codes)

LOCK = 'pub const LOCK_HELD: ErrorCode =\n    ErrorCode::new("platform-lock-held", ErrorClass::TryAgain, "{path} is | held");\n'
WRITE = 'pub const WRITE: ErrorCode = ErrorCode::new(\n    "platform-write-failed",\n    ErrorClass::Outside,\n    "{path} \\"failed\\"",\n);\n'


class ErrorCodes(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        (self.root / "docs").mkdir()

    def source(self, crate, text, name="lib.rs"):
        folder = self.root / "crates" / crate
        (folder / "src").mkdir(parents=True, exist_ok=True)
        (folder / "Cargo.toml").write_text(f'[package]\nname = "{crate}"\n')
        (folder / "src" / name).write_text(text)

    def run_script(self, *arguments):
        errors = io.StringIO()
        with contextlib.redirect_stderr(errors), contextlib.redirect_stdout(io.StringIO()):
            code = error_codes.main([*arguments, str(self.root)])
        return code, errors.getvalue()

    def registry(self):
        return (self.root / "docs/error-codes.md").read_text()

    def test_the_registry_is_written_then_checked(self):
        self.source("pluto-platform", LOCK + WRITE)
        self.assertEqual(self.run_script(), (1, "error: docs/error-codes.md is not what the sources declare: run scripts/error-codes.py --write\n"))
        self.assertEqual(self.run_script("--write"), (0, ""))
        registry = self.registry()
        self.assertIn("| `platform-lock-held` | try again | `{path} is \\| held` | `crates/pluto-platform/src/lib.rs` |", registry)
        self.assertIn('| `platform-write-failed` | outside Pluto | `{path} "failed"` |', registry)
        self.assertEqual(self.run_script(), (0, ""))

    def test_comments_and_test_modules_are_not_read(self):
        self.source(
            "pluto-base",
            '//! ErrorCode::new("doc-example", ErrorClass::Defect, "x")\n'
            '#[cfg(test)]\nmod tests {\n    const X: ErrorCode = ErrorCode::new("test-example", ErrorClass::Defect, "x");\n}\n',
        )
        self.assertEqual(self.run_script("--write"), (0, ""))
        self.assertNotIn("example", self.registry().split("## Retired")[0])

    def test_a_code_no_longer_declared_is_retired_and_never_reused(self):
        self.source("pluto-platform", LOCK + WRITE)
        self.run_script("--write")
        self.source("pluto-platform", WRITE)
        self.assertEqual(self.run_script("--write"), (0, ""))
        retired = self.registry().split("## Retired")[1]
        self.assertIn("| `platform-lock-held` | try again | `{path} is \\| held` |", retired)
        self.source("pluto-platform", LOCK + WRITE)
        code, errors = self.run_script()
        self.assertEqual(code, 1)
        self.assertIn("platform-lock-held is retired and is never used again", errors)

    def test_a_code_declared_twice_fails(self):
        self.source("pluto-platform", LOCK + LOCK.replace("LOCK_HELD", "AGAIN"))
        code, errors = self.run_script("--write")
        self.assertEqual(code, 1)
        self.assertIn("platform-lock-held is declared twice", errors)

    def test_a_code_of_another_part_fails(self):
        self.source("pluto-base", LOCK)
        code, errors = self.run_script("--write")
        self.assertEqual(code, 1)
        self.assertIn("platform-lock-held is declared in pluto-base, whose codes start with base-", errors)

    def test_a_crate_named_with_several_words_declares_its_codes(self):
        self.source("pluto-engine-claude", 'const X: ErrorCode = ErrorCode::new("engine-claude-session-lost", ErrorClass::Outside, "x");\n')
        self.assertEqual(self.run_script("--write"), (0, ""))
        self.source("pluto-engine-claude", 'const X: ErrorCode = ErrorCode::new("engine-session-lost", ErrorClass::Outside, "x");\n')
        code, errors = self.run_script("--write")
        self.assertEqual(code, 1)
        self.assertIn("whose codes start with engine-claude-", errors)

    def test_a_crate_may_name_its_prefix(self):
        self.source("pluto-providers", 'const X: ErrorCode = ErrorCode::new("provider-rate-limited", ErrorClass::TryAgain, "x");\n')
        with open(self.root / "crates/pluto-providers/Cargo.toml", "a") as manifest:
            manifest.write('\n[package.metadata.pluto]\nerror-prefix = "provider"\n')
        self.assertEqual(self.run_script("--write"), (0, ""))

    def test_a_url_in_a_text_is_read(self):
        self.source("pluto-platform", 'const X: ErrorCode = ErrorCode::new("platform-see", ErrorClass::Defect, "see https://example.org/x");\n')
        self.assertEqual(self.run_script("--write"), (0, ""))
        self.assertIn("`see https://example.org/x`", self.registry())

    def test_a_declaration_the_script_cannot_read_fails(self):
        self.source("pluto-platform", "const X: ErrorCode = ErrorCode::new(NAME, ErrorClass::Defect, TEXT);\n")
        code, errors = self.run_script("--write")
        self.assertEqual(code, 1)
        self.assertIn("a call to ErrorCode::new that this script cannot read", errors)


if __name__ == "__main__":
    unittest.main()
