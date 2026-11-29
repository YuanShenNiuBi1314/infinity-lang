#!/usr/bin/env python3
import argparse
from datetime import datetime
import hashlib
import json
import os
from pathlib import Path
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "f66-sync-docs.log"
BACKLOG = ROOT / "docs" / "BACKLOG.md"
RUNLOG = ROOT / "docs" / "RUNLOG.md"
POINTER_HEADING = "## 2. 当前指针\n"
OLD_F66 = """- [ ] F66 **`src/btrack.rs` 的 `dump_of` 是 F58 轮留下的未使用 helper**（F15 轮实测）：
      `cargo test --offline --lib -j 1` 的档案里**唯一**一条告警就是 `function \\`dump_of\\` is never used`
      （`src/btrack.rs:4841`），而 `cargo check --offline --lib`（CI 步 8 门禁的那条）是 0 error / 0 warning ——
      也就是说这条只在 `cfg(test)` 档案里可见，门禁看不见它。`git show HEAD:src/btrack.rs | grep -c dump_of` = 1
      （只有定义、没有调用点）⇒ 不是 F15 改出来的，是 F58 收尾欠的。
      验收：删掉它或把它接回某个断言，判据 = `cargo test --offline --lib` 的告警数为 **0**（今天 1）。
      本轮不动它：F15 的实现面与 `btrack` 零重叠，顺手改会让\"本轮改了哪些文件\"这条账变浑。
"""
NEW_F66 = """- [x] F66 **`src/btrack.rs` 的 `dump_of` 测试档案告警已清零**（cron-67，2026-11-29）：
      原描述已过期：F60 的 `f60_return_const_dump` 已调用 `dump_of`，它不再是未使用 helper。
      本轮实测剩余告警只有 `cli.rs` 两条测试函数名含大写 `E_0560`；仅把这两个测试函数改为 snake_case，
      断言与测试数量均未改。`cargo test --offline --lib -j 1` 从 **700 passed / 0 failed + 2 warnings**
      变为 **700 passed / 0 failed + 0 warnings**，`cargo check --offline --lib -j 1` 保持 **exit 0 / 0 warning**。
      实现与本轮文档同一提交；提交号见 RUNLOG `cron-67`。
"""
RUNLOG_LINE = """| cron-67 | 2026-11-29 | **F66 完成，下一任务 F67；F72/F73/F74 仍未修**。锁 `prod-loop-66`；原 `dump_of` 未使用描述已过期（F60 已调用），仅将 `cli.rs` 两个含大写诊断码的测试函数改为 snake_case，未改断言。实现与本轮文档同一提交 | `cargo check --offline --lib -j 1`；`cargo test --offline --lib -j 1`；`python3 scripts/f66-clean-warnings.py`（干跑后 `--apply`）；`python3 scripts/check-doc-numbers.py` | 开工 check **exit 0 / 0 warning**、test **700 passed / 0 failed + 2 warnings**；收尾 check **exit 0 / 0 warning**、test **700 passed / 0 failed + 0 warnings**；文档数字门禁 **exit 0**。推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以日志 VERIFY 行与独立 `gh api` 回查为准，未预填 | 回查覆盖本轮交付树的 run：步 7 应 **700/0**、步 8 告警 **0**；下一任务 **F67**；F72/F73/F74 保留未修 |
"""


def record(event, **fields):
    entry = {"time": time.strftime("%Y-%m-%dT%H:%M:%S"), "event": event, **fields}
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write(json.dumps(entry, ensure_ascii=False) + "\n")


def fingerprint(data):
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(), "crlf": data.count(b"\r\n")}


def replace_once(data, old, new, label):
    count = data.count(old)
    if count != 1:
        raise ValueError(f"{label}: expected one anchor, found {count}")
    return data.replace(old, new, 1)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    record("start", apply=args.apply)
    backlog = BACKLOG.read_bytes()
    runlog = RUNLOG.read_bytes()
    originals = {BACKLOG: backlog, RUNLOG: runlog}
    stale_pointer = "> **cron-66 轮收尾（2026-11-29）：F66".encode("utf-8")
    stale_runlog = b"| cron-66 | 2026-11-29 | **F66 \xe5\xae\x8c\xe6\x88\x90"
    stale_detail = "\u63d0\u4ea4\u53f7\u89c1 RUNLOG `cron-66`".encode("utf-8")
    if stale_pointer in backlog or stale_runlog in runlog or stale_detail in backlog:
        if not args.apply:
            record("finish", result="dry-run: migrate this round from cron-66 to cron-67")
            print("dry-run: round-number migration planned; no bytes changed")
            return 0
        updated_backlog = backlog.replace(stale_pointer, stale_pointer.replace(b"cron-66", b"cron-67"), 1)
        updated_backlog = updated_backlog.replace("（cron-66，2026-11-29）".encode("utf-8"), "（cron-67，2026-11-29）".encode("utf-8"), 1)
        updated_backlog = updated_backlog.replace(stale_detail, stale_detail.replace(b"cron-66", b"cron-67"), 1)
        updated_runlog = runlog.replace(stale_runlog, stale_runlog.replace(b"cron-66", b"cron-67"), 1)
        lines = updated_runlog.splitlines(keepends=True)
        for index, line in enumerate(lines):
            if stale_runlog.replace(b"cron-66", b"cron-67") in line:
                lines[index] = line.replace(b"prod-loop-66", b"prod-loop-67")
        updated_runlog = b"".join(lines)
        for path, data in ((BACKLOG, updated_backlog), (RUNLOG, updated_runlog)):
            if path.read_bytes() != originals[path]:
                record("finish", result="source changed", path=str(path))
                return 3
        for path, data in ((BACKLOG, updated_backlog), (RUNLOG, updated_runlog)):
            fd, name = tempfile.mkstemp(prefix=path.name + ".f66-", dir=path.parent)
            try:
                with os.fdopen(fd, "wb") as stream:
                    stream.write(data)
                    stream.flush()
                    os.fsync(stream.fileno())
                os.chmod(name, path.stat().st_mode)
                os.replace(name, path)
            finally:
                if os.path.exists(name):
                    os.unlink(name)
            if path.read_bytes() != data:
                record("finish", result="read-back mismatch", path=str(path))
                return 4
        record("finish", result="round-number migrated to cron-67")
        print("applied: this round migrated to cron-67")
        return 0
    if NEW_F66.encode("utf-8") in backlog and b"| cron-67 |" in runlog:
        record("finish", result="already applied")
        print("already applied")
        return 0
    if OLD_F66.encode("utf-8") not in backlog:
        record("finish", result="F66 anchor rejected")
        print("F66 anchor rejected")
        return 2
    updated_backlog = replace_once(backlog, OLD_F66.encode("utf-8"), NEW_F66.encode("utf-8"), "F66")
    pointer = (
        "> **cron-67 轮收尾（2026-11-29）：F66 勾 `[x]`，下一任务 F67；F72/F73/F74 仍未修**。\n"
        "> `dump_of` 已由 F60 使用；本轮只将两个测试函数名改为 snake_case。**700 passed / 0 failed** 不变，"
        "test target 告警 **2 → 0**，check **exit 0 / 0 warning**。实现与本段同一提交；推送结果以日志与独立 API 回查为准。\n\n"
    ).encode("utf-8")
    updated_backlog = replace_once(updated_backlog, POINTER_HEADING.encode("utf-8"), POINTER_HEADING.encode("utf-8") + pointer, "pointer")
    newline = b"\r\n" if b"\r\n" in runlog else b"\n"
    prefix = b"" if runlog.endswith((b"\n", b"\r")) else newline
    updated_runlog = runlog + prefix + RUNLOG_LINE.replace("\n", newline.decode("ascii")).encode("utf-8")
    if not args.apply:
        record("finish", result="dry-run", files={str(p): fingerprint(d) for p, d in originals.items()})
        print("dry-run: BACKLOG and RUNLOG updates planned; no bytes changed")
        return 0
    for path, data in ((BACKLOG, updated_backlog), (RUNLOG, updated_runlog)):
        if path.read_bytes() != originals[path]:
            record("finish", result="source changed", path=str(path))
            return 3
    for path, data in ((BACKLOG, updated_backlog), (RUNLOG, updated_runlog)):
        fd, name = tempfile.mkstemp(prefix=path.name + ".f66-", dir=path.parent)
        try:
            with os.fdopen(fd, "wb") as stream:
                stream.write(data)
                stream.flush()
                os.fsync(stream.fileno())
            os.chmod(name, path.stat().st_mode)
            os.replace(name, path)
        finally:
            if os.path.exists(name):
                os.unlink(name)
        if path.read_bytes() != data:
            record("finish", result="read-back mismatch", path=str(path))
            return 4
    record("finish", result="applied", files={str(p): fingerprint(d) for p, d in ((BACKLOG, updated_backlog), (RUNLOG, updated_runlog))})
    print("applied: BACKLOG and RUNLOG updated")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
