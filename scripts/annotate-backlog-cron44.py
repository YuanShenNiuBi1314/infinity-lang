#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""cron-44 轮：把本轮实测到的三条事实写进 docs/BACKLOG.md（§0.0：批量改文件走脚本）。

三处改动，只动 BACKLOG.md，不动代码、不动产物：
  R1 = F65 的现状句更正：`std.fmt.write_fmt` **已经有表行了**（`native: None`，`src/stdlib.rs:89`），
       原文"签名表里只有 std.fmt.fmt 一行 ⇒ write_fmt 无表行"从 F15 之后就是假账。
  R2 = F19 的批注：(b) 那一半其实已经满足（D-35(c) + `cli.rs:996` + 锁点单跑 1 passed），
       (a) 被两格顶住（F40 的绑定面 + 规范没有 stdout 的 `Writer` 构造入口）。
  R3 = §2 顶部插 cron-44 的指针块。

四条硬规矩：① 默认干跑，`--apply` 才写盘；② 幂等 —— 每条规则先看"新串是否已在"，已在就报 ALREADY，
       旧串命中而新串也已在 = 规则写错（锚点式规则的新串必然含旧串），以"新串已在"优先；
  ③ 动作与结果追加进 `logs/annotate-backlog-cron44.log`，任何一条不符预期退非 0；
  ④ 字节级读写 + 改前改后 CRLF 计数必须相同（BACKLOG.md 本机是纯 LF：3275 行 / 0 个 CRLF）。
"""
import sys, pathlib, datetime

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

REPO = pathlib.Path(__file__).resolve().parent.parent
LOG = REPO / "logs" / "annotate-backlog-cron44.log"

F65_OLD = """现状：`stdlib.rs` 的签名表里只有 `std.fmt.fmt` 一行（映射到
      `infy_fmt_run`），`fmt_dynamic`/`write_fmt` 既无表行、无运行时入口（`infy_rt.h` 也没有对应函数），"""

F65_NEW = """现状（cron-44 轮复核，原句对 `write_fmt` 已是假账）：`std.fmt.fmt` 有表行且映射到 `infy_fmt_run`
      （`src/stdlib.rs:88`），`std.fmt.write_fmt` **也有表行了**、但 `native: None`（`src/stdlib.rs:89`）；
      `fmt_dynamic` 仍无表行（全仓只在 help 文本里：`src/codes.rs:725`、`src/sema.rs:2213-2214`）；
      `grep -n "write_fmt\\|Writer" runtime/infy_rt.h` = **0 命中** ⇒「无运行时入口」这一句仍然成立，
      `E-0181` 的 help 因此依旧指向一个不存在的东西（本条保持 `[ ]`，改的只是现状描述）。"""

F19_NOTE = """      **cron-44 轮批注（2026-10-19，数字全部本轮实测；本条保持 `[ ]`）：(b) 已满足，(a) 被两格顶住。**
      (b) 的出路那一格就是 **D-35(c)**（「`--arg`/`--feature` 没有任何消费者，显式拒绝（exit 1）而不是静默忽略」），
      代码落点 = `src/cli.rs:996` 的拒绝循环，锁点 = `cli::tests::run_refuses_flags_it_cannot_honour`：
      `cargo test --offline --lib -j 1 run_refuses_flags_it_cannot_honour` ⇒ **1 passed / 0 failed**（618 filtered out）。
      (a) 差两格，都不是一个班次能收尾的：
      ① **绑定面 = F40** —— 本轮复跑 `target/release/infy.exe check target/scratch/f17/probe`，仍是
      **exit 2 + 2 条**（`E-0101 未声明的标识符 std`、`E-0110 类型 <invalid> 没有方法 lock`）⇒ 任何 `std.<包>.<项>`
      的写法都到不了 `stdlib.rs` 的表，「定一条 stdout 通道」必须先有 F40；
      ② **规范没给 stdout 的 `Writer` 构造入口** —— `grep -n "Writer" spec/infinity_lang_spec.md` 只命中 **1** 行
      （就是 §10.11 的 `write_fmt(w: &mut Writer, ...)` 那一行本身），没有 `### 10.x std.io` 小节；`std.io.log`
      只出现在 §7.7.1 第 4 项（spec:1192）与附录映射表（spec:2489），而 STD 表（`grep -c StdItem src/stdlib.rs` = **68**）
      里 `std.io.*` 有 **0** 行 ⇒ 发射之前要按硬约束 (c) 自己裁一条通道并记偏差，这一格与 **F65** 同族。
      **下一格从 F40 起手**：它同时是 F17②、F19(a)、F70 三条的上游，而它按 §1 自上而下排在 F70/F71 **之前**
      ⇒ 做 F40 不是插队，而是把这三条从「假性卡住」里解出来。"""

POINTER = """> **cron-44 轮收尾（2026-10-19）：本轮交付 = 指针 ① 的欠账（回查 + 换数）+ 三条现状更正；F17/F19 保持 `[ ]`；本段取代上面 F18 轮那段的「下一轮」** ——
> **① 已兑现**：欠账现算 = **0**（`git fetch origin toolchain` 后 `origin/toolchain` = 本地 HEAD = `6d8413b`，
> `git log origin/toolchain..HEAD` 为空 ⇒ 上一轮已推出去，本轮无需补推），覆盖 F18 交付树的 run **#29**
> （`39188640130`，push `6d8413b`，起于 2026-10-19T02:09:37Z）= **completed / success**，步 3-12 逐条 `success`。
> 数字全部读自本机 `target/scratch/run29.log`（1073 行，`FAILED`/`panicked` 命中 **0** 处）：步 7 **619 passed / 0 failed**、
> 步 8 `cargo check --offline --lib` 告警 **0**、步 9 两份 `.c` **0 告警**、步 10 rt **32387 assertions, 0 failures**、
> 步 11 两条 IFBC 各 **180 asserts / 180 pass / 0 FAIL** 且 `cmp stubs.out real.out` 无差异、
> 步 12 tour 产物 **227713**（宿主镜像 226562 + blob 1087 + 段尾 64；`run` stdout **0** 字节 / `test` stdout **42** 字节 /
> `--verify-reproducible` 两份都 227713；C11 12512）。runner 的 `gcc` 仍是 **15.2.0**（同一份日志可查）⇒ README 那句口径不改。
> **换数走 `scripts/sync-doc-numbers-cron44.py`**（4 条规则：run 号那行、步 7/8/10 那行、步 11/12 那行、宿主 `cc` 那句里的 runner 数；
> 本机数 205060 本轮不变 ⇒ 不进规则）。干跑 4 HIT ⇒ `--apply` WROTE README.md（32717→32901 字节，**CRLF 计数 192 未变**）
> ⇒ 重跑 4 ALREADY（真幂等）⇒ `python scripts/check-doc-numbers.py` **exit 0**。
> **② 取活实测**：F17 仍 `[ ]`（探针复跑 = **exit 2 + 2 条** `E-0101`/`E-0110` ⇒ ②格仍被 F70 挡）；顺延 F19
> ⇒ (b) 已由 D-35(c) 记录并单跑锁点 **1 passed**，(a) 需要两格且第①格 = **F40**（判据、grep 数都写在 F19 条目的 cron-44 批注里）。
> **③ 本轮据此把「下一轮该取哪条」改成 F40**：它排在 F70/F71 之前，不是插队；F19(a) 的第二格（stdout 通道本身）
> 要等绑定面通了才谈得上发射，且发射前先裁一条偏差（§10 没有 `std.io` 小节，STD 表 0 行 `std.io.*`）。
> **④ 还欠着（本轮没做，别当已做）**：`Bad::EnvTableEscapesBlob`、`infy_art_env_check`、`infy_lock_acquire` 三条声明校验的
> **变异探针**仍未证红（形状照 `scripts/f16-mutation-probe.py`）；F68（§1 引用的码号回核到 `codes.rs`）、F53 的前进守卫清点、
> F63 形状其余调用点照旧欠。**⑤ 措辞红线不变**：不许写「锁键声明已被真程序校验」（表仍恒空）、不许写「两侧段表判据等价」（F71）。
> **基线（本机 `-j 1`）**：开工 **619 passed / 0 failed**、`cargo check --offline --lib` **0 error / 0 warning** ⇒ 收尾同数
> （本轮零 Rust / 零 C 改动 ⇒ 产物字节不变，不触发本机数换数）。"""

ANCHOR_F20 = "- [ ] F20 **运行时的 §9.2 报告读不到源行**"
ANCHOR_PTR = "## 2. 当前指针\n\n"

RULES = [
    ("docs/BACKLOG.md", F65_OLD, F65_NEW, 1),
    ("docs/BACKLOG.md", ANCHOR_F20, F19_NOTE + "\n\n" + ANCHOR_F20, 1),
    ("docs/BACKLOG.md", ANCHOR_PTR, ANCHOR_PTR + POINTER + "\n\n", 1),
]


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines, fails = [], 0
    cache = {}
    for rel, old, new, expected in RULES:
        if rel not in cache:
            cache[rel] = (REPO / rel).read_bytes()
        data = cache[rel]
        ob, nb = old.encode("utf-8"), new.encode("utf-8")
        hits = data.count(ob)
        new_hits = data.count(nb)
        if new_hits >= 1:
            verdict = "ALREADY"
        elif hits == expected:
            verdict = "HIT"
            cache[rel] = data.replace(ob, nb, 1)
        else:
            verdict = "MISS(%d)" % hits
            fails += 1
        lines.append("%s %s  <<%s>>" % (verdict, rel, old[:48].replace("\n", "\\n")))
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
