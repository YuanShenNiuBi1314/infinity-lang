#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F49 mutation probes; dry-run by default and restore exact source bytes."""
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
LOG = ROOT / "logs" / "f49-mutation-probe.log"
DERIVE = ROOT / "src" / "derive.rs"
SEMA = ROOT / "src" / "sema.rs"
CODEGEN = ROOT / "src" / "codegen.rs"
TEST = "sema::tests::derived_literals_keep_distinct_types_on_the_same_source_range"
CODEGEN_TEST = "codegen::tests::impl_methods_with_shared_coordinates_pair_bodies_by_full_span"
MUTATIONS = [
    (
        "type_key_drops_generation",
        SEMA,
        TEST,
        (
            ("pub ty_of: HashMap<Span, Ty>,", "pub ty_of: HashMap<(u32, u32, u32), Ty>,"),
            ("self.ty_of.insert(span, ty);", "self.ty_of.insert((span.file, span.start, span.end), ty);"),
            ("self.ty_of.get(&span)", "self.ty_of.get(&(span.file, span.start, span.end))"),
        ),
    ),
    (
        "derive_identity_assignment_removed",
        DERIVE,
        TEST,
        (("*span = span.with_generation(self.next);", "let _ = self.next;"),),
    ),
    (
        "codegen_body_pairing_drops_generation",
        CODEGEN,
        CODEGEN_TEST,
        (("*span == f.span", "span.start == f.span.start"),),
    ),
]


def atomic_write(path, data):
    tmp = path.with_name(path.name + ".f49-mutation.tmp")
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
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F49 mutation probes"]
    lines.extend(f"PLAN {name}: {test} must fail" for name, _, test, _ in MUTATIONS)
    if not apply:
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0

    originals = {path: path.read_bytes() for path in (DERIVE, SEMA, CODEGEN)}
    digests = {path: hashlib.sha256(data).hexdigest() for path, data in originals.items()}
    crlf = {path: data.count(b"\r\n") for path, data in originals.items()}
    failures = 0
    try:
        for name, path, test, replacements in MUTATIONS:
            text = originals[path].decode("utf-8")
            counts = [text.count(old) for old, _ in replacements]
            if any(count != 1 for count in counts):
                lines.append(f"FAIL {name}: anchor counts={counts}")
                failures += 1
                continue
            for old, new in replacements:
                text = text.replace(old, new, 1)
            atomic_write(path, text.encode("utf-8"))
            p = subprocess.run(
                ["cargo", "test", "--offline", "--lib", "-j", "1", test],
                cwd=ROOT,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                timeout=600,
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
    for test in (TEST, CODEGEN_TEST):
        p = subprocess.run(
            ["cargo", "test", "--offline", "--lib", "-j", "1", test, "--", "--exact"],
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            timeout=600,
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
