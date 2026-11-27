#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F41 release-binary acceptance. Dry-run by default; --apply writes target/scratch fixtures."""
import datetime
import pathlib
import re
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = pathlib.Path(__file__).resolve().parent.parent
BASE = ROOT / "target" / "scratch" / "f41-e2e"
LOG = ROOT / "logs" / "f41-e2e.log"
BIN = ROOT / "target" / "release" / "infy.exe"
PREFIX = '#![infy_version = "2.0"]\n\npackage embed\n\n'
CASES = [
    ("upcast", PREFIX + 'trait Shape { fn area(&self) -> f32; }\nstruct Sq { side: f32 }\nimpl Shape for Sq { fn area(&self) -> f32 { 1.0f32 } }\nfn f() { let s: dyn Shape = Sq { side: 1.0f32 }; }\nfn main() {}\n'),
    ("no_impl", PREFIX + 'trait Shape { fn area(&self) -> f32; }\nstruct Sq { side: f32 }\nfn f() { let s: dyn Shape = Sq { side: 1.0f32 }; }\nfn main() {}\n'),
    ("object_unsafe", PREFIX + 'trait Generic { fn make<T>(&self) -> u32; }\nstruct S {}\nimpl Generic for S { fn make<T>(&self) -> u32 { 0 } }\nfn f() { let s: dyn Generic = S {}; }\nfn main() {}\n'),
    ("by_value_self", PREFIX + 'trait Dispatch { fn take(self) -> u32; }\nstruct S {}\nimpl Dispatch for S { fn take(self) -> u32 { 0 } }\nfn f() { let s: dyn Dispatch = S {}; }\nfn main() {}\n'),
    ("named_self", PREFIX + 'trait Dispatch { fn same(x: Self) -> u32; }\nstruct S {}\nimpl Dispatch for S { fn same(x: S) -> u32 { 0 } }\nfn f() { let s: dyn Dispatch = S {}; }\nfn main() {}\n'),
    ("self_return", PREFIX + 'trait Dispatch { fn make() -> Self; }\nstruct S {}\nimpl Dispatch for S { fn make() -> S { S {} } }\nfn f() { let s: dyn Dispatch = S {}; }\nfn main() {}\n'),
    ("no_receiver", PREFIX + 'trait Dispatch { fn create() -> u32; }\nstruct S {}\nimpl Dispatch for S { fn create() -> u32 { 0 } }\nfn f() { let s: dyn Dispatch = S {}; }\nfn main() {}\n'),
    ("not_a_trait", PREFIX + 'struct Shape { side: f32 }\nfn f() { let s: dyn Shape = Shape { side: 1.0f32 }; }\nfn main() {}\n'),
]


def run(rel, command):
    p = subprocess.run([str(BIN.relative_to(ROOT)).replace("\\", "/"), command, rel], cwd=ROOT,
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return p.returncode, p.stdout.decode("utf-8", "replace")


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = ["%s %s cases=%d" % (stamp, "APPLY" if apply else "DRYRUN", len(CASES))]
    if not BIN.is_file():
        lines.append("FAIL missing " + str(BIN))
        with open(LOG, "a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 2
    if not apply:
        for name, _ in CASES:
            lines.append("PLAN " + name)
        lines.append("PLAN upcast build rc=6 clauses=§4.1/§7.7.7 no-E-code")
        with open(LOG, "a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0
    fails = 0
    for name, source in CASES:
        d = BASE / name
        (d / "core" / "embed").mkdir(parents=True, exist_ok=True)
        (d / "MODULE.infy.toml").write_text(
            '[module]\npath    = "example/embed"\nversion = "0.1.0"\ninfy    = "2.0"\n\n'
            '[dependencies]\n"std" = "1.0"\n\n[profile]\noverflow = "panic"\n',
            encoding="utf-8", newline="\n")
        (d / "core" / "embed" / "mod.infy").write_text(source, encoding="utf-8", newline="\n")
        rel = (pathlib.Path("target") / "scratch" / "f41-e2e" / name).as_posix()
        rc, out = run(rel, "check")
        codes = re.findall(r"error\[(E-\d{4})\]", out)
        if name == "upcast":
            ok = rc == 0 and not codes
        elif name == "no_impl":
            ok = rc == 2 and codes == ["E-0110"] and "声明 dyn Shape，实际 Sq" in out
        elif name == "object_unsafe":
            ok = rc == 2 and codes == ["E-0167"] and "dyn Generic::make" in out
        elif name in {"by_value_self", "named_self", "self_return", "no_receiver"}:
            method = {"by_value_self": "take", "named_self": "same", "self_return": "make", "no_receiver": "create"}[name]
            ok = rc == 2 and codes == ["E-0167"] and f"dyn Dispatch::{method}" in out
        elif name == "not_a_trait":
            ok = rc == 2 and codes == ["E-0131"]
        else:
            ok = False
        fails += 0 if ok else 1
        lines.append("%s check %s rc=%d codes=%s" % ("PASS" if ok else "FAIL", name, rc, ",".join(codes)))
        if not ok:
            lines.append(out.rstrip())
        if name == "upcast" and ok:
            rc, out = run(rel, "build")
            ok = rc == 6 and "§4.1" in out and "§7.7.7" in out and "vtable" in out and "D-50(c)" in out and "E-0" not in out
            fails += 0 if ok else 1
            lines.append("%s build upcast rc=%d clauses=§4.1/§7.7.7 no-E-code" % ("PASS" if ok else "FAIL", rc))
            if not ok:
                lines.append(out.rstrip())
    with open(LOG, "a", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
