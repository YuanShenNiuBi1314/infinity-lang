#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Sync F55 delivery documentation; dry-run by default."""
import datetime
import io
import os
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "sync-doc-numbers-f55.log"
FILES = {
    "backlog": ROOT / "docs" / "BACKLOG.md",
    "status": ROOT / "docs" / "status.md",
    "coverage": ROOT / "docs" / "coverage.md",
    "readme": ROOT / "README.md",
    "deviations": ROOT / "docs" / "spec-deviations.md",
    "runlog": ROOT / "docs" / "RUNLOG.md",
}


def replace_once(text, old, new, label):
    count = text.count(old)
    if count != 1:
        at = text.find(old.split("（")[0])
        context = repr(text[max(0, at - 30):at + len(old) + 30]) if at >= 0 else "anchor prefix absent"
        raise RuntimeError(f"{label}: anchor count={count}; context={context}")
    return text.replace(old, new, 1)


def main():
    apply = "--apply" in sys.argv[1:]
    texts = {name: path.read_text(encoding="utf-8") for name, path in FILES.items()}
    before = dict(texts)
    if "## F55 轮（2026-11-29，cron-59）" in texts["status"] and "| cron-59 |" in texts["runlog"]:
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as stream:
            stream.write("NOOP F55 documentation already synchronized\n")
        print("NOOP F55 documentation already synchronized")
        return 0
    if "## F55 轮（2026-11-29，cron-59）" not in texts["status"]:
        texts["status"] += """

## F55 轮（2026-11-29，cron-59）：显式 return 路径不是缺少返回值

`sema` 不再把 `Block::tail == None` 等同于缺返回值：`block_always_returns` /
`expr_always_returns` 保守证明 return、两支 if、非空且无 guard 的 match、块与 unsafe
块的路径完备性；缺 else、guard、可穿过臂、空体与 break 均不构成证明。所有路径返回的
尾表达式不再强制返回 `()`。`codegen` 复用同一证明，显式 return 路径不生成
`ifres_`/`mres_`/`bres_` 临时量；普通结果临时量按类型使用 `= 0` 或聚合的 `= {0}`。

实测：基线 **665/0 → 672/0**（`sema` 57→**63**、`codegen` 40→**41**）；
`cargo check --offline --lib -j 1` exit 0，3 条既有 warning 未变；release e2e
**14/14 PASS**（6 正例、8 负例）；9 处变异全部证红，按字节 + SHA-256 + CRLF
复原后 7 条 control 全绿；tour 七连全 exit 0；conformance **85 = 79 Pass / 0 Fail /
6 Blocked，exit 1**。实现提交见 RUNLOG 的 cron-59 做账行。
"""

    if "- [ ] F55 **以 `return v;` 收尾" in texts["backlog"]:
        old = "- [ ] F55 **以 `return v;` 收尾、没有尾表达式的函数体一律吃 `E-0053 · 缺少返回值`**（F13 轮量到，未改）："
        new = "- [x] F55 **以 `return v;` 收尾、没有尾表达式的函数体不再误报 `E-0053 · 缺少返回值`**（2026-11-29，cron-59 完成；实现提交见 RUNLOG cron-59 做账行）："
        texts["backlog"] = replace_once(texts["backlog"], old, new, "F55 checkbox")
        old = "      体尾判据要引入\"该路径是否已发散\"（`Ty::Never` 已有），别把 `if` 缺一支也放过去。"
        new = old + "\n      实测 **672 passed / 0 failed**（`sema` +6、`codegen` +1），release e2e **14/14**、9 处变异证红且 control 全绿；缺 else、guard、fallthrough、空体与 break 均仍被拒绝。实现提交见 RUNLOG cron-59 做账行。"
        texts["backlog"] = replace_once(texts["backlog"], old, new, "F55 evidence")

    pointer = """> **cron-59 轮收尾（2026-11-29）：F55 勾 `[x]`，下一任务 F56；F72/F73/F74 仍未修**。
> 显式 return 与所有路径返回的 if/match/块不再误报；缺 else、guard、可穿过路径、空体与 break 仍拒绝；后端不为返回路径生成结果临时量，并区分标量与聚合零初始化。
> 基线 **665 → 672 passed / 0 failed**（`sema` 57→63、`codegen` 40→41）、check **exit 0 / 3 条既有 warning**；release e2e **14/14 PASS**、9 处变异证红并复原、control 全绿；tour 七连全 0；conformance **85 = 79/0/6，exit 1**。实现提交见 RUNLOG cron-59 做账行。
> 本轮不跳号；下一任务为 F56。推送结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填。

"""
    if "cron-59 轮收尾" not in texts["backlog"]:
        texts["backlog"] = replace_once(texts["backlog"], "> **cron-58 轮收尾", pointer + "> **cron-58 轮收尾", "current pointer")

    texts["status"] = replace_once(
        texts["status"],
        "test result: ok. 665 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F54 轮",
        "test result: ok. 672 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F55 轮 665 → 672**（`sema` 57→**63** = 显式 return 路径完备性六锁；`codegen` 40→**41** = 返回路径无结果临时量与类型正确零初始化）；**F54 轮",
        "status total",
    )
    texts["status"] = replace_once(texts["status"], "`codegen` **40**（**F52 轮", "`codegen` **41**（**F55 轮 +1** = 显式 return 路径无结果临时量与标量/聚合零初始化；**F52 轮", "status codegen")
    texts["status"] = replace_once(texts["status"], "`sema` **57**（**F52 轮", "`sema` **63**（**F55 轮 +6** = 直接 return、if 两支、缺 else、match 全臂/guard/fallthrough、空体与 break 的路径证明；**F52 轮", "status sema")
    texts["status"] = replace_once(texts["status"], "= **665**（逐模块相加：79+59+43+**67**+**40**+**34**+27+**40**+24+**57**", "= **672**（逐模块相加：79+59+43+**67**+**41**+**34**+27+**40**+24+**63**", "status sum")

    texts["coverage"] = replace_once(texts["coverage"], "| `sema` | **57** |", "| `sema` | **63** | §1.1 P5 显式 return 路径；**F55 轮 +6** = 直接 return、if 两支、缺 else、match 全臂/guard/fallthrough、空体与 break 的成对锁 |", "coverage sema")
    texts["coverage"] = replace_once(texts["coverage"], "| `codegen` | **40** |", "| `codegen` | **41** | **F55 轮 +1** = 显式 return 路径不生成结果临时量或隐式 return，标量 `= 0` 与聚合 `= {0}` 分型 |", "coverage codegen")
    texts["coverage"] = replace_once(texts["coverage"], "`665 passed; 0 failed; 0 ignored`（**F54 轮", "`672 passed; 0 failed; 0 ignored`（**F55 轮 +7** = `sema` 57→**63**、`codegen` 40→**41**：显式 return 路径完备性与后端零初始化；**F54 轮", "coverage total")
    p55 = "| P55 | `python3 scripts/f55-e2e.py --apply` + `python3 scripts/f55-mutation-probe.py --apply` | 6 个正例（直接/绑定 return、if、else-if、match、块）check/build 均 exit 0 且生成 C；8 个负例（空体、缺 else、fallthrough、guard 的语句/尾表达式形态）check/build 均 exit 2 且诊断码精确等于目标码。9 处 sema/codegen 变异均使指定测试 exit 101，源文件按字节 + SHA-256 + CRLF 复原，7 条 control 全绿 | 0 |\n"
    if "| P55 |" not in texts["coverage"]:
        anchor = "| P42 |"
        texts["coverage"] = replace_once(texts["coverage"], anchor, p55 + anchor, "P55 row")

    texts["readme"] = replace_once(texts["readme"], "目前 **665 passed / 0 failed**（**F54 轮", "目前 **672 passed / 0 failed**（**F55 轮 665 → 672**：`sema` 57 → **63** = 显式 return 路径完备性六锁；`codegen` 40 → **41** = 返回路径无结果临时量与类型正确零初始化；**F54 轮", "readme total")

    old = """**登记（本轮不做，实测在 (d) 之后仍然成立）**：**F55** = 任何以 `return v;` 收尾、没有尾表达式的
函数体都吃 `E-0053 · 缺少返回值`，而 `note` 自己写着"函数体没有尾表达式**也没有 return**"（实测
`fn g() -> i64 { return 5; }` = exit 2，用 `target/scratch/f11/infy-old.exe` 复跑证明早于本轮）——
本条的返回站点因此只能测 `E-0042` 那一半。"""
    new = """**F55 已于 2026-11-29（cron-59）修复**：显式 return 与所有路径返回的 if/match/块不再
误报 `E-0053`；缺 else、guard、可穿过路径、空体与 break 仍拒绝。后端复用同一证明，
返回路径不生成结果临时量。实测 672/0、release e2e 14/14、9 处变异证红且 control 全绿；
返回站点范围检查因此同时覆盖合法 `return -128;` 与越界 `return 300;` 两侧。"""
    texts["deviations"] = replace_once(texts["deviations"], old, new, "D-55 F55 status")

    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M")
    row = f"| cron-59 | {stamp} | **F55 完成，下一任务 F56；F72/F73/F74 仍未修**。锁 `prod-loop-59`；显式 return 路径不再误报 E-0053，后端复用路径证明并修正标量/聚合零初始化。实现提交见紧随其后的 cron-59 做账行。 | `cargo check/test --offline --lib -j 1`；`python3 scripts/f55-e2e.py --apply`；`python3 scripts/f55-mutation-probe.py --apply`；tour 七连；`target/release/infy.exe conformance --report`；`python3 scripts/check-doc-numbers.py` | 基线 **665/0 → 672/0**（`sema` 57→**63**、`codegen` 40→**41**）；check **exit 0 / 3 条既有 warning**；e2e **14/14 PASS**；9 处变异全部 **exit 101 / 指定测试 FAILED**，字节 + SHA-256 + CRLF 复原后 7 条 control 全绿；tour 七连全 **0**；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1** | 推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以日志 VERIFY 行与独立 `gh api` 回查为准，未预填；下一任务 **F56**。 |\n"
    if "| cron-59 |" not in texts["runlog"]:
        texts["runlog"] = texts["runlog"].rstrip("\n") + "\n" + row

    lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} sync-doc-numbers-f55"]
    for name, path in FILES.items():
        lines.append(f"{'CHANGE' if texts[name] != before[name] else 'SAME'} {path.relative_to(ROOT)}")
    if apply:
        for name, path in FILES.items():
            if texts[name] != before[name]:
                path.write_text(texts[name], encoding="utf-8", newline="\n")
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        print(f"FAIL {exc}", file=sys.stderr)
        sys.exit(1)
