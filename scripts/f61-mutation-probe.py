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
LOG = ROOT / "logs" / "f61-mutation-probe.log"
SEMA = ROOT / "src" / "sema.rs"
CODES = ROOT / "src" / "codes.rs"
PATTERN_TEST = ["cargo", "test", "--offline", "--lib", "-j", "1", "sema::tests::constructor_pattern", "--", "--nocapture"]
CODE_TEST = ["cargo", "test", "--offline", "--lib", "-j", "1", "codes::tests::table_is_complete", "--", "--nocapture"]
MUTATIONS = [
    {
        "name": "foreign-enum-owner-is-accepted",
        "path": SEMA,
        "old": '            if expected != Some(owner.as_str()) {\n                return Err(format!("枚举 `{owner}` 不属于 scrutinee 类型 {}", ty.text()));\n            }'.encode("utf-8"),
        "new": '            if false && expected != Some(owner.as_str()) {\n                return Err(format!("枚举 `{owner}` 不属于 scrutinee 类型 {}", ty.text()));\n            }'.encode("utf-8"),
        "command": PATTERN_TEST,
    },
    {
        "name": "struct-owner-is-ignored",
        "path": SEMA,
        "old": b'                    let si = expected.filter(|n| *n == owner).and_then(|n| self.prog.struct_by_name(n));',
        "new": b'                    let si = self.prog.struct_by_name(&owner);',
        "command": PATTERN_TEST,
    },
    {
        "name": "constructor-mismatch-is-silent",
        "path": SEMA,
        "old": b'                    Err(reason) => {\n                        self.pattern_mismatch(p, &ty, reason);\n                        return true;\n                    }\n                };\n                let mut invalid = false;\n                for (sub, t) in args.iter().zip(payload.iter()) {',
        "new": b'                    Err(_) => {\n                        return true;\n                    }\n                };\n                let mut invalid = false;\n                for (sub, t) in args.iter().zip(payload.iter()) {',
        "command": PATTERN_TEST,
    },
    {
        "name": "unit-and-builtin-path-check-is-skipped",
        "path": SEMA,
        "old": b'            PatKind::Path(path) => self.check_path_pattern(p, path, &ty),',
        "new": b'            PatKind::Path(_) => {},',
        "command": PATTERN_TEST,
    },
    {
        "name": "failed-pattern-bindings-are-not-declared",
        "path": SEMA,
        "old": '        self.emit("E-0075", p.span, "模式与 scrutinee 类型不匹配", reason, Some(format!("§3.12 + D-73：scrutinee 类型为 {}", ty.text())), Some("改用 scrutinee 自己类型的构造器、变体或结构体字段模式".into()));\n        self.bind_invalid_pattern(p);'.encode("utf-8"),
        "new": '        self.emit("E-0075", p.span, "模式与 scrutinee 类型不匹配", reason, Some(format!("§3.12 + D-73：scrutinee 类型为 {}", ty.text())), Some("改用 scrutinee 自己类型的构造器、变体或结构体字段模式".into()));'.encode("utf-8"),
        "command": PATTERN_TEST,
    },
    {
        "name": "at-subpattern-is-not-checked",
        "path": SEMA,
        "old": b'                    Some(sub) => self.bind_pat(sub, ty),',
        "new": b'                    Some(_) => false,',
        "command": PATTERN_TEST,
    },
    {
        "name": "named-variant-fields-are-treated-as-structs",
        "path": SEMA,
        "old": b'                if !fields.is_empty() && path.len() >= 2 {',
        "new": b'                if false && !fields.is_empty() && path.len() >= 2 {',
        "command": PATTERN_TEST,
    },
    {
        "name": "named-variant-field-types-are-lost",
        "path": SEMA,
        "old": b'                    field_names.push(v.struct_fields.iter().map(|f| f.name.clone()).collect());',
        "new": b'                    field_names.push(Vec::new());',
        "command": PATTERN_TEST,
    },
    {
        "name": "invalid-match-type-is-ignored",
        "path": SEMA,
        "old": b'                if self.check_match(arms, &st, e.span, expected) {\n                    Ty::Invalid',
        "new": b'                if false && self.check_match(arms, &st, e.span, expected) {\n                    Ty::Invalid',
        "command": PATTERN_TEST,
    },
    {
        "name": "invalid-pattern-binding-collection-ignores-subpatterns",
        "path": SEMA,
        "old": b'            if let Some(sub) = sub {\n                collect_bindings(sub, out);\n            }',
        "new": b'            if let Some(_sub) = sub {}',
        "command": PATTERN_TEST,
    },
    {
        "name": "exhaustiveness-ignores-at-subpatterns",
        "path": SEMA,
        "old": b'        PatKind::Binding { sub: Some(sub), .. } => arm_names_variant(sub, variant),',
        "new": b'        PatKind::Binding { sub: Some(_), .. } => false,',
        "command": PATTERN_TEST,
    },
    {
        "name": "pattern-code-is-replaced-by-existing-code",
        "path": CODES,
        "old": b'        code: "E-0075",',
        "new": b'        code: "E-0175",',
        "command": CODE_TEST,
    },
]


def record(event, **fields):
    entry = {"time": time.strftime("%Y-%m-%dT%H:%M:%S"), "event": event, **fields}
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write(json.dumps(entry, ensure_ascii=False) + "\n")


def fingerprint(data):
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(), "crlf": data.count(b"\r\n")}


def run(command):
    proc = subprocess.run(command, cwd=ROOT, text=True, encoding="utf-8", errors="replace", capture_output=True)
    output = (proc.stdout + proc.stderr)[-5000:]
    record("command", command=command, exit=proc.returncode, output=output)
    return proc.returncode


def atomic_replace(path, data):
    for _ in range(3):
        fd, name = tempfile.mkstemp(prefix=path.name + ".f61-", dir=path.parent)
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

    for command in (PATTERN_TEST, CODE_TEST):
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
            control = CODE_TEST if path == CODES else PATTERN_TEST
            if run(control) != 0:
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
    for command in (PATTERN_TEST, CODE_TEST):
        if run(command) != 0:
            record("finish", result="final control failed")
            return 1
    result = "all mutations killed" if not survivors else "surviving mutations: " + ", ".join(survivors)
    record("finish", result=result)
    print(result)
    return 1 if survivors else 0


if __name__ == "__main__":
    sys.exit(main())
