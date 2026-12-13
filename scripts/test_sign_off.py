"""Tests of scripts/sign-off.py, on a throwaway git repository: a commit passes only with a
sign-off by its own author.

    python3 -I -m unittest discover -s scripts -p 'test_*.py'
"""

import importlib.util
import os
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


sign_off = load("sign_off", "sign-off.py")

AUTHOR = "Ada <ada@example.org>"


class SignOff(unittest.TestCase):
    def setUp(self):
        self.repository = self.enterContext(tempfile.TemporaryDirectory())
        # No global or system configuration, no hook: the test sees only what it sets.
        self.environment = {
            "PATH": os.environ["PATH"],
            "HOME": self.repository,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_AUTHOR_NAME": "Ada",
            "GIT_AUTHOR_EMAIL": "ada@example.org",
            "GIT_COMMITTER_NAME": "Ada",
            "GIT_COMMITTER_EMAIL": "ada@example.org",
        }
        self.git("init", "--quiet", "--initial-branch=main")
        self.commit("The base")
        self.base = self.git("rev-parse", "HEAD")

    def git(self, *arguments):
        return subprocess.run(
            ["git", "-C", self.repository, *arguments],
            check=True, capture_output=True, text=True, env=self.environment,
        ).stdout.strip()

    def commit(self, message):
        self.git("commit", "--quiet", "--allow-empty", "--no-verify", "-m", message)

    def missing(self):
        return sign_off.unsigned(self.base, "HEAD", self.repository)

    def test_a_commit_signed_off_by_its_author_passes(self):
        self.commit(f"Add a thing\n\nSigned-off-by: {AUTHOR}")
        self.assertEqual(self.missing(), [])

    def test_the_e_mail_is_compared_without_case(self):
        self.commit("Add a thing\n\nSigned-off-by: Ada <Ada@Example.org>")
        self.assertEqual(self.missing(), [])

    def test_a_commit_without_sign_off_fails(self):
        self.commit("Add a thing")
        self.assertEqual([line.split(" ", 1)[1] for line in self.missing()], ["Add a thing"])

    def test_a_sign_off_by_someone_else_fails(self):
        self.commit("Add a thing\n\nSigned-off-by: Bob <bob@example.org>")
        self.assertEqual(len(self.missing()), 1)

    def test_a_sign_off_quoted_in_the_body_does_not_count(self):
        self.commit(f"Add a thing\n\nAs in `Signed-off-by: {AUTHOR}` elsewhere.")
        self.assertEqual(len(self.missing()), 1)

    def test_a_sign_off_outside_the_trailers_does_not_count(self):
        self.commit(f"Add a thing\n\nSigned-off-by: {AUTHOR}\n\nMore text after it.")
        self.assertEqual(len(self.missing()), 1)

    def test_a_sign_off_without_a_name_does_not_count(self):
        self.commit("Add a thing\n\nSigned-off-by:  <ada@example.org>")
        self.assertEqual(len(self.missing()), 1)

    def test_a_merge_commit_is_skipped(self):
        self.git("switch", "--quiet", "-c", "side")
        self.commit(f"Side\n\nSigned-off-by: {AUTHOR}")
        self.git("switch", "--quiet", "main")
        self.commit(f"Main\n\nSigned-off-by: {AUTHOR}")
        self.git("merge", "--quiet", "--no-ff", "--no-verify", "-m", "Merge side", "side")
        self.assertEqual(self.missing(), [])

    def test_each_commit_is_checked(self):
        self.commit(f"First\n\nSigned-off-by: {AUTHOR}")
        self.commit("Second")
        self.assertEqual([line.split(" ", 1)[1] for line in self.missing()], ["Second"])

    def test_no_commit_passes(self):
        self.assertEqual(self.missing(), [])


if __name__ == "__main__":
    unittest.main()
