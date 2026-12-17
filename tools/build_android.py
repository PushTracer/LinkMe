"""Build the standalone preview with the same Rust session reducer as desktop.

Run on Linux x86_64 with Python 3.8+, a recent Rust toolchain, JDK 17, Gradle
8.9, Android SDK 35 / Build Tools 35.0.0 and NDK 26.3.11579264 installed.
This script neither installs software nor touches a connected Android device.
"""
import argparse
import os
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ANDROID = ROOT / "apps" / "android"
APP = ANDROID / "attended"
TARGETS = {"arm64-v8a": "aarch64-linux-android", "x86_64": "x86_64-linux-android"}
LIB = "liblinkme_session.so"


def identity(apk, tools, env):
    """Use only public package metadata; do not open key files or print digests."""
    signer = subprocess.check_output([str(tools / "apksigner"), "verify", "--print-certs",
                                      str(apk)], env=env).decode()
    certs = sorted(re.findall(r"^Signer #\d+ certificate SHA-256 digest: ([0-9a-fA-F]{64})$",
                              signer, re.MULTILINE))
    meta = subprocess.check_output([str(tools / "aapt"), "dump", "badging", str(apk)], env=env).decode()
    package = re.search(r"^package: name='([^']+)' versionCode='(\d+)'", meta)
    if not package or not certs or package[1] != "com.linkme.attended":
        raise SystemExit("Missing or unexpected preview package identity.")
    return certs, int(package[2])


def verify_library(archive, abi):
    expected_jni = "lib/" + abi + "/" + LIB
    entries = [f for f in archive.namelist() if f.endswith("/" + LIB)]
    if entries != [expected_jni] or not 0 < archive.getinfo(expected_jni).file_size <= 16 * 1024 * 1024:
        raise SystemExit("Expected one bounded LinkMe JNI library of the selected ABI.")
    lib = archive.read(expected_jni)
    machine = {"arm64-v8a": 183, "x86_64": 62}[abi]
    if (len(lib) < 64 or lib[:6] != b"\x7fELF\x02\x01"
            or int.from_bytes(lib[18:20], "little") != machine):
        raise SystemExit("The native payload has the wrong architecture.")
    for fn in ("open", "update", "dispose", "step"):
        if ("Java_com_linkme_attended_Gate_" + fn).encode() not in lib:
            raise SystemExit("Missing JNI entry point.")
    return lib


def check_permissions(permissions):
    requested = set(re.findall(r"uses-permission(?:-sdk-\d+)?: name='([^']+)'", permissions))
    allowed = {"com.linkme.attended.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION"}
    if "package: com.linkme.attended" not in permissions or requested - allowed or "android.permission." in permissions:
        raise SystemExit("Unexpected package or Android system permission in preview.")
    for line in permissions.splitlines():
        if "uses-permission" in line and not re.fullmatch(r"uses-permission(?:-sdk-\d+)?: name='[^']+'", line.strip()):
            raise SystemExit("Unexpected permission metadata.")


def compare_versions(earlier, current):
    if not earlier[0] or earlier[0] != current[0] or earlier[1] >= current[1]:
        raise SystemExit("Preview is not an in-place update: signer or version mismatch.")


def build():
    parser = argparse.ArgumentParser(description="Build and verify LinkMe Android preview")
    parser.add_argument("--offline", action="store_true", help="require cached crates and Maven dependencies")
    parser.add_argument("--cn-mirror", action="store_true", help="opt into the public Maven mirror in settings.gradle.kts")
    parser.add_argument("--gradle", default="gradle")
    parser.add_argument("--abi", choices=sorted(TARGETS), default="arm64-v8a", help="x86_64 is for emulator tests")
    parser.add_argument("--previous-apk", type=Path, help="compare package, signer and increasing version code")
    opt = parser.parse_args()
    triple = TARGETS[opt.abi]
    if not sys.platform.startswith("linux"):
        raise SystemExit("This helper currently supports Linux x86_64 build hosts.")
    home = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    if not home:
        raise SystemExit("Set ANDROID_HOME to an Android SDK directory.")
    sdk = Path(home).resolve()
    tools = sdk / "build-tools" / "35.0.0"
    ndk = Path(os.environ.get("ANDROID_NDK_HOME", sdk / "ndk" / "26.3.11579264"))
    compiler = ndk / "toolchains" / "llvm" / "prebuilt" / "linux-x86_64" / "bin" / (triple + "29-clang")
    if not compiler.is_file() or not (tools / "aapt").is_file():
        raise SystemExit("Install the required Android NDK and SDK Build Tools first.")
    env = dict(os.environ)
    env.pop("ANDROID_PREFS_ROOT", None)
    env["ANDROID_HOME"] = str(sdk)
    env["ANDROID_SDK_ROOT"] = str(sdk)
    env["CARGO_TARGET_" + triple.upper().replace("-", "_") + "_LINKER"] = str(compiler)
    target = ROOT / "target" / "android"
    target.mkdir(parents=True, exist_ok=True)
    profile = Path(env.get("LINKME_PREVIEW_HOME", target / "debug-profile")).resolve()
    profile.mkdir(exist_ok=True, parents=True, mode=0o700)
    env["ANDROID_USER_HOME"] = str(profile)
    env["CARGO_TARGET_DIR"] = str(target)
    apk = APP / "build" / "outputs" / "apk" / "debug" / "attended-debug.apk"
    if opt.previous_apk:
        prior = opt.previous_apk.resolve()
        if prior == apk.resolve() or (apk.exists() and prior.samefile(apk)):
            raise SystemExit("Save a separate, verified prior APK outside the build output first.")
        earlier = identity(prior, tools, env)
        with zipfile.ZipFile(prior) as archive:
            verify_library(archive, opt.abi)
    offline = ["--offline"] if opt.offline else []
    mirrors = ["-PuseCnMirror=true"] if opt.cn_mirror else []
    subprocess.run(["cargo", "build", "--locked", "--release", "-p", "linkme-session",
                    "--target", triple, *offline], cwd=ROOT, env=env, check=True)
    jni = APP / "src" / "main" / "jniLibs" / opt.abi
    jni.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(target / triple / "release" / LIB, jni / LIB)
    subprocess.run([opt.gradle, "--no-daemon", "--max-workers=3", "--console=plain",
                    *offline, *mirrors, "-PlinkmeAbi=" + opt.abi, ":attended:assembleDebug"], cwd=ANDROID, env=env, check=True)
    current = identity(apk, tools, env)
    if opt.previous_apk:
        compare_versions(earlier, current)
    permissions = subprocess.check_output([str(tools / "aapt"), "dump", "permissions", str(apk)], env=env).decode()
    check_permissions(permissions)
    with zipfile.ZipFile(apk) as archive:
        if archive.testzip():
            raise SystemExit("Corrupt archive.")
        if verify_library(archive, opt.abi) != (target / triple / "release" / LIB).read_bytes():
            raise SystemExit("Packaged JNI library does not match this build.")
    if opt.previous_apk:
        print("PREVIEW_IDENTITY_OK", earlier[1], current[1])
    print("PREVIEW_APK_OK", opt.abi, apk.relative_to(ROOT))


if __name__ == "__main__":
    build()
