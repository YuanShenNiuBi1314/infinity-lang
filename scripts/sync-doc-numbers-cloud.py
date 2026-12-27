#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Sync the docs' test-count numbers after cloud-daily-20261227 (final state 712).

Linux start baseline: 674 passed / 26 failed. The round lands F67 (sema 76 -> 86) and the
Unix adaptation (runtime stddef includes, platform link flags, @HOST_OS@ corpus token,
Python interpreter selection; two extra lock tests bring btrack 40 -> 41 and
conformance 19 -> 20). Library suite: 712 passed / 0 failed.

Dry-run by default; --apply writes; a second run prints NOOP. Every anchor is exact and
asserted to occur once so drift fails loudly instead of silently writing a wrong count.
"""
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent.parent
FILES = {
    "coverage": ROOT / "docs" / "coverage.md",
    "status": ROOT / "docs" / "status.md",
    "readme": ROOT / "README.md",
}


def sub(text, old, new, label, changes):
    if old not in text:
        if new in text:
            return text
        raise SystemExit(f"{label}: anchor not found")
    if text.count(old) != 1:
        raise SystemExit(f"{label}: anchor occurs {text.count(old)} times")
    changes.append(label)
    return text.replace(old, new, 1)


def sync(t, changes):
    t["coverage"] = sub(
        t["coverage"],
        "`710 passed; 0 failed; 0 ignored`（**cloud-daily-20261227 轮**（Linux 基线 674/26 → **710 passed / 0 failed**：F67 §5.5 item 可见性 `sema` 76→**86** 十条锁点 + Unix 适配清掉 26 条平台失败；Windows 口径 700/0 不变）",
        "`712 passed; 0 failed; 0 ignored`（**cloud-daily-20261227 轮**（Linux 基线 674/26 → **712 passed / 0 failed**：F67 §5.5 item 可见性 `sema` 76→**86** + Unix 适配清掉 26 条平台失败并补 2 条锁点 `btrack` 40→**41**、`conformance` 19→**20**；Windows 口径 700/0 不变）",
        "coverage P1", changes)
    t["coverage"] = sub(
        t["coverage"],
        "的 **710** 项按模块分布（**cloud-daily-20261227 轮实测** = 700 + 10，全在 `sema` 76→**86** = F67 §5.5 可见性；",
        "的 **712** 项按模块分布（**cloud-daily-20261227 轮实测** = 700 + 12：`sema` 76→**86**（F67 §5.5 可见性）+ `btrack` 40→**41**、`conformance` 19→**20**（Unix 适配锁点）；",
        "coverage module total", changes)
    t["coverage"] = sub(
        t["coverage"],
        "| `btrack` | **40** | §7.7.1",
        "| `btrack` | **41** | **cloud-daily-20261227 轮 +1** = `find_python` 优先稳定且能力表随版本发布的解释器；§7.7.1",
        "coverage btrack row", changes)
    t["coverage"] = sub(
        t["coverage"],
        "| `conformance` | **19** | E1 轮新建",
        "| `conformance` | **20** | **cloud-daily-20261227 轮 +1** = `@HOST_OS@` 宿主路由锁点；E1 轮新建",
        "coverage conformance row", changes)

    t["status"] = sub(
        t["status"],
        "test result: ok. 710 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **cloud-daily-20261227 轮 700 → 710**（Linux 实测；F67 `sema` 76→**86** + Unix 适配清掉 26 条平台失败；",
        "test result: ok. 712 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out   # **cloud-daily-20261227 轮 700 → 712**（Linux 实测；F67 `sema` 76→**86** + Unix 适配清掉 26 条平台失败并补 `btrack`/`conformance` 两条；",
        "status total line", changes)
    t["status"] = sub(
        t["status"],
        "710 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 710；**cloud-daily-20261227 轮实测** = 700 + 10，全在 `sema` 76→**86** = F67 §5.5 item 可见性；",
        "712 项按模块（`cargo test --offline --lib -j 1 -- --list` 逐条分组计数，合计 712；**cloud-daily-20261227 轮实测** = 700 + 12：`sema` 76→**86**（F67 §5.5）、`btrack` 40→**41**、`conformance` 19→**20**（Unix 适配锁点）；",
        "status module total", changes)
    t["status"] = sub(
        t["status"],
        "`btrack` **40**（D1(1) 前是 0",
        "`btrack` **41**（**cloud-daily-20261227 轮 +1** = 解释器选择锁点；D1(1) 前是 0",
        "status btrack count", changes)
    t["status"] = sub(
        t["status"],
        "`conformance` **19**（E1 轮新建",
        "`conformance` **20**（**cloud-daily-20261227 轮 +1** = `@HOST_OS@` 宿主路由锁点；E1 轮新建",
        "status conformance count", changes)
    t["status"] = sub(
        t["status"],
        "= **710**（逐模块相加：79+59+43+**67**+**46**+**40**+27+**40**+24+**86**+25+22+**24**+15+31+12+19+**10**+**17**+7+5+2+**10**，与 `-- --list` 的 710 行一致；cloud-daily-20261227 轮 +10 = `sema` 十条；",
        "= **712**（逐模块相加：79+59+43+**67**+**46**+**40**+27+**41**+24+**86**+25+22+**24**+15+31+12+**20**+**10**+**17**+7+5+2+**10**，与 `-- --list` 的 712 行一致；cloud-daily-20261227 轮 +12 = `sema` 十条 + `btrack` 一条 + `conformance` 一条；",
        "status sum line", changes)

    t["readme"] = sub(
        t["readme"],
        "`cargo test --offline --lib` 目前 **710 passed / 0 failed**（**cloud-daily-20261227 轮 700 → 710**：F67 §5.5 item 可见性 `sema` 76→**86** + Unix 适配清掉 Linux 26 条平台失败；",
        "`cargo test --offline --lib` 目前 **712 passed / 0 failed**（**cloud-daily-20261227 轮 700 → 712**：F67 §5.5 item 可见性 `sema` 76→**86** + Unix 适配清掉 Linux 26 条平台失败并补 `btrack`/`conformance` 两条锁点；",
        "readme total", changes)


def main():
    apply = "--apply" in sys.argv[1:]
    texts = {k: p.read_text(encoding="utf-8") for k, p in FILES.items()}
    # This script synced the intermediate 712 state; the same round continued to F71 + constant
    # folding and finished at 714 (edited in place, see docs/RUNLOG.md cloud-daily-20261227). If the
    # docs already carry the final state this is a no-op instead of failing on the old anchors.
    if "714 passed" in texts["coverage"] and "**714 passed / 0 failed**" in texts["readme"]:
        print("NOOP cloud-daily-20261227 docs already at final 714")
        return 0
    originals = dict(texts)
    changes = []
    sync(texts, changes)
    changed = [k for k in FILES if texts[k] != originals[k]]
    if not changed:
        print("NOOP cloud-daily-20261227 doc numbers already synced")
        return 0
    for k in changed:
        print(("WROTE " if apply else "DRY   ") + FILES[k].name + " (" + ", ".join(changes) + ")")
        if apply:
            FILES[k].write_text(texts[k], encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
