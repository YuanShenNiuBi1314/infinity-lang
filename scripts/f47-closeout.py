#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Record F47 evidence and remove only this round's two generated pyc files."""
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
AUDIT = ROOT / "logs" / "cron-53-audit.md"
LOG = ROOT / "logs" / "f47-closeout.log"
MEMORY = Path(r"C:\Users\zhang\.qoder-cn\memory\feedback-mutation-prove-assertions.md")
INDEX = Path(r"C:\Users\zhang\.qoder-cn\memory\MEMORY.md")
CACHE = ROOT / "scripts" / "__pycache__"
PYCS = {CACHE / "f47-e2e.cpython-314.pyc", CACHE / "f47-mutation-probe.cpython-314.pyc"}


def atomic_write(path, data):
    tmp = path.with_name(path.name + ".f47.tmp")
    tmp.write_bytes(data)
    os.replace(tmp, path)
    if path.read_bytes() != data:
        raise RuntimeError("post-write bytes differ: %s" % path)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--apply", action="store_true")
    ap.add_argument("--doc-commit")
    ap.add_argument("--remote-sha")
    ap.add_argument("--lock-status")
    args = ap.parse_args()
    if args.doc_commit and not re.fullmatch(r"[0-9a-f]{7,40}", args.doc_commit):
        print("FAIL --doc-commit must be hexadecimal")
        return 2
    if args.remote_sha and not re.fullmatch(r"[0-9a-f]{7,40}", args.remote_sha):
        print("FAIL --remote-sha must be hexadecimal")
        return 2
    if args.lock_status and args.lock_status != "none":
        print("FAIL --lock-status only accepts none")
        return 2
    now = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    mode = "APPLY" if args.apply else "DRYRUN"
    failures = 0
    actions = []

    audit = AUDIT.read_bytes().decode("utf-8")
    memory = MEMORY.read_bytes().decode("utf-8")
    index = INDEX.read_bytes().decode("utf-8")

    evidence = """## 实现与验证

- 实现提交：`008e548`（9 个文件；`src/borrow.rs`、`src/sema.rs`、0006 源、0008/0009 正反例、两份 F47 探针）。
- 红测：修前 unsafe 过滤测试 5 passed / 4 failed；实现后 `borrow::tests::` 31/0、`sema::tests::` 53/0。
- `E-1031` 覆盖全局读、写、共享/可变借用、显式 move、static 初值直接读与复杂 place 索引读；局部遮蔽不误报，unsafe 内放行且退出恢复；与 `E-0121` 独立。
- sema 的 `StmtKind::Unsafe` 已保存/恢复 `in_unsafe`。普通 block 的 unsafe 先走 `starts_expr()`，只有 chain 顶层语句路径生成真实 `StmtKind::Unsafe`。
- release build exit 0；F47 release E2E 7/7 PASS：unsafe 外读/写、unsafe 表达式内读写、语句 unsafe 恢复、局部遮蔽、lint 拒绝降级、lenient 不隐藏。
- 五处变异各 exit 101 且指定测试 FAILED；两个 control exit 0；按字节 + SHA-256 + CRLF 复原。首轮 sema 变异假绿，原因是夹具走了表达式 unsafe 臂，改 chain 后真实证红。
- tour 七连全 exit 0：C11 12512、产物 205060、build-id `d7c4408e84614ac24fe0475c31e1af24c9ab27c2790c605d9e371b4fac370015`、节点表 7/8/9/10/16/20。
- C 四链全通过：rt 32387/0，IFBC stubs 180/180、real 180/180。
- conformance report：85 = Pass 79 / Fail 0 / Blocked 6，exit 1；§12.1 小计 48 = 45/0/3，缺口 1196；总缺口 2215。
- 文档同步：默认干跑 → `--apply` → 重跑 `changed_files=0 failures=0`；`check-doc-numbers.py` exit 0，日志 `PASS total=654 modules=23 table_rows=23 status_terms=23`。
- 收尾 check exit 0（缓存无输出）；全量 test 654 passed / 0 failed，编译输出 3 条既有 warning；conformance::tests:: 19/0。
- 文档同步脚本曾因 append 元组顺序写丢 status/RUNLOG 正文，只留下标题；干跑复核发现后已修复并逐字节复验。最终 7 份文档行尾形态保持，脚本重跑零改动。
- 未做：F72；G9 的 E-1031…E-1034 全套语料与逐码变异；E-1032/E-1033/E-1034 实现。下一任务 F48。
"""
    if "## 实现与验证" not in audit:
        if args.apply:
            atomic_write(AUDIT, (audit.rstrip() + "\n\n" + evidence).encode("utf-8"))
        actions.append("audit evidence")
        print("HIT audit evidence")
    else:
        print("ALREADY audit evidence")

    lesson = """## 1e. 语法外形像语句，不等于 parser 真的生成语句节点（2026-11-28，INFY F47）

**现象**：sema 的 `StmtKind::Unsafe` 状态赋值被变异删除后，对应测试仍全绿。夹具写在
`fn`/普通 block 里，源码外形也是 `unsafe { ... };`，但 `parser::block()` 先调用包含
`Kw::Unsafe` 的 `starts_expr()`，实际生成的是 `StmtKind::Expr + ExprKind::Unsafe`；
被变异的 `StmtKind::Unsafe` 臂根本没被执行。chain 顶层解析循环直接调用 `stmt()`，
才生成真实语句 unsafe 节点。

**判据**：声称锁住某个 AST 臂/状态转换时，先证明夹具经过那个臂。最可靠的办法不是看源码
外形，而是对**被变异的精确实现点**做语义探针；探针仍绿时，先怀疑路由/夹具，不要立即认定
实现无需该点。可让解析/运行器输出节点形状，或选一个已知走目标路由的上下文（本轮是 chain）。

**修复**：sema 用 chain + `static mut P: *mut u32`，以 unsafe 内 `E-1030` 是否消失观察
`in_unsafe`；borrow 的语句恢复测试也改 chain。改后删除 sema 状态赋值立刻 exit 101 /
指定测试 FAILED，五处变异全部证红。**测试名和源码外形都不是路由证据，变异杀死才是。**
"""
    if "## 1e. 语法外形像语句" not in memory:
        if args.apply:
            atomic_write(MEMORY, (memory.rstrip() + "\n\n" + lesson).encode("utf-8"))
        actions.append("memory lesson")
        print("HIT memory lesson")
    else:
        print("ALREADY memory lesson")

    old_index = "- [断言要有牙齿](feedback-mutation-prove-assertions.md) — 探针证红；就地写回被杀会留 0 字节（原子换页 + pyc 头取证）；审查在途别跑探针；遗留锚点=丢失实现的规格；**期望别由被测函数自己算、夹具必须真带被判的特征**"
    new_index = old_index + "；语法外形≠AST 路由，变异不红先查夹具是否真走目标臂"
    if new_index in index:
        print("ALREADY memory index")
    elif old_index in index:
        if args.apply:
            atomic_write(INDEX, index.replace(old_index, new_index, 1).encode("utf-8"))
        actions.append("memory index")
        print("HIT memory index")
    else:
        print("FAIL memory index anchor missing")
        failures += 1

    if args.doc_commit:
        block = "\n## 文档提交\n\n- 文档提交：`%s`；只包含 F47 文档、同步脚本与本轮审计记录，不含 `plugins/`。\n" % args.doc_commit
        if "## 文档提交" not in audit:
            if args.apply:
                atomic_write(AUDIT, (audit.rstrip() + "\n" + block).encode("utf-8"))
            actions.append("document commit")
            print("HIT document commit %s" % args.doc_commit)
        else:
            print("ALREADY document commit")

    if args.remote_sha or args.lock_status:
        if not (args.remote_sha and args.lock_status == "none"):
            print("FAIL remote section needs --remote-sha and --lock-status none")
            failures += 1
        else:
            block = "\n## 推送与锁收尾\n\n- 远端 toolchain SHA 独立回查：`%s`。\n- 本轮唯一锁 `prod-loop-53` 已释放，状态复验 `lock: none`。\n" % args.remote_sha
            if "## 推送与锁收尾" not in audit:
                if args.apply:
                    atomic_write(AUDIT, (audit.rstrip() + "\n" + block).encode("utf-8"))
                actions.append("remote and lock")
                print("HIT remote and lock %s" % args.remote_sha)
            else:
                print("ALREADY remote and lock")

    if CACHE.exists():
        entries = list(CACHE.iterdir())
        extras = [p for p in entries if p not in PYCS]
        if extras:
            print("FAIL cache has unexpected entries: %s" % ", ".join(str(p) for p in extras))
            failures += 1
        else:
            for path in sorted(PYCS):
                if path.exists():
                    if args.apply:
                        path.unlink()
                        if path.exists():
                            raise RuntimeError("pyc still exists: %s" % path)
                    actions.append("remove %s" % path.name)
                    print("HIT remove %s" % path.name)
                else:
                    print("ALREADY removed %s" % path.name)
            if args.apply and not any(CACHE.iterdir()):
                CACHE.rmdir()
                actions.append("remove empty scripts/__pycache__")
                print("HIT remove empty scripts/__pycache__")
    else:
        print("ALREADY cache absent")

    print("%s actions=%d failures=%d" % (mode, len(actions), failures))
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as f:
        f.write("%s %s actions=%d failures=%d doc_commit=%s remote_sha=%s lock=%s\n" %
                (now, mode, len(actions), failures, args.doc_commit or "-", args.remote_sha or "-", args.lock_status or "-"))
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
