#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F52 mutation probes; dry-run by default and restore exact source bytes."""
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
LOG = ROOT / "logs" / "f52-mutation-probe.log"
SEMA = ROOT / "src" / "sema.rs"
CODEGEN = ROOT / "src" / "codegen.rs"
FORWARD = "sema::tests::a_const_read_is_the_array_length"
ARRAY = "sema::tests::an_unevaluable_array_length_is_e0131"
PACKAGE = "sema::tests::const_eval_does_not_borrow_a_same_named_const_from_another_package"
DYN = "sema::tests::declaration_dyn_fields_are_validated_after_all_traits_are_registered"
SIGNATURE = "sema::tests::declaration_signatures_reuse_their_resolved_array_types"
EVENT = "sema::tests::impl_events_are_registered_before_their_bodies_are_checked"
CODEGEN_CONST = "codegen::tests::cross_package_const_references_use_the_checked_package_symbol"
MUTATIONS = [
    (
        "forward_consts_are_not_evaluated",
        FORWARD,
        ("        self.evaluate_consts(files);", "        // self.evaluate_consts(files);"),
    ),
    (
        "field_type_is_parsed_twice",
        ARRAY,
        ("                    let t = self.validate_declared_dyn_types(&f.ty, &registered);",
         "                    let t = self.ty_from_ast(&f.ty, &BTreeSet::new());"),
    ),
    (
        "qualified_const_cycles_are_silently_accepted",
        ARRAY,
        ("                for (idx, _) in pending {\n                    let name = self.prog.consts[idx].name.clone();",
         "                for (idx, init) in pending {\n                    if matches!(init.kind, ExprKind::Path(_)) { continue; }\n                    let name = self.prog.consts[idx].name.clone();"),
    ),
    (
        "ident_const_lookup_crosses_package_boundary",
        PACKAGE,
        ("            self.prog.consts.iter().position(|c| c.name == name && c.package == self.package)",
         "            self.prog.consts.iter().position(|c| c.name == name)"),
    ),
    (
        "declaration_dyn_validation_is_skipped",
        DYN,
        ("                let _ = self.dyn_ty(&path.join(\"::\"), ast.span);",
         "                let _ = ();"),
    ),
    (
        "function_signature_is_parsed_again",
        SIGNATURE,
        ("            *ty = self.validate_declared_dyn_types(&param.ty, ty);",
         "            *ty = self.ty_from_ast(&param.ty, &BTreeSet::new());"),
    ),
    (
        "impl_self_type_is_parsed_again",
        SIGNATURE,
        ("                let concrete = self.validate_declared_dyn_types(self_ty, &registered);",
         "                let concrete = self.ty_from_ast(self_ty, &BTreeSet::new());"),
    ),
    (
        "impl_event_is_not_registered",
        EVENT,
        ("                        ItemKind::Event { sig, body } => {\n                            let _ = self.register_fn_for_impl(sig, trait_.as_ref().and_then(|p| p.last().cloned()).unwrap_or_default(), &st, true, matches!(body, Body::Foreign), m, package, m.span);\n                        }",
         "                        ItemKind::Event { .. } => {}"),
    ),
    (
        "qualified_package_separators_are_flattened",
        PACKAGE,
        ("            let owner = owner.replace(\"::\", \"/\");",
         "            let owner = owner.replace(\"::\", \"_\");"),
    ),
    (
        "codegen_local_const_crosses_package_boundary",
        CODEGEN_CONST,
        ("                None => (c.package == self.cur_package).then_some(c),",
         "                None => Some(c),"),
    ),
    (
        "codegen_qualified_const_ignores_package",
        CODEGEN_CONST,
        ("                    (c.package == owner || c.package.ends_with(&suffix)).then_some(c)",
         "                    Some(c)"),
    ),
]


def atomic_write(path, data):
    tmp = path.with_name(path.name + ".f52-mutation.tmp")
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
    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} F52 mutation probes"]
    lines.extend(f"PLAN {name}: {test} must fail" for name, test, _ in MUTATIONS)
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
        for name, test, (old, new) in MUTATIONS:
            target = CODEGEN if test == CODEGEN_CONST else SEMA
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
    for test in dict.fromkeys(test for _, test, _ in MUTATIONS):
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
