#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F52 documentation sync. Dry-run by default; --apply preserves each file's EOL."""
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
LOG = ROOT / "logs" / "sync-doc-numbers-f52.log"


def read_text(path):
    data = path.read_bytes()
    bom = data.startswith(b"\xef\xbb\xbf")
    text = data.decode("utf-8-sig" if bom else "utf-8")
    crlf = text.count("\r\n")
    lf = text.count("\n") - crlf
    if crlf and lf:
        raise RuntimeError("%s has mixed CRLF/LF: CRLF=%d LF=%d" % (path, crlf, lf))
    return text.replace("\r\n", "\n"), "\r\n" if crlf else "\n", bom


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--apply", action="store_true")
    ap.add_argument("--commit", required=True)
    ap.add_argument("--run-at", default=datetime.datetime.now().strftime("%Y-%m-%d %H:%M"))
    args = ap.parse_args()
    if not re.fullmatch(r"[0-9a-f]{7,40}", args.commit):
        print("FAIL --commit must be a hexadecimal git object id")
        return 2
    try:
        run_at = datetime.datetime.strptime(args.run_at, "%Y-%m-%d %H:%M")
    except ValueError:
        print("FAIL --run-at must be YYYY-MM-DD HH:MM")
        return 2
    stamp = run_at.strftime("%Y-%m-%d %H:%M")
    run_date = run_at.strftime("%Y-%m-%d")
    commit = args.commit

    paths = {
        "readme": ROOT / "README.md",
        "coverage": ROOT / "docs" / "coverage.md",
        "status": ROOT / "docs" / "status.md",
        "backlog": ROOT / "docs" / "BACKLOG.md",
        "deviations": ROOT / "docs" / "spec-deviations.md",
        "runlog": ROOT / "docs" / "RUNLOG.md",
    }
    originals, texts, endings, boms, sizes = {}, {}, {}, {}, {}
    try:
        for key, path in paths.items():
            text, ending, bom = read_text(path)
            originals[key] = text
            texts[key] = text
            endings[key] = ending
            boms[key] = bom
            sizes[key] = path.stat().st_size
    except Exception as exc:
        print("FAIL %s" % exc)
        return 2

    rules = []

    def replace(key, old, new, count=1):
        rules.append(("replace", key, old, new, count))

    def insert_before(key, marker, block):
        rules.append(("insert", key, marker, block, 1))

    def append(key, block, heading):
        rules.append(("append", key, heading, block, 1))

    replace("readme",
        "`cargo test --offline --lib` 目前 **659 passed / 0 failed**（**F50 轮 656 → 659**：",
        "`cargo test --offline --lib` 目前 **664 passed / 0 failed**（**F52 轮 659 → 664**：`sema` 53 → **57** = 字段/签名/impl 类型单次解析、const 前置定点、包边界与 impl Event 注册；`codegen` 39 → **40** = 常量引用复用 package 限定符号；**F50 轮 656 → 659**：")
    replace("coverage",
        "`659 passed; 0 failed; 0 ignored`（**F50 轮基线 659 = F49 轮 656 + 3**：",
        "`664 passed; 0 failed; 0 ignored`（**F52 轮基线 664 = F50 轮 659 + 5**：`sema` 53 → **57** = 字段/签名/impl 类型单次解析、const 前置定点、包边界与 impl Event 注册；`codegen` 39 → **40** = 常量引用复用 package 限定符号；**F50 轮基线 659 = F49 轮 656 + 3**：")
    replace("coverage",
        "`cargo test --offline --lib` 的 **659** 项按模块分布（**F50 轮实测** = 656 + 3：",
        "`cargo test --offline --lib` 的 **664** 项按模块分布（**F52 轮实测** = 659 + 5：`sema` 53 → **57**；`codegen` 39 → **40**；**F50 轮实测** = 656 + 3：")
    replace("coverage", "| `sema` | **53** |", "| `sema` | **57** |")
    replace("coverage",
        "真实 `StmtKind::Unsafe` 进入/恢复 |",
        "真实 `StmtKind::Unsafe` 进入/恢复；**F52 轮 +5** = `sema` 四条 const 前向/链式求值与环、跨包常量身份、声明类型复用与延后 Dyn 校验、impl Event 先注册，`codegen` 一条跨包常量符号，见 P52 与偏差 D-69） |")
    replace("coverage", "| `codegen` | **39** |", "| `codegen` | **40** |")
    replace("coverage",
        "同诊断坐标、不同 generation 的两个方法各自配对正确函数体 |",
        "同诊断坐标、不同 generation 的两个方法各自配对正确函数体；**F52 轮 +1** = 裸名与 qualified const 均按 package 限定符号发射，跨包同名不误引 |")
    p52 = "| P52 | F52 的阶段 [4] 类型与 const 验收：`cargo test --offline --lib -j 1` + `cargo build --offline --release -j 1` + `python3 scripts/f52-e2e.py --apply` + `python3 scripts/f52-mutation-probe.py --apply` + tour 七连 + C 四链 + `infy conformance --report` | 全库 **664 passed / 0 failed**（`sema` 53→**57**、`codegen` 39→**40**）；release **6/6 PASS** = 后声明 const 与链式 const 均生成 `uint32_t a[4]`/`a[6]` 且布局断言一致、跨包同名 const 的裸名/qualified 引用各发射本包/目标包符号、除零与未知长度各恰一条 `E-0062`/`E-0131`、const 环恰两条 `E-0060`。十一处变异均 **exit 101 / 指定测试 FAILED**，按字节 + SHA-256 + CRLF 复原后七条 control **exit 0**。tour 七连全 0，C11 **12512**、产物 **205001**；rt **32398/0**，IFBC **180/180 ×2** + `cmp`；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。裁定 = **D-69**；实现提交 **`" + commit + "`** | 0 |\n"
    insert_before("coverage", "P6 必须**四个 .c 一起编**", p52)

    replace("status",
        "test result: ok. 659 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F50 轮 656 → 659**（",
        "test result: ok. 664 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F52 轮 659 → 664**（`sema` 53→**57** = 声明类型单次解析、const 前置定点、包边界与 impl Event 注册；`codegen` 39→**40** = 跨包常量符号）；**F50 轮 656 → 659**（")
    replace("status",
        "659 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 659；**F50 轮实测** = 656 + 3：",
        "664 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 664；**F52 轮实测** = 659 + 5：`sema` 53 → **57**；`codegen` 39 → **40**；**F50 轮实测** = 656 + 3：")
    replace("status",
        "· `codegen` **39**（**F49 轮 +1**",
        "· `codegen` **40**（**F52 轮 +1** = 裸名与 qualified const 按 package 限定符号发射；**F49 轮 +1**")
    replace("status",
        "· `sema` **53**（**F47 轮 +2**",
        "· `sema` **57**（**F52 轮 +4** = const 前向/链式求值与环、跨包常量身份、声明类型复用与延后 Dyn 校验、impl Event 先注册；**F47 轮 +2**")
    replace("status",
        "= **659**（逐模块相加：79+59+43+**67**+**40**+**34**+27+**39**+24+**53**+22+22+**24**+15+31+12+19+9+**16**+7+5+2+**10**，与 `-- --list` 的 659 行一致；F50 轮 +3",
        "= **664**（逐模块相加：79+59+43+**67**+**40**+**34**+27+**40**+24+**57**+22+22+**24**+15+31+12+19+9+**16**+7+5+2+**10**，与 `-- --list` 的 664 行一致；F52 轮 +5 = `sema` 四条 + `codegen` 一条；F50 轮 +3")
    replace("status",
        "F72 与既有卫生欠账未修。F50 已由 cron-56 交付，下一任务 = **F52**。",
        "F72 与既有卫生欠账未修。F52 已由 cron-57 交付，下一任务 = **F54**。")
    f52_status = """
## F52 轮（@DATE@，cron-57）：声明类型只解析一次，const 求值与声明顺序无关

字段、函数签名与 impl 自身类型在注册阶段各解析一次，检查阶段复用登记的 `Type`；字段 Dyn 校验
延后到所有 trait 注册完成后。`unresolved_ty_spans` 去重已撤掉，`[u32; 1 / 0]` 只产生一条
`E-0062`。const 先全部登记再定点求值，后声明与链式引用可求值；无进展的环显式失败。常量值和
类型共用 package 限定查找，qualified path 的 `::` 映射为 `/` 且后缀必须唯一；阶段 [8] 也按同一
package 身份取 HIR 符号。impl Event 与 Fn一样先注册，函数体按完整 Span 复用签名。

**实测**：开工 check exit 0、test **659/0**；收尾 check exit 0（缓存无输出）、
test **664 passed / 0 failed**（`sema` 53→**57**、`codegen` 39→**40**），release build exit 0。
`scripts/f52-e2e.py --apply` **6/6 PASS**：后声明/链式 const 的 check/build 均 0，生成 C 分别为
`uint32_t a[4]`/`a[6]` 且 `sizeof` 断言一致；跨包同名 const 的裸名/qualified 引用分别发射本包/目标包符号；除零与未知长度在 check/build 各恰一条根因诊断；
const 环恰两条 `E-0060`。十一处变异均 exit 101 且指定测试 FAILED，按字节 + SHA-256 + CRLF
复原后七条 control exit 0。tour 七连全 0，C11 **12512**、产物 **205001**、build-id 与节点表未变；
C 四链全 0，rt **32398/0**，IFBC **180/180 ×2** + `cmp`；conformance
**85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。实现提交 **`@COMMIT@`**。

**边界**：D-69 只覆盖 struct 字段、函数/impl 签名与常量身份；TypeAlias/Static 的 Dyn 声明
漏校验登记为 F73，同包重名 const 登记为 F74，二者不在本轮验收面。F72 未修，下一任务 = **F54**。
""".replace("@DATE@", run_date).replace("@COMMIT@", commit)
    append("status", f52_status, "## F52 轮（")

    replace("backlog",
        "- [ ] F52 **同一份 `Type` 在阶段 [4] 被解析两遍，而 `const` 表按 item 顺序填充**（F11 轮实测，未改）：",
        "- [x] F52 **声明类型在阶段 [4] 只解析一次，const 前置登记后定点求值**（F11 轮登记，cron-57 交付）：")
    acceptance = """      **cron-57 验收**：字段、函数签名与 impl 自身类型在注册阶段解析一次，检查阶段复用；撤掉 `unresolved_ty_spans`，`[u32; 1 / 0]` 恰一条 `E-0062`。const 全部前置登记后定点求值，`struct S { pub a: [u32; N] } const N: u32 = 4;` 与链式 const 的 release check/build 均 0，生成 `uint32_t a[4]`/`a[6]` 且布局断言一致；未知长度/除零各一条根因诊断，const 环显式 `E-0060`。常量值和类型共用 package 限定查找，qualified path 后缀唯一；impl Event 先注册。库测试 **659 → 664 passed / 0 failed**（`sema` 53→57、`codegen` 39→40），check exit 0 / 3 条既有 warning；release build exit 0，e2e **6/6 PASS**；十一处变异均 exit 101 / 指定测试 FAILED，按字节 + SHA-256 + CRLF 复原后七条 control exit 0。tour 七连全 0，C11 **12512**、产物 **205001**；C 四链全 0，rt **32398/0**，IFBC **180/180 ×2**；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。裁定 = **D-69**；实现提交 **`@COMMIT@`**。
""".replace("@COMMIT@", commit)
    insert_before("backlog", "- [x] F53 **", acceptance)
    residual = """- [ ] F73 **TypeAlias/Static 的 Dyn 声明未在 trait 注册后校验**（F52 终审发现，未改）：
      `type A = dyn Nope;` 与 `static S: dyn Nope` 在 collect 期只登记 `Ty::Dyn`，`check_item`
      没有对应分支，未知 trait/非对象安全 trait 均无 `E-0131`/`E-0167`。验收：两类声明各有未知 trait
      与非对象安全 trait 反例、合法 trait 正例，并确认下游只收到 prune 后的类型。
- [ ] F74 **同包重名 const 的登记索引与求值索引不一致**（F52 终审发现，未改）：
      `declare_const` 后者覆盖 `by_path`，而 `const_value`/`const_index` 的裸名查找取前者，值和类型
      可来自不同声明。验收：同包重名 const 在阶段 [4] 显式拒绝且不进入后续阶段，不借用跨包同名项。
"""
    insert_before("backlog", "- [x] F41 **", residual)
    pointer = """> **cron-57 轮收尾（@DATE@）：F52 勾 `[x]`，下一任务 F54；F72/F73/F74 仍未修**。
> 声明类型在注册阶段只解析一次，检查阶段复用；const 全部前置登记后定点求值，值和类型共用 package 限定查找；阶段 [8] 按同一 package 身份发射符号；impl Event 与 Fn 都先注册。
> 基线 **659 → 664 passed / 0 failed**（`sema` 53→57、`codegen` 39→40）、check **exit 0 / 3 条既有 warning**；release e2e **6/6 PASS**、十一处变异证红并复原、七条 control 全绿；tour 七连全 0，rt **32398/0**，IFBC **180/180 ×2**；conformance **85 = 79/0/6，exit 1**。
> 开工按 RUNLOG 取 `prod-loop-57`，脚本判为 RENEW/TAKE；日志显示 2026-11-28 22:49 有同名未收尾遗留锁，已确认无活跃会话后按超期遗留接手，未手动删除他人锁。实现提交 **`@COMMIT@`**。
> 本轮不跳号；F53 已完成，下一任务为 F54。推送结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填。

""".replace("@DATE@", run_date).replace("@COMMIT@", commit)
    insert_before("backlog", "> **cron-55 轮收尾", pointer)

    current = """**F52 当前纠正（cron-57，2026-11-29）**：上述 (e) 是 F11 当时实测，保留为历史。
字段/签名/impl 类型现于注册阶段解析一次，`unresolved_ty_spans` 已撤；const 全部前置登记后定点
求值，后声明与链式引用可求值，环显式失败。完整裁定与边界见 **D-69**。

"""
    insert_before("deviations", "**变异探针（五条全实测", current)
    d69 = """

## D-69 F52 的阶段 [4] 声明类型与 const 身份

* **(a) 声明类型只有一个解析口。** struct 字段、函数签名、impl 自身类型在注册阶段解析并保存，
  检查阶段只复用与校验，不再对同一 AST 类型调 `ty_from_ast`。`[u32; 1 / 0]` 因此只报一条
  `E-0062`，不靠 `Span` 去重掩盖重复工作。
* **(b) Dyn 字段校验延后。** collect 期只登记 `Ty::Dyn`，所有 trait 注册后再按完整对象安全判据
  校验并 prune；未知 trait 为 `E-0131`，非对象安全为 `E-0167`。该判据只覆盖本轮 struct 字段与
  签名类型，不声称 TypeAlias/Static/enum payload 全部覆盖（F73）。
* **(c) const 先声明后求值。** 所有 `ConstInfo` 先登记，再按轮次定点求值；每轮无进展时对所有
  pending 初值显式报 `E-0060`，Path/Call 不再获得静默豁免。
* **(d) 常量身份以 package 为界。** 裸名只查当前 package；qualified owner 的 `::` 映射为 `/`，
  只接受完整 package 或唯一包路径后缀。值折叠与表达式类型查询共用同一个索引函数，避免值和
  类型分叉；阶段 [8] 从同一 package 身份取 HIR 符号，不再全局按名命中首个常量。同包重名 const
  的拒绝仍是 F74，不在本条中假装已实现。
* **(e) impl 的 Fn/Event 都先注册。** `check_body` 按完整 `Span` 找已登记的 `FnInfo` 并复用
  params/ret；Event 走同一注册通道，不再触发 `expect("registered function")`。
* **(f) 不扩张声明面。** 本轮没有改 HIR 布局规则、C ABI、导入搜索或 std 调用发射；tour 的 C11、
  build-id 与节点表保持不变是复验结果，不是省略验证的理由。
"""
    append("deviations", d69, "## D-69 F52")

    runlog = ("| cron-57 | @NOW@ | **F52 勾 `[x]`，下一任务 F54；F72/F73/F74 保留未修**。锁 `prod-loop-57`；"
              "按 RUNLOG 取号，脚本输出 RENEW/TAKE，日志有 2026-11-28 22:49 同名未收尾遗留锁，确认无活跃会话后按超期遗留接手。声明类型注册一次后复用，const 前置登记并定点求值，常量值和类型共用包限定索引；impl Event 先注册。首路集成终审因远端 403 未产出，另起只读复核后发现阶段 [8] 全局按名取 const 的阻断，已先红后绿修正。修复后只读终审无新增阻断，复指同包重名 const 与 TypeAlias/Static Dyn 漏校验；二者为既有缺口，已分别登记 F74/F73 并明确排除在 D-69 验收面外。全量首次因测试辅助函数改变旧包路径出现 3 条 codegen 失败，恢复原路径语义后 codegen 40/40。C 四链首次把 IFBC 从仓库根运行，夹具按既有约定要求 cwd=`target/scratch` 而报 8 项缺失；改回约定 cwd 后两链各 180/180、cmp 一致。实现提交 `" + commit + "`。 | "
              "`cargo check --offline --lib -j 1`；`cargo test --offline --lib -j 1`；`cargo test --offline --lib -j 1 -- --list`；`cargo build --offline --release -j 1`；"
              "`python3 scripts/f52-e2e.py --apply`；`python3 scripts/f52-mutation-probe.py --apply`；tour 七连；C 四链；"
              "`target/release/infy.exe conformance --report`；`python3 scripts/sync-doc-numbers-f52.py --apply`；`python3 scripts/check-doc-numbers.py` | "
              "开工 check **exit 0 / 3 warnings**、test **659/0**；收尾 check **exit 0（缓存无输出）**、test **664 passed / 0 failed**（`sema` 53→**57**、`codegen` 39→**40**）；release build **exit 0**；e2e **6/6 PASS** = 后声明/链式 const 的精确 C 布局、跨包同名 const 的裸名/qualified 符号、除零/未知长度单诊断、const 环显式失败。十一处变异均 **exit 101 / 指定测试 FAILED**，按字节 + SHA-256 + CRLF 复原后七条 control **exit 0**。"
              "tour 七连全 **0**，C11 **12512**、产物 **205001**、build-id 与节点表未变；C 四链全 **0**，rt **32398/0**，IFBC **180/180 ×2** + cmp；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。 | "
              "① 首次调用 `scripts/push-branch.ps1 -Branch toolchain` 走 HTTPS，因 schannel 连接中断返回 rc=128，独立回查远端仍为 d1a7c72；随后用进程级 `remote.origin.url=ssh://git@ssh.github.com:443/...` 重写调用同一脚本，不改 hosts/git 配置，最终结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填；"
              "② 回查覆盖本笔交付树的 run：步 7 应 **664/0**、步 10 rt **32398/0**；③ 下一任务 **F54**，F35/F72/F73/F74 保留未修；④ D-69 不声称全部声明位置的 Dyn 校验已完成。 |\n").replace("@NOW@", stamp)
    append("runlog", runlog, "| cron-57 |")

    changes = {key: [] for key in paths}
    failures = 0
    for kind, key, old, new, expected in rules:
        text = texts[key]
        if kind == "append":
            heading, block = old, new
            if heading not in text:
                if text and not text.endswith("\n"):
                    text += "\n"
                texts[key] = text + block
                changes[key].append(block.splitlines()[0])
                print("HIT %s append %s" % (key, block.splitlines()[0]))
            else:
                print("ALREADY %s %s" % (key, heading))
            continue
        if kind == "insert":
            marker = new.splitlines()[0]
            if marker in text:
                print("ALREADY %s %s" % (key, marker))
                continue
            found = text.count(old)
            if found != expected:
                print("FAIL %s marker count=%d want=%d %s" % (key, found, expected, old))
                failures += 1
                continue
            texts[key] = text.replace(old, new + old, 1)
            changes[key].append(marker)
            print("HIT %s insert %s" % (key, marker))
            continue
        found = text.count(old)
        if found == expected:
            texts[key] = text.replace(old, new, expected)
            changes[key].append(old[:56].replace("\n", "\\n"))
            print("HIT %s count=%d %s" % (key, found, old[:56].replace("\n", "\\n")))
        elif found == 0 and new in text:
            print("ALREADY %s %s" % (key, old[:56].replace("\n", "\\n")))
        else:
            print("FAIL %s count=%d want=%d %s" % (key, found, expected, old[:96].replace("\n", "\\n")))
            failures += 1

    backlog = texts["backlog"]
    if re.search(r"^- \[ \] F52 ", backlog, re.MULTILINE):
        print("FAIL F52 remains unchecked")
        failures += 1
    if not re.search(r"^- \[x\] F53 ", backlog, re.MULTILINE):
        print("FAIL F53 is not complete")
        failures += 1
    if not re.search(r"^- \[ \] F54 ", backlog, re.MULTILINE):
        print("FAIL F54 is not the next sequential task")
        failures += 1
    for key, marker in (("coverage", "| P52 |"), ("deviations", "## D-69 F52"),
                        ("runlog", "| cron-57 |"), ("status", "## F52 轮（"),
                        ("backlog", "- [ ] F73 **"), ("backlog", "- [ ] F74 **")):
        count = texts[key].count(marker)
        if count != 1:
            print("FAIL %s marker %r count=%d" % (key, marker, count))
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
                tmp = path.with_name(path.name + ".f52.tmp")
                tmp.write_bytes(data)
                pending.append((key, path, tmp, data))
            for key, path, tmp, data in pending:
                os.replace(tmp, path)
                if path.read_bytes() != data:
                    raise RuntimeError("post-write bytes differ: %s" % path)
                print("WROTE %s %d -> %d bytes rules=%d" % (path, sizes[key], len(data), len(changes[key])))
        except Exception as exc:
            print("FAIL %s" % exc)
            failures += 1
            for _, path, tmp, _ in pending:
                try:
                    tmp.unlink()
                except FileNotFoundError:
                    pass
    print("%s total=664 sema=57 codegen=40 rules=%d changed_files=%d failures=%d" %
          (mode, len(rules), changed_files, failures))
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("%s %s commit=%s total=664 sema=57 codegen=40 rules=%d changed_files=%d failures=%d\n" %
                (datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S"), mode, commit, len(rules), changed_files, failures))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
