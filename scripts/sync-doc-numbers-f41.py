#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F41 documentation sync. Dry-run by default; --apply requires the implementation commit."""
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
LOG = ROOT / "logs" / "sync-doc-numbers-f41.log"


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

    f41_readme_note = "；**F41 轮 +5** = 真实 impl 的 dyn 上转、同名反例、赋值/参数/返回/字段、对象安全与诊断限定词"
    duplicated_note = f41_readme_note + f41_readme_note
    if duplicated_note in texts["README"]:
        texts["README"] = texts["README"].replace(duplicated_note, f41_readme_note, 1)
        print("REPAIR README duplicate F41 note")

    rules = []

    def replace(key, old, new, count=1):
        rules.append(("replace", key, old, new, count))

    def insert_before(key, marker, block):
        rules.append(("insert", key, marker, block, 1))

    replace("deviations",
        "   而 `let s: dyn Shape = Sq{ side: 1.0 };` 在阶段 [4] 就吃 `E-0110 绑定类型不匹配：声明 Shape，实际 Sq`\n"
        "   —— 缺的是**上转（强制转换）**，不是 vtable 发射；这一条拆出去登记 **F41**，不许把它误读成\"[8] 的臂不可达所以偏移表白定\"。",
        "   **F41 后现状**：`let s: dyn Shape = Sq{ side: 1.0f32 };` 已有真实 `impl Shape for Sq` 时，阶段 [4]\n"
        "   **exit 0**，绑定保留声明类型 `dyn Shape`；阶段 [8] 仍按本条以条款号拒绝 vtable 发射（exit 6）。\n"
        "   上转判据见 **D-62**；这不表示偏移表已经发射，也不表示 `.infib` 的 dyn 链接已实现。")

    d62 = """## D-62 F41 的具体类型 → `dyn Trait`：只接受对象安全 trait 的真实 impl，保留声明类型且不伪造 vtable 发射

§4.1 把 `dyn Trait` 定为数据指针 + vtable 指针的胖指针，§4.14 要求对象不安全的使用点报 `E-0167`，
但正文没有明确写出具体类型到 `dyn Trait` 的构造规则，和 §1.3/§4.2 的“零隐式转换”存在张力。
本轮裁定为**有限上转**，不是开放隐式转换：

1. **判据 = 对象安全 + 真实 impl**。目标 `Ty::Dyn(T)` 只能接受 `Ty::Named(C)`/`Ty::Adt(C)`，且 `T` 已声明、
   对象安全，`Program::impls` 里存在 `impl T for C`。同名不再足够；没有匹配 impl 仍是 `E-0110`。
2. **使用位置一致**。绑定、赋值、参数、返回值、结构体字段、数组元素与 `?` 的错误类型检查共用
   `Checker::type_compatible`。成功上转后，`let` 绑定采用声明的 `Ty::Dyn(T)`，不能继续按初始化表达式的 `C` 收窄。
3. **对象安全在使用点复检**。声明收集允许前向引用；收集完成后，非对象安全 trait 的 `dyn` 使用点报
   `E-0167` 并点名首个违规方法，未知 trait 报 `E-0131`。两者返回 `Ty::Invalid`，避免再级联一条 `E-0110`。
   诊断文本保留 `dyn` 限定词。
4. **阶段边界不变**。F41 只接通阶段 [4] 的构造入口，不实现装箱、vtable 生成或跨 `.infib` 分发。codegen 必须保留
   sema 的 dyn 声明类型，并由 D-50(c) 的既有拒绝臂以 `§4.1 / §7.7.7` 拒绝发射；不得生成一个伪装成 `Sq` 的成功产物。

锁点 = `sema::tests` 的五条 `dyn_upcast_*`/`a_failed_dyn_binding_prints_the_dyn_qualifier`，
`codegen::tests::a_dyn_upcast_reaches_the_vtable_refusal_after_pairing_impl_bodies`，以及 release 命令级
`python3 scripts/f41-e2e.py --apply`：正例 check exit 0、build exit 6 且含条款号/vtable/D-50(c) 而无 E 码；
无 impl 为 `E-0110`，泛型方法 trait 为 `E-0167`，非 trait 为 `E-0131`。

"""
    insert_before("deviations", "## D-51 ", d62)

    replace("README",
        "  **最新一条远端实录（cron-44 回查）**：run #29（`39188640130`，push `6d8413b` = F18 的交付树）= **success**，\n"
        "  步 3-12 逐条 `success` ⇒ 步 7 = **619 passed / 0 failed**、步 8 `cargo check --offline --lib` 告警 **0**、步 10 = rt **32387 assertions, 0 failures**、\n"
        "  步 11 = IFBC 两条链各 **180 asserts, 180 pass, 0 FAIL** 且 `cmp stubs.out real.out` 无差异、步 12 tour 产物 **227713**（宿主镜像 226562 + blob 1087 + 段尾 64；`run` stdout 0 字节 / `test` stdout 42 字节 / `--verify-reproducible` 两份都 227713）",
        "  **最新一条远端实录（cron-45-push 回查）**：run #30（`42485394990`，push `4e389f9` = 那笔 docs 做账树）= **success**，\n"
        "  步 1-12 逐条 `success` ⇒ 步 7 = **619 passed / 0 failed**、步 8 `cargo check --offline --lib` 告警 **0**、步 10 = rt **32387 assertions, 0 failures**、\n"
        "  步 11 = IFBC 两条链各 **180 asserts, 180 pass, 0 FAIL** 且 `cmp stubs.out real.out` 无差异、步 12 tour 产物 **227713**（宿主镜像 226562 + blob 1087 + 段尾 64；`run` stdout 0 字节 / `test` stdout 42 字节 / `--verify-reproducible` 两份都 227713）")
    replace("README", "🟡 **22 项独立单测**（A4 轮补：", "🟡 **45 项独立单测**（A4 轮补：")
    replace("README", "`goto`/`start`）；`?` 展开、elision", "`goto`/`start`" + f41_readme_note + "）；`?` 展开、elision")
    replace("README", "**32382 assertions / 0 failures**（0 error / 0 warning，链的是生产", "**32387 assertions / 0 failures**（F18 轮 32382 → 32387；0 error / 0 warning，链的是生产")
    replace("README",
        "**32382 assertions / 0 failures**（B1 轮收敛，`-Wall -Wextra` 零告警；**F12 轮 32340 → 32353、F17 轮 32353 → 32382** = `infy_cleanup_cancel` 的四组；C3 轮起其中 27 项是把 **Rust 写入器**的",
        "**32387 assertions / 0 failures**（B1 轮收敛，`-Wall -Wextra` 零告警；**F12 轮 32340 → 32353、F17 轮 32353 → 32382、F18 轮 32382 → 32387**；C3 轮起其中 27 项是把 **Rust 写入器**的")
    replace("README",
        "`cargo test --offline --lib` 目前 **622 passed / 0 failed**（**F40 轮 619 → 622**：`cli` 55 → **57**、`stdlib` 4 → **5**；",
        "`cargo test --offline --lib` 目前 **628 passed / 0 failed**（**F41 轮 622 → 628**：`sema` 40 → **45**、`codegen` 37 → **38**；**F40 轮 619 → 622**：`cli` 55 → **57**、`stdlib` 4 → **5**；")

    replace("coverage",
        "| P1 | `cargo test --offline --lib` | `622 passed; 0 failed; 0 ignored`（**F40 轮基线 622 = F17 轮 619 + 3**：",
        "| P1 | `cargo test --offline --lib` | `628 passed; 0 failed; 0 ignored`（**F41 轮基线 628 = F40 轮 622 + 6**：`sema` 40 → **45**、`codegen` 37 → **38**；**F40 轮基线 622 = F17 轮 619 + 3**：")
    replace("coverage", "`artifact ok — 204548 byte(s)", "`artifact ok — 205060 byte(s)")
    replace("coverage", "宿主镜像 199898 + 段 blob 1087", "宿主镜像 203909 + 段 blob 1087")
    replace("coverage", "**F12 轮 200644 → 200700** = `infy_rt.c` 多了 `infy_cleanup_cancel`", "**F12 轮 200644 → 200700、F17 轮 → 204548、F18 轮 → 205060** = `infy_rt.c` 的运行时更新")
    replace("coverage", "两个独立构建目录产物字节相同（204548 字节）", "两个独立构建目录产物字节相同（205060 字节）")
    replace("coverage", "`32353 assertions, 0 failures`，0 error / 0 warning（**F12 轮 32340 → 32353** = `infy_cleanup_cancel` 的四组）", "`32387 assertions, 0 failures`，0 error / 0 warning（**F12 轮 32340 → 32353、F17 轮 → 32382、F18 轮 → 32387**）")
    replace("coverage",
        "`cargo test --offline --lib` 的 **622** 项按模块分布（**F40 轮实测** = 619 + 3：`cli` 55 → **57**、`stdlib` 4 → **5**）",
        "`cargo test --offline --lib` 的 **628** 项按模块分布（**F41 轮实测** = 622 + 6：`sema` 40 → **45**、`codegen` 37 → **38**；**F40 轮实测** = 619 + 3：`cli` 55 → **57**、`stdlib` 4 → **5**）")
    replace("coverage", "| `sema` | **40** |", "| `sema` | **45** |")
    replace("coverage", "见 P35 与偏差 D-53 |", "见 P35 与偏差 D-53；**F41 轮 +5** = dyn 上转的真实 impl 判据、声明类型保留、各兼容入口、对象安全与 `dyn` 诊断，见 D-62 |")
    replace("coverage", "| `codegen` | **37** |", "| `codegen` | **38** |")
    replace("coverage", "D3 的端到端第一次真链接才把它暴露出来） |", "D3 的端到端第一次真链接才把它暴露出来）；**F41 轮 +1** = 配对 impl 方法体后，dyn 上转必须走到 D-50(c) 的 vtable 条款号拒绝，而不是重新收窄成具体类型 |")

    replace("status",
        "622 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 622；**F40 轮实测** = 619 + 3：",
        "628 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 628；**F41 轮实测** = 622 + 6：`sema` 40 → **45**、`codegen` 37 → **38**；**F40 轮实测** = 619 + 3：")
    replace("status", "`cli` **48**（C5 轮", "`cli` **57**（C5 轮")
    replace("status", "`codegen` **37**（**F15 轮", "`codegen` **38**（**F15 轮")
    replace("status", "`sema` **40**（**F13 轮", "`sema` **45**（**F13 轮")
    replace("status", "`literal_len` 也不许把 `2^64` 折成 0） · `artifact` 18 ·", "`literal_len` 也不许把 `2^64` 折成 0） · `artifact` 24 ·")
    replace("status",
        "= **622**（逐模块相加：79+58+41+**57**+**40**+**34**+27+**37**+24+**40**+22+22+**24**+15+23+12+19+9+**15**+7+5+2+**10**，与 `-- --list` 的 622 行一致；F40 轮 +3 = `cli` 两条 + `stdlib` 一条）。",
        "= **628**（逐模块相加：79+58+41+**57**+**40**+**34**+27+**38**+24+**45**+22+22+**24**+15+23+12+19+9+**15**+7+5+2+**10**，与 `-- --list` 的 628 行一致；F41 轮 +6 = `sema` 五条 + `codegen` 一条）。")

    f41_status = """
## F41 轮（2026-11-28，cron-47）：具体类型 → `dyn Trait` 的有限上转（偏差 **D-62**）

阶段 [4] 现在只在目标 trait 已声明、对象安全且存在真实 `impl Trait for Concrete` 时接受上转；
删除旧的同名兼容臂。绑定、赋值、参数、返回值、字段等兼容入口共用这一判据，成功绑定保留
`Ty::Dyn`。使用点复检对象安全并点名违规方法；未知 trait 为 `E-0131`，非法 dyn 返回 `Ty::Invalid`
以避免级联。codegen 保留 dyn 声明类型，并把直接 `impl` 方法体加入 span 配对表，随后由 D-50(c)
显式拒绝 vtable 发射。

**实测**：开工 check exit 0、test **622/0**；收尾 check exit 0、test **628 passed / 0 failed**
（`sema` 40 → **45**、`codegen` 37 → **38**）；release build exit 0。`scripts/f41-e2e.py --apply`
五行全 PASS：正例 check 0、build 6（`§4.1`/`§7.7.7`/vtable/D-50(c)，无 E 码），无 impl 为
`E-0110`，泛型方法 trait 为 `E-0167`，非 trait 为 `E-0131`。tour 七连全 0，C11 **12512**、产物
**205060**、build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20 未变；C 四链全 0，rt **32387/0**，
IFBC 两侧各 **180/180** 且输出相同；conformance **83 = 77 Pass / 0 Fail / 6 Blocked，exit 1**。

**边界**：F41 没有实现 vtable 发射或跨 `.infib` dyn 链接；阶段 [8] 仍按 D-50(c) 拒绝。
下一任务是 **F42**（`impl` 方法体里的 `self.field`），本轮未做。
"""
    rules.append(("append", "status", "## F41 轮", f41_status, 1))

    old_f41 = """- [ ] F41 **`dyn` 上转（强制转换）在阶段 [4] 缺失 ⇒ `dyn Trait` 唯一的构造入口不通**（F4 轮实测）：
      `let s: dyn Shape = Sq{ side: 1.0 };` 报 `E-0110 绑定类型不匹配：声明 Shape，实际 Sq`（诊断还把类型打成 `Shape` 而不是 `dyn Shape`），
      而 §4.1 明写 `dyn Trait` 是胖指针、§4.14 给了对象安全判据（`E-0167`）—— 规范要的是"具体类型 → `dyn T`"的隐式上转，
      本实现的 `sema::type_compatible` 只有 `(Ty::Dyn(d), Ty::Adt(a)) | (Ty::Dyn(d), Ty::Named(a)) => d == a`（`sema.rs:2290`）这一条**同名**判据，
      没有任何装箱/上转臂。⇒ 与 D-50(c) 是两件事：**偏移表已定，缺的是"造出一个 dyn 值"的入口**，
      不许把 F41 当成"vtable 发射未实现"的重复登记。
      验收：`let s: dyn Shape = Sq{ side: 1.0f32 };` 在 `infy check` exit 0 且 `E-0167` 的对象安全检查照旧生效（负例 = 泛型方法的 trait 仍被拒），
      随后 `infy build` 仍按 D-50(c) 以条款号拒绝发射（= `codegen::tests::a_dyn_type_is_refused_at_build_by_name` 的形状）。
"""
    new_f41 = old_f41.replace("- [ ] F41", "- [x] F41").replace("在阶段 [4] 缺失 ⇒ `dyn Trait` 唯一的构造入口不通**（F4 轮实测）", "在阶段 [4] 已接通**（F4 轮定位，F41/cron-47 修复）")
    new_f41 += "      **cron-47 验收**：真实 impl 上转 check exit 0；泛型方法 trait 仍 `E-0167`；build exit 6，按 D-50(c) 以 `§4.1 / §7.7.7` 拒绝 vtable 发射且无 E 码。偏差 **D-62**；实现提交 `@COMMIT@`。\n"
    replace("backlog", old_f41, new_f41.replace("@COMMIT@", commit))
    replace("backlog",
        "> **cron-46 轮收尾（2026-11-28）：F40 勾 `[x]`，新登记 F72 未修；下一任务 = F41**。\n"
        "> F40 已把 `import \"std/…\"` 接进阶段 [4]（D-61）：native + 调用形态的 23 项可 check，net 三条显式 `E-0202`；\n"
        "> 基线 **619 → 622 passed / 0 failed**、check **0 warning**、release 命令级复验通过。F72（阶段 [8] 发射）留在队列，\n"
        "> 本轮不跳号；F58/F14 已完成，按顺序取 F41（`dyn` 上转）。",
        "> **cron-47 轮收尾（2026-11-28）：F41 勾 `[x]`，下一任务 = F42；F72 仍未修**。\n"
        "> F41 已把对象安全 trait 的真实 impl 上转接进阶段 [4]（D-62），声明类型保留为 `dyn`；阶段 [8] 仍按 D-50(c) 拒绝发射。\n"
        "> 基线 **622 → 628 passed / 0 failed**、check **0 warning**、release 正反例与 tour/C/conformance 回归通过。\n"
        "> 本轮不跳号；按顺序取 F42（`impl` 方法体里的 `self.field`），不得把 F41 读成 vtable 已实现。")

    runlog = ("| cron-47 | 2026-11-28 03:04–@NOW@ | **F41 勾 `[x]`，下一任务 F42**。锁 `prod-loop-47`；"
              "dyn 上转只接受对象安全 trait 的真实 impl，删除同名伪兼容，成功绑定保留 `Ty::Dyn`；使用点复检 `E-0167`/`E-0131` 并去级联。"
              "补偏差 **D-62**，更新 D-50(c) 的当前边界；codegen 把 impl 方法体加入 span 配对，且不把 dyn 绑定重新收窄成具体类型。实现提交 `@COMMIT@`。 | "
              "`cargo check --offline --lib -j 1`；`cargo test --offline --lib -j 1`；`cargo test --offline --lib -j 1 -- --list`；"
              "`cargo build --offline --release -j 1`；`python3 scripts/f41-e2e.py --apply`；tour 七连；C 四链；"
              "`target/release/infy.exe conformance --report`；`python3 scripts/sync-doc-numbers-f41.py --apply`；`python3 scripts/check-doc-numbers.py` | "
              "开工 check **exit 0 / 0 warning**、test **622/0**；收尾 check **exit 0 / 0 warning**、test **628 passed / 0 failed**"
              "（`sema` 40→**45**、`codegen` 37→**38**）；release build **exit 0**；F41 探针 **5/5 PASS**"
              "（正例 check 0/build 6，无 impl `E-0110`，泛型 trait `E-0167`，非 trait `E-0131`）；tour 七连全 **0**，"
              "C11 **12512**、产物 **205060**、build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20；"
              "C 四链全 **0**、五份错误日志均 **0 字节**，rt **32387/0**，IFBC **180/180 ×2** + `cmp` 相同；"
              "conformance **83 = 77 Pass / 0 Fail / 6 Blocked，exit 1**（92.8%，不得声称兼容）。 | "
              "① 推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以 `logs/push-branch.log` 的 VERIFY 行和独立 `gh api` 回查为准，未预填；"
              "② 回查覆盖本笔交付树的 run（步 7 应 628/0、步 10 应 32387/0）；③ 下一任务 **F42**，F72 保留未修；"
              "④ 变异探针与 F68/F53/F63 等既有卫生欠账不在本轮范围。 |\n").replace("@COMMIT@", commit).replace("@NOW@", datetime.datetime.now().strftime("%H:%M"))
    rules.append(("append", "runlog", "| cron-47 |", runlog, 1))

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
            tmp = path.with_name(path.name + ".f41.tmp")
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
