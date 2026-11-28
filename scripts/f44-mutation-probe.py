#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F44 mutation teeth check. Dry-run by default; --apply mutates src/cli.rs with finally restore."""
import datetime
import hashlib
from pathlib import Path
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "src" / "cli.rs"
LOG = ROOT / "logs" / "f44-mutation-probe.log"
MUTATIONS = [
    ("default writes again", "                } else if in_place {\n", "                } else if true {\n"),
    ("multiple files accepted", "if to_stdout && targets.len() != 1 {", "if to_stdout && targets.len() > 2 {"),
]
TEST = "cargo test --offline --lib -j 1 cli::tests::fmt_"


def main():
    apply = "--apply" in sys.argv[1:]
    lines = [datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S") + (" APPLY" if apply else " DRYRUN")]
    if not apply:
        lines.extend("PLAN " + name for name, _, _ in MUTATIONS)
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0
    original = SRC.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    failures = 0
    try:
        for name, old, new in MUTATIONS:
            text = original.decode("utf-8")
            if text.count(old) != 1:
                lines.append(f"FAIL {name}: anchor count={text.count(old)}")
                failures += 1
                continue
            SRC.write_bytes(text.replace(old, new, 1).encode("utf-8"))
            p = subprocess.run(TEST.split(), cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            out = p.stdout.decode("utf-8", "replace")
            ok = p.returncode == 101 and "test result: FAILED" in out
            lines.append(f"{'PASS' if ok else 'FAIL'} mutation={name} rc={p.returncode}")
            if not ok:
                lines.append(out)
                failures += 1
            SRC.write_bytes(original)
            if hashlib.sha256(SRC.read_bytes()).hexdigest() != digest:
                lines.append("FAIL restore digest mismatch")
                return 1
    finally:
        SRC.write_bytes(original)
    p = subprocess.run(TEST.split(), cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    ok = p.returncode == 0 and b"test result: ok." in p.stdout
    lines.append(f"{'PASS' if ok else 'FAIL'} control rc={p.returncode} sha256={digest}")
    failures += 0 if ok else 1
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
