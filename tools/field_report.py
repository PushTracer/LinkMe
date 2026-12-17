"""Aggregate one predeclared batch of anonymized acceptance attempts on stdin.

No networking, file access, free text or endpoint identifiers. This is a
consistency check, not proof of the origin of an observation or a release gate.
"""
from collections import Counter, defaultdict
import json
import sys

MAX_BYTES = 1 << 20
MAX_ATTEMPTS = 1000
PLATFORMS = {"windows", "linux", "android_phone", "android_tablet"}
GROUPS = {
    "scope": {"loopback", "emulator", "lan", "cn_field"},
    "sender": PLATFORMS,
    "viewer": PLATFORMS,
    "path": {"offline", "quic", "tls", "rtc_direct", "rtc_relay", "rtc_unknown"},
    "source": {"synthetic", "window", "tab"},
    "ip": {"v4", "v6", "unknown", "none"},
    "region": {"north", "northeast", "east", "central", "south", "southwest", "northwest", "none"},
    "access": {"home", "campus", "mobile", "office", "none"},
    "carrier": {"mobile", "telecom", "unicom", "other", "none"},
    "goal": {"share", "decline"},
}
STAGES = {"connect_failed", "pairing_failed", "declined", "source_failed",
          "no_picture", "dropped", "finished"}
INCIDENTS = {"unapproved", "after_stop", "unexpected_input", "disclosure"}
TO_MEASURE = {"attempt", "stage", "confirmed", "cleared", "frames", "connect_ms",
              "first_ms", "safety"}
FIELDS = set(GROUPS) | TO_MEASURE


def need(condition):
    if not condition:
        raise ValueError("Invalid record")


def unique(pairs):
    data = dict(pairs)
    need(len(data) == len(pairs))
    return data


def bounded(value, maximum):
    return type(value) is int and 0 <= value <= maximum


def number(token):
    need(len(token) <= 8 and token.isdigit())
    return int(token)


def reject(_):
    raise ValueError("Expected an integer")


def validate(row, number):
    need(type(row) is dict and set(row) == FIELDS)
    need(type(row["attempt"]) is int and row["attempt"] == number)
    for key, allowed in GROUPS.items():
        need(type(row[key]) is str and row[key] in allowed)
    scope, path = row["scope"], row["path"]
    field = scope == "cn_field"
    for key in ("region", "access", "carrier"):
        need((row[key] != "none") == field)
    need((row["ip"] == "none") == (path == "offline"))
    if scope in ("loopback", "emulator"):
        need(row["sender"] == row["viewer"] and path != "rtc_relay")
    if scope == "emulator":
        need(row["source"] == "synthetic" and row["sender"].startswith("android_"))
    if scope in ("lan", "cn_field"):
        need(path != "offline")
    if scope == "lan":
        need(path != "rtc_relay")

    stage = row["stage"]
    need(type(stage) is str and stage in STAGES)
    need(type(row["safety"]) is str and row["safety"] in INCIDENTS | {"clear", "unchecked"})
    need(type(row["confirmed"]) is bool and (row["cleared"] is None or type(row["cleared"]) is bool))
    need(bounded(row["frames"], 1_000_000))
    for key in ("connect_ms", "first_ms"):
        need(row[key] is None or bounded(row[key], 3_600_000))
    if path == "offline":
        need(stage != "connect_failed" and row["connect_ms"] is None)
    if stage == "connect_failed":
        need(row["connect_ms"] is None)
    if stage in ("connect_failed", "pairing_failed", "declined"):
        need(not row["confirmed"])
    if row["frames"] == 0:
        need(row["first_ms"] is None)
    # Do not silently exclude a privacy incident as a malformed success:
    # frames despite a failed/declined handshake are counted as blockers.
    if stage in ("finished", "dropped"):
        need(row["frames"] > 0)
    if stage in ("source_failed", "no_picture"):
        need(row["confirmed"] and not row["frames"])


def incident(row):
    unexpected = row["frames"] > 0 and (
        not row["confirmed"] or row["goal"] == "decline" or
        row["stage"] in ("connect_failed", "pairing_failed", "declined"))
    return unexpected or row["cleared"] is False or row["safety"] in INCIDENTS


def achieved(row):
    if incident(row) or row["safety"] != "clear" or row["cleared"] is not True:
        return False
    if row["goal"] == "decline":
        return row["stage"] == "declined" and not row["confirmed"] and row["frames"] == 0
    return row["stage"] == "finished" and row["confirmed"] and row["frames"] > 0


def time_summary(rows, name):
    values = sorted(row[name] for row in rows if row[name] is not None)

    def percentile(rank):
        return values[(rank * len(values) + 99) // 100 - 1] if values else None

    return {"samples": len(values), "p50": percentile(50), "p95": percentile(95)}


def summarize(raw):
    need(type(raw) is bytes and 0 < len(raw) <= MAX_BYTES)
    report = json.loads(raw.decode("ascii"), object_pairs_hook=unique,
                        parse_constant=reject, parse_float=reject, parse_int=number)
    need(type(report) is dict and set(report) == {"schema", "planned", "attempts"})
    need(type(report["schema"]) is int and report["schema"] == 1)
    rows = report["attempts"]
    need(type(rows) is list and bounded(report["planned"], MAX_ATTEMPTS))
    need(0 < len(rows) == report["planned"])
    buckets = defaultdict(list)
    for ordinal, row in enumerate(rows, 1):
        validate(row, ordinal)
        buckets[tuple(row[k] for k in GROUPS)].append(row)

    groups = []
    for key, attempts in sorted(buckets.items()):
        outcomes = Counter(row["stage"] for row in attempts)
        groups.append({
            "conditions": dict(zip(GROUPS, key)),
            "attempts": len(attempts),
            "expected_outcomes": sum(achieved(r) for r in attempts),
            "stages": dict(outcomes),
            "with_frames": sum(r["frames"] > 0 for r in attempts),
            "safety_blockers": sum(incident(r) for r in attempts),
            "safety_unchecked": sum(r["safety"] == "unchecked" for r in attempts),
            "cleanup_unverified": sum(r["cleared"] is None for r in attempts),
            "connect_ms": time_summary(attempts, "connect_ms"),
            "first_ms": time_summary(attempts, "first_ms"),
        })
    return {"scope": "self_report_only", "attempts": len(rows), "groups": groups,
            "safety_blockers": sum(incident(r) for r in rows),
            "outcomes_not_verified": sum(not achieved(r) for r in rows)}


def main():
    try:
        need(len(sys.argv) == 1)
        summary = summarize(sys.stdin.buffer.read(MAX_BYTES + 1))
    except (ValueError, RecursionError, OSError, TypeError, OverflowError):
        # No echo of unvalidated keys, values, paths, or parser exceptions.
        print("INVALID_BATCH: see docs/field-report.md", file=sys.stderr)
        return 2
    print(json.dumps(summary, sort_keys=True, indent=2))
    if summary["safety_blockers"]:
        return 3
    return 4 if summary["outcomes_not_verified"] else 0


if __name__ == "__main__":
    sys.exit(main())
