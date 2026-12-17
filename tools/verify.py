"""Reproduce local package checks. No remote connections or real screen access."""
import argparse
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--jni", action="store_true", help="also test the bridge on the local JVM (JDK 17)")
    options = parser.parse_args()
    net = ["--offline"] if options.offline else []
    env = dict(os.environ)
    out = ROOT / "target" / "verify"
    out.mkdir(exist_ok=True, parents=True)
    env["CARGO_TARGET_DIR"] = str(out)

    def run(*args):
        subprocess.run(list(args), cwd=ROOT, env=env, check=True)

    run(sys.executable, "tools/test_preview_slots.py")
    run(sys.executable, "tools/test_preview_recovery.py")
    run(sys.executable, "tools/test_android_package.py")
    run(sys.executable, "tools/test_private_kit.py")
    run(sys.executable, "tools/test_kit_selection.py")
    run(sys.executable, "tools/test_field_report.py")
    run(sys.executable, "tools/test_build_materials.py")
    run("cargo", "fmt", "--all", "--check")
    run("cargo", "clippy", "--locked", *net, "--all-targets", "--all-features", "--", "-D", "warnings")
    run("cargo", "test", "--locked", *net)
    run("cargo", "run", "--locked", *net, "-p", "linkme-attended", "--", "--self-check")
    run("cargo", "run", "--locked", *net, "-p", "linkme-attended", "--", "--pair-check")
    if options.jni:
        if not sys.platform.startswith("linux"):
            raise SystemExit("--jni expects Linux and a JDK.")
        run("cargo", "build", "--locked", *net, "-p", "linkme-session", "--features", "jni-check")
        run("javac", "-d", str(out),
            "apps/android/attended/src/main/java/com/linkme/attended/Gate.java",
            "apps/android/attended/src/main/java/com/linkme/attended/ChartMark.java",
            "test-v2/SessionChecks.java")
        run("java", "-cp", str(out), "com.linkme.attended.SessionChecks", str(out / "debug" / "liblinkme_session.so"))
    print("LINKME_CHECK_OK")


if __name__ == "__main__":
    main()
