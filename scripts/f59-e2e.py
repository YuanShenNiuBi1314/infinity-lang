#!/usr/bin/env python3
"""Release-level F59 acceptance: generated tables stay stable and a real @py unit checks."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
FILES = [ROOT / "capabilities/IFBC-CAP-py-3.13.toml", ROOT / "capabilities/IFBC-CAP-py-3.14.toml",
         ROOT / "src/cap_sections.rs", ROOT / "docs/internals/cap-section-provenance.md"]


def run(argv, cwd=ROOT):
    return subprocess.run(argv, cwd=cwd, capture_output=True, text=True,
                          encoding="utf-8", errors="replace")


def module(path, minor):
    (path / "core/embed").mkdir(parents=True, exist_ok=True)
    manifest = ('[module]\npath = "example/embed"\nversion = "0.1.0"\ninfy = "2.0"\n\n'
                '[dependencies]\n"std" = "1.0"\n\n[profile]\noverflow = "panic"\n\n'
                '[b_track]\npy = "%s"\n' % minor)
    source = ('#![infy_version = "2.0"]\n\npackage embed\n\n'
              'event normalize(scale: f64, n: u32) -> f64 {\n'
              '    @py(scale=scale, n=n) {\n        return scale * 2.0\n    }\n}\n\nfn main() { }\n')
    (path / "MODULE.infy.toml").write_bytes(manifest.encode("utf-8"))
    (path / "core/embed/mod.infy").write_bytes(source.encode("utf-8"))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--apply", action="store_true")
    args = ap.parse_args()
    report = []
    def say(s):
        report.append(s)
        print(s, flush=True)
    if not args.apply:
        say("DRY RUN: would regenerate, check a real 3.14 @py unit and reject a wrong minor")
        return 0
    try:
        before = [hashlib.sha256(p.read_bytes()).hexdigest() for p in FILES]
        gen = run([sys.executable, "scripts/gen-cap-sections.py", "--apply", "--offline"])
        if gen.returncode:
            raise RuntimeError("generator failed: " + gen.stdout + gen.stderr)
        after = [hashlib.sha256(p.read_bytes()).hexdigest() for p in FILES]
        if before != after:
            raise RuntimeError("generated outputs are not idempotent")
        say("PASS generator: four outputs byte-identical after --apply --offline")
        exe = ROOT / "target/release/infy.exe"
        if not exe.exists():
            raise RuntimeError("release binary missing")
        base = ROOT / "target/scratch/f59-e2e"
        good, wrong = base / "good", base / "wrong"
        module(good, "3.14")
        module(wrong, "3.13")
        positive = run([str(exe), "check", str(good)])
        say("RELEASE good exit=%d %s" % (positive.returncode, positive.stdout.strip()))
        if positive.returncode != 0:
            raise RuntimeError("legal 3.14 @py unit was rejected: " + positive.stdout + positive.stderr)
        negative = run([str(exe), "check", str(wrong)])
        say("RELEASE wrong-minor exit=%d %s" % (negative.returncode, negative.stdout.strip()))
        if negative.returncode == 0 or "E-0713" not in negative.stdout + negative.stderr:
            raise RuntimeError("wrong minor was not rejected with E-0713")
        say("PASS release: legal 3.14 unit accepted; wrong minor rejected with E-0713")
        return 0
    except Exception as e:
        say("FAILED: %s" % e)
        return 1
    finally:
        os.makedirs(ROOT / "logs", exist_ok=True)
        with open(ROOT / "logs/f59-e2e.log", "a", encoding="utf-8") as f:
            f.write("\n".join(report) + "\n")


if __name__ == "__main__":
    sys.exit(main())
