"""Synthetic data only. No SDK, emulator, network or private signing key."""
import io
import unittest
import zipfile

from build_android import check_permissions, compare_versions, verify_library, LIB


def fixture(machine=183, symbol=True):
    head = bytearray(64)
    head[:6] = b"\x7fELF\x02\x01"
    head[18:20] = machine.to_bytes(2, "little")
    names = ["step", "open", "update", "dispose"] if symbol else ["step"]
    return bytes(head) + b"\0".join(("Java_com_linkme_attended_Gate_" + n).encode() for n in names)


def read(entries, target="arm64-v8a"):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as out:
        for name, payload in entries:
            out.writestr("lib/" + name + "/" + LIB, payload)
    data.seek(0)
    with zipfile.ZipFile(data) as archive:
        return verify_library(archive, target)


class AndroidPackageChecks(unittest.TestCase):
    def test_single_native_architecture(self):
        for abi, machine in [("arm64-v8a", 183), ("x86_64", 62)]:
            payload = fixture(machine)
            self.assertEqual(read([(abi, payload)], abi), payload)

    def test_reject_missing_or_mixed_libraries(self):
        for items in [[], [("x86_64", fixture(62))],
                      [("arm64-v8a", fixture()), ("x86_64", fixture(62))]]:
            with self.assertRaises(SystemExit):
                read(items)

    def test_wrong_architecture_format_or_symbols(self):
        for payload in [b"", b"not a shared object", fixture(62), fixture(symbol=False)]:
            with self.assertRaises(SystemExit):
                read([("arm64-v8a", payload)])

    def test_strict_permission_allowlist(self):
        package = "package: com.linkme.attended\n"
        check_permissions(package)
        check_permissions(package + "uses-permission: name='com.linkme.attended.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION'")
        for line in ["uses-permission: name='other.permission.EXAMPLE'",
                     "uses-permission-sdk-23: name='android.permission.EXAMPLE'",
                     "uses-permission: unknown-format"]:
            with self.assertRaises(SystemExit):
                check_permissions(package + line)

    def test_no_signer_change_or_version_replay(self):
        compare_versions((["signer-a"], 200002), (["signer-a"], 200003))
        for before, after in [
            (([], 1), ([], 2)),
            ((["signer-a"], 1), (["signer-b"], 2)),
            ((["signer-a"], 2), (["signer-a"], 2)),
            ((["signer-a"], 2), (["signer-a"], 1)),
        ]:
            with self.assertRaises(SystemExit):
                compare_versions(before, after)


if __name__ == "__main__":
    unittest.main()
