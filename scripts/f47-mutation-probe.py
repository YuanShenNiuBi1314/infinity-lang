#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F47 mutation teeth check. Dry-run by default; --apply restores exact source bytes."""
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
LOG = ROOT / "logs" / "f47-mutation-probe.log"
BORROW = ROOT / "src" / "borrow.rs"
SEMA = ROOT / "src" / "sema.rs"
MUTATIONS = [
    (BORROW, "global gate removed", "if self.in_unsafe || self.get(name).is_some() {", "if true {",
     "borrow::tests::static_mut_read_outside_unsafe_is_e1031"),
    (BORROW, "write gate removed", "self.check_static_access(n, target.span, \"写\");", "let _ = n;",
     "borrow::tests::static_mut_write_outside_unsafe_is_e1031_once"),
    (BORROW, "assignment index traversal removed", "self.write_target(base, taking_ref);\n                self.expr(index);", "self.write_target(base, taking_ref);",
     "borrow::tests::assignment_index_read_is_not_hidden_by_the_write_target"),
    (BORROW, "explicit move gate removed", "ExprKind::Move { expr } => {\n                if let ExprKind::Ident(n) = &expr.kind {\n                    self.check_static_access(n, expr.span, \"读\");", "ExprKind::Move { expr } => {\n                if let ExprKind::Ident(n) = &expr.kind {",
     "borrow::tests::explicit_move_of_static_mut_is_also_a_read"),
    (SEMA, "statement unsafe state removed", "StmtKind::Unsafe(b) => {\n                // §4.7.5: every unsafe block must be followed by `// infy-safety:` — W-1030.\n                let saved = std::mem::replace(&mut self.in_unsafe, true);\n                self.check_block(b);\n                self.in_unsafe = saved;\n            }", "StmtKind::Unsafe(b) => {\n                // §4.7.5: every unsafe block must be followed by `// infy-safety:` — W-1030.\n                self.check_block(b);\n            }",
     "sema::tests::statement_unsafe_sets_and_restores_in_unsafe"),
]


def atomic_write(path, data):
    tmp = path.with_name(path.name + ".f47-mutation.tmp")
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
    lines = [datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S") + (" APPLY" if apply else " DRYRUN")]
    if not apply:
        lines.extend("PLAN " + name for _, name, _, _, _ in MUTATIONS)
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0
    originals = {path: path.read_bytes() for path in (BORROW, SEMA)}
    digests = {path: hashlib.sha256(data).hexdigest() for path, data in originals.items()}
    crlf = {path: data.count(b"\r\n") for path, data in originals.items()}
    failures = 0
    try:
        for path, name, old, new, test in MUTATIONS:
            original = originals[path]
            text = original.decode("utf-8")
            if text.count(old) != 1:
                lines.append(f"FAIL {name}: anchor count={text.count(old)}")
                failures += 1
                continue
            atomic_write(path, text.replace(old, new, 1).encode("utf-8"))
            p = subprocess.run(["cargo", "test", "--offline", "--lib", "-j", "1", test], cwd=ROOT,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            out = p.stdout.decode("utf-8", "replace")
            ok = p.returncode == 101 and "test result: FAILED" in out and test in out
            lines.append(f"{'PASS' if ok else 'FAIL'} mutation={name} rc={p.returncode} test={test}")
            if not ok:
                lines.append(out)
                failures += 1
            atomic_write(path, original)
            if hashlib.sha256(path.read_bytes()).hexdigest() != digests[path] or path.read_bytes().count(b"\r\n") != crlf[path]:
                lines.append(f"FAIL restore digest/line-ending mismatch: {path}")
                return 1
    finally:
        for path, data in originals.items():
            atomic_write(path, data)
    for path, data in originals.items():
        if hashlib.sha256(path.read_bytes()).hexdigest() != digests[path] or path.read_bytes().count(b"\r\n") != crlf[path]:
            lines.append(f"FAIL final restore mismatch: {path}")
            failures += 1
    controls = (("borrow::tests::", "31 passed; 0 failed"),
                ("sema::tests::statement_unsafe_sets_and_restores_in_unsafe", "1 passed; 0 failed"))
    for test, expected in controls:
        p = subprocess.run(["cargo", "test", "--offline", "--lib", "-j", "1", test], cwd=ROOT,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        out = p.stdout.decode("utf-8", "replace")
        ok = p.returncode == 0 and expected in out
        lines.append(f"{'PASS' if ok else 'FAIL'} control={test} rc={p.returncode}")
        if not ok:
            lines.append(out)
            failures += 1
    lines.append("RESTORE " + " ".join(f"{path.name}={digests[path]} crlf={crlf[path]}" for path in originals))
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
