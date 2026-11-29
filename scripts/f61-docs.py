#!/usr/bin/env python3
import argparse
import json
import os
from pathlib import Path
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "f61-docs.py.log"
COUNT_FIXES = [
    ("67→**68**", "67→**71**"),
    ("67→68", "67→71"),
    ("F61 轮 +1", "F61 轮 +4"),
    ("689 + 1", "689 + 4"),
    ("**68 项独立单测**", "**71 项独立单测**"),
    ("| `sema` | **68** |", "| `sema` | **71** |"),
    ("`sema` **68**", "`sema` **71**"),
    ("+**68**+", "+**71**+"),
    ("79+59+43+**71**+**45**", "79+59+43+**67**+**45**"),
    ("F61 轮 +4 = `sema` 一条", "F61 轮 +4 = `sema` 四条"),
]


def read_text(path):
    text = path.read_text(encoding="utf-8")
    for old, new in COUNT_FIXES:
        text = text.replace(old, new)
    return text


def record(event, **fields):
    entry = {"time": time.strftime("%Y-%m-%dT%H:%M:%S"), "event": event, **fields}
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(entry, ensure_ascii=False) + "\n")


def replace_once(text, old, new, label):
    if new in text:
        return text
    count = text.count(old)
    if count != 1:
        raise RuntimeError(f"{label}: expected one anchor, found {count}")
    return text.replace(old, new, 1)


def insert_after_line(text, line_prefix, addition, label):
    if addition in text:
        return text
    lines = text.splitlines(keepends=True)
    for i, line in enumerate(lines):
        if line.startswith(line_prefix):
            lines.insert(i + 1, addition)
            return "".join(lines)
    raise RuntimeError(f"{label}: line anchor not found: {line_prefix}")


def append_once(text, addition, marker):
    if marker in text:
        return text
    return text.rstrip() + "\n\n" + addition.strip() + "\n"


def atomic_write(path, data):
    fd, name = tempfile.mkstemp(prefix=path.name + ".f61-", dir=path.parent)
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
        os.replace(name, path)
    finally:
        if os.path.exists(name):
            os.unlink(name)
    if path.read_bytes() != data:
        raise OSError(f"readback mismatch: {path}")


def build():
    files = {}

    path = ROOT / "src" / "codes.rs"
    text = read_text(path)
    files[path] = text

    path = ROOT / "docs" / "spec-deviations.md"
    text = read_text(path)
    text = replace_once(
        text,
        "**(d) 变体名不属于 scrutinee 自己的类型 ⇒ 不绑定，而不是\"借别人的载荷\"。** `R::Z(n)` 用在 `q: Q` 上\n"
        "不声明 `n`；唯一的可观察结果是臂体里的 `n` 报 `E-0101`。规范 §3.12 的 `007x` 家族只有\n"
        "`E-0070`（不穷尽）/`E-0071`（不可达臂）/`E-0072`（或模式绑定集）/`E-0073`（深度）/`E-0074`（`defer`），\n"
        "**没有**\"模式与 scrutinee 类型不符\"这一档，而 §4.2 的 `E-0110` 判的是\"类型不符\"不是\"这个名字不在这里\" ⇒\n"
        "借用哪一条都要另开一次裁定。本轮**不放宽也不挪用**，登记为 **F61**。同族形状：未知 owner、未知变体名、\n"
        "内建构造器对着非 `Option`/`Result` 的 scrut、`fields` 非空而 owner 不是结构体。",
        "**(d) 变体名不属于 scrutinee 自己的类型 ⇒ 发 `E-0075`，不借用别人的载荷。** F14 轮曾只表现为臂体里的\n"
        "`n` 报 `E-0101`；F61 轮按 D-73 在模式位置直接诊断，并把失败绑定恢复为 `Invalid`。owner 判据没有放宽。",
        "D-56(d)",
    )
    text = replace_once(
        text,
        "**(f) 结构体模式与变体模式共用一个 AST 形状，以 `fields` 是否为空区分。** `PatKind::Constructor` 同时承载\n"
        "`P { a }` 与 `Q::Y(a)`；`fields` 非空 ⇒ 走\"按字段名查结构体\"这一支并**立即返回**，`args` 那一支不再执行。\n"
        "这是 (a) 之所以此前能\"看起来对\"的原因：两支共用一个 `name = path.last()`。",
        "**(f) 结构体模式与变体模式共用一个 AST 形状。** F14 轮曾以 `fields` 是否为空分流；F61 轮修正为：\n"
        "`fields` 非空且 `path.len() >= 2` 时先按枚举具名变体字段模式校验 owner/variant，合法才按字段名绑定；\n"
        "单段路径的 `fields` 才走结构体模式。不能把 `Q::Y { a }` 误当结构体 `Y`。",
        "D-56(f)",
    )
    text = append_once(
        text,
        """## D-73 F61 的模式与 scrutinee 精确不匹配诊断

§3.12 的 `007x` 家族没有覆盖“构造器、变体或结构体字段模式不属于 scrutinee 自己的类型”，
只由臂体使用暴露 `E-0101`，或在空臂/返回位置级联 `E-0110`。本轮新增实现扩展码 **`E-0075`**，
clause 为 §3.12、group 为 `G_PAT`；规范原有 210 码，扩展后 211 码（E 类 147）。

* **(a) 五类判据。** 用户枚举 owner 与 scrutinee 不符、未知 owner、未知 variant、`Some`/`None`/`Ok`/`Err`
  配错非 `Option`/`Result` scrutinee、`P { a }` 的 owner 不是结构体，均在模式位置恰发一条 `E-0075`。
  形状存在且匹配时不发；不匹配时不发 `E-0101`，也不因失败 match 回落 Unit 而级联 `E-0110`。
* **(b) 判据不放宽。** `ctor_payload` 仍要求 scrutinee 的 ADT/Named 类型与构造器 owner 逐字相等；
  结构体 owner 仍必须等于 scrutinee 自己的类型并能查到结构体。不得为了臂体变绿借用其它类型载荷。
* **(c) 绑定与递归。** 失败模式中的绑定以 `Invalid` 声明；`@` 子模式递归检查、绑定、深度统计和穷尽性识别；
  Or 模式收集子模式绑定。表达式位 match 任一模式失配时保持 `Invalid`，语句位忽略恢复值。
* **(d) 枚举具名变体字段。** `EnumInfo` 保存每个 variant 的字段名，`Q::Y { a, b }` 按 variant 字段名取得声明类型，
  不再走结构体查找。结构体模式的 C 发射仍是既有未实现面，本轮只验证其阶段 [4] 行为。
* **(e) 不冲突。** `E-0075` 与运行时形状码 `R-0007`、警告族 `W-007x`、表达式类型码 `E-0110` 分立；
  码表总数与身份由 `codes` 测试锁定。
* **(f) 证据。** `cargo test --offline --lib -j 1` 为 **693 passed / 0 failed**（`sema` 67→71）；
  release CLI 端到端 **29 passed / 0 failed**；12 处 sema/codes 变异全部证红，按字节、SHA-256、CRLF 复原后控制全绿。
  tour 与 C 回归保持通过；conformance 仍为 **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。
* **(g) 审查边界。** 两路独立代码审查子代理均因远端 403 未产出结论；本轮只完成主会话自查，未声称独立审查通过。""",
        "## D-73 F61",
    )
    files[path] = text

    path = ROOT / "docs" / "BACKLOG.md"
    text = read_text(path)
    text = replace_once(
        text,
        "- [ ] F61 **模式与 scrutinee 不符时没有精确诊断，只由臂体的使用暴露 `E-0101`**",
        "- [x] F61 **模式与 scrutinee 不符时没有精确诊断，只由臂体的使用暴露 `E-0101`**",
        "F61 checkbox",
    )
    delivery = (
        "      **F61 轮（cron-64）交付**：新增 `E-0075`（§3.12，规范 210 + 本码 = 211），五类不匹配在模式位置精确诊断；"
        "失败绑定恢复为 `Invalid`，不产生 `E-0101`/`E-0110` 级联，`ctor_payload` owner 判据未放宽。`@` 子模式递归检查/绑定/穷尽性，"
        "枚举具名变体字段按字段名保留声明类型。实测 **689 → 693 passed / 0 failed**（`sema` 67→**71**）、release CLI **29/29**、"
        "12 处变异全部证红并逐字节恢复；tour 与 C 回归通过，conformance **85 = 79/0/6，exit 1**。结构体模式 C 生成仍未实现；"
        "两路独立审查子代理 403，未声称审查完成。裁定 **D-73**；实现与本段同一提交（HEAD）。\n"
    )
    anchor = "      现状锁点：`sema::tests::constructor_pattern_bindings_reach_the_arm_body` 的\"foreign owner must not bind\"\n      一支 + `docs/spec-deviations.md` **D-56(d)**。**不许**为了让臂体绿而放宽 `ctor_payload` 的判据。\n"
    text = replace_once(text, anchor, anchor + delivery, "F61 delivery")
    pointer = (
        "> **cron-64 轮收尾（2026-11-29）：F61 勾 `[x]`，下一任务 F62；F72/F73/F74 仍未修**。\n"
        "> 五类模式不匹配新增 `E-0075`，失败绑定恢复为 `Invalid`，`@` 子模式与枚举具名变体字段边界已接通；owner 判据未放宽。\n"
        "> 基线 **689 → 693 passed / 0 failed**（`sema` 67→71）、check **exit 0 / 0 warning**（test target 2 条既有 warning）；release CLI **29/29**、12 处变异全部证红并恢复。tour 七连与 C 回归通过；conformance **85 = 79/0/6，exit 1**。两路独立审查子代理 403，未声称审查完成。\n"
        "> 实现与本段同一提交；推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以日志 VERIFY 行和独立 `gh api` 回查为准，未预填。\n\n"
    )
    pointer_anchor = "> **cron-63 轮收尾（2026-11-29）：F60 按验收①勾 `[x]`，下一任务 F61；F72/F73/F74 仍未修**。"
    text = replace_once(text, pointer_anchor, pointer + pointer_anchor, "current pointer")
    files[path] = text

    path = ROOT / "docs" / "RUNLOG.md"
    text = read_text(path)
    row = (
        "| cron-64 | 2026-11-29 | **F61 完成，下一任务 F62；F72/F73/F74 仍未修**。锁 `prod-loop-64`；"
        "五类模式与 scrutinee 不匹配新增 `E-0075`，失败绑定为 `Invalid`，不级联 `E-0101`/`E-0110`；"
        "`@` 子模式和枚举具名变体字段边界接通，owner 判据未放宽。补偏差 D-73。 | "
        "`cargo check/test --offline --lib -j 1`；`cargo build --offline --release -j 1`；"
        "`python3 scripts/f61-e2e.py --apply`；`python3 scripts/f61-mutation-probe.py --apply`；"
        "tour 七连；C 四链；`target/release/infy.exe conformance --report`；`python3 scripts/check-doc-numbers.py` | "
        "基线 **689/0 → 693 passed / 0 failed**（`sema` 67→**71**）；check **exit 0 / 0 warning**（test target 2 条既有 warning）；"
        "release build **exit 0**；CLI **29/29 PASS**；12 处变异全部证红，字节 + SHA-256 + CRLF 恢复后 control 全绿；"
        "tour check/build/test/run/reproducible 全 **exit 0**，C11 **12512**、产物 **205951**、build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20；"
        "C 四链 rt **32426/0**、IFBC **267/267 ×2**、cmp 相同；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。"
        "结构体模式 C 生成仍未实现；两路独立审查子代理因远端 403 未产出结论，未声称独立审查通过。 | "
        "推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以日志 VERIFY 行与独立 `gh api` 回查为准，未预填；下一任务 **F62**。 |"
    )
    text = append_once(text, row, "| cron-64 |")
    text = text.replace("\n\n| cron-64 |", "\n| cron-64 |")
    files[path] = text

    path = ROOT / "docs" / "coverage.md"
    text = read_text(path)
    text = replace_once(
        text,
        "`689 passed; 0 failed; 0 ignored`（**F60 轮 +6**",
        "`693 passed; 0 failed; 0 ignored`（**F61 轮 +4** = `sema` 67→**71**：五类模式不匹配、失败绑定恢复、`@` 子模式与枚举具名变体字段；**F60 轮 +6**",
        "coverage P1",
    )
    text = replace_once(
        text,
        "test target 仍有 3 条既有 warning：`dump_of` 与两条 snake_case 测试名",
        "test target 仍有 2 条既有 warning（两条 snake_case 测试名）",
        "coverage P2",
    )
    text = replace_once(
        text,
        "| `sema` | **67** |",
        "| `sema` | **71** |",
        "coverage sema count",
    )
    text = replace_once(
        text,
        "§2.8 字面量取型、§4.13 规则 7",
        "**F61 轮 +4** = 五类模式不匹配精确诊断、失败绑定恢复、`@` 子模式与枚举具名变体字段；§2.8 字面量取型、§4.13 规则 7",
        "coverage sema evidence",
    )
    text = replace_once(
        text,
        "| `codes` | 9 | §9.1–§9.3/§9.7，`count() == 210` |",
        "| `codes` | 9 | §9.1–§9.3/§9.7，规范 210 码 + F61 `E-0075` = **211** |",
        "coverage codes claim",
    )
    p61 = (
        "| P61 | F61 的验收本体：`python3 scripts/f61-e2e.py --apply` + `python3 scripts/f61-mutation-probe.py --apply` + `cargo test --offline --lib -j 1` | "
        "**693/0**（`sema` 67→**71**）；release CLI **29/29**（五对基本 bad/good + `@`、具名变体字段、空臂边界）；"
        "12 处 sema/codes 变异均使指定测试证红，按字节 + SHA-256 + CRLF 恢复后控制全绿。tour 七连全 0，C 四链 rt **32426/0**、"
        "IFBC **267/267 ×2**、cmp 相同；conformance **85 = 79/0/6，exit 1**。结构体模式只验证阶段 [4]；独立审查子代理 403 无结论。裁定 **D-73** | 0 |\n"
    )
    text = insert_after_line(text, "| P59 |", p61, "coverage P61")
    files[path] = text

    path = ROOT / "docs" / "status.md"
    text = read_text(path)
    text = replace_once(
        text,
        "test result: ok. 689 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F60 轮 683 → 689**",
        "test result: ok. 693 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F61 轮 689 → 693**（`sema` 67→**71** = 五类模式不匹配、失败绑定恢复、`@` 子模式与枚举具名变体字段）；**F60 轮 683 → 689**",
        "status main count",
    )
    text = replace_once(
        text,
        "test target 仍有 3 条既有 warning：F2 轮曾把 50 条一次清零",
        "test target 仍有 2 条既有 warning：F2 轮曾把 50 条一次清零",
        "status main warnings",
    )
    text = replace_once(
        text,
        "689 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 689；**F60 轮实测**",
        "693 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 693；**F61 轮实测** = 689 + 4：`sema` 67→**71**；**F60 轮实测**",
        "status module total",
    )
    text = replace_once(
        text,
        "`sema` **67**（**F56 轮 +4**",
        "`sema` **71**（**F61 轮 +4** = 五类模式不匹配、失败绑定恢复、`@` 子模式与枚举具名变体字段；**F56 轮 +4**",
        "status sema count",
    )
    text = replace_once(
        text,
        "= **689**（逐模块相加：79+59+43+**67**+**45**+**40**+27+**40**+24+**67**+25+22+**24**+15+31+12+19+9+**17**+7+5+2+**10**，与 `-- --list` 的 689 行一致；F60 轮 +6",
        "= **693**（逐模块相加：79+59+43+**67**+**45**+**40**+27+**40**+24+**71**+25+22+**24**+15+31+12+19+9+**17**+7+5+2+**10**，与 `-- --list` 的 693 行一致；F61 轮 +4 = `sema` 四条；F60 轮 +6",
        "status module sum",
    )
    text = replace_once(
        text,
        "test target 仍有 3 条既有 warning。release e2e",
        "test target 仍有 2 条既有 warning。release e2e",
        "status F59 warnings",
    )
    text = replace_once(
        text,
        "test target 3 条\n既有 warning 未变。C 生产链",
        "test target 2 条\n既有 warning 未变。C 生产链",
        "status F60 warnings",
    )
    text = append_once(
        text,
        """## F61 轮（2026-11-29，cron-64）：模式与 scrutinee 精确不匹配诊断

新增实现扩展码 **`E-0075`**（§3.12，`G_PAT`；规范 210 + 本码 = 211，E 类 147）。用户枚举 owner 不符、
未知 owner、未知 variant、内建构造器配错 scrutinee、结构体字段模式 owner 不是结构体，均在模式位置
恰发一条。失败模式绑定以 `Invalid` 声明，表达式位 match 保持 `Invalid`，因此不再由臂体级联
`E-0101`，也不再在空臂/返回位置级联 `E-0110`。`ctor_payload` 的 owner 判据和结构体 owner 判据均未放宽。

`@` 子模式递归检查、绑定、深度统计和穷尽性识别；Or 模式绑定集包含子模式绑定。枚举具名变体字段
由 `EnumInfo.variant_field_names` 按字段名取得声明类型，`Q::Y { a, b }` 不再误走结构体查找。
结构体模式阶段 [8] 的 C 发射仍是既有未实现面，本轮只验证其阶段 [4] 行为。

实测：**689 → 693 passed / 0 failed**（`sema` 67→**71**）；`cargo check --offline --lib -j 1` exit 0、
0 warning，test target 2 条既有 snake_case warning；release build exit 0。release CLI 端到端
**29 passed / 0 failed**，五类 bad 例 check/build 均 exit 2 且码集恰为 `E-0075`，good 例 check exit 0。
12 处 sema/codes 变异全部证红，按字节 + SHA-256 + CRLF 恢复后控制全绿。tour
check/build/test/run/`--verify-reproducible` 全 exit 0，C11 **12512** 字节、产物 **205951** 字节、
build-id `d7c4408e84614ac24fe0475c31e1af24c9ab27c2790c605d9e371b4fac370015`、节点表
7/8/9/10/16/20；C 四链 rt **32426/0**、IFBC **267/267 ×2**、cmp 相同；conformance
**85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。两路独立代码审查子代理因远端 403 未产出结论；
本轮只完成主会话自查，未声称独立审查通过。裁定见偏差 **D-73**。""",
        "## F61 轮",
    )
    files[path] = text

    path = ROOT / "README.md"
    text = read_text(path)
    text = replace_once(
        text,
        "**210 个诊断码**全表",
        "**211 个诊断码**（规范 210 + F61 `E-0075`）全表",
        "README code total",
    )
    text = replace_once(
        text,
        "✅ 9 项测试断言 `count()==210`",
        "✅ 9 项测试断言规范 210 码 + F61 `E-0075` = 211",
        "README code tests",
    )
    text = replace_once(
        text,
        "**67 项独立单测**（**F56 轮 +4**",
        "**71 项独立单测**（**F61 轮 +4** = 五类模式不匹配、失败绑定恢复、`@` 子模式与枚举具名变体字段；**F56 轮 +4**",
        "README sema count",
    )
    text = replace_once(
        text,
        "目前 **689 passed / 0 failed**（**F60 轮 683 → 689**",
        "目前 **693 passed / 0 failed**（**F61 轮 689 → 693**（`sema` 67→**71** = 五类模式不匹配、失败绑定恢复、`@` 子模式与枚举具名变体字段）；**F60 轮 683 → 689**",
        "README total",
    )
    text = replace_once(
        text,
        "test target 仍有 3 条既有 warning：`dump_of` 与两条 snake_case 测试名",
        "test target 仍有 2 条既有 warning（两条 snake_case 测试名）",
        "README warnings",
    )
    files[path] = text

    corrections = [
        ("67→**68**", "67→**71**"),
        ("67→68", "67→71"),
        ("F61 轮 +1", "F61 轮 +4"),
        ("689 + 1", "689 + 4"),
        ("**68 项独立单测**", "**71 项独立单测**"),
        ("| `sema` | **68** |", "| `sema` | **71** |"),
    ("`sema` **68**", "`sema` **71**"),
        ("+**68**+", "+**71**+"),
    ("79+59+43+**71**+**45**", "79+59+43+**67**+**45**"),
        ("F61 轮 +4 = `sema` 一条", "F61 轮 +4 = `sema` 四条"),
    ]
    for path, text in list(files.items()):
        for old, new in corrections:
            text = text.replace(old, new)
        files[path] = text
    return files


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    LOG.parent.mkdir(parents=True, exist_ok=True)
    record("start", apply=args.apply)
    try:
        files = build()
    except Exception as exc:
        record("anchor-rejected", error=str(exc))
        print(f"anchor rejected: {exc}")
        return 2
    for path, text in files.items():
        record("planned", path=str(path), chars=len(text), crlf=text.count("\r\n"))
    if not args.apply:
        record("finish", result="dry-run: no files changed")
        print(f"dry-run: {len(files)} files planned; no files changed")
        return 0
    for path, text in files.items():
        atomic_write(path, text.encode("utf-8"))
        record("written", path=str(path), bytes=path.stat().st_size, crlf=path.read_bytes().count(b"\r\n"))
    record("finish", result="docs synchronized")
    print(f"docs synchronized: {len(files)} files")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
