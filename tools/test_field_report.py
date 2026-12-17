"""Fictional, in-memory records only. Not measurements from a real service."""
import json
from pathlib import Path
import subprocess
import sys
import unittest

from field_report import MAX_BYTES, summarize


def trial(**change):
    base = dict(scope="loopback", sender="linux", viewer="linux", path="quic",
                source="synthetic", ip="v4", region="none", access="none", carrier="none",
                goal="share", stage="finished", confirmed=True, cleared=True,
                frames=2, connect_ms=20, first_ms=30, safety="clear")
    return dict(base, **change)


def sample(*rows):
    return json.dumps({"schema": 1, "planned": len(rows),
                       "attempts": [dict(row, attempt=i) for i, row in enumerate(rows, 1)]}).encode()


def command(raw):
    return subprocess.run([sys.executable, str(Path(__file__).with_name("field_report.py"))],
                          input=raw, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=10)


class FieldReport(unittest.TestCase):
    def test_mixed_denominator_includes_each_failure(self):
        miss = trial(stage="connect_failed", confirmed=False, connect_ms=None, frames=0,
                     first_ms=None, safety="unchecked", cleared=None)
        other = trial(stage="no_picture", frames=0, first_ms=None)
        summary = summarize(sample(trial(), miss, other, trial(stage="dropped")))
        self.assertEqual(3, summary["outcomes_not_verified"])
        group, = summary["groups"]
        self.assertEqual(4, group["attempts"])
        self.assertEqual(1, group["expected_outcomes"])
        self.assertEqual(2, group["with_frames"])
        self.assertEqual(3, group["connect_ms"]["samples"])
        self.assertEqual(2, group["first_ms"]["samples"])
        self.assertEqual(1, group["safety_unchecked"])
        self.assertEqual(1, group["cleanup_unverified"])
        self.assertEqual(4, command(sample(miss)).returncode)

    def test_real_zero_is_not_unknown_and_rank_is_nearest(self):
        group, = summarize(sample(trial(connect_ms=0, first_ms=None)))["groups"]
        self.assertEqual({"samples": 1, "p50": 0, "p95": 0}, group["connect_ms"])
        self.assertEqual({"samples": 0, "p50": None, "p95": None}, group["first_ms"])
        group, = summarize(sample(*(trial(first_ms=i) for i in range(1, 21))))["groups"]
        self.assertEqual({"samples": 20, "p50": 10, "p95": 19}, group["first_ms"])

    def test_scopes_protocols_and_hypothetical_carriers_are_not_mixed(self):
        local = trial()
        lab = trial(scope="emulator", sender="android_phone", viewer="android_phone",
                    ip="none", path="offline", connect_ms=None)
        lan = dict(local, scope="lan", viewer="windows")
        field = dict(lan, scope="cn_field", region="north", access="mobile", carrier="other")
        variations = [dict(field, **props) for props in [
            dict(carrier="telecom"), dict(access="home"), dict(region="east"),
            dict(ip="v6"), dict(source="tab"), dict(path="rtc_relay"), dict(path="rtc_unknown"),
            dict(sender="windows", viewer="linux")]]
        rows = [local, lab, lan, field] + variations
        out = summarize(sample(*rows))
        self.assertEqual(len(rows), len(out["groups"]))
        self.assertEqual("self_report_only", out["scope"])
        self.assertNotIn("success_rate", out)

    def test_negative_control_is_not_a_share_success(self):
        reject = trial(goal="decline", stage="declined", frames=0, first_ms=None, confirmed=False)
        out = summarize(sample(trial(), reject))
        self.assertEqual(2, len(out["groups"]))
        self.assertEqual(0, command(sample(reject)).returncode)
        self.assertEqual(4, command(sample(dict(reject, goal="share"))).returncode)
        self.assertEqual(3, command(sample(dict(reject, frames=1))).returncode)

    def test_unconfirmed_picture_after_stop_or_leak_is_a_hard_blocker(self):
        bad = [trial(confirmed=False), trial(cleared=False), trial(goal="decline")]
        bad += [trial(safety=k) for k in ["after_stop", "unexpected_input", "unapproved", "disclosure"]]
        batch = sample(trial(), *bad)
        out = summarize(batch)
        self.assertEqual(len(bad), out["safety_blockers"])
        self.assertEqual(3, command(batch).returncode)

    def test_unknown_reviews_or_cleanup_do_not_count_as_verified(self):
        out = summarize(sample(trial(cleared=None), trial(safety="unchecked")))
        self.assertEqual(2, out["outcomes_not_verified"])
        self.assertEqual(0, out["safety_blockers"])

    def test_no_free_text_or_duplicate_keys_even_on_later_rows(self):
        marker = b"private.example.invalid"
        invalid = [sample(trial(), trial(note=marker.decode())),
                   sample(trial(carrier=marker.decode())),
                   sample(trial()).replace(b'"attempt": 1', b'"attempt": 1,"attempt": 1'),
                   b'{"schema":1,"schema":1,"planned":0,"attempts":[]}']
        for data in invalid:
            proc = command(data)
            self.assertEqual(2, proc.returncode)
            self.assertEqual(b"", proc.stdout)
            self.assertNotIn(marker, proc.stderr)
            self.assertNotIn(b"Traceback", proc.stderr)

    def test_missing_duplicate_and_out_of_order_trials(self):
        base = sample(trial(), trial())
        for raw in [sample(), base.replace(b'"planned": 2', b'"planned": 3'),
                    base.replace(b'"attempt": 2', b'"attempt": 1'),
                    base.replace(b'"attempt": 1', b'"attempt": 3')]:
            with self.assertRaises(ValueError):
                summarize(raw)

    def test_out_of_range_inconsistent_or_unbounded_data(self):
        misses = [dict(note="x"), dict(stage="finished", frames=0), dict(frames=-1),
                  dict(frames=1_000_001), dict(first_ms=1.5), dict(first_ms=True),
                  dict(first_ms=float("nan")), dict(first_ms=3600001), dict(confirmed=1),
                  dict(ip="none"), dict(viewer="windows"), dict(scope="cn_field"),
                  dict(scope="emulator"), dict(scope="lan", path="rtc_relay"),
                  dict(stage="no_picture"), dict(stage="source_failed", frames=0, first_ms=None, confirmed=False)]
        for override in misses:
            with self.subTest(keys=list(override)), self.assertRaises(ValueError):
                summarize(sample(trial(**override)))
        for raw in [b"", b" " * (MAX_BYTES+1), b"null", b"\xff", b"{" + b"9"*4000 + b"}"]:
            with self.assertRaises(ValueError):
                summarize(raw)


if __name__ == "__main__":
    unittest.main()
