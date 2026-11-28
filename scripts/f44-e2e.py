#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F44 release acceptance. Dry-run by default; --apply writes only target/scratch."""
import datetime
import json
from pathlib import Path
import shutil
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
BASE = ROOT / "target" / "scratch" / "f44-e2e"
LOG = ROOT / "logs" / "f44-e2e.log"
BIN = ROOT / "target" / "release" / "infy.exe"
SOURCE = b'#![infy_version = "2.0"]\n\npackage embed\n\nfn main() { }\n'
EXPECTED = b'#![infy_version = "2.0"]\npackage embed\n\nfn main() {}\n'


def invoke(args):
    return subprocess.run([str(BIN), *map(str, args)], cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE)


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F44 fmt stdout/write pair"]
    if not BIN.is_file():
        lines.append(f"FAIL missing {BIN}")
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 2
    if not apply:
        for name in ("default stdout only", "check does not write", "w writes canonical", "canonical check", "w idempotent", "multiple files refused", "syntax error refused"):
            lines.append("PLAN " + name)
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0

    if BASE.exists():
        shutil.rmtree(BASE)
    BASE.mkdir(parents=True)
    src = BASE / "sample.infy"
    src.write_bytes(SOURCE)
    results = []

    def record(name, ok, proc):
        results.append({"name": name, "ok": ok, "returncode": proc.returncode,
                        "stdout_hex": proc.stdout.hex(), "stderr_hex": proc.stderr.hex()})
        lines.append(f"{'PASS' if ok else 'FAIL'} {name} rc={proc.returncode}")
        if not ok:
            lines.append("stdout_hex: " + proc.stdout.hex())
            lines.append("stderr_hex: " + proc.stderr.hex())

    p = invoke(["fmt", src])
    record("default stdout only", p.returncode == 0 and p.stdout == EXPECTED and p.stderr == b"" and src.read_bytes() == SOURCE, p)

    p = invoke(["fmt", "--check", src])
    record("check does not write", p.returncode == 2 and b"would reformat:" in p.stdout and src.read_bytes() == SOURCE, p)

    p = invoke(["fmt", "-w", src])
    record("w writes canonical", p.returncode == 0 and p.stdout == b"1 file(s) formatted\n" and p.stderr == b"" and src.read_bytes() == EXPECTED, p)

    p = invoke(["fmt", "--check", src])
    record("canonical check", p.returncode == 0 and p.stdout == b"0 file(s) formatted\n" and src.read_bytes() == EXPECTED, p)

    p = invoke(["fmt", "-w", src])
    record("w idempotent", p.returncode == 0 and p.stdout == b"0 file(s) formatted\n" and src.read_bytes() == EXPECTED, p)

    src.write_bytes(SOURCE)
    other = BASE / "other.infy"
    other.write_bytes(SOURCE)
    p = invoke(["fmt", src, other])
    record("multiple files refused", p.returncode == 1 and p.stdout == b"" and b"-w" in p.stderr and b"stdout" in p.stderr and src.read_bytes() == SOURCE and other.read_bytes() == SOURCE, p)

    bad = BASE / "bad.infy"
    bad.write_bytes(b"package broken\n\nfn main( {\n")
    p = invoke(["fmt", bad])
    record("syntax error refused", p.returncode == 2 and p.stdout == b"" and p.stderr != b"" and bad.read_bytes() == b"package broken\n\nfn main( {\n", p)

    failures = sum(not item["ok"] for item in results)
    lines.append(f"SUMMARY passed={len(results) - failures} failed={failures}")
    (BASE / "results.json").write_text(json.dumps(results, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
