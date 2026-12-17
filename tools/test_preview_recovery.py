"""Crash boundaries for disposable slot stores. Never starts a candidate."""
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from preview_slots import Refused, Slots

A = b"\x7fELF\x02\x01" + bytes(12) + b"\x3e\x00" + b"synthetic A"
B = A[:-1] + b"B"
OLD = hashlib.sha256(A).hexdigest()
NEW = hashlib.sha256(B).hexdigest()
FIXTURE = b"Disposable LinkMe preview test\n"


def install(slots, fresh=True):
    if fresh:
        return slots.stage_checked_bytes(A, "2.0.0-alpha.1", OLD, "a" * 40, "first")
    return slots.stage_checked_bytes(B, "2.0.0-alpha.2", NEW, "b" * 40, OLD)


def simulated_writer(mode):
    root = Path.cwd().resolve()
    if (root.parent != Path(tempfile.gettempdir()).resolve()
            or not root.name.startswith("linkme-slot-fixture-")
            or (root / "fixture.txt").read_bytes() != FIXTURE):
        raise RuntimeError("Expected a synthetic test directory.")
    slots = Slots(root / "slots", "linux-x64")
    if mode == "contend":
        try:
            install(slots, False)
        except FileExistsError:
            return 29
        raise AssertionError("Two writers entered")
    replace = os.replace

    def stop_at_commit(src, dst):
        if Path(dst) != slots.state:
            return replace(src, dst)
        if mode.startswith("after"):
            replace(src, dst)
        # Only this disposable child stops abruptly. No finally handlers,
        # process signals, delays or changes to the system clock.
        os._exit(37)

    if mode not in ("before-upgrade", "after-upgrade", "before-rollback", "after-rollback"):
        raise AssertionError("Unexpected fixture mode")
    with patch("preview_slots.os.replace", side_effect=stop_at_commit):
        if mode.endswith("rollback"):
            slots.rollback(OLD)
        else:
            install(slots, False)
    raise AssertionError("Did not reach the write boundary")


class Recovery(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="linkme-slot-fixture-")
        self.addCleanup(temp.cleanup)
        self.lab = Path(temp.name).resolve()
        (self.lab / "fixture.txt").write_bytes(FIXTURE)
        self.slots = Slots(self.lab / "slots", "linux-x64")
        self.guard = self.slots.root / ".switch-in-progress"
        self.lease = self.slots.root / ".preview-writer-v2"
        self.first = install(self.slots)
        self.before = self.slots.state.read_bytes()

    def child(self, mode, status=37):
        p = subprocess.run([sys.executable, str(Path(__file__).resolve()), "--fixture", mode],
                           cwd=str(self.lab), timeout=20, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.assertEqual(p.returncode, status, p.stderr.decode(errors="ignore")[-400:])
        self.assertTrue(self.guard.is_file())

    def test_live_writer_cannot_be_displaced_even_by_a_second_process(self):
        with self.slots.locked():
            marker = self.guard.read_bytes()
            self.child("contend", 29)
            self.assertEqual(marker, self.guard.read_bytes())
            self.assertEqual(self.before, self.slots.state.read_bytes())
        self.assertFalse(self.guard.exists())
        self.assertEqual(install(self.slots, False).read_bytes(), B)

    def test_stop_before_upgrade_allows_retry_without_losing_old_selection(self):
        self.child("before-upgrade")
        self.assertEqual(self.slots.state.read_bytes(), self.before)
        self.assertEqual(self.slots.current(OLD).read_bytes(), A)
        self.assertEqual(install(self.slots, False).read_bytes(), B)
        self.assertFalse(self.guard.exists())

    def test_stop_after_upgrade_does_not_replay_it(self):
        self.child("after-upgrade")
        self.assertEqual(self.slots.current(NEW).read_bytes(), B)
        with self.assertRaises(Refused):
            install(self.slots, False)
        self.assertEqual(self.slots.rollback(OLD), self.first)

    def test_stop_before_rollback_preserves_new_choice_and_old_backup(self):
        install(self.slots, False)
        self.child("before-rollback")
        self.assertEqual(self.slots.current(NEW).read_bytes(), B)
        self.assertEqual(self.slots.rollback(OLD), self.first)
        self.assertFalse(self.guard.exists())

    def test_stop_after_rollback_cannot_revive_old_backup_slot(self):
        install(self.slots, False)
        self.child("after-rollback")
        self.assertEqual(self.slots.current(OLD).read_bytes(), A)
        self.assertIsNone(self.slots.load()[1])
        with self.assertRaises(Refused):
            self.slots.rollback(NEW)
        self.assertEqual(install(self.slots, False).read_bytes(), B)

    def test_unknown_and_legacy_guards_are_untouched(self):
        for marker in (b"", b"Preview switch in progress\n", b"partial", b"x" * 80):
            self.guard.write_bytes(marker)
            with self.assertRaises(Refused):
                install(self.slots, False)
            self.assertEqual(self.guard.read_bytes(), marker)
            self.assertEqual(self.slots.state.read_bytes(), self.before)

    def test_marker_from_another_store_is_not_an_abandoned_local_writer(self):
        other = Slots(self.lab / "other", "linux-x64")
        with other.locked():
            marker = (other.root / self.guard.name).read_bytes()
            self.guard.write_bytes(marker)
            with self.assertRaises(Refused):
                install(self.slots, False)
            self.assertEqual(self.guard.read_bytes(), marker)
        self.assertEqual(self.slots.state.read_bytes(), self.before)

    def test_links_to_identity_or_marker_are_never_reclaimed(self):
        alias = self.lab / "copy"
        os.link(str(self.lease), str(alias))
        with self.assertRaises(Refused):
            install(self.slots, False)
        self.assertEqual(alias.read_bytes(), self.lease.read_bytes())
        alias.unlink()
        self.child("before-upgrade")
        os.link(str(self.guard), str(alias))
        with self.assertRaises(Refused):
            install(self.slots, False)
        self.assertEqual(alias.read_bytes(), self.guard.read_bytes())
        self.assertEqual(self.slots.state.read_bytes(), self.before)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--fixture":
        sys.exit(simulated_writer(sys.argv[2]))
    unittest.main()
