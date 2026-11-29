#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F65 release-binary acceptance. Dry-run by default; --apply writes only scratch fixtures."""
import argparse
import datetime
import json
from pathlib import Path
import re
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
BASE = ROOT / "target" / "scratch" / "f65-e2e"
LOG = ROOT / "logs" / "f65-e2e.log"
BIN = ROOT / "target" / "release" / ("infy.exe" if sys.platform == "win32" else "infy")
PREFIX = '#![infy_version = "2.0"]\n\npackage case\n\n'
NEW_HELP = "改用字符串字面量格式串（本实现未提供动态格式串入口）"

CASES = [
    {
        "name": "literal_fmt_call",
        "body": 'fn make(s: &str) -> String { fmt("hello {}", s) }\n',
        "kind": "positive",
    },
    {
        "name": "literal_fmt_macro",
        "body": 'fn make(s: &str) -> String { fmt!("hello {}", s) }\n',
        "kind": "positive",
    },
    {
        "name": "nonliteral_fmt_call",
        "body": 'fn make(s: &str) -> String { fmt(s) }\n',
        "kind": "nonliteral",
    },
    {
        "name": "nonliteral_fmt_macro",
        "body": 'fn make(s: &str) -> String { fmt!(s) }\n',
        "kind": "nonliteral",
    },
    {
        "name": "write_fmt_refused",
        "body": 'fn f(s: &str) { let _ = std.fmt.write_fmt(s); }\n',
        "kind": "write_fmt",
    },
]


def invoke(args):
    return subprocess.run(
        [str(BIN.relative_to(ROOT)).replace("\\", "/"), *map(str, args)],
        cwd=ROOT,
        capture_output=True,
        timeout=180,
    )


def output(proc):
    return (proc.stdout + proc.stderr).decode("utf-8", errors="replace")


def write_module(name, body):
    directory = BASE / name
    directory.mkdir(parents=True, exist_ok=True)
    manifest = (
        '[module]\npath = "example/f65/' + name + '"\nversion = "0.1.0"\ninfy = "2.0"\n\n'
        '[dependencies]\n"std" = "1.0"\n\n[profile]\noverflow = "panic"\n'
    )
    (directory / "MODULE.infy.toml").write_text(manifest, encoding="utf-8", newline="\n")
    (directory / "main.infy").write_text(PREFIX + body + "\nfn main() {}\n", encoding="utf-8", newline="\n")
    return directory


def log(lines):
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write("\n".join(lines) + "\n")
    print("\n".join(lines))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [
        f"{stamp} {'APPLY' if args.apply else 'DRYRUN'} F65 acceptance",
        f"PLAN {len(CASES)} release CLI cases",
    ]
    if not args.apply:
        lines.extend(f"PLAN {case['name']} kind={case['kind']}" for case in CASES)
        log(lines)
        return 0
    if not BIN.is_file():
        lines.append(f"FAIL missing release binary: {BIN}")
        log(lines)
        return 2

    results = []
    for case in CASES:
        module = write_module(case["name"], case["body"])
        rel = module.relative_to(ROOT).as_posix()
        checked = invoke(["check", rel])
        built = invoke(["build", rel])
        check_text = output(checked)
        build_text = output(built)
        check_codes = re.findall(r"error\[(E-\d{4})\]", check_text)
        build_codes = re.findall(r"error\[(E-\d{4})\]", build_text)
        generated = list(module.glob(".infy-build/**/*.c"))
        c_text = "\n".join(path.read_text(encoding="utf-8", errors="replace") for path in generated)
        if case["kind"] == "positive":
            ok = (
                checked.returncode == 0
                and built.returncode == 0
                and bool(generated)
                and "infy_fmt_run" in c_text
            )
        elif case["kind"] == "nonliteral":
            ok = (
                checked.returncode == 2
                and built.returncode == 2
                and check_codes == ["E-0181"]
                and build_codes == ["E-0181"]
                and NEW_HELP in check_text
                and NEW_HELP in build_text
                and "fmt_dynamic" not in check_text
                and "fmt_dynamic" not in build_text
            )
        else:
            ok = (
                checked.returncode == 2
                and built.returncode == 2
                and check_codes == ["E-0202"]
                and build_codes == ["E-0202"]
                and "没有运行时入口" in check_text
                and "没有运行时入口" in build_text
            )
        detail = f"check={checked.returncode}:{','.join(check_codes)} build={built.returncode}:{','.join(build_codes)} c_files={len(generated)}"
        results.append({"name": case["name"], "ok": ok, "detail": detail})
        lines.append(f"{'PASS' if ok else 'FAIL'} {case['name']}: {detail}")
        if not ok:
            lines.append(check_text[-3000:])
            lines.append(build_text[-3000:])

    failures = sum(not item["ok"] for item in results)
    lines.append(f"SUMMARY passed={len(results) - failures} failed={failures}")
    (BASE / "results.json").write_text(json.dumps(results, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    log(lines)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
