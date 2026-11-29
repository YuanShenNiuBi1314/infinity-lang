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
LOG = ROOT / "logs" / "f65-mutation-probe.log"
CODES = ROOT / "src" / "codes.rs"
SEMA = ROOT / "src" / "sema.rs"
CODES_TEST = ["cargo", "test", "--offline", "--lib", "-j", "1", "codes::tests::e0181_help_does_not_advertise_an_unimplemented_api", "--", "--nocapture"]
SEMA_TEST = ["cargo", "test", "--offline", "--lib", "-j", "1", "sema::tests::nonliteral_fmt_diagnostic_explains_the_supported_alternative", "--", "--nocapture"]
NEW_HELP = "改用字符串字面量格式串（本实现未提供动态格式串入口）"
OLD_HELP = "改字面量，或显式 `fmt_dynamic`（放弃编译期校验）"
MUTATIONS = [
    {
        "name": "code-table-advertises-missing-api",
        "path": CODES,
        "old": f'help: "{NEW_HELP}",'.encode("utf-8"),
        "new": f'help: "{OLD_HELP}",'.encode("utf-8"),
        "command": CODES_TEST,
    },
    {
        "name": "sema-advertises-missing-api",
        "path": SEMA,
        "old": (
            'Some("§10.11：格式串在编译期解析；本实现仅支持字符串字面量格式串".into()),\n'
            f'                    Some("{NEW_HELP}".into()),'
        ).encode("utf-8"),
        "new": (
            'Some("§10.11：格式串在编译期解析，非字面量要显式改用 `fmt_dynamic`".into()),\n'
            f'                    Some("{OLD_HELP}".into()),'
        ).encode("utf-8"),
        "command": SEMA_TEST,
    },
]


def record(event, **fields):
    entry = {"time": time.strftime("%Y-%m-%dT%H:%M:%S"), "event": event, **fields}
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write(json.dumps(entry, ensure_ascii=False) + "\n")


def fingerprint(data):
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(), "crlf": data.count(b"\r\n")}


def run(command):
    proc = subprocess.run(command, cwd=ROOT, text=True, encoding="utf-8", errors="replace", capture_output=True, timeout=300)
    text = (proc.stdout + proc.stderr)[-6000:]
    record("command", command=command, exit=proc.returncode, output=text)
    return proc.returncode


def atomic_replace(path, data):
    for _ in range(3):
        fd, name = tempfile.mkstemp(prefix=path.name + ".f65-", dir=path.parent)
        try:
            with os.fdopen(fd, "wb") as stream:
                stream.write(data)
                stream.flush()
                os.fsync(stream.fileno())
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


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    LOG.parent.mkdir(parents=True, exist_ok=True)
    record("start", apply=args.apply)
    originals = {}
    for mutation in MUTATIONS:
        path = mutation["path"]
        data = path.read_bytes()
        originals[path] = data
        count = data.count(mutation["old"])
        record("anchor-check", name=mutation["name"], count=count, before=fingerprint(data))
        if count != 1:
            record("finish", result=f"anchor rejected: {mutation['name']} count={count}")
            return 2
    if not args.apply:
        record("finish", result="dry-run: no source bytes changed")
        print(f"dry-run: {len(MUTATIONS)} mutations planned; no source bytes changed")
        return 0

    for command in (CODES_TEST, SEMA_TEST):
        if run(command) != 0:
            record("finish", result="control failed before mutation")
            return 1

    survivors = []
    try:
        for mutation in MUTATIONS:
            path = mutation["path"]
            original = originals[path]
            if path.read_bytes() != original:
                record("restore-rejected", name=mutation["name"], reason="source changed after baseline")
                return 2
            mutated = original.replace(mutation["old"], mutation["new"], 1)
            atomic_replace(path, mutated)
            restored_mutated = read_exact(path, mutated)
            record("mutation-applied", name=mutation["name"], after=fingerprint(restored_mutated))
            if restored_mutated != mutated:
                return 2
            rc = run(mutation["command"])
            killed = rc != 0
            record("mutation-result", name=mutation["name"], exit=rc, killed=killed)
            if not killed:
                survivors.append(mutation["name"])
            atomic_replace(path, original)
            restored = read_exact(path, original)
            record("mutation-restored", name=mutation["name"], restored=fingerprint(restored), exact=restored == original)
            if restored != original:
                return 2
            if run(mutation["command"]) != 0:
                record("finish", result=f"control failed after restoring {mutation['name']}")
                return 1
    finally:
        for path, original in originals.items():
            if path.read_bytes() != original:
                atomic_replace(path, original)
                restored = read_exact(path, original)
                record("finally-restored", path=str(path), restored=fingerprint(restored), exact=restored == original)

    for path, original in originals.items():
        if path.read_bytes() != original:
            record("finish", result="byte restoration failed")
            return 2
    for command in (CODES_TEST, SEMA_TEST):
        if run(command) != 0:
            record("finish", result="final control failed")
            return 1
    result = "all mutations killed" if not survivors else "surviving mutations: " + ", ".join(survivors)
    record("finish", result=result)
    print(result)
    return 1 if survivors else 0


if __name__ == "__main__":
    sys.exit(main())
