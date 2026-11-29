#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F57 mutation probes; dry-run by default and restore exact source bytes."""
import datetime
import hashlib
import os
from pathlib import Path
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "f57-mutation-probe.log"
CODEGEN = ROOT / "src" / "codegen.rs"
RUNTIME = ROOT / "runtime" / "infy_rt.c"
TEST = "codegen::tests::shifts_use_width_specific_runtime_entries"
MUTATIONS = [
    ("codegen_hardcodes_64_bit_helper", TEST, CODEGEN,
     ('"(({cast})(infy_{operation}_{operand}{width}(({cast})({}), (uint32_t)({}), {})))"',
      '"(({cast})(infy_{operation}_{operand}64(({cast})({}), (uint32_t)({}), {})))"'), "rust"),
    ("signed_shift_width_guard_is_disabled", "", RUNTIME,
     ('    if (n >= width##u) { infy_panic(R_SHIFT_WIDTH, "shift amount >= width (§4.12)", l); return 0; } \\\n    uint##width##_t u',
      '    if (0) { infy_panic(R_SHIFT_WIDTH, "shift amount >= width (§4.12)", l); return 0; } \\\n    uint##width##_t u'), "c"),
    ("signed_right_shift_becomes_logical", "", RUNTIME,
     ('    if (v < 0) return (int##width##_t)(-(int64_t)((uint##width##_t)~u >> n) - 1); \\',
      '    if (0) return (int##width##_t)(-(int64_t)((uint##width##_t)~u >> n) - 1); \\'), "c"),
]


def atomic_write(path, data):
    tmp = path.with_name(path.name + ".f57-mutation.tmp")
    try:
        tmp.write_bytes(data)
        os.replace(tmp, path)
    finally:
        try:
            tmp.unlink()
        except FileNotFoundError:
            pass


def rust_test():
    return subprocess.run(["cargo", "test", "--offline", "--lib", "-j", "1", TEST, "--", "--exact"],
                          cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=600)


def c_test():
    exe = ROOT / "target" / "scratch" / "f57-mutation-rt.exe"
    exe.parent.mkdir(parents=True, exist_ok=True)
    built = subprocess.run(["gcc", "-std=c11", "-O1", "-Wall", "-Wextra", "runtime/infy_rt.c",
                            "runtime/test_rt.c", "-o", "target/scratch/f57-mutation-rt.exe"],
                           cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300)
    if built.returncode != 0:
        return built
    return subprocess.run([str(exe)], cwd=exe.parent, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, timeout=300)


def log(lines):
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write("\n".join(lines) + "\n")
    print("\n".join(lines))


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F57 mutation probes"]
    lines.extend(f"PLAN {name}: designated test/harness must fail" for name, *_ in MUTATIONS)
    if not apply:
        log(lines)
        return 0
    originals = {path: path.read_bytes() for path in dict.fromkeys(item[2] for item in MUTATIONS)}
    digests = {path: hashlib.sha256(data).hexdigest() for path, data in originals.items()}
    crlfs = {path: data.count(b"\r\n") for path, data in originals.items()}
    failures = 0
    try:
        for name, test, target, (old, new), kind in MUTATIONS:
            original = originals[target]
            text = original.decode("utf-8")
            count = text.count(old)
            if count != 1:
                lines.append(f"FAIL {name}: anchor count={count}")
                failures += 1
                continue
            atomic_write(target, text.replace(old, new, 1).encode("utf-8"))
            proc = rust_test() if kind == "rust" else c_test()
            out = proc.stdout.decode("utf-8", errors="replace")
            expected = "test result: FAILED" in out and "1 failed;" in out if kind == "rust" else "0 failures" not in out and "assertions," in out
            ok = proc.returncode != 0 and expected
            lines.append(f"{'PASS' if ok else 'FAIL'} {name}: rc={proc.returncode}")
            if not ok:
                lines.append(out[-4000:])
                failures += 1
            atomic_write(target, original)
            if target.read_bytes() != original:
                lines.append(f"FAIL {name}: restore mismatch: {target}")
                return 1
    finally:
        for target, original in originals.items():
            atomic_write(target, original)
    for target, original in originals.items():
        restored = target.read_bytes()
        if (restored != original or hashlib.sha256(restored).hexdigest() != digests[target]
                or restored.count(b"\r\n") != crlfs[target]):
            lines.append(f"FAIL final restore mismatch: {target}")
            failures += 1
    proc = rust_test()
    rust_out = proc.stdout.decode("utf-8", errors="replace")
    rust_ok = proc.returncode == 0 and "1 passed; 0 failed" in rust_out
    lines.append(f"{'PASS' if rust_ok else 'FAIL'} rust control: rc={proc.returncode}")
    if not rust_ok:
        lines.append(rust_out[-4000:])
        failures += 1
    proc = c_test()
    c_out = proc.stdout.decode("utf-8", errors="replace")
    c_ok = proc.returncode == 0 and "0 failures" in c_out
    lines.append(f"{'PASS' if c_ok else 'FAIL'} C control: rc={proc.returncode}")
    if not c_ok:
        lines.append(c_out[-4000:])
        failures += 1
    for target, data in originals.items():
        lines.append(f"RESTORE {target.name}=sha256:{digests[target]} crlf:{crlfs[target]}")
    lines.append(f"SUMMARY probes={len(MUTATIONS)} failures={failures}")
    log(lines)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
