#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Commit the F57 increment, then record its immutable hash in a docs-only commit."""
import argparse
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "f57-commit.log"
SOURCE_FILES = [
    "src/codegen.rs", "runtime/infy_rt.c", "runtime/infy_rt.h", "runtime/test_rt.c",
    "scripts/f57-e2e.py", "scripts/f57-mutation-probe.py",
    "scripts/sync-doc-numbers-f57.py", "scripts/f57-commit.py",
    "docs/BACKLOG.md", "docs/status.md", "docs/coverage.md",
    "docs/spec-deviations.md", "docs/RUNLOG.md", "README.md",
]
DOC_FILES = ["docs/BACKLOG.md", "docs/status.md", "docs/RUNLOG.md", "scripts/f57-commit.py"]
PLACEHOLDER = "实现提交见 RUNLOG cron-61 做账行"
RUNLOG_PLACEHOLDER = "实现提交见紧随其后的 cron-61 做账行"
SUBJECT = "fix(codegen): add width-specific shift runtime entries"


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
    if staged and not set(staged).issubset(files):
        raise RuntimeError(f"index already contains unexpected paths: {staged}")
    run(["git", "add", "--", *files])
    staged = run(["git", "diff", "--cached", "--name-only"]).stdout.splitlines()
    if not set(staged).issubset(files):
        raise RuntimeError(f"staged paths differ: {staged}")
    unstaged = run(["git", "diff", "--name-only", "--", *files]).stdout.splitlines()
    if unstaged:
        raise RuntimeError(f"unstaged requested paths remain: {unstaged}")
    if not staged:
        sha = run(["git", "rev-parse", "HEAD"]).stdout.strip()
        log(f"NOOP no changes for {message}; HEAD={sha}")
        return sha
    proc = run(["git", "commit", "-m", message], check=False)
    log(proc.stdout)
    if proc.returncode:
        raise RuntimeError(f"git commit exit {proc.returncode}")
    return run(["git", "rev-parse", "HEAD"]).stdout.strip()


def replace_preserving_newlines(path, replacements):
    data = path.read_bytes()
    newline = "\r\n" if b"\r\n" in data else "\n"
    text = data.decode("utf-8").replace("\r\n", "\n")
    for old, new in replacements:
        if new in text:
            continue
        if old not in text:
            raise RuntimeError(f"{path.relative_to(ROOT)}: commit-reference anchor mismatch: {old}")
        text = text.replace(old, new)
    path.write_bytes(text.replace("\n", newline).encode("utf-8"))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    parser.add_argument("--record", metavar="IMPLEMENTATION_SHA")
    args = parser.parse_args()
    mode = "record" if args.record else "implementation"
    log(f"{'APPLY' if args.apply else 'DRYRUN'} F57 commit mode={mode}")
    if not args.apply:
        log("PLAN " + ("replace F57 commit references and commit docs only" if args.record
                       else "stage exact F57 paths and create one implementation commit"))
        return 0

    if args.record:
        sha = args.record
        if len(sha) != 40 or any(c not in "0123456789abcdef" for c in sha):
            raise RuntimeError("invalid implementation SHA")
        if run(["git", "merge-base", "--is-ancestor", sha, "HEAD"], check=False).returncode:
            raise RuntimeError("implementation SHA is not an ancestor of HEAD")
        for name in ["docs/BACKLOG.md", "docs/status.md"]:
            replace_preserving_newlines(ROOT / name, [(PLACEHOLDER, f"实现提交 **`{sha}`**")])
        replace_preserving_newlines(ROOT / "docs/RUNLOG.md", [
            (RUNLOG_PLACEHOLDER, f"实现提交 **`{sha}`**"),
        ])
        path = ROOT / "docs/RUNLOG.md"
        text = path.read_text(encoding="utf-8")
        marker = "| cron-61-commit |"
        if marker not in text:
            newline = "\r\n" if b"\r\n" in path.read_bytes() else "\n"
            row = (f"| cron-61-commit | 2026-11-29 | F57 做账：记录实现提交 **`{sha}`**；"
                   "实现与文档同属一次交付、一次推送。 | `git rev-parse HEAD` | "
                   f"实现提交 = **`{sha}`**；推送结果以日志 VERIFY 行与独立 `gh api` 回查为准 | 下一任务 **F59**。 |")
            path.write_bytes((text.rstrip("\r\n") + newline + row.replace("\n", newline) + newline).encode("utf-8"))
        subjects = run(["git", "log", "-10", "--format=%s"], check=False).stdout.splitlines()
        candidates = [
            "docs: record F57 width-specific shift delivery hash",
            "docs: order F57 delivery records",
            "docs: finalize F57 delivery records",
        ]
        subject = next((item for item in candidates if item not in subjects), candidates[-1])
        recorded = commit(DOC_FILES, subject)
        log(f"RECORDED implementation={sha} docs={recorded}")
        return 0

    existing = run(["git", "log", "-10", "--format=%s"], check=False).stdout.splitlines()
    if SUBJECT in existing:
        log("NOOP F57 implementation commit already exists")
        return 0
    sha = commit(SOURCE_FILES, SUBJECT)
    log(f"IMPLEMENTATION {sha}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        log(f"FAIL {exc}")
        sys.exit(1)
