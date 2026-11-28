#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F55 release acceptance; dry-run by default, --apply writes only target/scratch and logs."""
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
BASE = ROOT / "target" / "scratch" / "f55-e2e"
LOG = ROOT / "logs" / "f55-e2e.log"
BIN = ROOT / "target" / "release" / ("infy.exe" if sys.platform == "win32" else "infy")
MANIFEST = ('[module]\npath    = "example/f55"\nversion = "0.1.0"\ninfy    = "2.0"\n\n'
            '[dependencies]\n"std" = "1.0"\n\n[profile]\noverflow = "panic"\n')
POSITIVE = {
    "direct_return": 'fn g() -> i64 { return -128; }\n',
    "bound_return": 'fn g() -> i64 { let v: i64 = -128; return v; }\n',
    "if_returns": 'fn g(x: bool) -> i64 { if (x) { return 1; } else { return -128; } }\n',
    "else_if_returns": 'fn g(x: bool) -> i64 { if (x) { return 1; } else if (!x) { return 2; } else { return 3; } }\n',
    "match_returns": 'fn g(x: Option<u32>, y: bool) -> i64 { match (x) { Some(0) => if (y) { return 1; } else { return 2; }, _ => { return 3; } } }\n',
    "block_returns": 'fn g(x: bool) -> i64 { { if (x) { return 1; } else { return -128; } } }\n',
}
NEGATIVE = (
    ("empty_body", 'fn g() -> i64 { }\n', "E-0053"),
    ("if_without_else_statement", 'fn g(x: bool) -> i64 { if (x) { return 1; }; }\n', "E-0053"),
    ("if_without_else_tail", 'fn g(x: bool) -> i64 { if (x) { return 1; } }\n', "E-0110"),
    ("if_fallthrough_statement", 'fn g(x: bool) -> i64 { if (x) { return 1; } else { let v = 2; }; }\n', "E-0053"),
    ("guarded_match_statement", 'fn g(x: Option<u32>, y: bool) -> i64 { match (x) { Some(0) if (y) => { return 1; }, _ => { return 2; } }; }\n', "E-0053"),
    ("guarded_match_tail", 'fn g(x: Option<u32>, y: bool) -> i64 { match (x) { Some(0) if (y) => { return 1; }, _ => { return 2; } } }\n', "E-0110"),
    ("match_fallthrough_statement", 'fn g(x: Option<u32>) -> i64 { match (x) { Some(0) => { return 1; }, _ => { } }; }\n', "E-0053"),
    ("match_fallthrough_tail", 'fn g(x: Option<u32>) -> i64 { match (x) { Some(0) => { return 1; }, _ => { } } }\n', "E-0110"),
)


def invoke(args):
    return subprocess.run([str(BIN), *map(str, args)], cwd=ROOT,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120)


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
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F55 acceptance"]
    lines.append("PLAN explicit return paths pass; empty and fallthrough paths retain one root diagnostic")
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

    for name, body in POSITIVE.items():
        module = write_module(name, body)
        rel = module.relative_to(ROOT).as_posix()
        checked = invoke(["check", rel])
        built = invoke(["build", rel])
        generated = list(module.glob(".infy-build/**/*.c"))
        text = generated[0].read_text(encoding="utf-8") if len(generated) == 1 else ""
        ok = (checked.returncode == 0 and built.returncode == 0 and len(generated) == 1
              and "infy_example_f55_g" in text)
        record(name, ok,
               f"check={checked.returncode} build={built.returncode} c_files={len(generated)}")
        if not ok:
            lines.append(output(checked)[-3000:])
            lines.append(output(built)[-3000:])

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
            lines.append(output(checked)[-3000:])
            lines.append(output(built)[-3000:])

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
