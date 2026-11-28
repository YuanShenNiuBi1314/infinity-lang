import argparse
import re
import sys
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LOG = ROOT / "logs" / "record-f46.log"
BACKLOG = ROOT / "docs" / "BACKLOG.md"
RUNLOG = ROOT / "docs" / "RUNLOG.md"
F46_HEADER = "- [ ] F46 **`logs/*.log` 的中文以 ANSI(GBK) 落盘，跨工具读审计日志 = 乱码**（F6 轮实测）："
F46_DONE_HEADER = F46_HEADER.replace("- [ ]", "- [x]", 1)
ACCEPTANCE_ANCHOR = "      扩成**同时**要求 `Add-Content` 带 `-Encoding utf8`（负对照：去掉一个就红）。\n"
POINTER_ANCHOR = """> **cron-51 轮收尾（2026-11-28）：F45 勾 `[x]`，下一任务 = F46；F72 仍未修**。
> F45 已让非 `.infy`/排除项零诊断跳过，逐文件消费最近 `.infyfmt`；显式 `--max-width` > 配置 > 默认 100，`--check` 走 `check_file`。
> 基线 **640 → 644 passed / 0 failed**（`fmt` 41→43、`cli` 62→64）、check **3 warnings（既有 `dump_of` 与两条 snake_case 测试名，非本轮新增）**、release **18/18**、三处变异证红并复原，tour/C/conformance 回归通过。
> 本轮不跳号；按顺序取 F46（三份 PowerShell 审计脚本 UTF-8 日志），既有卫生欠账不在范围。
"""


def log(message):
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write(message + "\n")
    print(message.encode("ascii", "backslashreplace").decode("ascii"))


def read_lf(path):
    data = path.read_bytes()
    if b"\r\n" in data:
        raise RuntimeError(f"{path.name} 含 CRLF，拒绝改写")
    return data.decode("utf-8")


def acceptance(implementation):
    return (
        "      **cron-52 验收**：三份 `Log` 均显式 `-Encoding utf8`；既有仓库卫生测试逐行检查真实 "
        "`Add-Content` 调用并跳过注释。`f46-log-encoding-e2e.py --apply` **3/3 PASS**，按追加前偏移"
        "只严格解码新后缀并确认旧前缀不变；`f46-mutation-probe.py --apply` 在 `target/scratch` 隔离副本"
        "逐项移除参数，三处均 **exit 101 / 1 failed**，按字节恢复后两次 control **1 passed / 0 failed**。"
        "库测试 **644 → 644 passed / 0 failed**（扩展现有测试，不增测试数），check **0 warning**。"
        f"实现提交 **`{implementation}`**；F72 仍未修。\n"
    )


def pointer():
    return """> **cron-52 轮收尾（2026-11-28）：F46 勾 `[x]`，下一任务 = F47；F72 仍未修**。
> F46 已给 `cleanup.ps1`、`push-branch.ps1`、`untrack-artifacts.ps1` 的审计日志显式加 `-Encoding utf8`，旧日志字节不改写。
> 基线 **644 → 644 passed / 0 failed**（只扩展现有测试，不增测试数）、check **0 warning**；日志端到端 **3/3 PASS**，三处变异各 **exit 101 / FAILED**，复原后 control **exit 0**。
> 本轮不跳号；按顺序取 F47（§4.7.5 的六项 `unsafe` 门禁），既有卫生欠账不在范围。
"""


def runlog_row(implementation):
    ended = datetime.now().strftime("%Y-%m-%d %H:%M")
    return (
        f"| cron-52 | {ended} | **F46 勾 `[x]`，下一任务 F47；F72 保留未修**。锁 `prod-loop-52`；"
        "三份 PowerShell `Log` 显式使用 `-Encoding utf8`，仓库卫生测试扩为逐行检查真实 `Add-Content` 调用；"
        "README 同步纠正 5.1 坑清单。旧日志不改写，只验证新追加后缀。 "
        f"实现提交 `{implementation}`。 | "
        "`cargo check --offline --lib -j 1`；`cargo test --offline --lib -j 1`；"
        "`cargo test --offline --lib -j 1 conformance::tests::the_gitignore_lists_the_one_off_families_and_never_a_truth_source -- --exact`；"
        "`python3 scripts/f46-log-encoding-e2e.py --apply`；`python3 scripts/f46-mutation-probe.py --apply`；"
        "`python3 scripts/check-doc-numbers.py` | "
        "开工 check **exit 0 / 0 warning**、test **644 passed / 0 failed**；收尾前 check **exit 0 / 0 warning**、"
        "test **644 passed / 0 failed**；定向卫生测试 **1 passed / 0 failed**；日志端到端 **3/3 PASS**，"
        "追加后缀严格 UTF-8 且旧前缀不变；三处变异均 **exit 101 / 1 failed**，逐字节恢复后 control "
        "**1 passed / 0 failed**；文档数字门禁写入前 **exit 0**。推送只调用一次 "
        "`scripts/push-branch.ps1 -Branch toolchain`，实际结果以 VERIFY 行和独立 `gh api` 回查为准，未预填。 | "
        "① 现算欠账并回查覆盖本轮交付树的 run：步 7 应 **644/0**、步 8 告警 **0**、步 10 rt **32387/0**；"
        "`cancelled` 既不是红也不是绿。② 下一任务 **F47**（§4.7.5 的六项 `unsafe` 门禁）；"
        "③ F72 与既有仓库卫生欠账保留未修。 |\n"
    )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    parser.add_argument("--implementation")
    args = parser.parse_args()
    log("START F46 BACKLOG/RUNLOG 做账")
    backlog = read_lf(BACKLOG)
    runlog = read_lf(RUNLOG)
    markers = ("- [x] F46", "**cron-52 验收**", "**cron-52 轮收尾", "| cron-52 |")
    if all(marker in backlog + runlog for marker in markers):
        log("ALREADY F46 做账标记齐全；零写入")
        return 0
    if not args.apply:
        log("DRYRUN 将勾选 F46、附实现提交号、更新 §2 指针并追加 cron-52 RUNLOG 行")
        return 0
    if not args.implementation or not re.fullmatch(r"[0-9a-f]{7,40}", args.implementation):
        log("FAIL --apply 必须带 7-40 位小写实现提交号")
        return 2
    anchors = (F46_HEADER, ACCEPTANCE_ANCHOR, POINTER_ANCHOR)
    for anchor in anchors:
        if backlog.count(anchor) != 1:
            log(f"FAIL BACKLOG 锚点命中 {backlog.count(anchor)} 次，拒绝写入")
            return 1
    if "| cron-52 |" in runlog:
        log("FAIL RUNLOG 已有 cron-52 行，拒绝重复追加")
        return 1
    if not runlog.endswith("\n"):
        log("FAIL RUNLOG 不以 LF 结尾，拒绝拼接")
        return 1
    updated = backlog.replace(F46_HEADER, F46_DONE_HEADER, 1)
    updated = updated.replace(ACCEPTANCE_ANCHOR, ACCEPTANCE_ANCHOR + acceptance(args.implementation), 1)
    updated = updated.replace(POINTER_ANCHOR, pointer(), 1)
    row = runlog_row(args.implementation)
    BACKLOG.write_bytes(updated.encode("utf-8"))
    RUNLOG.write_bytes((runlog + row).encode("utf-8"))
    verify = BACKLOG.read_text(encoding="utf-8") + RUNLOG.read_text(encoding="utf-8")
    if not all(marker in verify for marker in markers):
        log("FAIL 写入后标记不齐")
        return 1
    log(f"WROTE BACKLOG.md + RUNLOG.md implementation={args.implementation}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
