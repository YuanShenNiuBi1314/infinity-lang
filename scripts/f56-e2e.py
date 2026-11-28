#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F56 release acceptance; dry-run by default, --apply writes target/scratch and logs."""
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
BASE = ROOT / "target" / "scratch" / "f56-e2e"
LOG = ROOT / "logs" / "f56-e2e.log"
BIN = ROOT / "target" / "release" / ("infy.exe" if sys.platform == "win32" else "infy")
MANIFEST = ('[module]\npath    = "example/f56"\nversion = "0.1.0"\ninfy    = "2.0"\n\n'
            '[dependencies]\n"std" = "1.0"\n\n[profile]\noverflow = "panic"\n')
POSITIVE = {
    "initializers": (
        'const K: u8 = 255;\nstatic mut S: u8 = K;\n'
        'fn f() -> u8 { K }\n',
        ("UINT8_C(255)",),
    ),
    "forward_declarations": (
        'const A: u8 = B;\nconst B: u8 = 1;\n'
        'static mut C: u8 = B;\nstatic mut D: u8 = 2;\n',
        (),
    ),
    "constructor_payloads": (
        'fn a() -> Option<u8> { Some(255) }\n'
        'fn b() -> Result<u8, u16> { Ok(7) }\n'
        'fn c() -> Result<u8, u16> { Err(9) }\n',
        ("UINT8_C(255)", "UINT16_C(9)"),
    ),
    "match_patterns": (
        'fn a(x: u8) -> u8 { match (x) { 255 => 0, _ => 1 } }\n'
        'fn b(x: Option<u8>) -> u8 { match (x) { Some(255) => 0, None => 1 } }\n',
        ("UINT8_C(255)",),
    ),
    "i64_min_unsuffixed": (
        'const K: i64 = -9223372036854775808;\n'
        'fn a() -> i64 { -9223372036854775808 }\n'
        'fn b() -> i64 { return -9223372036854775808; }\n'
        'fn c() -> i64 { K }\n',
        ("INT64_MIN",),
    ),
    "i64_min_suffixed_and_static": (
        'static mut S: i64 = -9223372036854775808i64;\n'
        'fn a() -> i64 { -9223372036854775808i64 }\n',
        ("INT64_MIN",),
    ),
    "i64_min_constructor": (
        'fn a() -> Option<i64> { Some(-9223372036854775808) }\n'
        'fn b() -> Result<i64, u8> { Ok(-9223372036854775808) }\n',
        ("INT64_MIN",),
    ),
}
NEGATIVE = (
    ("const_suffix_mismatch", 'const K: u8 = 1i32;\n', "E-0110"),
    ("static_suffix_mismatch", 'static mut K: u8 = 1i32;\n', "E-0110"),
    ("const_bool_mismatch", 'const K: bool = 1;\n', "E-0110"),
    ("forward_const_mismatch", 'const A: u8 = B;\nconst B: i32 = 1;\n', "E-0110"),
    ("some_range", 'fn f() -> Option<u8> { Some(300) }\n', "E-0042"),
    ("ok_range", 'fn f() -> Result<u8, u16> { Ok(300) }\n', "E-0042"),
    ("err_range", 'fn f() -> Result<u16, u8> { Err(300) }\n', "E-0042"),
    ("nested_some_range", 'fn f() -> Option<Option<u8>> { Some(Some(300)) }\n', "E-0042"),
    ("constructor_suffix_range", 'fn f() -> Option<u8> { Some(300u8) }\n', "E-0043"),
    ("constructor_suffix_mismatch", 'fn f() -> Option<u8> { Some(1i32) }\n', "E-0110"),
    ("pattern_range", 'fn f(x: u8) -> u8 { match (x) { 300 => 0, _ => 1 } }\n', "E-0042"),
    ("nested_pattern_range", 'fn f(x: Option<u8>) -> u8 { match (x) { Some(300) => 0, None => 1 } }\n', "E-0042"),
    ("pattern_suffix_mismatch", 'fn f(x: u8) -> u8 { match (x) { 1u16 => 0, _ => 1 } }\n', "E-0110"),
    ("i64_min_wrong_context", 'fn f() -> i32 { -9223372036854775808 }\n', "E-0042"),
    ("positive_i64_min", 'fn f() -> i64 { 9223372036854775808 }\n', "E-0042"),
    ("positive_suffix_i64_min", 'fn f() -> i64 { 9223372036854775808i64 }\n', "E-0043"),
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


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F56 acceptance"]
    lines.append("PLAN typed const/static, constructor payloads, match patterns and i64::MIN pass check/build")
    lines.append("PLAN emitted C carries payload and INT64_MIN; run's existing fixed-exit-1 stub is recorded, not counted as execution")
    lines.append("PLAN each rejection emits exactly one expected root diagnostic")
    if not apply:
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as stream:
            stream.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0
    if not BIN.is_file():
        lines.append(f"FAIL missing release binary: {BIN}")
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as stream:
            stream.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 2

    if BASE.exists():
        shutil.rmtree(BASE)
    BASE.mkdir(parents=True)
    results = []

    def record(name, ok, detail=""):
        results.append({"name": name, "ok": ok, "detail": detail})
        lines.append(f"{'PASS' if ok else 'FAIL'} {name}" + (f": {detail}" if detail else ""))

    for name, (body, markers) in POSITIVE.items():
        module = write_module(name, body)
        rel = module.relative_to(ROOT).as_posix()
        checked = invoke(["check", rel])
        built = invoke(["build", rel])
        ran = invoke(["run", rel])
        generated = list(module.glob(".infy-build/**/*.c"))
        text = generated[0].read_text(encoding="utf-8") if len(generated) == 1 else ""
        ok = (checked.returncode == 0 and built.returncode == 0
              and ran.returncode == 1 and "程序退出码 1" in output(ran)
              and len(generated) == 1 and all(marker in text for marker in markers)
              and "INT64_C(-9223372036854775808)" not in text)
        record(name, ok,
               f"check={checked.returncode} build={built.returncode} run={ran.returncode}(stub) c_files={len(generated)}")
        if not ok:
            lines.extend(output(proc)[-3000:] for proc in (checked, built, ran))

    for name, body, code in NEGATIVE:
        module = write_module(name, body)
        rel = module.relative_to(ROOT).as_posix()
        checked = invoke(["check", rel])
        built = invoke(["build", rel])
        check_codes = re.findall(r"error\[(E-\d{4})\]", output(checked))
        build_codes = re.findall(r"error\[(E-\d{4})\]", output(built))
        ok = (checked.returncode == 2 and built.returncode == 2
              and check_codes == [code] and build_codes == [code])
        record(name, ok,
               f"check={checked.returncode}:{','.join(check_codes)} build={built.returncode}:{','.join(build_codes)}")
        if not ok:
            lines.extend(output(proc)[-3000:] for proc in (checked, built))

    failures = sum(not item["ok"] for item in results)
    lines.append(f"SUMMARY passed={len(results) - failures} failed={failures}")
    (BASE / "results.json").write_text(json.dumps(results, indent=2, ensure_ascii=False) + "\n",
                                       encoding="utf-8")
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
