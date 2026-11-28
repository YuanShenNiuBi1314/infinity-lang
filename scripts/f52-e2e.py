#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F52 release acceptance; dry-run by default, --apply writes only target/scratch and logs."""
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
BASE = ROOT / "target" / "scratch" / "f52-e2e"
LOG = ROOT / "logs" / "f52-e2e.log"
BIN = ROOT / "target" / "release" / ("infy.exe" if sys.platform == "win32" else "infy")
MANIFEST = ('[module]\npath    = "example/f52"\nversion = "0.1.0"\ninfy    = "2.0"\n\n'
            '[dependencies]\n"std" = "1.0"\n\n[profile]\noverflow = "panic"\n')
CASES = {
    "forward": ('struct S { pub a: [u32; N] }\nconst N: u32 = 4;\n', 4),
    "chained": ('struct S { pub a: [u32; B] }\nconst A: u32 = 4;\nconst B: u32 = A + 2;\n', 6),
}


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
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F52 acceptance"]
    lines.extend([
        "PLAN forward and chained const array lengths check/build and emit exact C layouts",
        "PLAN cross-package same-named constants emit the checked package symbols",
        "PLAN divide-by-zero and unknown array length each emit one root diagnostic",
        "PLAN cyclic const initializers fail explicitly without hanging",
    ])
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

    for name, (body, length) in CASES.items():
        module = write_module(name, body)
        rel = module.relative_to(ROOT).as_posix()
        checked = invoke(["check", rel])
        built = invoke(["build", rel])
        generated = list(module.glob(".infy-build/**/*.c"))
        text = generated[0].read_text(encoding="utf-8") if len(generated) == 1 else ""
        ok = (checked.returncode == 0 and built.returncode == 0 and len(generated) == 1
              and re.search(rf"\ba\[{length}\]", text) is not None
              and re.search(rf"sizeof\(infy_example_f52_S\)\s*==\s*{length * 4}u", text) is not None)
        record(f"{name} const layout", ok,
               f"check={checked.returncode} build={built.returncode} c_files={len(generated)} length={length}")
        if not ok:
            lines.append(output(checked)[-3000:])
            lines.append(output(built)[-3000:])

    module = write_module(
        "cross_package",
        'const N: u32 = 7;\n'
        'struct S { pub a: [u32; N] }\n'
        'fn local() -> u32 { N }\n'
        'fn remote() -> u32 { other::N }\n',
    )
    other = module / "other"
    other.mkdir()
    (other / "main.infy").write_text(
        '#![infy_version = "2.0"]\n\npackage other\n\nconst N: u32 = 4;\n',
        encoding="utf-8", newline="\n",
    )
    rel = module.relative_to(ROOT).as_posix()
    checked = invoke(["check", rel])
    built = invoke(["build", rel])
    generated = list(module.glob(".infy-build/**/*.c"))
    text = generated[0].read_text(encoding="utf-8") if len(generated) == 1 else ""
    ok = (checked.returncode == 0 and built.returncode == 0 and len(generated) == 1
          and re.search(r"infy_example_f52_local\(void\)\s*\{\s*return infy_example_f52_N;", text) is not None
          and re.search(r"infy_example_f52_remote\(void\)\s*\{\s*return infy_example_f52_other_N;", text) is not None)
    record("cross-package const symbols", ok,
           f"check={checked.returncode} build={built.returncode} c_files={len(generated)}")
    if not ok:
        lines.append(output(checked)[-3000:])
        lines.append(output(built)[-3000:])

    for name, body, code in (
        ("divide_by_zero", 'struct S { pub a: [u32; 1 / 0] }\n', "E-0062"),
        ("unknown_length", 'struct S { pub a: [u32; NOPE] }\n', "E-0131"),
    ):
        module = write_module(name, body)
        rel = module.relative_to(ROOT).as_posix()
        checked = invoke(["check", rel])
        built = invoke(["build", rel])
        check_codes = re.findall(r"error\[(E-\d{4})\]", output(checked))
        build_codes = re.findall(r"error\[(E-\d{4})\]", output(built))
        ok = (checked.returncode == 2 and built.returncode == 2
              and check_codes == [code] and build_codes == [code])
        record(f"{name} single diagnostic", ok,
               f"check={checked.returncode}:{','.join(check_codes)} build={built.returncode}:{','.join(build_codes)}")
        if not ok:
            lines.append(output(checked)[-3000:])
            lines.append(output(built)[-3000:])

    module = write_module("cycle", 'const A: u32 = B;\nconst B: u32 = A;\n')
    checked = invoke(["check", module.relative_to(ROOT).as_posix()])
    codes = re.findall(r"error\[(E-\d{4})\]", output(checked))
    ok = checked.returncode == 2 and codes == ["E-0060", "E-0060"]
    record("cyclic const explicit failure", ok, f"check={checked.returncode} codes={','.join(codes)}")
    if not ok:
        lines.append(output(checked)[-3000:])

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
