#!/usr/bin/env python3
import argparse
import datetime
from pathlib import Path
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "f62-record-push-failure.log"
RUNLOG = ROOT / "docs" / "RUNLOG.md"
BACKLOG = ROOT / "docs" / "BACKLOG.md"
SCRIPT = ROOT / "scripts" / "f62-record-push-failure.py"
COMMIT = "16c57af8529a60a34dbbf1484e35bd659bdf0f00"
REMOTE = "2ae1330dd226776af6d23428948922478057d79a"
SUBJECT = "docs: record F62 push transport failure"
FILES = ["docs/BACKLOG.md", "docs/RUNLOG.md", "scripts/f62-record-push-failure.py"]


def git(*args):
    return subprocess.run(["git", "-C", str(ROOT), *args], check=True, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout.strip()


def log(message):
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write(f"{datetime.datetime.now():%Y-%m-%d %H:%M:%S} {message}\n")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    if git("branch", "--show-current") != "toolchain":
        log("FAIL branch is not toolchain")
        return 2
    runlog = RUNLOG.read_text(encoding="utf-8")
    backlog = BACKLOG.read_text(encoding="utf-8")
    changed = False
    if "| cron-65-push |" not in runlog:
        row = (
            "| cron-65-push | 2026-11-29 17:35 | F62 实现提交 **`16c57af8529a60a34dbbf1484e35bd659bdf0f00`** 推送失败，停止重推。 | "
            "`powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/push-branch.ps1 -Branch toolchain`；"
            "`gh api repos/{owner}/{repo}/git/ref/heads/toolchain` | 脚本按协议尝试两次均失败：RPC disconnect / TLS handshake；"
            "独立 API 复核远端 **`2ae1330dd226776af6d23428948922478057d79a`**、本地 **`16c57af8529a60a34dbbf1484e35bd659bdf0f00`**、欠账 **1**；"
            "compare 返回 404，因为新提交尚未到远端。 | 不循环重推；F62 代码与验收已完成，远端发布未完成。 |\n"
        )
        if not runlog.endswith("\n"):
            runlog += "\n"
        runlog += row
        changed = True
    old = "裁定 **D-74**；实现与本段同一提交（HEAD）。"
    new = f"裁定 **D-74**；实现提交 **`{COMMIT}`**。"
    if old in backlog:
        backlog = backlog.replace(old, new, 1)
        changed = True
    start = backlog.find("> **cron-65 轮收尾")
    if start >= 0:
        end = backlog.find("\n> **cron-64 轮收尾", start)
        section = backlog[start:end if end >= 0 else None]
        old_ptr = "> 实现与本段同一提交；推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以日志 VERIFY 行和独立 `gh api` 回查为准，未预填。"
        new_ptr = f"> 实现提交 **`{COMMIT}`**；推送脚本两次均因传输失败，独立 API 复核远端仍为 `{REMOTE}`，本地欠账 1；已停止重推。"
        if old_ptr in section:
            section = section.replace(old_ptr, new_ptr, 1)
            backlog = backlog[:start] + section + (backlog[end:] if end >= 0 else "")
            changed = True
    mode = "APPLY" if args.apply else "DRYRUN"
    log(f"{mode} docs_changed={changed}")
    if not args.apply:
        print(f"DRYRUN docs_changed={changed}; no bytes written")
        return 0
    if not changed and git("log", "-1", "--format=%s") == SUBJECT and not git("status", "--porcelain", "--", *FILES):
        log(f"NOOP {git('rev-parse', 'HEAD')}")
        print(f"NOOP {git('rev-parse', 'HEAD')}")
        return 0
    if git("diff", "--cached", "--name-only"):
        log("FAIL pre-existing staged files")
        return 2
    if changed:
        RUNLOG.write_text(runlog, encoding="utf-8", newline="\n")
        BACKLOG.write_text(backlog, encoding="utf-8", newline="\n")
    git("add", "--", *FILES)
    actual = git("diff", "--cached", "--name-only").splitlines()
    if actual != sorted(FILES):
        log(f"FAIL staged files differ: {actual}")
        return 2
    git("diff", "--cached", "--check")
    git("commit", "-m", SUBJECT)
    log(f"COMMIT {git('rev-parse', 'HEAD')}")
    print(git("status", "--short"))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        log(f"FAIL {type(exc).__name__}: {exc}")
        raise
