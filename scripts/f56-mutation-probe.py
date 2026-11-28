#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F56 mutation probes; dry-run by default and restore exact source bytes."""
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
LOG = ROOT / "logs" / "f56-mutation-probe.log"
SEMA = ROOT / "src" / "sema.rs"
CODEGEN = ROOT / "src" / "codegen.rs"
INITIALIZERS = "sema::tests::const_and_static_initializers_are_type_checked_after_declarations"
CONSTRUCTORS = "sema::tests::constructor_arguments_receive_the_expected_payload_type"
PATTERNS = "sema::tests::integer_match_patterns_are_checked_against_the_scrutinee"
MINIMUM = "sema::tests::negated_i64_min_uses_the_context_widening_exception"
BACKEND = "codegen::tests::i64_min_is_emitted_without_an_overflowing_magnitude_macro"
MUTATIONS = [
    (
        "initializer_type_check_is_skipped", INITIALIZERS, SEMA,
        ("        self.evaluate_statics(files);\n        self.check_initializers(files);",
         "        self.evaluate_statics(files);"),
    ),
    (
        "constructor_has_no_expected_payload", CONSTRUCTORS, SEMA,
        ('        let payload = match (&self.expected_ty, name) {\n'
         '            (Some(Ty::Option { inner }), "Some") => Some((**inner).clone()),\n'
         '            (Some(Ty::Result { ok, .. }), "Ok") => Some((**ok).clone()),\n'
         '            (Some(Ty::Result { err, .. }), "Err") => Some((**err).clone()),\n'
         '            _ => None,\n'
         '        };',
         '        let payload: Option<Ty> = None;'),
    ),
    (
        "match_pattern_range_is_not_checked", PATTERNS, SEMA,
        ('            self.check_int_in_ctx(&Expr::new(ExprKind::Lit(Lit::Int(i.clone())), p.span), &got, &ty, "模式字面量");',
         '            let _ = (&Expr::new(ExprKind::Lit(Lit::Int(i.clone())), p.span), &got, &ty, "模式字面量");'),
    ),
    (
        "i64_min_widening_exception_is_disabled", MINIMUM, SEMA,
        ("            let widened_min = negated && v == 1u128 << 63",
         "            let widened_min = false && negated && v == 1u128 << 63"),
    ),
    (
        "codegen_uses_overflowing_magnitude_macro", BACKEND, CODEGEN,
        ("                if v == i64::MIN as i128 {",
         "                if false && v == i64::MIN as i128 {"),
    ),
]


def atomic_write(path, data):
    tmp = path.with_name(path.name + ".f56-mutation.tmp")
    try:
        tmp.write_bytes(data)
        os.replace(tmp, path)
    finally:
        try:
            tmp.unlink()
        except FileNotFoundError:
            pass


def run_test(test):
    return subprocess.run(
        ["cargo", "test", "--offline", "--lib", "-j", "1", test, "--", "--exact"],
        cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=600,
    )


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F56 mutation probes"]
    lines.extend(f"PLAN {name}: {test} must fail" for name, test, _, _ in MUTATIONS)
    if not apply:
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as stream:
            stream.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0

    originals = {SEMA: SEMA.read_bytes(), CODEGEN: CODEGEN.read_bytes()}
    digests = {path: hashlib.sha256(data).hexdigest() for path, data in originals.items()}
    crlfs = {path: data.count(b"\r\n") for path, data in originals.items()}
    failures = 0
    try:
        for name, test, target, (old, new) in MUTATIONS:
            original = originals[target]
            text = original.decode("utf-8")
            count = text.count(old)
            if count != 1:
                lines.append(f"FAIL {name}: anchor count={count}")
                failures += 1
                continue
            atomic_write(target, text.replace(old, new, 1).encode("utf-8"))
            proc = run_test(test)
            out = proc.stdout.decode("utf-8", errors="replace")
            ok = (proc.returncode == 101 and "test result: FAILED" in out
                  and "1 failed;" in out and test in out)
            lines.append(f"{'PASS' if ok else 'FAIL'} {name}: rc={proc.returncode} test={test}")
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
    for test in dict.fromkeys(test for _, test, _, _ in MUTATIONS):
        proc = run_test(test)
        out = proc.stdout.decode("utf-8", errors="replace")
        ok = proc.returncode == 0 and "1 passed; 0 failed" in out
        lines.append(f"{'PASS' if ok else 'FAIL'} control: rc={proc.returncode} test={test}")
        if not ok:
            lines.append(out[-4000:])
            failures += 1
    for target, data in originals.items():
        lines.append(f"RESTORE {target.name}=sha256:{digests[target]} crlf:{crlfs[target]}")
    lines.append(f"SUMMARY probes={len(MUTATIONS)} failures={failures}")
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
