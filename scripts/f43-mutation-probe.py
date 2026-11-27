#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Prove the F43 CLI locks fail when validation is disabled or a known flag is removed."""
import datetime
import hashlib
import os
import pathlib
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = pathlib.Path(__file__).resolve().parent.parent
SOURCE = ROOT / "src" / "cli.rs"
LOG = ROOT / "logs" / "f43-mutation-probe.log"
TESTS = [
    "cli::tests::every_non_conformance_command_rejects_an_unknown_option_before_doing_work",
    "cli::tests::declared_options_are_not_misclassified_as_unknown_and_values_are_required",
]
MUTATIONS = [
    (
        "disable-validation",
        TESTS[0],
        'if cmd != "conformance" {\n        if let Err(message) = validate_options(cmd, &rest) {',
        'if false && cmd != "conformance" {\n        if let Err(message) = validate_options(cmd, &rest) {',
    ),
    (
        "remove-known-strict-flag",
        TESTS[1],
        '    "--strict",\n',
        "",
    ),
]


def digest(data):
    return hashlib.sha256(data).hexdigest()


def run_test(name):
    env = os.environ.copy()
    env["CARGO_TERM_COLOR"] = "never"
    return subprocess.run(
        ["cargo", "test", "--offline", "--lib", "-j", "1", name],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        env=env,
    )


def restore(path, original):
    tmp = path.with_name(path.name + ".f43-probe.tmp")
    tmp.write_bytes(original)
    os.replace(tmp, path)
    if path.read_bytes() != original:
        raise RuntimeError("byte restoration failed for " + str(path))


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = ["%s %s mutations=%d" % (stamp, "APPLY" if apply else "DRYRUN", len(MUTATIONS))]
    if not apply:
        for name, test, _, _ in MUTATIONS:
            lines.append("PLAN %s must fail %s" % (name, test))
        with open(LOG, "a", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(lines) + "\n")
        print("\n".join(lines))
        return 0

    original = SOURCE.read_bytes()
    lines.append("source sha256=" + digest(original))
    failures = 0
    try:
        control = run_test(TESTS[0])
        control_ok = control.returncode == 0 and b"test result: ok" in control.stdout
        lines.append("%s control rc=%d" % ("PASS" if control_ok else "FAIL", control.returncode))
        if control_ok:
            text = original.decode("utf-8")
            for name, test, old, new in MUTATIONS:
                if text.count(old) != 1:
                    lines.append("FAIL %s anchor count=%d" % (name, text.count(old)))
                    failures += 1
                    continue
                mutated = text.replace(old, new, 1).encode("utf-8")
                tmp = SOURCE.with_name(SOURCE.name + ".f43-probe.tmp")
                tmp.write_bytes(mutated)
                os.replace(tmp, SOURCE)
                try:
                    proc = run_test(test)
                    output = proc.stdout.decode("utf-8", "replace")
                    ok = proc.returncode != 0 and "test result: FAILED" in output and test in output and "assertion" in output
                    lines.append("%s %s rc=%d" % ("PASS" if ok else "FAIL", name, proc.returncode))
                    if not ok:
                        lines.append(output)
                        failures += 1
                finally:
                    restore(SOURCE, original)
                    lines.append("RESTORED %s sha256=%s" % (name, digest(SOURCE.read_bytes())))
        else:
            lines.append(control.stdout.decode("utf-8", "replace"))
            failures += 1
    except Exception as exc:
        lines.append("FAIL exception %s: %s" % (type(exc).__name__, exc))
        failures += 1
    finally:
        if SOURCE.read_bytes() != original:
            restore(SOURCE, original)
        final = run_test(TESTS[0])
        final_ok = final.returncode == 0 and b"test result: ok" in final.stdout
        lines.append("%s restored-control rc=%d sha256=%s" % ("PASS" if final_ok else "FAIL", final.returncode, digest(SOURCE.read_bytes())))
        if not final_ok:
            lines.append(final.stdout.decode("utf-8", "replace"))
            failures += 1
    with open(LOG, "a", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
