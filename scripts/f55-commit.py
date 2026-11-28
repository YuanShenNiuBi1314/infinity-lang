#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Commit the F55 increment, then record its immutable hash in a docs-only commit."""
import argparse
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "f55-commit.log"
SOURCE_FILES = [
    "src/sema.rs", "src/codegen.rs", "scripts/f55-e2e.py",
    "scripts/f55-mutation-probe.py", "scripts/sync-doc-numbers-f55.py",
    "scripts/f55-commit.py",
    "docs/BACKLOG.md", "docs/status.md", "docs/coverage.md",
    "docs/spec-deviations.md", "docs/RUNLOG.md", "README.md",
]
DOC_FILES = ["docs/BACKLOG.md", "docs/status.md", "docs/RUNLOG.md", "scripts/f55-commit.py"]


def run(args, check=True):
    return subprocess.run(args, cwd=ROOT, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, text=True, encoding="utf-8",
                          errors="replace", check=check)


def log(message):
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write(message.rstrip("\n") + "\n")
    print(message.rstrip("\n"))


def commit(files, message):
    staged = run(["git", "diff", "--cached", "--name-only"]).stdout.splitlines()
    if staged:
        raise RuntimeError(f"index already contains unexpected paths: {staged}")
    run(["git", "add", "--", *files])
    staged = run(["git", "diff", "--cached", "--name-only"]).stdout.splitlines()
    if set(staged) != set(files):
        raise RuntimeError(f"staged paths differ: {staged}")
    proc = run(["git", "commit", "-m", message], check=False)
    log(proc.stdout)
    if proc.returncode:
        raise RuntimeError(f"git commit exit {proc.returncode}")
    return run(["git", "rev-parse", "HEAD"]).stdout.strip()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    parser.add_argument("--record", metavar="IMPLEMENTATION_SHA")
    args = parser.parse_args()
    mode = "record" if args.record else "implementation"
    log(f"{'APPLY' if args.apply else 'DRYRUN'} F55 commit mode={mode}")
    if not args.apply:
        log("PLAN " + ("replace F55 commit references and commit docs only" if args.record
                       else "stage exact F55 paths and create one implementation commit"))
        return 0

    if args.record:
        if len(args.record) != 40 or any(c not in "0123456789abcdef" for c in args.record):
            raise RuntimeError("invalid implementation SHA")
        replacements = {
            "docs/BACKLOG.md": ("实现提交见 RUNLOG cron-59 做账行", f"实现提交 **`{args.record}`**"),
            "docs/status.md": ("实现提交见 RUNLOG 的 cron-59 做账行", f"实现提交 **`{args.record}`**"),
        }
        for name, (old, new) in replacements.items():
            path = ROOT / name
            text = path.read_text(encoding="utf-8")
            if old not in text and new in text:
                continue
            if text.count(old) != (3 if name.endswith("BACKLOG.md") else 1):
                raise RuntimeError(f"{name}: commit-reference anchor mismatch")
            path.write_text(text.replace(old, new), encoding="utf-8", newline="\n")
        path = ROOT / "docs/RUNLOG.md"
        text = path.read_text(encoding="utf-8")
        marker = f"| cron-59-commit |"
        if marker not in text:
            row = (f"| cron-59-commit | 2026-11-29 | F55 做账：记录实现提交 **`{args.record}`**；"
                   "实现与文档同属一次交付、一次推送。 | `git rev-parse HEAD` | "
                   f"实现提交 = **`{args.record}`**；推送结果以日志 VERIFY 行与独立 `gh api` 回查为准 | 下一任务 **F56**。 |\n")
            path.write_text(text.rstrip("\n") + "\n" + row, encoding="utf-8", newline="\n")
        sha = commit(DOC_FILES, "docs: record F55 explicit return delivery hash")
        log(f"RECORDED implementation={args.record} docs={sha}")
        return 0

    subject = "fix(sema): accept explicit return paths without a tail expression"
    existing = run(["git", "log", "-10", "--format=%s"], check=False).stdout.splitlines()
    if subject in existing:
        log("NOOP F55 implementation commit already exists")
        return 0
    sha = commit(SOURCE_FILES, subject)
    log(f"IMPLEMENTATION {sha}")


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        log(f"FAIL {exc}")
        sys.exit(1)
