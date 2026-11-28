#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F44 documentation sync. Dry-run by default; --apply requires the implementation commit."""
import argparse
import datetime
import os
from pathlib import Path
import re
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "sync-doc-numbers-f44.log"


def read_text(path):
    data = path.read_bytes()
    bom = data.startswith(b"\xef\xbb\xbf")
    text = data.decode("utf-8-sig" if bom else "utf-8")
    crlf = text.count("\r\n")
    lf = text.count("\n") - crlf
    if crlf and lf:
        raise RuntimeError("%s has mixed line endings: CRLF=%d LF=%d" % (path, crlf, lf))
    return text.replace("\r\n", "\n"), "\r\n" if crlf else "\n", bom


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--apply", action="store_true")
    ap.add_argument("--implementation-commit", default="DRYRUN")
    ap.add_argument("--run-at", default=datetime.datetime.now().strftime("%Y-%m-%d %H:%M"))
    args = ap.parse_args()
    commit = args.implementation_commit
    if args.apply and not re.fullmatch(r"[0-9a-f]{7,40}", commit):
        print("FAIL --apply requires --implementation-commit <sha>")
        return 2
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
    for key, path in paths.items():
        text, ending, bom = read_text(path)
        originals[key] = text
        original_sizes[key] = path.stat().st_size
        texts[key] = text
        endings[key] = ending
        boms[key] = bom

    rules = []

    def replace(key, old, new, count=1):
        rules.append(("replace", key, old, new, count))

    def insert_before(key, marker, block):
        rules.append(("insert", key, marker, block, 1))

    replace("README",
        "`cargo test --offline --lib` 目前 **638 passed / 0 failed**（**F43 轮 635 → 638**：",
        "`cargo test --offline --lib` 目前 **640 passed / 0 failed**（**F44 轮 638 → 640**：`cli` 60 → **62** = `fmt_without_w_never_writes_and_w_alone_writes` 与 `fmt_stdout_mode_refuses_multiple_files_without_writing_any` 两条锁点（偏差 **D-64**）；**F43 轮 635 → 638**：")

    replace("coverage",
        "| P1 | `cargo test --offline --lib` | `638 passed; 0 failed; 0 ignored`（**F43 轮基线 638 = F42 轮 635 + 3**：",
        "| P1 | `cargo test --offline --lib` | `640 passed; 0 failed; 0 ignored`（**F44 轮基线 640 = F43 轮 638 + 2**：`cli` 60 → **62** = 裸 `fmt` 只写 stdout 不写盘、多文件默认模式零写盘拒绝两条锁点（偏差 **D-64**）；**F43 轮基线 638 = F42 轮 635 + 3**：")
    replace("coverage",
        "`cargo test --offline --lib` 的 **638** 项按模块分布（**F43 轮实测** = 635 + 3：`cli` 57 → **60**；",
        "`cargo test --offline --lib` 的 **640** 项按模块分布（**F44 轮实测** = 638 + 2：`cli` 60 → **62**；**F43 轮实测** = 635 + 3：`cli` 57 → **60**；")
    replace("coverage", "| `cli` | **60** |", "| `cli` | **62** |")
    replace("coverage",
        "`over_wide_discriminants_stop_check_instead_of_wrapping`：同一 module 里两条超宽判别式 ⇒ `check` 与 `build` 都 **exit 2**、渲染里看得见写下的数字；**F43 轮 +3** = 非 conformance 命令先拒未知开关、已知选项按命令收口且缺值显式失败、conformance 保留 D-48(f) 独立解析器，见 P43 与偏差 D-63） |",
        "`over_wide_discriminants_stop_check_instead_of_wrapping`：同一 module 里两条超宽判别式 ⇒ `check` 与 `build` 都 **exit 2**、渲染里看得见写下的数字；**F43 轮 +3** = 非 conformance 命令先拒未知开关、已知选项按命令收口且缺值显式失败、conformance 保留 D-48(f) 独立解析器，见 P43 与偏差 D-63；**F44 轮 +2** = `fmt_without_w_never_writes_and_w_alone_writes`、`fmt_stdout_mode_refuses_multiple_files_without_writing_any`，见 P44 与偏差 D-64） |")
    p44 = "| P44 | F44 的 `fmt` 验收：`cargo test --offline --lib -j 1 cli::tests::fmt_` + `python3 scripts/f44-mutation-probe.py --apply` + `python3 scripts/f44-e2e.py --apply`（release 二进制） | `cli` **62 passed / 0 failed**，全库 **640 passed / 0 failed**；release **7/7 PASS** = 裸 fmt 纯 stdout/零写盘、`--check` 非规范 exit 2/零写盘、`-w` 才写规范字节、规范文件 check 0、`-w` 幂等、多文件默认 exit 1/零写盘、语法错误 exit 2/零写盘。两处变异各 **exit 101 / test result: FAILED**，按字节 + SHA-256 复原后 control **exit 0**。偏差 **D-64** | 0 |\n"
    insert_before("coverage", "P6 必须**四个 .c 一起编**", p44)

    replace("status",
        "test result: ok. 638 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F43 轮 635 → 638**（`cli` 57→60）；",
        "test result: ok. 640 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F44 轮 638 → 640**（`cli` 60→62）；**F43 轮 635 → 638**（`cli` 57→60）；")
    replace("status",
        "638 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 638；**F43 轮实测** = 635 + 3：`cli` 57 → **60**；",
        "640 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 640；**F44 轮实测** = 638 + 2：`cli` 60 → **62**；**F43 轮实测** = 635 + 3：`cli` 57 → **60**；")
    replace("status",
        "`cli` **60**（**F43 轮 +3** = 未知开关统一拒绝、按命令白名单与缺值、conformance 独立解析器；C5 轮",
        "`cli` **62**（**F44 轮 +2** = 裸 `fmt` 只写 stdout 且不写盘、`-w` 单独写盘与多文件默认零写盘拒绝（D-64）；**F43 轮 +3** = 未知开关统一拒绝、按命令白名单与缺值、conformance 独立解析器；C5 轮")
    replace("status",
        "= **638**（逐模块相加：79+58+41+**60**+",
        "= **640**（逐模块相加：79+58+41+**62**+")
    replace("status",
        "与 `-- --list` 的 638 行一致；F43 轮 +3 = `cli` 三条；",
        "与 `-- --list` 的 640 行一致；F44 轮 +2 = `cli` 两条；F43 轮 +3 = `cli` 三条；")

    f44_status = """
## F44 轮（@DATE@，cron-50）：裸 `fmt` 只写规范 stdout，只有 `-w` 写盘（偏差 **D-64**）

§13.4 给了 `[-w] [--check]`，却没有指定两个开关都不给时的默认模式。F44 定为：唯一输入文件的
规范 UTF-8 字节原样写 stdout，stdout 不混摘要、诊断走 stderr，绝不写盘；多文件默认模式 exit 1
且零写盘，避免无分隔拼接。只有 `-w` 写盘；`--check` 保持只检查，非规范 exit 2。

**实测**：开工 check exit 0 / 0 warning、test **638/0**；收尾 check exit 0 / 0 warning、test
**640 passed / 0 failed**（`cli` 60 → **62**），release build exit 0。`scripts/f44-e2e.py --apply`
**7/7 PASS**。两处变异（裸 fmt 恢复写盘、多文件守卫放宽）均 **exit 101 / test result: FAILED**，
每次按字节 + SHA-256 复原，复原后 control **exit 0**。tour 七连全 0，C11 **12512**、产物
**205060**、build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20 未变；C 四链全 0，rt
**32387/0**，IFBC 两侧各 **180/180** 且输出相同；conformance
**83 = 77 Pass / 0 Fail / 6 Blocked，exit 1**。

**边界**：F45 的非 `.infy` 跳过与 `.infyfmt` 接入仍未修，F72 的阶段 [8] std 调用发射也未修。
下一任务按顺序取 **F45**；既有仓库卫生欠账不在本轮范围。
"""
    rules.append(("append", "status", "## F44 轮（", f44_status.replace("@DATE@", run_date), 1))

    old_f44 = """- [ ] F44 **`infy fmt` 不带 `-w` 就原地改写文件**（F5 轮实测；`-w` 在 §13.4 是"写回"那一档）：
      复跑 = 复制一个 `.infy` 到 `target/scratch/` → `infy fmt <file>`（不给 `-w`、不给 `--check`）→ `cmp` 与副本。
      实测 `1 file(s) formatted` + exit 0，而**字节变了**：`fn main() { }` → `fn main() {}`，且 `#![infy_version]` 与 `package`
      之间的空行被折叠（§9.5 第 6 条）。根因：`fmt_cmd` 只按 `check_only` 分流，写文件那一支从不看 `in_place`
      （`opts.in_place = in_place` 设进了 `FmtOptions`，但 `format_file` 不读它）。
      验收：`infy fmt <file>` 不写盘（把规范字节打到 stdout，或明确报"要写请加 `-w`"并 exit 1，二选一，选定后写 `docs/spec-deviations.md`）；
      成对锁点 = 不带 `-w` 之后 `cmp` 原文件不变 + 带 `-w` 才变。
"""
    new_f44 = old_f44.replace("- [ ] F44", "- [x] F44")
    new_f44 += "      **cron-50 验收**：裸 fmt 对唯一文件把规范 UTF-8 字节写 stdout，不混摘要、诊断走 stderr且零写盘；多文件默认 exit 1 且零写盘；只有 `-w` 写盘，`--check` 只检查且非规范 exit 2。release **7/7 PASS**，两处变异各 exit 101 并复原后 control exit 0；库测试 **638 → 640 passed / 0 failed**（`cli` 60→62），check **0 warning**。偏差 **D-64**；实现提交 `@COMMIT@`。F45 与 F72 仍未修。\n"
    replace("backlog", old_f44, new_f44.replace("@COMMIT@", commit))
    replace("backlog",
        "> **cron-49 轮收尾（2026-11-28）：F43 勾 `[x]`，下一任务 = F44；F72 仍未修**。\n"
        "> F43 已在共享入口按命令白名单拒绝未知/跨命令开关、缺值与不支持的等号形；`conformance` 保留独立解析器。\n"
        "> 基线 **635 → 638 passed / 0 failed**（`cli` 57→60）、check **0 warning**、release **23/23**、两处变异证红并复原，tour/C/conformance 回归通过。\n"
        "> 本轮不跳号；按顺序取 F44（`fmt` 不带 `-w` 也写盘），不得把解析接受读成优化档或运行参数已实现。",
        "> **cron-50 轮收尾（@DATE@）：F44 勾 `[x]`，下一任务 = F45；F72 仍未修**。\n"
        "> F44 已让裸 `fmt` 对唯一文件只把规范 UTF-8 字节写 stdout且绝不写盘，多文件默认 exit 1 且零写盘；只有 `-w` 写盘，`--check` 只检查。\n"
        "> 基线 **638 → 640 passed / 0 failed**（`cli` 60→62）、check **0 warning**、release **7/7**、两处变异证红并复原，tour/C/conformance 回归通过。\n"
        "> 本轮不跳号；按顺序取 F45（非 `.infy` 跳过与 `.infyfmt` 接入），既有卫生欠账不在范围。".replace("@DATE@", run_date))

    replace("deviations",
        "**没被这条偏差覆盖、仍开着的两件**：F44（不带 `-w` 也原地改写文件）、\n"
        "F45（§9.5 第 11/14 条的两个入口 `fmt::check_file` / `InfyfmtConfig::parse` 在 `src/` 里零调用点）。\n"
        "F43 已由 **D-63** 裁定并修复。D-51(b)(c) 只规定\"目录→哪些文件\"和\"空集怎么报\"，**没有**规定\"`-w` 才写盘\"和\"非 `.infy` 跳过\"，那两条要等 F44/F45 裁决。",
        "**没被这条偏差覆盖、仍开着的一件**：\n"
        "F45（§9.5 第 11/14 条的两个入口 `fmt::check_file` / `InfyfmtConfig::parse` 在 `src/` 里零调用点）。\n"
        "F43 已由 **D-63** 裁定并修复，F44 已由 **D-64** 裁定并修复。D-51(b)(c) 只规定\"目录→哪些文件\"和\"空集怎么报\"；\"`-w` 才写盘\"已由 D-64 定死，\"非 `.infy` 跳过\"仍等 F45 裁决。")
    d64 = """## D-64 §13.4 未指定 `fmt` 两个开关都不给时的默认模式：F44 定为纯 stdout，只有 `-w` 写盘

§13.4 只列 `infy fmt [-w] [--check]`，没有规定默认模式；F5 轮的实现因此在不给 `-w` 时也原地
改写文件，与 `-w` 的"写回"语义冲突。本轮把规范未定处定成以下确定规则：

1. **裸 `fmt` = 唯一文件的规范 stdout**。只有一个输入文件且不给 `-w`/`--check` 时，把规范
   UTF-8 字节原样写 stdout，**绝不写盘**。stdout 不混格式化摘要，诊断与错误走 stderr。
2. **多文件默认模式显式拒绝**。不给 `-w` 时若目标不止一个，exit **1**，stdout 为空、stderr
   指明需要 `-w`，且所有输入文件零写盘；不把多份规范文本无分隔拼接成 stdout。
3. **只有 `-w` 写盘**。`fmt -w` 才把规范字节写回文件；重复执行保持幂等。`--check` 保持只检查、
   绝不写盘，非规范文件 exit **2**，规范文件 exit 0。
4. **这是规范未定处的实现选择**。D-51(b)(c) 只裁目录作用域与空集，不裁默认输出模式；本条
   不改变 §9.5 的格式化规则，也不把 F45 的非 `.infy` 跳过或 `.infyfmt` 接入读成已完成。

锁点 = `cli::tests::fmt_without_w_never_writes_and_w_alone_writes` 与
`cli::tests::fmt_stdout_mode_refuses_multiple_files_without_writing_any`。release
`scripts/f44-e2e.py --apply` **7/7 PASS**；`scripts/f44-mutation-probe.py --apply` 的两处变异
各得 exit 101 / `test result: FAILED`，按字节 + SHA-256 复原后 control exit 0。

"""
    insert_before("deviations", "## D-52 ", d64)

    runlog = ("| cron-50 | @NOW@ | **F44 勾 `[x]`，下一任务 F45；F72 保留未修**。锁 `prod-loop-50`；"
              "裸 fmt 对唯一文件只把规范 UTF-8 字节写 stdout，不混摘要、诊断走 stderr且零写盘；多文件默认 exit 1 且零写盘；"
              "只有 `-w` 写盘，`--check` 只检查且非规范 exit 2。补偏差 **D-64**。实现提交 `@COMMIT@`。 | "
              "`cargo check --offline --lib -j 1`；`cargo test --offline --lib -j 1`；`cargo test --offline --lib -j 1 cli::tests::fmt_`；"
              "`cargo build --offline --release -j 1`；`python3 scripts/f44-e2e.py --apply`；`python3 scripts/f44-mutation-probe.py --apply`；"
              "tour 七连；C 四链；`target/release/infy.exe conformance --report`；`python3 scripts/sync-doc-numbers-f44.py --apply`；"
              "`python3 scripts/check-doc-numbers.py` | 开工 check **exit 0 / 0 warning**、test **638/0**；收尾 check **exit 0 / 0 warning**、"
              "test **640 passed / 0 failed**（`cli` 60→**62**）；release build **exit 0**；F44 release 探针 **7/7 PASS**；"
              "两处变异均 **exit 101 / FAILED**，按字节 + SHA-256 复原后 control **exit 0**；tour 七连全 **0**，"
              "C11 **12512**、产物 **205060**、build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20；C 四链全 **0**，"
              "rt **32387/0**，IFBC **180/180 ×2** + `cmp` 相同；conformance **83 = 77 Pass / 0 Fail / 6 Blocked，exit 1**。 | "
              "① 推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填；"
              "② 回查本轮交付树的 run：步 7 应 **640/0**、步 8 告警 **0**、步 10 rt **32387/0**；③ 下一任务 **F45**，F72 保留未修；"
              "④ 既有仓库卫生欠账不在本轮范围。 |\n").replace("@COMMIT@", commit).replace("@NOW@", stamp)
    rules.append(("append", "runlog", "| cron-50 |", runlog, 1))

    changes = {key: [] for key in paths}
    failures = 0
    for kind, key, old, new, expected in rules:
        text = texts[key]
        if kind == "append":
            if old in text:
                print("ALREADY %s %s" % (key, old))
                continue
            if text and not text.endswith("\n"):
                text += "\n"
            texts[key] = text + new
            changes[key].append("append " + old)
            print("HIT %s append %s" % (key, old))
            continue
        if kind == "insert":
            if new in text:
                print("ALREADY %s %s" % (key, new.splitlines()[0]))
                continue
            found = text.count(old)
            if found != expected:
                print("FAIL %s marker count=%d want=%d %s" % (key, found, expected, old))
                failures += 1
                continue
            texts[key] = text.replace(old, new + old, 1)
            changes[key].append("insert " + new.splitlines()[0])
            print("HIT %s insert %s" % (key, new.splitlines()[0]))
            continue
        found = text.count(old)
        if found == expected:
            texts[key] = text.replace(old, new, 1)
            changes[key].append(old[:48])
            print("HIT %s count=%d %s" % (key, found, old[:48].replace("\n", "\\n")))
        elif found == 0 and new in text:
            print("ALREADY %s %s" % (key, old[:48].replace("\n", "\\n")))
        else:
            print("FAIL %s count=%d want=%d %s" % (key, found, expected, old[:80].replace("\n", "\\n")))
            failures += 1

    mode = "APPLY" if args.apply else "DRYRUN"
    if args.apply and not failures:
        for key, path in paths.items():
            if texts[key] == originals[key]:
                continue
            data = texts[key].encode("utf-8")
            if boms[key]:
                data = b"\xef\xbb\xbf" + data
            data = data.replace(b"\n", endings[key].encode("ascii"))
            tmp = path.with_name(path.name + ".f44.tmp")
            tmp.write_bytes(data)
            os.replace(tmp, path)
            print("WROTE %s %d -> %d bytes rules=%d" % (path, original_sizes[key], len(data), len(changes[key])))
    print("%s rules=%d changed_files=%d failures=%d" % (mode, len(rules), sum(bool(v) for v in changes.values()), failures))
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("%s %s commit=%s changed_files=%d failures=%d\n" % (datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S"), mode, commit, sum(bool(v) for v in changes.values()), failures))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
