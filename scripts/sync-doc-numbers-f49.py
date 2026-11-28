#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F49 documentation sync. Dry-run by default; --apply preserves each file's EOL."""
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
LOG = ROOT / "logs" / "sync-doc-numbers-f49.log"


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
        "| §6.1–§6.5 / §6.7 | `macro_rules!` 展开与 derive 生成 | ✅ 35 + 57 项 |",
        "| §6.1–§6.5 / §6.7 | `macro_rules!` 展开与 derive 生成 | ✅ 35 + 59 项（F49 为生成节点分配稳定非零身份；F35 的端到端阻断仍在） |")
    replace("readme",
        "`cargo test --offline --lib` 目前 **654 passed / 0 failed**（**F47 轮 644 → 654**：",
        "`cargo test --offline --lib` 目前 **656 passed / 0 failed**（**F49 轮 654 → 656**：`derive` 58 → **59** = 生成节点身份跨文件唯一且确定；`codegen` 38 → **39** = 同坐标不同 generation 的方法按完整 Span 配对各自函数体；**F47 轮 644 → 654**：")

    replace("coverage",
        "| P1 | `cargo test --offline --lib` | `654 passed; 0 failed; 0 ignored`（**F47 轮基线 654 = F46 轮 644 + 10**：",
        "| P1 | `cargo test --offline --lib` | `656 passed; 0 failed; 0 ignored`（**F49 轮基线 656 = F47 轮 654 + 2**：`derive` 58 → **59** = 生成节点身份跨文件唯一且确定；`codegen` 38 → **39** = 同坐标不同 generation 的方法按完整 Span 配对各自函数体；**F47 轮基线 654 = F46 轮 644 + 10**：")
    replace("coverage",
        "`derive.rs` 的 57 项单测断言的都是生成物的**文本**，生成体从未被阶段 [2]-[4] 回读过，而 `examples/tour` 根本没有 derive",
        "`derive.rs` 现有 59 项单测；F49 新增的 `derived_literals_keep_distinct_types_on_the_same_source_range` 已把生成体送进阶段 [2]-[4] 并从 `ty_of` 成对读回类型，但 std 符号缺失仍使任何 derive 过不了 `infy check`，而 `examples/tour` 根本没有 derive")
    replace("coverage",
        "`cargo test --offline --lib` 的 **654** 项按模块分布（**F47 轮实测** = 644 + 10：",
        "`cargo test --offline --lib` 的 **656** 项按模块分布（**F49 轮实测** = 654 + 2：`derive` 58 → **59**、`codegen` 38 → **39**；**F47 轮实测** = 644 + 10：")
    replace("coverage",
        "| `derive` | **58** | §6.7 derive（含 3 项 `E-0421`；**F9 轮 +1** = `generated_integer_literals_use_the_single_source_literal_shape`，派生体的整数字面量必须是 `parser` 那一支形状 —— 重印出来的文本分不出两种形状，所以锁读 AST 节点） |",
        "| `derive` | **59** | §6.7 derive（含 3 项 `E-0421`；**F9 轮 +1** = `generated_integer_literals_use_the_single_source_literal_shape`；**F49 轮 +1** = `generated_node_generations_are_unique_and_deterministic_across_files`，十种 derive、两个文件验证身份非零、全局唯一、分配确定） |")
    replace("coverage",
        "**F9 轮 +1** = `a_derived_body_reaches_stage_4_on_one_shared_span`（派生体确实进阶段 [4]，同时把 **F49** 的\"`ty_of` 一键两类型\"钉成锁点）；",
        "**F9 轮 +1** = `a_derived_body_reaches_stage_4_on_one_shared_span`（F9 时钉住一键两类型缺陷；F49 改为 `derived_literals_keep_distinct_types_on_the_same_source_range`，完整 Span 键让整型/字符串各自读回类型，sema 总数仍 53）；")
    replace("coverage",
        "| `codegen` | **38** | §7.1",
        "| `codegen` | **39** | §7.1")
    replace("coverage",
        "**F41 轮 +1** = 配对 impl 方法体后，dyn 上转必须走到 D-50(c) 的 vtable 条款号拒绝，而不是重新收窄成具体类型 |",
        "**F41 轮 +1** = 配对 impl 方法体后，dyn 上转必须走到 D-50(c) 的 vtable 条款号拒绝，而不是重新收窄成具体类型；**F49 轮 +1** = `impl_methods_with_shared_coordinates_pair_bodies_by_full_span`，同诊断坐标、不同 generation 的两个方法各自配对正确函数体 |")
    replace("coverage",
        "| §6.7 derive | `derive.rs` | ✅ | 57 项 |",
        "| §6.7 derive | `derive.rs` + `src/span.rs` + `src/sema.rs` + `src/codegen.rs` | ✅ | derive 59 项 + codegen 1 项；生成身份唯一且确定，类型表与函数体配对均使用完整 Span；F35 仍未解除 |")
    p49 = "| P49 | F49 的 derive 类型键与消费方验收：`cargo test --offline --lib -j 1` + `cargo build --offline --release -j 1` + `python3 scripts/f49-e2e.py --apply` + `python3 scripts/f49-mutation-probe.py --apply` + tour 七连 + C 四链 + `infy conformance --report` | 全库 **656 passed / 0 failed**（`derive` 58→**59**、`codegen` 38→**39**、`sema` **53/0**）；同一 HasField 派生体的整型/字符串字面量诊断坐标相同但 generation 非零且不同，分别读回 `IntLit`/`Str`；codegen 对同坐标不同 generation 的两个 impl 方法按完整 Span 配对各自函数体。两次 release derive 展开 **423 字节逐字节相同**。三处变异均 **exit 101 / 指定测试 FAILED**，按字节 + SHA-256 + CRLF 复原后两条 control **exit 0**。F35 边界 check/build 均 **exit 2**，码集 `E-0600,E-0053,E-0101,E-0101,E-0101`。tour 七连全 0，C11 **12512**、产物 **205001**；rt **32398/0**，IFBC **180/180 ×2** + `cmp`；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。裁定 = **D-67**；实现提交 **`" + commit + "`** | 0 |\n"
    insert_before("coverage", "P6 必须**四个 .c 一起编**", p49)

    replace("status",
        "test result: ok. 644 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F45 轮 640 → 644**（",
        "test result: ok. 656 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F49 轮 654 → 656**（`derive` 58→**59** = 生成节点身份跨文件唯一且确定；`codegen` 38→**39** = 同坐标不同 generation 的方法按完整 Span 配对）；**F45 轮 640 → 644**（")
    replace("status",
        "654 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 654；**F47 轮实测** = 644 + 10：",
        "656 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 656；**F49 轮实测** = 654 + 2：`derive` 58 → **59**、`codegen` 38 → **39**；**F47 轮实测** = 644 + 10：")
    replace("status",
        "`lexer` 79 · `derive` **58**（**F9 轮 +1** = `generated_integer_literals_use_the_single_source_literal_shape`，把派生体的整数字面量钉在 parser 那一支形状上）",
        "`lexer` 79 · `derive` **59**（**F49 轮 +1** = `generated_node_generations_are_unique_and_deterministic_across_files`，十种 derive 的生成身份跨文件唯一且确定；**F9 轮 +1** = `generated_integer_literals_use_the_single_source_literal_shape`，把派生体的整数字面量钉在 parser 那一支形状上）")
    replace("status",
        "**F9 轮 +1** = `a_derived_body_reaches_stage_4_on_one_shared_span`，同时把 F49 那条 span 碰撞量成锁点；",
        "**F9 轮 +1** = `a_derived_body_reaches_stage_4_on_one_shared_span`（F9 时记录碰撞；F49 改为 `derived_literals_keep_distinct_types_on_the_same_source_range`，数量不变）；")
    replace("status",
        "`codegen` **38**（**F15 轮 +3**",
        "`codegen` **39**（**F49 轮 +1** = 同诊断坐标、不同 generation 的 impl 方法按完整 Span 配对各自函数体；**F15 轮 +3**")
    replace("status",
        "= **654**（逐模块相加：79+58+43+**64**+**40**+**34**+27+**38**+24+**53**+22+22+**24**+15+31+12+19+9+**16**+7+5+2+**10**，与 `-- --list` 的 654 行一致；F47 轮 +10",
        "= **656**（逐模块相加：79+59+43+**64**+**40**+**34**+27+**39**+24+**53**+22+22+**24**+15+31+12+19+9+**16**+7+5+2+**10**，与 `-- --list` 的 656 行一致；F49 轮 +2 = `derive` 一条 + `codegen` 一条；F47 轮 +10")
    replace("status",
        "F72 与既有卫生欠账未修。下一任务 = **F49**。",
        "F72 与既有卫生欠账未修。F49 已由 cron-55 交付，下一任务 = **F50**。")
    f49_status = """
## F49 轮（@DATE@，cron-55）：derive 生成身份与类型键碰撞

根因是 derive 为每个节点复制宿主 item 的 `file/start/end`，而 `Program::ty_of` 只按这三元组存取，
同一派生体里的整型与字符串字面量因此覆盖彼此。现在 `Span` 保留原诊断坐标并新增 `generation`：
源码节点为 0，derive 展开后由同一个 `GeneratedSpans` 实例按 `BTreeMap<FileId, ParsedFile>` 顺序
为每个生成节点分配稳定非零身份；`ty_of` 改用完整 `Span` 键。诊断与重印仍只消费原坐标。
阶段 [8] 的函数体配对也曾只消费 `span.start`，会把同坐标的多个派生方法全部配到第一个函数体；
现在改为完整 Span 配对，并用两个同诊断坐标、不同 generation 的方法锁住各自函数体。

**实测**：开工 check exit 0 / 3 条既有 warning、test **654/0**；收尾 check exit 0 / 3 条既有 warning、
test **656 passed / 0 failed**（`derive` 58→**59**、`codegen` 38→**39**、`sema` 53 不变），release build exit 0。
同一 HasField 派生体的两类字面量坐标相同、generation 不同，分别读回 `IntLit` 与 `Str`；
十种 derive 跨两个文件验证身份非零、全局唯一且两次分配完全一致。
`scripts/f49-e2e.py --apply` 全部 PASS：release 展开两次各 423 字节且逐字节相同；F35 边界
check/build 均 exit 2，明确没有假称 derive 端到端已通。三处变异均 exit 101 且指定测试 FAILED，
按字节 + SHA-256 + CRLF 复原后两条 control exit 0。tour 七连全 0，C11 **12512**、产物 **205001**、
build-id 与节点表未变；C 四链全 0，rt **32398/0**，IFBC **180/180 ×2**；conformance
**85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。实现提交 **`@COMMIT@`**。

**边界**：F49 只消除类型键碰撞，不解除 F35 的 std 符号缺失；F72 未修。下一任务 = **F50**。
""".replace("@DATE@", run_date).replace("@COMMIT@", commit)
    append("status", f49_status, "## F49 轮（")

    replace("backlog",
        "- [ ] F49 **`derive` 给每个生成节点盖宿主 item 的 span ⇒ `Program::ty_of` 的键碰撞 ⇒ 阶段 [8] 读回的 `prog.ty(e.span)` 对派生代码不可信**（F9 轮实测）：",
        "- [x] F49 **derive 生成节点使用可区分身份，`Program::ty_of` 不再碰撞**（F9 登记，cron-55 交付）：")
    replace("backlog",
        "      现有锁点 `sema::tests::a_derived_body_reaches_stage_4_on_one_shared_span` 钉住了\"两节点一键\"这一事实。",
        "      F9 时锁点 `sema::tests::a_derived_body_reaches_stage_4_on_one_shared_span` 钉住了\"两节点一键\"这一事实；F49 已替换为成对类型读回锁点。")
    replace("backlog",
        "      而 F35 让任何带 derive 的 module 在 [4] 就有阻断项、§7.1 因此中止后续阶段 ⇒ 还没有真程序受害，\n      保持登记不修（F35 解决之后这条立刻变成活缺陷，顺序上排在它前面）。",
        "      而 F35 让任何带 derive 的 module 在 [4] 就有阻断项、§7.1 因此中止后续阶段；F49 已按完整 Span 修复类型键与 codegen 函数体配对，F35 的端到端阻断仍保留未修。")
    acceptance = """      **cron-55 验收**：`Span` 保留 `file/start/end` 诊断坐标并新增 `generation`；源码为 0，derive 展开按文件序集中分配稳定非零身份，`Program::ty_of` 与阶段 [8] 函数体配对均使用完整 Span。同一 HasField 派生体的整型/字符串字面量坐标相同但身份不同，分别读回 `IntLit`/`Str`；十种 derive 跨文件身份唯一且确定；codegen 对同坐标不同身份的两个 impl 方法配对各自函数体。release 展开两次各 423 字节且相同；三处变异均 exit 101 / 指定测试 FAILED，复原后两条 control exit 0。库测试 **654 → 656 passed / 0 failed**（`derive` 58→59、`codegen` 38→39、`sema` 53 不变），check exit 0 / 3 条既有 warning；tour 七连全 0，rt **32398/0**，IFBC **180/180 ×2**；conformance **85 = 79/0/6，exit 1**。F35 边界 check/build 仍 exit 2，端到端未解除；F72 未修。裁定 = **D-67**；实现提交 **`@COMMIT@`**。
""".replace("@COMMIT@", commit)
    insert_before("backlog", "- [ ] F50 **", acceptance)
    pointer = """> **cron-55 轮收尾（@DATE@）：F49 勾 `[x]`，下一任务 F50；F72 仍未修**。
> F49 将诊断坐标与生成身份分离：源码 generation=0，derive 节点按文件序分配稳定非零身份，类型表与阶段 [8] 函数体配对均改用完整 Span；同一派生体的整型/字符串字面量各自读回类型，同坐标方法各自配对函数体。
> 基线 **654 → 656 passed / 0 failed**（`derive` 58→59、`codegen` 38→39、`sema` 53 不变）、check **exit 0 / 3 条既有 warning**；三处变异证红并复原，release e2e PASS；tour 七连全 0，rt **32398/0**，IFBC **180/180 ×2**；conformance **85 = 79/0/6，exit 1**。
> F48 欠账已补清：远端 `9c324073c723ba198e619b98286a2ad3f1c7bb3b`，覆盖该交付树的 run `46137265210` completed/success；其 head 是 docs-only `9c32407`，源码树包含 F48 实现 `1e6962a`，不存在独立的 implementation-head run。
> 实现提交 **`@COMMIT@`**。F49 只消除类型键碰撞，F35 仍阻断 derive 的 check/build；本轮不跳号，下一任务为 F50。

""".replace("@DATE@", run_date).replace("@COMMIT@", commit)
    insert_before("backlog", "> **cron-54 轮收尾", pointer)

    d67 = """

## D-67 F49 的生成节点身份：诊断坐标不变，类型身份增加 generation

§6.7 规定 derive 生成物，却没有规定生成节点在源码文件中的坐标，也没有规定编译器内部如何为
类型表键区分它们。F49 不伪造源区间、不改重印文本，采用内部身份与诊断坐标分离：

* **(a) `Span` 新增 `generation: u64`。** 源码节点为 0；derive 生成节点为非零值。`file/start/end`
  继续指向宿主 item，诊断、caret、`Sources::line_col` 与重印行为不变。
* **(b) 分配集中且确定。** 一个 `GeneratedSpans` 实例贯穿整个 `expand_derives`，按
  `BTreeMap<FileId, ParsedFile>` 与 item 序遍历生成 AST，从 1 递增。同一包树两次展开得到完全相同
  的身份序列，跨文件不重复；不为每个 `gen_*` 助手各自引入计数器。
* **(c) 消费方使用完整 Span。** `Program::ty_of` 的键从 `(file, start, end)` 改为 `Span`，
  生成节点不再覆盖同坐标的其他节点。阶段 [8] 的 AST 函数体配对也从 `span.start` 改为完整 Span，
  否则同一 impl 的多个派生方法仍会全部匹配第一个函数体。`Span::merge` 要求两端 generation 相同，
  避免合并时静默丢身份。
* **(d) 验收是成对读回与逐体配对，不是仅看形状。** 同一 HasField 派生体的整型与字符串字面量共享
  诊断坐标，但 generation 不同且分别读回 `IntLit` 与 `Str`；两个同坐标、不同 generation 的 impl
  方法分别读回 `11` 与 `22` 的函数体。三处变异（类型键退回三元组、删除身份分配、codegen 配对
  退回 start-only）必须让对应测试变红；控制组恢复后通过。
* **(e) 不解除 F35。** 本轮只修类型键碰撞。Debug derive 的生成体仍调用 §10 签名表不存在的 std
  符号，release `check`/`build` 仍显式 exit 2；不得把 F49 完成读成 derive 端到端已通。
"""
    append("deviations", d67, "## D-67 F49")

    runlog = ("| cron-55 | @NOW@ | **F49 勾 `[x]`，下一任务 F50；F72 保留未修**。锁 `prod-loop-55`；"
              "Span 分离诊断坐标与 generation，derive 按文件序集中分配稳定非零身份，ty_of 与 codegen 函数体配对均改用完整 Span；同一 HasField 派生体两类字面量各自读回类型，同坐标方法各自配对函数体。"
              "F48 欠账已补清，远端 `9c32407`，run `46137265210` success；该 run head 为 docs-only `9c32407`，源码树含 F48 实现 `1e6962a`。实现提交 `" + commit + "`。 | "
              "`cargo check --offline --lib -j 1`；`cargo test --offline --lib -j 1`；`cargo test --offline --lib -j 1 -- --list`；"
              "`cargo build --offline --release -j 1`；`python3 scripts/f49-e2e.py --apply`；`python3 scripts/f49-mutation-probe.py --apply`；tour 七连；C 四链；"
              "`target/release/infy.exe conformance --report`；`python3 scripts/sync-doc-numbers-f49.py --apply`；`python3 scripts/check-doc-numbers.py` | "
              "开工 check **exit 0 / 3 warnings**、test **654/0**；收尾 check **exit 0 / 3 warnings**、test **656 passed / 0 failed**（`derive` 58→**59**、`codegen` 38→**39**、`sema` **53/0**）；"
              "release build **exit 0**；e2e **PASS**，两次 derive 展开各 423 字节且相同；三处变异均 **exit 101 / 指定测试 FAILED**，按字节 + SHA-256 + CRLF 复原后两条 control **exit 0**。"
              "tour 七连全 **0**，C11 **12512**、产物 **205001**、build-id 与节点表未变；C 四链全 **0**，rt **32398/0**，IFBC **180/180 ×2** + cmp；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。 | "
              "① 推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填；"
              "② 回查覆盖本笔交付树的 run：步 7 应 **656/0**、步 10 rt **32398/0**；③ 下一任务 **F50**，F35 与 F72 保留未修；④ F49 不声称 derive 端到端已通。 |\n").replace("@NOW@", stamp)
    append("runlog", runlog, "| cron-55 |")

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
                tmp = path.with_name(path.name + ".f49.tmp")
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
    print("%s total=656 derive=59 sema=53 rules=%d changed_files=%d failures=%d" %
          (mode, len(rules), changed_files, failures))
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("%s %s commit=%s total=656 derive=59 sema=53 rules=%d changed_files=%d failures=%d\n" %
                (datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S"), mode, commit, len(rules), changed_files, failures))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
