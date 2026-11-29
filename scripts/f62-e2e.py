#!/usr/bin/env python3
import argparse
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
BASE = ROOT / "target" / "scratch" / "f62-e2e"
LOG = ROOT / "logs" / "f62-e2e.log"
BIN = ROOT / "target" / "release" / ("infy.exe" if sys.platform == "win32" else "infy")

POSITIVE = [
    (
        "constructor_match_chain",
        '#![entry_chain = "C"]\n'
        'enum Q { X, Y(u32) }\n'
        'fn consume(n: u32) {}\n'
        'chain C {\n'
        '    let q = Q::Y(7u32);\n'
        '    consume(match (Q::Y(7u32)) { Q::Y(n) => n, Q::X => 0 });\n'
        '}\n',
        (".tag = 1u, .v = { .Y = { .a0 = UINT32_C(7) } }", "f->q =", ".v.Y.a0"),
        True,
    ),
    (
        "unit_variant_path",
        'enum Q { X, Y(u32) }\nfn make() -> Q { Q::X }\n',
        (".tag = 0u",),
        False,
    ),
    (
        "unit_variant_call",
        'enum Q { X, Y(u32) }\nfn make() -> Q { Q::X() }\n',
        (".tag = 0u",),
        False,
    ),
    (
        "unsuffixed_payload",
        'enum Q { X, Y(u32) }\nfn make() -> Q { Q::Y(7) }\n',
        (".a0 = UINT32_C(7)",),
        False,
    ),
    (
        "two_payloads",
        'enum Q { X, Y(u32, u64) }\nfn make() -> Q { Q::Y(7u32, 9u64) }\n',
        (".a0 = UINT32_C(7)", ".a1 = UINT64_C(9)"),
        False,
    ),
    (
        "builtin_some_regression",
        'fn make() -> Option<u32> { Some(7u32) }\n',
        (".val = UINT32_C(7)", ".some = 1u"),
        False,
    ),
]

NEGATIVE = [
    ("payload_width_mismatch", 'enum Q { X, Y(u32) }\nfn make() -> Q { Q::Y(7u64) }\n', "E-0110"),
    ("missing_payload", 'enum Q { X, Y(u32) }\nfn make() -> Q { Q::Y() }\n', "E-0900"),
    ("extra_payload", 'enum Q { X, Y(u32) }\nfn make() -> Q { Q::Y(1u32, 2u32) }\n', "E-0900"),
    ("named_payload", 'enum Q { X, Y(u32) }\nfn make() -> Q { Q::Y(n = 1u32) }\n', "E-0900"),
    ("unit_variant_argument", 'enum Q { X, Y(u32) }\nfn make() -> Q { Q::X(1u32) }\n', "E-0900"),
    ("unknown_variant", 'enum Q { X, Y(u32) }\nfn make() -> Q { Q::Nope(1u32) }\n', "E-0101"),
    ("unknown_owner", 'enum Q { X, Y(u32) }\nfn make() -> Q { Nope::Y(1u32) }\n', "E-0101"),
]


def output(proc):
    return (proc.stdout + proc.stderr).decode("utf-8", errors="replace")


def invoke(args):
    return subprocess.run([str(BIN), *map(str, args)], cwd=ROOT, capture_output=True, timeout=180)


def write_module(name, body):
    directory = BASE / name
    directory.mkdir(parents=True, exist_ok=True)
    manifest = (
        f'[module]\npath = "example/f62/{name}"\nversion = "0.1.0"\ninfy = "2.0"\n\n'
        '[dependencies]\n"std" = "1.0"\n\n[profile]\noverflow = "panic"\n'
    )
    (directory / "MODULE.infy.toml").write_text(manifest, encoding="utf-8", newline="\n")
    prefix = '#![infy_version = "2.0"]\n'
    if '#![entry_chain' in body:
        attribute, body = body.split('\n', 1)
        source = prefix + attribute + '\n\npackage case\n\n' + body + '\n'
    else:
        source = prefix + '\npackage case\n\n' + body + '\nfn main() { }\n'
    (directory / "main.infy").write_text(source, encoding="utf-8", newline="\n")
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
        f"{stamp} {'APPLY' if args.apply else 'DRYRUN'} F62 acceptance",
        f"PLAN {len(POSITIVE)} positive and {len(NEGATIVE)} negative release CLI cases",
        "PLAN constructor match runs in a real chain node; generated C must carry tag and union payload",
    ]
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

    for name, body, markers, run_chain in POSITIVE:
        module = write_module(name, body)
        rel = module.relative_to(ROOT).as_posix()
        checked = invoke(["check", rel])
        built = invoke(["build", rel])
        generated = list(module.glob(".infy-build/**/*.c"))
        c_text = "\n".join(path.read_text(encoding="utf-8", errors="replace") for path in generated)
        ran = invoke(["run", rel]) if run_chain else None
        ok = (
            checked.returncode == 0
            and built.returncode == 0
            and bool(generated)
            and all(marker in c_text for marker in markers)
            and (ran is None or ran.returncode == 0)
        )
        detail = f"check={checked.returncode} build={built.returncode} c_files={len(generated)}"
        if ran is not None:
            detail += f" run={ran.returncode}"
        results.append({"name": name, "ok": ok, "detail": detail})
        lines.append(f"{'PASS' if ok else 'FAIL'} {name}: {detail}")
        if not ok:
            lines.extend(output(proc)[-3000:] for proc in (checked, built, ran) if proc is not None)

    for name, body, code in NEGATIVE:
        module = write_module(name, body)
        rel = module.relative_to(ROOT).as_posix()
        checked = invoke(["check", rel])
        built = invoke(["build", rel])
        check_codes = re.findall(r"error\[(E-\d{4})\]", output(checked))
        build_codes = re.findall(r"error\[(E-\d{4})\]", output(built))
        ok = (
            checked.returncode == 2
            and built.returncode == 2
            and check_codes == [code]
            and build_codes == [code]
        )
        detail = f"check={checked.returncode}:{','.join(check_codes)} build={built.returncode}:{','.join(build_codes)}"
        results.append({"name": name, "ok": ok, "detail": detail})
        lines.append(f"{'PASS' if ok else 'FAIL'} {name}: {detail}")
        if not ok:
            lines.extend(output(proc)[-3000:] for proc in (checked, built))

    failures = sum(not item["ok"] for item in results)
    lines.append(f"SUMMARY passed={len(results) - failures} failed={failures}")
    (BASE / "results.json").write_text(json.dumps(results, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    log(lines)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
