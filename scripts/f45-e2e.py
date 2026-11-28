#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F45 release acceptance. Dry-run by default; --apply writes only target/scratch."""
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
BASE = ROOT / "target" / "scratch" / "f45-e2e"
LOG = ROOT / "logs" / "f45-e2e.log"
BIN = ROOT / "target" / "release" / "infy.exe"
SOURCE = b'#![infy_version = "2.0"]\n\npackage embed\n\nfn main() { consume(1111111111u32, 2222222222u32, 3333333333u32, 4444444444u32, 5555555555u32); }\n'
PLANS = (
    "non-infy default/check/w skipped", "missing non-infy skipped before read",
    "excluded default/check/w skipped", "config width changes real bytes",
    "CLI width overrides config", "check consumes config width",
    "no-argument module config", "nearest config wins", "excluded file does not block stdout",
    "invalid config width/refused before write", "unknown config key refused before write",
    "invalid CLI width refused",
)


def invoke(args, cwd=ROOT):
    return subprocess.run([str(BIN), *map(str, args)], cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F45 fmt selection/config acceptance"]
    if not BIN.is_file():
        lines.append(f"FAIL missing {BIN}")
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 2
    if not apply:
        lines.extend("PLAN " + name for name in PLANS)
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0

    if BASE.exists():
        shutil.rmtree(BASE)
    BASE.mkdir(parents=True)
    (BASE / "MODULE.infy.toml").write_text("[module]\npath = \"embed\"\n", encoding="utf-8")
    results = []

    def record(name, ok, proc):
        results.append({"name": name, "ok": ok, "returncode": proc.returncode,
                        "stdout_hex": proc.stdout.hex(), "stderr_hex": proc.stderr.hex()})
        lines.append(f"{'PASS' if ok else 'FAIL'} {name} rc={proc.returncode}")
        if not ok:
            lines.append("stdout_hex: " + proc.stdout.hex())
            lines.append("stderr_hex: " + proc.stderr.hex())

    note = BASE / "notes.txt"
    note.write_bytes(b"hello")
    for label, flags, summary in (("default", [], b""), ("check", ["--check"], b"0 file(s) formatted\n"), ("write", ["-w"], b"0 file(s) formatted\n")):
        p = invoke(["fmt", *flags, note])
        record("non-infy " + label, p.returncode == 0 and p.stdout == summary and b"N-" in p.stderr and "不是".encode("utf-8") in p.stderr and note.read_bytes() == b"hello", p)
    p = invoke(["fmt", BASE / "missing.txt"])
    record("missing non-infy skipped before read", p.returncode == 0 and p.stdout == b"" and b"N-" in p.stderr and b"missing.txt" in p.stderr, p)

    (BASE / ".infyfmt").write_text('exclude = ["gen/**"]\nmax_width = 80\n', encoding="utf-8")
    excluded = BASE / "gen" / "deep" / "x.infy"
    excluded.parent.mkdir(parents=True)
    excluded.write_bytes(b"not valid source")
    for label, flags, summary in (("default", [], b""), ("check", ["--check"], b"0 file(s) formatted\n"), ("write", ["-w"], b"0 file(s) formatted\n")):
        p = invoke(["fmt", *flags, excluded])
        record("excluded " + label, p.returncode == 0 and p.stdout == summary and b"N-" in p.stderr and b"excluded" in p.stderr and excluded.read_bytes() == b"not valid source", p)

    long_file = BASE / "long.infy"
    long_file.write_bytes(SOURCE)
    narrow = invoke(["fmt", long_file])
    wide = invoke(["fmt", "--max-width", "120", long_file])
    record("config width changes real bytes", narrow.returncode == 0 and wide.returncode == 0 and narrow.stderr == b"" and wide.stderr == b"" and narrow.stdout != wide.stdout and long_file.read_bytes() == SOURCE, narrow)
    explicit80 = invoke(["fmt", "--max-width", "80", long_file])
    record("CLI width overrides config", explicit80.returncode == 0 and explicit80.stdout == narrow.stdout, explicit80)
    override120 = invoke(["fmt", "--max-width", "120", long_file])
    record("CLI 120 overrides config 80", override120.returncode == 0 and override120.stdout == wide.stdout, override120)
    long_file.write_bytes(narrow.stdout)
    p = invoke(["fmt", "--check", long_file])
    record("check consumes config width", p.returncode == 0 and p.stdout == b"0 file(s) formatted\n" and long_file.read_bytes() == narrow.stdout, p)
    p = invoke(["fmt", "--check", "--max-width", "120", long_file])
    record("check honors CLI width override", p.returncode == 2 and b"would reformat:" in p.stdout and long_file.read_bytes() == narrow.stdout, p)

    long_file.write_bytes(SOURCE)
    p = invoke(["fmt"], cwd=BASE)
    record("no-argument module config", p.returncode == 0 and p.stdout == narrow.stdout and b"excluded" in p.stderr, p)
    child = BASE / "child"
    child.mkdir()
    (child / ".infyfmt").write_text("max_width = 120\n", encoding="utf-8")
    (child / "deep").mkdir()
    child_file = child / "deep" / "long.infy"
    child_file.write_bytes(SOURCE)
    p = invoke(["fmt", "long.infy"], cwd=child / "deep")
    record("nearest config wins for deep relative path", p.returncode == 0 and p.stdout == wide.stdout and p.stderr == b"", p)

    keep = BASE / "keep.infy"
    keep.write_bytes(SOURCE)
    p = invoke(["fmt", excluded, keep])
    record("excluded file does not block stdout", p.returncode == 0 and p.stdout == narrow.stdout and b"excluded" in p.stderr and keep.read_bytes() == SOURCE, p)

    (BASE / ".infyfmt").write_text("max_width = 90\n", encoding="utf-8")
    p = invoke(["fmt", "-w", keep])
    record("invalid config width refused before write", p.returncode == 1 and p.stdout == b"" and b".infyfmt" in p.stderr and b"80/100/120" in p.stderr and keep.read_bytes() == SOURCE, p)
    (BASE / ".infyfmt").write_text("tab_spaces = 4\n", encoding="utf-8")
    p = invoke(["fmt", "-w", keep])
    record("unknown config key refused before write", p.returncode == 1 and p.stdout == b"" and b"tab_spaces" in p.stderr and keep.read_bytes() == SOURCE, p)
    p = invoke(["fmt", "--max-width", "90", keep])
    record("invalid CLI width refused", p.returncode == 1 and p.stdout == b"" and b"80/100/120" in p.stderr and keep.read_bytes() == SOURCE, p)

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
