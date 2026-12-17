"""Selection and rollback tests, without starting a binary or network."""
import contextlib
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from preview_slots import Refused, Slots
from private_kit import checksum, encode, main, stage_kit, validate


class KitSelection(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.lab = Path(temp.name).resolve()
        self.root = self.lab / "versions"
        self.slots = Slots(self.root, "linux-x64")
        self.old = self.fixture(7)
        self.new = self.fixture(8)

    def fixture(self, n):
        header = bytearray(128)
        header[:6] = b"\x7fELF\x02\x01"
        header[18:20] = b"\x3e\x00"
        data = bytes(header) + bytes([n])
        version = "2.0.0-alpha." + str(n)
        source = str(n) * 40
        record = validate(data, "linux-x64", version, source, checksum(data))
        blob = encode(data, record, b"Example notice")
        return dict(blob=blob, expected=checksum(blob), root=self.root, target="linux-x64",
                    version=version, source=source, binary_hash=checksum(data), replacing="first")

    def upgrade(self):
        return stage_kit(**dict(self.new, replacing=self.old["binary_hash"]))

    def test_independent_facts_are_required_before_first_write(self):
        for patch_set in [dict(expected="0"*64), dict(target="windows-x64"),
                          dict(source="0"*40), dict(binary_hash=self.new["binary_hash"]),
                          dict(version=self.new["version"]), dict(replacing=None),
                          dict(blob=self.old["blob"][:-1])]:
            with self.subTest(field=next(iter(patch_set))), self.assertRaises(Refused):
                stage_kit(**dict(self.old, **patch_set))
            self.assertFalse(self.root.exists())

    def test_stage_both_and_rollback_keeps_only_the_application_in_each_slot(self):
        old = stage_kit(**self.old)
        new = self.upgrade()
        self.assertEqual(old.name, "LinkMe")
        self.assertEqual({item.name for item in new.parent.iterdir()}, {"LinkMe"})
        self.assertEqual(self.slots.current(self.new["binary_hash"]), new)
        self.assertEqual(self.slots.rollback(self.old["binary_hash"]), old)
        self.assertEqual(self.upgrade(), new)

    def test_stale_or_missing_prior_selection_rejected(self):
        with self.assertRaises(Refused):
            self.upgrade()
        old = stage_kit(**self.old)
        state = self.slots.state.read_bytes()
        for replacing in ["first", "f"*64, "wrong"]:
            with self.assertRaises(Refused):
                stage_kit(**dict(self.new, replacing=replacing))
            self.assertEqual(state, self.slots.state.read_bytes())
        self.assertEqual(old, self.slots.current(self.old["binary_hash"]))

    def test_interrupted_upgrade_never_selects_the_new_file(self):
        old = stage_kit(**self.old)
        with patch.object(Slots, "save", side_effect=OSError("simulated interruption")):
            with self.assertRaises(OSError):
                self.upgrade()
        self.assertEqual(old, self.slots.current(self.old["binary_hash"]))
        self.upgrade()

    def test_corrupt_old_file_or_present_writer_blocks_new_selection(self):
        old = stage_kit(**self.old)
        with self.slots.locked():
            with self.assertRaises(FileExistsError):
                self.upgrade()
        old.write_bytes(b"changed")
        with self.assertRaises(Refused):
            self.upgrade()
        self.assertEqual(self.slots.load()[0]["version"], self.old["version"])

    def test_cli_refuses_without_explicit_intent(self):
        archive = self.lab / "fixture.zip"
        archive.write_bytes(self.old["blob"])
        args = ["private_kit.py", "stage", "--input", str(archive), "--sha256", self.old["expected"],
                "--binary-sha256", self.old["binary_hash"], "--root", str(self.root),
                "--version", self.old["version"], "--target", "linux-x64", "--source", self.old["source"]]
        with patch("sys.argv", args), contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(2, main())
        self.assertFalse(self.root.exists())
        with patch("sys.argv", args+["--first"]), contextlib.redirect_stdout(io.StringIO()) as result:
            self.assertEqual(0, main())
        self.assertEqual(str(self.slots.current(self.old["binary_hash"])), result.getvalue().strip())


if __name__ == "__main__":
    unittest.main()
