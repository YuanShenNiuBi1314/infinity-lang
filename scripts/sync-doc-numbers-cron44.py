#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""cron-44 轮的文档数字换数（BACKLOG §2 指针 ①：把「最新一条远端实录」换成覆盖 F18 交付树的 run #29）。

为什么脚本化而不是手改：同一份远端数字在 README 里写了三遍（run 号与 push、步 10 的 rt 断言数、
步 12 的产物字节 + 宿主 cc 那句里的同一个数），漏改一处就是假账 —— 这个坑在 F14/F15/F16/F17/F18
各复现过一次，`scripts/check-doc-numbers.py` 只查覆盖率表那三组数，管不到远端实录。

四条硬规矩（§0.0）：① 默认干跑，只有 --apply 才写盘；② 幂等（旧串 0 命中且新串已在 ⇒ ALREADY 通过，
其余 0 命中一律 MISS 并退非 0）；③ 动作与结果追加进 logs/sync-doc-numbers-cron44.log；
④ 字节级读写：README.md 在本机是 CRLF 检出（192 个 CRLF），改前改后 CRLF 计数必须相同。

数据来源（不是引用上一轮）：`gh run view 39188640130 --job 117856329279 --log` →
target/scratch/run29.log（1073 行），逐条 grep 出的实数。
"""
import sys, pathlib, datetime

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

REPO = pathlib.Path(__file__).resolve().parent.parent
LOG = REPO / "logs" / "sync-doc-numbers-cron44.log"

# (相对路径, 旧串, 新串, 期望命中数)
RULES = [
    # 1) run 号那一行：#28（af8860d = F17 的树）→ #29（6d8413b = F18 的树）。
    ("README.md",
     "**最新一条远端实录（F18 轮回查）**：run #28（`39181242747`，push `af8860d` = F17 的交付树）= **success**，",
     "**最新一条远端实录（cron-44 回查）**：run #29（`39188640130`，push `6d8413b` = F18 的交付树）= **success**，", 1),
    # 2) 步 7 / 步 8 / 步 10：rt 32382 → 32387，并把步 8 的告警实数写进去（这句原本没写）。
    ("README.md",
     "步 3-12 逐条 `success` ⇒ 步 7 = **619 passed / 0 failed**、步 10 = rt **32382 assertions, 0 failures**、",
     "步 3-12 逐条 `success` ⇒ 步 7 = **619 passed / 0 failed**、步 8 `cargo check --offline --lib` 告警 **0**、"
     "步 10 = rt **32387 assertions, 0 failures**、", 1),
    # 3) 步 11 / 步 12：产物 226689 → 227713（宿主镜像 225538 → 226562，blob 1087 与段尾 64 不变）。
    ("README.md",
     "步 11 = IFBC 两条链各 **180 asserts, 180 pass, 0 FAIL**、步 12 tour 产物 **226689**"
     "（宿主镜像 225538 + blob 1087 + 段尾 64）",
     "步 11 = IFBC 两条链各 **180 asserts, 180 pass, 0 FAIL** 且 `cmp stubs.out real.out` 无差异、"
     "步 12 tour 产物 **227713**（宿主镜像 226562 + blob 1087 + 段尾 64；`run` stdout 0 字节 / "
     "`test` stdout 42 字节 / `--verify-reproducible` 两份都 227713）", 1),
    # 4) 宿主 cc 那句里的 runner 数（本机数 205060 本轮不变 ⇒ 不进规则）。
    ("README.md",
     "产 226689 字节，本机 MSYS2",
     "产 227713 字节，本机 MSYS2", 1),
]


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines, fails = [], 0
    cache = {}
    for rel, old, new, expected in RULES:
        ob, nb = old.encode("utf-8"), new.encode("utf-8")
        if rel not in cache:
            cache[rel] = (REPO / rel).read_bytes()
        data = cache[rel]
        hits = data.count(ob)
        if hits == 0 and data.count(nb) >= 1:
            verdict = "ALREADY"
        elif hits == expected:
            verdict = "HIT"
            cache[rel] = data.replace(ob, nb)
        else:
            verdict = "MISS(%d)" % hits
            fails += 1
        lines.append("%s %s  «%s»" % (verdict, rel, old[:56]))
    if apply:
        for rel, data in cache.items():
            p = REPO / rel
            before = p.read_bytes()
            if before == data:
                lines.append("SKIP %s（无字节变化）" % rel)
                continue
            crlf_before, crlf_after = before.count(b"\r\n"), data.count(b"\r\n")
            if crlf_before != crlf_after:
                lines.append("FAIL %s 行尾被改写 CRLF %d -> %d" % (rel, crlf_before, crlf_after))
                fails += 1
                continue
            p.write_bytes(data)
            lines.append("WROTE %s（%d -> %d 字节，CRLF 计数 %d 未变）"
                         % (rel, len(before), len(data), crlf_after))
    body = "\n".join(lines)
    LOG.parent.mkdir(exist_ok=True)
    with open(LOG, "a", encoding="utf-8", newline="\n") as f:
        f.write("%s  %s rules=%d fails=%d\n%s\n"
                % (stamp, "APPLY" if apply else "DRYRUN", len(RULES), fails, body))
    print(("APPLY" if apply else "DRYRUN") + " rules=%d fails=%d" % (len(RULES), fails))
    print(body)
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
