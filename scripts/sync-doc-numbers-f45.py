#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F45 documentation sync. Dry-run by default; --apply writes atomically."""
import argparse
import datetime
import os
from pathlib import Path
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "sync-doc-numbers-f45.log"


def read_text(path):
    data = path.read_bytes()
    bom = data.startswith(b"\xef\xbb\xbf")
    text = data.decode("utf-8-sig" if bom else "utf-8")
    crlf = text.count("\r\n")
    lf = text.count("\n") - crlf
    if crlf and lf:
        raise RuntimeError("%s has mixed line endings: CRLF=%d LF=%d" % (path, crlf, lf))
    return text.replace("\r\n", "\n"), "\r\n" if crlf else "\n", bom


CHECK_DETAIL = "3 warnings（既有 `dump_of` 与两条 snake_case 测试名，非本轮新增）"
OLD_CHECK_DETAIL = "开工 check **exit 0 / 0 warning**、test **640/0**；收尾 check **exit 0 / 0 warning**、test"
NEW_CHECK_DETAIL = "开工 test **640/0**；收尾 check **exit 0 / " + CHECK_DETAIL + "**、test"
OLD_STATUS_CHECK = "开工 check exit 0 / 0 warning、test **640/0**；收尾 check exit 0 / 0 warning、test"
NEW_STATUS_CHECK = "开工 test **640/0**；收尾 check exit 0 / " + CHECK_DETAIL + "、test"
OLD_BACKLOG_CHECK = "，check **0 warning**。偏差 **D-65**"
NEW_BACKLOG_CHECK = "，check **" + CHECK_DETAIL + "**。偏差 **D-65**"
OLD_POINTER_CHECK = "、check **0 warning**、release **18/18**"
NEW_POINTER_CHECK = "、check **" + CHECK_DETAIL + "**、release **18/18**"


def normalize_for_sync(text):
    text = text.replace("**66**", "**64**").replace("62→66", "62→64")
    text = text.replace(NEW_CHECK_DETAIL, OLD_CHECK_DETAIL)
    text = text.replace(NEW_STATUS_CHECK, OLD_STATUS_CHECK)
    text = text.replace(NEW_BACKLOG_CHECK, OLD_BACKLOG_CHECK)
    return text.replace(NEW_POINTER_CHECK, OLD_POINTER_CHECK)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--apply", action="store_true")
    ap.add_argument("--run-at", default=datetime.datetime.now().strftime("%Y-%m-%d %H:%M"))
    args = ap.parse_args()
    try:
        run_at = datetime.datetime.strptime(args.run_at, "%Y-%m-%d %H:%M")
    except ValueError:
        print("FAIL --run-at must be YYYY-MM-DD HH:MM")
        return 2
    stamp = run_at.strftime("%Y-%m-%d %H:%M")
    run_date = run_at.strftime("%Y-%m-%d")

    paths = {
        "README": ROOT / "README.md",
        "coverage": ROOT / "docs" / "coverage.md",
        "status": ROOT / "docs" / "status.md",
        "backlog": ROOT / "docs" / "BACKLOG.md",
        "deviations": ROOT / "docs" / "spec-deviations.md",
        "runlog": ROOT / "docs" / "RUNLOG.md",
    }
    originals = {}
    original_sizes = {}
    texts = {}
    endings = {}
    boms = {}
    try:
        for key, path in paths.items():
            text, ending, bom = read_text(path)
            originals[key] = text
            original_sizes[key] = path.stat().st_size
            texts[key] = text
            endings[key] = ending
            boms[key] = bom
    except Exception as exc:
        print("FAIL %s" % exc)
        return 2

    rules = []

    def replace(key, old, new, count=1):
        rules.append(("replace", key, old, new, count))

    def insert_before(key, marker, block):
        rules.append(("insert", key, marker, block, 1))

    def append_after(key, marker, block):
        rules.append(("append", key, marker, block, 1))

    def repair(key, old, new):
        rules.append(("repair", key, old, new, 1))

    replace("README",
        "`cargo test --offline --lib` 目前 **640 passed / 0 failed**（**F44 轮 638 → 640**：",
        "`cargo test --offline --lib` 目前 **644 passed / 0 failed**（**F45 轮 640 → 644**：`fmt` 41 → **43**、`cli` 62 → **64** = 非 `.infy`/排除项零诊断跳过、真实 CLI 消费最近 `.infyfmt` 与 `--max-width` 覆盖、`--check` 走 `check_file` 四条锁点（偏差 **D-65**）；**F44 轮 638 → 640**：")
    replace("README",
        "`cargo check --offline --lib` 0 error / **0 warning** —— F2 轮把 50 条一次清零，",
        "`cargo check --offline --lib` 0 error / **3 warnings**（既有 `dump_of` 与两条 snake_case 测试名，非本轮新增）—— F2 轮曾把 50 条一次清零，")
    replace("coverage",
        "| P2 | `cargo check --offline --lib` | 0 error、**0 warnings**（F2 轮把 50 条一次清零，",
        "| P2 | `cargo check --offline --lib` | 0 error、**3 warnings**（既有 `dump_of` 与两条 snake_case 测试名，非本轮新增；F2 轮曾把 50 条一次清零，")

    replace("coverage",
        "| P1 | `cargo test --offline --lib` | `640 passed; 0 failed; 0 ignored`（**F44 轮基线 640 = F43 轮 638 + 2**：",
        "| P1 | `cargo test --offline --lib` | `644 passed; 0 failed; 0 ignored`（**F45 轮基线 644 = F44 轮 640 + 4**：`fmt` 41 → **43**、`cli` 62 → **64** = 非 `.infy`/排除项零诊断跳过、最近 `.infyfmt` 与显式行宽优先级、`--check` 消费 `check_file`（偏差 **D-65**）；**F44 轮基线 640 = F43 轮 638 + 2**：")
    replace("coverage",
        "`cargo test --offline --lib` 的 **640** 项按模块分布（**F44 轮实测** = 638 + 2：`cli` 60 → **62**；",
        "`cargo test --offline --lib` 的 **644** 项按模块分布（**F45 轮实测** = 640 + 4：`fmt` 41 → **43**、`cli` 62 → **64**；**F44 轮实测** = 638 + 2：`cli` 60 → **62**；")
    replace("coverage",
        "| `fmt` | **41** |",
        "| `fmt` | **43** |")
    replace("coverage",
        "见偏差 D-52(d)） |",
        "见偏差 D-52(d)）；**F45 轮 +2** = `check_skips_non_infy_without_diagnostics`、`check_skips_excluded_infy_without_diagnostics`，见 P45 与偏差 D-65） |")
    replace("coverage",
        "| `cli` | **62** |",
        "| `cli` | **64** |")
    replace("coverage",
        "见 P44 与偏差 D-64） |",
        "见 P44 与偏差 D-64；**F45 轮 +2** = `fmt_explicit_non_infy_path_is_skipped_without_writing`、`fmt_loads_nearest_infyfmt_and_cli_width_overrides_it`，见 P45 与偏差 D-65） |")
    p45 = "| P45 | F45 的 `fmt` 文件选择与配置验收：`cargo test --offline --lib -j 1 fmt::tests::check_skips_` + `cargo test --offline --lib -j 1 cli::tests::fmt_` + `cargo build --offline --release -j 1` + `python3 scripts/f45-e2e.py --apply` + `python3 scripts/f45-mutation-probe.py --apply` | `fmt` **43 passed / 0 failed**、`cli::tests::fmt_` **5 passed / 0 failed**，全库 **644 passed / 0 failed**；release **18/18 PASS** = 非 `.infy` 与排除项在 default/check/`-w` 三档均跳过且零写盘、不存在非 `.infy` 在读文件前跳过、配置 80 与 CLI 120 改变真实输出字节、CLI 覆盖配置、`--check` 消费配置与覆盖、无参数 module 与子目录最近配置、排除项不触发 stdout 多文件拒绝、三类非法配置/CLI 宽度在写盘前拒绝。三处变异各 **exit 101 / test result: FAILED**，按字节 + SHA-256 复原后 control **exit 0**。偏差 **D-65** | 0 |\n"
    insert_before("coverage", "P6 必须**四个 .c 一起编**", p45)

    replace("status",
        "Finished `dev` profile  (0 warnings —— F2 轮把 50 条一次清零：",
        "Finished `dev` profile  (3 warnings —— 既有 `dump_of` 与两条 snake_case 测试名，非本轮新增；F2 轮曾把 50 条一次清零：")
    replace("status",
        "test result: ok. 640 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F44 轮 638 → 640**（`cli` 60→62）；",
        "test result: ok. 644 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F45 轮 640 → 644**（`fmt` 41→43、`cli` 62→64）；**F44 轮 638 → 640**（`cli` 60→62）；")
    replace("status",
        "640 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 640；**F44 轮实测** = 638 + 2：`cli` 60 → **62**；",
        "644 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 644；**F45 轮实测** = 640 + 4：`fmt` 41 → **43**、`cli` 62 → **64**；**F44 轮实测** = 638 + 2：`cli` 60 → **62**；")
    replace("status",
        "`fmt` **41**（**F6 轮 +1**",
        "`fmt` **43**（**F45 轮 +2** = `check_file` 对非 `.infy` 与排除项返回跳过且零诊断；**F6 轮 +1**")
    replace("status",
        "`cli` **62**（**F44 轮 +2**",
        "`cli` **64**（**F45 轮 +2** = 显式非 `.infy` 零写盘跳过、最近 `.infyfmt` 与 CLI 行宽覆盖；**F44 轮 +2**")
    replace("status",
        "= **640**（逐模块相加：79+58+41+**62**+",
        "= **644**（逐模块相加：79+58+43+**64**+")
    replace("status",
        "与 `-- --list` 的 640 行一致；F44 轮 +2 = `cli` 两条；",
        "与 `-- --list` 的 644 行一致；F45 轮 +4 = `fmt` 两条 + `cli` 两条；F44 轮 +2 = `cli` 两条；")
    replace("status",
        "不证明 §9.6 的其余表面（`.infyfmt`、`--diag-json` 的 lint 字段）已实现。",
        "不证明 §9.6 的其余表面（`.infyfmt`、`--diag-json` 的 lint 字段）已实现；**F45 已把 `.infyfmt` 接入真实 `fmt` CLI（D-65），`--diag-json` 的 lint 字段仍未实现**。")

    f45_status = """
## F45 轮（@DATE@，cron-51）：非 `.infy` 跳过，`.infyfmt` 进入真实 `fmt` CLI（偏差 **D-65**）

每个目标文件从父目录向上取最近 `.infyfmt`；排除 glob 相对配置所在目录匹配。行宽优先级定为
显式 `--max-width` > `.infyfmt max_width` > 默认 100。非 `.infy` 与排除项只写 stderr 的 `N-`
通知，不读源码、不解析、不写盘，也不参与 stdout 多文件守卫。所有配置先统一加载并校验，避免
多目标部分写入；非法配置与非法 CLI 行宽均为无码配置错误 / exit 1。

**实测**：开工 test **640/0**；收尾 check exit 0 / 3 warnings（既有 `dump_of` 与两条 snake_case 测试名，非本轮新增）、test
**644 passed / 0 failed**（`fmt` 41 → **43**、`cli` 62 → **64**），release build exit 0。
`scripts/f45-e2e.py --apply` **18/18 PASS**。三处变异（非 `.infy` 守卫、配置应用、CLI 覆盖顺序）
均 **exit 101 / test result: FAILED**，每次按字节 + SHA-256 复原，复原后 control **exit 0**。
tour 七连全 0，C11 **12512**、产物 **205060**、build-id `d7c4408e…370015`、节点表
7/8/9/10/16/20 未变；C 四链全 0，rt **32387/0**，IFBC 两侧各 **180/180** 且输出相同；
conformance **83 = 77 Pass / 0 Fail / 6 Blocked，exit 1**。

**边界**：D-65 只裁 `fmt` 的文件选择与配置消费，不声称 §9.5 以外表面已实现。下一任务按顺序取
**F46**（三份 PowerShell 审计脚本的 UTF-8 日志），F72 的阶段 [8] std 调用发射仍未修。
"""
    append_after("status", "## F44 轮（", f45_status.replace("@DATE@", run_date))

    replace("backlog",
        "- [ ] F45 **§9.5 第 11 条",
        "- [x] F45 **§9.5 第 11 条")
    replace("backlog",
        "`check_file`/`InfyfmtConfig` 两条臂接进 `fmt_cmd`（或删除并登记不可达）。\n- [ ] F46",
        "`check_file`/`InfyfmtConfig` 两条臂接进 `fmt_cmd`（或删除并登记不可达）。\n"
        "      **cron-51 验收**：逐文件取最近 `.infyfmt`，排除 glob 相对配置目录；显式 `--max-width` > 配置 `max_width` > 默认 100。非 `.infy` 与排除项只打 stderr `N-`，不读源码、不解析、不写盘，且不参与 stdout 多文件守卫；`--check` 实际调用 `check_file`。配置先统一加载，非法配置/CLI 宽度在写盘前 exit 1。release **18/18 PASS**，三处变异各 exit 101 并复原后 control exit 0；库测试 **640 → 644 passed / 0 failed**（`fmt` 41→43、`cli` 62→64），check **" + CHECK_DETAIL + "**。偏差 **D-65**；实现与文档同笔交付。F46 与 F72 仍未修。\n- [ ] F46")
    replace("backlog",
        "> **cron-50 轮收尾（2026-11-28）：F44 勾 `[x]`，下一任务 = F45；F72 仍未修**。\n"
        "> F44 已让裸 `fmt` 对唯一文件只把规范 UTF-8 字节写 stdout且绝不写盘，多文件默认 exit 1 且零写盘；只有 `-w` 写盘，`--check` 只检查。\n"
        "> 基线 **638 → 640 passed / 0 failed**（`cli` 60→62）、check **0 warning**、release **7/7**、两处变异证红并复原，tour/C/conformance 回归通过。\n"
        "> 本轮不跳号；按顺序取 F45（非 `.infy` 跳过与 `.infyfmt` 接入），既有卫生欠账不在范围。",
        "> **cron-51 轮收尾（@DATE@）：F45 勾 `[x]`，下一任务 = F46；F72 仍未修**。\n"
        "> F45 已让非 `.infy`/排除项零诊断跳过，逐文件消费最近 `.infyfmt`；显式 `--max-width` > 配置 > 默认 100，`--check` 走 `check_file`。\n"
        "> 基线 **640 → 644 passed / 0 failed**（`fmt` 41→43、`cli` 62→64）、check **" + CHECK_DETAIL + "**、release **18/18**、三处变异证红并复原，tour/C/conformance 回归通过。\n"
        "> 本轮不跳号；按顺序取 F46（三份 PowerShell 审计脚本 UTF-8 日志），既有卫生欠账不在范围。".replace("@DATE@", run_date))

    replace("deviations",
        "**没被这条偏差覆盖、仍开着的一件**：\n"
        "F45（§9.5 第 11/14 条的两个入口 `fmt::check_file` / `InfyfmtConfig::parse` 在 `src/` 里零调用点）。\n"
        "F43 已由 **D-63** 裁定并修复，F44 已由 **D-64** 裁定并修复。D-51(b)(c) 只规定\"目录→哪些文件\"和\"空集怎么报\"；\"`-w` 才写盘\"已由 D-64 定死，\"非 `.infy` 跳过\"仍等 F45 裁决。",
        "**当前边界**：F45 已由 **D-65** 裁定并修复，F43/F44 分别由 **D-63/D-64** 修复。\n"
        "D-51(b)(c) 只规定\"目录→哪些文件\"和\"空集怎么报\"；\"`-w` 才写盘\"由 D-64 定死，\n"
        "\"非 `.infy` 跳过\"与 `.infyfmt` 的发现/优先级由 D-65 定死。")
    replace("deviations",
        "   不改变 §9.5 的格式化规则，也不把 F45 的非 `.infy` 跳过或 `.infyfmt` 接入读成已完成。",
        "   不改变 §9.5 的格式化规则；F45 的非 `.infy` 跳过与 `.infyfmt` 接入已由 D-65 单独裁定并落地。")
    d65 = """## D-65 §9.5 第 11/14 条的 CLI 消费：逐文件最近 `.infyfmt`、配置目录相对排除、显式行宽优先

§9.5 已规定非 `.infy` 不处理、`.infyfmt` 只允许 `exclude`/`max_width` 且宽度只有 80/100/120，
却没有规定配置发现范围、排除 glob 的基准目录、CLI 与配置冲突时谁优先，也没有给配置错误分配诊断码。
F45 把既有 `fmt::check_file`/`InfyfmtConfig` 接进真实 CLI，并定死以下规则：

1. **跳过发生在读源码之前。** 显式非 `.infy` 与命中排除的 `.infy` 只在 stderr 打 `N-:` 通知，
   不读源码、不词法/语法解析、不写盘，也不产诊断；全部目标被跳过时 exit 0。跳过项不计入
   D-64 的 stdout 多文件守卫，因此一个排除项加一个保留文件仍可输出那一份规范字节。
2. **每个目标文件独立取最近配置。** 从文件父目录向上查找第一个 `.infyfmt`；无参数 module 调用
   按 module 内每个文件分别查找，子目录配置覆盖父配置。排除 glob 相对配置所在目录匹配，路径
   统一用 `/`；无配置时沿用 `FmtOptions` 默认值。
3. **行宽优先级固定为显式 CLI > 配置 > 默认 100。** `--max-width 80|100|120` 覆盖最近配置；
   未给 CLI 时才用配置的 `max_width`。配置只接受规范的两个键，宽度仍封闭为三档。
4. **配置错误是无码配置错误 / exit 1。** 不为 `.infyfmt` 新增或挪用诊断码；非法 CLI 宽度也从
   语法诊断 `E-0053` 更正为普通配置错误。所有目标先加载并校验配置，再开始任何写入，避免
   多目标在一份坏配置出现后部分写盘。
5. **`--check` 与写入/default 模式各走既有真实入口。** `--check` 调用 `fmt::check_file`，
   default/`-w` 调用 `fmt::format_file`；D-64 的纯 stdout、只有 `-w` 写盘规则不变。

锁点 = `fmt::tests::{check_skips_non_infy_without_diagnostics, check_skips_excluded_infy_without_diagnostics}`
与 `cli::tests::{fmt_explicit_non_infy_path_is_skipped_without_writing, fmt_loads_nearest_infyfmt_and_cli_width_overrides_it}`。
release `scripts/f45-e2e.py --apply` **18/18 PASS**；`scripts/f45-mutation-probe.py --apply`
三处变异各得 exit 101 / `test result: FAILED`，按字节 + SHA-256 复原后 control exit 0。

"""
    insert_before("deviations", "## D-52 ", d65)

    runlog = ("| cron-51 | @NOW@ | **F45 勾 `[x]`，下一任务 F46；F72 保留未修**。锁 `prod-loop-51`；"
              "首次在未读 RUNLOG 末行前误取 `prod-loop-67`，当即 release 后按末行 `cron-50` 更正为 51。"
              "非 `.infy`/排除项只打 `N-` 且零读取源码/零诊断/零写盘；逐文件取最近 `.infyfmt`，排除相对配置目录，"
              "显式 `--max-width` > 配置 > 默认 100，`--check` 走 `check_file`，非法配置在写盘前统一失败。补偏差 **D-65**；实现与文档同笔交付。 | "
              "`cargo check --offline --lib -j 1`；`cargo test --offline --lib -j 1`；`cargo test --offline --lib -j 1 fmt::tests::check_skips_`；"
              "`cargo test --offline --lib -j 1 cli::tests::fmt_`；`cargo build --offline --release -j 1`；`python3 scripts/f45-e2e.py --apply`；"
              "`python3 scripts/f45-mutation-probe.py --apply`；tour 七连；C 四链；`target/release/infy.exe conformance --report`；"
              "`python3 scripts/sync-doc-numbers-f45.py --apply`；`python3 scripts/check-doc-numbers.py` | "
              "开工 test **640/0**；收尾 check **exit 0 / " + CHECK_DETAIL + "**、test **644 passed / 0 failed**"
              "（`fmt` 41→**43**、`cli` 62→**64**）；release build **exit 0**；F45 release 探针 **18/18 PASS**；"
              "三处变异均 **exit 101 / FAILED**，按字节 + SHA-256 复原后 control **exit 0**；tour 七连全 **0**，"
              "C11 **12512**、产物 **205060**、build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20；C 四链全 **0**，"
              "rt **32387/0**，IFBC **180/180 ×2** + `cmp` 相同；conformance **83 = 77 Pass / 0 Fail / 6 Blocked，exit 1**。 | "
              "① 推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填；"
              "② 回查覆盖本笔交付树的 run：步 7 应 **644/0**、步 8 告警 **0**（step 7 已编译并缓存，3 条 warning 出现在 test 日志）、步 10 rt **32387/0**；③ 下一任务 **F46**，F72 保留未修；"
              "④ 既有仓库卫生欠账不在本轮范围。 |\n").replace("@NOW@", stamp)
    append_after("runlog", "| cron-50 |", runlog)

    repair("README", "`cli` 62 → **66**", "`cli` 62 → **64**")
    repair("coverage", "`cli` 62 → **66**", "`cli` 62 → **64**")
    repair("coverage", "| `cli` | **66** |", "| `cli` | **64** |")
    repair("status", "`fmt` 41→43、`cli` 62→66", "`fmt` 41→43、`cli` 62→64")
    repair("status", "`cli` 62 → **66**", "`cli` 62 → **64**")
    repair("status", "`cli` **66**（", "`cli` **64**（")
    repair("status", "79+58+43+**66**+", "79+58+43+**64**+")
    repair("backlog", "`cli` 62→66", "`cli` 62→64")
    repair("runlog", "`cli` 62→**66**", "`cli` 62→**64**")
    repair("status", OLD_STATUS_CHECK, NEW_STATUS_CHECK)
    repair("runlog", OLD_CHECK_DETAIL, NEW_CHECK_DETAIL)
    repair("backlog", OLD_BACKLOG_CHECK, NEW_BACKLOG_CHECK)
    repair("backlog", OLD_POINTER_CHECK, NEW_POINTER_CHECK)
    repair("runlog", "步 7 应 **644/0**、步 8 告警 **3**、步 10 rt **32387/0**",
           "步 7 应 **644/0**、步 8 告警 **0**（step 7 已编译并缓存，3 条 warning 出现在 test 日志）、步 10 rt **32387/0**")
    repair("runlog", "步 7 应 **644/0**、步 8 告警 **0**、步 10 rt **32387/0**",
           "步 7 应 **644/0**、步 8 告警 **0**（step 7 已编译并缓存，3 条 warning 出现在 test 日志）、步 10 rt **32387/0**")

    changes = {key: [] for key in paths}
    failures = 0
    for kind, key, old, new, expected in rules:
        text = texts[key]
        if kind == "repair":
            found = text.count(old)
            if found:
                texts[key] = text.replace(old, new)
                changes[key].append("repair " + old[:48])
                print("HIT %s repair count=%d %s" % (key, found, old[:48]))
            elif new in text:
                print("ALREADY %s %s" % (key, old[:48]))
            else:
                print("FAIL %s repair anchor missing %s" % (key, old[:80]))
                failures += 1
            continue
        if kind in ("append", "insert"):
            if kind == "append" and key == "status":
                existing = sum(line.startswith("## F45 轮（") for line in text.splitlines())
                if existing == 1:
                    print("ALREADY status ## F45 轮")
                    continue
                if existing > 1:
                    print("FAIL status duplicate F45 sections=%d" % existing)
                    failures += 1
                    continue
            if kind == "append" and key == "runlog":
                existing = sum(line.startswith("| cron-51 |") for line in text.splitlines())
                if existing == 1:
                    print("ALREADY runlog | cron-51 |")
                    continue
                if existing > 1:
                    print("FAIL runlog duplicate cron-51 rows=%d" % existing)
                    failures += 1
                    continue
            if new in text:
                print("ALREADY %s %s" % (key, new.splitlines()[0]))
                continue
            found = text.count(old)
            if found != expected:
                print("FAIL %s marker count=%d want=%d %s" % (key, found, expected, old))
                failures += 1
                continue
            if kind == "append":
                if text and not text.endswith("\n"):
                    text += "\n"
                texts[key] = text + new
            else:
                texts[key] = text.replace(old, new + old, 1)
            changes[key].append(kind + " " + new.splitlines()[0])
            print("HIT %s %s %s" % (key, kind, new.splitlines()[0]))
            continue
        if key == "backlog" and old.startswith("> **cron-50 轮收尾") and "> **cron-51 轮收尾" in text:
            print("ALREADY backlog cron-51 pointer")
            continue
        found = text.count(old)
        normalized = normalize_for_sync(text)
        repaired_new = normalize_for_sync(new)
        if found == expected:
            texts[key] = text.replace(old, new, expected)
            changes[key].append(old[:48])
            print("HIT %s count=%d %s" % (key, found, old[:48].replace("\n", "\\n")))
        elif found == 0 and repaired_new in normalized:
            print("ALREADY %s %s" % (key, old[:48].replace("\n", "\\n")))
        else:
            print("FAIL %s count=%d want=%d %s" % (key, found, expected, old[:80].replace("\n", "\\n")))
            failures += 1

    mode = "APPLY" if args.apply else "DRYRUN"
    changed_files = sum(bool(v) for v in changes.values())
    if args.apply and not failures:
        pending = []
        try:
            for key, path in paths.items():
                if texts[key] == originals[key]:
                    continue
                data = texts[key].encode("utf-8")
                if boms[key]:
                    data = b"\xef\xbb\xbf" + data
                data = data.replace(b"\n", endings[key].encode("ascii"))
                tmp = path.with_name(path.name + ".f45.tmp")
                tmp.write_bytes(data)
                pending.append((key, path, tmp, data))
            for key, path, tmp, data in pending:
                os.replace(tmp, path)
                if path.read_bytes() != data:
                    raise RuntimeError("post-write bytes differ: %s" % path)
                print("WROTE %s %d -> %d bytes rules=%d" % (path, original_sizes[key], len(data), len(changes[key])))
        except Exception as exc:
            print("FAIL %s" % exc)
            failures += 1
            for _, _, tmp, _ in pending:
                try:
                    tmp.unlink()
                except FileNotFoundError:
                    pass
    print("%s rules=%d changed_files=%d failures=%d" % (mode, len(rules), changed_files, failures))
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("%s %s changed_files=%d failures=%d\n" % (datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S"), mode, changed_files, failures))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
