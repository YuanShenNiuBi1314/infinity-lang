#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F50 documentation sync. Dry-run by default; --apply preserves each file's EOL."""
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
LOG = ROOT / "logs" / "sync-doc-numbers-f50.log"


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
        "`cargo test --offline --lib` 目前 **656 passed / 0 failed**（**F49 轮 654 → 656**：",
        "`cargo test --offline --lib` 目前 **659 passed / 0 failed**（**F50 轮 656 → 659**：`cli` 64 → **67** = 嵌套相对路径在真实目标位置创建、Windows 绝对路径经 TOML 原样往返、缺参/终端路径/std 冲突零新增拒绝；**F49 轮 654 → 656**：")
    replace("coverage",
        "`656 passed; 0 failed; 0 ignored`（**F49 轮基线 656 = F47 轮 654 + 2**：",
        "`659 passed; 0 failed; 0 ignored`（**F50 轮基线 659 = F49 轮 656 + 3**：`cli` 64 → **67** = 嵌套路径真实落点与原清单路径、Windows 绝对路径 TOML 往返、终端路径/std 冲突拒绝且零新增；**F49 轮基线 656 = F47 轮 654 + 2**：")
    replace("coverage",
        "`cargo test --offline --lib` 的 **656** 项按模块分布（**F49 轮实测** = 654 + 2：",
        "`cargo test --offline --lib` 的 **659** 项按模块分布（**F50 轮实测** = 656 + 3：`cli` 64 → **67**；**F49 轮实测** = 654 + 2：")
    replace("coverage",
        "| `cli` | **64** |",
        "| `cli` | **67** |")
    replace("coverage",
        "**F45 轮 +2** = `fmt_explicit_non_infy_path_is_skipped_without_writing`、`fmt_loads_nearest_infyfmt_and_cli_width_overrides_it`，见 P45 与偏差 D-65） |",
        "**F45 轮 +2** = `fmt_explicit_non_infy_path_is_skipped_without_writing`、`fmt_loads_nearest_infyfmt_and_cli_width_overrides_it`，见 P45 与偏差 D-65；**F50 轮 +3** = 嵌套路径真实落点/清单逐字保留与重复 init 不覆盖、Windows 绝对路径 TOML 往返、缺参/终端路径/std 冲突零新增拒绝，见 P50 与偏差 D-68） |")
    p50 = "| P50 | F50 的 `infy init <path>` 验收：`cargo test --offline --lib -j 1` + `cargo build --offline --release -j 1` + `python3 scripts/f50-e2e.py --apply` + `python3 scripts/f50-mutation-probe.py --apply` + tour 七连 + C 四链 + `infy conformance --report` | 全库 **659 passed / 0 failed**（`cli` 64→**67**）；release **12/12 PASS** = 临时父目录下 `parent/child` 只在真实子位置生成清单/源文件且根目录零新增、打印位置与清单 path 逐字一致、重复 init exit 4 且字节不变、嵌套 check/build 均 0、Windows 绝对路径打印位置/TOML 往返/check 均 0、缺参与空/`.`/`..` 均 exit 1 且零新增、`std/example` exit 2 且零新增。两处变异均 **exit 101 / 指定测试 FAILED**，按字节 + SHA-256 + CRLF 复原后两条 control **exit 0**。tour 七连全 0，C11 **12512**、产物 **205001**；rt **32398/0**，IFBC **180/180 ×2** + `cmp`；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。裁定 = **D-68**；实现提交 **`" + commit + "`** | 0 |\n"
    insert_before("coverage", "P6 必须**四个 .c 一起编**", p50)

    replace("status",
        "test result: ok. 656 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F49 轮 654 → 656**（",
        "test result: ok. 659 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F50 轮 656 → 659**（`cli` 64→**67** = 嵌套路径真实落点/清单原样保留、Windows 绝对路径 TOML 往返、终端路径/std 冲突零新增拒绝）；**F49 轮 654 → 656**（")
    replace("status",
        "656 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 656；**F49 轮实测** = 654 + 2：",
        "659 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 659；**F50 轮实测** = 656 + 3：`cli` 64 → **67**；**F49 轮实测** = 654 + 2：")
    replace("status",
        "· `cli` **64**（**F45 轮 +2**",
        "· `cli` **67**（**F50 轮 +3** = 嵌套相对路径真实落点/清单逐字保留与重复 init 不覆盖、Windows 绝对路径 TOML 往返、缺参/终端路径/std 冲突零新增拒绝；**F45 轮 +2**")
    replace("status",
        "= **656**（逐模块相加：79+59+43+**64**+**40**+**34**+27+**39**+24+**53**+22+22+**24**+15+31+12+19+9+**16**+7+5+2+**10**，与 `-- --list` 的 656 行一致；F49 轮 +2",
        "= **659**（逐模块相加：79+59+43+**67**+**40**+**34**+27+**39**+24+**53**+22+22+**24**+15+31+12+19+9+**16**+7+5+2+**10**，与 `-- --list` 的 659 行一致；F50 轮 +3 = `cli` 三条；F49 轮 +2")
    replace("status",
        "F72 与既有卫生欠账未修。F49 已由 cron-55 交付，下一任务 = **F50**。",
        "F72 与既有卫生欠账未修。F50 已由 cron-56 交付，下一任务 = **F52**。")
    f50_status = """
## F50 轮（@DATE@，cron-56）：`infy init` 的创建位置与 module path 一致

根因是 `init` 只取 `path.rsplit('/')` 的 basename，再把该 basename 当作相对目录创建，完整请求路径
仅被写进清单与 stdout。现在 `init_at` 保留完整参数：相对路径按 CWD 解析，绝对路径直接使用，
`cmd/<最后目录名>` 与 `MODULE.infy.toml` 都落在同一个真实目录；清单通过既有 TOML basic-string
编码器保存原始参数，Windows 反斜杠不会破坏清单。空参数、`.`、`..` 与无末目录名的根路径在创建前
拒绝，std 冲突与重复 init 拒绝保持不变。

**实测**：开工 check exit 0、test **656/0**；收尾 check exit 0（缓存无输出）、
test **659 passed / 0 failed**（`cli` 64→**67**），release build exit 0。
`scripts/f50-e2e.py --apply` **12/12 PASS**：临时父目录只出现 `parent`，真实
`<parent>/parent/child` 同时有清单与源文件，根目录条目未变，打印位置与清单 `path = "parent/child"`
一致；重复 init exit 4 且两文件字节不变；嵌套 check/build 均 exit 0。Windows 绝对路径的打印位置、
TOML 解析往返与 check 均通过。缺参、空串、`.`、`..` 均 exit 1 且零新增，`std/example` exit 2 且零新增。
两处变异（相对路径退回 basename、绕过 TOML 转义）均 exit 101 且指定测试 FAILED，按字节 + SHA-256
+ CRLF 复原后两条 control exit 0。tour 七连全 0，C11 **12512**、产物 **205001**、build-id 与节点表未变；
C 四链全 0，rt **32398/0**，IFBC **180/180 ×2** + `cmp`；conformance
**85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。实现提交 **`@COMMIT@`**。

**边界**：D-68 将 `init` 参数同时裁定为文件系统目标与逻辑 `[module].path`，没有改变导入路径解析；
本轮不声称 §13.4 其余子命令已实现。F72 未修，下一任务 = **F52**。
""".replace("@DATE@", run_date).replace("@COMMIT@", commit)
    append("status", f50_status, "## F50 轮（")

    replace("backlog",
        "- [ ] F50 **`infy init <path>` 只取 basename，模块建在**当前目录**而它报的 module path 指向一个不存在的位置**（F9 轮实测）：",
        "- [x] F50 **`infy init <path>` 在请求的位置创建模块，并原样保留 module path**（F9 登记，cron-56 交付）：")
    acceptance = """      **cron-56 验收**：相对路径按 CWD、绝对路径直接解析，完整参数同时是创建目标与 `[module].path`；清单复用 TOML basic-string 编码器，Windows 反斜杠原样往返。临时父目录 init `parent/child` 后只出现 `parent`，真实 `<父>/<子>/MODULE.infy.toml` 与 `cmd/child/main.infy` 均存在，仓库根零新增，打印位置与清单 `path = "parent/child"` 一致；重复 init exit 4 且两文件字节不变，嵌套 check/build 均 0；Windows 绝对路径打印/TOML/check 均通过；缺参、空串、`.`、`..` 均 exit 1 且零新增，`std/example` exit 2 且零新增。库测试 **656 → 659 passed / 0 failed**（`cli` 64→67），check exit 0 / 3 条既有 warning；release build exit 0，e2e **12/12 PASS**；两处变异均 exit 101 / 指定测试 FAILED，按字节 + SHA-256 + CRLF 复原后两条 control exit 0。tour 七连全 0，C11 **12512**、产物 **205001**；C 四链全 0，rt **32398/0**，IFBC **180/180 ×2**；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。裁定 = **D-68**；实现提交 **`@COMMIT@`**。
""".replace("@COMMIT@", commit)
    insert_before("backlog", "- [ ] F52 **", acceptance)
    pointer = """> **cron-56 轮收尾（@DATE@）：F50 勾 `[x]`，下一任务 F52；F72 仍未修**。
> `infy init <path>` 保留完整路径：相对路径按 CWD 解析，绝对路径直接使用；磁盘位置、stdout 的 created 路径与清单 `[module].path` 指向同一目标，Windows 反斜杠经既有 TOML 编码器原样往返。
> 基线 **656 → 659 passed / 0 failed**（`cli` 64→67）、check **exit 0 / 3 条既有 warning**；release e2e **12/12 PASS**、两处变异证红并复原、control 全绿；tour 七连全 0，rt **32398/0**，IFBC **180/180 ×2**；conformance **85 = 79/0/6，exit 1**。
> 开工曾先误取 `prod-loop-99`，确认 RUNLOG 末行后立即释放，再取正确锁 `prod-loop-56`；没有删除他人锁。实现提交 **`@COMMIT@`**。
> 本轮不跳号；F51 已完成，下一任务为 F52。推送结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填。

""".replace("@DATE@", run_date).replace("@COMMIT@", commit)
    insert_before("backlog", "> **cron-55 轮收尾", pointer)

    d68 = """

## D-68 F50 的 `infy init` 路径语义：完整参数同时是磁盘目标与 module path

§13.4 规定 `infy init <module-path>`，却没有定义这里的 path 如何映射到磁盘，也没有说明绝对路径
是否可用。F50 采用一个同时可创建、可报告、可回读的确定语义：

* **(a) 完整参数是创建目标。** 相对路径按进程当前工作目录解析，绝对路径直接使用；不再只取
  basename，也不把嵌套目录拍平到 CWD。`MODULE.infy.toml` 与 `cmd/<末目录名>/main.infy` 建在同一目标。
* **(b) 原始参数逐字进入 `[module].path`。** 清单使用既有 TOML basic-string 编码器转义反斜杠、
  引号与控制字符；读取方必须得到与调用参数相同的字符串，而不是规范化或改写后的路径。
* **(c) 输出报告同一真实位置。** stdout 的 `created <path>` 是实际创建目录，`module path <path>`
  是原始参数；两者按语义路径解析后必须指向同一目录。Windows 上 `/` 与 `\\` 的显示差异不等于位置差异。
* **(d) 创建前拒绝无末目录名的形态。** 缺参、空串、`.`、`..` 与根路径均 exit 1 且不创建条目。
  既有 std 冲突仍为 `E-0507` / exit 2；已有清单仍为 exit 4，不覆盖清单或源文件。
* **(e) 不扩张到导入解析。** 本条只裁定 `init` 的文件系统落点与清单保存；绝对路径可用不等于
  import 搜索规则接受绝对路径，也不改变 §5.3 的包解析次序。
"""
    append("deviations", d68, "## D-68 F50")

    runlog = ("| cron-56 | @NOW@ | **F50 勾 `[x]`，下一任务 F52；F72 保留未修**。锁 `prod-loop-56`；"
              "开工曾先误取 `prod-loop-99`，确认 RUNLOG 末行后立即释放，再取正确锁。`infy init` 保留完整参数，相对路径按 CWD、绝对路径直接解析，磁盘位置/打印位置/清单 path 一致；清单复用 TOML basic-string 编码器。实现提交 `" + commit + "`。 | "
              "`cargo check --offline --lib -j 1`；`cargo test --offline --lib -j 1`；`cargo test --offline --lib -j 1 -- --list`；"
              "`cargo build --offline --release -j 1`；`python3 scripts/f50-e2e.py --apply`；`python3 scripts/f50-mutation-probe.py --apply`；tour 七连；C 四链；"
              "`target/release/infy.exe conformance --report`；`python3 scripts/sync-doc-numbers-f50.py --apply`；`python3 scripts/check-doc-numbers.py` | "
              "开工 check **exit 0 / 3 warnings**、test **656/0**；收尾 check **exit 0（缓存无输出）**、test **659 passed / 0 failed**（`cli` 64→**67**）；release build **exit 0**；e2e **12/12 PASS** = 嵌套真实落点/根零新增/清单与打印一致/重复 init 不覆盖/嵌套 check-build/Windows 绝对路径打印-TOML-check/五类拒绝。两处变异均 **exit 101 / 指定测试 FAILED**，按字节 + SHA-256 + CRLF 复原后两条 control **exit 0**。"
              "tour 七连全 **0**，C11 **12512**、产物 **205001**、build-id 与节点表未变；C 四链全 **0**，rt **32398/0**，IFBC **180/180 ×2** + cmp；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。 | "
              "① 推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填；"
              "② 回查覆盖本笔交付树的 run：步 7 应 **659/0**、步 10 rt **32398/0**；③ 下一任务 **F52**，F35 与 F72 保留未修；④ D-68 不改变 import 搜索规则。 |\n").replace("@NOW@", stamp)
    append("runlog", runlog, "| cron-56 |")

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

    backlog = texts["backlog"]
    if re.search(r"^- \[ \] F50 ", backlog, re.MULTILINE):
        print("FAIL F50 remains unchecked")
        failures += 1
    if not re.search(r"^- \[x\] F51 ", backlog, re.MULTILINE):
        print("FAIL F51 is not complete")
        failures += 1
    if not re.search(r"^- \[ \] F52 ", backlog, re.MULTILINE):
        print("FAIL F52 is not the next sequential task")
        failures += 1
    for key, marker in (("coverage", "| P50 |"), ("deviations", "## D-68 F50"),
                        ("runlog", "| cron-56 |"), ("status", "## F50 轮（")):
        count = texts[key].count(marker)
        if count != 1:
            print("FAIL %s marker %r count=%d" % (key, marker, count))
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
                tmp = path.with_name(path.name + ".f50.tmp")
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
            for _, path, tmp, _ in pending:
                try:
                    tmp.unlink()
                except FileNotFoundError:
                    pass
    print("%s total=659 cli=67 sema=53 rules=%d changed_files=%d failures=%d" %
          (mode, len(rules), changed_files, failures))
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("%s %s commit=%s total=659 cli=67 sema=53 rules=%d changed_files=%d failures=%d\n" %
                (datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S"), mode, commit, len(rules), changed_files, failures))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
