#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F49 acceptance: stage-[4] type keys, deterministic expansion, and the F35 boundary."""
import datetime
from pathlib import Path
import re
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
BASE = ROOT / "target" / "scratch" / "f49-e2e"
LOG = ROOT / "logs" / "f49-e2e.log"
BIN = ROOT / "target" / "release" / ("infy.exe" if sys.platform == "win32" else "infy")
TYPE_TEST = "sema::tests::derived_literals_keep_distinct_types_on_the_same_source_range"
IDENTITY_TEST = "derive::tests::generated_node_generations_are_unique_and_deterministic_across_files"
CODEGEN_TEST = "codegen::tests::impl_methods_with_shared_coordinates_pair_bodies_by_full_span"


def run(command, cwd=ROOT, timeout=600):
    p = subprocess.run(command, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=timeout)
    return p.returncode, p.stdout.decode("utf-8", errors="replace")


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F49 acceptance"]
    lines.append(f"PLAN {TYPE_TEST}: 1 passed / 0 failed")
    lines.append(f"PLAN {IDENTITY_TEST}: 1 passed / 0 failed")
    lines.append(f"PLAN {CODEGEN_TEST}: 1 passed / 0 failed")
    lines.append("PLAN release expand --stage derive: byte-identical across two runs")
    lines.append("PLAN release Debug derive check/build: still blocked by F35, never fake success")
    if not apply:
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0

    failures = 0
    for test in (TYPE_TEST, IDENTITY_TEST, CODEGEN_TEST):
        rc, out = run(["cargo", "test", "--offline", "--lib", "-j", "1", test, "--", "--exact"])
        ok = rc == 0 and "1 passed; 0 failed" in out and test in out
        lines.append(f"{'PASS' if ok else 'FAIL'} {test}: rc={rc}")
        if not ok:
            lines.append(out[-4000:])
            failures += 1

    if not BIN.is_file():
        lines.append(f"FAIL missing release binary: {BIN}")
        failures += 1
    else:
        hasfield = BASE / "hasfield"
        debug = BASE / "debug"
        for directory in (hasfield, debug):
            (directory / "core" / "f49").mkdir(parents=True, exist_ok=True)
            (directory / "MODULE.infy.toml").write_text(
                '[module]\npath    = "example/f49"\nversion = "0.1.0"\ninfy    = "2.0"\n\n'
                '[dependencies]\n"std" = "1.0"\n\n[profile]\noverflow = "panic"\n',
                encoding="utf-8", newline="\n",
            )
        (hasfield / "core" / "f49" / "mod.infy").write_text(
            '#![infy_version = "2.0"]\n\npackage f49\n\n'
            '#[derive(HasField)]\nstruct S { a: u32, b: bool }\n',
            encoding="utf-8", newline="\n",
        )
        (debug / "core" / "f49" / "mod.infy").write_text(
            '#![infy_version = "2.0"]\n\npackage f49\n\n'
            '#[derive(Debug)]\npub struct Job { pub id: u32 }\n',
            encoding="utf-8", newline="\n",
        )
        binary = BIN.relative_to(ROOT).as_posix()
        rel = BASE.relative_to(ROOT).as_posix() + "/hasfield"
        rc1, out1 = run([binary, "expand", rel, "--stage", "derive"])
        rc2, out2 = run([binary, "expand", rel, "--stage", "derive"])
        markers = ("impl HasField for S", "__hasfield_field_count", "__hasfield_field_name")
        ok = rc1 == rc2 == 0 and out1 == out2 and all(marker in out1 for marker in markers)
        lines.append(f"{'PASS' if ok else 'FAIL'} deterministic derive expansion: rc={rc1}/{rc2} bytes={len(out1.encode('utf-8'))}")
        if not ok:
            lines.append(out1[-4000:])
            failures += 1

        rel = BASE.relative_to(ROOT).as_posix() + "/debug"
        for command in ("check", "build"):
            rc, out = run([binary, command, rel])
            codes = re.findall(r"error\[(E-\d{4})\]", out)
            ok = rc == 2 and "E-0101" in codes
            lines.append(f"{'PASS' if ok else 'FAIL'} F35 boundary {command}: rc={rc} codes={','.join(codes)}")
            if not ok:
                lines.append(out[-4000:])
                failures += 1

    lines.append(f"SUMMARY failures={failures}")
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
