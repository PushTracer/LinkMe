"""Non-executing fixtures for private desktop kit assembly."""
import io
import unittest
import zipfile

from private_kit import Refused, checksum, encode, validate, verify


class PrivateKitTests(unittest.TestCase):
    def setUp(self):
        header = bytearray(96)
        header[:6] = b"\x7fELF\x02\x01"
        header[18:20] = b"\x3e\x00"
        self.data = bytes(header) + b"sample only"
        self.info = self.record(self.data)
        self.blob = encode(self.data, self.info, b"Notice")

    def record(self, data):
        return validate(data, "linux-x64", "2.0.0-alpha.4", "d" * 40, checksum(data))

    def test_round_trip_is_stable_and_requires_expected_hash(self):
        self.assertEqual(self.info, verify(self.blob, checksum(self.blob)))
        self.assertEqual(self.blob, encode(self.data, self.info, b"Notice"))
        with self.assertRaises(Refused):
            verify(self.blob, "0" * 64)

    def test_reject_wrong_target_and_revision(self):
        for target, source in [("windows-x64", "d" * 40), ("linux-x64", "short")]:
            with self.assertRaises(Refused):
                validate(self.data, target, "2.0.0-alpha.4", source, checksum(self.data))

    def test_reject_embedded_user_paths_including_wide_strings(self):
        for text in ("/home/sample/project/main.rs", "C:\\Users\\sample\\build.rs", "/Users/sample/tree"):
            for encoding in ("utf-8", "utf-16le"):
                with self.assertRaises(Refused):
                    self.record(self.data + text.encode(encoding))

    def test_no_unlisted_attachments_or_inconsistent_manifest(self):
        output = io.BytesIO(self.blob)
        with zipfile.ZipFile(output, "a") as z:
            z.writestr("unexpected.txt", "extra")
        changed = output.getvalue()
        with self.assertRaises(Refused):
            verify(changed, checksum(changed))
        record = dict(self.info, bytes=len(self.data) + 1)
        changed = encode(self.data, record, b"Notice")
        with self.assertRaises(Refused):
            verify(changed, checksum(changed))

    def test_candidate_and_manifest_must_agree(self):
        changed = encode(self.data + b"edited", self.info, b"Notice")
        with self.assertRaises(Refused):
            verify(changed, checksum(changed))


if __name__ == "__main__":
    unittest.main()
