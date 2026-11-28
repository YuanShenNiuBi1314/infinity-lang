#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Commit the F56 increment, then record its immutable hash in a docs-only commit."""
import argparse
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "f56-commit.log"
SOURCE_FILES = [
    "src/sema.rs", "src/codegen.rs", "scripts/f56-e2e.py",
    "scripts/f56-mutation-probe.py", "scripts/f56-commit.py",
    "docs/BACKLOG.md", "docs/status.md", "docs/coverage.md",
    "docs/spec-deviations.md", "docs/RUNLOG.md", "README.md",
]
DOC_FILES = ["docs/BACKLOG.md", "docs/status.md", "docs/RUNLOG.md", "scripts/f56-commit.py"]
PLACEHOLDER = "实现提交见 RUNLOG cron-60 做账行"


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


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    parser.add_argument("--record", metavar="IMPLEMENTATION_SHA")
    args = parser.parse_args()
    mode = "record" if args.record else "implementation"
    log(f"{'APPLY' if args.apply else 'DRYRUN'} F56 commit mode={mode}")
    if not args.apply:
        log("PLAN " + ("replace F56 commit references and commit docs only" if args.record
                       else "stage exact F56 paths and create one implementation commit"))
        return 0

    if args.record:
        sha = args.record
        if len(sha) != 40 or any(c not in "0123456789abcdef" for c in sha):
            raise RuntimeError("invalid implementation SHA")
        if run(["git", "merge-base", "--is-ancestor", sha, "HEAD"], check=False).returncode:
            raise RuntimeError("implementation SHA is not an ancestor of HEAD")
        replacements = {
            "docs/BACKLOG.md": [
                ("- [ ] F56 ", "- [x] F56 "),
                ("F56 待做账", "F56 勾 `[x]`"),
                (PLACEHOLDER, f"实现提交 **`{sha}`**"),
            ],
            "docs/status.md": [
                ("偏差 **D-55** 的 F56 欠账关闭，F61 的精确模式不匹配边界不变。",
                 f"偏差 **D-55** 的 F56 欠账关闭，F61 的精确模式不匹配边界不变。实现提交 **`{sha}`**。"),
            ],
            "docs/RUNLOG.md": [
                ("实现提交见紧随其后的 cron-60 做账行", f"实现提交 **`{sha}`**"),
            ],
        }
        for name, pairs in replacements.items():
            path = ROOT / name
            text = path.read_text(encoding="utf-8")
            for old, new in pairs:
                if new in text:
                    continue
                if text.count(old) < 1:
                    raise RuntimeError(f"{name}: commit-reference anchor mismatch: {old}")
                text = text.replace(old, new)
            path.write_text(text, encoding="utf-8", newline="\n")
        path = ROOT / "docs/RUNLOG.md"
        text = path.read_text(encoding="utf-8")
        marker = "| cron-60-commit |"
        if marker not in text:
            row = (f"| cron-60-commit | 2026-11-29 | F56 做账：记录实现提交 **`{sha}`**；"
                   "实现与文档同属一次交付、一次推送。 | `git rev-parse HEAD` | "
                   f"实现提交 = **`{sha}`**；推送结果以日志 VERIFY 行与独立 `gh api` 回查为准 | 下一任务 **F57**。 |\n")
            path.write_text(text.rstrip("\n") + "\n" + row, encoding="utf-8", newline="\n")
        subjects = run(["git", "log", "-10", "--format=%s"], check=False).stdout.splitlines()
        if "docs: record F56 literal context delivery hash" not in subjects:
            subject = "docs: record F56 literal context delivery hash"
        elif "docs: order F56 delivery records" not in subjects:
            subject = "docs: order F56 delivery records"
        else:
            subject = "docs: finalize F56 delivery records"
        recorded = commit(DOC_FILES, subject)
        log(f"RECORDED implementation={sha} docs={recorded}")
        return 0

    subject = "fix(sema): check initializers and integer literal contexts"
    existing = run(["git", "log", "-10", "--format=%s"], check=False).stdout.splitlines()
    if subject in existing:
        log("NOOP F56 implementation commit already exists")
        return 0
    sha = commit(SOURCE_FILES, subject)
    log(f"IMPLEMENTATION {sha}")


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        log(f"FAIL {exc}")
        sys.exit(1)
