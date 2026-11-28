#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F48 mutation probes in target/scratch; --apply never edits production sources."""
import datetime
import hashlib
from pathlib import Path
import shutil
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
BASE = ROOT / "target" / "scratch" / "f48-mutation"
LOG = ROOT / "logs" / "f48-mutation-probe.log"
SOURCE = ROOT / "runtime" / "infy_rt.c"
TESTS = ROOT / "runtime" / "test_rt.c"
INCLUDE = ROOT / "runtime"
PROBES = (
    ("reentry_takes_lock_again",
     "if (tls_host_lock_depth == 0) infy_mtx_lock(&g_host_mu);",
     "infy_mtx_lock(&g_host_mu);", "timeout"),
    ("depth_limit_seven",
     "if (tls_host_nesting >= 8)",
     "if (tls_host_nesting >= 7)", "g_host_peak_depth == 7"),
    ("cross_thread_lock_skipped",
     "if (tls_host_lock_depth == 0) infy_mtx_lock(&g_host_mu);",
     "if (0) infy_mtx_lock(&g_host_mu);", "g_host_overlap == 1"),
    ("nesting_rollback_skipped",
     "if (tls_host_nesting > to_depth) tls_host_nesting = to_depth;",
     "", "host callback panics mid-frame"),
)


def run(exe):
    try:
        p = subprocess.run([str(exe)], cwd=ROOT / "target" / "scratch",
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=20)
        return p.returncode, (p.stdout + p.stderr).decode("utf-8", errors="replace"), False
    except subprocess.TimeoutExpired as exc:
        data = (exc.stdout or b"") + (exc.stderr or b"")
        return None, data.decode("utf-8", errors="replace"), True


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F48 mutation probes"]
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    lines.append(f"SOURCE sha256={digest} crlf={original.count(bytes([13, 10]))}")
    if not apply:
        lines.extend(f"PLAN {name}: {expect}" for name, _, _, expect in PROBES)
        lines.append("PLAN control: exit 0, three F48 markers, 0 failures")
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0

    if BASE.exists():
        shutil.rmtree(BASE)
    BASE.mkdir(parents=True)
    failures = 0
    for name, anchor, replacement, expect in PROBES:
        text = original.decode("utf-8")
        if text.count(anchor) != 1:
            lines.append(f"FAIL {name}: anchor count={text.count(anchor)}")
            failures += 1
            continue
        changed = text.replace(anchor, replacement)
        if name == "cross_thread_lock_skipped":
            changed = changed.replace("if (--tls_host_lock_depth == 0) infy_mtx_unlock(&g_host_mu);",
                                      "tls_host_lock_depth--;")
            changed = changed.replace("if (tls_host_lock_depth == 0) infy_mtx_unlock(&g_host_mu);", "")
        mutated = BASE / f"{name}.c"
        mutated.write_bytes(changed.encode("utf-8"))
        exe = BASE / f"{name}.exe"
        built = subprocess.run(["gcc", "-std=c11", "-O1", "-Wall", "-Wextra",
                                str(mutated), str(TESTS), "-I", str(INCLUDE), "-o", str(exe)],
                               cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                               timeout=120)
        if built.returncode:
            lines.append(f"FAIL {name}: build rc={built.returncode}")
            failures += 1
            continue
        rc, output, timed_out = run(exe)
        red = timed_out if expect == "timeout" else (rc not in (0, None) and expect in output)
        lines.append(f"{'PASS' if red else 'FAIL'} {name}: rc={rc} timeout={timed_out} expect={expect}")
        if not red:
            lines.append(output[-2000:])
            failures += 1
        if SOURCE.read_bytes() != original:
            lines.append(f"FAIL {name}: production source changed")
            failures += 1
            break

    control = BASE / "control.exe"
    built = subprocess.run(["gcc", "-std=c11", "-O1", "-Wall", "-Wextra", str(SOURCE),
                            str(TESTS), "-o", str(control)], cwd=ROOT,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120)
    rc, output, timed_out = run(control) if built.returncode == 0 else (-1, "", False)
    markers = ("PASS host nesting level 2", "PASS host nesting level 9 rejected",
               "PASS host callbacks serialised across threads")
    green = built.returncode == 0 and rc == 0 and not timed_out and "0 failures" in output
    green = green and all(marker in output for marker in markers)
    lines.append(f"{'PASS' if green else 'FAIL'} control: rc={rc} timeout={timed_out}")
    if not green:
        lines.append(output[-2000:])
        failures += 1
    unchanged = SOURCE.read_bytes() == original
    lines.append(f"{'PASS' if unchanged else 'FAIL'} source unchanged: sha256={hashlib.sha256(SOURCE.read_bytes()).hexdigest()}")
    if not unchanged:
        failures += 1
    lines.append(f"SUMMARY probes={len(PROBES)} failures={failures}")
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
