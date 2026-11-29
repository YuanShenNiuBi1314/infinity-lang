#!/usr/bin/env python3
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "verify-f60.py.log"
SCRATCH = ROOT / "target" / "scratch"
MUTATIONS = [
    {
        "name": "rust-opcode-decodes-as-ret",
        "path": ROOT / "src" / "ifbc.rs",
        "old": b"0x6A => Op::RetConst,",
        "new": b"0x6A => Op::Ret,",
        "command": ["cargo", "test", "--offline", "--lib", "-j", "1", "f60_ret_const_is_one_terminating_typed_instruction"],
        "cwd": ROOT,
    },
    {
        "name": "rust-loader-skips-literal-check",
        "path": ROOT / "src" / "ifbc.rs",
        "old": b"if ins.op == Op::RetConst {",
        "new": b"if false && ins.op == Op::RetConst {",
        "command": ["cargo", "test", "--offline", "--lib", "-j", "1", "f60_ret_const_accepts_scalar_literals_and_checks_load_boundaries"],
        "cwd": ROOT,
    },
    {
        "name": "c-vm-constructs-string-for-int",
        "path": ROOT / "runtime" / "infy_ifbc.c",
        "old": b"value = out ? infy_dyn_int(integer) : (InfyDyn*)1;",
        "new": b'value = out ? infy_dyn_str((InfyStr){"42", 2}) : (InfyDyn*)1;',
        "command": [str(SCRATCH / "ifbc_real_f60.exe")],
        "cwd": SCRATCH,
    },
]
CONTROLS = [
    (["cargo", "test", "--offline", "--lib", "-j", "1", "f60_"], ROOT),
    ([str(SCRATCH / "ifbc_real_f60.exe")], SCRATCH),
]


def record(event, **fields):
    entry = {"time": time.strftime("%Y-%m-%dT%H:%M:%S"), "event": event, **fields}
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(entry, ensure_ascii=False) + "\n")


def fingerprint(data):
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(), "crlf": data.count(b"\r\n")}


def run(command, cwd):
    p = subprocess.run(command, cwd=cwd, text=True, encoding="utf-8", errors="replace", capture_output=True)
    output = (p.stdout + p.stderr)[-6000:]
    record("command", command=command, cwd=str(cwd), exit=p.returncode, output=output)
    return p.returncode


def atomic_replace(path, data):
    for _ in range(3):
        fd, name = tempfile.mkstemp(prefix=path.name + ".f60-", dir=path.parent)
        try:
            with os.fdopen(fd, "wb") as f:
                f.write(data)
                f.flush()
                os.fsync(f.fileno())
            shutil.copymode(path, name)
            os.replace(name, path)
        finally:
            if os.path.exists(name):
                os.unlink(name)
        if path.read_bytes() == data:
            return
    raise OSError(f"atomic replacement did not read back exactly: {path}")


def read_exact(path, expected):
    for _ in range(5):
        data = path.read_bytes()
        if data == expected:
            return data
        time.sleep(0.02)
    return path.read_bytes()


def build_c():
    SCRATCH.mkdir(parents=True, exist_ok=True)
    return run([
        "gcc", "-std=c11", "-O1", "-Wall", "-Wextra",
        "runtime/infy_ifbc.c", "runtime/infy_dyn.c", "runtime/test_ifbc.c",
        "runtime/test_ifbc_stubs.c", "-o", "target/scratch/ifbc_real_f60.exe",
    ], ROOT)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    LOG.parent.mkdir(parents=True, exist_ok=True)
    record("start", apply=args.apply)
    originals = {}
    for mutation in MUTATIONS:
        data = mutation["path"].read_bytes()
        originals[mutation["path"]] = data
        if data.count(mutation["old"]) != 1:
            record("anchor-rejected", name=mutation["name"], count=data.count(mutation["old"]))
            return 2
        if args.apply:
            record("mutation-planned", name=mutation["name"], before=fingerprint(data))
        else:
            record("dry-run-mutation", name=mutation["name"], before=fingerprint(data))
    if not args.apply:
        record("finish", result="dry-run: no source bytes changed")
        print("dry-run: 3 mutations planned; no source bytes changed")
        return 0

    if build_c() != 0:
        record("finish", result="C control build failed")
        return 1
    for command, cwd in CONTROLS:
        if run(command, cwd) != 0:
            record("finish", result="control failed before mutation")
            return 1

    failed_mutations = []
    try:
        for mutation in MUTATIONS:
            path = mutation["path"]
            original = originals[path]
            current = path.read_bytes()
            if current != original:
                record("restore-rejected", name=mutation["name"], reason="source changed after baseline")
                return 2
            mutated = original.replace(mutation["old"], mutation["new"], 1)
            atomic_replace(path, mutated)
            record("mutation-applied", name=mutation["name"], after=fingerprint(read_exact(path, mutated)))
            if path.suffix == ".c":
                build_rc = build_c()
                rc = run(mutation["command"], mutation["cwd"]) if build_rc == 0 else None
                killed = build_rc == 0 and rc != 0
            else:
                rc = run(mutation["command"], mutation["cwd"])
                killed = rc != 0
            record("mutation-result", name=mutation["name"], exit=rc, killed=killed)
            if not killed:
                failed_mutations.append(mutation["name"])
            atomic_replace(path, original)
            restored = read_exact(path, original)
            record("mutation-restored", name=mutation["name"], restored=fingerprint(restored), exact=restored == original)
            if restored != original:
                return 2
            control_idx = 0 if path.suffix == ".rs" else 1
            if path.suffix == ".c" and build_c() != 0:
                record("finish", result="C control rebuild failed after restore")
                return 1
            if run(CONTROLS[control_idx][0], CONTROLS[control_idx][1]) != 0:
                record("finish", result="control failed after restore")
                return 1
    finally:
        for path, original in originals.items():
            if path.read_bytes() != original:
                atomic_replace(path, original)
                record("finally-restored", path=str(path), restored=fingerprint(original), exact=path.read_bytes() == original)

    for path, original in originals.items():
        if path.read_bytes() != original:
            record("finish", result="byte restoration failed")
            return 2
    for command, cwd in CONTROLS:
        if run(command, cwd) != 0:
            record("finish", result="final control failed")
            return 1
    result = "all mutations killed" if not failed_mutations else "surviving mutations: " + ", ".join(failed_mutations)
    record("finish", result=result)
    print(result)
    return 1 if failed_mutations else 0


if __name__ == "__main__":
    sys.exit(main())
