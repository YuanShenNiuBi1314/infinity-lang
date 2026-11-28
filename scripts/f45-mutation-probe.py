#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F45 mutation teeth check. Dry-run by default; --apply mutates src/cli.rs with finally restore."""
import datetime
import hashlib
import os
from pathlib import Path
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "src" / "cli.rs"
LOG = ROOT / "logs" / "f45-mutation-probe.log"
MUTATIONS = [
    ("non-infy guard removed", "if !crate::fmt::is_infy_path(&target.display) {", "if false {",
     "cli::tests::fmt_explicit_non_infy_path_is_skipped_without_writing"),
    ("infyfmt not applied", "config.apply_to(&mut opts);", "let _ = config;",
     "cli::tests::fmt_loads_nearest_infyfmt_and_cli_width_overrides_it"),
    ("config overrides CLI width", "opts.max_width = width;",
     "opts.max_width = config.as_ref().and_then(|(_, c)| c.max_width).unwrap_or(width);",
     "cli::tests::fmt_loads_nearest_infyfmt_and_cli_width_overrides_it"),
]


def atomic_write(data):
    tmp = SRC.with_name(SRC.name + ".f45-mutation.tmp")
    try:
        tmp.write_bytes(data)
        os.replace(tmp, SRC)
    finally:
        try:
            tmp.unlink()
        except FileNotFoundError:
            pass


def main():
    apply = "--apply" in sys.argv[1:]
    lines = [datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S") + (" APPLY" if apply else " DRYRUN")]
    if not apply:
        lines.extend("PLAN " + name for name, _, _, _ in MUTATIONS)
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0
    original = SRC.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    crlf = original.count(b"\r\n")
    failures = 0
    try:
        for name, old, new, test in MUTATIONS:
            text = original.decode("utf-8")
            if text.count(old) != 1:
                lines.append(f"FAIL {name}: anchor count={text.count(old)}")
                failures += 1
                continue
            atomic_write(text.replace(old, new, 1).encode("utf-8"))
            p = subprocess.run(["cargo", "test", "--offline", "--lib", "-j", "1", test], cwd=ROOT,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            out = p.stdout.decode("utf-8", "replace")
            ok = p.returncode == 101 and "test result: FAILED" in out and test in out
            lines.append(f"{'PASS' if ok else 'FAIL'} mutation={name} rc={p.returncode} test={test}")
            if not ok:
                lines.append(out)
                failures += 1
            atomic_write(original)
            if hashlib.sha256(SRC.read_bytes()).hexdigest() != digest or SRC.read_bytes().count(b"\r\n") != crlf:
                lines.append("FAIL restore digest/line-ending mismatch")
                return 1
    finally:
        atomic_write(original)
    p = subprocess.run(["cargo", "test", "--offline", "--lib", "-j", "1", "cli::tests::fmt_"], cwd=ROOT,
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    out = p.stdout.decode("utf-8", "replace")
    ok = p.returncode == 0 and "5 passed; 0 failed" in out
    lines.append(f"{'PASS' if ok else 'FAIL'} control rc={p.returncode} sha256={digest} crlf={crlf}")
    if not ok:
        lines.append(out)
        failures += 1
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
