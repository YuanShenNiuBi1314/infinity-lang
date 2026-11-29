#!/usr/bin/env python3
import argparse
import datetime
from pathlib import Path
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "f62-docs.log"
DOCS = [
    "README.md",
    "docs/BACKLOG.md",
    "docs/RUNLOG.md",
    "docs/status.md",
    "docs/coverage.md",
    "docs/spec-deviations.md",
]


def replacements():
    return {
        "README.md": [
            (
                "**71 项独立单测**（**F61 轮 +4** =",
                "**75 项独立单测**（**F62 轮 +4** = 用户枚举构造器 ADT 定型、载荷类型/范围、数量/具名实参与未知路径；**F61 轮 +4** =",
            ),
            (
                "`cargo test --offline --lib` 目前 **693 passed / 0 failed**（**F61 轮 689 → 693**",
                "`cargo test --offline --lib` 目前 **698 passed / 0 failed**（**F62 轮 693 → 698**（`sema` 67→**75**、`codegen` 45→**46** = 用户枚举构造器全链与联合初始化）；**F61 轮 689 → 693**",
            ),
        ],
        "docs/BACKLOG.md": [
            ("- [ ] F62 **带载荷的用户枚举变体无法构造", "- [x] F62 **带载荷的用户枚举变体无法构造"),
            (
                "      `E-0110` 而不是静默接受。做完这一条才能写\"用户枚举的构造与解构已打通\"。\n\n- [x] F63",
                "      `E-0110` 而不是静默接受。做完这一条才能写\"用户枚举的构造与解构已打通\"。\n"
                "      **F62 轮（cron-65）交付**：`check_call` 先按完整 owner 分派用户枚举构造器，返回 `Ty::Adt(owner)`；载荷按声明类型检查并贯通字面量范围，数量/具名实参显式拒绝，未知 owner/variant 为 `E-0101` 且不回退同名裸函数。HIR 复用既有 tag+payload 布局，阶段 [8] 发 `.tag` 与 `.v.Y.a0` 联合初始化。实测 **693 → 698 passed / 0 failed**（`sema` 71→**75**、`codegen` 45→**46**）、release CLI **13/13**（真实链节点 check/build/run 全 0）、9 处变异全部证红并逐字节恢复；tour 七连、C 四链通过，conformance **85 = 79/0/6，exit 1**。两路独立审查子代理 403，未声称审查完成。裁定 **D-74**；实现与本段同一提交（HEAD）。\n\n- [x] F63",
            ),
            (
                "> **cron-64 轮收尾（2026-11-29）：F61 勾 `[x]`，下一任务 F62；F72/F73/F74 仍未修**。",
                "> **cron-65 轮收尾（2026-11-29）：F62 勾 `[x]`，下一任务 F65；F72/F73/F74 仍未修**。\n"
                "> 用户枚举带载荷构造器在阶段 [4] 定为 ADT，阶段 [7] 复用 tag+payload，阶段 [8] 发联合初始化，真实链节点 match/run 成功。\n"
                "> **693 → 698 passed / 0 failed**（`sema` 71→75、`codegen` 45→46）、check **exit 0 / 0 warning**（test target 2 条既有 warning）；release CLI **13/13**、9 处变异全部证红并恢复。tour 七连与 C 四链通过；conformance **85 = 79/0/6，exit 1**。两路独立审查子代理 403，未声称审查完成。\n"
                "> 实现与本段同一提交；推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以日志 VERIFY 行和独立 `gh api` 回查为准，未预填。\n\n"
                "> **cron-64 轮收尾（2026-11-29）：F61 勾 `[x]`，下一任务 F62；F72/F73/F74 仍未修**。",
            ),
        ],
        "docs/RUNLOG.md": [
            (
                "| cron-64 | 2026-11-29 | **F61 完成，下一任务 F62；F72/F73/F74 仍未修**。",
                "| cron-64 | 2026-11-29 | **F61 完成，下一任务 F62；F72/F73/F74 仍未修**。",
            )
        ],
        "docs/status.md": [
            (
                "test result: ok. 693 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F61 轮 689 → 693**（`sema` 67→**71** = 五类模式不匹配、失败绑定恢复、`@` 子模式与枚举具名变体字段）；",
                "test result: ok. 698 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F62 轮 693 → 698**（`sema` 71→**75**、`codegen` 45→**46** = 用户枚举构造器全链与联合初始化）；**F61 轮 689 → 693**（`sema` 67→**71** = 五类模式不匹配、失败绑定恢复、`@` 子模式与枚举具名变体字段）；",
            ),
            (
                "693 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 693；**F61 轮实测**",
                "698 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 698；**F62 轮实测** = 693 + 5：`sema` 71→**75**、`codegen` 45→**46**；**F61 轮实测**",
            ),
            (
                "`codegen` **45**（**F57 轮 +2**",
                "`codegen` **46**（**F62 轮 +1** = 用户枚举构造器 tag 与 union payload 发射、数量/具名实参守门；**F57 轮 +2**",
            ),
            (
                "`sema` **71**（**F61 轮 +4**",
                "`sema` **75**（**F62 轮 +4** = 用户枚举构造器 ADT 定型、载荷类型/范围、数量/具名实参与未知路径；**F61 轮 +4**",
            ),
            (
                "= **693**（逐模块相加：79+59+43+**67**+**45**+**40**+27+**40**+24+**71**+25+22+**24**+15+31+12+19+9+**17**+7+5+2+**10**，与 `-- --list` 的 693 行一致；F61 轮 +4 = `sema` 四条；",
                "= **698**（逐模块相加：79+59+43+**67**+**46**+**40**+27+**40**+24+**75**+25+22+**24**+15+31+12+19+9+**17**+7+5+2+**10**，与 `-- --list` 的 698 行一致；F62 轮 +5 = `sema` 四条 + `codegen` 一条；F61 轮 +4 = `sema` 四条；",
            ),
        ],
        "docs/spec-deviations.md": [],
        "docs/coverage.md": [
            (
                " 的 **683** 项按模块分布（**F59 轮实测**",
                " 的 **698** 项按模块分布（**F62 轮实测** = 693 + 5：`sema` 71→**75**、`codegen` 45→**46**；**F59 轮实测**",
            ),
            ("| `sema` | **71** |", "| `sema` | **75** |"),
            (
                "**F61 轮 +4** = 五类模式不匹配精确诊断",
                "**F62 轮 +4** = 用户枚举构造器 ADT 定型、载荷类型/范围、数量/具名实参与未知 owner/variant；**F61 轮 +4** = 五类模式不匹配精确诊断",
            ),
            (
                "| `codegen` | **45** | **F57 轮 +2**",
                "| `codegen` | **46** | **F62 轮 +1** = 用户枚举构造器发射 tag 与 union payload，并拒绝数量/具名实参漂移；**F57 轮 +2**",
            ),
            (
                "| P61 | F61 的验收本体：",
                "| P62 | F62 的验收本体：`python3 scripts/f62-e2e.py --apply` + `python3 scripts/f62-mutation-probe.py --apply` + `cargo test --offline --lib -j 1` | **698/0**（`sema` 71→**75**、`codegen` 45→**46**）；release CLI **13/13**，真实链节点 check/build/run 全 0，生成 C 含 `.tag` 与 `.v.Y.a0`；7 类负例 check/build 均 exit 2 且恰一条目标诊断。9 处 sema/codegen 变异全部证红，按字节 + SHA-256 + CRLF 恢复后控制全绿。tour 七连全 0，C 四链 rt **32426/0**、IFBC **267/267 ×2**、cmp 相同；conformance **85 = 79/0/6，exit 1**。独立审查子代理 403 无结论。裁定 **D-74** | 0 |\n"
                "| P61 | F61 的验收本体：",
            ),
        ],
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    planned = replacements()
    if "cron-65" not in (ROOT / "docs/RUNLOG.md").read_text(encoding="utf-8"):
        planned["docs/RUNLOG.md"] = []
    texts = {}
    changes = []
    for name in DOCS:
        raw = (ROOT / name).read_bytes()
        crlf = raw.count(b"\r\n")
        if crlf:
            if crlf != raw.count(b"\n"):
                raise RuntimeError(f"mixed newlines in {name}")
            text = raw.decode("utf-8").replace("\r\n", "\n")
        else:
            text = raw.decode("utf-8")
        original = text
        for old, new in planned[name]:
            if new in text:
                continue
            if text.count(old) != 1:
                raise RuntimeError(f"{name}: expected one anchor, found {text.count(old)}: {old[:80]}")
            text = text.replace(old, new, 1)
        if name == "docs/RUNLOG.md" and "| cron-65 |" not in text:
            row = (
                "| cron-65 | 2026-11-29 | **F62 完成，下一任务 F65；F72/F73/F74 仍未修**。锁 `prod-loop-65`；"
                "用户枚举带载荷构造器先按 owner 分派并定为 ADT，载荷类型/范围、数量/具名实参与未知路径均有显式判据，"
                "HIR 复用 tag+payload，codegen 发联合初始化。补偏差 D-74。 | "
                "`cargo check/test --offline --lib -j 1`；`cargo build --offline --release -j 1`；"
                "`python3 scripts/f62-e2e.py --apply`；`python3 scripts/f62-mutation-probe.py --apply`；tour 七连；C 四链；"
                "`target/release/infy.exe conformance --report`；`python3 scripts/check-doc-numbers.py` | "
                "基线 **693/0 → 698 passed / 0 failed**（`sema` 71→**75**、`codegen` 45→**46**）；check **exit 0 / 0 warning**"
                "（test target 2 条既有 warning）；release build **exit 0**；CLI **13/13 PASS**，真实链节点 check/build/run 全 0；"
                "9 处变异全部证红，字节 + SHA-256 + CRLF 恢复后控制全绿；tour 七连全 **0**，C11 **12512**、产物 **205951**、"
                "build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20；C 四链 rt **32426/0**、IFBC **267/267 ×2**、cmp 相同；"
                "conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。两路独立代码审查子代理因远端 403 未产出结论，未声称审查完成。 | "
                "推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以日志 VERIFY 行与独立 `gh api` 回查为准，未预填；下一任务 **F65**。 |\n"
            )
            if not text.endswith("\n"):
                text += "\n"
            text += row
        if name == "docs/status.md" and "## F62 轮" not in text:
            text += (
                "\n## F62 轮（2026-11-29，cron-65）：用户枚举带载荷构造器全链\n\n"
                "`Q::Y(7u32)` 不再按路径末段查裸函数 `Y`：阶段 [4] 先解析完整 owner，校验变体与位置载荷并返回 "
                "`Ty::Adt(\"Q\")`；载荷走声明类型上下文，因此无后缀字面量按 `u32` 定型，宽度不符为 `E-0110`，"
                "越界无后缀字面量为 `E-0042`。参数数量与具名实参复用 `E-0900` 显式拒绝；未知 owner/variant 为 "
                "`E-0101`，且不能回退同名裸函数。阶段 [7] 复用既有 tag+payload 布局，阶段 [8] 发 `.tag` 与 "
                "`.v.Y.a0` 联合初始化，codegen 另设数量/具名实参守门。\n\n"
                "实测：**693 → 698 passed / 0 failed**（`sema` 71→**75**、`codegen` 45→**46**）；"
                "`cargo check --offline --lib -j 1` exit 0、0 warning，test target 2 条既有 snake_case warning；"
                "release build exit 0。release CLI **13 passed / 0 failed**：6 个正例 check/build 均 0，真实链节点 "
                "`match (Q::Y(7u32))` 的 run 亦为 0，C 含 tag 与 union payload；7 个负例 check/build 均 exit 2 "
                "且诊断码精确等于目标码。9 处 sema/codegen 变异全部证红，按字节 + SHA-256 + CRLF 恢复后控制全绿。"
                "tour check/build/test/run/reproducible 全 exit 0，C11 **12512** 字节、产物 **205951** 字节、"
                "build-id `d7c4408e84614ac24fe0475c31e1af24c9ab27c2790c605d9e371b4fac370015`、节点表 "
                "7/8/9/10/16/20；C 四链 rt **32426/0**、IFBC **267/267 ×2**、cmp 相同；conformance "
                "**85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。两路独立代码审查子代理因远端 403 未产出结论；"
                "本轮只完成主会话自查，未声称独立审查通过。裁定见偏差 **D-74**。\n"
            )
        if name == "docs/spec-deviations.md" and "## D-74 " not in text:
            text += (
                "\n## D-74 F62 用户枚举构造器的实参错误复用与路径守门\n\n"
                "§4.1 规定枚举载荷按声明顺序绑定，但 §9.1 没有为“枚举构造器实参数量不符/使用具名实参”单列诊断码。"
                "本轮不新增或挪用码：数量错误与具名实参统一复用既有 `E-0900`，消息明确指向枚举构造器；当前只实现"
                "位置实参，具名构造实参显式拒绝，不按位置静默解释。载荷类型不符仍为 `E-0110`，无后缀字面量越界为 "
                "`E-0042`。未知 owner 或未知 variant 为 `E-0101`，且完整 owner 不能回退到同名裸函数。\n\n"
                "* **(a) 分派顺序。** 带 owner 的调用先查用户枚举构造器，再查既有类型/函数/导入命名空间；内建 "
                "`Some`/`None`/`Ok`/`Err` 只对裸名生效，避免 `foo::Some(...)` 被误当内建构造器。\n"
                "* **(b) 载荷。** 每个位置实参按对应声明字段类型检查，返回类型为 `Ty::Adt(owner)`；codegen 复用既有 "
                "tag+union ABI，并再次拒绝数量漂移或具名实参，防止前端判据被绕过后静默丢参。\n"
                "* **(c) 边界。** 本轮回合验收覆盖同模块 `Q::Y`；未把嵌套模块路径或具名枚举构造器扩张成已实现功能。\n"
                "* **(d) 证据。** `cargo test --offline --lib -j 1` 为 **698 passed / 0 failed**；release CLI "
                "**13 passed / 0 failed**，真实链节点 run exit 0；9 处变异全部证红并逐字节恢复。\n"
                "* **(e) 审查边界。** 两路独立代码审查子代理均因远端 403 未产出结论；本轮只完成主会话自查，未声称独立审查通过。\n"
            )
        texts[name] = (text, crlf)
        if text != original:
            changes.append(name)
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = [f"{stamp} {'APPLY' if args.apply else 'DRYRUN'} F62 docs", f"PLAN files={len(changes)} changes={','.join(changes) or 'none'}"]
    if args.apply:
        for name in changes:
            text, crlf = texts[name]
            data = text.replace("\n", "\r\n").encode("utf-8") if crlf else text.encode("utf-8")
            (ROOT / name).write_bytes(data)
            lines.append(f"WROTE {name} bytes={len(data)} crlf={data.count(bytes([13, 10]))}")
    else:
        lines.append("NO DOCUMENT BYTES CHANGED")
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a", encoding="utf-8", newline="\n") as stream:
            stream.write(f"{datetime.datetime.now():%Y-%m-%d %H:%M:%S} FAIL {type(exc).__name__}: {exc}\n")
        raise
