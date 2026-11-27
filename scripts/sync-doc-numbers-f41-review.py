#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F41 review corrections. Dry-run by default; --apply requires the implementation commit."""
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
LOG = ROOT / "logs" / "sync-doc-numbers-f41-review.log"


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
    texts = {}
    endings = {}
    boms = {}
    sizes = {}
    for key, path in paths.items():
        text, ending, bom = read_text(path)
        originals[key] = text
        texts[key] = text
        endings[key] = ending
        boms[key] = bom
        sizes[key] = path.stat().st_size

    rules = []

    def replace(key, old, new, count=1):
        rules.append(("replace", key, old, new, count))

    def append(key, marker, block):
        rules.append(("append", key, marker, block, 1))

    replace("README",
        "🟡 **45 项独立单测**（A4 轮补：",
        "🟡 **47 项独立单测**（A4 轮补：")
    replace("README",
        "**F41 轮 +5** = 真实 impl 的 dyn 上转、同名反例、赋值/参数/返回/字段、对象安全与诊断限定词",
        "**F41 轮 +7** = 真实 impl 的 dyn 上转、同名反例、赋值/参数/返回/字段、对象安全与诊断限定词；复核 +2 = 不可分发接收者/`Self` 参数/无接收者反例与 `where Self: Sized` 豁免")
    replace("README",
        "`cargo test --offline --lib` 目前 **628 passed / 0 failed**（**F41 轮 622 → 628**：`sema` 40 → **45**、`codegen` 37 → **38**；",
        "`cargo test --offline --lib` 目前 **631 passed / 0 failed**（**F41 复核轮 628 → 631**：`sema` 45 → **47**、`parser` 15 → **16**；**F41 首轮 622 → 628**：`sema` 40 → **45**、`codegen` 37 → **38**；")
    replace("README",
        "A4 轮之后 `sema`(22) 与 `pkg`(24，C5 轮 +5) 已不再是零单测",
        "A4 轮之后 `sema`(22，F41 复核轮 **47**) 与 `pkg`(24，C5 轮 +5) 已不再是零单测")

    replace("coverage",
        "| P1 | `cargo test --offline --lib` | `628 passed; 0 failed; 0 ignored`（**F41 轮基线 628 = F40 轮 622 + 6**：",
        "| P1 | `cargo test --offline --lib` | `631 passed; 0 failed; 0 ignored`（**F41 复核轮基线 631 = 首轮 628 + 3**：`sema` 45 → **47**、`parser` 15 → **16**；**F41 首轮基线 628 = F40 轮 622 + 6**：")
    replace("coverage",
        "`cargo test --offline --lib` 的 **628** 项按模块分布（**F41 轮实测** = 622 + 6：`sema` 40 → **45**、`codegen` 37 → **38**；",
        "`cargo test --offline --lib` 的 **631** 项按模块分布（**F41 复核轮实测** = 628 + 3：`sema` 45 → **47**、`parser` 15 → **16**；**F41 首轮实测** = 622 + 6：`sema` 40 → **45**、`codegen` 37 → **38**；")
    replace("coverage", "| `sema` | **45** |", "| `sema` | **47** |")
    replace("coverage",
        "**F41 轮 +5** = dyn 上转的真实 impl 判据、声明类型保留、各兼容入口、对象安全与 `dyn` 诊断，见 D-62 |",
        "**F41 轮 +7** = dyn 上转的真实 impl 判据、声明类型保留、各兼容入口、对象安全与 `dyn` 诊断；复核 +2 = 不可分发接收者/`Self` 参数/无接收者反例与 `where Self: Sized` 豁免，见 D-62 |")
    replace("coverage", "| `parser` | **15** |", "| `parser` | **16** |")
    replace("coverage",
        "见偏差 D-52(a)） |",
        "见偏差 D-52(a)）；**F41 复核轮 +1** = 接收者简写保留 `&self`/`self` 形状，`SelfTy` 不再落入 primitive 分支 |")
    replace("coverage", "同一 146 项、输出逐字节相同", "同一 180 项、输出逐字节相同")
    replace("coverage",
        "P9 链 `infy_rt.c`（rt **32353** 项，C3 轮起口径随 `infy_rt.c` 变动，F12 轮 32340 → 32353）",
        "P9 链 `infy_rt.c`（rt **32387** 项，C3 轮起口径随 `infy_rt.c` 变动，F12 轮 32340 → 32353、F17 轮 → 32382、F18 轮 → 32387）")
    replace("coverage", "P9：`32353 assertions, 0 failures`", "P9：`32387 assertions, 0 failures`")

    replace("status",
        "628 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 628；**F41 轮实测** = 622 + 6：`sema` 40 → **45**、`codegen` 37 → **38**；",
        "631 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 631；**F41 复核轮实测** = 628 + 3：`sema` 45 → **47**、`parser` 15 → **16**；**F41 首轮实测** = 622 + 6：`sema` 40 → **45**、`codegen` 37 → **38**；")
    replace("status",
        "`sema` **45**（**F13 轮",
        "`sema` **47**（**F41 复核轮 +2** = 不可分发接收者/`Self` 参数/无接收者反例与 `where Self: Sized` 豁免，见偏差 D-62；**F13 轮")
    replace("status",
        "`parser` **15**（**F15 轮",
        "`parser` **16**（**F41 复核轮 +1** = 接收者简写保留 `&self`/`self` 形状与 `SelfTy` 解析；**F15 轮")
    replace("status",
        "`fmtstr` **10**（**F15 轮新建** = §10.11 格式串的编译期解析，阶段 [4]/[8] 共用同一份实现，`InfyFmtWhich` 的枚举名与 `runtime/infy_rt.h` 同源） · `parser` **16**（**F41 复核轮 +1** = 接收者简写保留 `&self`/`self` 形状与 `SelfTy` 解析；**F15 轮 +1** = `a_macro_call_arm_body_does_not_swallow_the_later_arms`：宏调用做臂体时不再吞掉后面的臂（**F63**）；D3 轮 +1 = §3.6 的 `@c` 语句形态；**F9 轮 +1** = `every_integer_spelling_reaches_the_ast_as_the_single_literal_shape`，即 F2 轮欠的那条 `primary` 臂顺序锁；**F10/F51 轮 +1** = `a_discriminant_wider_than_u128_is_still_recorded_as_written`，宽于 `u128` 的判别式必须仍是\"写过\"的形状且 `Span` 指得住字面量；**F53 轮 +3** = 链体顶层的 `goto`/`start`/`start_flag` 各报 `E-0300` 且**必须返回**（修前这三个语料把 `infy check` 挂死，见下文 F53 一节）+ 链体遇到非语句记号只报一次并前进 + 挂在宿主语句上的 `goto` 不受这条新诊断影响） · `base64` 7 · `stdlib` **5** · `diag` 2 = **628**（逐模块相加：79+58+41+**57**+**40**+**34**+27+**38**+24+**45**+22+22+**24**+15+23+12+19+9+**15**+7+5+2+**10**，与 `-- --list` 的 628 行一致；F41 轮 +6 = `sema` 五条 + `codegen` 一条）。",
        "`fmtstr` **10**（**F15 轮新建** = §10.11 格式串的编译期解析，阶段 [4]/[8] 共用同一份实现，`InfyFmtWhich` 的枚举名与 `runtime/infy_rt.h` 同源） · `parser` **16**（**F41 复核轮 +1** = 接收者简写保留 `&self`/`self` 形状与 `SelfTy` 解析；**F15 轮 +1** = `a_macro_call_arm_body_does_not_swallow_the_later_arms`：宏调用做臂体时不再吞掉后面的臂（**F63**）；D3 轮 +1 = §3.6 的 `@c` 语句形态；**F9 轮 +1** = `every_integer_spelling_reaches_the_ast_as_the_single_literal_shape`，即 F2 轮欠的那条 `primary` 臂顺序锁；**F10/F51 轮 +1** = `a_discriminant_wider_than_u128_is_still_recorded_as_written`，宽于 `u128` 的判别式必须仍是\"写过\"的形状且 `Span` 指得住字面量；**F53 轮 +3** = 链体顶层的 `goto`/`start`/`start_flag` 各报 `E-0300` 且**必须返回**（修前这三个语料把 `infy check` 挂死，见下文 F53 一节）+ 链体遇到非语句记号只报一次并前进 + 挂在宿主语句上的 `goto` 不受这条新诊断影响） · `base64` 7 · `stdlib` **5** · `diag` 2 = **631**（逐模块相加：79+58+41+**57**+**40**+**34**+27+**38**+24+**47**+22+22+**24**+15+23+12+19+9+**16**+7+5+2+**10**，与 `-- --list` 的 631 行一致；F41 复核轮 +3 = `sema` 两条 + `parser` 一条）。")

    replace("deviations",
        "3. **对象安全在使用点复检**。声明收集允许前向引用；收集完成后，非对象安全 trait 的 `dyn` 使用点报\n"
        "   `E-0167` 并点名首个违规方法，未知 trait 报 `E-0131`。两者返回 `Ty::Invalid`，避免再级联一条 `E-0110`。\n"
        "   诊断文本保留 `dyn` 限定词。",
        "3. **对象安全在使用点复检**。声明收集允许前向引用；收集完成后，非对象安全 trait 的 `dyn` 使用点报\n"
        "   `E-0167` 并点名首个违规方法，未知 trait 报 `E-0131`。两者返回 `Ty::Invalid`，避免再级联一条 `E-0110`。\n"
        "   诊断文本保留 `dyn` 限定词。具体判据：方法不得有泛型参数；接收者必须是 `&self`/`&mut self`，按值 `self`、\n"
        "   无接收者方法均不可分发；返回类型递归出现 `Self` 即拒绝；其余参数递归需要 `Self` 布局时拒绝，纯引用/指针\n"
        "   包裹的 `Self` 不要求布局。`where Self: Sized` 方法从 dyn 分发面排除，不因此使 trait 非对象安全。\n"
        "   parser 保留 `&self` 与 `self` 的 AST 形状，并把 `Self` 解析为 `Named(\"Self\")` 而非 primitive。")
    replace("deviations",
        "锁点 = `sema::tests` 的五条 `dyn_upcast_*`/`a_failed_dyn_binding_prints_the_dyn_qualifier`，\n"
        "`codegen::tests::a_dyn_upcast_reaches_the_vtable_refusal_after_pairing_impl_bodies`，以及 release 命令级\n"
        "`python3 scripts/f41-e2e.py --apply`：正例 check exit 0、build exit 6 且含条款号/vtable/D-50(c) 而无 E 码；\n"
        "无 impl 为 `E-0110`，泛型方法 trait 为 `E-0167`，非 trait 为 `E-0131`。",
        "锁点 = `sema::tests` 的 dyn 上转各兼容入口、`a_failed_dyn_binding_prints_the_dyn_qualifier`、\n"
        "`dyn_object_safety_rejects_non_dispatchable_methods`、`dyn_object_safety_accepts_reference_receivers_and_sized_exemption`，\n"
        "`parser::tests::receiver_shorthand_preserves_the_reference_shape`，以及\n"
        "`codegen::tests::a_dyn_upcast_reaches_the_vtable_refusal_after_pairing_impl_bodies`。release 命令级\n"
        "`python3 scripts/f41-e2e.py --apply` 共 9 项全 PASS：正例 check exit 0、build exit 6 且含条款号/vtable/D-50(c)\n"
        "而无 E 码；无 impl 为 `E-0110`；泛型方法、按值 `self`、具名 `Self` 参数、`Self` 返回、无接收者方法各为\n"
        "`E-0167` 且点名方法；非 trait 为 `E-0131`。")

    replace("backlog",
        "      本实现的 `sema::type_compatible` 只有",
        "      修前本实现的 `sema::type_compatible` 只有")
    replace("backlog",
        "      **cron-47 验收**：真实 impl 上转 check exit 0；泛型方法 trait 仍 `E-0167`；build exit 6，按 D-50(c) 以 `§4.1 / §7.7.7` 拒绝 vtable 发射且无 E 码。偏差 **D-62**；实现提交 `e29f565594c5de31faafd9b40c89e22c20ee3bb6`。",
        "      **cron-47 首轮验收**：真实 impl 上转 check exit 0；泛型方法 trait 仍 `E-0167`；build exit 6，按 D-50(c) 以 `§4.1 / §7.7.7` 拒绝 vtable 发射且无 E 码。偏差 **D-62**；实现提交 `e29f565594c5de31faafd9b40c89e22c20ee3bb6`。\n"
        "      **cron-47 复核纠正**：parser 保留接收者引用形状与 `SelfTy`；按值 `self`、具名 `Self` 参数、`Self` 返回、无接收者方法均拒绝，`where Self: Sized` 正确豁免。库测试 **628 → 631/0**（`sema` 45→47、`parser` 15→16），release **9/9 PASS**；纠正提交 `@COMMIT@`。".replace("@COMMIT@", commit))
    replace("backlog",
        "> 基线 **622 → 628 passed / 0 failed**、check **0 warning**、release 正反例与 tour/C/conformance 回归通过。",
        "> 基线 **622 → 631 passed / 0 failed**（首轮 628，复核 +3）、check **0 warning**、release **9/9** 与 tour/C/conformance 回归通过。")

    status_review = """
## F41 复核纠正（2026-11-28）：对象安全判据补齐不可分发方法，parser 保留接收者形状

独立复核发现首轮只靠调试字符串识别 `Self`，会漏掉按值 `self`、具名 `Self` 参数与无接收者方法。
现改为结构化类型判据：仅 `&self`/`&mut self` 可分发；泛型方法、递归含 `Self` 的返回类型及其余需要
`Self` 布局的参数均拒绝；`where Self: Sized` 从分发面排除。parser 把 `&self` 保留为 `Ref<Self>`、按值
`self` 保留为 `Named(\"self\")`，并让 `SelfTy` 优先于 primitive 分支。

**实测**：release build exit 0；`scripts/f41-e2e.py --apply` **9/9 PASS**（8 check + 1 build）；
库测试 **628 → 631 passed / 0 failed**（`sema` 45→47、`parser` 15→16）。tour 七连全 0，C11 **12512**、
产物 **205060**、build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20；C 四链全 0，rt **32387/0**，
IFBC 两侧各 **180/180** 且输出相同；conformance **83 = 77 Pass / 0 Fail / 6 Blocked，exit 1**。
纠正提交 `@COMMIT@`；F42 仍未开始，vtable 发射仍未实现。
""".replace("@COMMIT@", commit)
    append("status", "## F41 复核纠正", status_review)

    runlog = ("| cron-47-review | 2026-11-28 03:29–@NOW@ | **F41 复核纠正：对象安全判据补齐，文档旧数回改**。"
              "独立审查指出首轮遗漏按值 `self`、具名 `Self` 参数、`Self` 返回与无接收者方法；parser 原先把 `&self`/`self` 都存成具名类型，"
              "且 `SelfTy` 落入 primitive 分支。现保留接收者 AST 形状并用结构化判据拒绝不可分发方法，`where Self: Sized` 豁免。"
              "补偏差 **D-62** 的精确判据，修正 coverage 的 IFBC 146→180 与 rt 32353→32387，BACKLOG 改称“修前同名判据”。纠正提交 `@COMMIT@`。 | "
              "`cargo check --offline --lib -j 1`；`cargo test --offline --lib -j 1`；`cargo test --offline --lib -j 1 -- --list`；"
              "`cargo build --offline --release -j 1`；`python3 scripts/f41-e2e.py --apply`；tour 七连；C 四链；"
              "`target/release/infy.exe conformance --report`；`python3 scripts/sync-doc-numbers-f41-review.py --apply`；`python3 scripts/check-doc-numbers.py` | "
              "release build **exit 0**；F41 release **9/9 PASS**（8 check + 1 build；四类新增反例均恰 `E-0167`）；"
              "库测试 **631 passed / 0 failed**（`sema` 45→47、`parser` 15→16，分组 23 模块）；tour 七连全 **0**，"
              "C11 **12512**、产物 **205060**、build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20；C 四链全 **0**、"
              "两份编译日志均 **0 字节**，rt **32387/0**，IFBC **180/180 ×2** + `cmp` 相同；"
              "conformance **83 = 77 Pass / 0 Fail / 6 Blocked，exit 1**（92.8%，不得声称兼容）。 | "
              "① 只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，结果以 VERIFY 行和独立 `gh api` 回查为准；"
              "② 回查覆盖纠正交付树的 run（步 7 应 631/0、步 10 应 32387/0）；③ 下一任务 **F42**，F72 保留未修；"
              "④ 本轮未做变异探针，既有卫生欠账不在范围。 |\n").replace("@COMMIT@", commit).replace("@NOW@", datetime.datetime.now().strftime("%H:%M"))
    append("runlog", "| cron-47-review |", runlog)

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
        if new in text:
            print("ALREADY %s %s" % (key, old[:48].replace("\n", "\\n")))
            continue
        found = text.count(old)
        if found == expected:
            texts[key] = text.replace(old, new, 1)
            changes[key].append(old[:48])
            print("HIT %s count=%d %s" % (key, found, old[:48].replace("\n", "\\n")))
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
            tmp = path.with_name(path.name + ".f41-review.tmp")
            tmp.write_bytes(data)
            os.replace(tmp, path)
            print("WROTE %s %d -> %d bytes rules=%d" % (path, sizes[key], len(data), len(changes[key])))
    print("%s rules=%d changed_files=%d failures=%d" % (mode, len(rules), sum(bool(v) for v in changes.values()), failures))
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("%s %s commit=%s changed_files=%d failures=%d\n" % (datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S"), mode, commit, sum(bool(v) for v in changes.values()), failures))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
