#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F47 documentation sync. Dry-run by default; --apply preserves each file's EOL."""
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
LOG = ROOT / "logs" / "sync-doc-numbers-f47.log"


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
    ap.add_argument("--commit", default="008e548")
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
        "conformance": ROOT / "conformance" / "README.md",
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
        "`cargo test --offline --lib` 目前 **644 passed / 0 failed**（**F45 轮 640 → 644**：",
        "`cargo test --offline --lib` 目前 **654 passed / 0 failed**（**F47 轮 644 → 654**：`borrow` 23 → **31**、`sema` 51 → **53** = `E-1031` 的全局读/写/借用/复杂 place/显式 move/static 初值门禁与真实 `StmtKind::Unsafe` 状态恢复；**F45 轮 640 → 644**：")
    replace("readme",
        "| §4 | 类型全集、字面量范围、无隐式数字转换、运算符语义、`?` 展开、生命周期 elision、§4.12 数字细节、穷尽性、§2.12 const-eval、`env` 封闭字段集、`unsafe` 六禁令 | 🟡 **51 项独立单测**",
        "| §4 | 类型全集、字面量范围、无隐式数字转换、运算符语义、`?` 展开、生命周期 elision、§4.12 数字细节、穷尽性、§2.12 const-eval、`env` 封闭字段集、`unsafe` 六禁令 | 🟡 **53 项独立单测**")
    replace("readme",
        "）；`?` 展开、elision、穷尽性、const-eval、`unsafe` 六禁令仍只有 tour 证据 |",
        "）；**F47 轮 +2** = `E-1030` 的 unsafe 外裸指针反例与真实 `StmtKind::Unsafe` 的进入/恢复；§4.7.5 的 `E-1030`/`E-1031` 已有锁点，`E-1032`/`E-1033`/`E-1034` 仍显式未实现；`?` 展开、elision、穷尽性与其余 const-eval 面仍只有 tour 证据 |")
    replace("readme",
        "| §4.7 | 借用检查 | ✅ 15 项：`E-1001`/`E-1002`/`E-1004`/`E-1005`/`E-1006` 正反例 + `E-0121` 4 项（A4 轮补；其判据低估数值绑定，见偏差 D-19 / BACKLOG F7） |",
        "| §4.7 | 借用检查 + `static mut` 的 unsafe 边界 | 🟡 **31 项**：`E-1001`/`E-1002`/`E-1004`/`E-1005`/`E-1006` 正反例 + `E-0121` 11 项（D-19）+ **F47 轮 8 项 `E-1031`**（unsafe 外读/写、语句 unsafe 恢复、局部遮蔽、与 `E-0121` 独立、索引读、显式 move、static 初值）。`E-1031` 与 `E-0121` 是两个格子；`E-1032`/`E-1033`/`E-1034` 仍未实现 |")
    replace("readme", "今天 83 条 = Pass 77 / Blocked 6 / Fail 0", "今天 85 条 = Pass 79 / Blocked 6 / Fail 0")
    replace("readme", "首批 **83 条 / 17 个分类**", "当前 **85 条 / 17 个分类**")
    replace("readme", "今天 `83 条：Pass 77 / Fail 0 / Blocked 6`", "今天 `85 条：Pass 79 / Fail 0 / Blocked 6`")
    replace("readme", "覆盖 **83/2300 ≈ 3.6%**", "覆盖 **85/2300 ≈ 3.7%**")
    replace("readme", "外部用例已有 83 条而 §12 要求 2300", "外部用例已有 85 条而 §12 要求 2300")
    replace("readme", "另有 **83 条 §12 外部用例**：77 Pass / 6 Blocked / 0 Fail", "另有 **85 条 §12 外部用例**：79 Pass / 6 Blocked / 0 Fail")
    replace("readme", "E1 轮已有 **83 条 / 17 个分类**，对 §12 要求的 2300 是 3.6%", "E1 轮首批 83 条，F47 轮现有 **85 条 / 17 个分类**，对 §12 要求的 2300 是 3.7%")
    replace("readme", "今天 `Pass 77 / Fail 0 / Blocked 6`", "今天 `Pass 79 / Fail 0 / Blocked 6`")
    replace("readme", "`conformance/cases/**` 83 条用例", "`conformance/cases/**` 85 条用例")
    replace("readme", "而这里是 **83/2300 ≈ 3.6%**", "而这里是 **85/2300 ≈ 3.7%**")
    replace("readme",
        "`83 条用例 · Pass 77 · Fail 0 · Blocked 6 · 通过率 92.8% · 规范目标 2300（覆盖 83，缺口 2217）` ⇒ **exit 1**",
        "`85 条用例 · Pass 79 · Fail 0 · Blocked 6 · 通过率 92.9% · 规范目标 2300（覆盖 85，缺口 2215）` ⇒ **exit 1**")
    replace("readme", "92.8% 说的是\"已写的 83 条里过了 77 条\"", "92.9% 说的是\"已写的 85 条里过了 79 条\"")
    replace("readme", "合计 2217 条", "合计 2215 条")

    replace("coverage",
        "| P1 | `cargo test --offline --lib` | `644 passed; 0 failed; 0 ignored`（**F45 轮基线 644 = F44 轮 640 + 4**：",
        "| P1 | `cargo test --offline --lib` | `654 passed; 0 failed; 0 ignored`（**F47 轮基线 654 = F46 轮 644 + 10**：`borrow` 23 → **31**、`sema` 51 → **53** = `E-1031` 全局读/写/借用/复杂 place/显式 move/static 初值门禁与真实 `StmtKind::Unsafe` 状态恢复；**F45 轮基线 644 = F44 轮 640 + 4**：")
    replace("coverage", "**83 条外部用例 / 17 个分类**：77 Pass、6 Blocked", "**85 条外部用例 / 17 个分类**：79 Pass、6 Blocked")
    replace("coverage",
        "**83 条用例 · Pass 77 · Fail 0 · Blocked 6 · 通过率 92.8% · 规范目标 2300（覆盖 83，缺口 2217）**",
        "**85 条用例 · Pass 79 · Fail 0 · Blocked 6 · 通过率 92.9% · 规范目标 2300（覆盖 85，缺口 2215）**")
    replace("coverage", "当前 92.8% 且覆盖 83/2300", "当前 92.9% 且覆盖 85/2300")
    replace("coverage",
        "`cargo test --offline --lib` 的 **644** 项按模块分布（**F45 轮实测** = 640 + 4：",
        "`cargo test --offline --lib` 的 **654** 项按模块分布（**F47 轮实测** = 644 + 10：`borrow` 23 → **31**、`sema` 51 → **53**；**F45 轮实测** = 640 + 4：")
    replace("coverage", "| `sema` | **51** |", "| `sema` | **53** |")
    replace("coverage", "见 D-62 |", "见 D-62；**F47 轮 +2** = `E-1030` unsafe 外反例与真实 `StmtKind::Unsafe` 进入/恢复 |")
    replace("coverage",
        "| `borrow` | 23 | §4.7 借用检查 + §4.3/UB-006 `E-0121`（**11 项** = 3 条正例 + 7 条反例（含 A4 轮留下的 3 条不误报边界）+ 1 条 span 锁点；F7 轮判据换形后的实测分组） |",
        "| `borrow` | **31** | §4.7 借用检查 + §4.3/UB-006 `E-0121` **11 项**（D-19）+ §4.7.5 `E-1031` **8 项**（F47：unsafe 外读/写、真实语句 unsafe 恢复、局部遮蔽、与 `E-0121` 独立、索引读不被写目标豁免、显式 move、static 初值）；`E-1032`/`E-1033`/`E-1034` 仍未实现 |")
    replace("coverage", "、`unsafe` 六禁令仍只有 P3；", "；§4.7.5 的 `E-1030`/`E-1031` 已有独立锁点，`E-1032`/`E-1033`/`E-1034` 仍显式未实现；")
    replace("coverage",
        "| §4.7 借用检查 | `src/borrow.rs` | 🟡 | 22 项：`E-1001`/`E-1002`/`E-1004`/`E-1005`/`E-1006` 正反例 + `E-0121` **11 项**（F7 轮判据换形：可调用体写 / ≥2 条链写 / 唯一写链被 `start` 点名 ⇒ 报，链内局部 `var`、单链且无人 start、`Arc`/`Mutex`/`Channel` 载体、同名遮蔽 ⇒ 不报；span = 写入处主区域 + 声明处第二区域 + note 座标）。D-19 **已裁决**（原判据两头都错：数值不排除、链内 `var` 不入选）。**缺口**：读侧竞争未做；§4.3 的闭包捕获跨焦点与跨链裸 `&mut T` 两面在当前前端**不可表达**（`start` 不带实参、闭包无跨焦点通道）⇒ **无发射点**；§4.7.5 的 `E-1031`/`E-1032`/`E-1033`/`E-1034` 四项 0 发射点（`E-1030` 3 处、`E-0721` 2 处在发），实测链体内写 `static mut` 的 module `infy check` 给 0 error / exit 0 ⇒ BACKLOG **F47** |",
        "| §4.7 借用检查 / §4.7.5 unsafe | `src/borrow.rs` + `src/sema.rs` | 🟡 | **31 项**：既有借用与 `E-0121` 11 项（D-19）+ F47 的 `E-1031` 8 项。`E-1031` 已实现：unsafe 外读/写/借用/显式 move/static 初值直接读全局可变均报；复杂赋值目标只豁免根 place 的读，索引仍检查；局部遮蔽不误报；unsafe 内放行且退出恢复。`E-1030` 与 `E-0721` 原已在发，F47 另补真实 `StmtKind::Unsafe` 的 sema 状态锁。`E-1032`/`E-1033`/`E-1034` **显式未实现**。**剩余缺口**：读侧竞争、闭包捕获跨焦点与跨链裸 `&mut T`（当前前端不可表达）仍未做 |")
    replace("coverage",
        "| `4.7-ownership` | §12.1 | §4.7 所有权/借用/生命周期 | 200 | 7 | 6 | 0 | 1 | 85.7% | 193 | 覆盖缺口 + Blocked（F34） |",
        "| `4.7-ownership` | §12.1 | §4.7 所有权/借用/生命周期 | 200 | 9 | 8 | 0 | 1 | 88.9% | 191 | 覆盖缺口 + Blocked（F34） |")
    replace("coverage", "小计 §12.1：规范目标 1244 · 用例 46 · Pass 43 · Fail 0 · Blocked 3 · 缺口 1198", "小计 §12.1：规范目标 1244 · 用例 48 · Pass 45 · Fail 0 · Blocked 3 · 缺口 1196")
    replace("coverage", "**合计：用例 83 · Pass 77 · Fail 0 · Blocked 6 · 通过率 92.8% · 规范目标 2300（覆盖 83，缺口 2217）**", "**合计：用例 85 · Pass 79 · Fail 0 · Blocked 6 · 通过率 92.9% · 规范目标 2300（覆盖 85，缺口 2215）**")
    replace("coverage", "合计 2217 条", "合计 2215 条")
    replace("coverage", "**覆盖缺口（2217 条）**", "**覆盖缺口（2215 条）**")
    replace("coverage", "其余 2217 条也过", "其余 2215 条也过")
    replace("coverage", "覆盖率现在是 83/2300 ≈ **3.6%**", "覆盖率现在是 85/2300 ≈ **3.7%**")
    replace("coverage", "92.8% 是\"已写的 83 条里过了 77 条\"", "92.9% 是\"已写的 85 条里过了 79 条\"")
    replace("coverage", "§12 外部用例已有 83 条但只覆盖 3.6%", "§12 外部用例已有 85 条但只覆盖 3.7%", 2)
    p47 = "| P47 | F47 的 §4.7.5 unsafe 验收：`cargo test --offline --lib -j 1 borrow::tests::` + `cargo test --offline --lib -j 1 sema::tests::` + `cargo build --offline --release -j 1` + `python3 scripts/f47-e2e.py --apply` + `python3 scripts/f47-mutation-probe.py --apply` + `infy conformance --report` | `borrow` **31/0**、`sema` **53/0**，全库 **654 passed / 0 failed**；release **7/7 PASS** = unsafe 外读/写各 `E-1031`、unsafe 表达式内读写通过、真实语句 unsafe 退出后恢复、局部遮蔽不误报、`[lints] E-1031=\"allow\"` 仍为 `E-0093 + E-1031`、lenient 仍为 `E-1031`。五处变异各 **exit 101 / 指定测试 FAILED**，按字节 + SHA-256 + CRLF 复原后 control **exit 0**。§12 新增 0008/0009 正反例，0006 原期望不变；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。六项状态：`E-1030`/`E-0721`/`E-1031` 已实现；`E-1032`/`E-1033`/`E-1034` 显式未实现。实现提交 **`" + commit + "`** | 0 |\n"
    insert_before("coverage", "P6 必须**四个 .c 一起编**", p47)

    replace("status", "小计 §12.1（9 个分类 / 声明 9 个，其中 0 个未运行）：规范目标 1244 · 用例 46 · Pass 43 · Fail 0 · Blocked 3 · 缺口 1198", "小计 §12.1（9 个分类 / 声明 9 个，其中 0 个未运行）：规范目标 1244 · 用例 48 · Pass 45 · Fail 0 · Blocked 3 · 缺口 1196")
    replace("status", "合计：用例 83 · Pass 77 · Fail 0 · Blocked 6 · 通过率 92.8% · 规范目标 2300（覆盖 83，缺口 2217）", "合计：用例 85 · Pass 79 · Fail 0 · Blocked 6 · 通过率 92.9% · 规范目标 2300（覆盖 85，缺口 2215）")
    replace("status", "conformance report — 83 条用例：Pass 77 · Fail 0 · Blocked 6 ⇒ exit 1", "conformance report — 85 条用例：Pass 79 · Fail 0 · Blocked 6 ⇒ exit 1")
    replace("status",
        "644 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 644；**F45 轮实测** = 640 + 4：",
        "654 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 654；**F47 轮实测** = 644 + 10：`borrow` 23 → **31**、`sema` 51 → **53**；**F45 轮实测** = 640 + 4：")
    replace("status", "`pkg` 24 · `sema` **51**（", "`pkg` 24 · `sema` **53**（**F47 轮 +2** = `E-1030` unsafe 外反例与真实 `StmtKind::Unsafe` 进入/恢复；")
    replace("status", "`toml` 15 · `borrow` **23**（", "`toml` 15 · `borrow` **31**（**F47 轮 +8** = `E-1031` 全局读/写、语句 unsafe 恢复、局部遮蔽、与 `E-0121` 独立、索引读、显式 move、static 初值；")
    replace("status",
        "= **644**（逐模块相加：79+58+43+**64**+**40**+**34**+27+**38**+24+**51**+22+22+**24**+15+23+12+19+9+**16**+7+5+2+**10**，与 `-- --list` 的 644 行一致；F45 轮 +4 = `fmt` 两条 + `cli` 两条；",
        "= **654**（逐模块相加：79+58+43+**64**+**40**+**34**+27+**38**+24+**53**+22+22+**24**+15+31+12+19+9+**16**+7+5+2+**10**，与 `-- --list` 的 654 行一致；F47 轮 +10 = `borrow` 八条 + `sema` 两条；F45 轮 +4 = `fmt` 两条 + `cli` 两条；")
    replace("status", "借用检查（`E-1001`/`E-1002`/`E-1004`/`E-1005`/`E-1006`/`E-0121` 正反例）", "借用检查（`E-1001`/`E-1002`/`E-1004`/`E-1005`/`E-1006`/`E-0121`/`E-1031` 正反例）")
    replace("status", "（83 条用例 = 77 Pass / 6 Blocked / 0 Fail、覆盖 83/2300", "（85 条用例 = 79 Pass / 6 Blocked / 0 Fail、覆盖 85/2300")
    replace("status", "**83 条用例 = Pass 77 · Fail 0 · Blocked 6 · 通过率 92.8% · 规范目标 2300（覆盖 83，缺口 2217）**", "**85 条用例 = Pass 79 · Fail 0 · Blocked 6 · 通过率 92.9% · 规范目标 2300（覆盖 85，缺口 2215）**")
    replace("status", "83 条用例只覆盖 §12 目标的 3.6%", "85 条用例只覆盖 §12 目标的 3.7%")
    replace("status", "这里只有 **83 条**（E1 轮搬运", "这里现有 **85 条**（E1 轮首批 83 条，F47 轮 +2")
    replace("status", "覆盖 83/2300 ≈ 3.6%", "覆盖 85/2300 ≈ 3.7%")
    f47_status = """
## F47 轮（@DATE@，cron-53）：`static mut` 的 unsafe 边界与语句状态恢复

§4.7.5 的六项本轮逐条定状态：`E-1030`（裸指针解引用）、`E-0721`（unsafe 外调 A 轨）、
`E-1031`（unsafe 外读写 `static mut`）已实现；`E-1032`（`unsafe trait`/`unsafe fn`）、
`E-1033`（union 非活跃变体）、`E-1034`（`transmute`）仍显式未实现，不以空臂冒充完成。
`E-1031` 与 `E-0121` 独立：前者要求责任边界，后者判多焦点竞争。

实现覆盖全局读、写、共享/可变借用、显式 move 与 static 初值中的直接全局读；复杂赋值目标
`A[I]` 只豁免根 place 的写语义，索引 `I` 仍按读检查；局部同名绑定遮蔽全局时不误报。
sema 的 `StmtKind::Unsafe` 现在保存/恢复 `in_unsafe`。parser 的普通 block 会把 unsafe 优先
解析成表达式，只有 chain 顶层语句路径生成真实 `StmtKind::Unsafe`，两条语句锁点因此使用 chain。

**实测**：开工 check exit 0 / 3 warnings、test **644/0**；收尾 check exit 0 / 3 warnings、test
**654 passed / 0 failed**（`borrow` 23→**31**、`sema` 51→**53**），release build exit 0。
`scripts/f47-e2e.py --apply` **7/7 PASS**；`[lints]` 不能降级 `E-1031`，lenient 也不能隐藏它。
五处变异各 **exit 101 / 指定测试 FAILED**，按字节 + SHA-256 + CRLF 复原后 control **exit 0**。
首轮 sema 变异曾假绿，根因是夹具走了表达式 unsafe 臂；改成 chain 语句后真实证红。
tour 七连全 0，C11 **12512**、产物 **205060**、build-id `d7c4408e…370015`、节点表
7/8/9/10/16/20 未变；C 四链全 0，rt **32387/0**，IFBC 两侧各 **180/180**；
conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。实现提交 **`@COMMIT@`**。

**边界**：G9 的 `E-1031`…`E-1034` 全套正反语料与变异仍未完成；F72 未修。下一任务 = **F48**。
""".replace("@DATE@", run_date).replace("@COMMIT@", commit)
    append("status", f47_status, "## F47 轮（")

    replace("backlog",
        "- [ ] F47 **§4.7.5 的六项 `unsafe` 门禁全无发射点，`E-1031` 却被 `src/borrow.rs` 的模块文档列为已实现**（F7 轮实测）：",
        "- [x] F47 **§4.7.5 六项 `unsafe` 门禁逐条定状态，并实现 `E-1031`**（F7 登记，cron-53 交付）：")
    replace("backlog", "      实测：`infy check` 对一个 `static mut COUNTER: u32`", "      F7 时实测：`infy check` 对一个 `static mut COUNTER: u32`")
    replace("backlog", "      **`E-1031`/`E-1032`/`E-1033`/`E-1034` 四项 0 处** ⇒ 缺的是四格，不是全表。", "      F7 时 **`E-1031`/`E-1032`/`E-1033`/`E-1034` 四项 0 处**；cron-53 已补 `E-1031`，当前缺的是后三项，不是全表。")
    acceptance = """      **cron-53 验收**：`E-1030`/`E-0721`/`E-1031` 已实现；`E-1032`/`E-1033`/`E-1034` 显式未实现。`E-1031` 覆盖全局读、写、借用、显式 move、static 初值与复杂 place 索引读；局部遮蔽不误报，unsafe 内放行且退出恢复，并与 `E-0121` 独立。sema 的真实 `StmtKind::Unsafe` 已保存/恢复 `in_unsafe`。release **7/7 PASS**，`[lints] E-1031=\"allow\"` 仍报 `E-0093 + E-1031`，lenient 仍报 `E-1031`；五处变异各 **exit 101 / 指定测试 FAILED**，复原后 control **exit 0**。库测试 **644 → 654 passed / 0 failed**（`borrow` 23→31、`sema` 51→53），收尾 check **exit 0（缓存无输出）**、全量测试编译仍输出 **3 条既有 warning**；§12 新增 0008/0009，0006 原期望不变，conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。实现提交 **`@COMMIT@`**；F72 仍未修。
""".replace("@COMMIT@", commit)
    insert_before("backlog", "- [ ] F48 **", acceptance)
    replace("backlog",
        "      INFY 现状（实测）：`src/borrow.rs:22` 有 `in_unsafe` 状态，`src/codes.rs:1361` 的 `E-1031` **只在码表里**\n      （`grep -rn '\"E-1031\"' src/*.rs` 命中数 = 1）⇒ F47 登记的\"零发射点\"仍未收。",
        "      INFY 现状：F47 已实现 `E-1031` 并补正反外部用例与五处变异；`E-1032`/`E-1033`/`E-1034` 仍未实现。\n      本条要求的 `E-1031`…`E-1034` 全套语料、对应分类从 0 变非 0 与逐码变异仍**未完成**，不能勾掉。")
    replace("backlog",
        "> **cron-52 轮收尾（2026-11-28）：F46 勾 `[x]`，下一任务 = F47；F72 仍未修**。\n> F46 已给 `cleanup.ps1`、`push-branch.ps1`、`untrack-artifacts.ps1` 的审计日志显式加 `-Encoding utf8`，旧日志字节不改写。\n> 基线 **644 → 644 passed / 0 failed**（只扩展现有测试，不增测试数）、check **0 warning**；日志端到端 **3/3 PASS**，三处变异各 **exit 101 / FAILED**，复原后 control **exit 0**。\n> 本轮不跳号；按顺序取 F47（§4.7.5 的六项 `unsafe` 门禁），既有卫生欠账不在范围。",
        "> **cron-53 轮收尾（@DATE@）：F47 勾 `[x]`，下一任务 = F48；F72 仍未修**。\n> F47 已实现 `E-1031` 的 `static mut` unsafe 边界并修复 sema 真实语句 unsafe 状态；`E-1032`/`E-1033`/`E-1034` 仍显式未实现。\n> 基线 **644 → 654 passed / 0 failed**（`borrow` 23→31、`sema` 51→53）、check **3 warnings（既有）**、release **7/7 PASS**、五处变异证红并复原；conformance **85 = 79/0/6，exit 1**。\n> 实现提交 **`@COMMIT@`**。本轮不跳号；按顺序取 F48（host↔INFY 互递归锁），G9 与既有卫生欠账不在范围。".replace("@DATE@", run_date).replace("@COMMIT@", commit))
    replace("backlog",
        "> **本轮实测另揪出一条真缺陷，登记在 F46 之后：F47**（§4.7.5 六项里 `E-1031`/`E-1032`/`E-1033`/`E-1034`\n> **四项 0 发射点**",
        "> **本轮实测另揪出一条真缺陷，登记在 F46 之后：F47**（F7 时 §4.7.5 六项里 `E-1031`/`E-1032`/`E-1033`/`E-1034`\n> **四项 0 发射点**；cron-53 已补 `E-1031`，当前状态见 §1 F47）")

    replace("deviations", "**明确未做、不许当成已做**（登记为 BACKLOG F47 与本段的剩余面）：", "**D-19 剩余面（④ 已由 F47 实现，其余仍未做）**：")
    replace("deviations",
        "④ `E-1031`（§4.7.5 的 `static mut` 必须 `unsafe`）全链路无发射点，\n`src/borrow.rs` 的模块文档此前把它列为已实现，是假声称，现已改为显式\"未实现\"并注明 F47。",
        "④ F7 时 `E-1031` 全链路无发射点，模块文档此前列为已实现确是假声称；**F47（cron-53，提交 `" + commit + "`）已实现该门禁**。unsafe 外全局读/写/借用/显式 move/static 初值直接读均报 `E-1031`，unsafe 内放行且退出恢复；复杂 place 的索引读不被写目标豁免，局部遮蔽不误报。`E-1031` 与 `E-0121` 独立，0006 的源改为 unsafe 包装但期望仍为两条 `E-0121`，新增 0008/0009 正反例。`E-1032`/`E-1033`/`E-1034` 仍未实现。")
    replace("deviations",
        "两条链写同一 `static mut` 的形状（`expect = [\"E-0121\",\"E-0121\"]`，仍 Pass）。",
        "两条链写同一 `static mut` 的形状（`expect = [\"E-0121\",\"E-0121\"]`，仍 Pass）；F47 把两处写包进 unsafe 以避免新增 `E-1031`，期望未改。")

    replace("conformance", "今天 83 条 ⇒ exit 1", "今天 85 条 ⇒ exit 1")
    replace("conformance", "**83 条用例，17 个分类有内容**：77 条 Pass", "**85 条用例，17 个分类有内容**：79 条 Pass")
    replace("conformance", "| `4.7-ownership` | 7 | 200 |", "| `4.7-ownership` | 9 | 200 |")
    replace("conformance",
        "这六条的期望写的都是**规范的期望**，不是当前实现的输出。F47 新增 `4.7-ownership-0008`（unsafe 外读写 ⇒ 两条 `E-1031`）与 `0009`（unsafe 内读写 ⇒ 通过）；`0006` 只用 unsafe 包装消除新增门禁，原两条 `E-0121` 期望不变。",
        "这六条的期望写的都是**规范的期望**，不是当前实现的输出。")
    insert_before("conformance", "三个空分类的原因（",
        "F47 新增 `4.7-ownership-0008`（unsafe 外读写 ⇒ 两条 `E-1031`）与 `0009`（unsafe 内读写 ⇒ 通过）；`0006` 只用 unsafe 包装消除新增门禁，原两条 `E-0121` 期望不变。\n\n")

    runlog = ("| cron-53 | @NOW@ | **F47 勾 `[x]`，下一任务 F48；F72 保留未修**。锁 `prod-loop-53`；"
              "`E-1031` 实现为独立 unsafe 边界，覆盖全局读/写/借用/显式 move/static 初值与复杂 place 索引读；局部遮蔽不误报，unsafe 内放行且退出恢复。"
              "sema 的真实 `StmtKind::Unsafe` 补保存/恢复 `in_unsafe`。六项状态 = `E-1030`/`E-0721`/`E-1031` 已实现，`E-1032`/`E-1033`/`E-1034` 显式未实现；G9 全套仍未完成。实现提交 `" + commit + "`。 | "
              "`cargo check --offline --lib -j 1`；`cargo test --offline --lib -j 1`；`cargo test --offline --lib -j 1 borrow::tests::`；"
              "`cargo test --offline --lib -j 1 sema::tests::`；`cargo test --offline --lib -j 1 conformance::tests::`；"
              "`cargo build --offline --release -j 1`；`python3 scripts/f47-e2e.py --apply`；`python3 scripts/f47-mutation-probe.py --apply`；tour 七连；C 四链；"
              "`target/release/infy.exe conformance --report`；`python3 scripts/sync-doc-numbers-f47.py --apply`；`python3 scripts/check-doc-numbers.py` | "
              "开工 check **exit 0 / 3 warnings**、test **644/0**；收尾 check **exit 0 / 3 warnings**、test **654 passed / 0 failed**（`borrow` 23→**31**、`sema` 51→**53**）；"
              "release build **exit 0**；F47 release 探针 **7/7 PASS**；五处变异均 **exit 101 / 指定测试 FAILED**，按字节 + SHA-256 + CRLF 复原后 control **exit 0**。"
              "首轮 sema 变异假绿，定位为普通 block 的 unsafe 走表达式臂；改用 chain 真实语句后证红。tour 七连全 **0**，C11 **12512**、产物 **205060**、build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20；"
              "C 四链全 **0**，rt **32387/0**，IFBC **180/180 ×2**；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。 | "
              "① 推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填；"
              "② 回查覆盖本笔交付树的 run：步 7 应 **654/0**、步 10 rt **32387/0**；③ 下一任务 **F48**，F72 与 G9 全套保留未修；④ 既有仓库卫生欠账不在本轮范围。 |\n").replace("@NOW@", stamp)
    append("runlog", runlog, "| cron-53 |")
    replace("runlog",
        "`cargo test --offline --lib -j 1 conformance::tests::every_case_in_the_corpus_meets_its_expectation_or_is_marked_blocked -- --exact`",
        "`cargo test --offline --lib -j 1 conformance::tests::`")

    replace("status", "收尾 check exit 0 / 3 warnings、test", "收尾 check exit 0（缓存无输出）、test")
    replace("readme", "但那份数字的覆盖面就是 83/2300", "但那份数字的覆盖面就是 85/2300")
    replace("readme", "第四类，不在这 92.8% 里", "第四类，不在这 92.9% 里")
    replace("coverage", "§12 的外部合规用例已有 83 条但只覆盖 3.6%", "§12 的外部合规用例已有 85 条但只覆盖 3.7%")
    replace("coverage", "本行不声称的仍然有**两**件：§12 兼容（覆盖 83/2300）", "本行不声称的仍然有**两**件：§12 兼容（覆盖 85/2300）")
    replace("coverage", "所以**通过率还不是一句合规声称**。记 🟡 的理由：① 覆盖 83/2300 ≈ 3.6%", "所以**通过率还不是一句合规声称**。记 🟡 的理由：① 覆盖 85/2300 ≈ 3.7%")
    replace("coverage", "但外部用例只有 83/2300；", "但外部用例只有 85/2300；")
    replace("coverage", "外部用例已有 83 条（P28），`infy conformance --report` 自 E2 轮起打逐分类通过率（P29），覆盖 83/2300", "外部用例已有 85 条（P28），`infy conformance --report` 自 E2 轮起打逐分类通过率（P29），覆盖 85/2300")
    replace("status", "而 §12 要求的 2300 条里这里只有 83 条，三个分类结构性空着", "而 §12 要求的 2300 条里这里现有 85 条（F47 轮 +2），三个分类结构性空着")
    replace("backlog", "check **3 warnings（既有）**；§12 新增", "收尾 check **exit 0（缓存无输出）**、全量测试编译仍输出 **3 条既有 warning**；§12 新增")
    replace("backlog", "、check **3 warnings（既有）**、release", "、收尾 check **exit 0**、全量测试编译 **3 条既有 warning**、release")
    replace("runlog",
        "开工 check **exit 0 / 3 warnings**、test **644/0**；收尾 check **exit 0 / 3 warnings**、test **654 passed / 0 failed**",
        "开工 check **exit 0 / 3 warnings**、test **644/0**；收尾 check **exit 0（缓存无输出）**、test **654 passed / 0 failed**（编译输出 3 条既有 warning；")

    changes = {key: [] for key in paths}
    failures = 0
    for kind, key, old, new, expected in rules:
        text = texts[key]
        if kind == "append":
            heading, block = old, new
            first = block.splitlines()[0]
            if heading not in text:
                if text and not text.endswith("\n"):
                    text += "\n"
                texts[key] = text + block
                changes[key].append(first)
                print("HIT %s append %s" % (key, first))
            elif text.rstrip().endswith(heading):
                prefix = text.rstrip()
                texts[key] = prefix[:-len(heading)] + block
                changes[key].append(first)
                print("HIT %s repair append %s" % (key, first))
            else:
                print("ALREADY %s %s" % (key, heading))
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
            changes[key].append(new.splitlines()[0])
            print("HIT %s insert %s" % (key, new.splitlines()[0]))
            continue
        found = text.count(old)
        if found == expected:
            texts[key] = text.replace(old, new, expected)
            changes[key].append(old[:56].replace("\n", "\\n"))
            print("HIT %s count=%d %s" % (key, found, old[:56].replace("\n", "\\n")))
        elif found == 0 and (new in text or ("\n" in new and new.splitlines()[0] in text)):
            print("ALREADY %s %s" % (key, old[:56].replace("\n", "\\n")))
        else:
            print("FAIL %s count=%d want=%d %s" % (key, found, expected, old[:96].replace("\n", "\\n")))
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
                tmp = path.with_name(path.name + ".f47.tmp")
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
            for _, _, tmp, _ in pending:
                try:
                    tmp.unlink()
                except FileNotFoundError:
                    pass
    print("%s rules=%d changed_files=%d failures=%d" % (mode, len(rules), changed_files, failures))
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("%s %s commit=%s changed_files=%d failures=%d\n" % (datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S"), mode, commit, changed_files, failures))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
