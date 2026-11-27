#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F40 收口：同步偏差、BACKLOG、活声称与 622 项测试数字。默认干跑，--apply 才写盘。"""
import datetime
import pathlib
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = pathlib.Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "sync-doc-numbers-f40.log"

D61 = """## D-61 F40 的 std 绑定边界：只绑定「有 native 且能读成调用签名」的行，其余逐项显式拒绝

§10 同时写了函数、类型/对象与散文说明，§5.3 只规定导入后取得到物，没有规定表内非函数行怎样进入源码。
本轮裁定如下，阶段 [4] 与 `stdlib::fn_sig` 是唯一实现：

1. **包集合封闭**。`import \"std/<pkg>\"` 的 `<pkg>` 必须在 §10.1–§10.14 内；默认别名是路径末段，
   `as name` 用显式名，`as .`/`as _` 不绑定名字。`std` 根始终可见。
2. **只有 native + 调用形态可绑定**。签名必须能读成 `name(params) -> T`，且该行 `native: Some(...)`；
   未写返回类型按 `()`，未写参数类型只按位置/名字匹配，不伪造类型。
3. **散文、类型、对象行不猜签名**。即使带 native（如 `std.coll.Vec`）也以 `E-0202` 拒绝；
   函数形态但无 native（含 `std.net` 三条）同样 `E-0202`，理由分别写明。
4. **诊断分工**。未知包 `E-0202`；未知成员、包/根 namespace 当值、实参类型不兼容 `E-0110`；
   实参过多、缺必填参数、未知具名参数 `E-0900`；真正未声明标识符仍是 `E-0101`。
5. **`/` 多入口行只取与当前 path 对应的一项**，不把同一行的其它入口混进参数表。

这只接通阶段 [1]–[5] 的名称与类型检查；**阶段 [8] 发射已绑定的 std 调用仍未实现**，登记 BACKLOG
**F72**。因此 `infy check` 成功不等于 `infy build` 已能生成该调用，文档不得把两者合并声称。

锁点 = `stdlib::tests::the_callable_std_set_is_native_and_fn_shaped`（23 可调用 / 5 native 散文 /
24 函数形态无 native 三份名单）、`cli::tests::an_imported_std_package_reaches_check_with_zero_diagnostics`
（别名、默认名、根路径、具名实参全 exit 0）、`the_std_binding_refuses_every_shape_it_cannot_deliver`
（九种拒绝形状）与 `a_std_package_call_is_refused_and_never_faked`（net 三条各一条 `E-0202`，
同模块 fs 两条零诊断）。

"""

F40_STATUS = """## F40 轮（2026-11-28，cron-46）：`import \"std/…\"` 真正进入名称/类型绑定（偏差 **D-61**）

阶段 [3] 不再把 `ImportSource::Std` 当空臂：`import \"std/fs\" as fs;` 在该文件绑定 `fs → std.fs`，
默认别名取路径末段，`as .`/`as _` 不绑定；`std` 根始终可见。`stdlib::fn_sig` 复用 INFY 自己的
类型解析器读取 §10 签名，阶段 [4] 对 native + 调用形态的 23 项检查实参与返回类型。

**实测（release 二进制 + 四条单测）**：`an_imported_std_package_reaches_check_with_zero_diagnostics`
覆盖别名/默认名/根路径/具名实参，零诊断 exit 0；`the_std_binding_refuses_every_shape_it_cannot_deliver`
覆盖未知包、未知成员、散文行、namespace 当值、blank import、缺参、多参、类型错误九种拒绝；
`a_std_package_call_is_refused_and_never_faked` 中 net 三条各一条 `E-0202`，同模块 fs 两条零诊断；
`stdlib::tests::the_callable_std_set_is_native_and_fn_shaped` 钉住 23/5/24 三份名单。
`cargo test --offline --lib -j 1` **622 passed / 0 failed**，`cargo check --offline --lib -j 1`
**0 error / 0 warning**，release build exit 0。

**边界**：F40 只到阶段 [5]。已绑定的 std 调用在阶段 [8] 的发射仍未实现，登记 **F72**；
所以本轮只声称 `infy check` 的绑定面打通，不声称这些调用已能 build/run。D-50(b) 的 TLS 未实现结论不变，
但拒绝形态从 F40 修前的 `E-0101 + E-0110` 更正为现在的 `E-0202`。

"""

F72 = """- [ ] F72 **阶段 [8] 尚未发射 F40 已绑定的 std 调用**（F40 轮实测确认）：
      阶段 [1]–[5] 已能解析 native + 调用形态的 23 项并检查参数/返回类型（偏差 **D-61**），
      但 `codegen` 没有与 `stdlib::fn_sig` 对应的通用调用发射面。⇒ `infy check` 可以成功，
      `infy build` 仍不能据此声称调用会生成或运行。验收：至少 `std.fs.read_to_str` 与
      `std.chain.id` 从同一 release 二进制走通 check → build → run，生成 C 中出现对应 native 符号；
      无 native 的 `std.net` 三条继续显式 `E-0202`，不得回退成假成功。
"""

POINTER = """
> **cron-46 轮收尾（2026-11-28）：F40 勾 `[x]`，新登记 F72 未修；下一任务 = F41**。
> F40 已把 `import \"std/…\"` 接进阶段 [4]（D-61）：native + 调用形态的 23 项可 check，net 三条显式 `E-0202`；
> 基线 **619 → 622 passed / 0 failed**、check **0 warning**、release 命令级复验通过。F72（阶段 [8] 发射）留在队列，
> 本轮不跳号；F58/F14 已完成，按顺序取 F41（`dyn` 上转）。
"""

RULES = [
    ("README.md", "目前 **619 passed / 0 failed**（**F17 轮", "目前 **622 passed / 0 failed**（**F40 轮 619 → 622**：`cli` 55 → **57**、`stdlib` 4 → **5**；**F17 轮", 1),
    ("docs/coverage.md", "`619 passed; 0 failed; 0 ignored`（**F17 轮基线 619", "`622 passed; 0 failed; 0 ignored`（**F40 轮基线 622 = F17 轮 619 + 3**：`cli` 55 → **57**、`stdlib` 4 → **5**；**F17 轮基线 619", 1),
    ("docs/coverage.md", "`cargo test --offline --lib` 的 **619** 项按模块分布", "`cargo test --offline --lib` 的 **622** 项按模块分布（**F40 轮实测** = 619 + 3：`cli` 55 → **57**、`stdlib` 4 → **5**）", 1),
    ("docs/coverage.md", "| `cli` | **55** |", "| `cli` | **57** |", 1),
    ("docs/coverage.md", "| `stdlib` | 4 | §10 签名表 + §1.3 领域中立 |", "| `stdlib` | **5** | §10 签名表 + §1.3 领域中立；F40 新增 native/签名三份名单锁点 |", 1),
    ("docs/coverage.md", "**F4 轮实测补两条**：`STD` 表在 `stdlib.rs` 之外**零消费者**（`std_packages()`/`lookup()`/`all_symbol_paths()` 只被本文件的测试调用），而阶段 [3] 的 `cli.rs:330` 是 `ImportSource::Std => {}` 空臂 ⇒ **任何 `import \"std/…\"` 都不产生绑定**，`std.fs.read_to_str`（有 native）与 `std.net.http_get`（无 native）一样吃 `E-0101` + `E-0110`、`infy check` exit 2 = **F40**；§10.4 要求的", "**F40 轮已接通绑定面**（偏差 **D-61**）：`import \"std/<pkg>\"` 产生文件内别名，`std` 根可见；native + 调用形态的 23 项在 `infy check` 做参数/返回类型检查，`std.fs.read_to_str` exit 0。散文/类型/对象行与无 native 行显式拒绝；`std.net` 三条现在各报 **`E-0202`**（D-50(b)）。阶段 [8] 的调用发射仍未实现 = **F72**；§10.4 要求的", 1),
    ("docs/status.md", "619 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 619；", "622 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 622；**F40 轮实测** = 619 + 3：`cli` 55 → **57**、`stdlib` 4 → **5**；", 1),
    ("docs/status.md", "`base64` 7 · `stdlib` 4 · `diag` 2 = **619**（逐模块相加：79+58+41+**55**+**40**+**34**+27+**37**+24+**40**+22+22+**24**+15+23+12+19+9+**15**+7+4+2+**10**，与 `-- --list` 的 619 行一致；末档 **10** = `fmtstr`，F15 轮新建）。", "`base64` 7 · `stdlib` **5** · `diag` 2 = **622**（逐模块相加：79+58+41+**57**+**40**+**34**+27+**37**+24+**40**+22+22+**24**+15+23+12+19+9+**15**+7+5+2+**10**，与 `-- --list` 的 622 行一致；F40 轮 +3 = `cli` 两条 + `stdlib` 一条）。", 1),
    ("docs/spec-deviations.md", "本轮**不做**。实测拒绝形态：`import \"std/net\" as net;` 之后 `net.http_get(…)` ⇒ `E-0101 未声明的标识符 'net'`\n   + `E-0110 类型 <invalid> 没有方法 'http_get'`；换全限定 `std.net.http_get(…)` 同样是 `E-0101`（`未声明的标识符 'std'`）\n   + `E-0110`；`infy check` **exit 2**。", "本轮**不做**。**F40 后实测拒绝形态**：`import \"std/net\" as net;` 之后三条 net 调用各一条\n   **`E-0202`**，理由为「§10 该行没有运行时入口」；同模块 `fs.read_to_str(…)`/`fs.exists(…)` 零诊断。\n   `infy check` 仍 **exit 2**。修前的 `E-0101 + E-0110` 是导入不绑定的假账，已由 F40 修正。", 1),
    ("docs/spec-deviations.md", "   **必须一并记下的**：这条拒绝**理由目前是错的** —— 它不是\"net 未实现\"，而是\"任何 `import \\\"std/*\\\"` 都不产生绑定\"，\n   连有 native 入口的 `std.fs.read_to_str` 也吃同一对码（`stdlib::std_packages()` / `all_symbol_paths()` 全仓零调用点）。\n   ⇒ 拆出去登记 **F40**；`stdlib.rs` 模块头那句\"STD 表驱动 name resolution / `infy doc` / codegen\"在 F40 修掉之前是**假声称**，\n   本轮先把该注释改成\"表尚未接进解析\"（见锁点段）。", "   **F40 已修正拒绝理由**：导入现在产生文件内包别名，native + 调用形态的行进入阶段 [4]；net 的拒绝\n   只剩真正的「没有运行时入口」。std 调用在阶段 [8] 的发射仍未实现，另登记 **F72**（见 D-61）。", 1),
    ("docs/spec-deviations.md", "`cli::tests::a_std_package_call_is_refused_and_never_faked`（`net`/`fs` 两条调用的码集\n恰为 `[\"E-0101\",\"E-0110\",\"E-0101\",\"E-0110\"]` 且 exit 2 —— 修 F40 时必须连同 (b) 一起改这条期望，不许只放宽）", "`cli::tests::a_std_package_call_is_refused_and_never_faked`（net 三条码集恰为 `[\"E-0202\",\"E-0202\",\"E-0202\"]`、同模块 fs 两条零诊断且 exit 2，D-61/F40）", 1),
    ("docs/BACKLOG.md", "- [ ] F40 **任何", "- [x] F40 **任何", 1),
    ("docs/BACKLOG.md", "      改动时把 `cli::tests::a_std_package_call_is_refused_and_never_faked` 的期望码集与 D-50(b) **一起**改掉，不许只放宽测试。", "      改动时把 `cli::tests::a_std_package_call_is_refused_and_never_faked` 的期望码集与 D-50(b) **一起**改掉，不许只放宽测试。\n      **cron-46 验收**：四条锁点全绿，release 命令级复验通过；net 三条各 `E-0202`，fs 合法调用 exit 0；偏差 **D-61**。阶段 [8] 未发射，新登记 **F72**。", 1),
    ("docs/BACKLOG.md", "- [ ] F41 **`dyn` 上转", F72 + "- [ ] F41 **`dyn` 上转", 1),
    ("docs/status.md", "**措辞红线（本轮加一条）**：不许说\"字面量的范围检查已覆盖所有上下文\"", F40_STATUS + "**措辞红线（本轮加一条）**：不许说\"字面量的范围检查已覆盖所有上下文\"", 1),
    ("docs/spec-deviations.md", "## D-51 F5 的四处规范没写或自相矛盾", D61 + "## D-51 F5 的四处规范没写或自相矛盾", 1),
    ("docs/BACKLOG.md", "## 2. 当前指针\n", "## 2. 当前指针\n" + POINTER, 1),
]


def main():
    apply = "--apply" in sys.argv[1:]
    cache, lines, fails = {}, [], 0
    for rel, _, _, _ in RULES:
        if rel not in cache:
            cache[rel] = (ROOT / rel).read_bytes()
    for rel, block in [
        ("docs/status.md", F40_STATUS),
        ("docs/spec-deviations.md", D61),
        ("docs/BACKLOG.md", F72),
        ("docs/BACKLOG.md", POINTER),
    ]:
        bb = block.encode("utf-8")
        n = cache[rel].count(bb)
        if n > 1:
            cache[rel] = cache[rel].replace(bb * 2, bb)
            lines.append("DEDUP %s（%d → 1）" % (rel, n))
    for rel, old, new, expected in RULES:
        ob, nb = old.encode("utf-8"), new.encode("utf-8")
        data = cache[rel]
        hits = data.count(ob)
        if nb in data and (new.startswith(old) or new.endswith(old)):
            verdict = "ALREADY"
        elif hits == 0 and data.count(nb) >= 1:
            verdict = "ALREADY"
        elif hits == expected:
            verdict = "HIT"
            cache[rel] = data.replace(ob, nb)
        else:
            verdict = "MISS(%d)" % hits
            fails += 1
        lines.append("%s %s  «%s»" % (verdict, rel, old[:64]))
    if apply:
        for rel, data in cache.items():
            p = ROOT / rel
            before = p.read_bytes()
            if before == data:
                lines.append("SKIP %s（无字节变化）" % rel)
                continue
            cb, ca = before.count(b"\r\n"), data.count(b"\r\n")
            if cb != ca:
                lines.append("FAIL %s CRLF %d -> %d" % (rel, cb, ca))
                fails += 1
                continue
            p.write_bytes(data)
            lines.append("WROTE %s（%d -> %d 字节，CRLF %d 未变）" % (rel, len(before), len(data), ca))
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    body = "\n".join(lines)
    with open(LOG, "a", encoding="utf-8", newline="\n") as f:
        f.write("%s %s rules=%d fails=%d\n%s\n" % (stamp, "APPLY" if apply else "DRYRUN", len(RULES), fails, body))
    print(("APPLY" if apply else "DRYRUN") + " rules=%d fails=%d" % (len(RULES), fails))
    print(body)
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
