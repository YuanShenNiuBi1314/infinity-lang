#!/usr/bin/env python3
import argparse
import hashlib
import json
import os
from pathlib import Path
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "src" / "cli.rs"
LOG = ROOT / "logs" / "f66-clean-warnings.log"
RENAMES = {
    "verify_reports_E_0560_when_the_lock_and_the_container_disagree_on_a_dirhash":
        "verify_reports_e_0560_when_the_lock_and_the_container_disagree_on_a_dirhash",
    "an_undecidable_dirhash_is_refused_without_being_called_E_0560":
        "an_undecidable_dirhash_is_refused_without_being_called_e_0560",
}


def record(event, **fields):
    entry = {"time": time.strftime("%Y-%m-%dT%H:%M:%S"), "event": event, **fields}
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write(json.dumps(entry, ensure_ascii=False) + "\n")


def fingerprint(data):
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(), "crlf": data.count(b"\r\n")}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    record("start", apply=args.apply)
    original = SOURCE.read_bytes()
    updated = original
    counts = {}
    for old, new in RENAMES.items():
        count = updated.count(old.encode("ascii"))
        counts[old] = count
        if count != 1:
            record("finish", result="anchor rejected", counts=counts, before=fingerprint(original))
            print(f"anchor rejected: {old} count={count}")
            return 2
        updated = updated.replace(old.encode("ascii"), new.encode("ascii"))
    if updated == original:
        record("finish", result="already applied", before=fingerprint(original))
        print("already applied")
        return 0
    if not args.apply:
        record("finish", result="dry-run", renames=RENAMES, before=fingerprint(original))
        print(f"dry-run: {len(RENAMES)} renames planned; no source bytes changed")
        return 0
    if SOURCE.read_bytes() != original:
        record("finish", result="source changed during dry-run/apply preparation")
        return 3
    fd, name = tempfile.mkstemp(prefix=SOURCE.name + ".f66-", dir=SOURCE.parent)
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(updated)
            stream.flush()
            os.fsync(stream.fileno())
        os.chmod(name, SOURCE.stat().st_mode)
        os.replace(name, SOURCE)
    finally:
        if os.path.exists(name):
            os.unlink(name)
    actual = SOURCE.read_bytes()
    if actual != updated:
        record("finish", result="read-back mismatch", before=fingerprint(original), after=fingerprint(actual))
        return 4
    record("finish", result="applied", renames=RENAMES, before=fingerprint(original), after=fingerprint(actual))
    print(f"applied: {len(RENAMES)} renames")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
