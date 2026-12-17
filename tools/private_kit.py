"""Prepare or verify a private, unsigned desktop QA kit. No network or execution."""
import argparse
import hashlib
import hmac
import io
import json
from pathlib import Path
import re
import stat
import sys
import zipfile
import zlib

from preview_slots import LIMIT, NAMES, Refused, Slots, binary_kind, regular, require, revision, unique, valid_hash


def checksum(data):
    return hashlib.sha256(data).hexdigest()


def private_paths(data):
    """Conservative byte-level path check, not an all-purpose secrets scanner."""
    needle = re.compile(rb"(?i)(?:[a-z]:[\\/]+users[\\/]+|/(?:home|users)/)[^\\/\0\r\n]{1,128}[\\/]")
    require(not needle.search(data) and not needle.search(data.replace(b"\0", b"")),
            "Build-machine user path detected. Rebuild with source prefix remapping.")
    for root in (Path.home(), Path(__file__).resolve().parents[1]):
        if root.parent == root:
            continue
        for value in {str(root), root.as_posix()}:
            for encoding in ("utf-8", "utf-16le"):
                require(value.encode(encoding) not in data, "Local build directory detected.")


def validate(data, target, version, source, expected):
    require(target in NAMES, "Unsupported target.")
    revision(version)
    require(isinstance(source, str) and re.fullmatch(r"[0-9a-f]{40}", source),
            "Use the full source commit.")
    require(0 < len(data) <= LIMIT and binary_kind(data[:65536]) == target, "Wrong desktop target.")
    require(valid_hash(expected) and hmac.compare_digest(checksum(data), expected), "Binary digest mismatch.")
    private_paths(data)
    return {"schema": 1, "purpose": "unsigned-private-qa", "target": target,
            "version": version, "source": source, "binary": NAMES[target],
            "bytes": len(data), "sha256": expected}


def metadata(record):
    return (json.dumps(record, ensure_ascii=True, sort_keys=True, indent=2) + "\n").encode()


INFO = (
    "LinkMe · 未签名的本机测试件，不是正式安装包。\n"
    "仅供本人在受控设备上验证。未确认来源时不要运行；不要提交私钥或在公开仓库分发。\n"
    "先从可信渠道核对整个压缩包的 SHA-256，再检查里面的文件。自带校验值不能验证身份。\n"
    "可在同一台电脑上打开两次，创建一次性邀请、双方核对，再展示合成测试图。\n"
    "浏览器入口中的真实窗口预览需额外授权。停止展示不会替你清空系统剪贴板历史。\n\n"
    "Unsigned private QA build. Not an installer, release, identity proof or remote-access service.\n"
    "Verify the whole archive against an independently trusted digest before use.\n"
    "Run the same app twice on one computer. Match the confirmation numbers, then show a sample.\n"
    "The optional real-window preview requires separate consent. Stop at any time.\n"
).encode("utf-8")


def encode(data, record, notice):
    require(0 < len(notice) <= 32768, "Unexpected notice size.")
    private_paths(notice)
    output = io.BytesIO()
    with zipfile.ZipFile(output, "w") as z:
        for name, block in [(record["binary"], data), ("manifest.json", metadata(record)),
                            ("README.txt", INFO), ("NOTICE.md", notice)]:
            info = zipfile.ZipInfo(name, (2000, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.compress_type = zipfile.ZIP_DEFLATED
            mode = 0o700 if name == NAMES["linux-x64"] else 0o600
            info.external_attr = (stat.S_IFREG | mode) << 16
            z.writestr(info, block)
    return output.getvalue()


def checked_parts(blob, expected):
    require(isinstance(blob, bytes) and 0 < len(blob) <= LIMIT + 1048576, "Invalid archive size.")
    require(valid_hash(expected) and hmac.compare_digest(checksum(blob), expected),
            "The archive does not match the trusted digest.")
    with zipfile.ZipFile(io.BytesIO(blob)) as z:
        names = z.namelist()
        require(not z.comment and len(names) == 4 and names[0] in NAMES.values()
                and names[1:] == ["manifest.json", "README.txt", "NOTICE.md"],
                "Unexpected, repeated or missing file.")
        for info, limit in zip(z.infolist(), [LIMIT, 2048, 4096, 32768]):
            require(0 < info.file_size <= limit and not info.comment and not info.extra and
                    info.compress_type == zipfile.ZIP_DEFLATED and stat.S_ISREG(info.external_attr >> 16),
                    "Unsupported ZIP entry.")
        record = json.loads(z.read("manifest.json").decode("ascii"), object_pairs_hook=unique)
        require(isinstance(record, dict), "Invalid kit manifest.")
        data = z.read(names[0])
        canonical = validate(data, record.get("target"), record.get("version"),
                             record.get("source"), record.get("sha256"))
        require(canonical["binary"] == names[0] and z.read("manifest.json") == metadata(canonical),
                "Manifest and application do not agree.")
        require(z.read("README.txt") == INFO, "Missing or changed QA instructions.")
        private_paths(z.read("NOTICE.md"))
        return canonical, data


def verify(blob, expected):
    return checked_parts(blob, expected)[0]


def stage_kit(blob, expected, root, target, version, source, binary_hash, replacing):
    """Verify independent release facts before writing only the selected binary."""
    record, data = checked_parts(blob, expected)
    require(record["target"] == target and record["version"] == version and record["source"] == source,
            "Archive does not match the expected platform, version and source.")
    require(valid_hash(binary_hash) and hmac.compare_digest(record["sha256"], binary_hash),
            "Archive does not contain the expected binary.")
    return Slots(root, target).stage_checked_bytes(data, version, binary_hash, source, replacing)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["pack", "verify", "stage"])
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument("--sha256", required=True, help="trusted digest of the input file")
    parser.add_argument("--source", help="full revision of a reviewed build")
    parser.add_argument("--target", choices=sorted(NAMES))
    parser.add_argument("--version")
    parser.add_argument("--output", type=Path, help="fresh ZIP file in an owner-only directory")
    parser.add_argument("--root", type=Path, help="owner-only local preview directory")
    parser.add_argument("--binary-sha256", help="independently trusted application digest")
    previous = parser.add_mutually_exclusive_group()
    previous.add_argument("--first", action="store_true", help="require no selected preview")
    previous.add_argument("--old-sha256", help="trusted digest of the currently selected application")
    options = parser.parse_args()
    try:
        if options.action == "stage":
            require(options.root and not options.output and options.target and options.version
                    and options.source and options.binary_sha256 and (options.first or valid_hash(options.old_sha256)),
                    "Stage requires root, target, version, source, binary digest and --first or --old-sha256.")
        else:
            require(not (options.root or options.binary_sha256 or options.first or options.old_sha256),
                    "Selection arguments are only valid with stage.")
        source = regular(options.input, LIMIT + 1048576)
        with source.open("rb") as stream:
            data = stream.read(LIMIT + 1048577)
        require(0 < len(data) <= LIMIT + 1048576, "Invalid input size.")
        if options.action == "stage":
            path = stage_kit(data, options.sha256, options.root, options.target, options.version,
                             options.source, options.binary_sha256, "first" if options.first else options.old_sha256)
            print(path)
        elif options.action == "verify":
            record = verify(data, options.sha256)
            print("KIT_VERIFIED", record["target"], record["version"], record["source"], record["sha256"])
        else:
            require(options.output and options.output.suffix.lower() == ".zip", "Choose an unused ZIP filename.")
            record = validate(data, options.target, options.version, options.source, options.sha256)
            notice = (Path(__file__).resolve().parents[1] / "NOTICE.md").read_bytes()
            packed = encode(data, record, notice)
            digest = checksum(packed)
            verify(packed, digest)
            # Never overwrite an existing archive. A partial write is invalid
            # until the final reread succeeds and a trusted digest is recorded.
            with options.output.open("xb") as output:
                output.write(packed)
            verify(regular(options.output, LIMIT + 1048576).read_bytes(), digest)
            print("KIT_WRITTEN", digest)
    except (Refused, OSError, RuntimeError, TypeError, ValueError, EOFError, zipfile.BadZipFile, zlib.error) as e:
        print("KIT_REFUSED:", e, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
