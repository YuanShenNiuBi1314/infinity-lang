#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F50 mutation probes; dry-run by default and restore exact source bytes."""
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
LOG = ROOT / "logs" / "f50-mutation-probe.log"
CLI = ROOT / "src" / "cli.rs"
TOML = ROOT / "src" / "toml.rs"
NESTED = "cli::tests::init_creates_the_requested_nested_path_and_preserves_its_module_path"
ABSOLUTE = "cli::tests::init_round_trips_an_absolute_windows_path_through_toml"
MUTATIONS = [
    (
        "nested_path_falls_back_to_cwd_basename",
        CLI,
        NESTED,
        ("let dir = if requested.is_absolute() { requested } else { cwd.join(requested) };",
         "let dir = if requested.is_absolute() { requested } else { cwd.join(&last) };"),
    ),
    (
        "module_path_bypasses_toml_string_escaping",
        CLI,
        ABSOLUTE,
        ("let mut encoded_path = String::new();\n    crate::toml::emit_basic_string(&path, &mut encoded_path);",
         "let encoded_path = format!(\"\\\"{path}\\\"\");"),
    ),
]


def atomic_write(path, data):
    tmp = path.with_name(path.name + ".f50-mutation.tmp")
    try:
        tmp.write_bytes(data)
        os.replace(tmp, path)
    finally:
        try:
            tmp.unlink()
        except FileNotFoundError:
            pass


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F50 mutation probes"]
    lines.extend(f"PLAN {name}: {test} must fail" for name, _, test, _ in MUTATIONS)
    if not apply:
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0

    originals = {path: path.read_bytes() for path in (CLI, TOML)}
    digests = {path: hashlib.sha256(data).hexdigest() for path, data in originals.items()}
    crlf = {path: data.count(b"\r\n") for path, data in originals.items()}
    failures = 0
    try:
        for name, path, test, (old, new) in MUTATIONS:
            text = originals[path].decode("utf-8")
            count = text.count(old)
            if count != 1:
                lines.append(f"FAIL {name}: anchor count={count}")
                failures += 1
                continue
            atomic_write(path, text.replace(old, new, 1).encode("utf-8"))
            p = subprocess.run(
                ["cargo", "test", "--offline", "--lib", "-j", "1", test, "--", "--exact"],
                cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=600,
            )
            out = p.stdout.decode("utf-8", errors="replace")
            ok = p.returncode == 101 and "test result: FAILED" in out and test in out
            lines.append(f"{'PASS' if ok else 'FAIL'} {name}: rc={p.returncode} test={test}")
            if not ok:
                lines.append(out[-4000:])
                failures += 1
            atomic_write(path, originals[path])
            if path.read_bytes() != originals[path]:
                lines.append(f"FAIL {name}: restore mismatch: {path}")
                return 1
    finally:
        for path, data in originals.items():
            atomic_write(path, data)

    for path, data in originals.items():
        restored = path.read_bytes()
        if restored != data or hashlib.sha256(restored).hexdigest() != digests[path] or restored.count(b"\r\n") != crlf[path]:
            lines.append(f"FAIL final restore mismatch: {path}")
            failures += 1
    for test in (NESTED, ABSOLUTE):
        p = subprocess.run(
            ["cargo", "test", "--offline", "--lib", "-j", "1", test, "--", "--exact"],
            cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=600,
        )
        out = p.stdout.decode("utf-8", errors="replace")
        ok = p.returncode == 0 and "1 passed; 0 failed" in out
        lines.append(f"{'PASS' if ok else 'FAIL'} control: rc={p.returncode} test={test}")
        if not ok:
            lines.append(out[-4000:])
            failures += 1
    lines.append("RESTORE " + " ".join(
        f"{path.name}=sha256:{digests[path]} crlf:{crlf[path]}" for path in originals
    ))
    lines.append(f"SUMMARY probes={len(MUTATIONS)} failures={failures}")
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
