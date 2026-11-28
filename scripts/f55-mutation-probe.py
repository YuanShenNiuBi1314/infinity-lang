#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F55 mutation probes; dry-run by default and restore exact source bytes."""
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
LOG = ROOT / "logs" / "f55-mutation-probe.log"
SEMA = ROOT / "src" / "sema.rs"
CODEGEN = ROOT / "src" / "codegen.rs"
DIRECT = "sema::tests::explicit_return_at_the_end_of_a_body_is_not_a_missing_value"
IF = "sema::tests::both_if_branches_return_without_a_tail_expression"
IF_NEGATIVE = "sema::tests::an_if_without_else_still_has_a_fallthrough_path"
MATCH = "sema::tests::every_unguarded_match_arm_can_return_from_the_function"
MATCH_NEGATIVE = "sema::tests::a_guarded_or_fallthrough_match_arm_still_needs_a_return_path"
BACKEND = "codegen::tests::explicit_return_paths_do_not_need_a_value_temp_or_implicit_return"
MUTATIONS = [
    (
        "return_is_not_a_diverging_statement", DIRECT, SEMA,
        ("        StmtKind::Return { .. } => true,",
         "        StmtKind::Return { .. } => false,"),
    ),
    (
        "diverging_tail_is_coerced_to_unit", IF, SEMA,
        ("                    if !expr_always_returns(t) {",
         "                    if true {"),
    ),
    (
        "if_may_omit_else", IF_NEGATIVE, SEMA,
        ("fn expr_always_returns(e: &Expr) -> bool {\n    match &e.kind {\n        ExprKind::If { then, else_, .. } => {\n            else_.as_ref().map(|e| else_always_returns(e)).unwrap_or(false) && block_always_returns(then)",
         "fn expr_always_returns(e: &Expr) -> bool {\n    match &e.kind {\n        ExprKind::If { then, else_, .. } => {\n            else_.as_ref().map(|e| else_always_returns(e)).unwrap_or(true) && block_always_returns(then)"),
    ),
    (
        "guarded_match_arm_counts_as_return", MATCH_NEGATIVE, SEMA,
        ("        ExprKind::Match { arms, .. } => {\n            !arms.is_empty() && arms.iter().all(|a| a.guard.is_none() && match &a.body {",
         "        ExprKind::Match { arms, .. } => {\n            !arms.is_empty() && arms.iter().all(|a| match &a.body {"),
    ),
    (
        "one_returning_match_arm_is_enough", MATCH_NEGATIVE, SEMA,
        ("        ExprKind::Match { arms, .. } => {\n            !arms.is_empty() && arms.iter().all(|a| a.guard.is_none() && match &a.body {",
         "        ExprKind::Match { arms, .. } => {\n            !arms.is_empty() && arms.iter().any(|a| a.guard.is_none() && match &a.body {"),
    ),
    (
        "block_tail_is_not_a_return_path", IF, SEMA,
        ("    b.stmts.iter().any(|s| stmt_always_returns(s)) || b.tail.as_ref().map(expr_always_returns).unwrap_or(false)",
         "    b.stmts.iter().any(|s| stmt_always_returns(s))"),
    ),
    (
        "codegen_requires_a_tail_after_return", BACKEND, CODEGEN,
        ("            (None, Some(_)) if fn_body && crate::sema::block_always_returns(body) => Ok(()),",
         "            (None, Some(_)) if fn_body && false => Ok(()),"),
    ),
    (
        "codegen_coerces_diverging_tail_to_unit", BACKEND, CODEGEN,
        ("            (Some(t), Some(_)) if fn_body && crate::sema::expr_always_returns(t) => {",
         "            (Some(t), Some(_)) if fn_body && false => {"),
    ),
    (
        "codegen_uses_brace_initializer_for_scalar", BACKEND, CODEGEN,
        ("                        let name = self.fresh(\"ifres\");\n                        self.decl_stmt(t, &name, Some(zero_initializer(t)))?;",
         "                        let name = self.fresh(\"ifres\");\n                        self.decl_stmt(t, &name, Some(\"{0}\"))?;"),
    ),
]


def atomic_write(path, data):
    tmp = path.with_name(path.name + ".f55-mutation.tmp")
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
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F55 mutation probes"]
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
            ok = proc.returncode == 101 and "test result: FAILED" in out and test in out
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
