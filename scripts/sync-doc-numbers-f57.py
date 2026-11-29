#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Sync F57 delivery documentation; dry-run by default."""
import datetime
import io
import os
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "sync-doc-numbers-f57.log"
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


def replace_count(text, old, new, count, label):
    actual = text.count(old)
    if actual != count:
        raise RuntimeError(f"{label}: anchor count={actual}, expected {count}")
    return text.replace(old, new)


def main():
    apply = "--apply" in sys.argv[1:]
    raw = {name: path.read_bytes() for name, path in FILES.items()}
    texts = {name: data.decode("utf-8") for name, data in raw.items()}
    before = dict(texts)

    if "## F57 轮（2026-11-29，cron-61）" in texts["status"] and "| cron-61 |" in texts["runlog"] and "**F57 已于 2026-11-29（cron-61）修复**" in texts["deviations"]:
        lines = ["NOOP F57 documentation already synchronized"]
    else:
        texts["backlog"] = replace_once(
            texts["backlog"],
            "- [ ] F57 **宽度小于 64 的移位没有 codegen 入口**",
            "- [x] F57 **宽度小于 64 的移位已有宽度特定 codegen 入口**",
            "F57 checkbox",
        )
        texts["backlog"] = replace_once(
            texts["backlog"],
            "      留到 [8]。",
            "      留到 [8]。\n      实测 **680 passed / 0 failed**（`codegen` +2），release e2e **19/19**（17 个窄位/64 位正例与 2 个不支持类型负例）、3 处变异全部证红且 control 全绿；8/16/32 位均发射真实 C 类型与 `infy_shl_uN`/`infy_shr_uN`/`infy_shr_iN`，移位量达到宽度时运行时 `R-0007`。C 四链 rt **32426/0**、IFBC **180/180 ×2**、cmp 相同；tour 产物 **205951**（宿主镜像 204800 + blob 1087 + trailer 64），build-id 未变。实现提交见 RUNLOG cron-61 做账行。",
            "F57 evidence",
        )
        pointer = """> **cron-61 轮收尾（2026-11-29）：F57 勾 `[x]`，下一任务 F59；F72/F73/F74 仍未修**。
> 8/16/32 位左移与有符号/无符号右移均接入宽度特定运行时入口，越界仍是运行时 `R-0007`；有符号右移用无符号视图显式符号扩展，不依赖 C 的实现定义行为。128 位与 bool 移位仍显式拒绝。
> 基线 **677/1（F50 夹具残留，单测复跑通过）→ 680/0**、check **exit 0 / 3 条既有 warning**；release e2e **19/19 PASS**、3 处变异证红并复原、control 全绿；tour 七连全 0，C11 **12512** / 产物 **205951** / build-id 未变 / 节点表 7/8/9/10/16/20；C 四链 rt **32426/0**、IFBC **180/180 ×2**、cmp 相同；conformance **85 = 79/0/6，exit 1**。实现提交见 RUNLOG cron-61 做账行。
> 下一任务为 F59。推送结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填。

"""
        if "cron-61 轮收尾" not in texts["backlog"]:
            texts["backlog"] = replace_once(texts["backlog"], "> **cron-60 轮收尾", pointer + "> **cron-60 轮收尾", "current pointer")

        texts["status"] = replace_once(
            texts["status"],
            "test result: ok. 678 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F56 轮",
            "test result: ok. 680 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F57 轮 678 → 680**（`codegen` 43→**45** = 宽度特定移位入口与不支持类型拒绝）；**F56 轮",
            "status total",
        )
        texts["status"] = replace_once(
            texts["status"],
            "`codegen` **43**（**F56 轮",
            "`codegen` **45**（**F57 轮 +2** = 8/16/32/64 位有符号/无符号移位发射与 128 位/bool 拒绝；**F56 轮",
            "status codegen",
        )
        texts["status"] = replace_once(
            texts["status"],
            "= **678**（逐模块相加：79+59+43+**67**+**43**+**34**+27+**40**+24+**67**+22+22+**24**+15+31+12+19+9+**17**+7+5+2+**10**，与 `-- --list` 的 678 行一致；F56 轮",
            "= **680**（逐模块相加：79+59+43+**67**+**45**+**34**+27+**40**+24+**67**+22+22+**24**+15+31+12+19+9+**17**+7+5+2+**10**，与 `-- --list` 的 680 行一致；F57 轮 +2 = `codegen` 两条；F56 轮",
            "status sum",
        )
        texts["status"] = replace_once(texts["status"], "artifact ok — 205001 byte(s) 写到 examples/tour/.infy-build/x86_64-pc-windows-gnu/ci.exe（§7.4：宿主镜像 203850", "artifact ok — 205951 byte(s) 写到 examples/tour/.infy-build/x86_64-pc-windows-gnu/ci.exe（§7.4：宿主镜像 204800", "status artifact")
        texts["status"] = replace_once(texts["status"], "artifact ok — 205001 byte(s) 写到 %TEMP%\\infy-run-<pid>-<n>\\ci.exe", "artifact ok — 205951 byte(s) 写到 %TEMP%\\infy-run-<pid>-<n>\\ci.exe", "status run artifact")
        texts["status"] = replace_once(texts["status"], "两个独立构建目录产物字节相同（205001 字节）", "两个独立构建目录产物字节相同（205951 字节）", "status reproducible")
        texts["status"] = replace_once(texts["status"], "32398 assertions, 0 failures", "32426 assertions, 0 failures", "status rt command")
        texts["status"] = replace_once(texts["status"], "**当前口径 32398 断言 / 0 失败（F48 轮", "**当前口径 32426 断言 / 0 失败（F57 轮 +28 = 窄位宽移位边界与有符号右移；F48 轮", "status rt current")
        texts["status"] = replace_once(texts["status"], "**F17 轮 → 204548、F18 轮 → 205060、F48 轮 → 205001**", "**F17 轮 → 204548、F18 轮 → 205060、F48 轮 → 205001、F57 轮 → 205951**", "status artifact history")
        if "## F57 轮（2026-11-29，cron-61）" not in texts["status"]:
            texts["status"] += """

## F57 轮（2026-11-29，cron-61）：窄位宽移位接入运行时入口

`runtime/infy_rt.h`/`runtime/infy_rt.c` 为 8/16/32 位补齐左移、无符号右移与有符号右移入口；
`src/codegen.rs` 按左操作数宽度发射真实 C 类型和函数名。移位前先转 `uint64_t` 运算再截回目标宽度，
避免 C 整型提升改变结果；有符号右移使用无符号视图和显式符号扩展，负值不依赖 C 的实现定义行为。
`n >= width` 仍走运行时 `R-0007`，没有改成编译期范围错误或 no-op。128 位与 bool 移位在阶段 [8]
显式拒绝；同类型 128 位反例确认走到目标 codegen 拒绝臂。

实测：开工 **677 passed / 1 failed**（F50 嵌套路径夹具残留，单测复跑 1 passed），收尾
**680 passed / 0 failed**（`codegen` 43→**45**）；`cargo check --offline --lib -j 1` exit 0，
3 条既有 warning 未变；release e2e **19/19 PASS**（17 正例、2 负例）；3 处变异全部证红，
按字节 + SHA-256 + CRLF 复原后 3 条 control 全绿。tour 七连全 exit 0，C11 **12512**、
产物 **205951**（宿主镜像 204800 + blob 1087 + trailer 64）、build-id
`d7c4408e84614ac24fe0475c31e1af24c9ab27c2790c605d9e371b4fac370015` 未变、
节点表 7/8/9/10/16/20；C 四链 rt **32426/0**、IFBC **180/180 ×2**、cmp 相同；
conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。实现提交见 RUNLOG cron-61 做账行。
"""

        texts["coverage"] = replace_once(texts["coverage"], "`672 passed; 0 failed; 0 ignored`（**F55 轮", "`680 passed; 0 failed; 0 ignored`（**F57 轮 +2** = `codegen` 43→**45**：宽度特定移位入口与不支持类型拒绝；**F56 轮 +6** = `sema` 63→**67**、`codegen` 41→**43**；**F55 轮", "coverage total")
        texts["coverage"] = replace_once(texts["coverage"], "`cargo test --offline --lib` 的 **678** 项按模块分布（**F56 轮实测**", "`cargo test --offline --lib` 的 **680** 项按模块分布（**F57 轮实测** = 678 + 2：`codegen` 43 → **45**；**F56 轮实测**", "coverage module total")
        texts["coverage"] = replace_once(texts["coverage"], "| `codegen` | **43** | **F55 轮", "| `codegen` | **45** | **F57 轮 +2** = 宽度特定移位入口与 128 位/bool 拒绝；**F55 轮", "coverage codegen")
        texts["coverage"] = replace_once(texts["coverage"], "artifact ok — 205001 byte(s) 写到 …\\ci.exe（§7.4：宿主镜像 203850", "artifact ok — 205951 byte(s) 写到 …\\ci.exe（§7.4：宿主镜像 204800", "coverage artifact")
        texts["coverage"] = replace_once(texts["coverage"], "两个独立构建目录产物字节相同（205001 字节）", "两个独立构建目录产物字节相同（205951 字节）", "coverage reproducible")
        texts["coverage"] = replace_once(texts["coverage"], "`32398 assertions, 0 failures`，0 error / 0 warning（**F12 轮", "`32426 assertions, 0 failures`，0 error / 0 warning（**F57 轮 32398 → 32426** = 窄位宽移位边界与有符号右移；**F12 轮", "coverage rt")
        p57 = "| P57 | `python3 scripts/f57-e2e.py --apply` + `python3 scripts/f57-mutation-probe.py --apply` + `cargo test --offline --lib -j 1` + tour 七连 + C 四链 | **680/0**（`codegen` 43→**45**）；release e2e **19/19**（17 正例 check/build 均 0 且 C 类型/助手函数名正确；u128/i128/bool 负例显式拒绝）；3 处变异分别因助手函数名写死 64 位、宽度守卫失效、有符号右移变逻辑右移而红，按字节 + SHA-256 + CRLF 复原后 3 条 control 全绿。tour 七连全 0，C11 **12512**、产物 **205951**（宿主镜像 204800 + blob 1087 + trailer 64）、build-id 未变、节点表 7/8/9/10/16/20；C 四链 rt **32426/0**、IFBC **180/180 ×2**、cmp 相同；conformance **85 = 79/0/6，exit 1** | 0 |\n"
        if "| P57 |" not in texts["coverage"]:
            texts["coverage"] = replace_once(texts["coverage"], "| P42 |", p57 + "| P42 |", "P57 row")

        texts["readme"] = replace_once(texts["readme"], "产 205001 字节（F48 轮", "产 205951 字节（F57 轮又改 `infy_rt.c`：镜像 +950；F48 轮", "readme artifact")
        texts["readme"] = replace_count(texts["readme"], "32398 assertions / 0 failures", "32426 assertions / 0 failures", 2, "readme rt")
        texts["readme"] = replace_once(texts["readme"], "**F12 轮 32340 → 32353、F17 轮 32353 → 32382、F18 轮 32382 → 32387、F48 轮 32387 → 32398**", "**F12 轮 32340 → 32353、F17 轮 32353 → 32382、F18 轮 32382 → 32387、F48 轮 32387 → 32398、F57 轮 32398 → 32426**", "readme rt history")
        texts["readme"] = replace_once(texts["readme"], "目前 **672 passed / 0 failed**（**F55 轮", "目前 **680 passed / 0 failed**（**F57 轮 678 → 680**：`codegen` 43 → **45** = 宽度特定移位入口与不支持类型拒绝；**F56 轮 672 → 678**：`sema` 63 → **67**、`codegen` 41 → **43**；**F55 轮", "readme total")
        texts["readme"] = replace_once(texts["readme"], "128 位算术与字面量、窄位宽移位、", "128 位算术/字面量与位移、", "readme unsupported shifts")

        if "**F57 已于 2026-11-29（cron-61）修复**" not in texts["deviations"]:
            old = """**F57** = 宽度小于 64 的移位没有 codegen 入口（`x << 40`，`x: u8` = build 6，消息自己点名缺
`R-0007` 检查入口），而 §4.12 承诺的是运行时事件。"""
            new = """**F57 已于 2026-11-29（cron-61）修复**：8/16/32 位左移、无符号右移与有符号右移均有宽度特定
运行时入口，`n >= width` 仍报运行时 `R-0007`；有符号右移显式符号扩展，不依赖 C 的实现定义行为。
实测 680/0、release e2e 19/19、3 处变异证红且 control 全绿。128 位与 bool 移位仍在阶段 [8]
显式拒绝，未把它们假成功发射。"""
            texts["deviations"] = replace_once(texts["deviations"], old, new, "D-55 F57 status")

        stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M")
        row = f"| cron-61 | {stamp} | **F57 完成，下一任务 F59；F72/F73/F74 仍未修**。锁 `prod-loop-61`；8/16/32 位移位接入宽度特定运行时入口，有符号右移显式符号扩展，越界仍为运行时 `R-0007`；128 位/bool 仍显式拒绝。实现提交见紧随其后的 cron-61 做账行。 | `cargo check/test --offline --lib -j 1`；`cargo build --offline --release -j 1`；`python3 scripts/f57-e2e.py --apply`；`python3 scripts/f57-mutation-probe.py --apply`；tour 七连；C 四链；`target/release/infy.exe conformance --report`；`python3 scripts/check-doc-numbers.py` | 开工 check **exit 0 / 3 warnings**、test **677 passed / 1 failed**（F50 嵌套夹具残留，单测复跑 1 passed）；收尾 check **exit 0 / 3 条既有 warning**、test **680 passed / 0 failed**（`codegen` 43→**45**）；release build **exit 0**；e2e **19/19 PASS**（17 正例、2 负例）；3 处变异分别 **exit 101/1/1** 证红，字节 + SHA-256 + CRLF 复原后 3 条 control 全绿；tour 七连全 **0**，C11 **12512**、产物 **205951**（宿主镜像 204800 + blob 1087 + trailer 64）、build-id `d7c4408e84614ac24fe0475c31e1af24c9ab27c2790c605d9e371b4fac370015`、节点表 7/8/9/10/16/20；C 四链 rt **32426/0**、IFBC **180/180 ×2**、cmp 相同；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。 | 推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填；下一任务 **F59**。 |\n"
        if "| cron-61 |" not in texts["runlog"]:
            newline = "\r\n" if b"\r\n" in raw["runlog"] else "\n"
            texts["runlog"] = texts["runlog"].rstrip("\r\n") + newline + row.replace("\n", newline)
        lines = [f"{stamp} {'APPLY' if apply else 'DRYRUN'} sync-doc-numbers-f57"]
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
