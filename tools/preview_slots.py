"""Explicit, offline preview slots. No network, execution or system installation.

The caller must obtain a trusted SHA-256 outside the candidate file. This is
not signature validation or a production updater. Use an owner-only directory.
"""
import argparse
import contextlib
import errno
import hashlib
import hmac
import json
import os
from pathlib import Path
import re
import stat
import sys
import tempfile

LIMIT = 128 * 1024 * 1024
NAMES = {"windows-x64": "LinkMe.exe", "linux-x64": "LinkMe"}


class Refused(ValueError):
    pass


def require(ok, reason):
    if not ok:
        raise Refused(reason)


def valid_hash(value):
    return isinstance(value, str) and bool(re.fullmatch(r"[0-9a-f]{64}", value))


def revision(version):
    require(isinstance(version, str), "Version must be a string.")
    match = re.fullmatch(r"([1-9][0-9]{0,3})\.(0|[1-9][0-9]{0,3})\.(0|[1-9][0-9]{0,3})-alpha\.([1-9][0-9]{0,5})", version)
    require(match, "Expected a preview version such as 2.0.0-alpha.3.")
    return tuple(map(int, match.groups()))


def path_at(value):
    item = Path(os.path.abspath(str(value)))
    require(item.resolve() == item and not item.is_symlink(), "Links are not allowed in a preview path.")
    return item


def regular(value, limit=LIMIT):
    item = path_at(value)
    info = item.stat()
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and 0 < info.st_size <= limit,
            "Expected a bounded regular file, not a link or special file.")
    return item


def binary_kind(head):
    if head[:6] == b"\x7fELF\x02\x01" and head[18:20] == b"\x3e\x00":
        return "linux-x64"
    if head[:2] == b"MZ" and len(head) >= 64:
        offset = int.from_bytes(head[60:64], "little")
        if 64 <= offset <= len(head) - 6 and head[offset:offset + 6] == b"PE\0\0\x64\x86":
            return "windows-x64"
    raise Refused("Expected an x64 desktop executable.")


def inspect_file(path, expected, target, writer=None):
    require(valid_hash(expected), "Provide a trusted lowercase SHA-256.")
    require(target in NAMES, "Unsupported preview platform.")
    source = regular(path)
    size = 0
    digest = hashlib.sha256()
    with source.open("rb") as stream:
        require(binary_kind(stream.read(65536)) == target, "Wrong platform.")
        stream.seek(0)
        while True:
            data = stream.read(1 << 20)
            if not data:
                break
            size += len(data)
            require(size <= LIMIT, "Candidate grew during verification.")
            digest.update(data)
            if writer is not None:
                writer.write(data)
    require(hmac.compare_digest(digest.hexdigest(), expected), "Digest mismatch. Selection unchanged.")
    return size


def checked_slot(value):
    require(isinstance(value, dict) and set(value) == {"version", "sha256", "source", "size"},
            "Invalid slot metadata.")
    revision(value["version"])
    require(isinstance(value["source"], str) and re.fullmatch("[0-9a-f]{40}", value["source"]),
            "Expected the full public source commit.")
    require(valid_hash(value["sha256"]), "Invalid slot identifier.")
    require(type(value["size"]) is int and 0 < value["size"] <= LIMIT, "Invalid slot size.")
    return value


def unique(pairs):
    data = dict(pairs)
    require(len(data) == len(pairs), "Duplicate metadata key.")
    return data


def fsync_directory(folder):
    if os.name != "posix":
        return
    fd = os.open(str(folder), os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


@contextlib.contextmanager
def writer_lease(root):
    """Serialize cooperating writers and recognize only our own intact marker.

    The permanent file is never unlinked as a way to break contention. Closing
    the handle releases the kernel lock, including on a process exit. A fresh
    random identity binds a leftover compatibility marker to this directory.
    """
    lock = path_at(root / ".preview-writer-v2")
    try:
        fd = os.open(str(lock), os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    except FileExistsError:
        pass
    else:
        with os.fdopen(fd, "wb") as init:
            init.write(os.urandom(16))
            init.flush()
            os.fsync(init.fileno())
        fsync_directory(root)

    with regular(lock, 16).open("r+b", buffering=0) as handle:
        info = os.fstat(handle.fileno())
        require(info.st_size == 16 and info.st_nlink == 1 and stat.S_ISREG(info.st_mode),
                "Invalid portable writer identity.")
        if os.name == "posix":
            require(info.st_uid == os.getuid() and info.st_mode & 0o022 == 0,
                    "Use an owner-controlled lock.")
        try:
            if os.name == "nt":
                import msvcrt
                msvcrt.locking(handle.fileno(), msvcrt.LK_NBLCK, 1)
            elif os.name == "posix":
                import fcntl
                fcntl.flock(handle.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
            else:
                raise Refused("Writer locking is not supported here.")
        except OSError as error:
            if error.errno in (errno.EACCES, errno.EAGAIN, errno.EDEADLK):
                raise FileExistsError("Another preview writer is active.") from None
            raise
        try:
            require(os.path.samestat(info, regular(lock, 16).stat()), "Writer identity changed.")
            # Byte zero is reserved for the Windows file lock. Do not depend
            # on being able to read a locked byte, even via our own handle.
            handle.seek(1)
            ident = handle.read(16)
            require(len(ident) == 15, "Incomplete writer identity.")
            yield b"LinkMe portable selection v2\n" + ident
        finally:
            if os.name == "nt":
                handle.seek(0)
                msvcrt.locking(handle.fileno(), msvcrt.LK_UNLCK, 1)
            else:
                fcntl.flock(handle.fileno(), fcntl.LOCK_UN)


@contextlib.contextmanager
def exclusive_selection(root):
    with writer_lease(root) as signature:
        # Keep older tools from entering while a new writer owns the store.
        guard = path_at(root / ".switch-in-progress")
        try:
            fd = os.open(str(guard), os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
        except FileExistsError:
            # A known marker with the kernel lease available means an earlier
            # process ended without running its cleanup. Never infer from age.
            require(regular(guard, len(signature)).read_bytes() == signature,
                    "Legacy, partial or unknown switch marker. Use a new store.")
        else:
            with os.fdopen(fd, "wb") as handle:
                handle.write(signature)
                handle.flush()
                os.fsync(handle.fileno())
        owner = regular(guard, len(signature)).stat()
        require(guard.read_bytes() == signature, "Bad switch marker.")
        try:
            yield
        finally:
            require(os.path.samestat(owner, regular(guard, len(signature)).stat())
                    and guard.read_bytes() == signature, "Switch marker changed; not removing it.")
            guard.unlink()


class Slots:
    def __init__(self, root, target):
        require(target in NAMES, "Unsupported platform.")
        self.root = path_at(root)
        require(self.root.parent != self.root, "Use a dedicated non-root directory.")
        self.target = target
        self.state = self.root / "selection.json"

    def load(self):
        require(not self.state.is_symlink(), "Linked state rejected.")
        if not self.state.exists():
            return None, None
        data = json.loads(regular(self.state, 4096).read_text(encoding="utf-8"), object_pairs_hook=unique)
        require(isinstance(data, dict) and set(data) == {"schema", "target", "current", "previous"}
                and type(data["schema"]) is int and data["schema"] == 1
                and data["target"] == self.target, "Unexpected state or platform.")
        current = checked_slot(data["current"])
        previous = checked_slot(data["previous"]) if data["previous"] is not None else None
        require(not previous or (revision(previous["version"]) < revision(current["version"])
                and previous["sha256"] != current["sha256"]), "Invalid rollback order.")
        return current, previous

    @contextlib.contextmanager
    def locked(self):
        self.root.mkdir(mode=0o700, parents=True, exist_ok=True)
        require(path_at(self.root).is_dir(), "Invalid root.")
        if os.name == "posix":
            require(self.root.stat().st_uid == os.getuid() and self.root.stat().st_mode & 0o022 == 0,
                    "Use an owner-controlled directory.")
        with exclusive_selection(self.root):
            yield

    def location(self, slot):
        return path_at(self.root / checked_slot(slot)["sha256"] / NAMES[self.target])

    def verify(self, slot, expected):
        require(slot is not None, "No such preview slot.")
        require(valid_hash(expected) and hmac.compare_digest(slot["sha256"], expected),
                "The expected digest does not match this slot.")
        path = self.location(slot)
        size = inspect_file(path, expected, self.target)
        require(slot["size"] == size, "Stored size mismatch.")
        return path

    def save(self, current, previous):
        payload = json.dumps({"schema": 1, "target": self.target,
                              "current": current, "previous": previous}, sort_keys=True).encode() + b"\n"
        with tempfile.NamedTemporaryFile(dir=str(self.root), delete=False) as stream:
            temp = Path(stream.name)
            stream.write(payload)
            stream.flush()
            os.fsync(stream.fileno())
        try:
            os.replace(str(temp), str(self.state))
            fsync_directory(self.root)
        finally:
            if temp.exists():
                temp.unlink()

    def stage(self, candidate, version, expected, source):
        revision(version)
        size = inspect_file(candidate, expected, self.target)
        return self._place(size, version, expected, source,
                           lambda stream: inspect_file(candidate, expected, self.target, stream))

    def stage_checked_bytes(self, data, version, expected, source, replacing):
        """Stage exactly the reviewed bytes, not a path extracted from an archive.

        replacing is either 'first' or the trusted digest of the current file.
        The comparison happens under the same lock as the selection change.
        """
        require(isinstance(data, bytes) and 0 < len(data) <= LIMIT, "Invalid preview size.")
        require(binary_kind(data[:65536]) == self.target, "Wrong platform.")
        require(valid_hash(expected) and hmac.compare_digest(hashlib.sha256(data).hexdigest(), expected),
                "Invalid candidate digest.")
        require(replacing == "first" or valid_hash(replacing), "Specify first use or the prior digest.")
        return self._place(len(data), version, expected, source, lambda stream: stream.write(data), replacing)

    def _place(self, size, version, expected, source, write_candidate, replacing=None):
        slot = checked_slot({"version": version, "sha256": expected, "source": source, "size": size})
        with self.locked():
            current, _ = self.load()
            if replacing is not None:
                require((current is None and replacing == "first") or
                        (current is not None and hmac.compare_digest(replacing, current["sha256"])),
                        "Current selection changed. Verify it again.")
            if current:
                self.verify(current, current["sha256"])
                require(revision(version) > revision(current["version"]), "Refusing a downgrade or replay.")
                require(expected != current["sha256"], "Refusing a relabeled duplicate.")
            out = self.location(slot)
            out.parent.mkdir(mode=0o700, exist_ok=True)
            if not out.exists():
                with tempfile.NamedTemporaryFile(dir=str(out.parent), delete=False) as stream:
                    temp = Path(stream.name)
                try:
                    with temp.open("wb") as stream:
                        require(write_candidate(stream) == size, "Incomplete preview write.")
                        if os.name == "posix":
                            os.fchmod(stream.fileno(), 0o700)
                        stream.flush()
                        os.fsync(stream.fileno())
                    require(not out.exists() and not out.is_symlink(), "Slot changed during copy.")
                    os.replace(str(temp), str(out))
                    fsync_directory(out.parent)
                finally:
                    if temp.exists():
                        temp.unlink()
            self.verify(slot, expected)
            self.save(slot, current)
            return out

    def rollback(self, expected):
        with self.locked():
            _, previous = self.load()
            path = self.verify(previous, expected)
            # Do not nominate a potentially broken newer version as a fallback.
            self.save(previous, None)
            return path

    def current(self, expected):
        return self.verify(self.load()[0], expected)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["stage", "current", "rollback"])
    parser.add_argument("--root", required=True, type=Path)
    parser.add_argument("--target", required=True, choices=sorted(NAMES))
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--candidate", type=Path)
    parser.add_argument("--version")
    parser.add_argument("--source")
    args = parser.parse_args()
    try:
        slots = Slots(args.root, args.target)
        if args.action == "stage":
            require(args.candidate and args.version and args.source,
                    "Staging requires --candidate, --version and --source.")
            result = slots.stage(args.candidate, args.version, args.sha256, args.source)
        elif args.action == "rollback":
            result = slots.rollback(args.sha256)
        else:
            result = slots.current(args.sha256)
        print(result)
    except (Refused, OSError, ValueError, UnicodeError, RuntimeError) as problem:
        print("PREVIEW_REFUSED:", problem, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
