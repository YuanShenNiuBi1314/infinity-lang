#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Sync F65 delivery documentation; dry-run by default."""
import datetime
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "sync-doc-numbers-f65.log"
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
        context = repr(text[max(0, at - 40):at + len(old) + 40]) if at >= 0 else "anchor prefix absent"
        raise RuntimeError(f"{label}: anchor count={count}; context={context}")
    return text.replace(old, new, 1)


def main():
    apply = "--apply" in sys.argv[1:]
    raw = {name: path.read_bytes() for name, path in FILES.items()}
    texts = {name: data.decode("utf-8") for name, data in raw.items()}
    before = dict(texts)
    done = (
        "**F65 已于 2026-11-29（cron-66）按验收②完成**" in texts["deviations"]
        and "| cron-66 |" in texts["runlog"]
        and "> **cron-66 轮收尾" in texts["backlog"]
    )
    if done:
        lines = ["NOOP F65 documentation already synchronized"]
    else:
        texts["backlog"] = replace_once(
            texts["backlog"],
            "- [ ] F65 **§10.11 的 `write_fmt` 与 `fmt_dynamic` 一个落点都没有，而 `E-0181` 的 help 正指向 `fmt_dynamic`**",
            "- [x] F65 **§10.11 的动态格式化缺口已显式记录，`E-0181` 不再推荐不存在的 `fmt_dynamic`**",
            "F65 checkbox",
        )
        texts["backlog"] = replace_once(
            texts["backlog"],
            "      的 `E-0181` 一支（它只断言诊断存在，不断言 help 可执行）。\n",
            "      的 `E-0181` 一支（它只断言诊断存在，不断言 help 可执行）。\n"
            "      **F65 已于 2026-11-29（cron-66）按验收②完成**：保留 `write_fmt` 的显式 `E-0202` 拒绝，"
            "把 `E-0181` 的 note/help 改为只推荐字符串字面量格式串，并在偏差 **D-75** 明确记录本实现没有动态格式串入口。"
            "实测 **698 → 700 passed / 0 failed**（`codes` 9→10、`sema` 75→76）、release CLI **5/5 PASS**、2 处变异全部证红并恢复。\n",
            "F65 evidence",
        )
        pointer = (
            "> **cron-66 轮收尾（2026-11-29）：F65 勾 `[x]`，下一任务 F66；F72/F73/F74 仍未修**。\n"
            "> F65 采用验收②：`write_fmt` 仍在阶段 [4] 以 `E-0202` 明确拒绝并注明无运行时入口；`E-0181` 不再推荐不存在的 `fmt_dynamic`，只建议字符串字面量格式串。偏差 **D-75** 已登记。\n"
            "> **698 → 700 passed / 0 failed**（`codes` 9→10、`sema` 75→76）、check **exit 0 / 0 warning**（test target 2 条既有 warning）；release CLI **5/5 PASS**、2 处变异全部证红并恢复。实现与本段同一提交；推送结果以日志 VERIFY 行和独立 `gh api` 回查为准，未预填。\n\n"
        )
        if "> **cron-66 轮收尾" not in texts["backlog"]:
            texts["backlog"] = replace_once(texts["backlog"], "> **cron-65 轮收尾", pointer + "> **cron-65 轮收尾", "current pointer")

        texts["status"] = replace_once(
            texts["status"],
            "test result: ok. 698 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F62 轮",
            "test result: ok. 700 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F65 轮 698 → 700**（`codes` 9→**10**、`sema` 75→**76** = 动态格式化缺口显式化）；**F62 轮",
            "status total",
        )
        texts["status"] = replace_once(
            texts["status"],
            "698 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 698；**F62 轮实测**",
            "700 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 700；**F65 轮实测** = 698 + 2：`codes` 9→**10**、`sema` 75→**76**；**F62 轮实测**",
            "status module total",
        )
        texts["status"] = replace_once(
            texts["status"],
            "`sema` **75**（**F62 轮 +4**",
            "`sema` **76**（**F65 轮 +1** = 非常量格式串诊断不再推荐未实现的 `fmt_dynamic`；**F62 轮 +4**",
            "status sema",
        )
        texts["status"] = replace_once(texts["status"], "`codes` 9 ·\n`fmtstr` **10**（**F15 轮新建**", "`codes` **10**（**F65 轮 +1** = `E-0181` help 不宣传未实现 API） ·\n`fmtstr` **10**（**F15 轮新建**", "status codes")
        texts["status"] = replace_once(
            texts["status"],
            "= **698**（逐模块相加：79+59+43+**67**+**46**+**40**+27+**40**+24+**75**+25+22+**24**+15+31+12+19+9+**17**+7+5+2+**10**，与 `-- --list` 的 698 行一致；F62 轮",
            "= **700**（逐模块相加：79+59+43+**67**+**46**+**40**+27+**40**+24+**76**+25+22+**24**+15+31+12+19+**10**+**17**+7+5+2+**10**，与 `-- --list` 的 700 行一致；F65 轮 +2 = `codes` 一条 + `sema` 一条；F62 轮",
            "status sum",
        )
        if "## F65 轮（2026-11-29，cron-66）" not in texts["status"]:
            texts["status"] += (
                "\n\n## F65 轮（2026-11-29，cron-66）：动态格式化缺口显式化\n\n"
                "F65 采用验收②：不新增运行时动态格式解析器。`std.fmt.write_fmt` 仍是 `native: None` 且签名不是可猜的普通函数签名，阶段 [4] 以 `E-0202` 明确拒绝，note 写明该行没有运行时入口。`E-0181` 的码表 help 与 sema note/help 不再推荐不存在的 `fmt_dynamic`，只建议改用字符串字面量格式串；偏差 **D-75** 记录这一未实现面。\n\n"
                "实测：**698 → 700 passed / 0 failed**（`codes` 9→**10**、`sema` 75→**76**）；`cargo check --offline --lib -j 1` exit 0、0 warning，test target 2 条既有 snake_case warning；release build exit 0。release CLI **5 passed / 0 failed**：字面量 `fmt(...)`/`fmt!(...)` check/build 均 0 且生成 C 含 `infy_fmt_run`，非常量两种拼法 check/build 均 exit 2 且恰一条 `E-0181`、帮助文本不含 `fmt_dynamic`，`write_fmt` check/build 均 exit 2 且恰一条 `E-0202`、注明无运行时入口。2 处变异全部证红，按字节 + SHA-256 + CRLF 恢复后控制全绿。实现与本轮文档同一提交。\n"
            )

        texts["coverage"] = replace_once(
            texts["coverage"],
            "`693 passed; 0 failed; 0 ignored`（**F61 轮 +4**",
            "`700 passed; 0 failed; 0 ignored`（**F65 轮 +2** = `codes` 9→**10**、`sema` 75→**76**：动态格式化缺口显式化；**F62 轮 +5** = `sema` 71→**75**、`codegen` 45→**46**；**F61 轮 +4**",
            "coverage total",
        )
        texts["coverage"] = replace_once(
            texts["coverage"],
            "`cargo test --offline --lib` 的 **698** 项按模块分布（**F62 轮实测**",
            "`cargo test --offline --lib` 的 **700** 项按模块分布（**F65 轮实测** = 698 + 2：`codes` 9→**10**、`sema` 75→**76**；**F62 轮实测**",
            "coverage module total",
        )
        texts["coverage"] = replace_once(
            texts["coverage"],
            "| `sema` | **75** | §1.1 P5 显式 return 路径；",
            "| `sema` | **76** | **F65 轮 +1** = 非常量格式串诊断不再推荐未实现的 `fmt_dynamic`；§1.1 P5 显式 return 路径；",
            "coverage sema",
        )
        texts["coverage"] = replace_once(
            texts["coverage"],
            "| `codes` | 9 | §9.1–§9.3/§9.7，规范 210 码 + F61 `E-0075` = **211** |",
            "| `codes` | **10** | **F65 轮 +1** = `E-0181` help 不宣传未实现 API；§9.1–§9.3/§9.7，规范 210 码 + F61 `E-0075` = **211** |",
            "coverage codes",
        )
        p65 = (
            "| P65 | F65 的动态格式化缺口验收：`python3 scripts/f65-e2e.py --apply` + `python3 scripts/f65-mutation-probe.py --apply` + `cargo test --offline --lib -j 1` | **700/0**（`codes` 9→**10**、`sema` 75→**76**）；release CLI **5/5 PASS** = 字面量 `fmt(...)`/`fmt!(...)` 正例、非常量两种拼法各恰一条 `E-0181` 且帮助不含 `fmt_dynamic`、`write_fmt` 各恰一条 `E-0202` 且注明无运行时入口；2 处变异全部证红，按字节 + SHA-256 + CRLF 恢复后控制全绿。裁定 **D-75** | 0 |\n"
        )
        if "| P65 |" not in texts["coverage"]:
            texts["coverage"] = replace_once(texts["coverage"], "| P42 |", p65 + "| P42 |", "P65 row")

        texts["readme"] = replace_once(
            texts["readme"],
            "目前 **698 passed / 0 failed**（**F62 轮",
            "目前 **700 passed / 0 failed**（**F65 轮 698 → 700**（`codes` 9→**10**、`sema` 75→**76** = 动态格式化缺口显式化）；**F62 轮",
            "readme total",
        )
        texts["readme"] = replace_once(
            texts["readme"],
            "🟡 **75 项独立单测**（**F62 轮 +4**",
            "🟡 **76 项独立单测**（**F65 轮 +1** = 非常量格式串诊断不再推荐未实现的 `fmt_dynamic`；**F62 轮 +4**",
            "readme sema",
        )
        texts["readme"] = replace_once(
            texts["readme"],
            "✅ 9 项测试断言规范 210 码 + F61 `E-0075` = 211",
            "✅ 10 项测试断言规范 210 码 + F61 `E-0075` = 211（F65 新增 `E-0181` help 不宣传未实现 API）",
            "readme codes",
        )
        texts["readme"] = replace_once(
            texts["readme"],
            "而 §10.11 的 `write_fmt`/`fmt_dynamic` 一个落点都没有 = **F65**",
            "而 §10.11 的 `write_fmt`/`fmt_dynamic` 仍无运行时落点 = **F65 已按验收②记录为偏差 D-75**，`E-0181` 不再推荐 `fmt_dynamic`",
            "readme std boundary",
        )

        texts["deviations"] = replace_once(
            texts["deviations"],
            "**登记（本轮不做，实测成立）**：**F65** = §10.11 的 `write_fmt` 与 `fmt_dynamic` 没有任何落点 ——\n"
            "`E-0181` 的 help 文本指向 `fmt_dynamic`，而它既不在 `stdlib.rs` 的签名表里也没有运行时入口，所以\n"
            "\"放弃编译期校验\"这条路今天只能被拒绝；**F66** = `src/btrack.rs` 的 `dump_of` 是 F58 轮留下的未使用\n"
            "helper，`cargo test --offline --lib` 档案里唯一一条告警。",
            "**F65 已于 2026-11-29（cron-66）按验收②完成**：`write_fmt` 保留显式 `E-0202` 拒绝，`E-0181` 不再推荐不存在的 `fmt_dynamic`，裁定见 **D-75**。**F66** = `src/btrack.rs` 的 `dump_of` 是 F58 轮留下的未使用 helper，`cargo test --offline --lib` 档案里唯一一条告警。",
            "D-58 F65 status",
        )
        if "## D-75 F65" not in texts["deviations"]:
            texts["deviations"] += (
                "\n\n## D-75 F65 动态格式化未实现：`E-0181` 不再推荐不存在的出路\n\n"
                "§10.11 规定非字面量格式串报 `E-0181`，并称必须改用 `fmt_dynamic` 且放弃编译期校验；但本实现没有 `Writer` 构造、动态格式解析器或 `Display` 载体路径，`std.fmt.write_fmt` 仍是 `native: None`。F65 采用任务允许的验收②：不把未实现能力暗示为已实现。\n\n"
                "* **(a) `write_fmt` 显式拒绝。** 该行保留在 std 签名表中，但 `native: None` 且 `write_fmt(w: &mut Writer, ...)` 不是可猜的普通函数签名；阶段 [4] 发 `E-0202`，note 明写该行没有运行时入口。\n"
                "* **(b) `E-0181` 只给真实建议。** 码表 help 与 sema note/help 统一为“改用字符串字面量格式串（本实现未提供动态格式串入口）”，不得再出现 `fmt_dynamic` 推荐。\n"
                "* **(c) 证据。** `cargo test --offline --lib -j 1` 为 **700 passed / 0 failed**（`codes` 9→10、`sema` 75→76）；release CLI **5/5 PASS**；2 处变异全部证红并按字节 + SHA-256 + CRLF 恢复。\n"
                "* **(d) 边界。** 本条只记录动态格式化未实现，不声称 §10.11 的 `write_fmt`/`fmt_dynamic` 可用，也不改变 `fmt(...)`/`fmt!(...)` 对字面量格式串的既有支持。\n"
            )

        stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M")
        row = (
            f"| cron-66 | {stamp} | **F65 按验收②完成，下一任务 F66；F72/F73/F74 仍未修**。锁 `prod-loop-66`；"
            "`write_fmt` 保留显式 `E-0202` 拒绝并注明无运行时入口，`E-0181` 不再推荐不存在的 `fmt_dynamic`，只建议字符串字面量格式串；补偏差 D-75。实现与本轮文档同一提交。 | "
            "`cargo check/test --offline --lib -j 1`；`cargo build --offline --release -j 1`；`python3 scripts/f65-e2e.py --apply`；`python3 scripts/f65-mutation-probe.py --apply`；`python3 scripts/check-doc-numbers.py` | "
            "基线 **698/0 → 700 passed / 0 failed**（`codes` 9→**10**、`sema` 75→**76**）；check **exit 0 / 0 warning**（test target 2 条既有 warning）；release build **exit 0**；CLI **5/5 PASS**；2 处变异全部 **exit 101 / 指定测试 FAILED**，按字节 + SHA-256 + CRLF 复原后 control **exit 0**；文档数字门禁结果以命令输出为准。 | "
            "推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填；下一任务 **F66**。 |\n"
        )
        if "| cron-66 |" not in texts["runlog"]:
            newline = "\r\n" if b"\r\n" in raw["runlog"] else "\n"
            texts["runlog"] = texts["runlog"].rstrip("\r\n") + newline + row.replace("\n", newline)
        lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} sync-doc-numbers-f65"]
        lines += [f"{'CHANGE' if texts[name] != before[name] else 'SAME'} {path.relative_to(ROOT)}" for name, path in FILES.items()]

    if apply:
        for name, path in FILES.items():
            if texts[name] != before[name]:
                newline = "\r\n" if b"\r\n" in raw[name] else "\n"
                data = texts[name].replace("\r\n", "\n").replace("\n", newline).encode("utf-8")
                path.write_bytes(data)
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
