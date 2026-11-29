#!/usr/bin/env python3
"""Synchronize F59 delivery facts. Default dry run; --apply writes atomically per file."""
import argparse
import datetime
import os
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "sync-f59-docs.log"

F59_STATUS = """## F59 轮（2026-11-29，cron-62）：能力段版本契约与 builtin 来源校准

`scripts/gen-cap-sections.py` 分别从 CPython **v3.13.0** 与 **v3.14.6** 的
`Python/bltinmodule.c`、`Objects/exceptions.c`、`Lib/site.py`、
`Modules/_io/_iomodule.c` 推导 builtin 名集。两个 tag 都没有 `Lib/builtins.py`，
因此没有把不存在的文件当来源。3.14 的推导规则必须与本机 CPython 3.14.6 的
`dir(builtins)` 逐名相等，否则拒生成；实测两代各 **160** 名，对称差为空。
`[import]` 与 `[exception]` 不是 CPython 清单，已明确标为 INFY 政策并版本锁定。

外部契约 `src/cap_sections.rs` 与 TOML 表分开编译。`CapTable::load()` 装载时
校验完整 builtin 名集以及 import allow/deny、exception entry 的精确集合；缺名与
外来名都报 **`E-0713`**，没有挪用表示单条能力不支持的 `E-0712`。生成器遇到
没有 authored mapping 的新名字或外来行会拒绝，`table_hash` 仍按装载侧同一条
归一规则重算。

实测：**680 → 683 passed / 0 failed**（`btrack` 34→**37**）；
`cargo check --offline --lib -j 1` exit 0、0 warning；test target 仍有 3 条既有
warning。release e2e 通过：合法 3.14 `@py` 单元 check exit 0 并产出 **1062 字节** IFBC 镜像，错误
minor 被 `E-0713` 拒绝。3 处契约变异均使指定测试 exit 101，按字节 + SHA-256 +
CRLF 复原后 control **3 passed / 0 failed**；生成器四输出重复执行字节相同。
本机没有 3.13 解释器，因此只声称 3.13 发布件推导与契约校验，不声称 3.13 B 轨
端到端摄取已验证。独立代码审查子代理因远端 403 未产出结论，未声称审查完成。
裁定见偏差 **D-71**；逐文件来源哈希见 `docs/internals/cap-section-provenance.md`。
"""

F59_BACKLOG_EVIDENCE = """      **F59 轮交付**：`scripts/gen-cap-sections.py --apply --offline` 从 CPython v3.13.0/v3.14.6 四份发布源分别推导 builtin 名集，并以本机 3.14.6 `dir(builtins)` 精确校准；两代各 160 名、对称差为空。`[import]`/`[exception]` 明标为 INFY 政策并在 `src/cap_sections.rs` 外部契约中版本锁定。`CapTable::load()` 对三段缺名/外来名均报 `E-0713`。
      实测 **680 → 683 passed / 0 failed**（`btrack` 34→**37**）；release e2e 通过（合法 3.14 `@py` 单元产出 1062 字节 IFBC 镜像，错误 minor 被 `E-0713` 拒绝）；3 处变异均杀红，恢复后 control **3/0**。生成器四输出重复执行字节相同；3.13 未安装，未声称 3.13 端到端摄取已验证。独立代码审查子代理因远端 403 未产出结论，未声称审查完成。裁定 **D-71**。
"""

F59_POINTER = """> **cron-62 轮收尾（2026-11-29）：F59 勾 `[x]`，下一任务 F60；F72/F73/F74 仍未修**。
> 能力表 builtin 名集按 CPython 3.13.0/3.14.6 发布源独立推导，并用本机 3.14.6 `dir(builtins)` 校准；两代各 160 名且差集为空。import/exception 明标为 INFY 政策，外部契约在装载时拒绝缺名与外来名。
> 基线 **680 → 683 passed / 0 failed**（`btrack` 34→**37**）、check **exit 0 / 0 warning**（test target 3 条既有 warning）；release e2e 通过，3 处变异证红并复原、control **3/0**。3.13 未安装，未声称其端到端摄取已验证；独立审查子代理 403 无结论。
> 交付提交为包含本段、F59 验收行与实现文件的同一提交；推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填。

"""

F59_RUNLOG = """| cron-62 | 2026-11-29 | **F59 完成**：builtin 名集按 CPython 3.13.0/3.14.6 发布源独立推导并以本机 3.14.6 `dir(builtins)` 校准；import/exception 明标为 INFY 政策；外部契约在能力表装载期拒绝三段缺名/外来名，均报 `E-0713`。 | `python3 scripts/gen-cap-sections.py --apply --offline`；`python3 scripts/f59-e2e.py --apply`；`python3 scripts/verify-f59.py --apply`；`cargo check --offline --lib -j 1`；`cargo test --offline --lib -j 1`；`python3 scripts/check-doc-numbers.py` | 生成器校准 **160/160**、两代差集为空、四输出幂等；release 合法 3.14 `@py` 单元产出 **1062** 字节 IFBC 镜像，错误 minor 被 `E-0713` 拒绝；3 处变异均 exit 101，复原后 control **3/0**；全库 **683 passed / 0 failed**，check **exit 0 / 0 warning**（test target 3 条既有 warning）。独立代码审查子代理因远端 403 未产出结论，未声称审查完成。 | 推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填；下一任务 **F60**。 |
"""

D71 = """## D-71 F59 的能力段契约与 builtin 推导边界

§7.7.2 要求能力表来自真实工具链，但没有定义 `[builtin]`/`[import]`/`[exception]`
的独立版本契约，也没有说明后两段哪些内容是 CPython 清单、哪些是 INFY 政策。
F59 采用以下确定边界：

* **(a) builtin 名集按发布源独立推导。** 每个 minor 从该 tag 的
  `Python/bltinmodule.c`、`Objects/exceptions.c`、`Lib/site.py` 与
  `Modules/_io/_iomodule.c` 提取；3.13.0 和 3.14.6 都没有 `Lib/builtins.py`，
  不以不存在的文件为来源。3.14 规则必须精确复现本机 3.14.6 的 `dir(builtins)`，
  不一致即拒生成。两代各 160 名且对称差为空，因此没有逐名 yes/no 差异行；
  来源文件哈希与校准结果见 `docs/internals/cap-section-provenance.md`。
* **(b) import 与 exception 是 INFY 政策。** `allow = ["math", "json", "itertools"]`、
  `deny = ["numpy", "opencv", "pillow"]` 的政策集合以表内实际值为准，exception
  `entry = ["push", "setup", "with"]` 是 INFY 支持的入口形状，不是 CPython 异常
  清单。两代版本锁定同一套完整政策，并在表头与来源文档中明确标注。
* **(c) 契约编译进工具链，不靠表自证。** `src/cap_sections.rs` 保存每个 minor 的
  完整 builtin 名集与三组政策列表；`CapTable::load()` 对缺名和外来名都报
  `E-0713`。`E-0712` 继续表示某条能力不支持，不被挪用为版本不一致。
* **(d) 映射仍须人工 authored。** 生成器只重建名单与政策，不猜 builtin 到 IFBC
  的映射；出现没有映射的新名字或表内存在来源名单之外的行时拒生成。
  `table_hash` 按装载侧同一条归一规则重算。
* **(e) 不扩大 3.13 验收声称。** 本机没有 3.13 解释器，本轮证明的是 3.13 发布源
  推导、外部契约与装载期拒绝，不是 3.13 B 轨端到端摄取。后者仍需真实 3.13
  解释器，按既有 F60 差额继续处理。
"""

COVERAGE_P59 = "| P59 | F59 的能力段版本契约：`python3 scripts/gen-cap-sections.py --apply --offline` + `python3 scripts/f59-e2e.py --apply` + `python3 scripts/verify-f59.py --apply` + `cargo test --offline --lib -j 1` | 全库 **683 passed / 0 failed**（`btrack` 34→**37**）；CPython 3.13.0/3.14.6 分别推导各 **160** 名并以本机 3.14.6 `dir(builtins)` 校准，对称差为空；生成器四输出重复执行字节相同。release 合法 3.14 `@py` 单元 check exit 0 且产出 **1062** 字节 IFBC 镜像，错误 minor  exit 非 0 且带 `E-0713`；3 处变异均使指定测试 exit 101，按字节 + SHA-256 + CRLF 复原后 control **3/0**。3.13 未安装，未声称其端到端摄取已验证；独立审查子代理 403 无结论。裁定 **D-71** | 0 |\n"

RULES = [
    ("README.md",
     "`cargo test --offline --lib` 目前 **680 passed / 0 failed**（**F57 轮 678 → 680**：",
     "`cargo test --offline --lib` 目前 **683 passed / 0 failed**（**F59 轮 680 → 683**（`btrack` 34→**37** = builtin/import/exception 外部版本契约与 `E-0713` 装载校验）；**F57 轮 678 → 680**："),
    ("docs/status.md",
     "test result: ok. 680 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F57 轮 678 → 680**",
     "test result: ok. 683 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **F59 轮 680 → 683**（`btrack` 34→**37** = 能力段外部版本契约与 `E-0713` 装载校验）；**F57 轮 678 → 680**"),
    ("docs/status.md",
     "678 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 678；**F56 轮实测**",
     "683 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 683；**F59 轮实测** = 680 + 3：`btrack` 34→**37** = builtin/import/exception 外部版本契约与装载期 `E-0713`；**F56 轮实测**"),
    ("docs/status.md",
     "`btrack` **34**（D1(1) 前是 0，D1(2) 轮 23 → 30，**F2 轮 +1** = wheel 归档里每个成员按自己的 local header 偏移取数据，**F58 轮 +3** = 3.13 能力表的版本契约三方向校验）",
     "`btrack` **37**（D1(1) 前是 0，D1(2) 轮 23 → 30，**F2 轮 +1** = wheel 归档里每个成员按自己的 local header 偏移取数据，**F58 轮 +3** = 3.13 能力表的版本契约三方向校验；**F59 轮 +3** = builtin/import/exception 外部版本契约与缺名/外来名 `E-0713`）"),
    ("docs/status.md",
     "= **680**（逐模块相加：79+59+43+**67**+**45**+**34**+27+",
     "= **683**（逐模块相加：79+59+43+**67**+**45**+**37**+27+"),
    ("docs/status.md",
     "，与 `-- --list` 的 680 行一致；F57 轮 +2",
     "，与 `-- --list` 的 683 行一致；F59 轮 +3 = `btrack` 三条；F57 轮 +2"),
    ("docs/coverage.md",
     "`680 passed; 0 failed; 0 ignored`（**F57 轮 +2**",
     "`683 passed; 0 failed; 0 ignored`（**F59 轮 +3** = `btrack` 34→**37**：builtin/import/exception 外部版本契约与缺名/外来名 `E-0713`；**F57 轮 +2**"),
    ("docs/coverage.md",
     "`cargo test --offline --lib` 的 **680** 项按模块分布（**F57 轮实测**",
     "`cargo test --offline --lib` 的 **683** 项按模块分布（**F59 轮实测** = 680 + 3：`btrack` 34→**37**；**F57 轮实测**"),
    ("docs/coverage.md",
     "| `btrack` | **34** |",
     "| `btrack` | **37** |"),
    ("docs/coverage.md",
     "装载期三个方向都校验（必有名缺席 / 外来名 / 未知数值键 ⇒ `E-0713`） |",
     "装载期三个方向都校验（必有名缺席 / 外来名 / 未知数值键 ⇒ `E-0713`）；**F59 轮 +3** = builtin/import/exception 外部版本契约、缺名/外来名 `E-0713`、契约与 shipped 表一致 |"),
    ("docs/BACKLOG.md", "- [ ] F59 ", "- [x] F59 "),
    ("README.md",
     "0 error / **3 warnings**（既有 `dump_of` 与两条 snake_case 测试名，非本轮新增）—— F2 轮",
     "0 error / **0 warnings**（`cargo check --lib` 不编译 `cfg(test)`；test target 仍有 3 条既有 warning：`dump_of` 与两条 snake_case 测试名）—— F2 轮"),
    ("docs/status.md",
     "Finished `dev` profile  (3 warnings —— 既有 `dump_of` 与两条 snake_case 测试名，非本轮新增；",
     "Finished `dev` profile  (0 warnings；`cargo check --lib` 不编译 `cfg(test)`，test target 仍有 3 条既有 warning："),
    ("docs/coverage.md",
     "0 error、**3 warnings**（既有 `dump_of` 与两条 snake_case 测试名，非本轮新增；",
     "0 error、**0 warnings**（`cargo check --lib` 不编译 `cfg(test)`；test target 仍有 3 条既有 warning：`dump_of` 与两条 snake_case 测试名；"),
    ("docs/status.md",
     "实测：**680 → 683 passed / 0 failed**（`btrack` 34→**37**）；\n`cargo check --offline --lib -j 1` exit 0，3 条既有 warning 未变。release e2e",
     "实测：**680 → 683 passed / 0 failed**（`btrack` 34→**37**）；\n`cargo check --offline --lib -j 1` exit 0、0 warning；test target 仍有 3 条既有 warning。release e2e"),
    ("docs/BACKLOG.md",
     "check **exit 0 / 3 条既有 warning**；release e2e 通过，3 处变异证红并复原、control **3/0**。3.13 未安装",
     "check **exit 0 / 0 warning**（test target 3 条既有 warning）；release e2e 通过，3 处变异证红并复原、control **3/0**。3.13 未安装"),
    ("docs/RUNLOG.md",
     "全库 **683 passed / 0 failed**，check **exit 0 / 3 条既有 warning**。独立代码审查子代理",
     "全库 **683 passed / 0 failed**，check **exit 0 / 0 warning**（test target 3 条既有 warning）。独立代码审查子代理"),
]


def replace_rules(cache, report):
    failures = 0
    for rel, old, new in RULES:
        data = cache[rel]
        old_b, new_b = old.encode("utf-8"), new.encode("utf-8")
        hits = data.count(old_b)
        if hits == 1:
            cache[rel] = data.replace(old_b, new_b, 1)
            report.append("HIT %s %s" % (rel, old[:48]))
        elif hits == 0 and data.count(new_b) == 1:
            report.append("ALREADY %s %s" % (rel, old[:48]))
        else:
            failures += 1
            report.append("MISS %s hits=%d %s" % (rel, hits, old[:48]))
    return failures


def append_once(cache, rel, text, marker):
    data = cache[rel]
    if marker.encode("utf-8") in data:
        return 0, "ALREADY %s %s" % (rel, marker)
    sep = b"" if not data or data.endswith(b"\n") else b"\n"
    cache[rel] = data + sep + text.encode("utf-8")
    return 0, "APPEND %s %s" % (rel, marker)


def insert_after_prefix(cache, rel, prefix, text, marker):
    data = cache[rel]
    if marker.encode("utf-8") in data:
        return 0, "ALREADY %s %s" % (rel, marker)
    lines = data.splitlines(keepends=True)
    for i, line in enumerate(lines):
        if line.startswith(prefix.encode("utf-8")):
            lines.insert(i + 1, text.encode("utf-8"))
            cache[rel] = b"".join(lines)
            return 0, "INSERT %s %s" % (rel, marker)
    return 1, "MISS %s prefix=%s" % (rel, prefix)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--apply", action="store_true")
    args = ap.parse_args()
    paths = ["README.md", "docs/status.md", "docs/coverage.md", "docs/BACKLOG.md",
             "docs/RUNLOG.md", "docs/spec-deviations.md"]
    original = {rel: (ROOT / rel).read_bytes() for rel in paths}
    cache = dict(original)
    report = []
    failures = replace_rules(cache, report)

    status = cache["docs/status.md"]
    if "## F59 轮（2026-11-29，cron-62）".encode("utf-8") not in status:
        cache["docs/status.md"] = status.rstrip(b"\n") + b"\n\n" + F59_STATUS.encode("utf-8")
        report.append("APPEND docs/status.md F59 section")
    else:
        report.append("ALREADY docs/status.md F59 section")

    backlog = cache["docs/BACKLOG.md"]
    marker = "**F59 轮交付**".encode("utf-8")
    if marker not in backlog:
        anchor = b"\n- [ ] F60 "
        if backlog.count(anchor) != 1:
            failures += 1
            report.append("MISS docs/BACKLOG.md F60 anchor")
        else:
            cache["docs/BACKLOG.md"] = backlog.replace(anchor, b"\n" + F59_BACKLOG_EVIDENCE.encode("utf-8") + b"\n- [ ] F60 ", 1)
            report.append("INSERT docs/BACKLOG.md F59 evidence")
    else:
        report.append("ALREADY docs/BACKLOG.md F59 evidence")

    pointer_anchor = "## 2. 当前指针\n\n".encode("utf-8")
    pointer_marker = "> **cron-62 轮收尾".encode("utf-8")
    if pointer_marker not in cache["docs/BACKLOG.md"]:
        if cache["docs/BACKLOG.md"].count(pointer_anchor) != 1:
            failures += 1
            report.append("MISS docs/BACKLOG.md pointer anchor")
        else:
            cache["docs/BACKLOG.md"] = cache["docs/BACKLOG.md"].replace(pointer_anchor, pointer_anchor + F59_POINTER.encode("utf-8"), 1)
            report.append("INSERT docs/BACKLOG.md cron-62 pointer")
    else:
        report.append("ALREADY docs/BACKLOG.md cron-62 pointer")

    for rel, text, marker in [
        ("docs/RUNLOG.md", F59_RUNLOG, "| cron-62 |"),
        ("docs/spec-deviations.md", D71, "## D-71 F59"),
    ]:
        failed, line = append_once(cache, rel, text, marker)
        failures += failed
        report.append(line)

    failed, line = insert_after_prefix(cache, "docs/coverage.md", "| P57 |", COVERAGE_P59, "| P59 |")
    failures += failed
    report.append(line)

    for rel in paths:
        before, after = original[rel], cache[rel]
        if before.count(b"\r\n") != after.count(b"\r\n"):
            failures += 1
            report.append("FAIL %s CRLF %d -> %d" % (rel, before.count(b"\r\n"), after.count(b"\r\n")))

    if args.apply and not failures:
        for rel in paths:
            if cache[rel] != original[rel]:
                (ROOT / rel).write_bytes(cache[rel])
                report.append("WROTE %s %d -> %d bytes" % (rel, len(original[rel]), len(cache[rel])))
    elif args.apply:
        report.append("REFUSED: no file written because %d rule(s) failed" % failures)

    if args.apply:
        LOG.parent.mkdir(exist_ok=True)
        with open(LOG, "a", encoding="utf-8", newline="\n") as f:
            stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
            f.write("%s APPLY fails=%d\n%s\n" % (stamp, failures, "\n".join(report)))
    print(("APPLY" if args.apply else "DRYRUN") + " fails=%d" % failures)
    print("\n".join(report))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
