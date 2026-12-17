"""Pure fixture tests for corruption, rollback and concurrent writers."""
import hashlib
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from preview_slots import Slots, Refused, revision, inspect_file


def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()


class PreviewSlots(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.home = Path(self.temp.name).resolve()
        self.slots = Slots(self.home / "versions", "linux-x64")
        header = bytearray(80)
        header[:6] = b"\x7fELF\x02\x01"
        header[18:20] = b"\x3e\x00"
        self.a, self.b = self.home / "a", self.home / "b"
        self.a.write_bytes(bytes(header) + b"synthetic-A")
        self.b.write_bytes(bytes(header) + b"synthetic-B")
        self.h1, self.h2 = digest(self.a), digest(self.b)
        self.first = self.slots.stage(self.a, "2.0.0-alpha.2", self.h1, "a"*40)

    def upgrade(self):
        return self.slots.stage(self.b, "2.0.0-alpha.3", self.h2, "b"*40)

    def test_upgrade_rollback_and_verified_restage(self):
        second = self.upgrade()
        self.assertEqual(second, self.slots.current(self.h2))
        self.assertEqual(self.first, self.slots.rollback(self.h1))
        self.assertEqual(self.slots.current(self.h1), self.first)
        self.assertEqual(self.upgrade(), second)
        self.assertEqual(digest(self.first), self.h1)

    def test_tamper_blocks_upgrade_and_keeps_selected_version(self):
        self.b.write_bytes(self.b.read_bytes() + b"change")
        with self.assertRaises(Refused):
            self.upgrade()
        self.assertEqual(self.first, self.slots.current(self.h1))

    def test_recover_if_selected_bytes_are_corrupt(self):
        self.upgrade().write_bytes(b"corrupt")
        with self.assertRaises(Refused):
            self.slots.current(self.h2)
        self.assertEqual(self.slots.rollback(self.h1), self.first)

    def test_rollback_refuses_corruption_or_wrong_out_of_band_digest(self):
        second = self.upgrade()
        with self.assertRaises(Refused):
            self.slots.rollback(self.h2)
        self.first.write_bytes(b"corrupt")
        with self.assertRaises(Refused):
            self.slots.rollback(self.h1)
        self.assertEqual(self.slots.current(self.h2), second)

    def test_crash_before_pointer_replace_keeps_old_selection(self):
        real_replace = os.replace

        def interrupt(src, dst):
            if Path(dst) == self.slots.state:
                raise OSError("simulated interruption")
            return real_replace(src, dst)

        with patch("preview_slots.os.replace", side_effect=interrupt):
            with self.assertRaises(OSError):
                self.upgrade()
        self.assertEqual(self.slots.current(self.h1), self.first)
        self.assertEqual(digest(self.upgrade()), self.h2)

    def test_writer_lock_is_exclusive(self):
        with self.slots.locked():
            with self.assertRaises(FileExistsError):
                self.upgrade()
        self.assertEqual(self.slots.current(self.h1), self.first)

    def test_wrong_platform_and_replays_are_rejected(self):
        with self.assertRaises(Refused):
            inspect_file(self.b, self.h2, "windows-x64")
        for version in ["2.0.0-alpha.1", "2.0.0-alpha.2"]:
            with self.assertRaises(Refused):
                self.slots.stage(self.b, version, self.h2, "b"*40)
        with self.assertRaises(Refused):
            self.slots.stage(self.a, "2.0.0-alpha.4", self.h1, "c"*40)

    def test_metadata_never_selects_an_arbitrary_path(self):
        for bad in ['{"schema":1,"schema":2}', '{"current":"../other"}']:
            self.slots.state.write_text(bad)
            with self.assertRaises(Refused):
                self.slots.current(self.h1)
        for bad in ["-1", "1.2.3", "x/../a", "2.0.0-alpha.00", "2.0.0-alpha.01"]:
            with self.assertRaises(Refused):
                revision(bad)

    def test_linked_file_is_refused(self):
        alias = self.home / "alias"
        os.link(str(self.b), str(alias))
        with self.assertRaises(Refused):
            self.upgrade()
        self.assertEqual(self.slots.current(self.h1), self.first)


if __name__ == "__main__":
    unittest.main()
