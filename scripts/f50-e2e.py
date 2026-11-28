#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F50 release acceptance; dry-run by default, --apply writes only target/scratch and logs."""
import datetime
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
BASE = ROOT / "target" / "scratch" / "f50-e2e"
LOG = ROOT / "logs" / "f50-e2e.log"
BIN = ROOT / "target" / "release" / ("infy.exe" if sys.platform == "win32" else "infy")


def invoke(args, cwd=ROOT):
    return subprocess.run([str(BIN), *map(str, args)], cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)


def root_entries():
    return sorted(p.name for p in ROOT.iterdir())


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F50 init path acceptance"]
    lines.extend([
        "PLAN nested relative path creates exactly parent/child and never a cwd basename",
        "PLAN manifest path is the exact requested path and generated module checks/builds",
        "PLAN absolute Windows path round-trips TOML backslashes",
        "PLAN duplicate init leaves both generated files unchanged",
        "PLAN missing, terminal, and std paths are refused without entries",
        "PLAN repository root entries are unchanged",
    ])
    if not BIN.is_file():
        lines.append(f"FAIL missing release binary: {BIN}")
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 2
    if not apply:
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0

    if BASE.exists():
        shutil.rmtree(BASE)
    BASE.mkdir(parents=True)
    before_root = root_entries()
    results = []

    def record(name, ok, proc):
        results.append({"name": name, "ok": ok, "returncode": proc.returncode,
                        "stdout_hex": proc.stdout.hex(), "stderr_hex": proc.stderr.hex()})
        lines.append(f"{'PASS' if ok else 'FAIL'} {name} rc={proc.returncode}")
        if not ok:
            lines.append("stdout_hex: " + proc.stdout.hex())
            lines.append("stderr_hex: " + proc.stderr.hex())

    parent = BASE / "parent"
    parent.mkdir()
    p = invoke(["init", "parent/child"], cwd=parent)
    child = parent / "parent" / "child"
    manifest = child / "MODULE.infy.toml"
    source = child / "cmd" / "child" / "main.infy"
    ok = p.returncode == 0 and manifest.is_file() and source.is_file() and not (parent / "child").exists()
    if manifest.is_file():
        try:
            ok = ok and tomllib.loads(manifest.read_text(encoding="utf-8"))["module"]["path"] == "parent/child"
            ok = ok and b"module path parent/child" in p.stdout
            created = p.stdout.split(b"created ", 1)[-1].split(b" (module path", 1)[0].decode("utf-8", errors="replace")
            ok = ok and Path(created).resolve() == child.resolve() and (parent / "parent/child").resolve() == child.resolve()
        except Exception:
            ok = False
    record("nested relative path and exact manifest path", ok, p)
    before_files = (manifest.read_bytes(), source.read_bytes()) if manifest.is_file() and source.is_file() else None

    p = invoke(["init", "parent/child"], cwd=parent)
    ok = p.returncode == 4 and before_files is not None and before_files == (manifest.read_bytes(), source.read_bytes())
    record("duplicate init does not overwrite", ok, p)

    for command in ("check", "build"):
        p = invoke([command, "parent/child"], cwd=parent)
        record(f"generated nested module {command}", p.returncode == 0, p)

    absolute = BASE / "absolute"
    absolute_text = str(absolute)
    p = invoke(["init", absolute_text], cwd=parent)
    manifest = absolute / "MODULE.infy.toml"
    ok = p.returncode == 0 and manifest.is_file()
    if manifest.is_file():
        try:
            ok = ok and tomllib.loads(manifest.read_text(encoding="utf-8"))["module"]["path"] == absolute_text
            created = p.stdout.split(b"created ", 1)[-1].split(b" (module path", 1)[0].decode("utf-8", errors="replace")
            ok = ok and Path(created).resolve() == absolute.resolve() and f"module path {absolute_text}".encode() in p.stdout
        except Exception:
            ok = False
    record("absolute Windows path TOML round-trip", ok, p)

    p = invoke(["check", absolute_text], cwd=parent)
    record("generated absolute module check", p.returncode == 0, p)

    refused = BASE / "refused"
    refused.mkdir()
    for args, code in (([], 1), ([""], 1), (["."], 1), ([".."], 1), (["std/example"], 2)):
        p = invoke(["init", *args], cwd=refused)
        ok = p.returncode == code and list(refused.iterdir()) == []
        record("refuse " + ("missing argument" if not args else repr(args[0])), ok, p)

    ok = root_entries() == before_root
    results.append({"name": "repository root entries unchanged", "ok": ok})
    lines.append(f"{'PASS' if ok else 'FAIL'} repository root entries unchanged")
    if not ok:
        lines.append(f"before={before_root} after={root_entries()}")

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
