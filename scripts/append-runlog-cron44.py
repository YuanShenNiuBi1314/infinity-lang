#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""cron-44 轮：向 docs/RUNLOG.md 追加本轮那一行（§0.0：改文件走脚本；§0.4：数字必须来自命令输出）。

幂等 = 先查表里有没有 `| cron-44 |` 这一行，有就 SKIP（重跑不减反增是 F15 轮那个坑，这里从源头挡住）。
字节级读写 + CRLF 计数守卫（RUNLOG.md 本机是纯 LF）。日志进 logs/append-runlog-cron44.log。
"""
import sys, pathlib, datetime

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

REPO = pathlib.Path(__file__).resolve().parent.parent
LOG = REPO / "logs" / "append-runlog-cron44.log"
RUNLOG = REPO / "docs" / "RUNLOG.md"

MARK = "| cron-44 |"

ROW = (
    "| cron-44 | 2026-10-19 11:49 抢锁（`prod-loop-44`，TTL 45min；12:02 同名 RENEW 一次，"
    "`-Action status` 复见 `job=prod-loop-44 taken=2026-10-19 12:02:06`；收尾 release + status = `lock: none`） | "
    "**本轮 = BACKLOG §2 指针 ① 的欠账（现算 + 回查 + 换数）+ 三条现状假账更正；零 Rust / 零 C 改动** —— "
    "① 欠账现算 = **0**：`git fetch origin toolchain` 后 `origin/toolchain` = 本地 HEAD = `6d8413b`、"
    "`git log origin/toolchain..HEAD` 为空 ⇒ 上一轮已推出去，本轮**无需补推**（这是 cron-43 指针 ① 的第一格）。"
    "② 覆盖 F18 交付树的 run **#29**（`39188640130`，head `6d8413b`，起于 `2026-10-19T02:09:37Z`）= "
    "**completed / success**，步 3-12 逐条 `success`；日志取回本机 `target/scratch/run29.log`（1073 行，"
    "`FAILED`/`panicked` 命中 **0** 处）读实数：步 7 **619 passed / 0 failed**、步 8 `cargo check --offline --lib` "
    "**告警数 = 0**、步 9 两份 `.c` **0 告警**、步 10 rt **32387 assertions, 0 failures**、步 11 两条 IFBC 各 "
    "**180 asserts, 180 pass, 0 FAIL** 且 `cmp stubs.out real.out` 无差异、步 12 tour 产物 **227713**"
    "（宿主镜像 226562 + blob 1087 + 段尾 64；`run` stdout **0** 字节 / `test` stdout **42** 字节 / "
    "`--verify-reproducible` 两份都 227713；C11 12512）；runner `gcc` 仍 **15.2.0**（同一份日志）⇒ "
    "**F18 的远端判据到此关闭，下一轮不要重复回查**。③ 换数走新脚本 `scripts/sync-doc-numbers-cron44.py`"
    "（4 条规则只动 README 的 runner 侧那三处 + 步 7/8/10 那行；本机 205060 未变 ⇒ 不进规则）："
    "干跑 **4 HIT** ⇒ `--apply` = `WROTE README.md（32717 -> 32901 字节，CRLF 计数 192 未变）` exit **0** ⇒ "
    "重跑 **4 ALREADY**（真幂等，exit 0）⇒ `python scripts/check-doc-numbers.py` **exit 0**。"
    "④ 取活实测：F17 仍 `[ ]`（`target/release/infy.exe check target/scratch/f17/probe` = **exit 2 + 2 条** "
    "`E-0101 未声明的标识符 std` + `E-0110 类型 <invalid> 没有方法 lock` ⇒ ②格照旧被 **F70** 挡）；按 §1 顺延 **F19** "
    "⇒ **(b) 其实已满足**（出路 = 偏差 **D-35(c)**，代码落点 `src/cli.rs:996`，锁点单跑 "
    "`cargo test --offline --lib -j 1 run_refuses_flags_it_cannot_honour` = **1 passed / 0 failed**（618 filtered out）），"
    "**(a) 差两格**：绑定面 = **F40**，且规范压根没给 stdout 的 `Writer` 构造入口（`grep -c Writer spec` 只 **1** 行 = "
    "§10.11 那句本身、没有 `### 10.x std.io` 小节、`std.io.log` 只在 spec:1192/2489 出现、STD 表 68 行里 `std.io.*` **0** 行）"
    "⇒ F19 保持 `[ ]`，两条判据写进条目批注。**据此把下一轮的取活改成 F40**：它按 §1 自上而下排在 F70/F71 **之前**，"
    "又同时是 F17②/F19(a)/F70 三条的上游 ⇒ 做它不是插队。⑤ 顺带平掉两条假账（`scripts/annotate-backlog-cron44.py`，"
    "干跑 3 HIT ⇒ `--apply` WROTE BACKLOG（401289 -> 406384 字节，CRLF 0 未变）exit **0** ⇒ 重跑 3 ALREADY）："
    "**F65** 原句「`stdlib.rs` 签名表里只有 `std.fmt.fmt` 一行 ⇒ `write_fmt` 无表行」已过期（`src/stdlib.rs:89` 现在"
    "有 `std.fmt.write_fmt` 表行，只是 `native: None`；`fmt_dynamic` 确实仍只在 help 文本里）；"
    "**F19** 的 (b) 那一格从「待做」改判「已由 D-35(c) 记录」。 | "
    "`git fetch origin toolchain` / `git rev-parse --short origin/toolchain` / `git log --oneline origin/toolchain..HEAD` / "
    "`gh api …/actions/runs?per_page=6` / `gh api …/actions/runs/39188640130/jobs` / "
    "`gh run view 39188640130 --job 117856329279 --log > target/scratch/run29.log` / `grep -c \"FAILED\\|panicked\"` / "
    "`grep -oE \"test result: ok. [0-9]+ passed; [0-9]+ failed\"` / `grep -o \"告警数 = [0-9]*\"` / "
    "`grep -oE \"[0-9]+ assertions, [0-9]+ failures\"` / `python scripts/sync-doc-numbers-cron44.py [--apply]` / "
    "`python scripts/annotate-backlog-cron44.py [--apply]` / `python scripts/check-doc-numbers.py` / "
    "`target/release/infy.exe check target/scratch/f17/probe` / `cargo test --offline --lib -j 1 run_refuses_flags_it_cannot_honour` / "
    "`cargo check --offline --lib -j 1` / `cargo test --offline --lib -j 1` | "
    "开工 **619 passed / 0 failed** + check 0/0 ⇒ 收尾 **619 / 0** + check 0/0（**未退化，本轮零代码改动**）；"
    "远端 #29 实数见上（全部取自那份 1073 行日志）；README 换数 4/4、BACKLOG 批注 3/3、两个脚本重跑各 0 命中并 exit 0；"
    "`check-doc-numbers.py` **exit 0**；F17 探针 **exit 2**；锁点 **1 passed**；"
    "`git status --porcelain` 在 `git add` 后逐条确认只含本轮 4 个路径 | "
    "**下一轮 = ① 现算欠账**（本笔交付只推一笔；覆盖它的 run 回查挂再下一轮，`cancelled` ≠ 红）"
    "**② 取 F40**（正主 `src/cli.rs:330` 的 `pkg::ImportSource::Std => {}` 空臂 + `stdlib::STD` 在本文件外零消费者；"
    "验收 = `import \"std/fs\" as fs;` + `fs.read_to_str(…)` 的 module 在 `infy check` **exit 0**，"
    "成对锁点 = `std.net` 三条仍按 **D-50(b)** 显式拒绝、不许因接绑定而假成功；"
    "改时必须把 `cli::tests::a_std_package_call_is_refused_and_never_faked` 的期望码集与 D-50(b) 一起改，"
    "不许只放宽测试）**③ 还欠**：三条变异探针（`Bad::EnvTableEscapesBlob`/`infy_art_env_check`/`infy_lock_acquire`，"
    "形状照 `scripts/f16-mutation-probe.py`）、F68 码号回核脚本化、F53 前进守卫全量清点、F63 形状其余调用点。"
    "**措辞红线不变**：不许写「锁键声明已被真程序校验」（表仍恒空）、不许写「两侧段表判据等价」（F71）、"
    "不许写「INFY 程序已能写 stdout」（F19(a) 未做，tour 的 `run` stdout 今天仍是 0 字节） |\n"
)


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    before = RUNLOG.read_bytes()
    text = before.decode("utf-8")
    lines = text.split("\n")
    already = any(l.startswith(MARK) for l in lines)
    if already:
        verdict, after = "ALREADY（`| cron-44 |` 已存在 ⇒ 不重复追加）", before
    elif not text.endswith("\n"):
        verdict, after = "FAIL（文件末尾没有换行，追加会拼行）", before
    else:
        verdict = "APPEND"
        after = (text + ROW).encode("utf-8")
    crlf_b, crlf_a = before.count(b"\r\n"), after.count(b"\r\n")
    eol_ok = crlf_b == crlf_a
    if apply and verdict == "APPEND" and eol_ok:
        RUNLOG.write_bytes(after)
    body = "%s rows_before=%d rows_after=%d bytes %d -> %d CRLF %d -> %d (%s)" % (
        verdict, sum(1 for l in lines if l.startswith("| ")),
        (sum(1 for l in after.decode("utf-8").split("\n") if l.startswith("| "))),
        len(before), len(after), crlf_b, crlf_a, "行尾未变" if eol_ok else "行尾被改写")
    LOG.parent.mkdir(exist_ok=True)
    with open(LOG, "a", encoding="utf-8", newline="\n") as f:
        f.write("%s  %s\n%s\n" % (stamp, "APPLY" if apply else "DRYRUN", body))
    print(("APPLY" if apply else "DRYRUN") + " " + body)
    return 0 if (verdict.startswith(("APPEND", "ALREADY")) and eol_ok) else 1


if __name__ == "__main__":
    sys.exit(main())
