#!/usr/bin/env python3
"""Mutation-proof F59's section assertions. Default dry run; --apply mutates and restores btrack.rs."""
import argparse
import os
from pathlib import Path
import subprocess
import sys

TARGET = Path("src/btrack.rs")
MUTATIONS = {
    "f59_builtin_section_rejects_missing_and_foreign_names": [
        ('compare("[builtin]", contract.builtins,', 'compare("[builtin]", &[],'),
    ],
    "f59_import_and_exception_policies_are_complete_and_closed": [
        ('compare("[import].allow", contract.allow_imports,', 'compare("[import].allow", &[],'),
        ('compare("[import].deny", contract.deny_imports,', 'compare("[import].deny", &[],'),
    ],
    "f59_contracts_are_independent_of_the_shipped_tables": [
        ('compare("[exception].entry", contract.exception_entries,',
         'compare("[exception].entry", &[],'),
    ],
}


def run(test):
    return subprocess.run(["cargo", "test", "--offline", "--lib", "-j", "1", test],
                          capture_output=True, text=True, encoding="utf-8", errors="replace")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--apply", action="store_true")
    args = ap.parse_args()
    report = []
    def say(s):
        report.append(s)
        print(s, flush=True)
    if not args.apply:
        say("DRY RUN: would mutation-test %d assertions; no source writes" % len(MUTATIONS))
        return 0
    original = TARGET.read_bytes()
    crlf = original.count(b"\r\n")
    text = original.decode("utf-8")
    try:
        for test, replacements in MUTATIONS.items():
            mutated = text
            for old, new in replacements:
                if mutated.count(old) != 1:
                    raise RuntimeError("mutation anchor is not unique: " + old)
                mutated = mutated.replace(old, new)
            tmp = TARGET.with_suffix(".rs.f59-tmp")
            tmp.write_bytes(mutated.encode("utf-8"))
            os.replace(tmp, TARGET)
            result = run(test)
            say("MUTATION %s exit=%d" % (test, result.returncode))
            if result.returncode == 0 or test not in result.stdout:
                say(result.stdout + result.stderr)
                raise RuntimeError("mutation was not killed by its named test: " + test)
            TARGET.write_bytes(original)
            if TARGET.read_bytes() != original or TARGET.read_bytes().count(b"\r\n") != crlf:
                raise RuntimeError("restore verification failed")
        control = run("f59_")
        say("CONTROL f59_ exit=%d" % control.returncode)
        if control.returncode != 0 or "3 passed; 0 failed" not in control.stdout:
            say(control.stdout + control.stderr)
            raise RuntimeError("restored control is not green")
        say("PASS: all 3 mutations killed; restored control 3 passed / 0 failed")
        return 0
    except Exception as e:
        say("FAILED: %s" % e)
        return 1
    finally:
        TARGET.write_bytes(original)
        if TARGET.read_bytes() != original:
            say("FATAL: final restore differs")
        os.makedirs("logs", exist_ok=True)
        with open("logs/verify-f59.log", "a", encoding="utf-8") as f:
            f.write("\n".join(report) + "\n")


if __name__ == "__main__":
    sys.exit(main())
