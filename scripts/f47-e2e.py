#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F47 release acceptance. Dry-run by default; --apply writes only target/scratch."""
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
BASE = ROOT / "target" / "scratch" / "f47-e2e"
LOG = ROOT / "logs" / "f47-e2e.log"
BIN = ROOT / "target" / "release" / "infy.exe"
HEADER = '#![infy_version = "2.0"]\n\npackage case\n\n'
MANIFEST = '[module]\npath = "case"\nversion = "0.0.0-dev"\ninfy = "2.0.0"\n\n[dependencies]\n"std" = "2.0.0"\n'
PLANS = (
    "static mut read outside unsafe", "static mut write outside unsafe",
    "unsafe expression allows read/write", "unsafe statement restores gate",
    "local shadow is clean", "lints cannot allow E-1031",
    "lenient cannot hide E-1031",
)


def invoke(path):
    return subprocess.run([str(BIN), "check", str(path)], cwd=ROOT,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE)


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F47 unsafe gate acceptance"]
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
    results = []

    def case(name, source, extra_manifest=""):
        path = BASE / name
        path.mkdir()
        (path / "MODULE.infy.toml").write_text(MANIFEST + extra_manifest, encoding="utf-8", newline="\n")
        (path / "main.infy").write_text(HEADER + source, encoding="utf-8", newline="\n")
        return path

    def record(name, path, rc, codes, absent=()):
        p = invoke(path)
        text = p.stdout + p.stderr
        found = sorted({code.encode() for code in codes if code.encode() in text})
        ok = p.returncode == rc and len(found) == len(codes) and all(x.encode() not in text for x in absent)
        results.append({"name": name, "ok": ok, "returncode": p.returncode,
                        "stdout_hex": p.stdout.hex(), "stderr_hex": p.stderr.hex()})
        lines.append(f"{'PASS' if ok else 'FAIL'} {name} rc={p.returncode} codes={[x.decode() for x in found]}")
        if not ok:
            lines.append("stdout_hex: " + p.stdout.hex())
            lines.append("stderr_hex: " + p.stderr.hex())

    record("static mut read outside unsafe", case("read", "static mut G: u32 = 0u32;\nfn f() -> u32 { G }\n"), 2, ["E-1031"])
    record("static mut write outside unsafe", case("write", "static mut G: u32 = 0u32;\nfn f() { G = 1u32; }\n"), 2, ["E-1031"])
    record("unsafe expression allows read/write", case("unsafe_expr", "static mut G: u32 = 0u32;\nchain A {\n    // infy-safety: 单焦点独占此全局计数\n    unsafe { G = G + 1u32; }\n}\n"), 0, [], ["E-1031", "E-0121"])
    record("unsafe statement restores gate", case("unsafe_stmt", "static mut G: u32 = 0u32;\nchain A {\n    // infy-safety: 单焦点独占此全局计数\n    unsafe { G = 1u32; };\n    G = 2u32;\n}\n"), 2, ["E-1031"])
    record("local shadow is clean", case("shadow", "static mut G: u32 = 0u32;\nchain A { let G: u32 = 1u32; let x: u32 = G; }\n"), 0, [], ["E-1031", "E-0121"])
    record("lints cannot allow E-1031", case("lints", "static mut G: u32 = 0u32;\nfn f() -> u32 { G }\n", '[lints]\nE-1031 = "allow"\n'), 2, ["E-0093", "E-1031"])
    record("lenient cannot hide E-1031", case("lenient", "static mut G: u32 = 0u32;\nfn f() -> u32 { G }\n", "[profile]\ndiagnostic_level = \"lenient\"\n"), 2, ["E-1031"])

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
