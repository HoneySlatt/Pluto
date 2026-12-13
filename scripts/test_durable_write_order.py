"""Tests of scripts/durable-write-order.py on written traces: the durable order passes, and a write
that skips a sync or syncs after the rename fails.

    python3 -I -m unittest discover -s scripts -p 'test_*.py'
"""

import importlib.util
import unittest
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent

spec = importlib.util.spec_from_file_location("durable_write_order", SCRIPTS / "durable-write-order.py")
order = importlib.util.module_from_spec(spec)
spec.loader.exec_module(order)

FOLDER = "/tmp/t/target-folder"
OPEN = f'412 openat(AT_FDCWD, "{FOLDER}/.file.412-0.tmp", O_WRONLY|O_CREAT|O_EXCL|O_CLOEXEC, 0600) = 3'
WRITE = '412 write(3, "durable write\\n", 14) = 14'
SYNC = "412 fsync(3) = 0"
CLOSE = "412 close(3) = 0"
RENAME = f'412 rename("{FOLDER}/.file.412-0.tmp", "{FOLDER}/file") = 0'
OPEN_FOLDER = f'412 openat(AT_FDCWD, "{FOLDER}", O_RDONLY|O_CLOEXEC) = 3'
SYNC_FOLDER = "412 fsync(3) = 0"
UNRELATED = '412 openat(AT_FDCWD, "/etc/ld.so.cache", O_RDONLY|O_CLOEXEC) = 3'


def check(*lines):
    return order.check(order.events("\n".join(lines), FOLDER))


class DurableWriteOrder(unittest.TestCase):
    def test_the_durable_order_passes(self):
        self.assertEqual(
            check(UNRELATED, "412 close(3) = 0", OPEN, WRITE, SYNC, CLOSE, RENAME, OPEN_FOLDER, SYNC_FOLDER, CLOSE),
            [],
        )

    def test_a_missing_sync_fails(self):
        self.assertTrue(check(OPEN, WRITE, CLOSE, RENAME, OPEN_FOLDER, SYNC_FOLDER, CLOSE))

    def test_a_missing_folder_sync_fails(self):
        self.assertTrue(check(OPEN, WRITE, SYNC, CLOSE, RENAME))

    def test_a_sync_after_the_rename_fails(self):
        self.assertTrue(check(OPEN, WRITE, CLOSE, RENAME, SYNC, OPEN_FOLDER, SYNC_FOLDER, CLOSE))

    def test_a_temporary_not_created_exclusively_fails(self):
        self.assertTrue(check(OPEN.replace("|O_EXCL", ""), WRITE, SYNC, CLOSE, RENAME, OPEN_FOLDER, SYNC_FOLDER, CLOSE))


if __name__ == "__main__":
    unittest.main()
