# 云端每日贡献协议（CLOUD_DAILY）

本文件是**云主机班次**（豆包云端定时任务，每天一次）的任务真值源补充件；与 `docs/BACKLOG.md` §0 的固定协议叠加生效，
两者冲突时以本文件对云主机环境的覆盖条款为准（仅限环境/平台部分）。

对象：`infinity-lang` 的**编译型工具链**（INFY v2.0：词法/语法/宏/类型与所有权检查/C11 后端/IFBC/产物容器），
**不是**旧解释型版本。工作树：`/home/user/work/projects/infinity-lang`，分支 `toolchain`。

## 1. 每日目标

- **当日贡献约 1000 行**：`src/`、`runtime/`、`tests/`、`conformance/`、`examples/`、`scripts/` 里的代码与测试
  （新增 + 修改，`git diff --numstat` 口径）。文档与 `docs/RUNLOG.md` 的记账行**不计入** 1000 行。
- 1000 行必须是**真实贡献**：语法糖（desugar / 前端糖）、编译器优化（sema / codegen / ifbc / btrack）、
  实验（新特性、新诊断、新测试夹具）或平台适配。**禁止**灌水（死代码、复读注释、复制粘贴测试）。
- 一天可以包含**多个自足的小增量**（每个增量都要带测试、都能单独成立）；不要求一次做完一个巨型任务。

## 2. 工作优先级（项目所有者 2026-12-27 指示）

1. **平台通用部分优先**：`docs/BACKLOG.md` §1 里自上而下第一个未打勾的通用任务（目前从 **F67** 起）、
   编译器优化、语法糖、实验性增量。通用 = 不依赖任何宿主 OS 的语义与实现。
2. **平台适配其次**：Unix / Linux 适配在云机上直接做（云机就是 Linux）；Windows（NT）适配**不碰**，
   除非用户当轮明确要求。宿主相关代码必须用 `cfg` / 宏隔离，不得为了 Linux 删掉 NT 路径。
3. 若通用任务被外部条件卡住，按 `docs/BACKLOG.md` §0 第 2 步记下卡点，跳到下一个可做的通用项。

### 云机当前基线（2026-12-27 首次上云实测；同日 cloud-daily-20261227 轮清到 0 失败）

- 首次上云实测：`cargo check --offline --lib -j 1` exit 0；`cargo test --offline --lib -j 1` **674 passed / 26 failed**
  （Windows 基线 700/0，CI 只有 Windows runner）。
- 26 条失败的真实根因（2026-12-27 复核，早先“能力表按 Windows 分隔符”的判断不准确）：
  1. 构建期 Python：云机默认 `python3` 是 3.12，而工具链只随版本发 3.13 / 3.14 能力表；且 uv 的
     3.14.0rc1 尚未冻结 `.pyc` magic（3625 ≠ 表里的 3627）。**已在用户目录装好 CPython 3.14.11**
     （`~/.local/bin/python3.14`，正式版，magic 3627），`btrack::find_python()` 改为优先选择
     “正式版且能力表随版本发布”的解释器，再退回 `python`/`python3`。
  2. `runtime/infy_rt.c` 缺 `<stddef.h>`（mingw 传递包含、glibc 不包含）⇒ `offsetof(InfyEnvSnapshot, …)` 编不过；
     Linux 链接还需要 `-lm`（`fmod`/`fmodf`）且不能传 PE 专用 `-Wl,--no-insert-timestamp`（改为
     `-Wl,--build-id=none`）。
  3. conformance 的 `2-lexical-0007` 硬编码 `//infy:build windows`，Linux 上两条约束都为假；运行器新增
     `@HOST_OS@` 占位符（同 `@PY_MINOR@` 的思路）。
- 清掉后基线：cloud-daily-20261227 收尾 **714 passed / 0 failed**（Windows 口径下 F67 的 10 条 `sema` 锁点 + 2 条 Unix 适配锁点也应在
  Windows 通过）；cloud-daily-20261228 开工实测 **714 passed / 0 failed**，收尾 **719 passed / 0 failed**；cloud-daily-20261229 收尾 **726 passed / 0 failed**；cloud-daily-20261230 收尾 **738 passed / 0 failed**；若某轮在云机发现新失败，不得让它比上一轮多。
- 2026-12-28 云机环境补充：`runtime/test_rt.c` 用 `_POSIX_C_SOURCE=200809L` 暴露 glibc 的 `nanosleep`，并包装 `freopen`/`fread`
  返回值，使 `gcc -std=c11 -O1 -Wall -Wextra` 编译零告警；`scripts/f18-dump-compare.sh` 在 Linux/Darwin 链接加 `-lpthread -lm`。
  C harness 当前基线 **32500 assertions / 0 failures**（cloud-daily-20261230 加入 `infy_focus_count_named` 4 条断言；cloud-daily-20261229 加入 Unix `process_exec` EOF/超时回归用例；ci-hotfix-20261229 加入 Windows 自路径 NUL 终止回归用例）（`gcc -std=c11 -O1 -Wall -Wextra runtime/infy_rt.c runtime/test_rt.c -o target/scratch/rt_tests -lpthread -lm`）。
- 规矩：**每轮离开时不得让失败数变多**；修 Linux 基线属于第 2 优先级（Unix 适配），修一条勾一条。

## 3. 每一轮的固定步骤（云主机版）

0. **环境**：`export PATH="$HOME/.cargo/bin:$PATH"`（cargo/rustc 1.x 在此目录）；仓库零第三方依赖，
   所有 cargo 命令加 `--offline -j 1`（云机 2 核 4 GB，别开并行编译）。gcc 11.4、python3、git 可用；**没有 `pwsh`**，
   所以用 `scripts/cron-lock.sh` / `scripts/push-branch.sh`（`.ps1` 是 Windows 本机用的，不要改它们）。
1. **抢锁**：`bash scripts/cron-lock.sh acquire --job cloud-daily-<YYYYMMDD>`。
   退出码 **10** ⇒ 别的班次持有锁 ⇒ 本轮**零写入**直接结束，只回一句“检测到 cron.lock，本班次让路”。
2. **读**：`docs/BACKLOG.md`（§0、§1、§2 当前指针）、`docs/RUNLOG.md` 末尾 20 行、`docs/status.md` 摘要。
   经验库在 Windows 本机，云机上没有；踩到的坑写进 `docs/RUNLOG.md` 本轮行。
3. **规划当日 1000 行**：按第 2 节优先级拆成 2–5 个自足增量，写进本轮工作清单（可放临时文件，不入库）。
4. **做**：每个增量 = 实现 + 测试 + 实测数字。改动平台相关代码时同时自查另一平台路径没被删。
5. **验证**（每个增量收尾都跑）：
   - `cargo check --offline --lib -j 1`（0 error / 0 warning 为常态）
   - `cargo test --offline --lib -j 1`（失败数不得高于本轮开工时的基线）
   - 动了 C 运行时/IFBC：跑对应 harness（见 `README.md` 与 `docs/RUNLOG.md` 最近几轮的验收命令）
   - 改了文档数字：`python3 scripts/check-doc-numbers.py`
6. **记账**：勾掉 `docs/BACKLOG.md` 对应 `[x]`（附实测证据，不写没跑过的数字）；`docs/RUNLOG.md` 追加一行
   （班次名 `cloud-daily-<YYYYMMDD>`，日期，做了什么，验收命令与输出，下一任务）。
7. **提交**：`git add` 只加自己本轮的文件，`git commit`（信息风格照旧：`feat(scope): …` / `fix(scope): …` / `docs: …`）。
   实现与记账可以同一提交。
8. **推送**：`bash scripts/push-branch.sh toolchain`（只推 `toolchain`；`main`/`master` 硬拒；绝不 force）。
   结果以 `logs/push-branch.log` 的 VERIFY 行为准，未确认就如实写进 RUNLOG，下一轮再推，不循环重试。
9. **放锁**：`bash scripts/cron-lock.sh release --job cloud-daily-<YYYYMMDD>`，再 `status` 复验输出 `lock: none`。
   失败路径也要放锁（`trap` 或手动补放）。

## 4. 禁止事项（沿用 BACKLOG §0 与 scripts/README.md，云机同样适用）

- 禁止强推、禁止改已推送历史、禁止动 `main`/`master`、禁止删远端分支；
- 禁止删除仓库与 `target/` 之外的任何用户文件；不动机器级系统配置；
- 禁止把没跑过的数字写进任何文档；禁止在文档里声称未实现的功能已实现；
- 禁止碰 Windows/NT 专属适配（除非用户当轮明确要求）；
- 禁止为凑 1000 行写无效代码或放宽断言。

## 5. 当日回报格式（给用户看）

- 今日贡献行数：`git diff --numstat <开工 HEAD>..HEAD` 按目录汇总的代码行合计；
- 完成了什么：通用部分（语法糖/优化/实验/BACKLOG 任务）与 Unix 适配各列几条；
- 测试：开工与收尾的 `passed/failed` 数字、check 告警数；
- 提交与推送：短 SHA、`push-branch.log` VERIFY 结论；被卡住或没到 1000 行如实说明原因。