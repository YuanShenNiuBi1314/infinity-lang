#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F43 release-binary acceptance. Dry-run by default; --apply writes only target/scratch."""
import datetime
import json
import pathlib
import shutil
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = pathlib.Path(__file__).resolve().parent.parent
BASE = ROOT / "target" / "scratch" / "f43-e2e"
LOG = ROOT / "logs" / "f43-e2e.log"
BIN = pathlib.Path("target/release/infy.exe")
TOUR = pathlib.Path("examples/tour")
SCRATCH_TOUR = pathlib.Path("target/scratch/f43-e2e/tour")
TARGET = "x86_64-pc-windows-gnu"
BUILD_OPTIONS = [
    ["--target", TARGET],
    ["-O0"],
    ["-O1"],
    ["-O2"],
    ["-O3"],
    ["-Oz"],
    ["--profile", "debug"],
    ["--profile", "release"],
    ["--profile", "release-small"],
    ["--reproducible"],
    ["--verify-reproducible"],
]
CHECK_OPTIONS = [["--strict"], ["--deadlock"], ["--lenient"], ["--diag-json", "target/scratch/f43-e2e/diag.json"]]


def invoke(args):
    return subprocess.run([BIN.as_posix(), *args], cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE)


def record(lines, ok, name, proc):
    lines.append("%s %s rc=%d" % ("PASS" if ok else "FAIL", name, proc.returncode))
    if not ok:
        lines.append("stdout: " + proc.stdout.decode("utf-8", "replace").rstrip())
        lines.append("stderr: " + proc.stderr.decode("utf-8", "replace").rstrip())


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = ["%s %s unknown=8 known=%d" % (stamp, "APPLY" if apply else "DRYRUN", len(CHECK_OPTIONS) + len(BUILD_OPTIONS))]
    if not (ROOT / BIN).is_file():
        lines.append("FAIL missing " + BIN.as_posix())
        with open(LOG, "a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 2
    if not apply:
        lines.append("PLAN copy examples/tour to target/scratch/f43-e2e/tour")
        lines.append("PLAN reject check/build/conformance unknown options and missing/equals-form values")
        for opt in CHECK_OPTIONS + BUILD_OPTIONS:
            lines.append("PLAN known " + " ".join(opt))
        with open(LOG, "a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0

    shutil.copytree(ROOT / TOUR, ROOT / SCRATCH_TOUR, dirs_exist_ok=True)
    failures = 0
    invalid = [
        ("check unknown", ["check", "--bogus-flag", SCRATCH_TOUR.as_posix()], "--bogus-flag"),
        ("build unknown", ["build", "--strict-no-such", SCRATCH_TOUR.as_posix()], "--strict-no-such"),
        ("conformance unknown", ["conformance", "--bogus-flag"], "--bogus-flag"),
        ("missing option value", ["check", "--target"], "--target"),
        ("equals form unknown", ["build", "--target=x", SCRATCH_TOUR.as_posix()], "--target=x"),
        ("wrong command value option", ["fmt", "--target", TARGET, SCRATCH_TOUR.as_posix()], "--target"),
        ("wrong command run option", ["check", "--arg", "K=V", SCRATCH_TOUR.as_posix()], "--arg"),
        ("wrong command flag", ["build", "--check", SCRATCH_TOUR.as_posix()], "--check"),
    ]
    for name, args, token in invalid:
        p = invoke(args)
        err = p.stderr.decode("utf-8", "replace")
        ok = p.returncode == 1 and token in err and not p.stdout and "check ok" not in err
        if name == "conformance unknown":
            ok = ok and "infy conformance" in err and "D-48(f)" in err
        failures += 0 if ok else 1
        record(lines, ok, name, p)

    for opt in CHECK_OPTIONS:
        p = invoke(["check", *opt, SCRATCH_TOUR.as_posix()])
        ok = p.returncode == 0 and b"check ok" in p.stdout
        if opt[0] == "--diag-json" and ok:
            try:
                payload = json.loads((ROOT / "target/scratch/f43-e2e/diag.json").read_text(encoding="utf-8"))
                ok = isinstance(payload, dict) and bool(payload)
            except (OSError, ValueError):
                ok = False
        failures += 0 if ok else 1
        record(lines, ok, "known check " + " ".join(opt), p)

    for opt in BUILD_OPTIONS:
        p = invoke(["build", *opt, SCRATCH_TOUR.as_posix()])
        ok = p.returncode == 0 and b"artifact ok" in p.stdout
        failures += 0 if ok else 1
        record(lines, ok, "known build " + " ".join(opt), p)

    with open(LOG, "a", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
