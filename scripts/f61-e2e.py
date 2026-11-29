#!/usr/bin/env python3
import argparse
import datetime
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
BASE = ROOT / "target" / "scratch" / "f61-e2e"
LOG = ROOT / "logs" / "f61-e2e.log"
BIN = ROOT / "target" / "release" / ("infy.exe" if sys.platform == "win32" else "infy")
MANIFEST = ('[module]\npath = "example/f61"\nversion = "0.1.0"\ninfy = "2.0"\n\n'
            '[dependencies]\n"std" = "1.0"\n\n[profile]\noverflow = "panic"\n')
PAIRS = [
    (
        "foreign_owner",
        'enum Q { X, Y(u32) }\nenum R { Z(u32) }\nfn g(q: Q) -> u32 { match (q) { R::Z(n) => n, _ => 0 } }',
        'enum Q { X, Y(u32) }\nenum R { Z(u32) }\nfn g(r: R) -> u32 { match (r) { R::Z(n) => n } }',
        "枚举 `R` 不属于 scrutinee 类型 Q",
    ),
    (
        "unknown_owner",
        'enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { Nope::Z(n) => n, _ => 0 } }',
        'enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { Q::X => 0, Q::Y(n) => n } }',
        "未知枚举 `Nope`",
    ),
    (
        "unknown_variant",
        'enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { Q::Nope(n) => n, _ => 0 } }',
        'enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { Q::X => 0, Q::Y(n) => n } }',
        "枚举 `Q` 没有变体 `Nope`",
    ),
    (
        "builtin_on_wrong_type",
        'fn g(x: u32) -> u32 { match (x) { Some(n) => n, _ => 0 } }',
        'fn g(x: Option<u32>) -> u32 { match (x) { Some(n) => n, None => 0 } }',
        "构造器 `Some` 不能匹配 scrutinee 类型 u32",
    ),
    (
        "struct_on_non_struct",
        'struct P { a: u32 }\nenum Q { X }\nfn g(q: Q) -> u32 { match (q) { P { a } => a, _ => 0 } }',
        'struct P { a: u32 }\nfn g(p: P) -> u32 { match (p) { P { a } => a, _ => 0 } }',
        "结构体 `P` 不属于 scrutinee 类型 Q",
    ),
]
EXTRA_BAD = [
    ("none_on_u32", 'fn g(x: u32) -> u32 { match (x) { None => 0, _ => 1 } }', "构造器 `None` 不能匹配 scrutinee 类型 u32"),
    ("ok_on_option", 'fn g(x: Option<u32>) -> u32 { match (x) { Ok(n) => n, _ => 0 } }', "构造器 `Ok` 不能匹配 scrutinee 类型 Option<u32>"),
    ("err_on_option", 'fn g(x: Option<u32>) -> u32 { match (x) { Err(n) => n, _ => 0 } }', "构造器 `Err` 不能匹配 scrutinee 类型 Option<u32>"),
    ("unknown_struct", 'enum Q { X }\nfn g(q: Q) -> u32 { match (q) { P { a } => a, _ => 0 } }', "未知结构体 `P`"),
    ("unknown_unit_variant", 'enum Q { X }\nfn g(q: Q) -> u32 { match (q) { Q::Nope => 0, _ => 1 } }', "枚举 `Q` 没有变体 `Nope`"),
    ("foreign_unit_variant", 'enum Q { X }\nenum R { Z }\nfn g(q: Q) -> u32 { match (q) { R::Z => 0, _ => 1 } }', "枚举 `R` 不属于 scrutinee 类型 Q"),
    ("foreign_constructor_at_pattern", 'enum Q { X, Y(u32) }\nenum R { Z(u32) }\nfn g(q: Q) -> u32 { match (q) { whole @ R::Z(n) => n, _ => 0 } }', "枚举 `R` 不属于 scrutinee 类型 Q"),
    ("foreign_constructor_empty_arm", 'enum Q { X, Y(u32) }\nenum R { Z(u32) }\nfn g(q: Q) -> u32 { match (q) { R::Z(n) => {}, _ => 0 } }', "枚举 `R` 不属于 scrutinee 类型 Q"),
]
EXTRA_GOOD = [
    ("result_ok", 'fn g(x: Result<u32, u32>) -> u32 { match (x) { Ok(n) => n, Err(e) => e } }'),
    ("result_err", 'fn g(x: Result<u32, u32>) -> u32 { match (x) { Ok(n) => n, Err(e) => e } }'),
    ("unit_variant", 'enum Q { X }\nfn g(q: Q) -> u32 { match (q) { Q::X => 0 } }'),
    ("at_pattern", 'enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { Q::X => 0, whole @ Q::Y(n) => n } }'),
    ("named_variant_fields", 'enum Q { X, Y { a: u32, b: u32 } }\nfn g(q: Q) -> u32 { match (q) { Q::X => 0, Q::Y { a, b } => a } }'),
    ("exhaustive_at_patterns", 'enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { whole @ Q::X => 0, whole @ Q::Y(n) => n } }'),
]


def output(proc):
    return (proc.stdout + proc.stderr).decode("utf-8", errors="replace")


def invoke(args):
    return subprocess.run([str(BIN), *map(str, args)], cwd=ROOT, capture_output=True, timeout=180)


def write_module(name, body, allow_w0070=False):
    directory = BASE / name
    directory.mkdir(parents=True, exist_ok=True)
    manifest = MANIFEST + ('\n[lints]\nW-0070 = "allow"\n' if allow_w0070 else "")
    (directory / "MODULE.infy.toml").write_text(manifest, encoding="utf-8", newline="\n")
    (directory / "main.infy").write_text(
        '#![infy_version = "2.0"]\n\npackage case\n\n' + body + '\nfn main() { }\n',
        encoding="utf-8", newline="\n",
    )
    return directory.relative_to(ROOT).as_posix()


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
    lines = [f"{stamp} {'APPLY' if args.apply else 'DRYRUN'} F61 acceptance",
             "PLAN five mismatch/matching pairs plus unit/builtin/struct regressions through release check and build",
             "BOUNDARY matching pairs are check-only; struct-pattern C generation remains outside F61"]
    if not args.apply:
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

    for name, bad, good, reason in PAIRS:
        for variant, body in [("bad", bad), ("good", good)]:
            rel = write_module(f"{name}_{variant}", body, variant == "good" and name == "struct_on_non_struct")
            commands = ("check", "build") if variant == "bad" else ("check",)
            for command in commands:
                proc = invoke([command, rel])
                text = output(proc)
                codes = re.findall(r"error\[(E-\d{4})\]", text)
                if variant == "bad":
                    ok = (proc.returncode == 2 and codes == ["E-0075"]
                          and "模式与 scrutinee 类型不匹配" in text and reason in text
                          and "E-0101" not in text and "E-0110" not in text)
                else:
                    ok = proc.returncode == 0 and not codes
                results.append({"name": f"{name}_{variant}_{command}", "ok": ok})
                lines.append(f"{'PASS' if ok else 'FAIL'} {name}_{variant}_{command}: exit={proc.returncode} codes={codes}")
                if not ok:
                    lines.append(text[-3000:])

    for name, body, reason in EXTRA_BAD:
        rel = write_module(name, body)
        proc = invoke(["check", rel])
        text = output(proc)
        codes = re.findall(r"error\[(E-\d{4})\]", text)
        ok = (proc.returncode == 2 and codes == ["E-0075"] and reason in text
              and "E-0101" not in text and "E-0110" not in text)
        results.append({"name": name, "ok": ok})
        lines.append(f"{'PASS' if ok else 'FAIL'} {name}: exit={proc.returncode} codes={codes}")
        if not ok:
            lines.append(text[-3000:])

    for name, body in EXTRA_GOOD:
        rel = write_module(name, body)
        proc = invoke(["check", rel])
        text = output(proc)
        codes = re.findall(r"error\[(E-\d{4})\]", text)
        ok = proc.returncode == 0 and not codes
        results.append({"name": f"{name}_check", "ok": ok})
        lines.append(f"{'PASS' if ok else 'FAIL'} {name}_check: exit={proc.returncode} codes={codes}")
        if not ok:
            lines.append(text[-3000:])

    failures = sum(not item["ok"] for item in results)
    lines.append(f"SUMMARY passed={len(results) - failures} failed={failures}")
    (BASE / "results.json").write_text(json.dumps(results, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    log(lines)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
