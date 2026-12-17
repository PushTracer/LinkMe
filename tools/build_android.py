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
TARGET = "aarch64-linux-android"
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


def build():
    parser = argparse.ArgumentParser(description="Build and verify LinkMe Android preview")
    parser.add_argument("--offline", action="store_true", help="require cached crates and Maven dependencies")
    parser.add_argument("--cn-mirror", action="store_true", help="opt into the public Maven mirror in settings.gradle.kts")
    parser.add_argument("--gradle", default="gradle")
    parser.add_argument("--previous-apk", type=Path, help="compare package, signer and increasing version code")
    opt = parser.parse_args()
    if not sys.platform.startswith("linux"):
        raise SystemExit("This helper currently supports Linux x86_64 build hosts.")
    home = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    if not home:
        raise SystemExit("Set ANDROID_HOME to an Android SDK directory.")
    sdk = Path(home).resolve()
    tools = sdk / "build-tools" / "35.0.0"
    ndk = Path(os.environ.get("ANDROID_NDK_HOME", sdk / "ndk" / "26.3.11579264"))
    compiler = ndk / "toolchains" / "llvm" / "prebuilt" / "linux-x86_64" / "bin" / "aarch64-linux-android29-clang"
    if not compiler.is_file() or not (tools / "aapt").is_file():
        raise SystemExit("Install the required Android NDK and SDK Build Tools first.")
    env = dict(os.environ)
    env.pop("ANDROID_PREFS_ROOT", None)
    env["ANDROID_HOME"] = str(sdk)
    env["ANDROID_SDK_ROOT"] = str(sdk)
    env["CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"] = str(compiler)
    target = ROOT / "target" / "android"
    target.mkdir(parents=True, exist_ok=True)
    profile = Path(env.get("LINKME_PREVIEW_HOME", target / "debug-profile")).resolve()
    profile.mkdir(exist_ok=True, parents=True, mode=0o700)
    env["ANDROID_USER_HOME"] = str(profile)
    env["CARGO_TARGET_DIR"] = str(target)
    offline = ["--offline"] if opt.offline else []
    mirrors = ["-PuseCnMirror=true"] if opt.cn_mirror else []
    subprocess.run(["cargo", "build", "--locked", "--release", "-p", "linkme-session",
                    "--target", TARGET, *offline], cwd=ROOT, env=env, check=True)
    jni = APP / "src" / "main" / "jniLibs" / "arm64-v8a"
    jni.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(target / TARGET / "release" / LIB, jni / LIB)
    subprocess.run([opt.gradle, "--no-daemon", "--max-workers=3", "--console=plain",
                    *offline, *mirrors, ":attended:assembleDebug"], cwd=ANDROID, env=env, check=True)
    apk = APP / "build" / "outputs" / "apk" / "debug" / "attended-debug.apk"
    certs, version = identity(apk, tools, env)
    if opt.previous_apk:
        earlier_certs, earlier_version = identity(opt.previous_apk.resolve(), tools, env)
        if earlier_certs != certs or earlier_version >= version:
            raise SystemExit("Preview is not an in-place update: signer or version mismatch.")
        print("PREVIEW_IDENTITY_OK", earlier_version, version)
    permissions = subprocess.check_output([str(tools / "aapt"), "dump", "permissions", str(apk)], env=env).decode()
    requested = set(re.findall(r"uses-permission(?:-sdk-\d+)?: name='([^']+)'", permissions))
    allowed = {"com.linkme.attended.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION"}
    if "package: com.linkme.attended" not in permissions or requested - allowed or "android.permission." in permissions:
        raise SystemExit("Unexpected package or Android system permission in preview.")
    with zipfile.ZipFile(apk) as archive:
        if archive.testzip() or "lib/arm64-v8a/" + LIB not in archive.namelist():
            raise SystemExit("Corrupt archive or missing session library.")
        lib = archive.read("lib/arm64-v8a/" + LIB)
        if lib != (target / TARGET / "release" / LIB).read_bytes():
            raise SystemExit("Packaged JNI library does not match this build.")
        for fn in ("open", "update", "dispose", "step"):
            if ("Java_com_linkme_attended_Gate_" + fn).encode() not in lib:
                raise SystemExit("Missing JNI entry point.")
    print("PREVIEW_APK_OK", apk.relative_to(ROOT))


if __name__ == "__main__":
    build()
