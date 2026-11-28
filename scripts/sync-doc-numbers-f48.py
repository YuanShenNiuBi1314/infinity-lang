#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Sync F48 delivery facts; dry-run by default and preserve each file's EOL."""
import argparse
import datetime
import os
from pathlib import Path
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = Path(__file__).resolve().parent.parent
LOG = ROOT / "logs" / "sync-doc-numbers-f48.log"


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
    ap.add_argument("--run-at", default=datetime.datetime.now().strftime("%Y-%m-%d %H:%M"))
    args = ap.parse_args()
    try:
        run_at = datetime.datetime.strptime(args.run_at, "%Y-%m-%d %H:%M")
    except ValueError:
        print("FAIL --run-at must be YYYY-MM-DD HH:MM")
        return 2
    stamp = run_at.strftime("%Y-%m-%d %H:%M")
    run_date = run_at.strftime("%Y-%m-%d")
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
            originals[key] = texts[key] = text
            endings[key], boms[key] = ending, bom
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
        "本机 MSYS2 `gcc 16.2.0` 产 205060 字节（F18 轮又改 `infy_rt.c`：镜像 +512；",
        "本机 MSYS2 `gcc 16.2.0` 产 205001 字节（F48 轮又改 `infy_rt.c`：镜像 -59；F18 轮曾 +512；")
    replace("readme", "**32387 assertions / 0 failures**", "**32398 assertions / 0 failures**", 2)
    replace("readme", "F18 轮 32382 → 32387**", "F18 轮 32382 → 32387、F48 轮 32387 → 32398**")

    replace("coverage", "`artifact ok — 205060 byte(s)", "`artifact ok — 205001 byte(s)")
    replace("coverage", "宿主镜像 203909 + 段 blob 1087", "宿主镜像 203850 + 段 blob 1087")
    replace("coverage", "F18 轮 → 205060** = `infy_rt.c` 的运行时更新", "F18 轮 → 205060、F48 轮 → 205001** = `infy_rt.c` 的运行时更新")
    replace("coverage", "产物字节相同（205060 字节）", "产物字节相同（205001 字节）")
    replace("coverage", "`32387 assertions, 0 failures`", "`32398 assertions, 0 failures`", 2)
    replace("coverage", "F18 轮 → 32387**", "F18 轮 → 32387、F48 轮 → 32398**")
    replace("coverage", "（rt **32387** 项，C3 轮起口径随 `infy_rt.c` 变动，F12 轮 32340 → 32353、F17 轮 → 32382、F18 轮 → 32387）",
        "（rt **32398** 项，C3 轮起口径随 `infy_rt.c` 变动，F12 轮 32340 → 32353、F17 轮 → 32382、F18 轮 → 32387、F48 轮 → 32398）")
    replace("coverage", "P9：`32387 assertions, 0 failures`", "P9：`32398 assertions, 0 failures`")
    old_gap = "**这一格有已知缺口 ⇒ F48**：`g_host_mu` 是 `AcquireSRWLockExclusive`（非递归），而锁持在整个回调期间 ⇒ §11.1 的 host↔INFY 互递归到不了第 2 层，`R-0902` 在真程序里只能靠测试钩子伪造深度（今天没有任何用例真嵌套过两层 host 调用）。"
    new_gap = "**F48 轮已修此格**：每线程 TLS 锁深度作为 owner 标记，同线程重入只加逻辑层数，其他线程仍等待同一把非递归锁；真回调第 2 层返回、第 9 层报 `R-0902`，panic 回滚到快照且最外层只解锁一次，跨线程回调仍串行。四处变异各自证红，控制组全绿；偏差 **D-66**。"
    replace("coverage", old_gap, new_gap)
    p48 = "| P48 | F48 的 host 重入验收：`python3 scripts/f48-e2e.py --apply` + `python3 scripts/f48-mutation-probe.py --apply` + 生产 `runtime/test_rt.c` harness + 两条 IFBC 链 + tour 七连 | e2e **PASS**：真回调第 2 层返回 18009、峰值深度 2，第 9 层真实递归报 `R-0902`、峰值 8；panic 后 nesting/lock depth 均回 0，跨线程回调不重叠且 worker 深度为 1。rt **32398 assertions / 0 failures**（+11），IFBC **180/180 ×2** + `cmp` 相同；四处变异分别因重入取锁超时、上限变 7、跨线程锁跳过、回滚删除而红，control exit 0 且生产源 SHA-256 不变。tour 七连全 **0**，C11 **12512**、产物 **205001**（宿主镜像 203850 + blob 1087 + trailer 64）、build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。裁定 = **D-66** | 0 |\n"
    insert_before("coverage", "P6 必须**四个 .c 一起编**", p48)

    replace("status", "artifact ok — 205060 byte(s)", "artifact ok — 205001 byte(s)", 2)
    replace("status", "宿主镜像 203909 + 段 blob 1087", "宿主镜像 203850 + 段 blob 1087")
    replace("status", "verify-reproducible ok — 两个独立构建目录产物字节相同（205060 字节）", "verify-reproducible ok — 两个独立构建目录产物字节相同（205001 字节）")
    replace("status", "32387 assertions, 0 failures", "32398 assertions, 0 failures")
    replace("status", "**当前口径 32387 断言 / 0 失败（F17 轮 +29", "**当前口径 32398 断言 / 0 失败（F48 轮 +11；F17 轮 +29")
    replace("status", "**F17 轮 → 204548、F18 轮 → 205060**，现值以本文件的 `artifact ok` 那行为准", "**F17 轮 → 204548、F18 轮 → 205060、F48 轮 → 205001**，现值以本文件的 `artifact ok` 那行为准")
    f48_status = """
## F48 轮（@DATE@，cron-54）：host 同线程互递归与跨线程串行

根因是 `g_host_mu` 的非递归平台锁覆盖整个 host 回调，同线程第二层调用再次取锁即死锁。
按 F48 方案 (a)，用每线程 TLS 锁深度作为 owner 标记：深度非零只允许本线程增加逻辑重入层，
其他线程仍等待同一把平台锁。nesting 与 lock depth 都改为 TLS；`R-0902` 在取锁前判定。
`InfyTry` 保存两者快照，panic 的 `longjmp` 路径回滚，只有最外层帧回到深度 0 才解锁一次。
删除 `infy_test_set_host_nesting` 伪造入口；验收由真实 host 回调递归产生。

**实测**：开工与收尾 check exit 0 / 3 warnings、test **654 passed / 0 failed**；release build exit 0。
`scripts/f48-e2e.py --apply` **PASS**：第 2 层返回 18009 且峰值 2，第 9 层报 `R-0902` 且峰值 8；
回调 panic 后两计数均回 0，跨线程回调无重叠且 worker 深度 1。rt **32398 assertions / 0 failures**
（32387 → 32398），两条 IFBC **180/180** 且输出逐字节相同，四份编译日志均 0 字节。
四处变异各自证红：重入再次取锁 **20 s 超时**、上限 8 改 7 **exit 1**、跨线程跳过锁 **exit 1**、
删除 nesting 回滚 **exit 3**；control **exit 0**，生产源 SHA-256 不变。
tour 七连全 exit 0，C11 **12512**、产物 **205001**（宿主镜像 203850 + blob 1087 + 段尾 64）、
build-id **`d7c4408e84614ac24fe0475c31e1af24c9ab27c2790c605d9e371b4fac370015`** 未变，
节点表仍 7/8/9/10/16/20；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。

**边界**：只实现 F48 方案 (a)，没有把回调移到锁外；host 持锁期间不得 join 另一个等待该锁的线程。
F72 与既有卫生欠账未修。下一任务 = **F49**。
""".replace("@DATE@", run_date)
    append("status", f48_status, "## F48 轮（")

    replace("backlog",
        "- [ ] F48 **`g_host_mu` 非递归 ⇒ §11.1 的 host↔INFY 互递归到不了第 2 层，`R-0902` 在真程序里不可达**（F8 轮定位）：",
        "- [x] F48 **修复 `g_host_mu` 非递归导致的 host↔INFY 同线程重入死锁**（F8 轮定位，cron-54 实现，推送待补）：")
    acceptance = """      **cron-54 验收**：选方案 (a)，每线程 TLS 锁深度作为 owner 标记；同线程重入只加逻辑层数，其他线程仍等待同一把平台锁。nesting/lock depth 均入 TLS，`InfyTry` 保存快照，正常返回与 `longjmp` 回滚都只在最外层解锁一次。删除 `infy_test_set_host_nesting`，真回调第 2 层返回 18009（峰值 2）、第 9 层报 `R-0902`（峰值 8）；panic 后两计数归 0，跨线程回调无重叠。rt **32387 → 32398 assertions / 0 failures**，IFBC **180/180 ×2** + `cmp` 相同。四处变异分别以重入超时、深度 7 断言红、跨线程重叠断言红、panic 回滚断言红被抓住，control exit 0 且生产源 SHA-256 不变。库测试 **654/0**、check **exit 0（缓存无输出）**、测试编译 **3 条既有 warning**、release exit 0；tour 七连全 0，C11 **12512**、产物 **205001**（镜像 203850）、build-id 与节点表未变；conformance **85 = 79/0/6，exit 1**。裁定 = 偏差 **D-66**；F72 仍未修。实现提交 `1e6962a`；17:30 唯一一次推送调用两次 HTTPS 传输均失败，独立 `gh api` 确认远端仍为 `936464a`、欠账 1，下一班先补推。
"""
    insert_before("backlog", "- [ ] F49 **", acceptance)
    replace("backlog",
        "> **cron-53 轮收尾（2026-11-28）：F47 勾 `[x]`，下一任务 = F48；F72 仍未修**。\n> F47 已实现 `E-1031` 的 `static mut` unsafe 边界并修复 sema 真实语句 unsafe 状态；`E-1032`/`E-1033`/`E-1034` 仍显式未实现。\n> 基线 **644 → 654 passed / 0 failed**（`borrow` 23→31、`sema` 51→53）、收尾 check **exit 0**、全量测试编译 **3 条既有 warning**、release **7/7 PASS**、五处变异证红并复原；conformance **85 = 79/0/6，exit 1**。\n> 实现提交 **`008e548`**。本轮不跳号；按顺序取 F48（host↔INFY 互递归锁），G9 与既有卫生欠账不在范围。",
        "> **cron-54 轮收尾（@DATE@）：F48 勾 `[x]`，实现提交 `1e6962a`，推送未完成；下一班先补推再取 F49；F72 仍未修**。\n> F48 用每线程 TLS owner 标记允许 host 同线程互递归，其他线程仍串行；第 2 层真实返回、第 9 层报 `R-0902`，panic 回滚与跨线程串行均有锁点。\n> 基线与收尾均 **654 passed / 0 failed**、check **exit 0（缓存无输出）**、测试编译 **3 条既有 warning**；e2e PASS、四处变异证红且 control 全绿，rt **32398/0**；tour 七连全 0，产物 **205001**（镜像 203850），build-id 未变；conformance **85 = 79/0/6，exit 1**。\n> 本轮唯一一次推送调用在 17:30 执行，两次 HTTPS 传输均失败；独立 `gh api` 确认远端仍为 `936464a`，本笔交付欠账 1。下一班先补推，再按顺序取 F49；G9 与既有卫生欠账不在范围。".replace("@DATE@", run_date))

    d66 = """## D-66 §11.1 host↔INFY 互递归的锁所有权：F48 选方案 (a)，以每线程 TLS 锁深度识别 owner

§11.1 要求 host↔INFY 互递归最多 8 层、第 9 层报 `R-0902`，但没有规定非递归平台锁如何
识别 owner。F48 定死以下规则：

1. **采用 F48 方案 (a)，不同时实现方案 (b)。** 回调仍在 `g_host_mu` 临界区内执行；不把回调
   移到锁外，不改成“每次调用一个事件锁”。
2. **owner 标记 = 当前线程的 TLS 锁深度。** `tls_host_lock_depth != 0` 表示本线程已经持有
   `g_host_mu`；同线程重入不再次调用非递归 `infy_mtx_lock`，只增加 TLS 逻辑层数。其他线程的
   TLS 深度为 0，仍等待同一把平台锁，因此跨线程回调保持串行。这里不依赖把 `pthread_t`
   不可移植地转成整数，也不要求 Windows 上不存在的递归 pthread mutex。
3. **nesting 与锁深度都是每线程状态。** `tls_host_nesting >= 8` 在取锁前拒绝并报 `R-0902`；
   同线程嵌套返回成功，其他线程不共享逻辑递归深度。
4. **正常返回与 panic 回滚对称。** `InfyTry` 保存两计数快照；`longjmp` 后恢复到 catch 点
   快照，只降不升。锁只在当前线程最外层帧回到锁深度 0 时解锁一次，重入帧不单独解锁。
5. **测试必须真实递归。** 删除 `infy_test_set_host_nesting` 写入入口，只保留两计数只读探针；
   第 2 层由 host 回调真实调回 runtime 并返回，第 9 层由同一夹具持续真实递归触发。
6. **持锁回调不得 join 等待该锁的其他线程。** 跨线程串行测试在外层 host 调用返回并解锁后
   才 join worker，避免测试自身制造等待环。

锁点 = `test_rt.c` 的真嵌套第 2/9 层、panic 快照回滚、跨线程不重叠断言。
`scripts/f48-e2e.py --apply` PASS；`scripts/f48-mutation-probe.py --apply` 四处变异各自证红，
control exit 0 且生产源字节不变。F72 与 `src/host.rs` 占位状态不在本条范围内。

"""
    insert_before("deviations", "## D-52 §4.1 的显式判别式", d66)

    runlog = ("| cron-54 | @NOW@ | **F48 勾 `[x]`，下一任务 F49；F72 保留未修**。锁 `prod-loop-54`；"
              "采用 F48 方案 (a)，每线程 TLS 锁深度作为 owner 标记，同线程重入只加逻辑层数，其他线程仍等待同一把非递归平台锁。"
              "nesting/lock depth 均改 TLS，InfyTry 保存快照，正常返回与 longjmp 回滚都只在最外层解锁一次；删除测试 setter，保留只读探针。补偏差 D-66。 | "
              "`cargo check --offline --lib -j 1`；`cargo test --offline --lib -j 1`；`cargo build --offline --release -j 1`；"
              "`python3 scripts/f48-e2e.py --apply`；`python3 scripts/f48-mutation-probe.py --apply`；tour 七连；C 四链；"
              "`target/release/infy.exe conformance --report`；`python3 scripts/sync-doc-numbers-f48.py --apply`；`python3 scripts/check-doc-numbers.py` | "
              "开工与收尾 check **exit 0 / 3 warnings**、test **654 passed / 0 failed**；release **exit 0**；F48 e2e **PASS** = 真第 2 层返回 18009/峰值 2、真第 9 层 R-0902/峰值 8、panic 两计数归 0、跨线程无重叠且 worker 深度 1。"
              "四处变异分别因重入取锁 **20 s 超时**、上限 7 **exit 1**、跨线程锁跳过 **exit 1**、nesting 回滚删除 **exit 3** 而红；control **exit 0**，生产源 SHA-256 不变。"
              "rt **32398 assertions / 0 failures**（+11），IFBC **180/180 ×2** + cmp 相同，四份编译日志 0 字节；tour 七连全 **0**，C11 **12512**、产物 **205001**（镜像 203850 + blob 1087 + trailer 64）、build-id `d7c4408e…370015`、节点表 7/8/9/10/16/20；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。 | "
              "① 实现提交 **`1e6962a52f19a0b21ac4591e08f60c388f8bb262`**；17:30 唯一一次调用 `scripts/push-branch.ps1 -Branch toolchain`，两次 HTTPS 传输分别因 schannel 提前关闭与 TLS 握手失败而返回 128，VERIFY = 远端 `936464a` / 本地 `1e6962a` / 欠账 1；独立 `gh api` 复核远端仍为 `936464a0f61f989d34b868ab34bc2047b17cf069`，没有覆盖本笔树的 CI run。未改 git 配置、未强推、未碰 main，按协议不再重试；② 下一班先补推本笔与本轮做账提交，再回查覆盖实现提交 `1e6962a` 的 run（步 7 应 **654/0**、步 10 rt **32398/0**）；③ 补推完成后再取 **F49**，F72 与既有卫生欠账保留未修；④ 只实现方案 (a)，未把回调移到锁外。 |\n").replace("@NOW@", stamp)
    append("runlog", runlog, "| cron-54 |")

    replace("status", "开工与收尾 check exit 0 / 3 warnings、test", "开工与收尾 check exit 0（缓存无输出）、test")
    replace("status", "**654 passed / 0 failed**；release build exit 0。", "**654 passed / 0 failed**（编译输出 3 条既有 warning）；release build exit 0。")
    replace("backlog", "库测试 **654/0**、check **exit 0 / 3 warnings**、release", "库测试 **654/0**、check **exit 0（缓存无输出）**、测试编译 **3 条既有 warning**、release")
    replace("backlog", "均 **654 passed / 0 failed**、check **exit 0 / 3 warnings**；", "均 **654 passed / 0 failed**、check **exit 0（缓存无输出）**、测试编译 **3 条既有 warning**；")
    replace("runlog", "开工与收尾 check **exit 0 / 3 warnings**、test **654 passed / 0 failed**；", "开工与收尾 check **exit 0（缓存无输出）**、test **654 passed / 0 failed**（编译输出 3 条既有 warning）；")
    replace("status", "重入再次取锁 **8 s 超时**", "重入再次取锁 **20 s 超时**")
    replace("runlog", "重入取锁 **8 s 超时**", "重入取锁 **20 s 超时**")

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
            if new in text:
                print("ALREADY %s %s" % (key, new.splitlines()[0]))
                continue
            found = text.count(old)
            if found != expected:
                print("FAIL %s marker count=%d want=%d %s" % (key, found, expected, old))
                failures += 1
                continue
            texts[key] = text.replace(old, new + old, 1)
            changes[key].append(new.splitlines()[0])
            print("HIT %s insert %s" % (key, new.splitlines()[0]))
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
                tmp = path.with_name(path.name + ".f48.tmp")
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
    print("%s rules=%d changed_files=%d failures=%d" % (mode, len(rules), changed_files, failures))
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("%s %s changed_files=%d failures=%d\n" % (datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S"), mode, changed_files, failures))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
