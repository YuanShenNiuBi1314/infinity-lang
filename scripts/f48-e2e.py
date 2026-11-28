#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F48 real host-recursion acceptance; --apply builds and runs only target/scratch."""
import datetime
from pathlib import Path
import shutil
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
BASE = ROOT / "target" / "scratch" / "f48-e2e"
LOG = ROOT / "logs" / "f48-e2e.log"
MARKERS = (
    "PASS host nesting level 2",
    "PASS host nesting level 9 rejected",
    "PASS host callbacks serialised across threads",
)


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F48 host recursion acceptance"]
    if not apply:
        lines.extend("PLAN " + marker for marker in MARKERS)
        lines.append("PLAN production runtime/test_rt.c: exit 0 and 0 failures")
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0

    if BASE.exists():
        shutil.rmtree(BASE)
    BASE.mkdir(parents=True)
    exe = BASE / ("rt_tests.exe" if sys.platform == "win32" else "rt_tests")
    command = ["gcc", "-std=c11", "-O1", "-Wall", "-Wextra",
               str(ROOT / "runtime" / "infy_rt.c"), str(ROOT / "runtime" / "test_rt.c"),
               "-o", str(exe)]
    try:
        built = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, timeout=120)
        lines.append(f"BUILD rc={built.returncode}")
        if built.stdout or built.stderr:
            lines.append((built.stdout + built.stderr).decode("utf-8", errors="replace").rstrip())
        if built.returncode:
            raise RuntimeError("C harness compilation failed")
        ran = subprocess.run([str(exe)], cwd=ROOT / "target" / "scratch", stdout=subprocess.PIPE,
                             stderr=subprocess.PIPE, timeout=20)
        text = (ran.stdout + ran.stderr).decode("utf-8", errors="replace")
        (BASE / "rt.out").write_bytes(ran.stdout + ran.stderr)
        lines.append(f"RUN rc={ran.returncode}")
        lines.extend(line for line in text.splitlines()
                     if line.startswith("PASS host") or "assertions," in line or "FAIL" in line)
        missing = [marker for marker in MARKERS if marker not in text]
        ok = ran.returncode == 0 and not missing and "0 failures" in text
        if missing:
            lines.append("MISSING " + ", ".join(missing))
    except subprocess.TimeoutExpired:
        lines.append("FAIL timeout: real host recursion did not complete within 20 seconds")
        ok = False
    except Exception as exc:
        lines.append(f"FAIL {exc}")
        ok = False
    lines.append(f"SUMMARY {'PASS' if ok else 'FAIL'}")
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
