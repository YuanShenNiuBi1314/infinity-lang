#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F57 release acceptance; dry-run by default, --apply writes scratch and logs."""
import datetime
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
BASE = ROOT / "target" / "scratch" / "f57-e2e"
LOG = ROOT / "logs" / "f57-e2e.log"
BIN = ROOT / "target" / "release" / ("infy.exe" if sys.platform == "win32" else "infy")
MANIFEST = ('[module]\npath = "example/f57"\nversion = "0.1.0"\ninfy = "2.0"\n\n'
            '[dependencies]\n"std" = "1.0"\n\n[profile]\noverflow = "panic"\n')
POSITIVE = {}
for ty, width in [("u8", 8), ("u16", 16), ("u32", 32), ("u64", 64),
                  ("i8", 8), ("i16", 16), ("i32", 32), ("i64", 64)]:
    signed = ty.startswith("i")
    for op, helper in [("<<", f"infy_shl_u{width}"),
                       (">>", f"infy_shr_{'i' if signed else 'u'}{width}")]:
        POSITIVE[f"{ty}_{'shl' if op == '<<' else 'shr'}"] = (
            f"fn f(x: {ty}, n: {ty}) -> {ty} {{ x {op} n }}\n",
            (helper,),
        )
POSITIVE["documented_u8_shift_40"] = ('fn f(x: u8) -> u8 { x << 40 }\n', ("infy_shl_u8",))
NEGATIVE = (
    ("u128_shift", 'fn f(x: u128, n: u32) -> u128 { x << n }\n', "E-0110"),
    ("bool_shift", 'fn f(x: bool, n: bool) -> bool { x << n }\n', ("E-0110", "E-0110")),
)


def invoke(args):
    return subprocess.run([str(BIN), *map(str, args)], cwd=ROOT,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=180)


def output(proc):
    return (proc.stdout + proc.stderr).decode("utf-8", errors="replace")


def write_module(name, body):
    directory = BASE / name
    directory.mkdir(parents=True, exist_ok=True)
    (directory / "MODULE.infy.toml").write_text(MANIFEST, encoding="utf-8", newline="\n")
    (directory / "main.infy").write_text(
        '#![infy_version = "2.0"]\n\npackage case\n\n' + body + 'fn main() { }\n',
        encoding="utf-8", newline="\n",
    )
    return directory


def log(lines):
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write("\n".join(lines) + "\n")
    print("\n".join(lines))


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F57 acceptance"]
    lines.append("PLAN 8/16/32/64-bit shifts emit width-specific checked runtime entries")
    lines.append("PLAN u128/bool shifts are rejected in check/build; run's fixed-exit-1 stub is not execution evidence")
    if not apply:
        log(lines)
        return 0
    if not BIN.is_file():
        lines.append(f"FAIL missing release binary: {BIN}")
        log(lines)
        return 2
    if BASE.exists():
        shutil.rmtree(BASE)
    BASE.mkdir(parents=True)
    results = []
    for name, (body, markers) in POSITIVE.items():
        module = write_module(name, body)
        rel = module.relative_to(ROOT).as_posix()
        checked = invoke(["check", rel])
        built = invoke(["build", rel])
        generated = list(module.glob(".infy-build/**/*.c"))
        text = generated[0].read_text(encoding="utf-8") if len(generated) == 1 else ""
        ok = (checked.returncode == 0 and built.returncode == 0
              and len(generated) == 1 and all(marker in text for marker in markers)
              and "_8_t" not in text and "_16_t" not in text and "_32_t" not in text and "_64_t" not in text)
        results.append({"name": name, "ok": ok})
        lines.append(f"{'PASS' if ok else 'FAIL'} {name}: check={checked.returncode} build={built.returncode}")
        if not ok:
            lines.extend(output(proc)[-2000:] for proc in (checked, built))
    for name, body, code in NEGATIVE:
        module = write_module(name, body)
        rel = module.relative_to(ROOT).as_posix()
        checked = invoke(["check", rel])
        built = invoke(["build", rel])
        check_codes = re.findall(r"error\[(E-\d{4})\]", output(checked))
        build_codes = re.findall(r"error\[(E-\d{4})\]", output(built))
        expected = [code] if isinstance(code, str) else list(code)
        ok = checked.returncode == 2 and built.returncode == 2 and check_codes == expected and build_codes == expected
        results.append({"name": name, "ok": ok})
        lines.append(f"{'PASS' if ok else 'FAIL'} {name}: check={checked.returncode}:{check_codes} build={built.returncode}:{build_codes}")
        if not ok:
            lines.extend(output(proc)[-2000:] for proc in (checked, built))
    failures = sum(not item["ok"] for item in results)
    lines.append(f"SUMMARY passed={len(results) - failures} failed={failures}")
    (BASE / "results.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    log(lines)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
