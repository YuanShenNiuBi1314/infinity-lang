#!/usr/bin/env python3
import argparse
import io
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "sync-doc-numbers-f54.log"
COMMIT = "25c9683b4d4cffe0e539978580f4821a06cf85ef"


def log(message):
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with io.open(LOG, "a", encoding="utf-8", newline="\n") as handle:
        handle.write(message + "\n")


def replace_once(text, old, new, label):
    count = text.count(old)
    if count != 1:
        raise RuntimeError(f"{label}: expected one anchor, found {count}")
    return text.replace(old, new, 1)


def load(relative):
    raw = (ROOT / relative).read_bytes()
    crlf = raw.count(b"\r\n")
    lf = raw.count(b"\n") - crlf
    if crlf and lf:
        raise RuntimeError(f"{relative}: mixed CRLF/LF")
    text = raw.decode("utf-8").replace("\r\n", "\n")
    return text, "\r\n" if crlf else "\n"


def save(relative, text, newline):
    data = text.replace("\n", newline).encode("utf-8")
    (ROOT / relative).write_bytes(data)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    mode = "APPLY" if args.apply else "DRY-RUN"
    originals = {}
    updated = {}

    try:
        markers = {
            "README.md": "目前 **665 passed / 0 failed**",
            "docs/status.md": "## F54 轮（2026-11-29，cron-58）",
            "docs/coverage.md": "| P54 | F54 的 `resume` 连携边界验收",
            "docs/spec-deviations.md": "## D-70 F54 的 `resume` 归属",
            "docs/BACKLOG.md": "- [x] F54 ",
            "docs/RUNLOG.md": "| cron-58 |",
        }
        if all(marker in (ROOT / relative).read_text(encoding="utf-8") for relative, marker in markers.items()):
            log(f"{mode} NOOP files={len(markers)}")
            print(f"{mode}: already synchronized ({len(markers)} files)")
            return 0

        relative = "README.md"
        text, newline = load(relative)
        originals[relative] = text
        text = replace_once(
            text,
            "`cargo test --offline --lib` 目前 **664 passed / 0 failed**（**F52 轮 659 → 664**：",
            "`cargo test --offline --lib` 目前 **665 passed / 0 failed**（**F54 轮 664 → 665**：`parser` 16 → **17** = `resume` 只在宿主语句连携块内合法，chain 顶层为 `E-0300`；**F52 轮 659 → 664**：",
            "README total",
        )
        updated[relative] = (text, newline)

        relative = "docs/status.md"
        text, newline = load(relative)
        originals[relative] = text
        text = replace_once(
            text,
            "test result: ok. 664 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F52 轮 659 → 664**（",
            "test result: ok. 665 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F54 轮 664 → 665**（`parser` 16 → **17** = `resume` 的连携块边界与成对拒绝/接受）；**F52 轮 659 → 664**（",
            "status result",
        )
        text = replace_once(
            text,
            "合计 664；**F52 轮实测** = 659 + 5：",
            "合计 665；**F54 轮实测** = 664 + 1：`parser` 16 → **17**；**F52 轮实测** = 659 + 5：",
            "status module total",
        )
        text = replace_once(
            text,
            "`parser` **16**（**F41 复核轮 +1**",
            "`parser` **17**（**F54 轮 +1** = `resume_is_only_legal_in_a_linkage_block`：chain 顶层 `E-0300`、普通函数体通用语法拒绝、宿主连携块接受且 AST 只含 `LinkageStmt::Resume`；**F41 复核轮 +1**",
            "status parser",
        )
        text = replace_once(text, "+9+**16**+7+5+2+**10**", "+9+**17**+7+5+2+**10**", "status addition")
        text = replace_once(
            text,
            "= **664**（逐模块相加：",
            "= **665**（逐模块相加：",
            "status final total",
        )
        text = replace_once(
            text,
            "与 `-- --list` 的 664 行一致；F52 轮 +5",
            "与 `-- --list` 的 665 行一致；F54 轮 +1 = `parser` 一条；F52 轮 +5",
            "status list total",
        )
        text = text.rstrip("\n") + """

## F54 轮（2026-11-29，cron-58）：`resume` 只允许出现在宿主语句的连携块

规范裁定取 §8.1 的连携分类：`resume` 与 `goto`/`start`/`start_flag` 同属只能挂在
`linkage_block` 内的语句；§8.2 对 `stop` 明写的“普通语句即可使用”不类推到 `resume`。
实现删除普通 `StmtKind::Resume` 及其 borrow/sema/codegen/fmt 消费方，chain 顶层由
`linkage_stmt()` 消费整条构造后报 `E-0300`。合法连携块同时接受规范写法 `resume` 与
BACKLOG 验收写法 `resume()`；空括号属于连携构造，不再落成第二条普通表达式。

实测：基线 **664/0 → 665/0**（`parser` 16 → 17）；`cargo check --offline --lib -j 1`
exit 0，测试编译输出 3 条既有 warning。release 夹具 `bad_chain` exit 2 且恰一条
`E-0300`，`good_linkage` 的 check/build 均 exit 0 并生成 C11/产物；`bad_fn` exit 2
走既有通用语法拒绝。tour 七连全 exit 0；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，
exit 1**。裁定 = **D-70**，实现提交 **`25c9683b4d4cffe0e539978580f4821a06cf85ef`**。
"""
        updated[relative] = (text, newline)

        relative = "docs/coverage.md"
        text, newline = load(relative)
        originals[relative] = text
        text = replace_once(
            text,
            "| P1 | `cargo test --offline --lib` | `664 passed; 0 failed; 0 ignored`（**F52 轮基线 664 =",
            "| P1 | `cargo test --offline --lib` | `665 passed; 0 failed; 0 ignored`（**F54 轮 +1** = `parser` 16 → **17**：chain 顶层 `resume()` 报 `E-0300`、普通函数体拒绝、宿主连携块接受且只生成 `LinkageStmt::Resume`，裁定 **D-70**；**F52 轮基线 664 =",
            "coverage P1",
        )
        text = replace_once(
            text,
            "`cargo test --offline --lib` 的 **664** 项按模块分布（**F52 轮实测** = 659 + 5：",
            "`cargo test --offline --lib` 的 **665** 项按模块分布（**F54 轮实测** = 664 + 1：`parser` 16 → **17**；**F52 轮实测** = 659 + 5：",
            "coverage module total",
        )
        text = replace_once(
            text,
            "| `parser` | **16** | §3 文法",
            "| `parser` | **17** | §3 文法",
            "coverage parser count",
        )
        text = replace_once(
            text,
            "**F41 复核轮 +1** = 接收者简写保留 `&self`/`self` 形状，`SelfTy` 不再落入 primitive 分支 |",
            "**F54 轮 +1** = `resume_is_only_legal_in_a_linkage_block`：chain 顶层报 `E-0300`、普通函数体走通用语法拒绝、宿主连携块接受且 AST 只含 `LinkageStmt::Resume`（裁定 **D-70**）；**F41 复核轮 +1** = 接收者简写保留 `&self`/`self` 形状，`SelfTy` 不再落入 primitive 分支 |",
            "coverage parser detail",
        )
        anchor = "| P52 | F52 的阶段 [4] 类型与 const 验收："
        p52 = text.index(anchor)
        row_end = text.index("\n", p52) + 1
        p54 = "| P54 | F54 的 `resume` 连携边界验收：`cargo test --offline --lib -j 1` + `cargo build --offline --release -j 1` + release 二进制直跑 `target/scratch/f54/{bad_chain,good_linkage,bad_fn}` + tour 七连 + `infy conformance --report` | 全库 **665 passed / 0 failed**（`parser` 16→**17**）；`bad_chain` exit **2** 且恰一条 `E-0300 · 连携语句独立出现（UB-011）`；`good_linkage` check/build 均 **exit 0**，生成 C11 **2395 字节**、产物 **202479 字节**；`bad_fn` exit **2**，走既有通用语法拒绝（三条 `E-0053`）。tour 七连全 **0**；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。本轮未做变异探针，不声称做过。裁定 = **D-70**；实现提交 **`25c9683b4d4cffe0e539978580f4821a06cf85ef`** | 0 |\n"
        text = text[:row_end] + p54 + text[row_end:]
        updated[relative] = (text, newline)

        relative = "docs/spec-deviations.md"
        text, newline = load(relative)
        originals[relative] = text
        if "## D-70 " in text:
            raise RuntimeError("D-70 already exists")
        text = text.rstrip("\n") + """

## D-70 F54 的 `resume` 归属：§8.1 连携分类胜出

§8.1 把 `resume` 列在“只能出现在 linkage block 内”的连携语句中，普通语句只列
`pause`/`stop`；§8.2 又只对 `stop` 明写“普通语句即可使用，也可作连携”。两处合并后，
`resume` 没有普通语句依据，故 **§8.1 的连携分类胜出**，不把 `stop` 的例外类推给 `resume`。

* **(a) 删除普通 AST 形状。** `StmtKind::Resume` 及 borrow/sema/codegen/fmt 的对应分支
  一并删除；合法路径只保留 `LinkageStmt::Resume`，避免两种语义长期并存。
* **(b) chain 顶层显式拒绝。** 命中 `resume` 时先由 `linkage_stmt()` 消费整条构造，再报
  `E-0300`；因此 `chain C { resume(); }` 恰一条诊断并正常前进，不会把 `()` 留成后续表达式。
* **(c) 普通函数体不新增专用错误。** `fn f() { resume(); }` 走既有通用语法拒绝 `E-0053`；
  与同文件其他连携关键字写在普通函数体的既有行为一致。本轮不扩大恢复策略。
* **(d) 合法块接受两种拼写。** 规范写法 `resume` 与 BACKLOG 验收写法 `resume()` 都接受；
  空括号属于连携构造。`step(); { resume(); }` 的 AST 只含一个 `LinkageStmt::Resume`。
"""
        updated[relative] = (text, newline)

        relative = "docs/BACKLOG.md"
        text, newline = load(relative)
        originals[relative] = text
        start = text.index("- [ ] F54 ")
        end = text.index("\n- [ ] F55 ", start)
        completed = f"""- [x] F54 **`resume` 在 §8.1 属于连携语句，却被 `stmt()` 当普通语句 ⇒ `chain C {{ resume(); }}` 静默通过**（2026-11-29，cron-58 完成）：
      裁定取 §8.1 连携分类：`resume` 只能出现在宿主语句的 `{{ … }}` 连携块中；§8.2 对
      `stop` 明写的普通语句例外不类推到 `resume`（偏差 **D-70**）。实现删除普通
      `StmtKind::Resume` 及其全部消费方，chain 顶层由 `linkage_stmt()` 消费整条构造后报
      `E-0300`；合法块接受 `resume` 与 `resume()`，空括号不再落成第二条普通表达式。
      **成对验收**：`bad_chain` release exit **2** 且恰一条 `E-0300`；`good_linkage`
      check/build 均 **exit 0**，生成 C11 **2395 字节** / 产物 **202479 字节**；普通函数体
      `bad_fn` exit **2**，走既有通用语法拒绝。全库 **664 → 665 passed / 0 failed**
      （`parser` 16 → **17**），check exit 0；tour 七连全 0，conformance **85 = 79/0/6，
      exit 1**。实现提交 **`{COMMIT}`**。
"""
        text = text[:start] + completed + text[end:]
        pointer_anchor = "> **cron-57 轮收尾（2026-11-29）：F52 勾 `[x]`，下一任务 F54；F72/F73/F74 仍未修**。"
        pointer_end = text.index("\n", text.index(pointer_anchor))
        pointer_end = text.index("\n", pointer_end + 1)
        pointer_end = text.index("\n", pointer_end + 1)
        pointer = f"""

> **cron-58 轮收尾（2026-11-29）：F54 勾 `[x]`，下一任务 F55；F72/F73/F74 仍未修**。
> `resume` 按 §8.1 归为连携语句：删除普通 AST 形状，chain 顶层报 `E-0300`，宿主连携块接受 `resume`/`resume()`。
> 基线 **664 → 665 passed / 0 failed**（`parser` 16→17）、check **exit 0 / 3 条既有 warning**；release 成对验收通过；tour 七连全 0；conformance **85 = 79/0/6，exit 1**。
> 开工按 RUNLOG 取 `prod-loop-58`，状态确认持锁；未删除他人锁。实现提交 **`{COMMIT}`**。
> 本轮不跳号；F53/F54 已完成，下一任务为 F55。推送结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填。
"""
        text = text[:pointer_end] + pointer + text[pointer_end:]
        updated[relative] = (text, newline)

        relative = "docs/RUNLOG.md"
        text, newline = load(relative)
        originals[relative] = text
        if "| cron-58 |" in text:
            raise RuntimeError("cron-58 already exists")
        text = text.rstrip("\n") + f"""
| cron-58 | 2026-11-29 | **F54 完成**：裁定 §8.1 连携分类胜出（D-70）；删除普通 `StmtKind::Resume` 与 borrow/sema/codegen/fmt 消费方；chain 顶层 `resume`/`resume()` 由 `linkage_stmt()` 消费后报 `E-0300`；宿主连携块接受两种拼写且 AST 只含 `LinkageStmt::Resume`；普通函数体仍走既有通用语法拒绝 | `cargo check --offline --lib -j 1` / `cargo test --offline --lib -j 1` / `cargo build --offline --release -j 1` / release `target/scratch/f54/{{bad_chain,good_linkage,bad_fn}}` / tour 七连 / `infy conformance --report` | 基线 **664/0 → 665/0**（`parser` 16→**17**）；check **exit 0**，测试编译 **3 条既有 warning**；release build **exit 0**；`bad_chain` **exit 2 / 恰 1 条 E-0300**，`good_linkage` check/build **0/0** 且 C11 **2395 字节** / 产物 **202479 字节**，`bad_fn` **exit 2 / 3 条 E-0053**；tour 七连全 **0**；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。锁名 `prod-loop-58`；实现提交 **`{COMMIT}`**。本轮未做变异探针，不声称做过；推送结果以日志 VERIFY 行与独立 `gh api` 回查为准 | **F55**；F72/F73/F74 仍未修 |
"""
        updated[relative] = (text, newline)

        for relative, (text, newline) in updated.items():
            if text == originals[relative]:
                raise RuntimeError(f"{relative}: no change produced")
            log(f"{mode} {relative}: bytes={len(text.encode('utf-8'))} newline={'CRLF' if newline else 'LF'}")
        if args.apply:
            for relative, (text, newline) in updated.items():
                save(relative, text, newline)
            log(f"{mode} complete files={len(updated)}")
            print(f"{mode}: updated {len(updated)} files")
        else:
            log(f"{mode} complete files={len(updated)}")
            print(f"{mode}: would update {len(updated)} files")
        return 0
    except Exception as exc:
        log(f"{mode} FAIL {exc}")
        print(f"{mode} FAIL: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
