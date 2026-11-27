#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F43 documentation sync. Dry-run by default; --apply requires the implementation commit."""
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
LOG = ROOT / "logs" / "sync-doc-numbers-f43.log"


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
    args = ap.parse_args()
    commit = args.implementation_commit
    if args.apply and not re.fullmatch(r"[0-9a-f]{7,40}", commit):
        print("FAIL --apply requires --implementation-commit <sha>")
        return 2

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
        "`cargo test --offline --lib` 目前 **635 passed / 0 failed**（**F42 轮 631 → 635**：",
        "`cargo test --offline --lib` 目前 **638 passed / 0 failed**（**F43 轮 635 → 638**：`cli` 57 → **60** = 未知开关、按命令白名单、缺值与独立 conformance 解析器三条锁点；**F42 轮 631 → 635**：")

    replace("coverage",
        "| P1 | `cargo test --offline --lib` | `631 passed; 0 failed; 0 ignored`（**F41 复核轮基线 631 = 首轮 628 + 3**：",
        "| P1 | `cargo test --offline --lib` | `638 passed; 0 failed; 0 ignored`（**F43 轮基线 638 = F42 轮 635 + 3**：`cli` 57 → **60** = 未知开关、按命令白名单、缺值与独立 conformance 解析器三条锁点；**F41 复核轮基线 631 = 首轮 628 + 3**：")
    replace("coverage",
        "`cargo test --offline --lib` 的 **635** 项按模块分布（**F42 轮实测** = 631 + 4：",
        "`cargo test --offline --lib` 的 **638** 项按模块分布（**F43 轮实测** = 635 + 3：`cli` 57 → **60**；**F42 轮实测** = 631 + 4：")
    replace("coverage", "| `cli` | **57** |", "| `cli` | **60** |")
    replace("coverage",
        "`over_wide_discriminants_stop_check_instead_of_wrapping`：同一 module 里两条超宽判别式 ⇒ `check` 与 `build` 都 **exit 2**、渲染里看得见写下的数字） |",
        "`over_wide_discriminants_stop_check_instead_of_wrapping`：同一 module 里两条超宽判别式 ⇒ `check` 与 `build` 都 **exit 2**、渲染里看得见写下的数字；**F43 轮 +3** = 非 conformance 命令先拒未知开关、已知选项按命令收口且缺值显式失败、conformance 保留 D-48(f) 独立解析器，见 P43 与偏差 D-63） |")
    p43 = "| P43 | F43 的开关验收：`cargo test --offline --lib -j 1 cli::tests::` + `python3 scripts/f43-mutation-probe.py --apply` + `python3 scripts/f43-e2e.py --apply`（release 二进制） | `cli` **60 passed / 0 failed**，全库 **638 passed / 0 failed**；两处变异各 **exit 101 / test result: FAILED**，复原后 control **exit 0** 且 SHA-256 一致；release **23/23 PASS** = 8 条拒绝（未知开关、跨命令误用、缺值、`--target=x`、conformance 自有拒绝）+ 15 条已知选项（4 check / 11 build）。**边界**：`--profile`/`-O0..-Oz` 的通过只证明解析器不误拒，不证明优化档已有消费者；`--arg`/`--feature` 仍由 F19/D-35(c) 显式拒绝。偏差 **D-63** | 0 |\n"
    insert_before("coverage", "P6 必须**四个 .c 一起编**", p43)

    replace("status",
        "test result: ok. 619 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F17 轮 613 → 619**",
        "test result: ok. 638 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F43 轮 635 → 638**（`cli` 57→60）；**F17 轮 613 → 619**")
    replace("status",
        "635 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 635；**F42 轮实测** = 631 + 4：",
        "638 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 638；**F43 轮实测** = 635 + 3：`cli` 57 → **60**；**F42 轮实测** = 631 + 4：")
    replace("status",
        "`cli` **57**（C5 轮",
        "`cli` **60**（**F43 轮 +3** = 未知开关统一拒绝、按命令白名单与缺值、conformance 独立解析器；C5 轮")
    replace("status",
        "= **635**（逐模块相加：79+58+41+**57**+",
        "= **638**（逐模块相加：79+58+41+**60**+")
    replace("status",
        "与 `-- --list` 的 635 行一致；F42 轮 +4 = `sema` 四条；",
        "与 `-- --list` 的 638 行一致；F43 轮 +3 = `cli` 三条；F42 轮 +4 = `sema` 四条；")

    f43_status = """
## F43 轮（2026-11-28，cron-49）：未知开关不再静默忽略，已知选项按命令收口（偏差 **D-63**）

`run()` 在 positional 分离后、命令执行前统一扫描选项；未声明 token、已知但属于别的命令的 token、
取值选项缺值以及不支持的 `--target=x` 都 exit 1 并点名原 token。`conformance` 保留自己的解析器，
继续按 D-48(f) 拒绝未知开关，不套用全局白名单。

**实测**：开工 check exit 0、test **635/0**；收尾 check exit 0、test **638 passed / 0 failed**
（`cli` 57 → **60**），release build exit 0。`scripts/f43-e2e.py --apply` **23/23 PASS**：
8 条拒绝全 exit 1，15 条已知选项全通过（check 4 / build 11）。两处变异均 exit 101 且输出
`test result: FAILED`，每次按字节 + SHA-256 复原，复原后 control exit 0。tour 七连全 0，
C11 **12512**、产物 **205060**、build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20 未变；
C 四链全 0，rt **32387/0**，IFBC 两侧各 **180/180** 且输出相同；conformance
**83 = 77 Pass / 0 Fail / 6 Blocked，exit 1**。

**边界**：解析接受不等于语义生效。`--profile` 与 `-O0..-Oz` 当前没有优化档消费者，本轮只保证它们
不被误拒；`--arg`/`--feature` 仍按 F19/D-35(c) 显式拒绝。下一任务是 **F44**（`fmt` 不带 `-w` 也写盘）。
"""
    rules.append(("append", "status", "## F43 轮", f43_status, 1))

    old_f43 = """- [ ] F43 **除 `infy conformance` 外，每个命令都静默忽略未知开关**（F5 轮实测；F5 只修了 positional，没有动这一条）：
      `infy check --bogus-flag examples/tour` → `check ok — 2 file(s) …` + exit **0**（同一条命令不带这个开关时输出逐字相同）。
      对照面 = `conformance_cmd`（`cli.rs` 里唯一显式拒绝未知 `-` 开头 token 的命令，实测会报"未知开关"并 exit 1）。
      危害不是"多了个没用开关"：`--arg`/`--feature` 这类**规范列了但本实现没有消费者**的开关（F19）从 `check`/`build` 进来时
      与打错的开关不可区分 ⇒ 使用者以为构建参数生效了。验收：`infy check --bogus-flag examples/tour` 与
      `infy build --strict-no-such examples/tour` 各 exit **1** 且错误串指名那个开关；已认得的开关逐条不受影响
      （`--strict`/`--deadlock`/`--lenient`/`--target`/`--diag-json`/`--verify-reproducible`/`--reproducible`/`-O0..-O3`/`-Oz`/`--profile`）。
"""
    new_f43 = old_f43.replace("- [ ] F43", "- [x] F43").replace("（F5 轮实测；F5 只修了 positional，没有动这一条）", "（F5 轮定位，F43/cron-49 修复）")
    new_f43 += "      **cron-49 验收**：共享入口按命令白名单拒绝未知/跨命令开关、缺值与 `--target=x`，全部 exit 1 且点名 token；`conformance` 保留 D-48(f) 独立拒绝。release **23/23 PASS**，已知选项 15 条不受影响；两处变异均证红并复原。库测试 **635 → 638 passed / 0 failed**（`cli` 57→60），check **0 warning**。偏差 **D-63**；实现提交 `@COMMIT@`。**边界**：优化档 token 只证明解析接受，不证明其语义已实现；`--arg`/`--feature` 仍按 F19 显式拒绝。\n"
    replace("backlog", old_f43, new_f43.replace("@COMMIT@", commit))
    replace("backlog",
        "> **cron-48 轮收尾（2026-11-28）：F42 勾 `[x]`，下一任务 = F43；F72 仍未修**。\n"
        "> F42 已让 inherent/trait impl 的检查体使用与签名注册相同的具体 `Self`，四种接收者均可解析字段；未知字段与自由 `self` 仍显式拒绝。\n"
        "> 基线 **631 → 635 passed / 0 failed**（`sema` 47→51）、check **0 warning**、真实 CLI 正例 exit 0 / 负例 exit 2、文档数字门禁 exit 0。\n"
        "> 下一任务按顺序取 F43（每个命令静默忽略未知开关），不得把 F42 读成方法调用/发射已全部实现。",
        "> **cron-49 轮收尾（2026-11-28）：F43 勾 `[x]`，下一任务 = F44；F72 仍未修**。\n"
        "> F43 已在共享入口按命令白名单拒绝未知/跨命令开关、缺值与不支持的等号形；`conformance` 保留独立解析器。\n"
        "> 基线 **635 → 638 passed / 0 failed**（`cli` 57→60）、check **0 warning**、release **23/23**、两处变异证红并复原，tour/C/conformance 回归通过。\n"
        "> 本轮不跳号；按顺序取 F44（`fmt` 不带 `-w` 也写盘），不得把解析接受读成优化档或运行参数已实现。")

    replace("deviations",
        "**没被这条偏差覆盖、仍开着的三件**：F43（未知开关被静默忽略）、F44（不带 `-w` 也原地改写文件）、\n"
        "F45（§9.5 第 11/14 条的两个入口 `fmt::check_file` / `InfyfmtConfig::parse` 在 `src/` 里零调用点）。\n"
        "D-51(b)(c) 只规定\"目录→哪些文件\"和\"空集怎么报\"，**没有**规定\"`-w` 才写盘\"和\"非 `.infy` 跳过\"，那两条要等 F44/F45 裁决。",
        "**没被这条偏差覆盖、仍开着的两件**：F44（不带 `-w` 也原地改写文件）、\n"
        "F45（§9.5 第 11/14 条的两个入口 `fmt::check_file` / `InfyfmtConfig::parse` 在 `src/` 里零调用点）。\n"
        "F43 已由 **D-63** 裁定并修复。D-51(b)(c) 只规定\"目录→哪些文件\"和\"空集怎么报\"，**没有**规定\"`-w` 才写盘\"和\"非 `.infy` 跳过\"，那两条要等 F44/F45 裁决。")
    d63 = """## D-63 §13.4 没写未知/跨命令开关的拒绝规则：F43 定为执行前集中校验，`conformance` 保持独立解析

§13.4 列出了每个命令的选项，却没有说未列出的 `-` 开头 token 该怎么办。F5 只让取值选项不吃掉
positional，未知 token 仍被 `split_positional` 丢弃，于是打错的开关与真实构建参数不可区分。
本轮定成以下确定规则：

1. **执行前集中拒绝**。除 `conformance` 外，`run()` 在命令 match 之前扫描完整 argv。未声明 token、
   已声明但不属于当前命令的 token、取值选项缺值，以及本 CLI 不支持的 `--target=x`，全部
   exit **1**，错误串点名原 token；不读取 module、不创建构建输出。
2. **已知集合按命令收口**。`VALUE_OPTS`/`FLAG_OPTS` 是词法事实，`allowed_options(cmd)` 是命令契约。
   `check --target` 等既有接线保持可用；`check --arg`、`build --check` 等跨命令误用不再放行。
3. **`conformance` 不由全局表解释**。它继续使用 `conformance_cmd` 自己的封闭解析器，未知开关按
   D-48(f) 拒绝；`--category` 缺值也仍 exit 1。
4. **解析接受不等于语义实现**。`--profile`/`-O0..-Oz` 目前没有优化档消费者，F43 只保证这些已有 token
   不被误拒，不声称它们改变产物；`--arg`/`--feature` 仍由 F19/D-35(c) 在 `run` 路径显式拒绝。

锁点 = `cli::tests` 的 `every_non_conformance_command_rejects_an_unknown_option_before_doing_work`、
`declared_options_are_not_misclassified_as_unknown_and_values_are_required`、
`conformance_keeps_its_own_option_parser`；release `scripts/f43-e2e.py --apply` **23/23 PASS**。
`scripts/f43-mutation-probe.py --apply` 关闭校验或删掉已知 `--strict` 都各得 exit 101 /
`test result: FAILED`，复原后 control exit 0 且 SHA-256 一致。

"""
    insert_before("deviations", "## D-52 ", d63)

    runlog = ("| cron-49 | 2026-11-28 06:50–@NOW@ | **F43 勾 `[x]`，下一任务 F44；F72 保留未修**。锁 `prod-loop-49`；"
              "共享入口按命令白名单拒绝未知/跨命令开关、缺值与 `--target=x`，`conformance` 保留 D-48(f) 独立解析器。"
              "补偏差 **D-63**，明确解析接受不等于优化档或运行参数已实现。实现提交 `@COMMIT@`。 | "
              "`cargo check --offline --lib -j 1`；`cargo test --offline --lib -j 1`；`cargo test --offline --lib -j 1 cli::tests::`；"
              "`cargo build --offline --release -j 1`；`python3 scripts/f43-e2e.py --apply`；`python3 scripts/f43-mutation-probe.py --apply`；"
              "tour 七连；C 四链；`target/release/infy.exe conformance --report`；`python3 scripts/sync-doc-numbers-f43.py --apply`；"
              "`python3 scripts/check-doc-numbers.py` | 开工 check **exit 0 / 0 warning**、test **635/0**；收尾 check **exit 0 / 0 warning**、"
              "test **638 passed / 0 failed**（`cli` 57→**60**）；release build **exit 0**；F43 release 探针 **23/23 PASS**"
              "（8 拒绝全 exit 1，15 已知选项全通过）；两处变异均 **exit 101 / FAILED**，逐字节 + SHA-256 复原后 control **exit 0**；"
              "tour 七连全 **0**，C11 **12512**、产物 **205060**、build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20；"
              "C 四链全 **0**，rt **32387/0**，IFBC **180/180 ×2** + `cmp` 相同；conformance **83 = 77 Pass / 0 Fail / 6 Blocked，exit 1**。 | "
              "① 推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填；"
              "② 回查覆盖本笔交付树的 run（步 7 应 638/0、步 8 告警 0、步 10 rt 32387/0）；③ 下一任务 **F44**，F72 保留未修；"
              "④ `--profile`/优化档与 F19 运行参数消费者不在本轮范围。 |\n").replace("@COMMIT@", commit).replace("@NOW@", datetime.datetime.now().strftime("%H:%M"))
    rules.append(("append", "runlog", "| cron-49 |", runlog, 1))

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
            tmp = path.with_name(path.name + ".f43.tmp")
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
