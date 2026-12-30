# INFY v2.0 生产总纲（BACKLOG）

本文件是**唯一的任务真值源**，给人看也给定时任务读。它模仿 R 项目那套生产方式：

- 每一轮只做**一个自足的小增量**，且必须带着测试与可复现的验收命令；
- 贡献者留下比来时更绿的树——**绝不允许把树弄坏后离开**；
- 一切主张以命令输出为准，不写没有证据的进度（R 的 `R CMD check` 文化：没跑过 = 没做）；
- 失败是一等公民：踩坑写进经验库（见 §0.4），下一轮先读它，别在同一个坑里摔两次；
- **发布与合并主干永远由人签字**，自动化只推自己的分支。

## 0. 每一轮的固定协议（定时任务必须遵守）

> **§0.0 风险操作一律走脚本**（项目所有者的明确要求：直接敲命令会频繁弹人工确认，脚本不会）。
> 凡涉及删除/移动文件、清理缓存、`git` 历史相关操作、改本机状态、批量改文件，**不得逐条直接执行命令**，
> 必须先在 `scripts/` 下写成一个脚本再运行，脚本四条硬规矩：
> ① **默认干跑**（不带 `--apply` 只打印将做什么）；② 幂等，可重复运行；③ 把动作与结果追加到
> `logs/<name>.log`，失败时退出码非 0；④ 改本机状态的是临时的——必须 `trap`/`finally` 恢复并核验
> （见经验库 restore-system-changes）。
> **脚本只是免掉确认弹窗，不是扩大权限范围**：仍然禁止强推、禁止动 `main`、禁止删除仓库外的用户文件、
> 禁止 `rm -rf` 仓库与 `target/` 以外的路径。用脚本做这些事属于违规，不做比做错好。
>
> **§0.0.1 跨任务锁（`cron.lock`，项目所有者指定）**：「先在项目根创建 lock 文件，其余定时任务见到 lock 静默放弃」。
> 本仓库有多个班次（生产循环、每日推送……）**共用同一个工作树**，并发写会互相踩 —— 已经发生过一次
> "A 班次 `git add -A` 把 B 班次的半成品一起提交"。四条规则：
> ① 任何班次**开工第一件事**是抢锁，且 **班次名一轮一个**（`prod-loop-<轮次>`、`daily-push-<序号>`，与 RUNLOG 的 `cron-NN` 同号）：
> `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/cron-lock.ps1 -Action acquire -Job prod-loop-38`（TTL 默认 45 分钟）。
> 固定名会让同名调用**互相认领与释放** —— 2026-10-18 手测复用 `daily-push` 就把真推送班的锁放掉了，
> 而脚本**不按 pid 判活**（`acquire` 是短命令，记下的 pid 在班次干活时必然已退出 ⇒ 那条判据永远不会真，比没有更坏）。
> ② 该命令退出码 **10 = 别的班次持有锁 ⇒ 本轮彻底静默放弃**：不读不写任何文件、不 `commit`、不跑 `cargo`、
> 不往 `docs/RUNLOG.md` 追加、**不删别人的锁**，只回一句"检测到 `cron.lock`，本班次让路"就结束。
> ③ 收尾**必须** `-Action release -Job <班次名>` 并用 `-Action status` 复验锁已释放；失败路径也要释放（脚本内 `finally`）。
> ④ 只有"超过 TTL"这一条允许抢锁，抢时把 `STEAL` 记进 `logs/cron-lock.log`；不许凭感觉判断"上一个应该早死了"。
> `cron.lock` 与 `logs/` 同级，**不入库**（见 `.gitignore`）。

0. **上锁**：开工第一件事执行 §0.0.1 的 `acquire`；退出码 **10** ⇒ 本轮零写入直接让路结束，连 `docs/RUNLOG.md` 都不追加。
1. **读**：`docs/BACKLOG.md`（本文件）、`docs/RUNLOG.md` 末尾 20 行、经验库
   `C:\Users\zhang\.qoder-cn\projects\F--infinity---INFY-DELIVERY-v0-1-0\memory\MEMORY.md` 及其索引到的条目。
2. **取活**：执行 §1 里**第一个未打勾**（`[ ]`）的任务，即"最近的地方"。不跳号、不挑肥拣瘦；
   若该任务被外部条件卡住（例如依赖的文件正被别的会话写），在 `docs/RUNLOG.md` 记一行原因，
   顺延取下一个任务，本轮结束时把卡住的任務留在 `[ ]` 状态。
3. **做**：改动 + 测试 + 跑该项的验收命令。命令输出与预期不符 = 未完成，不许勾 `[x]`。
4. **记**：向 `docs/RUNLOG.md` 追加一行
   `| 轮次 | 时间 | 做了什么 | 关键命令 | 结果(数字/exit) | 下一步 |`。
5. **沉淀**：遇到**重大失败**（把树弄坏、连续两轮无进展、发现规范级缺陷、破坏性数据风险）或
   **高价值失败**（一次坑解释了以后一类坑）时，写进经验库：新建/更新
   `…/memory/<kebab-case>.md`（front-matter 用 `type: project` 或 `feedback`），并在
   `…/memory/MEMORY.md` 加一条 ≤150 字符的索引行。**只写索引不写文件，或只写文件不更新索引，都算没做**。
   写之前先 grep 索引，能更新旧条目就别开新条目。
6. **交**：**只 `git add` 自己本轮改过的具体路径**，然后 `git commit`（一个增量一个提交，信息写清"改了什么/证据是什么"）。
   **禁止 `git add -A` / `git add .`**：本工作树是共享的，`-A` 会把别的班次未收敛的半成品一起提交进去（已发生过，
   见 §0.0.1）。`git add` 之后必须跑一次 `git status --porcelain`，逐条确认暂存区里**只有**自己的文件。
   推送走脚本 `scripts/push-branch.ps1`（本机没有 `pwsh`，用 `powershell.exe -NoProfile -ExecutionPolicy Bypass -File` 调）。
   **不动 `main`，不 rebase 别人的历史，不强推，不打 tag，不发布。**
   `github.com:443` 经常连不上（`api.github.com` 通），推送失败不重试轰炸：记进 RUNLOG，下一轮再推。
7. **禁**：向人提问（无人值守）、加第三方依赖（crates.io 被策略拦，工具链是 std-only 硬约束）、
   删除或覆写 `src/` 下别人正在写的文件、伪造测试结果、为过测试而放宽断言。
8. **放锁**：`cron-lock.ps1 -Action release -Job <本轮那个唯一名>`，再 `-Action status` 复验输出 `lock: none`。
   忘了放锁 = 给下一个班次挖了一条 45 分钟的死路，属于把树弄坏那一类。

## 1. 任务清单（自上而下执行，`[x]` 必须附证据）

### 阶段 A：止血 —— 让树可信

- [x] A1 主树 `cargo check --offline --lib` 零错误（提交 `725042a`：补 `ifbc.rs` 截断的 `mod tests` 括号、修 builder 移动后取 `marks`）
- [x] A2 `cargo test --offline --lib` 全绿。实测 **285 passed / 0 failed**（提交 `816ae92`；`cargo check --offline --lib` 0 error、51 warning；`infy check examples/tour` exit 0）。
      实际修掉的根因（每条有回归测试，细节见 `docs/status.md` 与 `docs/spec-deviations.md` D-13…D-16）：
      属性路径/参数名不接受保留字（`#[link(…, static = true)]` 整条被丢）、`impl Trait for Type` 丢掉 `Type`、
      `.` 后不接受保留字成员（`.link()`）、`macro_rules!` 首臂吞掉整条记号流（曾把宏打印成 `v {}` 假成功）、
      列表凭空双 `HardLine`（缩进空行破坏 rule 12）、struct/enum/match 列表丢逗号、注释归属由单调游标改为按字节区间、
      `@embed` 闭包前多空行与参数被拆行、`where` 粘连、`for` 多加括号、链续行绝对 8 列、RI 旗帜宽度、`is.dyn T` 反汇编形态。
      附带发现（未修，见 D4）：Rust/C 的 IFBC **操作数个数**不一致。
- [x] A3 把 `docs/status.md` 与 `README.md` 的覆盖表更新成与 A2 实测一致（不许留旧数字）。
      主数字（285 passed / 0 failed、check 0 error/51 warning、tour exit 0）与**非计数断言**都已对回证据：本轮把
      `cargo test --offline --lib` 重新分组计数（`lexer` 79 · `derive` 57 · `fmt` 39 · `macro_expand` 35 · `toml` 15 ·
      `sha256` 12 · `borrow` 11 · `codes` 9 · `base64` 7 · `parser` 5 · `ifbc` 5 · `cli` 5 · `stdlib` 4 · `diag` 2 = 285），
      C 侧用 `gcc -std=c11 -O1 -Wall -Wextra runtime/infy_ifbc.c runtime/infy_dyn.c runtime/test_ifbc.c runtime/test_ifbc_stubs.c`
      跑出 `IFBC harness: 79 asserts, 79 pass, 0 FAIL`（exit 0），CLI 退出码逐条实测（check 0 / build 6 / run·test·doc·ifbc·conformance 1 /
      fmt --check 脏时 2 / artifact info 非产物 7 / init 0）。
      核对出的**文档谎报**已改正：§11 `HostApi`（`src/host.rs` 是 1 行占位）此前被标 ✅；§7.4/§7.3 产物、§7.8/附录 D IFBC、
      §9.2 金样、§9.4 `--diag-json`、§10、§4、§5、§3"全产生式"、运行时均降级为 🟡/⬜ 并写明证据类别；
      README 目录树里不存在的 `tests/` 已删；README 指向的 `docs/coverage.md` 此前**根本不存在**，现已建成逐条款"实现 × 证据"矩阵。
      遗留：A3 期间发现的两条真实缺陷登记为 F5/F6，零单测模块的补测登记为 A4。
      证据提交：`4244458`（README/status/coverage/BACKLOG/D-17），RUNLOG 行在紧随其后的提交里。
- [x] A4 给**零单测模块**补独立回归测试：`src/sema.rs`（§4 类型检查、`E-0101` 内建构造、`E-0110` 字面量取型、
      `E-0301` 的三条 `goto` 越界路径）、`src/pkg.rs`（清单/MVS/lock/dirhash）、`src/borrow.rs` 的 `E-0121`。
      理由（A3 核对结论）：阶段 A 修掉的十个缺陷里绝大多数只有"`infy check examples/tour` exit 0"这一条端到端证据，
      回归网是空的 —— 改坏 `sema.rs` 现在不会有测试变红。
      验收：`cargo test --offline --lib` 里 `sema::tests` + `pkg::tests` 合计 ≥ 20 项，且每项能单独指出它锁住的是哪条条款。
      实测：`sema` **22** + `pkg` **19** = **41 项**（≥20 ✔），另补 `borrow` 的 `E-0121` **4 项**与配套的 `parser` **2 项**；
      `cargo test --offline --lib` **332 passed / 0 failed**（基线 285/0），`cargo check --offline --lib` 0 error / 51 warning，
      `infy check examples/tour` 仍 exit 0，`(cd examples/tour && infy fmt --check)` 仍 exit 2，C 侧 `79 asserts, 79 pass, 0 FAIL`。
      每项的条款写在测试的 doc comment 里（`§4.1`/`§4.2`/`§4.3`/`§4.6`/`§2.8`/`§4.13 规则 7`/`§8.2`/`§8.4`/`§5.2`/`§5.3`/`§5.7`/`§5.8`/`§4.3+UB-006`）。
      新测试一上手就红的 4 条不是测试写错，而是真实缺陷，已修并各自带回归测试（细节见 `docs/status.md` 的 A4 一节）：
      (1) `start(chain = C, node = "a")` 整条解析失败（参数名位置只接受 `Ident`，`chain` 是 §2.4 保留字）→ `E-0800`/`E-0801` 永不触发；
      (2) `E-0120` 永不触发（§3.5 把 `x = 2` 解析成赋值**表达式**，检查却写在 `parser.rs` 无产生式的 `StmtKind::Assign` 分支里）；
      (3) §4.6 `env.x` 报假 `E-0101`、写 `env` 的 `E-0140` 永不触发（判定只写在 `check_path` 的 `::` 形式里）；
      (4) 嵌套泛型 `Arc<Mutex<u32>>` 令解析器 **panic（`usize` 减法下溢）** —— `generic_args` 的 `depth -= 2` 与递归内层冲突，改为 `closer_debts` 记账。
      两条未修只登记：`E-0043` 的未知后缀分支不可达（实际报 `E-0053`，偏差 D-18）、`E-0121` 判据低估数值绑定（偏差 D-19 / 新任务 F7）。

### 阶段 B：运行时可测（C 侧）

- [x] B1 `runtime/infy_rt.c` 的测试 harness 补齐（上一轮子任务在写 harness 时被截断）。
      验收：`gcc -std=c11 -O1 -Wall -Wextra runtime/infy_rt.c runtime/test_rt.c -o rt_tests && ./rt_tests` 全通过。
      实测：收敛后 **32303 assertions, 0 failures**，exit 0，编译 **0 error / 0 warning**（输出二进制写在 `target/scratch/`）。
      回归基线全部复跑未退化：`cargo test --offline --lib` **332 passed / 0 failed**、`cargo check --offline --lib`
      0 error / 51 warning、`infy check examples/tour` exit 0、`(cd examples/tour && infy fmt --check)` exit 2（F6 未裁决）、
      IFBC 侧 `79 asserts, 79 pass, 0 FAIL` exit 0。
      harness 自身从未编译过，修掉的测试错误：`&LOC(...)` 对已返回指针的函数再取地址（83 处）、
      把无 NUL 结尾的 `InfyString` 当 C 串比较（7 处，新增 `cstr()` helper）、§4.12 恒等式那条断言写反（56 项假失败）、
      `test_map` 提前 drop 后又迭代同一张表（use-after-free + double free = 段错误）、
      `std.fs` 用例往 mode `"w"` 的 1 字节缓冲里写 18 字节（堆越界）、VecMap 槽位断言取错偏移、
      §9.2 同一串同时被断言"存在"与"不存在"、`golden_perm`/`xxh64("")` 两个**无推导的编造常数**
      （改用独立推导值：`0xEF46DB3751D8E999` 与 `{7,9,10,1,6,3,11,8,2,5,0,4}`，同一推导复现了 PyPI 公布的两条
      `xxh64("xxhash")` 向量，且旧常数与任何 Fisher–Yates 方向都对不上）。
      测试揪出的 7 个实现缺陷已修（细节与条款见 `docs/status.md` 的 B1 一节）：cleanup drain 把 LIFO 又反一次（§3.13/§4.7.4）、
      chain 半径漏标崩溃焦点自身（§4.16）、被标 FAILED 的兄弟焦点仍留在 ready FIFO（段错误；新增 `ready_remove_locked`，
      顺带修 `infy_focus_pause` 的 `ready_tail` 截断）、`InfyMetaFixed.iter_guard_steps` 用 `uint32_t` 装不下 §10.10 的 2^32
      默认值、`InfyString` 缺结构标签导致 `infy_rt.h:212` 前置引用（= B3 第 4 项，实现里为此存在的 cast 绕过已删）、
      `{:#X}` 前缀 `0X`→`0x`、焦点 id 起点 0→1（0 保留为哨兵）。后三条属"规范未定→选一个确定实现"，已记偏差 **D-20/D-21**。
      一条未修只登记：host 调用的嵌套计数在 panic 跨越边界时不回滚 → 新任务 **F8**。
      证据提交：`b1b7ff8`（rt harness 32303/0、cargo 332/0、check 0/51、tour exit 0、IFBC 79/79 全部为该提交上的实测复跑，非引用）。
- [x] B2 `runtime/infy_ifbc.c` + `infy_dyn.c` 与 `infy_rt.c` **真实链接**跑通（此前只对着 stub 链接过）。
      验收：`gcc -std=c11 -O1 -Wall -Wextra runtime/infy_ifbc.c runtime/infy_dyn.c runtime/infy_rt.c runtime/test_ifbc.c
      -o target/scratch/ifbc_real.exe && (cd target/scratch && ./ifbc_real.exe)`
      → **0 error / 0 warning，`IFBC harness: 79 asserts, 79 pass, 0 FAIL`，exit 0**。
      根因不是工具链：把静默的 `collect2: error: ld returned 5` 用逐对象 `gcc -c` + `nm --defined-only` / `nm -u` 求差，
      真缺口只有**一个**符号——`test_ifbc.c` 拿 stub 专有的 `infy_stub_live_objs()` 当泄漏探针（116 个未决符号里其余全是
      CRT/kernel32 正常导入，且四个对象之间**无**同名重定义，§2 之前担心的那一条不成立）。
      改法：探针走冻结公共 API `infy_mem_stats().live_objs`（`infy_rt.h`；替身与生产都在这个字段里报同一份
      `infy_alloc`/`infy_free` 余额），18 处调用点等价替换，**断言一条没减、没放宽**。
      两条防"空跑"证据：一次性探针实测生产计数器是活的（`objs 0 → 1 → 0`、`allocs 0 → 1`，exit 0）；
      `nm` 显示产物含 **230 个 `T infy_` 生产符号**、stub 专有符号 **0** 个。生产 `infy_string_push` 与替身只在
      `cp == 0`（生产走 `R-0003` panic）上不同，harness 不触及该路径，所以两侧 stdout **逐字节相同**是真实一致，不是未测。
      `test_ifbc_stubs.c` 与 P6 替身链**保留**作对照，未退役。
      回归基线全部复跑未退化：`cargo test --offline --lib` **332 passed / 0 failed**、`cargo check --offline --lib`
      0 error / 51 warning、`infy check examples/tour` exit 0、`(cd examples/tour && infy fmt --check)` exit 2（F6 未裁决）、
      rt harness **32303 assertions / 0 failures**、替身链 IFBC **79 asserts / 79 pass**、`gcc -std=c11 -Wall -Wextra -c runtime/infy_rt.c` 0 warning。
      文档同步（不留旧声称）：`docs/coverage.md` 的 P11 由"探测失败 exit 1"改为实测 exit 0 并写入 `nm` 确诊手法、
      §4"被测对象是生产运行时吗"❌→✅；`docs/status.md` 与 `README.md` 里"79 断言链的是替身"的限定已解除。
      **B2 不改变** §7.8/附录 D 的 🟡：Rust↔C 双侧交叉验证仍被 **D4**（操作数个数不一致）阻塞。
      证据提交：`466e43e`（上述全部数字为该提交上的实测复跑，非引用；远端 `toolchain` 回查 = `466e43e`，推送欠账 0）。
- [x] B3 修 `infy_rt.h` 已知瑕疵：`InfyRCode` 缺 `R-0701`/`R-0713`；`R_IFBC_BOUNDARY` 与 D.10/§7.9 的映射冲突（都指 0x0709）；
      `frame_kind` 是模块级而 D.8 需要函数级；`infy_rt.h:212` typedef 前置引用告警。改完在 `docs/spec-deviations.md` 追加条目。
      验收：`gcc -std=c11 -Wall -Wextra -c runtime/infy_rt.c` 无告警。
      **B1 轮进度**：第 4 项已修——`InfyString` 补了结构标签，`typedef struct InfyString {…}`，`infy_rt.h` 的前置引用告警消失，
      `gcc -std=c11 -Wall -Wextra -c runtime/infy_rt.c` 现在 **0 warning（exit 0）**，IFBC 那条编译也从 4 告警降到 0；
      `infy_rt.c` 里为此存在的 `InfyDebugWriteFn` 绕过 cast 与它的"不能改头文件"注释一并删除。顺带修了同头的另一处布局错：
      `InfyMetaFixed.iter_guard_steps` 由 `uint32_t` 改 `uint64_t`（磁盘字段是 8 字节、§10.10 默认 2^32，读回来被截成 0 后
      `infy_art_apply_meta` 会静默换成默认值）。那三项语义留到本轮。
      **B3 轮落地的三项**（验收命令 B1 轮就绿，所以勾的是语义而不是那条命令）：
      (1) `InfyRCode` 补 `R_EMBED_TIMEOUT = 0x0701`（§9.7 spec:1495；`tickloop` 预算越线与 `timeout_ms` 越 deadline 时由
          `infy_ifbc.c` 返回，规范明言不杀进程）与 `R_FIELD_OFF_REPR = 0x0713`（spec:1627 / 附录 D.9）。这两个码此前只是
          `infy_ifbc.c` 文件内 `#define` 的裸整数，而该枚举注释自称闭集；`test_ifbc.c` 里两处写死的 `0x0701`/`0x0713`
          改成断言枚举常量（强度不变）。
      (2) **D-22 裁决**：§9.7 是码表权威 → `R-0709` 只表示"嵌入单元超出 `max_mem_bytes`"；装载期"边界"两处发现
          （tailcall 帧尺寸不兼容、`closure.new` 的 `code_idx` 越出 `func_table`，都在 `check_boundary()`）改报
          `R_IFBC_FRAME`（`R-0707` = §7.8.3 第 4 项"帧合法"，与同函数里早已存在的"call/tailcall 目标越界 → `R-0707`"同类）；
          不在规范任何码表里的 `R_IFBC_BOUNDARY = 0x070A` 从枚举与 `infy_rt.c` 诊断码表删除；**没有**借用废止号
          `R-0702`/`E-0701`（spec:1508 明令永久保留）。取证补充：D.10 的"边界"在 §7.8.3 的 1→6 里根本不存在
          （第 6 项是"行映射完备"→ `W-0705` 不阻断），而它对应的 `ret`/`ret.multi` 那条 spec:1256 已归入第 4 项，
          可见 D.10 末项是顺号编出来的、不是语义选择。`test_ifbc.c` 新增一行 `SC_CLOSURE_BAD`，IFBC harness **79 → 82**。
      (3) `frame_kind` 两级分开，并**纠正 BACKLOG 的旧描述**：函数级字段实现里早就有（`InfyIfbcFunc.frame_kind`），
          缺的是取值表与命名常量，所以没有"补字段"。现在 `infy_rt.h` 出 `INFY_FRAME_STACK` / `INFY_FRAME_COROUTINE`，
          C 侧两处裸 `== 1`/`!= 1` 换掉，函数记录 `> 1` 装载失败 `R-0703`，模块级只允许 `0`（其它值同样 `R-0703`）。
          顺带修掉一处 Rust↔C 不一致：`src/ifbc.rs::decode` 原判据是 `frame_kind > 1` 才拒，即**允许容器头写 1**，
          而 C 侧要求必须为 0 → 两侧收成同一规则，新增测试 `frame_kind_header_and_function_value_sets`
          （头 `1` 被拒 / 函数级 `1` 可装载 / 函数级 `2` 被拒）。规范只写了 D.8 的取值名字、没写数值，记偏差 **D-23**。
      回归（四条链共用一个头，全部复跑）：`gcc -std=c11 -Wall -Wextra -c runtime/infy_rt.c` **0 warning** exit 0；
      rt harness **32303 assertions / 0 failures** exit 0；替身链 IFBC **82 asserts / 82 pass** exit 0；
      **生产链** IFBC **82 / 82** exit 0、0 error / 0 warning、两份 stdout 逐字节相同；
      `cargo test --offline --lib` **333 passed / 0 failed**（基线 332，+1）；`cargo check --offline --lib` 0 error / 51 warning；
      `infy check examples/tour` exit 0；`(cd examples/tour && infy fmt --check)` 仍 exit 2（F6 未裁决，未变）。
      文档同步（不留旧声称）：`runtime/IFBC.md` §1.1/§1.5/§5/§7、`docs/internals/runtime-abi.md` §4/§9、
      `docs/spec-deviations.md`（D-22 改"已裁决"＋新增 D-23）、`docs/coverage.md`（P1/P6/P10/P11、§7.8 行、
      `infy_rt.h` 已知瑕疵行）、`docs/status.md` 与 `README.md` 的 333/82 与 B3 一节。
      **§7.8/附录 D 仍保持 🟡**：码表已对齐，但 D4 未裁；本轮另核实 D4 范围比原描述更大（`func_table` 记录布局
      Rust 36 字节/条 vs C 40 字节/条，字段集也不同），已写进 D4。头文件仍缺"模块卸载/host thunk 绑定"公共入口，
      已在 `runtime/IFBC.md` §7 明确记录，不假实现。
      证据提交：`c63187e`（上述 333/0、82/82、32303/0、`-c` 0 告警、tour exit 0、`fmt --check` exit 2 全部为该提交上的
      实测复跑，非引用；该提交尚未推上去，见 §2 推送欠账与 RUNLOG `cron-06-push` 行）。

### 阶段 C：把 tour 从 check 推到 build/run（P6 单文件承诺的落地）

- [x] C1 `src/hir.rs`：把 §14 tour 需要的构造（fn/event/struct/enum/const/链节点）落成带类型的中间表示，字段与 `docs/internals/runtime-abi.md` 一一对应。
      验收：`cargo test --offline --lib hir` 通过，且有金样测试证明尺寸/对齐与 ABI 文档一致。
      实测：`hir` **20 项全绿**，`cargo test --offline --lib` **354 passed / 0 failed**（基线 333，+20 `hir` +1 `parser`），
      `cargo check --offline --lib` 0 error / 51 warning，`infy check examples/tour` exit 0。
      **金样不是抄文档，是抄 `gcc`**：一次性探针打 `sizeof`/`_Alignof`/`offsetof`（`target/scratch/c1/probe.c`，
      实测数字摘录记在 `docs/RUNLOG.md` cron-07），Rust 侧 `record_layout`/`union_layout` 必须复现它。覆盖的表示：
      §1 逐行（`[u32;4]` 16/4、`Rc/Arc` 16/8、`dyn`/闭包 16/8、`Option` 的指针 niche 只认 `&T`/`Box`/`*const`/fn 指针）、
      `struct`/`enum` 的每字段偏移、链帧（`let`/`var` 声明序 + `node_idx` + 尾部补齐）、§8.4 节点表
      （tour `Pipeline` = **6 个节点**，行 8/9/10/11/16/19，`gate`/`retry_once` 各挂 1 个连携块，锚点 `begin`=0/`done`=5
      —— 这是"连携块与 `label` 都不开新节点"第一次被钉成可复跑断言）、§4.6/§10 `EnvOffsets` 11 个偏移 + 72/8、
      §2 符号 mangle（类型的 package 路径改从 `Program::by_path` 反查，不再是 module 路径）、§1 vtable 前缀 `24 + 8·n`、
      `InfyNodeLoc` 24/8、`InfyChainDesc` 48/8、`InfyFocusId3` 12/4。
      三条 **ABI 文档自身的错处**已改正并写回文档：`Result<u32,Fail>` 实测 **20**、`Result<u32,u64>` 实测 **24**
      （原文的 `sizeof(T)+sizeof(E)+1, aligned` 两处都会算成 16）；§5 的 `ChainFrame` 从伪码改成可算规则；
      §10 补出 `EnvSnapshot` 逐字段偏移表（§4.6 写 `&str`，冻结头存的是**内联 `InfyStr`**，不是指针）。
      规范未定 → 选定实现：偏差 **D-24**（元组 = 声明序 C struct；无 payload 的 enum 省掉 union → `Phase` 4/4；
      判别式只接受整数字面量，其它形态 `E-0053`）与 **D-25**（§4.1"判别式最小容纳" vs ABI 的 `uint32_t tag` →
      裁为恒 `u32`，理由含 `.infib` ABI 稳定性与 `repr(C)` 须与 C 的 `int` 共享布局；推论 = 超宽判别式报 `E-0042`，
      不截断，锁定点 `hir::tests::a_discriminant_wider_than_the_tag_is_e0042`）。
      测试揪出并修掉 **1 个真实缺陷**：`enum Code { A = 3 }` 的显式判别式被解析器**静默丢弃且不打任何诊断**
      （`variant()` 只匹配 `ExprKind::Int`，而 `primary()` 首个 `Kind::Lit(l)` 臂吃掉所有字面量 → 该形状从不产生）。
      锁定点 = `parser::tests::enum_discriminants_reach_the_ast_and_bogus_ones_are_e0053` + `hir` 的两个判别式测试。
      **明确未做**：语句/表达式级 IFIR（函数体仍是 `ast::Block`），`infy build` 也没有接 HIR（仍 exit 6）—— 属 C2 前置。
      同族未修只登记为 **F9/F10/F11**。
      证据提交：`44c7b54`（上述 354/0、20 项 `hir`、0/51、tour exit 0、`-c` 0 告警、rt 32303/0、两条 IFBC 链 82/82
      全部为该提交上的实测复跑，非引用；远端 `toolchain` 回查 = `14654c9`，推送欠账 **0**）。
- [x] C2 `src/codegen.rs`：INFY → C11 发射，覆盖 tour 子集（原语/`str`/`String`/`Vec`/`Option`/`Result`/struct/enum/链/`?`/`match`/`fmt`），检查型算术与边界检查永不关闭（§7.2）。
      验收：`infy build` 在 `examples/tour` 上生成 `.c` 且 `gcc` 能编译它（可先只验到编译，不要求运行）。
      实测：`infy build examples/tour` → `check ok — 2 file(s), 0 error(s)` + `codegen ok — 12473 byte(s) of C11 written to
      examples/tour\.infy-build\x86_64-pc-windows-gnu\ci.c (stages [7]-[8]; 1 chain(s), 6 node(s))`，exit **6**
      （阶段 [9] 链接未实现，属 C3；不再写"codegen 未实现"）。
      验收命令 `gcc -std=c11 -Wall -Wextra -I runtime -c <生成的 .c>` → **exit 0，0 error / 0 warning**，产出 5723 字节对象文件。
      `cargo test --offline --lib` **372 passed / 0 failed**（基线 354，+18 项 `codegen`），`cargo check --offline --lib`
      0 error / **51 warning**（与基线同数：本轮新增的 4 条已清）、`infy check examples/tour` 仍 exit 0、
      `(cd examples/tour && infy fmt --check)` 仍 exit 2（F6 未裁决）。
      **改了冻结头 `runtime/infy_rt.h`**：`infy_chain_register` / `infy_chain_register_table` / `infy_chain_desc` /
      `infy_chain_count` 四个入口在 `infy_rt.c:1893-1906` 早已定义却从未进头（codegen 是头的甲方），补声明后
      **四条 C 链全部复跑**：`gcc -c infy_rt.c` 0 告警 exit 0；rt harness **32303 assertions / 0 failures** exit 0（0 告警）；
      P6 替身链 IFBC **82 / 82** exit 0；P11 生产链 IFBC **82 / 82** exit 0，且与替身链 stdout **逐字节相同**（`diff -q` 无输出）。
      发射面（每项都有单测指名条款，见 `src/codegen.rs` 的 `mod tests`）：ABI §1 全部表示 + **布局自检**
      （生成的 C 自带 `sizeof`/`_Alignof`/`offsetof` 负数组断言，尺寸取自 `HirCrate`，所以 gcc 一编译就等于把
      `Phase` 4/4、`FailWhy` 8/4、`Fail` 12/4、`Job` 12/4、`Result<u32,Fail>` **20**/4、`Pipeline` 帧 4/4 且
      `node_idx@0` 全部复核一遍）；§8.4 节点表 6 行（8/9/10/11/16/19，节点 3/4 各 1 连携块）；
      §8.2 `goto` 编译期解析（`done`→5、`+1`→4、`begin`→0）；§4.9/§7.2 检查型算术走 `infy_add_u32` 而非裸 `+`、
      数组下标走 `R-0004` 检查、`unwrap` 走 `R-0005`；§4.11 `?` = 测 `is_ok` + 搬运 `err` + 取 `ok`；
      §3.12 `match`（标签判定、或模式析取、载荷按 `a0` 绑定、穷尽性之外的 panic）；§4.7.4 push/pop 与
      `infy_drop_String`/`infy_drop_Vec_u8_`（元素大小随容器走，§10.13）；§4.13 规则 2 的无后缀字面量取上下文型；
      §2.8 字面量写成 `UINT32_C/INT64_C/…`；§5.3 调用按**调用方 package 优先**解析（tour 的 `gate` 在两个 package
      同名，按简单名全局匹配会静默选错，已修并有测试）。
      规范未定 → 选定实现并记偏差 **D-26**（单 TU）、**D-27**（§8.4"序言"归属歧义 → 节点末尾执行）、
      **D-28**（`match` 不可达分支发 `R_BAD_BOOL` panic）、**D-29**（含 NUL 的 `str` 字面量拒绝）、
      **D-30**（`overflow=saturate` 与窄位移没有检查入口 → 拒绝）、**D-31**（owned 值的三种移动形式拒绝）。
      **明确未做**（不用假成功掩盖）：阶段 [9] 链接与 §7.4 产物容器（C3）、`infy run`（C4）、`#[test]` 执行（C5）、
      闭包 / `dyn` / `@embed` / A 轨 `extern` 调用 / `event` 调用 / `for`·`defer`·`const_assert` / 128 位算术 /
      `Vec`·`String` 的构造入口 / 字节串字面量 —— 全部是**指名条款的 CgError**；
      `fmt!` 在阶段 [2]/[4] 根本没有 lowering 路径（`sema` 对未展开宏发 `E-0402`），所以 C2 的 `fmt` 覆盖
      被上游阻塞，登记为 **F15**。
      证据提交：**`2b0fcdb`**（`feat(C2)`）—— 上述 372/0、0/51、12473 字节 C11、gcc exit 0（0 error / 0 warning）、
      四条 C 链（32303/0、82/82 两条、`-c infy_rt.c` 0 告警）全部为该提交上的实测复跑，非引用；RUNLOG 的 cron-08 行是同轮的审计行。
      **该提交尚未推上去**：本轮三次推送全败（三种失败形态），见 §2 推送状态与 cron-08-push 行。
- [x] C3 `src/artifact.rs`：`INFYART2` 段尾 + `.inf meta/ifbc/sum` 段、`build-id`（§7.3 规范化输入 SHA-256）。
      验收：`infy artifact info` 能读回自己刚产出的产物；同一输入两次构建字节相同（`--verify-reproducible`）。
      **两条都实测通过**：`infy build examples/tour` → `artifact ok — 199975 byte(s)`（宿主镜像 199173 + 段 blob 738 + 段尾 64，6 段）、
      `build-id 4d8250b58122ca2b76132029955e2d2005156dc0a6b021bf5f4ae761e5fd55ba`、exit **0**（不再是 6）；
      `infy artifact info …ci.exe --nodes` → exit **0**，`.inf meta` 逐字段读回，节点表 6 行 = 行 8/9/10/11/16/19
      （`gate`/`retry_once` 各 1 连携块，锚点 begin=0·done=5）—— **与 C1 轮的 §8.4 金样逐格相同**；
      `infy build examples/tour --verify-reproducible` → `两个独立构建目录产物字节相同（199975 字节）`，exit **0**。
      落地面：`src/artifact.rs`（新建，1176 行）写入器 + 读取器 + `build_id`；`cli.rs` 的 `link_plan`/`stage9`/
      `compute_build_id`/`package_dirhashes`，`--cc`/`$CC`（缺 → `E-0602` + exit 6，实测 `--cc /no/such/cc`），
      `--runtime`，非产物 → `E-0605` + exit **7**（实测 `infy artifact info README.md`）。
      容器布局**逐字节镜像 C 侧**（`infy_art_parse_trailer`/`parse_meta_record`/`meta_resolve_strings`），并有
      `artifact::tests::meta_offsets_and_sizes_match_the_frozen_header` 把 `INFY_META_OFF_*`/段尾大小/两个魔数
      对回 `runtime/infy_rt_internal.h` 与 `infy_rt.h` 的**文本**（改头不改这里 = 测试变红）。
      `cargo test --offline --lib` **391 passed / 0 failed**（基线 372，+18 `artifact` +1 `cli`），
      `cargo check --offline --lib` 0 error / **51 warning**（未新增），`infy check examples/tour` exit 0，
      `gcc -std=c11 -Wall -Wextra -I runtime -c 生成的 ci.c` exit 0（0/0，5723 字节 .o），
      `(cd examples/tour && infy fmt --check)` 仍 exit **2**（F6 未裁决，未变）。
      **Rust 写 ↔ C 读 的常驻锁点**：`runtime/fixtures/artifact_rust_writer.bin`（730 字节，写入器逐字节固定输出，
      只有 `INFY_REGENERATE_FIXTURE=1` 才重写）由 `runtime/test_rt.c` 用**生产**读取器 `infy_art_read_file` 读回并断言
      同一组字段（+27 项）；一次性探针另把**真实 tour 产物**交给同一读取器 → `rc=0 blob_len=738`，
      `infy_art_dump_meta` 每字段与 Rust 侧一致。四条 C 链全复跑：`-c infy_rt.c` **0 warning** exit 0；
      rt harness **32335 assertions / 0 failures**（基线 32303，+32）exit 0；P6 替身链 IFBC **82/82**；
      P11 生产链 IFBC **82/82**，与替身链 stdout 逐字节相同（`cmp` 无输出）。
      规范未定 → 选定实现：偏差 **D-32**（五张表的记录布局、`opt_level`/`lto` 值表、profile 名反推、入口描述与
      `ResourceKeys` 借用 `export` 区/推导规则、`artifact info` 借 `E-0605`/exit 7）。
      **发现并裁掉一条规范级缺陷 D-33**：§7.4/ABI §6 的"段尾缺失/重复即非产物"若按字面整文件扫魔数，会因为
      `.inf rt` 静态链进镜像、而 `infy_rt.c` 自身带 `"INFYART2"` 字面量，**否掉每一个真产物** —— 本轮第一次真接
      阶段 [9] 就撞上（`host image already contains the INFYART2 magic`）。两侧同规则收窄到追加区 `[blob_off, EOF)`，
      写入器另拒绝 blob 自带魔数；顺带修掉 `infy_art_parse_trailer` 的 `if (t) {…}` 后无条件 `t->hdr_ver` NULL 解引用。
      `docs/internals/runtime-abi.md` §6/§7 的草图（`blob_off u64` 等）与实现不符，已按实现改正并补全逐字段表。
      **明确未做**（不用假成功掩盖）：阶段 [10] 的 sumdb 校验/运行时自校验比对（`.inf sum` 只抄 `lock.dirh`，
      tour 无依赖 = 0 条）；`ResourceKeys`/`EnvOffsets` 区写空集（前端不收集 `std.chain.lock` 键名）；
      `.inf ifbc` 恒空（D1）；A 轨 `#[link]` 目标码、§7.2 LTO 编排、`infyl` 独立链接器驱动；
      C 侧 `infy_art_dump_meta` 里 `meta off=0 len=0` 是**写死的显示值**（打印错，不是容器错）—— 本轮未改，见 §2。
      证据提交：**`75bf27a`**（`feat(C3)`）—— 上述 391/0、0/51、199975 字节产物、blob 738、exit 0、
      `--verify-reproducible` 两次相同、32335/0、82/82 两条链、`-c infy_rt.c` 0 告警、tour exit 0、
      `fmt --check` exit 2 全部为该提交上的实测复跑，非引用；RUNLOG 的 cron-09 行是同一轮的做账行。
      **该提交已推上 `toolchain`**（本轮第 6、7 次尝试成功：`a6ac175..ef23a75`、`ef23a75..a0db263`，
      `gh api` 回查远端 = 本地 HEAD；前 5 次全败，见 §2 推送状态与 cron-09-push/-push2/-push3 三行）。
      同轮登记 **F16**（阶段 [10] 无人比对 `.inf sum`）、**F17**（`ResourceKeys`/`EnvOffsets` 在容器里是空集，
      而 `hir` 早就算出 11 个偏移）、**F18**（C 侧 `infy_art_dump_meta` 把 meta 段行写成死值 `off=0 len=0`）。
- [x] C4 `infy run examples/tour` 真跑出输出；退出码遵循 §13.4。
      验收：`infy run` 的 stdout 与 RUNLOG 里记录的期望一致（把期望字符串写进测试）。
      实测：`infy run examples/tour` → **exit 0**，程序 **stdout 0 字节 / stderr 0 字节**（逐字节转发），
      `infy run` 自己的状态行在 stderr（`run ok — 程序退出码 0（stdout 0 字节 / stderr 0 字节，§13.4）`），
      阶段 [1]-[9] 的构建信息仍按 `infy build` 的原样在 stdout（`artifact ok — 199975 byte(s)`、
      build-id `4d8250b5…55ba` 与 C3 轮同一份 —— 生成码变了但 build-id 不含它）。
      期望字符串就写在这三条常量里并被测试断言：`cli::tests::{TOUR_EXPECTED_STDOUT, TOUR_EXPECTED_STDERR, PANIC_EXPECTED_LINE}`。
      **程序 stdout 为空不是"没接上"，是没有任何 INFY 构造能写 stdout**：§14.3 的导览本身不打字，
      §7.7.1 第 4 项又把 B 轨 `print()` 判给日志汇（`infy_log` → stderr）而不是 stdout —— 登记 **F19**，
      所以转发链是用**非空的 stderr** 反向钉住的：合成 module `target/scratch/cli-run-boom`
      （`overflow="panic"` 的 `u32::MAX + 1` 落在链节点里）→ 运行时 panic → **exit 3**（§13.4 的 3），
      §9.2 报告首行 `runtime[R-0001]: 整数溢出（\`overflow=panic\`）` 逐字节转发，另断言
      `infy_add_u32 overflowed` 与 `(node_idx 0)`。`--arg K=V` / `--feature f` → **显式 exit 1**（规范列了
      这两个开关但没有任何消费者，见 D-35(c)/F19），不静默忽略。
      **第一次执行就把一个从未暴露的缺陷打了出来（偏差 D-34）**：§8.2"`goto` 语义（移动焦点，暂停当前
      节点之后）"按"只登记目标、节点跑完、最后一条 `goto` 赢"来读，会让 §14.3 导览的节点 3 先 `goto("done")`
      再被 `goto(+1)` 覆盖 → `retry_once()` → `{ goto("begin"); }` → 回节点 0 **无限循环**。现场表现 =
      产物挂住 120 秒、0 字节输出、被强杀，而 `infy check`/`infy build`/`infy artifact info` 全绿
      （这条路径在此之前**从未被执行过**）。裁决 = `goto` 立即结束所在节点（§8.2 的"移动"与 `start` 的
      "不移动"成对反义、§8.5 抢占点 ①、且读法 2 让规范样例自己死循环）；发射形态
      `infy_goto_checked(...); drain_pops(); return;`，`drain_pops()` 保住 §8.4 规则 4"defer/临时量 drop
      计入该节点的退出动作集"；`infy_goto_checked` 与 `R-0010` 兜底不动，**C 侧零改动**。
      落地面：`src/cli.rs`（`frontend()` 抽出供 check/build/run 共用、`run_module()`+`run_cmd()`+`RunOutcome`、
      临时目录 `infy-run-<pid>-<seq>`、`--verify-reproducible` 在 run 路径上剥掉）、`src/codegen.rs`（goto 转移控制）。
      回归全部复跑：`cargo test --offline --lib` **395 passed / 0 failed**（基线 391，+1 `codegen` +3 `cli`），
      `cargo check --offline --lib` 0 error / **51 warning**（未新增），`infy check examples/tour` exit 0，
      `infy build examples/tour` exit 0（生成的 C11 从 12473 → **12513 字节**，产物仍 199975 字节），
      `--verify-reproducible` exit 0（199975 == 199975），`gcc -std=c11 -Wall -Wextra -I runtime -c 生成的 ci.c`
      exit 0（**0 error / 0 warning**），`(cd examples/tour && infy fmt --check)` 仍 exit **2**（F6 未裁决，未变）；
      C 侧虽未改源码仍按纪律复跑四条链：`gcc -c runtime/infy_rt.c` **0 warning** exit 0、
      rt harness **32335 assertions / 0 failures** exit 0（必须在 `target/scratch` 里跑：夹具按
      `../../runtime/fixtures/` 取，本轮先在 `target/scratch/c4` 跑出了 2 条假失败）、
      替身链 IFBC **82/82**、生产链 IFBC **82/82**、两份 stdout `cmp` 无输出。
      规范未定 → 选定实现并记偏差 **D-34**（goto 立即结束节点）与 **D-35**（`run` 的输出分流 /
      退出码映射：正常退出原样转发、无退出码记 3、启动失败 6、临时目录写不进 4 / `--arg`·`--feature` 显式拒绝）。
      **明确未做**（不用假成功掩盖）：`#[test]` 的执行 = C5；程序侧 stdout 没有任何构造可写 = **F19**；
      运行时按 §9.2 尝试读源行时拿的是 module 相对路径，进程 CWD 不在 module 根就必然打
      `<source unavailable>`（本轮 panic 现场实证）= **F20**；`infy run` 不向程序传 argv（§13.4 未定义该通道）。
      证据提交：**`7f7a4ce`**（`feat(C4)`）—— 上述 395/0、0/51、run exit 0/exit 3、12513 字节、199975 字节、
      `--verify-reproducible` 0、`gcc -c` 0/0、四条 C 链（32335/0、82/82×2、`-c` 0 告警）全部为该提交上的
      实测复跑，非引用。**该提交已推上 `toolchain`**：本轮第 1 次尝试就 exit 0
      （`96f09b0..7f7a4ce`），`gh api …/refs/heads/toolchain` 回查远端 = 本地 HEAD，现算欠账 **0**。
- [x] C5 `infy test`：编 `#[test]` 函数 + 执行 + 退出码（§5.9/§13.4）。
      验收：`infy test` 把 `#[test]` 编进入口并真跑，退出码按 §13.4；期望串写进测试。
      实测（三套 `target/scratch/` 合成 module + `examples/tour`，期望串在
      `cli::tests::{TEST_GREEN_REPORT, TEST_RED_REPORT, TEST_NO_TESTS_REPORT}`）：
      **全绿套件 → exit 0**，程序 stdout 139 字节、逐字节 =
      `test example/ctest/cmd/ctest::calls_work ... ok` / `…::result_ok ... ok` /
      `test result: 2 passed, 0 failed, 2 total`，程序 stderr 0 字节（同 C4：非空即说明容器/策略链断了）；
      **有测试返回 `Err` → exit 1**（§13.4 的一般性失败，报告 `1 passed, 1 failed, 2 total`，
      套件不中断）；**`#[test]` 里 panic（`overflow="panic"` 的 `u32::MAX+1`）→ exit 3**（§13.4 的 3），
      §9.2 首行 `runtime[R-0001]: 整数溢出（\`overflow=panic\`）` 逐字节转发，且**排序在 panic 之后的
      测试不出现在报告里**（断言的是次序，不是存在）；`infy test examples/tour` → **exit 0**，
      程序 stdout 恰为 `test result: 0 passed, 0 failed, 0 total`（**没有 `#[test]` 不是失败**，
      该行同时证明 harness 没调 `infy_runtime_start` ⇒ tour 的 `Pipeline` 一条节点都没跑）。
      `--cov` → **显式 exit 1**（§12.4 的插桩没有任何阶段产出，见 F22）；`--bench` 是唯一让
      `#[bench]` 进运行集的开关，而 §14.7 的基准签名依赖 `std/test` ⇒ 有参数的 bench 报
      `CgError`（exit 6）并点名"§10 的 std 表里没有 `std.test`"（F21），无 `--bench` 时该函数根本不进套件。
      **§5.9 的两句"不进普通构建"此前从未接线**：`pkg` 早就算好 `is_test`/`is_test_pkg`/`constraint`，
      `pkg::constraint_matches` 也存在，但**全仓库零调用点** —— 于是 `infy check|build|run` 把
      `*_test.infy` 一起编了，`E-0012`（`lex_file_with_features` 唯一会发）也从不触发。本轮接上
      （`pkg::BuildConfig` + `pkg::file_selected` + `cli::load_scoped`）并实测同一 module：
      `infy check` = **1 file**、`infy test` = **2 files**；`//infy:build ignore` 的类型不合法的草稿
      在任何构建里都不入选；`//infy:build riscv` → `E-0012`（未知名检查放在选择之前、对每个文件做，
      否则拼错的约束名会把文件变成"从来没存在过"）。偏差 **D-37**（含 §2.2 全集漏了 `ignore`/`test`、
      解析失败借用 `E-0012`、§5.1 R1 为 `package <dir>_test`/`tests/` 的文件主干开例外）；
      harness 本身的四处规范未定记 **D-36**（入口被替换、只认 `()`/`Result` 两种判据、panic 中止整条套件、
      报告走生成的 C 自己 `fputs` 到 stdout）。
      **一次探针揪出两个真实缺陷**（都不是规范歧义，已修并各带回归测试，细节见 `docs/status.md` 的 C5 一节）：
      (1) §5.1 R2 的判据写在**反的地方** —— `names.insert(pkg_name).is_some() → continue` 把
      "**同名**的第二个文件"当作违规，于是 §14.1 自己的 `mod.infy`+`cache.infy` 形态会被**静默丢掉一个
      文件**并假报 `E-0501 内存在两个包名`（实测 `infy check` 在合法 module 上 exit 2）；改为对
      "不同包名的集合"判定，并只允许 §5.9 的 `{<目录>, <目录>_test}` 并存。
      (2) `discover_into` 直接用 `read_dir` 的顺序，而该顺序决定 `FileId` 编号 → 发射的 C 文本 → build-id，
      即 §7.3 的可复现承诺依赖文件系统；现在 `files`/`subdirs` 按名字排序。
      (3) **接线时差点引入的第三处（本轮已挡）**：`cli::package_dirhashes` 的内容取自 `Loaded::files`，
      文件一按 §5.9 过滤，§5.8 第 1 项的"module 的**全部文件**"就跟着命令变，dirhash 与 §7.3 的 build-id
      会一起变成"哪条命令在跑"的函数；改为从 `pkg::discover` 重新取全树并逐文件读字节，成对断言 =
      `cli::tests::dirhash_covers_files_the_build_excludes`（普通构建 1 file / 测试构建 2 file，
      而两种 scope 下逐一哈希相等）。
      落地面：`src/pkg.rs`（`BuildConfig`/`file_selected`/`BASE_CONSTRAINTS` 补 `ignore`+`test`/
      `constraint_matches` 改收配置/排序/R1-R2 例外）、`src/lexer.rs`（`known_constraint_names()` 改为
      返回 `pkg::BASE_CONSTRAINTS`，消掉手抄的第二份清单）、`src/cli.rs`（`Scope`、`load_scoped`、
      `triple_parts`、`frontend`/`build_c` 带 scope、`resolve_entry` 在 test 构建跳 `E-0600`、
      `test_cmd` + `forward_program`、`package_dirhashes` 改走全树、`--cov` 拒绝）、`src/codegen.rs`（`Config.{test_harness,bench}` +
      `emit_test_driver`）。
      回归全部复跑：`cargo test --offline --lib` **410 passed / 0 failed**（基线 395，+5 `pkg` +3 `codegen`
      +7 `cli`），`cargo check --offline --lib` 0 error / **51 warning**（未新增，F2 没变大），
      `infy check examples/tour` exit 0（仍 2 files），`infy build examples/tour` exit 0
      （生成的 C11 仍 **12513 字节**、产物仍 **199975 字节**、`build-id 4d8250b5…55ba` 与 C3/C4 同值 ——
      非 test 路径逐字节未变），`--verify-reproducible` exit 0，`infy run examples/tour` exit 0（0/0 字节），
      `infy artifact info <产物> --nodes` exit 0，`gcc -std=c11 -Wall -Wextra -I runtime -c <ci.c>` exit 0
      （0/0），`(cd examples/tour && infy fmt --check)` 仍 exit **2**（F6 未裁决，未变）；
      **C 侧本轮零改动**（没动 `.c`/`.h`），四条链仍按纪律复跑且改动后重跑一次：`gcc -c runtime/infy_rt.c`
      **0 warning** exit 0、rt harness **32335 assertions / 0 failures** exit 0（在 `target/scratch` 里跑）、
      替身链 IFBC **82/82**、生产链 IFBC **82/82**、两份 stdout `cmp` 无输出。
      **明确未做**（不用假成功掩盖）：`std/test`（§14.7 的 `assert_eq`/`Bench`）在 §10 的 std 签名表里
      一条都没有 ⇒ §14.7 的样例仍过不了 `infy check`，本轮不代它发明签名（**F21**）；`--cov` 的节点表插桩
      （§12.4）没有阶段产出（**F22**）；test 产物的 `.inf meta` 入口字段仍写 §7.4 的 `fn main`/首条链，
      与真正执行的 harness 不符（冻结容器没有"harness"这一档，**F23**）；`W-0003`（约束恒假）需要静态
      不可满足性判定，本轮只对当前配置求值（**F24**）；panic 的**逐测试隔离**要把内部入口 `infy_rt_catch`
      提升进冻结公共头（ABI 变更 + 四条链同批），本轮按 C4 的"能不动 C 侧就不动"如实实现并记录；
      `#[test]` 函数在普通构建里仍被编译成 C 符号（只是不进运行集），§5.9 没有要求剔除。
      证据提交：**`f706c3d`**（`feat(C5)`）—— 上述 410/0、0/51、`infy test` 的 exit 0/1/3 与逐字节报告、
      12513/199975 字节与 `build-id 4d8250b5…55ba` 未变、`--verify-reproducible` 0、`gcc -c` 0/0、
      四条 C 链（32335/0、82/82×2、`-c` 0 告警、两份 stdout 逐字节相同）全部为该提交上的实测复跑，非引用。
      **该提交已推上 `toolchain`**：本轮第 1 次尝试即 exit 0（`1fc8803..f706c3d`），
      `gh api …/refs/heads/toolchain` 回查远端 = 本地 HEAD，现算欠账 **0**（本节的做账行提交后又 = 1，
      下一轮仍只认现算）。

### 阶段 D：双轨嵌入的真实端到端

- [x] D1 `src/btrack.rs` 收敛（子任务被截断）：CPython 探测 → 能力扫描 → lowering → IFBC。
      验收：`@py` 的 tour 片段产出可被 `infy_ifbc.c` 装载的模块；`eval` 触发 `E-0711`；未映射 opcode 触发 `E-0712` 并点名具体项；声明 `py = "3.13"` 而本机是 3.14 触发 `E-0713`。
      **D1(1) 轮（2026-10-15）= 两段增量的第一段（探测 + 能力扫描）已落地，D1 保持 `[ ]`**。
      按 §2 的建议没有重写，做法是**先补测试**：`btrack` **0 → 23 项**（每项 doc comment 指名条款）。
      验收四项里 **后三项已有实测锁点**（都是真 dump 上的扫描结果，不是手搓 code object）：
      `eval` ⇒ `E-0711 builtin(eval)`（`eval_is_e0711_and_not_a_capability_gap`，含"表的 `eval = "-"` 不把它降级成
      `E-0712`"这半条）；未映射 opcode ⇒ `E-0712` **点名到子操作** `BINARY_OP(**)` 与带号形式 `BINARY_OP (0x2c)`
      （两条测试分别走"表里是 `-`"和"表里根本没有这一行"）；声明 `py = "3.13"` 而本机 3.14.6 ⇒ `E-0713`
      （`a_declared_minor_that_is_not_the_interpreter_is_e0713`，成对断言"声明实际版本 ⇒ 放行"）。
      **测试一上手就红的 10 项里，三条是实现根因**（全部有回归锁点，裁定记偏差 **D-43**）：
      (1) `arg:` 派发行的分支值 `-` 被 `check_mnemonic` 判成非法助记符 ⇒ `BINARY_OP`/`CALL`/`COMPARE_OP`/
      `CONTAINS_OP`/`IS_OP`/`LOAD_ATTR`/`STORE_ATTR` **整行**解析失败、扫描按"整个 opcode 未映射"报 `E-0712`
      —— **任何含算术/比较/属性/调用的 `@py` 单元都过不了 §7.7.2，D1 被这一条挡死**（py-3.14 表 154 行里 7 行、
      py-3.13 表 14 行受影响）；(2) CPython 3.12+ 把标志位打包进 `co_names` 索引（`arg = namei*2 + flag`，
      本机实测 `input()` → `arg=1`、`x.foo`→0 / `x.bar`→2 / `x.bar()`→1），按原值取名字 ⇒ 只有一个全局名时
      **越界→扫描静默跳过**（`E-0711` 分支从不触发）、有两个名字时**解析成邻居**（`input` 被当 `eval`），
      修 = 新增 `CodeObj::operand_name()` 统一 `>> 1`，扫描项 2 与 lowering 四处共用；
      (3) `IMPORT_NAME` 的参数是 `co_names` 索引而 `const_name()` 从 `co_consts` 取 ⇒ **扫描项 3 从不触发**
      （`import numpy` 的 violations 是**空**，deny 段形同不存在），修 = 删 `const_name` 统一走 `operand_name`。
      顺带把 `CapTable::load` 里重算 `table_hash` 的裸换行字面量改成 `"\n"` 转义（这台机 `core.autocrlf=true`，
      裸换行会随检出变成 `\r\n` 让 hash 对不上），`each_table_hash_matches_the_body_it_claims_to_cover` 钉住。
      **新登记 F28**：三份 shipped 能力表里只有 `IFBC-CAP-py-3.14.toml` 有 E.3 的数值键，3.13 与 lua 表一个都没有
      ⇒ `check_alias_agreement` 对这两张表永不触发；本机无 3.13/lua 解释器，数值不凭记忆填。
      证据：`cargo test --offline --lib` **449 passed / 0 failed**（基线 426，+23 全在 `btrack`）、
      `cargo check --offline --lib` 0 error / **50 warning**（未新增）、`infy check|build|test examples/tour` 全
      exit 0 且 `--verify-reproducible` 0（199975 == 199975）、生成 C11 仍 12513 字节、`fmt --check` 仍 exit 2（F6）、
      **C 侧零改动仍复跑四条链**：`-c infy_rt.c` / `-c infy_ifbc.c` 各 0 告警、rt **32335/0**、
      替身链与生产链 IFBC 各 **167/167** 且两份 stdout `cmp` 无差异。
      **余项（下一轮的起点，两条都不需要重新审计）**：
      (a) **阶段 [6a] 没有任何 CLI 调用点** —— 全仓对 `btrack` 的引用只有 `artifact.rs` 的 `crc32` 与本模块的测试，
      `frontend()`/`build_c()` 从不跑摄取，`@py` 单元到阶段 [8] 仍是 `codegen.rs:2334` 的显式拒绝。
      接线点在 `cli.rs::frontend` 之后、`hir::lower` 之前（§7.1 的 [6a] 就在那儿），入口已备好 =
      `btrack::build_embed_unit(body, params, unit_name, manifest, python, hosts, file, pos, handler)`；
      要现造的是 `HostSigTable` 里该单元那一行（§7.7.1 规则 1：参数表来自 **INFY 侧**声明的类型 ⇒ 需要
      `sema::Ty` → `ifbc::TyKind` 的映射，`hir::hir_ty_from_ast` 是最接近的现成件）。
      (b) **产出的镜像还没被 C 侧 `infy_ifbc.c` 装载过** —— 做法 = 新增 `runtime/fixtures/ifbc_py_unit.bin`
      挂进 D4(3) 的双向锁点（`.bin` 由 Rust 写入器生成、`.can.txt` 由 C 侧 `INFY_REGENERATE_CANONICAL=1` 渲染，
      两侧各断言同一份文件），并让 `test_ifbc.c` 用生产装载器读它 + 过六项校验；带属性访问/迭代的片段
      会被 **F27** 挡在执行那一半（装载通过而执行显式 `R-0710`），那是**预期的显式失败**，不要去绕。
      (c) `.inf ifbc` 恒空（`artifact.rs` 写 0 个 B 轨模块）；真接上之后 C3 轮钉的 199975 字节 /
      `build-id 4d8250b5…55ba` / `blob 738` 三处数字会一起动 —— 预期变化，须同步改 status/coverage/README 与本节。
      **D1(2) 轮（2026-10-15）= 余项 (a)(b) 落地，D1 验收四项全部有实测锁点 ⇒ 勾 `[x]`；(c) 登记为 F29**。
      (a) **阶段 [6a] 接进 CLI**：`cli.rs::frontend` 在 `analyse()` 之后、渲染诊断之前调 `ingest_b_track`
      （§7.1 的阶段注要求 `infy check` 也跑 [6a]，而 §7.1 又规定"任一阶段出现 `E-` 即中止后续阶段" ⇒
      只在 [1]-[5] 干净时才摄取）；新增 `btrack::EmbedSite` / `ingest_embed_site` / `embed_ty_kind`
      （§7.7.1 规则 1 的 `sema::Ty` → `ifbc::TyKind` 映射，容器类折到 `dyn`，`u128`/`auto` **拒绝而不回落**）、
      `cli.rs` 的 AST 采集（§3.6 的两个合法位置：整体 body 与语句表达式，含 Block/If/While/For/Match/Unsafe/
      Defer 的嵌套），镜像存在 `Loaded::embed_images`，`infy check` 每份打一行 `ingest ok —`（§13.4 未规定
      `check` 的输出格式，按本仓库"每个已落地阶段一行状态"的既有约定，见偏差 **D-44(g)**）。
      裁定与保留名集合等七处规范未定 = **D-44**；`E-0713` 同时承担"解释器不在场"（spec:1051 的字面）。
      **接线当场揪出两条实现缺陷**（都不是规范歧义，各带回归锁点）：
      (1) `build_embed_unit` 问探针要 `__infy_unit__`，而 `wrap_embed_unit` 写的是 `def <unit_name>` ⇒
      `unit_code()` 名字匹配不上就**静默回落到模块 code object**，扫的是包装器的 `MAKE_FUNCTION` 流，
      单元体里的 opcode/builtin/import 一个都不进扫描，产出的镜像也不是那个函数（D-44(d)，改 `run_python_probe_named`）；
      (2) `sema` 的 `ExprKind::Embed` 臂无条件返回 `Ty::Unit`，令 §7.7.1 自己的样例在阶段 [4] 吃
      `E-0110 返回值类型不匹配：期望 Vec<f32>，实际 ()` ⇒ **阶段 [6a] 从 CLI 永远到不了**（D-44(e)，
      改判为所在 item 的声明返回类型，§7.7.1 规则 2 的推论）。顺带 (3) 补丁级声明 `py = "3.14.6"` 时
      版本比较放行而能力表按原串去找 `IFBC-CAP-py-3.14.6.toml` → 假 `E-0712`（D-44(f)，改按 `dump.py_minor()`）。
      (b) **C 侧真装载了一份 `@py` 镜像**：新夹具 `runtime/fixtures/ifbc_py_unit.bin`（1062 字节，
      由 `ingest_embed_site` 从 §7.7.1 的 `normalize` 单元产出，非手写形状）+ `.can.txt`（1144 字节，
      **C 侧** `INFY_REGENERATE_CANONICAL=1` 渲染），`test_ifbc.c::test_py_unit_fixture` 用**生产装载器**读它并过
      §7.8.3 六项校验（`rc == 0`），再从规范化文本里 `sscanf` 回函数记录断言 **arity 2 / ret_sig 13(f64) /
      ret_arity 1** —— §7.7.1 规则 1 的声明表穿过探针、lowering、编码器，在虚拟机这一侧读回来还是那一张；
      另断言 `L` 行在场（§7.4 的原始语言行映射，本例 13 行全部映射到 Python 第 2 行）。
      Rust 侧 `ifbc::tests::canonical_render_equals_the_c_loader_render` 把这份夹具加进同一份文本的比对列表，
      `btrack::tests::py_unit_fixture_is_exactly_what_the_ingest_produces` 断言"重新生成 == 夹具"。
      **不声称执行**：B 轨帧的执行通道在阶段 [8]（F29），且 `import.attr`/`seq.iter` 那一半还被 **F27** 挡着。
      验收四项的第 1 项用的是 §7.7.1 单元**去掉推导式**的那一份体（`return scale * 2.0`）——
      原样推导式被能力表红着拒绝（`RERAISE` 在表里是 `-`，另有 `f32` 与无后缀字面量的混宽算术被 lowering
      自检拒），这是 §7.7.2 期望的行为而不是本条的失败，规范样例本身过不了扫描登记为 **F30**。
      证据：`cargo test --offline --lib` **460 passed / 0 failed**（基线 449，+7 全在 `btrack` +4 在 `cli` = 11）、
      `cargo check --offline --lib` 0 error / **50 warning**（未新增）、
      `infy check examples/tour` 仍 exit 0 且 stdout 逐字节未变（无 B 轨单元 ⇒ [6a] 一行不打，
      `cli::tests::a_module_without_embeds_produces_no_images` 钉住 P6）、`infy build` 仍 12513 字节 C11 /
      199975 字节产物 / `blob 738` / `build-id 4d8250b5…55ba`（阶段 [6a] 不参与 [9] 的输入，(c) 未做）、
      `--verify-reproducible` exit 0、`infy artifact info … --nodes` exit 0、`infy test examples/tour` exit 0、
      `(cd examples/tour && infy fmt --check)` 仍 exit **2**（F6 未裁决，未变）；
      **C 侧只改 `test_ifbc.c`**（`infy_ifbc.c`/`infy_rt.c`/头文件零改动）仍复跑四条链：`-c infy_rt.c` 与
      `-c infy_ifbc.c` 各 **0 告警**、rt harness **32335/0**、替身链与生产链 IFBC 各 **180/180**
      （基线 167，+13 = 新夹具装载那组 8 项 + 第四份双侧文本 5 项）且两份 stdout `cmp` **无差异**。
- [x] D2 `infy ifbc dump|verify` 接线（Rust 侧编码 ↔ C 侧虚拟机**交叉验证**：同一镜像两边读出的反汇编一致）。
      验收：命令层产出同一份文本 ⇒ `infy ifbc dump --canonical runtime/fixtures/ifbc_{rust_writer,all_ops,py_unit}.bin`
      三份输出与 **C 侧**渲染的 `.can.txt`（983/3978/1144 字节）按原始字节 `cmp` **无差异**，exit 0；
      `infy ifbc verify --canonical …ifbc_verify_matrix.bin` 的 10 行 `V …` 与 C 侧 `.ver.txt` 同样逐字节相同。
      D4(3) 轮把这份相等锁在 C harness 与 `ifbc::tests` 里，本轮第一次让**命令行**成为比对的那一层
      （P22/P23/P24，`docs/coverage.md` §1）。落地面只有 `src/cli.rs`：`classify_ifbc`（先按 §7.4 容器读、
      再按裸镜像读）+ `ifbc_dump_text` / `ifbc_verify_image` / `ifbc_verify_canonical_text` /
      `ifbc_empty_region_text` / `ifbc_cmd` + 派发与 `usage()`，`ifbc` 从"未实现"臂里摘掉；
      没有再造第二套渲染器（`disassemble` / `dump_canonical` / `verify_canonical` / `verify` 全是现成件）。
      实测码：`--all-errors` 报 **10** 条阻断（`R-0704 ×2 / R-0705 / R-0706 ×3 / R-0707 ×2 / R-0710 / R-0713`）、
      默认报 **1** 条（D.10"只报首个，与运行时一致"）⇒ 两者都 exit **2**；`ifbc_rust_writer.bin` 与
      `ifbc_py_unit.bin`（[6a] 真产物）各 **0** 条 ⇒ exit 0；`README.md`（既无段尾又无 `IFB1`）→ `E-0605` + exit **7**
      且两条拒绝理由都打；不认识的子命令/缺文件/读不到 → exit **1**。
      规范未定 → 选定实现并记偏差 **D-45 (a)–(e)**：输入形态（`.inf ifbc` 只接受恰好 1 个模块，
      `n_ifbc_modules != 1` **点名拒绝**，不猜一种 §7.4 没定义的分帧）、`--canonical` = D4(3 那份文本且
      此时 stdout 必须纯（表头/状态行走 stderr）、拒绝的退出码归属、host 表取 `HostSigTable::std_default()`
      （`src/host.rs` 是 1 行占位 ⇒ 校验的是"镜像对 std 表"，不是"镜像对该产物注册的 host 表"）、
      "首个"裁成首个**失败函数**。
      **两条开工前就接受的前提，没有绕**：① 真实产物的 `.inf ifbc` 恒空（**F29**）⇒ `infy ifbc dump|verify
      examples/tour/.infy-build/…/ci.exe` 明打 `0 个 B 轨模块 / 区域 0 字节` + 点名 F29 与"不声称校验过
      产物里的 B 轨字节码"（这段**文字**由 `cli::tests::an_artifact_with_an_empty_ifbc_region_is_reported_as_empty`
      钉住，因为空区最容易被读成"查过了没问题"）；容器路径本身仍被钉可用 =
      `a_one_module_artifact_is_read_from_the_ifbc_region`（测试用 `artifact::write` 造一个 `.inf ifbc` 恰好 1 个模块的
      容器，读回字节 == 写入字节、`--canonical` == 同一份 `.can.txt`），多模块 → `several_modules_in_one_region_are_refused_by_name`。
      ② 两侧装载期校验**不等价**（**F26 前半**，清单 = D-42 (a)–(e)）⇒ 命令的输出里直接把这句话打成 note，
      并且实测就是如此：`ifbc_all_ops.bin` 本侧报 **26** 条而 C 侧不报同一集合（该夹具双侧只比过反汇编）。
      证据：`cargo test --offline --lib` **468 passed / 0 failed**（基线 460，+8 全在 `cli`：20 → **28**）、
      `cargo check --offline --lib` 0 error / **50 warning**（未新增）、`infy check|build|run|test examples/tour` 全
      exit 0 且 `--verify-reproducible` 0、生成 C11 仍 **12513** 字节 / 产物仍 **199975** 字节 /
      `blob 738` / `build-id 4d8250b5…55ba`（本轮没碰 [7]-[9]）、`infy artifact info … --nodes` 0、
      生成 C 的 `gcc -c` 0 error / 0 warning、`fmt --check` 仍 exit **2**（F6 未裁决）；
      **C 侧零改动**（`.c`/`.h` 一行没动）仍复跑四条链：`-c infy_rt.c` 与 `-c infy_ifbc.c` 各 **0 告警**、
      rt harness **32335/0**、替身链与生产链 IFBC 各 **180/180** 且两份 stdout `cmp` **无差异**。
      证据提交：**`d6c26a1`**（`feat(D2)`）—— 上述 468/0、0/50、三份 `.can.txt` 与一份 `.ver.txt` 的 CLI 级
      `cmp`、1/10 条阻断与 exit 2、12513/199975/`4d8250b5…55ba` 未变、四条 C 链（32335/0、180/180×2、
      `-c` 各 0 告警、两份 stdout `cmp`）全部为该提交上的实测复跑，非引用；本节的做账行与 RUNLOG 的
      cron-18 行在其后的提交里。
- [x] D3 `src/atrack.rs`：`#[link]` + `@c` 配对、`infy_binding.h` 生成、`infy_e_<name>_<8hex>` 包装、缺 `unsafe` 报 `E-0721`、缺 `#[owns]/#[borrows]` 报 `E-0723`。
      验收：一个最小 `@c` 单元被 gcc 编译、链接、在产物里被调通。
      **D3 轮（2026-10-16）落地并勾 `[x]`**（`atrack.rs` 从 1 行占位新建 = 绑定的唯一真值源，**27 项**单测）。
      (1) **配对 §7.6.1 两个方向**：`atrack::signature_blocks` / `atrack_sources` / `pair` —— `sema` 一直只报
          "`@c` 找不到签名块"那一半，本轮补上 "`#[link]` 落空" 与 ABI/前缀支持面（`extern "C"` 之外的
          `"system"`/`"infy-unwind"` 点名拒绝；`@cpp`/`@rust`/`@zig` 因 §7.6.2 没有消费者而拒绝，见 **F32**）。
      (2) **`E-0723` 第一次有发点**（开工前 `grep -rn "E-0723" src/ | grep -v codes.rs` 为空）：UB-010 的移交判据
          四态（缺属性 / `#[owns]`+`#[borrows]` 并存 / `#[borrows]` 无生命周期 / `()` 不要求）+ §7.6.4 末条的
          禁止传递（`Rc<T>`、`Vec`/`String` 的容量与裸内存）。**判据只落返回方向** —— 规范样例的
          `dec_open(path: *const u8, …)` 与 `dec_close(h: *mut DecHandle)` 形参都是裸指针而没有属性，
          若"参数也算"则规范自犯 `E-0723`（偏差 **D-46(c)**）。
      (3) **§7.6.3 项 1/2/4 的产物**：`infy_binding.h`（反向生成的用户符号声明 + 包装原型）与
          `a_track/<name>.c`（用户源码逐字节 + `infy_e_<name>_<8hex>` 本体）由 `cli::a_track_units` 写进
          **每个**构建目录（`--verify-reproducible` 跑两个目录 ⇒ 写文件必须在 `stage9` 里面），
          `stage9` 的 `cc` 命令加 `-I <work>/a_track` 与逐单元 `.c`，顺序按单元名字典序（§7.4 + §7.3）。
          哈希 = 规范化签名块 SHA-256 前 4 字节；规范化裁定 = 块名 + 成员按 `(package, name)` 字典序
          （声明序会随文件系统变 ⇒ §7.3 的承诺断掉），**D-46(a)/(b)**；`hir::HirFn::signature_text`
          此前**零调用点**，现在是它的输入。
      (4) **发射面接上**：`codegen::emit_foreign_decl` 发 `extern <原型> <wrapper>;`（键是包装符号，不是那个
          从没人定义的 INFY 符号），`user_fn_call` 改调 `wrapper.call(argv)`，`()` 返回走
          `((void)w(a), (InfyUnit){0})`；`StmtKind::Expr` 里的 A 轨 `@c` 语句不发射任何东西（C 原文活在
          `a_track/` 里）。§7.6.4 里**规范允许但还没发射形态**的五类（ptr+len 展开 / null→`Option` /
          `Result` 出参 / 回调 ctx / struct 按值）以条款号 `§7.6.4` 指名 `CgError` 而**不发码** ——
          拿"程序不合规"的码去报一条规范允许的签名 = 假称不合规，且会写进 §12 的通过率（**D-46(e)**）。
      **端到端实测**：最小 `@c` 单元（`#[link(name = "decoder", static = true, toolchain = "cc")]` +
      `extern "C" { fn dec_mark(v: u32) -> u32; }` + `@c(name = "decoder")` 的 C 定义 + 链节点里
      `unsafe { dec_mark(41u32) }`）→ `infy run` **exit 0**，程序 stdout 逐字节 = `dec_mark(41) -> 42`
      （观察通道是 C 侧 `printf`：INFY 没有任何构造能写 stdout = F19，非空输出必须来自 A 轨的 C）；
      `infy build` 多打 `a_track ok — 阶段 [8] 绑定：1 个单元（decoder）、1 个包装符号、475 字节写入 …\a_track`。
      **头 / 包装本体 / `ci.c` 三处符号逐字符一致**被 `cli::tests::the_build_writes_the_binding_header_and_the_wrapper_unit`
      钉住（不一致只会以链接错误现形，两侧各自的单测都看不见）；`atrack::tests::the_generated_header_and_wrapper_compile`
      用 `gcc -std=c11 -Wall -Wextra -c` 真编译生成的头 + 假实现 ⇒ **0 error / 0 warning**。
      **接线当场揪出三条真实缺陷**（都不是规范歧义，各带回归锁点，细节见 `docs/status.md` 的 D3 一节）：
      (a) `parser` 的两处"块状表达式"判定漏了 `Embed` ⇒ **规范自己的 A 轨样例**（§7.6.1/§14 不带 `;`）报
          `E-0053`，span 还落在下一条语句上（`an_embed_block_statement_needs_no_semicolon`，偏差 **D-46(f)**）；
      (b) `codegen` 把块状尾表达式的结果临时量声明在**内层**作用域 ⇒ `return bres_1;` 引用已出视线的变量，
          真链接时 gcc 报 `'bres_1' undeclared`（旁边的 `ExprKind::If` 分支一直是对的，这一臂顺序写反；
          `a_block_tail_expression_declares_its_result_in_the_function_scope`）；
      (c) `E-0721` 的原判据是 `link_names().iter().any(|_| true)` 的占位 —— 与"被调者是不是 A 轨"无关，
          改成被调者自己的 `is_foreign`（`an_unsafe_less_a_track_call_is_e0721`）。
      同时删掉恒假的 `sema::in_extern_block`（它只在"顶层 `;` 体"这条路上被读，答案本来就是 `false`；
      留一个常量假判据是下一轮误判的来源）。
      回归：`cargo test --offline --lib` **505 passed / 0 failed**（基线 468，+37 = `atrack` 27 + `cli` +5 +
      `codegen` +4 + `parser` +1），`cargo check --offline --lib` 0 error / **50 warning**（改动前后告警**集合**
      逐条 diff 相同，且同一棵树 fresh 检出同为 50 ⇒ 未新增），`infy check|build|run|test examples/tour` 全
      exit 0 且 `--verify-reproducible` 0、生成 C11 仍 **12513** 字节 / 产物仍 **199975** 字节 / `blob 738` /
      `build-id 4d8250b5…55ba` **逐字节不变**（tour 无 A 轨源 ⇒ `a_track/` 不创建、链接输入一字不变，
      正是开工前定的判据）、`infy artifact info … --nodes` 0、生成 C 的 `gcc -c` 0/0、
      `(cd examples/tour && infy fmt --check)` 仍 exit **2**（F6 未裁决）；**C 侧零改动**仍复跑四条链：
      `-c infy_rt.c` 与 `-c infy_ifbc.c` 各 **0 告警**、rt **32335/0**、替身链与生产链 IFBC 各 **180/180**
      且两份 stdout `cmp` **无差异**。
      **明确未做**（登记，不假成功）：**F31**（§7.6.4 行 7 的 `#[repr(C)]` struct / ADT 不透明指针没有跨边界落点
      ⇒ §7.6.1 样例自己的 `-> *mut DecHandle` 过不了，规范样例不能构建，与 F30 同族）、
      **F32**（§7.6.2 工具链发现/注册、`recipe.toml` 审计、版本核对 `E-0604`/`--allow-toolchain-drift` 全未接）、
      **F33**（§7.6.3 项 3 的非标量 thunk 与项 5 的调试映射、§7.6.1 的 `W-0720` 与"声明了但未导出 →
      链接期 `E-0604`"映射、§7.6.5 反向导出与 `E-0724`、§7.6.6 `isolation = "process"`）。
      证据提交：**`e669834`**（`feat(D3)`）—— 上述 505/0、0/50、端到端 exit 0 + `dec_mark(41) -> 42`、
      12513/199975/`4d8250b5…55ba` 未变、四条 C 链（32335/0、180/180×2、`-c` 各 0 告警、stdout `cmp`）
      全部为该提交上的实测复跑，非引用；本节的做账行与 RUNLOG 的 cron-19 行在其后的提交里。
- [x] D4 **Rust 编码 ↔ C 虚拟机操作数个数对齐**（A2 本轮静态比对发现，未修；D2 的交叉验证必然踩到）：
      `push` Rust 2 个操作数（池索引 + 类型，`DEV-IFBC-13`）vs `runtime/infy_ifbc.c` 的 `OPS[OP_PUSH].nops = 1`；
      `box.dyn` Rust 1 vs C 0（附录 D.7 与 `runtime/IFBC.md` 都写 0 操作数，Rust 侧不符规范）；
      `guard.nonzero`/`guard.shift` Rust 1 vs C 0；`ldw` Rust 1 vs C 2（`/* ldw i, ty */`）。
      字节宽度 = `1 + 4*nops`，任一条不一致都让两边对同一镜像的指令流错位。
      **B3 轮另核实一处同族缺口，范围比"操作数个数"更大**：`func_table` 的记录布局两侧也不同 —— Rust `FuncEntry`
      是 36 字节/条（`name code_off code_len locals arity ret_ty sig sig_hash` 八个 u32 + `frame` u8 + `flags` u8 + u16 填充），
      C 侧按 40 字节/条读（`code_off code_len locals max_stack nargs ret_arity ret_sig name_str flags frame_kind` 十个 u32）。
      裁决 D4 时要把这两层（指令流 + 函数表）一起定，否则 D2 的双侧读法仍然对不上。
      验收：以附录 D 为唯一权威逐条判定哪侧改（`push k` 的类型操作数若保留，必须同时进 D.2 与 C 表），
      再让 D2 的双侧反汇编逐指令相等测试通过；结论与选择写进 `docs/spec-deviations.md`。
      **D-38 轮（2026-10-14）状态 = 裁决完毕、实现未动**。全面审计发现范围比上面写的更大（三层：
      容器包装有无 / `type_table`·`import_table`·`func_table` 记录形态 / 指令模型家族 vs 具体字节 ——
      算术块 `0x20..0x3F` 两侧字节语义整体错位，且 `guard` 字节、`field_off` 操作数、区段包装都不同；
      两侧从未交换过一字节，因为 `.inf ifbc` 恒空，所以从未现形）。裁决与新发现规范矛盾已写入
      `docs/spec-deviations.md` **D-38/D-39**（提交 `b422629`），逐项钉死哪侧改什么。
      **D4 余项（按 D-38/D-40 机械执行，无需再审计）**：
      (1) **Rust 侧 —— 已完成（提交 `d7d8991`，2026-10-15 D4(1) 轮）**：删区包装、三表改合并形状、
          `TyKind` 重编号到 `SIG_*`（前 18 行自动置标量行，`N_SCALAR_ROWS`）、guard/box.dyn 去操作数、
          ldw/field_off 补操作数、switch 解禁（`1+4(1+n)` 宽度进边界表与线性扫描、上限 48 同装载器）、
          `ldg/stg` 迁到 0x0E/0x0F、校验面另补三条对齐（高度 vs `max_stack`、`ret/ret.multi` vs
          `ret_arity`、tailcall 帧五元组并按 D-22 报 `R-0707` 而非 `R-0709`）。
          **动手时补裁了 D-38 没点名的 5 处操作数形状 + 5 处实现选择 → 偏差 `D-40`**（含"自动置的标量行
          `size/align` 留 0"这条：仓库唯一的布局真相是 ABI §1 + `hir` 的 gcc 探针，而那里没量过
          `bytes`/`dyn`，写一个没量过的数 = 编造常数）。btrack 连动：`Instance`→`Dyn` 改名 5 处、
          `push_func` 收 `max_stack`（`CodeBuilder` 的运行栈高峰值，保守上界）、guard/box.dyn 操作数清空、
          `Selected::Object` 改为按 `arity()` 构造操作数并在需要更多操作数时显式拒绝。
          证据：`cargo test --offline --lib` **423 passed / 0 failed**（基线 410，`ifbc` 6 → **19**）、
          `cargo check --offline --lib` 0 error / **50 warning**（基线 51，删死字段）、tour check/build/
          `--verify-reproducible`/test 全 exit 0 且 12513/199975/`build-id 4d8250b5…55ba` 未变、
          `fmt --check` 仍 exit 2（F6）、四条 C 链复跑 0 告警 / **32335/0** / **82/82** / **82/82** + `cmp` 无输出。
          Rust 侧的镜像字节表落成文件 `docs/internals/ifbc-encoding-rust.md`（**本轮新建**：
          `src/ifbc.rs` 的模块注释一直指向它，而它此前根本不存在，同 A3 轮 `docs/coverage.md` 那一族）。
      (2) **C 侧 —— 已完成（提交 `e5555dc`，2026-10-15 D4(2) 轮）**：OPS 表按 D.3 家族编号重排
          （`guard.nonzero/shift` → 0x27/0x2F 且 0 操作数，`add..cmp` 一族一字节 + 操作数 0 = 类型行，
          旧 `add.f64..cmpeq.f64` 与 0x3E/0x3F 让位）、`exec` 按 `types[op0].kind` 选 i64/f64 路径
          （`fam_path`；非 i64/f64 装载放行、执行 R-0706）、`push` 1→2、`ldw` 注解按 kind 判定、
          `is.dyn/cast.dyn` 走 `kind_to_dyn_tag` 表、三表读取器合并形状（type 8×u32 含 `payload_a/b`、
          import 尾 `sig_hash u32`、func 48 字节/12×u32）、`new.list/ty,count`·`new.dict kt,vt,count`·
          `new.tuple n` 按 count 弹出、17 条间隙指令全部进 OPS/校验/反汇编（11 条有执行实现，6 条
          装载通过而执行显式 R-0710 = 偏差 **D-41**、登记 **F27**）、switch 上限两侧同为 48
          （C 侧原表达式是 64，D-40 选择 5 的算术写错）、`runtime/IFBC.md` §1.2/§1.3/§1.5/§3/§3.1/§5/§6/§7
          随之改写、`runtime/test_ifbc.c` 同批改：**82 → 146 断言**（0 项放宽）。
          **两侧第一次在字节上相遇**：新夹具 `runtime/fixtures/ifbc_rust_writer.bin`（1031 字节，
          `src/ifbc.rs` 写入器的逐字节固定输出，只有 `INFY_REGENERATE_FIXTURE=1` 才重写）由 C 侧
          `test_rust_writer_fixture` 用**生产装载器**读回、过六项校验、并**执行**其中两个函数
          （`add_one(41) = 42` 走家族字节 + 类型操作数；`pool_str()` 走 `push k,ty`），
          Rust 侧 `ifbc::tests::c_loader_fixture_is_exactly_what_the_writer_produces` 断言
          "重新生成 == 夹具"且"构建期校验器对这些字节零 R-码"。
          证据：替身链 IFBC **146/146** exit 0、生产链 IFBC **146/146** exit 0 且两份 stdout `cmp` 无输出、
          `gcc -c runtime/infy_ifbc.c` 与 `-c runtime/infy_rt.c` 均 **0 告警**、rt harness
          **32335/0**、`cargo test --offline --lib` **424 passed / 0 failed**（基线 423，+1 夹具测试）、
          `cargo check` 0 error / **50 warning**、`infy check|build|test examples/tour` 全 exit 0 且
          12513 字节 C11 / 199975 字节产物 / `build-id 4d8250b5…55ba` 逐字节未变、`fmt --check` 仍 exit 2。
      (3) 交叉验证 —— 同一镜像 Rust 反汇编 == C 反汇编逐指令相等（D2 的第一批断言），再回 D1 的装载验收。
          **已完成（提交 `1f8988d`，2026-10-15 D4(3) 轮）**。做法按 §2 的建议：不动人类可读输出，
          两侧各加一份"机器可比"的规范化文本（C 侧 `infy_ifbc_dump_canonical` /
          `infy_ifbc_verify_canonical`，Rust 侧 `ifbc::dump_canonical` / `ifbc::verify_canonical`），
          行语法 = `H/T/P/F/I/L/X/S`（`runtime/IFBC.md` §6.1），逐位十进制、只含双方都保留的字段。
          **三份夹具、双向锁点**：`.bin` 由 Rust 写入器生成（`INFY_REGENERATE_FIXTURE=1` 才重写），
          `.can.txt`/`.ver.txt` 由 **C 侧**渲染（`INFY_REGENERATE_CANONICAL=1` 才重写），Rust 侧
          `ifbc::tests::canonical_render_equals_the_c_loader_render` 断言 == 同一份文件 ⇒ 谁漂谁红：
          `ifbc_rust_writer.bin`（1031 字节，另断言两侧**阻塞性**校验结论都为空）、
          `ifbc_all_ops.bin`（2083 字节，**附录 D 全部 opcode** 一条一 `I` 行，含 17 条间隙指令、
          `switch` 内联 case 表、类型操作数越界的 `?` 后缀）、
          `ifbc_verify_matrix.bin`（1890 字节，每函数一个缺陷 ⇒ `(code, func, off)` 逐条相等：
          `R-0704 ×2 / R-0705 / R-0706 ×3 / R-0707 ×2 / R-0710 / R-0713`）。
          **第一次跑就抓到三处分叉**（前两条改 C 侧、第三条改本侧；全部记入偏差 **D-42**）：
          ① `coro.resume`/`coro.throw` C 侧 `nops = 0` vs Rust `arity = 1`，而 D.8 明写 `h` ⇒
             指令宽度 `1+4*nops` 错 4 字节，C 侧会把协程指令之后的**整条指令流**读歪（本轮 `I` 行
             立刻分两截）；C 侧改 1，执行仍从操作数栈取值、`h` 是与 `ldw` 注解同类的"执行不读"注解。
          ② D.9 助记符：C 侧与两份文档写 `size_of.idx`/`align_of.idx`/`field_off.idx`，规范是
             `size_of idx`/`align_of idx`/`field_off idx`（`.idx` 是操作数；只有 `typeof.idx` 是名字）
             ⇒ 改 C 侧 + `IFBC.md` §1.2/§3.1 + `ifbc-encoding-rust.md` 表格。
          ③ 本侧 `verify_func` 的**重复报告**缺陷：操作数/邻接检查写在高度走查里，而走查把直线后继
             也 `work.push(next)` 回栈 ⇒ 同一 `(code, off)` 报 2–3 次（C 侧按边界各查一次报 1 次）。
             修：检查搬出走查（每指令一次，且不再漏掉不可达指令）+ 后继不再压栈（分支/跳转目标仍压）。
          **F26 的账**：verify 结论本轮**比过了**（矩阵那 10 条逐 `(code, func, off)` 相等，
          且写入器夹具两侧都为空），但 (a) `call.virt`/`call.embed`/`invoke.dynamic` 本侧仍判
          `R-0705`、(b) `coro.*`/`throw.inf` 的 δ 与 C 的 `sim_delta` 仍不同、(c) 操作数越界本侧在
          `decode` 就拒（集合不相交，进不了"两侧都能读"的比较）、(d) 本侧另要求"函数必须以终止指令
          收口"、(e) `W-0705` 粒度不同 ⇒ 这五条清单已逐条写进 D-42，"两侧装载期校验等价"这句话
          **仍然不许讲**，`docs/coverage.md` 按此措辞；消掉 (a)(b) = F26 的能力表扩容项。
          证据：`cargo test --offline --lib` **426 passed / 0 failed**（基线 424，`ifbc` 20 → **22**）、
          `cargo check --offline --lib` 0 error / **50 warning**（未新增）、IFBC harness
          **146 → 167 断言 / 0 FAIL**（两条链同数、stdout `cmp` 无输出）、`-c infy_rt.c` 与
          `-c infy_ifbc.c` 各 **0 告警**、rt harness **32335/0**、
          `infy check|build|test examples/tour` 全 exit 0 且 12513 字节 C11 / 199975 字节产物 /
          `build-id 4d8250b5…55ba` 逐字节未变、生成 C 的 `gcc -c` 0 error/0 warning、
          `fmt --check` 仍 exit **2**（F6 未裁决）。
          D4 三段全部落地。**证据提交：`1f8988d`**（`feat(D4-3)`）—— 上述 426/0、0/50、167/167 两条链、
          `-c` 各 0 告警、32335/0、tour 四条 exit 0 与 12513/199975/`4d8250b5…55ba` 未变、`gcc -c` 0/0、
          `fmt --check` exit 2 全部为该提交上的实测复跑，非引用；本节的做账行在其后的提交里。
          附带成果：`.gitattributes` 把 `runtime/fixtures` 的夹具钉成 `binary` / `-text` —— 本机
          `core.autocrlf=true`，没有这份属性则检出会把 C 侧写的 LF 结尾文本改成 CRLF，双侧按原始字节
          比较会因此**假红**（不是内容漂移）；动夹具前先确认这条还在（手法：`rm` 掉再 `git checkout --`，
          然后 `cmp`）。

### 阶段 E：§12 合规套件（这是唯一能声称"兼容"的东西）

- [x] E1 `conformance/cases/**`：按 §12.1/§12.2/§12.5 的分类建目录与用例文件格式（源文件 + 期望码），先从已有的单元测试里"搬运"成外部用例。
      **E1 轮（2026-10-16）落地并勾 `[x]`**：`src/conformance.rs` 从 1 行占位落成 §12 的**分类表 + 用例格式 + 运行器**
      （**11 项**单测），`conformance/cases/**` 落成 **83 条外部用例 / 17 个分类**（77 Pass、6 Blocked、**0 Fail**）。
      (1) **分类表 = 规范三张表逐字抄**（20 行：§12.1 的 9 行 1244 + §12.2 的 3 行 256 + §12.5 的 8 行 800），
          `the_category_table_adds_up_to_the_specs_own_totals` 钉住 1244/256/800/2300 与行数；
          `CATEGORY.toml` 是这张表的**渲染产物**（`INFY_REGENERATE_CATEGORIES=1` 才重写），
          `verify_category_file` 锁另一方向；加载器同时拒绝**未知分类目录**与**缺失分类目录**
          （分类名拼错会让整目录用例静默消失 = §12.5 要防的那种谎报）。
      (2) **用例格式**（规范只给了分类/数量/检查列，从未定义一个用例长什么样 ⇒ 偏差 **D-47 (a)–(h)**）：
          一个用例 = 一个目录 = `case.toml`（`id`/`category`/`clause`/`title`/`kind`/`expect`/`exit` + 可选
          `file`/`image`/`requires`/`defect`）+ 逐字节的源文件。**不**采用"期望写进被测源码注释里"那一流派
          （§12.1 有"注释"分类、§12.5 的 §9.5 分类检查"注释保留"，期望若以注释承载就自指）。
          `kind` 三档 = `check` / `fmt-idempotent` / `ifbc-verify`；§12.3/§12.4 的硬校验不进 `cases/**`（命令行为）。
      (3) **运行器走 `infy check` 自己那条链**：新落成的 `cli::check_verdict`（`load_scoped` + `analyse` +
          干净时的 `ingest_b_track`）是唯一入口，比较面 = 诊断码的排序多重集 + §13.4 退出码。
          码表外的期望码由**加载器**拒（`codes::lookup`）；缺构建期工具 = **Blocked**（§7.7.3 的前提，
          记通过是谎报、记失败是把环境说成实现）；`defect = "Fxx"` 的用例挂的仍是**规范**期望，
          不达 → Blocked，**一旦通过 → 测试变红并要求删标记**（禁止"把缺陷当通过"）。
          B 轨用例的清单写 `@PY_MINOR@`，由运行器换成**本机探针的 minor** —— 否则同一份提交的用例在测机器。
      (4) **搬运来源** = 已有的 505 项单测的源码片段与 doc comment 条款（`lexer`/`parser`/`sema`/`borrow`/`pkg`/
          `derive`/`cli`/`atrack`），落成外部用例后比较面变成"诊断码全集"，于是揪出下面五条
          （原单测多是 `contains` 式断言，多出来的码以前没人看）。
      **当场揪出并登记的缺口**：**F34**（§10 的 std 表里没有 `Vec::clone` ⇒ §4.7 的"clone 后再用"正例不可表达，
      实测 `E-0110 类型 Vec<u8> 没有方法 clone` ×3）、**F35**（**任何 `#[derive(...)]` 都过不了 `infy check`**：
      生成体调 `std::fmt::format_struct`/`format_unit`/`format_tuple`（`derive.rs:1165/1176`）而 §10 的 std 表里没有，
      实测 `E-0053 缺少返回值` + `E-0101 调用未声明的函数` + `E-0110 无法解析字段`；改 package 目录 / 加
      `import "std/fmt"` / 补 `[[bin]]`/`[[lib]]` 都不变。`derive.rs` 的 57 项断言的全是生成物**文本**，
      生成体从未被阶段 [2]-[4] 回读，而 `examples/tour` 根本没有 `derive` ⇒ "derive 已通"从来没有端到端证据）、
      **F36**（同一根因两阶段各报一次：`E-0020` ×2 且标题不同、`E-0410` ×2）、**F37**（未知 `@` 前缀报
      `E-0702` 之后级联 8 条 `E-0053`）、**F38**（§1.3 领域中立的 `pkg::domain_neutrality_violations` 有单测而
      **零 CLI 调用点**，规范点名的 `std/domain_terms.txt` 不在仓库 ⇒ 该分类结构性无用例）。
      三个空分类逐条记名而不是删目录：`1.3-domain-neutral`（F38）、`10.9-std`（断言在运行期而程序没有
      stdout 通道 = F19）、`11.1-host-protocol`（`src/host.rs` 占位）。
      **一处假红提前挡掉**：`.gitattributes` 新增 `conformance/cases/** -text` —— 这台机 `core.autocrlf=true`，
      检出会把源文件变成 CRLF，而 §2.1 的 `W-0001` **就把行尾当被测面** ⇒ 每条用例多一条诊断、
      故意写 CRLF 的正反例整个失效（与 D4(3) 轮 `runtime/fixtures` 那条同族）。
      回归全部复跑：`cargo test --offline --lib` **516 passed / 0 failed**（基线 505，+11 全在 `conformance`）、
      `cargo check --offline --lib` 0 error / **50 warning**（未新增）、`infy check|build|run|test examples/tour` 全
      exit 0 且 `--verify-reproducible` 0、生成 C11 仍 **12513** 字节 / 产物仍 **199975** 字节 / `blob 738` /
      `build-id 4d8250b5…55ba` **逐字节不变**（本轮没碰 [7]-[9]）、`infy artifact info … --nodes` 0、
      `fmt --check` 仍 exit **2**（F6 未裁决）；**C 侧零改动**仍复跑四条链：`-c infy_rt.c` 与 `-c infy_ifbc.c`
      各 **0 告警**、rt **32335/0**、替身链与生产链 IFBC 各 **180/180** 且两份 stdout `cmp` **无差异**。
      证据提交：**`75e9fc1`**（`feat(E1)`，代码 + 用例集 + 做账同一次提交）—— 上述 516/0、0/50、
      83 条用例的 77/6/0、四条 C 链（32335/0、180/180×2、`-c` 各 0 告警、stdout `cmp`）与 tour 的
      12513/199975/`4d8250b5…55ba` 全部为该提交上的实测复跑，非引用；RUNLOG 的 cron-20 行在同一提交里。
      **推送**：本轮开头第 1 次即清掉 cron-19 欠的 3 个提交（`1bc2206..ea76ab9`），`75e9fc1` 本身也第 1 次
      推上（`ea76ab9..75e9fc1`），`gh api` 回查远端 = 本地 HEAD ⇒ 现算欠账 **0**（本节的做账行提交后又 = 1，
      下一轮仍只认现算）。
- [x] E2 `infy conformance --report`：**逐分类通过率**（只报总数视为不合规，§12.5）。
      **E2 轮（2026-10-16）落地并勾 `[x]`**：`src/cli.rs` 新增 `conformance_cmd` / `conformance_report_text` /
      `conformance_rate` / `conformance_exit` / `conformance_update_golden_refused`（**+5 项 `cli` 测试**：33 → **38**），
      `conformance` 从"未实现"臂摘出。**数据面一行没动**（E1 的 `conformance::{CATEGORIES, load_cases, run_case, tally}`
      就是全部输入，运行器仍只有 `cli::check_verdict` 一条路径 = D-47(h)），所以命令行打的三档数字与 `conformance::tests`
      在测试里跑的**逐位相同** —— 这不是巧合而是要求（两处若各算一份，报告与测试就会在同一个缺口上给出两个答案）。
      **验收实测**：`infy conformance --report` → 20 行逐分类（§12.1 的 9 + §12.2 的 3 + §12.5 的 8）+ 三档小计 + 合计 =
      `83 条用例 · Pass 77 · Fail 0 · Blocked 6 · 通过率 92.8% · 规范目标 2300（覆盖 83，缺口 2217）`，exit **1**。
      三条防谎报的形状：(1) **空分类打 `n/a`** —— `1.3-domain-neutral`（缺 52）/ `10.9-std`（84）/ `11.1-host-protocol`（60）
      一条用例都没有，0/0 若渲染成 100%（或 0%）就把"这一行 §12 完全没被检查"读成"这一行有结论"（同 D2 轮
      `ifbc_empty_region_text` 那一族：措辞本身就是断言对象，所以 `conformance_report_text` 做成函数并被逐子串断言）；
      (2) **`Blocked` 进分母、不进分子**，通过率 = `Pass / 用例数`；若分母只算"判完的"，1 条通过 + 5 条阻塞 = 100%，
      正是 §12.5 要防的形状的另一半；6 条 Blocked 逐条打 `defect=F34 / F35 / F36 / F37` 与「期望 … / 实得 …」首行；
      (3) **`0` 不发给不完整的套件**：§13.4 从未给 `conformance` 分配退出码，裁 `0` 要求 20 个分类都达到 §12 的
      `required` 且 `Fail=0`、`Blocked=0`；有 `Fail` → `2`；其余 → `1`。这一条用**合成数字**单独钉
      （`conformance_exit_refuses_zero_for_anything_short_of_the_whole_suite`），否则用例涨到 2300 时没人记得"0 曾经有条件"。
      规范未定 → 选定实现 = **偏差 D-48 (a)–(g)**：(a) 退出码归属、(b) `Fail` 优先于 `Blocked`、(c) 分母与 `n/a`、
      (d) `--category` 过滤运行不构成结论（未运行的分类打 `-`/「未运行」而不是 0；指向 0 条用例的分类直接**报错**而不是打空表）、
      (e) `--update-golden` **两个分支都拒绝**（无授权 = §12.4 的授权错误；有授权 = 本实现 `cases/**` 里没有黄金文件可更新，
      §12 又明令已有用例的期望不得改变，而 §12.3 的黄金文本由 `runtime/fixtures` 两侧写入器生成 = D-45(b)，真接还需要 F29）、
      (f) §13.4 未列的开关（`--json`）拒绝而不静默忽略（同 D-35(c)/F19(b)）、(g) 默认用例根按 `CARGO_MANIFEST_DIR` 解析、
      `[tests/]` 可覆盖，`--report` 接受但不改变行为。
      顺带把拒绝臂的名单抽成 `cli::NOT_IMPLEMENTED` 常量：拒绝臂与已接线的命令**可以共享 exit 1**，只有名单本身能让
      "命令又躺回拒绝臂"变红（D1(2)/D2 那两条"上游全绿对 CLI 能不能走到它没有预测力"的第三次应用）。
      实测退出码逐条：`--report` = **1**（6 条 Blocked）、`--category 7.8-ifbc` = **1**（只跑 2 条、19 个分类未运行）、
      `--category 2-lexicali` / `--category`（缺值）/ `--category --report` / `--json` / 两个位置参数 / 不存在的用例根 /
      `--update-golden`（± `--i-know-this-is-breaking`）= **1** 且每条点名拒绝理由。
      回归全部复跑：`cargo test --offline --lib` **521 passed / 0 failed**（基线 516，+5 全在 `cli`）、
      `cargo check --offline --lib` 0 error / **50 warning**（未新增：改动前后的告警**集合**逐条 diff 相同，且 HEAD 用
      `git archive` 解到 `target/scratch/basecheck` 全量重检同为 50）、`infy check|run|test examples/tour` 全 exit 0、
      `infy build examples/tour` exit 0 且生成 C11 仍 **12513** 字节 / 产物仍 **199975** 字节 / `blob 738` /
      `build-id 4d8250b58122ca2b76132029955e2d2005156dc0a6b021bf5f4ae761e5fd55ba` **逐字节不变**（本轮没碰 [7]-[9]）、
      `--verify-reproducible` exit 0、`infy artifact info … --nodes` exit 0、生成 C 的 `gcc -std=c11 -Wall -Wextra -I runtime -c`
      exit 0（**0 error / 0 warning**）、`(cd examples/tour && infy fmt --check)` 仍 exit **2**（F6 未裁决，未变）；
      **C 侧零改动**（`.c`/`.h` 一行没动）仍复跑四条链：`gcc -c runtime/infy_rt.c` 与 `-c runtime/infy_ifbc.c` 各 **0 告警**
      exit 0、rt harness **32335 assertions / 0 failures** rc **0**（在 `target/scratch` 里跑）、替身链与生产链 IFBC 各
      **180 asserts / 180 pass / 0 FAIL** rc **0** 且两份 stdout `cmp` **无差异**。
      **明确未做**（不用假成功掩盖）：§12 的**对外通过率表**（落进 `docs/coverage.md` 与 README + 显式列"距 100% 还差哪些类"）
      = **E3**；§12.3 的黄金文件更新（`--update-golden` 现两分支都拒绝）；§12.4 的等价性矩阵（wheel ≡ 源码、`-O0` ≡ `-O3`、
      `lto=false` ≡ `fat`、A 轨同进程 ≡ `isolation="process"`）一档都跑不了，因为 F12/F19/F29/F31/F32 仍开着；
      三个空分类的成因仍是 F38 / F19 / `src/host.rs` 占位；6 条 Blocked 的期望挂的是**规范**期望而不达 = F34/F35/F36/F37，
      **没有**为了让报告变绿改过任何一条期望。**本轮没有修掉任何实现缺陷**（`conformance::*`、前端、C 侧行为一字未动）。
      证据提交：**`d3f5a80`**（`feat(E2)`）—— 上述 521/0、0/50、83 条的 77/0/6、exit 1、`--category` 与九种误用的退出码、
      12513/199975/`4d8250b5…55ba` 未变、`gcc -c` 0/0、四条 C 链（32335/0、180/180×2、`-c` 各 0 告警、stdout `cmp`）
      全部为该提交上的实测复跑，非引用；本节的做账行与 RUNLOG 的 cron-21 行在其后的提交里。
- [x] E3 把通过率表落进 `docs/coverage.md`，并在 README 明确"距 100% 还差哪些类"。**在 100% 之前，任何文档不得出现"INFY v2.0 兼容"字样。**
      **E3 轮（2026-10-16）落地并勾 `[x]`**：表格落进 `docs/coverage.md` 新增的 **§6**（20 行 × 11 列 =
      slug / §12 表 / 分类名原文 / 要求 / 已有 / Pass / Fail / Blocked / 通过率 / 缺口 / 非满分的原因，
      + 三档小计 + 合计 + 缺口三分类那一行 + §6.1 逐类读法 + §6.2 用例格式表达不了的那一面 + §6.3 红线），
      README 新增「**距 §12 的 100% 还差哪些类**」一节，`conformance/README.md` 改为指向 §6 并说明它自己那张表
      **刻意不复制通过率**（同一份数字在两处各算一遍 = 同一个缺口两个答案，D-47(h) 的同一族）。
      (1) **数字全部从命令来**：`infy conformance --report` 是数据源（P29），本轮**没加、没改任何一条用例或期望**，
          合计行仍是 `83 条用例 · Pass 77 · Fail 0 · Blocked 6 · 通过率 92.8% · 规范目标 2300（覆盖 83，缺口 2217）` ⇒ exit **1**。
      (2) **副本配了逐格回核**（`conformance` **11 → 14**）：`the_pass_rate_table_in_coverage_md_matches_the_corpus`
          要求行的存在/数量/顺序等于 `CATEGORIES`、前 10 列等于 `conformance::tally`、通过率用 `cli::conformance_rate`
          这**一个**格式化函数（为此改 `pub(crate)`）、"非满分的原因"列点名的 `Fxx` 必须与该分类实际挂着的 `defect`
          集合**相等**（少写、多写、写错都红）、空分类行以"结构性空分类"开头、小计/合计/缺口行按整行字符串比对。
      (3) **"距 100% 还差哪些类"分三类点名**（把 Blocked 写成待补用例、把空分类写成不适用都是谎报）：
          覆盖缺口 = **20/20 行** `short` > 0、合计 2217 条；结构性空分类 = 3 行 / 196 条
          （`1.3-domain-neutral` = **F38**、`10.9-std` = **F19**、`11.1-host-protocol` = `src/host.rs` 占位）；
          Blocked = 6 条（**F34** ×1、**F35** ×2、**F36** ×2、**F37** ×1）。另列第四类：§12.3 黄金文件
          （`--update-golden` 两分支仍拒 = D-48(e)）与 §12.4 等价性矩阵四档（一档都跑不了 = F12/F19/F29/F31/F32）。
          **先划读法线：通过率 ≠ 合规率** —— 92.8% 是"已写的 83 条过了 77 条"，§12.4 的 100% 是"2300 条全过 + 黄金 + 矩阵"，
          这就是 D-48(a) 把 `0` 裁成"20 个分类都达到 `required` 且 Fail=0、Blocked=0"的理由。
      (4) **红线从约定变成机检**：`no_markdown_doc_claims_the_compatibility_name` 扫全仓 `.md`（排除 `spec/` 那份规范原文），
          任何一行出现那句声称而**没有否定标记** ⇒ 红；出现在禁令的引用里是允许的（BACKLOG 的任务行、RUNLOG 的历史行、
          各文档的红线句都可搜索，要挡的是肯定句）。`the_front_facing_docs_restate_the_refusal` 反过来要求
          README / `docs/coverage.md` / `conformance/README.md` / `docs/status.md` **各自**都还写着那句禁令 ——
          否则"把红线删干净"也能通过上一条。**三条测试都验过能变红**（改 `9.5-fmt` 行的数字 / 加一句肯定式声称 /
          删掉红线句 ⇒ 三条各自 FAILED，随后逐字恢复）。
      (5) **顺带修掉两处过期声称**（同族认法 = 经验库 `infy-doc-claims-vs-evidence`）：`docs/status.md` 的"仍未实现"
          挂了三轮的"目前外部用例为 **0**，逐分类通过率不可测"（E1 就有 83 条）改成 83 条 / 3.6% 并写明 E1/E2/E3 各自落了什么；
          本节旧指针里"覆盖缺口 = 20 行里 17 行 > 0"**是错的** —— 17 是"有用例的分类数"，实测 20/20 行都欠
          （最小的一行是 `7.8-ifbc` 的 62 条），`conformance_exit` 的 `categories_short` 就是 20。
      (6) **本轮自己造的测试隔离缺陷（不是实现缺陷，已修）**：`run_case` 把用例落成 `target/scratch/conformance/<用例 id>`，
          目录名只有 id ⇒ 同进程两条测试跑同一套用例时，后一条的 `remove_dir_all` 把前一条正在读的 module 删在半路，
          现场症状是 `2-lexical-0001` 假报 `E-0600 产物无入口`（一个语义码，完全不像文件竞争），单跑各自绿、并跑红。
          修 = `CORPUS_SERIAL` 静态锁，跑用例集的三条测试（含 `INFY_CONFORMANCE_PROBE=1` 那条作者工具）都先取锁。
      回归全部复跑：`cargo test --offline --lib` **524 passed / 0 failed**（基线 521，+3 全在 `conformance`；分组计数见
      `docs/status.md` 的 E3 一节）、`cargo check --offline --lib` 0 error / **50 warning**（未新增：HEAD 用 `git archive`
      解到 `target/scratch/basecheck` 全量重检，与工作树的告警**集合**逐条 `diff` 相同，各 50 条）、
      `infy check|build|run|test examples/tour` 全 exit 0、生成 C11 仍 **12513** 字节 / 产物仍 **199975** 字节 / `blob 738` /
      `build-id 4d8250b58122ca2b76132029955e2d2005156dc0a6b021bf5f4ae761e5fd55ba` **逐字节不变**（没碰 [7]-[9]）、
      `--verify-reproducible` exit 0、`infy artifact info … --nodes` exit 0 且节点表 6 行 = 8/9/10/11/16/19、
      生成 C 的 `gcc -std=c11 -Wall -Wextra -I runtime -c` exit 0（**0/0**，5723 字节 .o）、`fmt --check` 仍 exit **2**（F6 未裁决）；
      **C 侧零改动**仍复跑四条链：`-c infy_rt.c` 与 `-c infy_ifbc.c` 各 **0 告警**、rt **32335/0**（**CWD 必须是 `target/scratch`**：
      本轮先在 `target/scratch/e3/` 跑出 2 条假失败 + exit 139，换回去就绿）、替身链与生产链 IFBC 各 **180/180** 且 stdout `cmp` 无差异。
      **明确未做**：§12 的**数量**（还差 2217 条，E3 一条没填）、§12.3 黄金更新、§12.4 矩阵四档、三个空分类的实现
      （F38 / F19 / `host.rs`）、6 条 Blocked 背后的 F34/F35/F36/F37；"两侧装载期校验等价"仍不许讲（F26 前半 / D-42 (a)–(e)）。
      **E3 落的是缺口表，不是达标声明**：100% 之前那句声称仍然不许出现在任何文档里（现在有测试挡）。
      证据提交：**`008bd93`**（`feat(E3)`）—— 上述 524/0、0/50（告警集合逐条 diff）、83 条的 77/0/6 与 exit 1、
      12513/199975/`blob 738`/`4d8250b5…55ba` 未变、`--verify-reproducible` 0、`gcc -c` 0/0、四条 C 链（32335/0、
      180/180×2、`-c` 各 0 告警、stdout `cmp`）全部为该提交上的实测复跑，非引用；本节的做账行与 RUNLOG 的 cron-22 行在其后的提交里。

### 阶段 F：工程卫生（每轮顺手做一点，不许它长大）

- [x] F1 `.github/workflows/ci.yml`：`cargo fmt --check`? 不适用（无 rustfmt 约定）→ 只做 `cargo build --offline --release` + `cargo test --offline` + `gcc` 跑 `runtime` 测试。
      **cron-26 轮收尾（2026-10-16）= 本条勾 `[x]`，凭据是含修复的那一轮**：**run `38912466381`（run_number 4 / head_sha `c7312eb`
      = 上面那条 EOL 次序修复的提交）= conclusion `success`，步 3-12 逐条 `success`**（步 3 正是 run #3 红的那一步，
      远端打印 `core.autocrlf = true` ⇒ 守卫是在真条件下跑的，不是被绕开）。远端实数取自 `gh run view …--log`
      （957 行，`FAILED`/`panicked` 命中 **0**）：步 7 `cargo test --offline` = **531 passed / 0 failed**、步 8 `cargo check --offline --lib`
      告警数 = **0**、步 9 `runtime/infy_rt.c：0 告警` + `runtime/infy_ifbc.c：0 告警`、步 10 rt **32335 assertions / 0 failures**、
      步 11 两条 IFBC 链各 **180/180** 且 `cmp` 过、步 12 tour 四条 + `--verify-reproducible`（两目录产物字节相同 = **221666**）+
      `artifact info --nodes` 全 exit 0。**验收条件的读法在这里定死，免得下一轮拿"做账提交也须绿"无限自指**：
      勾 `[x]` 认的是**包含该轮交付的那个 commit 触发的 run**（= run #4）；此后的纯文档提交触发的 run 只是确认，
      不是新增的前置条件 —— 但**任何一次 run 变红就把本条重新打开**并按逐条根因处置，这条不变。
      本条**不声称**：§12 兼容（覆盖 83/2300，`conformance --report` 仍 exit **1** = D-48(a)）、§14 导览已是规范写法
      （`fmt --check` 仍 exit **2** = F6）、两侧装载期校验等价（F26 前半 / D-42 (a)–(e)）。
      **cron-26 轮后半（2026-10-16）：本条一度从 `[x]` 回到 `[ ]`** —— 勾上之后**那笔做账提交自己触发了 run `38910330820`（run_number 3）= `failure`**，
      红在**步 3「检出没改写工作树」**，红的正好一个文件：`conformance/cases/2-lexical/2-lexical-0002/main.infy`。
      **根因是 F1 自己的修法有缺陷**：`.gitattributes` **后匹配优先**，为修 run #1 假红而加的全局 `*.infy text eol=lf` 写在
      `conformance/cases/** -text` **之后** ⇒ 全局规则盖掉语料例外 ⇒ 那条**故意带 6 个 CRLF 对**的正反例被 clean 过滤器抹成 LF
      ⇒ 归一化结果 ≠ blob ⇒ 在 `core.autocrlf=true` 的检出里**永久 dirty**。本机 `git clone` 到 `target/scratch/` 当场复现
      （`porcelain` 恰这一条、`check-attr` 给 `text: set / eol: lf`）；**对照组** = `2-lexical-0001` 只有 **1 个裸 CR、0 个 CRLF 对**
      ⇒ clean 无事可做 ⇒ 它不脏（与远端只报一个文件逐字相符）。**字节其实没被 smudge 改写**（工作树仍是 6 个 CR，实测）
      ⇒ 这是「守卫红而用例语义还活着」那一族；也因此 **run #2 的步 3 对同一条规则没红** —— **观察到的事实是**：同一棵树、同一份属性表，
      run #2 步 3 绿而 run #3 步 3 红，且隔离探针里 `git status` 的读数会**随时间翻转**（刚 clone 后 0 行、几分钟后 1 行）
      ⇒ 守卫的结论不是由树的内容单独决定的。**归因（机制推断，不是本轮直接量到 git 内部）**：`git status` 在 stat 缓存
      可信时不比内容（racy-clean 那一族）。**可执行的那句结论**：`git status --porcelain` 当行尾/改写守卫不可靠，两个方向都不可靠
      —— **「守卫绿」从来不等价于「树干净」**（要不要让守卫连内容一起查，留给下一轮，本轮不扩大改动面）。
      **修法已落地并双向验证**：`.gitattributes` 把 `conformance/cases/**`（含 `**.infy` / `**.infy.toml`）的 `-text`
      **重新声明在全局规则之后**；新测试 `the_corpus_eol_exception_is_declared_after_the_global_infy_rule` 两头钉 ——
      ① 次序（`rposition` 比较，反了就红并指名两行行号）② 工作树里那两条正反例仍是它声称的形状（CRLF 对 ≥ 6 / 裸 CR 且 0 个 CRLF 对）。
      **两条负对照都实测变红**：次序翻回去 → 红；把 0002 的 CR 抹掉 → 红并报「只剩 0 个 CRLF 对」；随后 `cmp` 验证两文件字节复原、
      `git status` 里语料文件不再出现。基线换为 `cargo test --offline --lib` **531 passed / 0 failed**（+1 = `conformance` 18 → **19**）、
      `cargo check --offline --lib` **0 error / 0 warning**。
      **勾 `[x]` 的条件仍是「那一轮真 run 绿」**：run #2 绿（步 7-12 的远端实数已拿到，见下一段），run #3 红（本条缺陷），
      修复后的 **run #4** 才是本条的最终凭据 ⇒ **下一轮开头回查 `gh api …/actions/runs?branch=toolchain` 里 run #4 的逐步结论**，
      绿了就勾 `[x]`、红了照实记，**不许**为了让它绿而放宽步 3 的守卫。
      **cron-26 轮前半（2026-10-16）= run #2 十二步逐条 `success`**（当时据此勾了 `[x]`，随后 run #3 暴露出上面那条缺陷 ⇒ 已回退）：本轮开头 `scripts/push-branch.ps1`
      第 **1** 次即 exit 0（`1896c2a..6efb926`，`gh api …/git/refs/heads/toolchain` 回查 = 本地 HEAD ⇒ 现算欠账 0，
      cron-24/25 欠的 **7** 个提交全部清掉），推送当场触发的 **run `38908208089`（run_number 2, event push, head_sha `6efb926`）
      conclusion = `success`**，且 **12 步逐条 `success`**（`gh api …/actions/runs/38908208089/jobs` + `gh run view --log` 两份都取了，
      日志 956 行、全仓 `FAILED`/`panicked` 命中 **0**）。**run #1 从没跑过的那 5 步（步 8-12）这轮第一次在远端跑，全部实到数字**：
      步 7 `cargo test --offline` = `running 530 tests` → **530 passed / 0 failed**（另有 bin 的 0 项、doc-test 的 0 项）
      ⇒ **EOL 修复在远端生效**（步 3「porcelain 为空 + `grep -rlU` 查 CR 字节」两道守卫都过，run #1 那三条 `W-0001` 假红消失）；
      步 8 告警数 = **0**；步 9 两份 `.c` 各打「0 告警」（stderr 空才走得完）；步 10 rt **32335 assertions / 0 failures**
      （`cd target/scratch` 那条前提在 runner 上同样成立）；步 11 替身链与生产链 IFBC 各 **180 asserts / 180 pass / 0 FAIL** 且 `cmp` 通过；
      步 12 tour 的 `check|build|run|test` + `--verify-reproducible`（两个独立构建目录产物字节相同）+ `artifact info --nodes`
      全部 exit 0，**节点表 6 行 = 8/9/10/11/16/19 与 §8.4 金样逐行相同**、生成 C11 **12513** 字节与本机逐字相符、
      `unreproducible false`。**两条只认远端的供给事实**：runner 的 `gcc` 在 PATH（步 5 success）、`setup-python@v7` 装的是
      **CPython 3.14.8**（本机 3.14.6）⇒ `btrack::tests::py_unit_fixture_is_exactly_what_the_ingest_produces` 在 3.14.8 上仍 `ok`，
      「B 轨夹具回核只对本机那个 patch 成立」这句不成立。**一条新的基线口径教训**（照实记，不当已解决）：远端 tour 产物是
      **221666 字节 / build-id `e39398bc…a5be`**，本机一直记的是 **199975 / `4d8250b5…55ba`** ⇒ 这两个数**不是**跨机常数，
      而是宿主 `cc` 的函数（远端 `.inf meta` 自己写着 `source_toolchain gcc 15.2.0`，本机 MSYS2 是 16.2.0；
      差的只有镜像 220864 vs 199173，**段 blob 738 + 段尾 64 两侧逐字节同**）。CI 因此**只打印不门禁**这些数是对的；
      谁把它们当断言，就是把 CI 永久钉红。勾 `[x]` 只声称「那一次真 run 的 conclusion = success + 步 8-12 的远端数字已知」，
      不声称「§12 兼容」（覆盖仍 83/2300）、不声称「`fmt --check` 过」（F6 仍 exit 2）、不声称「两侧装载期校验等价」（F26 前半 / D-42 (a)–(e)）。
      **F2 轮（2026-10-16）把下面那段「远端还没有 workflow」的旧声称作废并给出真结论**：推送第 1 次即成（`6fceaa5..1896c2a`），
      `gh api …/actions/workflows` 由 **0 → 1**、`…/actions/runs?branch=toolchain` 出现 **run 38892797672（run_number 1, event push）**
      ⇒ **分支上首条 workflow 不需要人工批准**（过去两轮悬着的那个问题就此有答案）。该 run **conclusion = failure**，逐步结论：
      步 1-6 全 `success`（含 **Provision CPython 3.14** 与 **工具链自检** ⇒ `windows-latest` 上 `gcc` 在 PATH、`setup-python@v7` 有 CPython 3.14，
      「runner 供给」那两条疑问**都不成立**、不需要改 yaml 的供给面）；步 7 `cargo test --offline` **failed**（`526 passed; 3 failed`），步 8-12 因 `set -e` 之后全部 `skipped`。
      **3 条红的都是同一根因，而且是本仓库第三次踩行尾**：`cli::tests::a_module_without_embeds_produces_no_images` /
      `run_executes_the_tour_and_exits_zero` / `test_refuses_cov_and_runs_zero_tests_where_there_are_none`，日志里是
      `warning[W-0001]: CRLF 行结束符（共 28 处 / 共 38 处）` 打在 `cmd/runner/main.infy` 与 `core/build/mod.infy` 上 ⇒ 断言 `left: 2, right: 0`。
      根因 = runner 的 `core.autocrlf=true` 把**没有 EOL 属性**的 `examples/**.infy` 检出成 CRLF，而 §2.1 的 `W-0001` 把行尾本身当被测面；
      本地永远是 LF ⇒ 本地 529 项全绿看不见它。**更要紧的是那条守卫本身是错的判据**：`git status --porcelain` 为空**证明不了**字节没被改写
      （clean 过滤器把 CRLF 换回 LF 再比较），所以「检出没改写工作树」这一步在 run #1 里是 `success` 而工作树其实是 CRLF。
      **修法两条同批**（不是放宽断言）：`.gitattributes` 加 `*.infy text eol=lf` + `*.infy.toml text eol=lf`；
      CI 的守卫步加一条直接查输入面字节 —— `LC_ALL=C grep -rlU CR --include=*.infy --include=*.infy.toml examples` 命中即红并打名单
      （`conformance/cases` **不查**，那里故意有写 CRLF 字节的正反例）。本地负对照实测：LF 树命中 **0** 条，把 `examples/tour` 的两个 `.infy`
      改成 CRLF 后命中 **2** 条并指名这两个文件；`infy check` 对同一份 CRLF 副本 exit **2** 并打 2 条 `W-0001`（与远端逐字相符）。
      新断言也钉进测试（`the_ci_workflow_is_windows_only_and_keeps_the_three_anti_false_red_guards` 多两条：`grep -rlU` 必须在、
      `.gitattributes` 里 `*.infy` 必须在）。**本条仍 `[ ]`**：勾它的条件是那**一次真 run** 的 conclusion = success，而 run #1 是红的；
      修复已推送 ⇒ **下一轮 = `gh api …/actions/runs?branch=toolchain` 取 run #2 的逐步结论**（还可能在步 8-12 红，那 5 步在 run #1 里是 skipped，从没在远端跑过一次）。
      **F1 轮（2026-10-16）= 实现与文档全部落地，但本条保持 `[ ]`**：验收条件按 §2 的 F1(4) 只认 `gh api …/actions/workflows`（及 runs）的**回查**，而本轮 `git push origin HEAD:toolchain` **三次全败**（3×`Recv failure: Connection was reset`，同一时刻 `gh api` 正常 ⇒ 仍是 `github.com:443` 抖动，不是 token/配置），远端 `toolchain` 仍 = `6fceaa5`、`…/actions/workflows` = **0**、`…/actions/runs` = **0** ⇒ 远端**还没有这条 workflow**，「CI 绿」与「CI 跑过」两句都不许写。**卡在哪**：推送。**下一轮从哪继续**：开头先补推 `ae2c58e` + 做账提交，再 `gh api …/actions/runs?branch=toolchain` 回查 run 是否被创建（首条 workflow 常需一次手动批准）；红了就按「runner 供给」（`gcc` 在 PATH 吗、`setup-python` 的缓存里有 3.14 吗）逐条判定，那两条在 yaml 里都是「缺了就红并打 PATH」而不是「缺了就跳」。**本地已实测的部分不重做**（下列数字均为 `ae2c58e` 所在工作树的复跑，非引用）。
      **F1 轮（2026-10-16）落地（本条仍 `[ ]`，见上）**：新建 `.github/workflows/ci.yml`（单 job、11 步 = 2 个 `uses` + 9 个 `run`）+
      `.gitattributes` 一条把 workflow 自己钉成 `eol=lf` + README 的目录表与顶部 CI 行 + `docs/coverage.md` **P30**。
      **门禁内容**（逐条与 §1 的证据命令同源，本地按 GitHub 的执行方式 `bash --noprofile --norc -eo pipefail` 重放）：
      `cargo build --offline --release` exit **0**（23.8s）→ `cargo test --offline` exit **0**（**527 passed** + bin 的 0 项 + doc-test 的 0 项）→
      `gcc -std=c11 -Wall -Wextra -c runtime/infy_rt.c` 与 `-c runtime/infy_ifbc.c` 各 **0 告警**（stderr 0 字节才算过）→
      rt harness **32335 assertions / 0 failures** → IFBC 替身链与生产链各 **180/180** 且两份 stdout `cmp` 无差异 →
      tour 的 `check|build|run|test` + `--verify-reproducible`（199975 == 199975）+ `artifact info --nodes`（节点表 6 行 = 8/9/10/11/16/19）全 exit **0**。
      `cargo check --offline --lib` 的告警数（**50**）在 CI 里**只报不门禁** —— F2 未清，门禁等于假装它已清。
      **`cargo fmt --check` 确实不适用**：本仓库没有 rustfmt 约定，`src/` 全文不是 rustfmt 形状（跑一次会产生大面积 diff ⇒ 等于再造一套风格真值源）。
      **三条防假红由测试钉住而不是注释**（`conformance` **14 → 17**）：`the_ci_workflow_covers_the_build_the_tests_and_both_c_harnesses`
      （命令面少一条 = 那一环从此没人跑）、`the_ci_workflow_never_sets_the_regeneration_switches`（四个重写夹具的开关只许出现在注释里，
      赋值即红 —— 否则「双侧逐字节比较」变成「两侧各写一遍再比一遍自己」）、
      `the_ci_workflow_is_windows_only_and_keeps_the_three_anti_false_red_guards`（每一行 `runs-on` 都须含 `windows` + 工作树守卫
      `git status --porcelain` 必须在 + rt harness 的 `cd target/scratch` 必须在 + `.gitattributes` 那条 `eol=lf` 必须在）。
      **只有 Windows**（阶段 [9] 产 PE + `INFYART2` 追加段、`std.fs` 走 `CreateFileW` ⇒ 别的平台跑的不是这 527 项测过的形状，
      没加 matrix 假装双平台）；**CPython 用官方 `actions/setup-python@v7` 装 3.14**（`py_unit_fixture_bytes()` 声明 `py = "3.14"`，
      别的 minor ⇒ `E-0713` ⇒ §6 表回核红 —— 按旧指针的裁定：补解释器而不是放宽断言）；`cc` 先查 PATH 再查四个常见目录，
      都没有就带着 `PATH=` 显式失败，**没有「缺工具就 skip」的分支**。
      **两条刻意不进 CI**（写进 yaml 注释，防下一轮顺手补上）：`infy conformance --report` 今天 exit **1**（D-48(a)：`0` 要求 20 个分类
      都达到 `required` 且 Fail=0、Blocked=0，而覆盖只有 83/2300）、`infy fmt --check examples/tour` exit **2**（F6 未裁决）——
      把它们当门禁就是把缺口读成回归。
      **本轮另修掉一处 E3 遗留的测试隔离缺陷**（不是实现缺陷）：`CORPUS_SERIAL` 定义在 `conformance::tests` 里，而 `cli::tests` 的两条
      测试直接调**公开的** `conformance::run_case` 跑同一套用例 ⇒ 同进程两个用例集运行器照旧互删 module；本轮加 3 项只读测试改变了
      线程调度后现形：`7.7-b-track-0003` 假报「系统找不到指定的路径 (os error 3)」、`cli` 那条读到 `Fail = 2`，而**单跑各自全绿**。
      修 = 锁挪到共享路径的被碰点（`run_case` 自己持模块级 `SCRATCH_SERIAL`），`mod tests` 里那把锁与三处取锁行删除。
      回归：`cargo test --offline --lib` **527 passed / 0 failed**（基线 524，+3 全在 `conformance`）、`cargo check --offline --lib`
      0 error / **50 warning**（未新增）、`infy check|build|run|test examples/tour` 全 exit 0、`--verify-reproducible` exit 0、
      生成 C11 仍 **12513** 字节 / 产物仍 **199975** 字节 / `build-id 4d8250b5…55ba` 逐字节不变（没碰 [7]-[9]）、
      生成 C 的 `gcc -c` 0 error / 0 warning（5723 字节 .o）、`infy conformance --report` 仍 exit **1**（83 = 77/0/6 · 92.8% 一字未变）、
      `fmt --check` 仍 exit **2**；**C 侧零改动**仍复跑四条链（两份 `-c` 各 0 告警、rt **32335/0**、两条 IFBC **180/180** + `cmp` 无差异）。
      **验收只能验到「命令 + 文件 + 远端是否登记」**：远端那次 run 的实际结论只认 `gh api …/actions/runs` 的回查，写在紧随其后的
      RUNLOG `cron-23-push` 行里；本机量不到 runner 镜像装了什么（`github/runner-images` 在本机 API 返 404），
      所以 `gcc` 与 Python 3.14 两条都做成「缺了就红并打 PATH」而不是「缺了就跳」。
- [x] F2 消 40 条编译告警（unused/dead code），每轮清一批，`cargo check` 输出为 0 warning 时勾掉。
      **F2 轮（2026-10-16）一次清零**：口径 `cargo check --offline --lib --message-format=short`（先 `touch src/lib.rs`）
      实测 **50 → 0**、0 error；**没有用 `#[allow(...)]` 消数**，也没新增。形状分解与逐条去处见 `docs/status.md` 的 F2 一节、
      对外行 = `docs/coverage.md` **P2**。两处判成「没接上」的都接上了：§9.6 的 `[lints]`（裁定 = 偏差 **D-49**，
      成对断言的测试 1 条）与 wheel 归档的成员偏移（`lho` → `ZipEntry.data_off`，测试 1 条 + **负对照实测**：
      把 `data_off` 改回写死 0 该测试即红）。基线换为 `cargo test --offline --lib` **529 passed / 0 failed**
      （+2 = `cli` 38→**39**、`btrack` 30→**31**）、`cargo test --offline` 全目标 exit 0（529 / bin 0 / doc 0）、
      `cargo build --offline --release` exit 0（22.5s）、`infy check|build|run|test examples/tour` 全 exit 0、
      `--verify-reproducible` exit 0（199975 == 199975）、C11 仍 12513 字节 / 产物仍 199975 字节 /
      `build-id 4d8250b5…55ba` 逐字节不变、C 侧四条链复跑未变（两份 `-c` 各 0 告警、rt 32335/0、IFBC 两条链 180/180 + `cmp` 无差异）、
      `infy conformance --report` 仍 exit 1（83 = 77/0/6 · 92.8%）、`fmt --check` 仍 exit 2（F6）。
      **F2 的口径只覆盖 `--lib`**：release 构建与 bin 目标的告警未逐条清理（本轮改动不涉及它们的源代码形状）。
- [x] F3 把 `push*.log`/`rt_tests`/`ifbc_tests` 等一次性产物加进 `.gitignore`，仓库里只留 `docs/RUNLOG.md` 这一份审计线。
      **F2 轮顺手做掉的一项**：删掉被跟踪的 `src/fmt.rs.tmp`（3984 行的旧 `fmt.rs` 快照，`418a34c` 起入库、
      cargo 不编译它、无人引用，与 `src/fmt.rs` 已差 1382 行）。
      **F3 轮（2026-10-16）做完剩下那一族并勾 `[x]`**：`.gitignore` 从"记具体名字"（原来只有 `push.log` 一条，
      所以 `push2.log`/`push3.log` 一路入库）改成"记**产物形状**" = `*.log` + `logs/` + `*.tmp` + `*.o` +
      无扩展名那一族（`/rt_tests`、`/ifbc_tests`、`/ifbc_real`、`/a.out` —— `cleanup.ps1` 的白名单里就有它们，
      只写 `*.exe` 的话同一命令少打个后缀就又是一条脏文件）+ `/chunk.txt`（某次截断会话留下的 Rust 碎片，
      全仓库零引用：`grep -rn 'chunk\.txt'` 除自身为空）。
      **仍在跟踪的 5 项只从索引里摘掉**（新脚本 `scripts/untrack-artifacts.ps1`，`git rm --cached` ⇒ 工作树
      一字节未动、文件全部留在磁盘上；那些 log 是历史轮次的现场记录，删掉等于销毁证据，F3 要的是"仓库里
      只有一份审计线"而不是本机不留痕）。§0.0 四条硬规矩齐：默认干跑、幂等、动作逐条进 `logs/untrack-artifacts.log`
      （含回滚命令 `git add -- <路径>`）、白名单**封闭**（`docs/`/`spec/`/`src/`/`runtime/`/`conformance/`/
      `scripts/`/`.github/`/`.gitignore`/`.gitattributes` 命中即拒，解析到仓库外即拒）。
      实测：干跑命中 **5**、拒绝 **0**；`-Apply` exit **0**、`VERIFY mode=APPLY 命中=5 失败=0 剩余跟踪=0`；
      复跑 = `NOOP` exit **0**（幂等）；`git ls-files | grep -Ei '\.(log|tmp|o)$|^logs/|chunk\.txt'` = **0** 行；
      `git check-ignore -v` 逐条命中 `.gitignore:15:*.log` / `:16:logs/` / `:17:*.tmp` / `:18:*.o` / `:3:*.exe`；
      5 个文件 `ls` 全部在场。细节见 `docs/status.md` 的 F3 一节与 `docs/coverage.md` **P31**。
      **两条不是"顺手"的判断**：① 反向红线进了测试 —— 名单宽到 `*.bin`/`*.md`/`*.rs` 或某个整目录会让真值源
      （跨语言逐字节夹具、逐条款文档）**悄悄脱离跟踪而测试照样全绿**，所以新测试两头都查（六条必需模式按
      **整行相等**比对，`contains` 会被 `*.logx` 糊过去；十四种禁止形状一个不许出现）；② 「`.gitignore` 自己会不会
      也被 `core.autocrlf` 改坏」没有猜：隔离 `git init` 仓库里写一份 **CRLF** 的 `.gitignore`，两条模式照常命中
      ⇒ **不**给它补 `text eol=lf`（行尾这一族 F1 的 run #1 已经红过一次，值得每次实测而不是背规则）。
      回归：基线 `cargo test --offline --lib` **530 passed / 0 failed**（+1 全在 `conformance`：**17 → 18**）、
      `cargo check --offline --lib` **0 error / 0 warning**、`cargo build --offline --release` exit 0、
      tour 的 `check|build|run|test` + `--verify-reproducible` 全 exit **0**（两份 `ci.exe` 各 199173 字节且 `cmp` 相同）、
      C11 仍 **12513** 字节 / 产物仍 **199975** 字节 / `build-id 4d8250b5…55ba` 逐字节不变（`src/` 生产代码一字未动）、
      `infy conformance --report` 仍 exit **1**（83 = 77/0/6 · 92.8%）、`fmt --check` 仍 exit **2**（F6）；
      **C 侧零改动**仍复跑四条链（两份 `-c` 各 **0 告警**、rt **32335/0**、两条 IFBC **180/180** + `cmp` 无差异）。
- [x] F4 `infy lsp`、`std.net` TLS、`dyn Trait` vtable 偏移表：要么实现，要么在 `docs/spec-deviations.md` 里保持"明确未实现"的记录，不许静默。
      **F4 轮（2026-10-16）走"记录"这条验收路** ⇒ 裁定 = 偏差 **D-50(a)–(c)**（交付提交 = **`e77d180`**，
      推送第 1 次即脚本 exit 0；4 条锁点与全部数字在 `docs/status.md` 的 F4 一节）。为什么不走实现：三件里两件被**规范本身**挡住 ——
      附录 C-7「仍缺 ④」明写 LSP 的增量诊断与 §9.4 的逐字节一致性从未定义（实现了也只能造一个看起来在服务的空 server = 假成功），
      §10.4 又要求"TLS 后端由 `.inf rt` 段内置"而 §1.3 的零第三方依赖约束下没有可依赖的密码学实现（`runtime/infy_rt.c` 里
      grep `TLS` 只命中 thread-local 的 `INFY_TLS` 宏 —— **同一三字首两种含义**）。第三件（vtable）是唯一有真实落点的：
      偏移表**由本实现定死**并写进 `docs/internals/runtime-abi.md` §1（`drop@0:8 size@8:8 align@16:8`、方法 `i` = `24+8i`、
      `total = 24+8n`、胖指针 16/8），`hir::Layouter::vtable_record`（新增，`vtable_layout` 改为委托它）是唯一真值，
      测试**把文档那三行读回来**再比 —— 负对照实测：`1@32:8` 改成 `1@33:8` ⇒ 该测试红并报"文档里的方法 #1 槽 ≠ 布局器"，改回即绿。
      实测的拒绝形态（每条都是命令输出）：`infy lsp` 与 `infy lsp examples/tour` = `notice: … not implemented …` + exit **1**；
      `net.http_get(…)` 与全限定 `std.net.http_get(…)` = `E-0101` + `E-0110`、`infy check` exit **2**；
      合法 `dyn` 形参（`fn f(x: dyn Shape) { }`）阶段 [1]-[5] **过得去**（check exit 0），拒绝在 [8]：
      `error: codegen: 'dyn Trait' 的 vtable 发射未实现 …`、`infy build` exit **6**。
      **顺带纠两处旧记录**：`codegen` 的 dyn 文案原本指 `docs/coverage.md §11`（那一行讲的是 `HostApi`，指错）⇒ 改指
      `runtime-abi.md §1` / D-50(c) / F4；`stdlib.rs` 模块头声称 STD 表"驱动 name resolution / `infy doc` / codegen"是**假声称**
      ⇒ 本轮改成实话。三件仍**不声称**已实现：`.inf meta` 没有 vtable 槽位 ⇒ 跨 `.infib` 的 `dyn` 链接不做声称；
      本轮实测出的三条真缺陷按下方 **F40/F41/F42** 登记（拒绝的形态是对的，但 F40/F41 的**理由**是错的，不能混在一条正确的拒绝里）。
- [x] F5 `infy fmt` / `infy expand` 的目录参数与 `infy check` 不一致（A3 实测）：
      `infy fmt --check examples/tour` → `error: 无法读取 examples/tour: 拒绝访问。 (os error 5)`（把目录当文件读），
      `infy expand --stage macro examples/tour` → `error: 找不到 module 根（§5.1）`；只有 `cd` 进 module 或直接给 `.infy` 文件才可用。
      验收：三条命令（check/fmt/expand 各带目录参数）行为一致，且加进 `src/cli.rs` 的测试。
      **F5 轮（2026-10-17）勾 `[x]`，交付提交 = `1282b92`**。根因不是"fmt/expand 少写了目录分支"，而是三条命令共用的
      `positional` 计算 = 所有不以 `-` 开头的 token ⇒ **取值型选项的值被当成了路径**。实测范围比原条目大：
      `infy check --target x86_64-pc-windows-gnu examples/tour` 当时也报 `找不到 MODULE.infy.toml` + exit 1，
      `build` 同一条 ⇒ 修前"只有 `check <目录>` 不带选项能用"。落地 = `VALUE_OPTS`（11 项）+ `split_positional()`，
      加上 fmt 的目录展开（`collect_infy`，沿用 §5.1 的跳过规则）与 `--derive` 的显式拒绝；
      `--diag-json`/`--out`/`--target` 三处内联取值收拢成 `flag_value()`，让"谁取值"在源码里只剩一种写法（机检的前提）。
      验收本体的实数（release 二进制，修前/修后同一批命令行）：`check <dir>` / `fmt --check <dir>` / `expand <dir>` /
      `expand --stage macro <dir>` / `check --target <T> <dir>` / `fmt --check --max-width 100 <dir>` /
      `expand --macro any --stage all <dir>` / `fmt --check <file>` **八条全 exit 0**；
      `fmt --check examples/tour` 与 `(cd examples/tour && infy fmt --check)` 现在给**同一个** "2 file(s) are not canonical" + exit 2（F6 仍未裁决，改的是症状不是判据）。
      测试 `cli` **41 → 46**（基线 **535 → 540 passed / 0 failed**）；两条负对照实测变红（改回旧 positional 语义 ⇒
      表测试报 `--arg`、验收测试报 `expand --stage macro <dir>` left 1 / right 0；从 `VALUE_OPTS` 删 `--target` ⇒
      源码回扫那条指名"`--target` 取一个值却没声明"），`cmp` 验证复原。目录参数一侧的裁定 = **D-51**
      （§13.4 从没给 `infy fmt` 任何路径参数，`[mod|src.infy]` 是本实现的超集）。
      **本轮实测另揪出三条 `infy fmt`/开关面的真缺陷，按顺序登记在下面：F43 / F44 / F45**（F5 只修"目录参数"这一条，
      三条都保持 `[ ]`，各带回跑命令）。
- [x] F6 **§14 导览源码不是 §9.5 的格式化不动点**（A3 实测）：`(cd examples/tour && infy fmt --check)` →
      `2 file(s) are not canonical`，exit 2。必须先判定是"§9.5 与 §14 互相矛盾（规范级缺陷，写 `docs/spec-deviations.md`）"
      还是"格式化器与 §14 样例之一写错了"（改实现/改样例）。裁决前，任何文档不得声称"§14 导览已是规范写法"。
      验收：`infy fmt --check examples/tour` exit 0，或偏差条目里给出规范方认可的逐条理由。
      **F6 轮（2026-10-17）验收达成，两条路都走完了**：裁决 = **D-17 改判为"§9.5 是唯一定义源，样例侧改写"**，
      并把格式化器实际改写的**六种形状逐条**判给哪一侧（含两处 §9.5 未定 → 本实现选定：块体恒逐行、连携块按 AST
      发射成 `gate() {…};`）。交付提交 **`8d9c8e7`**：新脚本 `scripts/canonicalize-tour.ps1`（默认干跑 / `-Apply` 才写 /
      写完回核 / 白名单守卫 / 第二次 `-Apply` 实测未改任何字节）把 `cmd/runner/main.infy` + `core/build/mod.infy` 写成
      格式化器自己的不动点 ⇒ `infy fmt --check examples/tour` 实测 exit **0**（debug 与 release 各一次）。
      **AST 不变性不是自证**：规范化前后各构建一次，生成的 C11 逐行 diff **只差一处**（`Pipeline_locs[6]` 的六个行号常数），
      其余 12512 字节逐字节相同 ⇒ 断行与折叠确是排版。随动的三组本机常数已同步（C11 12513→**12512**、
      build-id `4d8250b5…55ba`→**`d7c4408e…370015`**、节点表 **7/8/9/10/16/20**），产物仍 **199975** / blob 仍 **738**。
      锁点两处、各自做过负对照（实测能红）：`fmt::tests::the_tour_sources_are_the_9_5_fixpoint`（把 tour 读回来逐字节比，
      把 `pub\nenum Phase` 拼回一行即 FAILED）+ `ci.yml` 步 12 请进 `fmt --check examples/tour` 门禁
      （yaml 覆盖面测试的必需清单同批加该条，删掉 yaml 那行即 FAILED）。**F6 勾上后仍不许说**的是：规范 §14 围栏代码块
      自身是规范写法 —— 反方证据（全规范 0 处 `pub` 单独成行、5 处同行）如实写在 D-17 里供审签否决。
- [x] F7 **`E-0121` 的判据与 §4.3/UB-006 不一致**（A4 轮补测时确认，已写 `docs/spec-deviations.md` D-19，未改实现）：
      `src/borrow.rs:460` 的条件是 `mutable && !ty.is_numeric() && !matches!(ty, Ty::Rc{..})`。
      于是 (a) `var n: u32 = 0` 跨链可达时**静默通过**（数值绑定并不比结构体绑定安全，排除它没有规范依据）；
      (b) 反过来把链内局部 `var` 当成跨链共享（§8.2 说各焦点私有栈，真正危险的是捕获与全局路径），方向偏严。
      同一函数的诊断 span 用 `b_span_default()`（`Span::empty_at(0,0)`），所以 §9.2 的 `file:line:col` 指向不到绑定处。
      验收：逐条裁决 (a)(b) 与 span，改实现或改判据，并把 `borrow::tests` 里 `E-0121` 的用例补成"数值绑定也报 / 局部 var 不报"的成对断言；结论写回 D-19。
        现状测试：`mutable_state_shared_across_chains_is_e0121`（报）+ `arc_shared_state_across_chains_is_clean` /
        `same_chain_second_focus_is_not_e0121` / `immutable_state_across_chains_is_not_e0121`（不误报）。
      **F7 轮（2026-10-17）勾 `[x]`，交付提交 = `13ab2cf`**，三条各自裁"实现错"，结论写回 **D-19（已裁决）**：
      (a) 数值不排除（`!ty.is_numeric()` 删除，非原子 `Rc` 也不再豁免 —— 引用计数本身就是竞争对象）；
      (b) 链内局部 `var` **不报**（§8.2:1297 / §8.5:1319 每条焦点独立栈与独立所有权作用域，`codegen.rs:1639`
      把链体声明落成帧槽 ⇒ "两条链写同一个链内 `var`"在语言模型里不可构造）；span 改为**写入处主区域 +
      声明处第二区域**，且因 `diag::render_one`（`diag.rs:478`）只渲染 primary 一区，声明座标另写进 note，
      否则第二区域只有 JSON 出口看得见。判据改挂可达形状 = **`static mut` 全局可变路径**：可调用体写 /
      ≥2 条不同链写 / 唯一写链被任一 `start(chain = C)` 点名 ⇒ 报；"只有这一条链且没人 start 它"是分析能
      **证明**单焦点的形状 ⇒ 沉默（§4.7.2 第 6 条要求"证明不了就报"，不是"看见全局就报"）。
      为此动的两处接口：`sema::ConstInfo` 补 `is_mut`、`borrow::check` 补 `file_pkg`（全局按 `(package, name)` 键，
      避免跨 package 同名 `static` 合并成一个竞争对）。外部用例 **4.7-ownership-0006** 的源换成真实竞争形状
      （两条链写同一 `static mut`，`expect = ["E-0121","E-0121"]`）⇒ 仍 Pass，用例集 83 = 77/0/6 不变。
      实测数字：`borrow` 15 → **22**、基线 **541 → 548 passed / 0 failed**、`cargo check --offline --lib`
      **0 error / 0 warning**、tour 的 `check|build|run|test` 与 `fmt --check` 全 exit **0**、
      `infy conformance --report` 仍 exit **1**（92.8%）。四处变异/负对照都实测能红：`is_mut: *is_mut`→`false`
      ⇒ 4 条 E-0121 正例 + 2 条用例锁点红；`sanctioned_carrier` 的 `Arc` 臂改 `false` ⇒ `arc_carrier_global_is_clean` 红；
      遮蔽守卫去掉 ⇒ `shadowed_local_write_is_clean` 红；换判据前那次跑还实测旧形状 `[]` / exit 0 ⇒ (b) 的方向有据。
      **勾掉之后仍不许声称的**：① 读侧竞争未做（§13 只写"写同一绑定"）；② 经 `Mutex`/`Channel` 句柄的方法调用
      不做语义分析（只按类型豁免）；③ §4.3 的另外两条危险面 —— 闭包捕获跨焦点、跨链裸 `&mut T` —— 在当前前端
      **不可表达**（`start` 不带实参、闭包没有跨焦点通道），因此**没有对应发射点**，不是"已实现并通过"；
      ④ `E-1031`（`static mut` 读写缺 `unsafe`）仍无发射点，实测 `infy check` 对一个链体内写 `static mut` 的
      module 给 **0 error / exit 0** ⇒ 新登记 **F47**（含 `src/borrow.rs` 模块文档此前的假声称，本轮已改为"未实现"）。

- [x] F8 **host 调用的嵌套计数在 panic 跨越边界时不回滚**（B1 轮确认；**F8 轮（2026-10-17）已修，交付提交 `9c56b45`**）：
      `runtime/infy_rt.c:2654` 的 `static int32_t g_host_nesting` 是普通全局，`infy_host_call_event` 在
      `if (g_host_nesting >= 8) infy_panic(R_HOST_NESTING…)` 之后才 `++`、返回前 `--`；被 `§4.16` 的
      `focus`/`chain` 半径 longjmp 出去时，`--` 被跳过，于是**该焦点之后所有焦点的 host 调用都会假报 `R-0902`**。
      harness 此前只能在 catch 之后手工 `infy_test_set_host_nesting(0)` 兜住（`test_rt.c` 的 `e_call_deep` 已注明"尾部复位是死代码"）。
      验收：把深度存进 `InfyTry`（`infy_rt_internal.h`）并在两条 catch 路径（`infy_rt_catch`、`dispatch_node` 的 `setjmp`）上恢复，
      再给 `test_rt.c` 加一对断言：深度 8 的调用 panic 被捕获后，下一次正常 `infy_host_call_event` 必须成功返回而不是 `R-0902`。
      同类风险请一并核：`infy_tls_unwinding`（`drain_scope`/`scope_end_common` 里 1→0 的赋值若被 panic 打断同样悬挂）。
      **落地**：`InfyTry` 快照 `host_depth` + `host_lock_depth`（新增，等于"本 catch 点安装时 `g_host_mu` 的在手上层数"），
      两条 catch 路径都调 `host_call_rollback()` ⇒ 只降不升；`g_host_nesting++` 与 `infy_mtx_lock` 的配对复位为
      `g_host_lock_depth++/--`。**本轮同时发现回滚的第二半是锁不是计数**：`--` 被跳过时 `g_host_mu` 也被泄漏，
      而下一次 host 调用会卡在非递归的 SRW 锁上（不是假报 `R-0902` 而是挂死）⇒ 二者一起回滚。
      兜底 `infy_test_set_host_nesting(0)` 那行**已撤**，改成 `CK_EQ(infy_test_host_nesting(), 0)` +
      `CK_EQ(infy_test_host_lock_depth(), 0)` 成对断言，并新增"host 体内再调 runtime 并 panic"这一形状
      （`fake_event` 的 id 9002）⇒ 真正跨过带锁的 in-flight 帧。rt **32335 → 32340**（+4 CK_EQ +1 expect_panic）。
      **`infy_tls_unwinding` 的核查结论（不是缺陷，别再开一条）**：1→0 悬挂只在 `process_radius_exit()` 被
      **测试钩子** `g_exit_hook` longjmp 打断时才可达 —— 生产路径里 `infy_panic` 先看该标志（`infy_rt.c:445`）
      ⇒ 解卷期间再 panic 直接 R-0011 + `exit(3)`，进程本来就要终止，残留无意义；harness 在 `test_rt.c:357`
      显式复位并写明这个理由，已是要的形状。**真正的同类风险另有其条 ⇒ 新登记 F48**。

- [x] F9 **`ExprKind::Int(IntLit)` 这一形状从不由 parser 产生**（C1 轮定位；死臂由 F2 轮删；
      **F9 轮（2026-10-17）把形状本身收掉，交付提交 `83e7dec`**）：
      `parser::primary()` 的首个 `Kind::Lit(l)` 臂吃掉所有字面量 ⇒ 整数永远以 `ExprKind::Lit(Lit::Int(..))`
      进 AST，而 `ExprKind::Int` 只有 `derive` 的 `lit_u`（`derive.rs:233`）会造。**审计结论 = 逐处删或收，
      不再逐处证**：两个形状表示同一构造，判据就会漂 —— 实测 `codegen` 的两支已经漂了（`literal()` 的
      `Lit::Int` 有 `Ty::IntLit → i32` 归一，而 `expr()` 的 Int 臂没有）。改法 = `lit_u` 改产
      `ExprKind::Lit(Lit::Int(IntLit{..}))`，删 `ExprKind::Int` 变体，14 处判据全部收拢：
      `ast.rs`（连 `Attr::int_arg` 一起删 —— `grep -rn "int_arg" src/*.rs` 实测**除定义外 0 调用点**，
      而 `ordinal` 在 spec 与 src 各 **0** 次命中 ⇒ 本条目原文"属性参数走 `Attr::int_arg`"是**编的前提**）、
      `derive.rs`（`p_expr` 的 Int 臂 + `#[align]` 的 `AttrValue::Expr`+Int 分支：`attr_value` 对整数字面量
      只会产 `AttrValue::Int`）、`parser.rs:variant()`、`sema.rs` 的 `const_eval` 与 `check_expr_inner`、
      `hir.rs:literal_len`、`fmt.rs` 三处、`codegen.rs` 两处。**验收两条都补齐**：`grep -n "ExprKind::Int" src/*.rs`
      现为 **0** 行；F2 轮欠的那条锁 = `parser::tests::every_integer_spelling_reaches_the_ast_as_the_single_literal_shape`
      （7 种拼写的 digits/radix/suffix/value + 判别式、数组长度、属性参数三个读取位）。
      **负对照实测**：`lit_u` 改产 `ExprKind::Ident` ⇒ 两条新 AST 锁红、两条既有**文本**锁
      （`hasfield_table_has_names_and_type_tags`、`hasfield_offsets_only_under_repr_c`）**仍绿** ⇒ 重印分不出形状，
      这正是本轮要把锁钉在 AST 上的理由；`attr_value` 的整数字面量改投 `AttrValue::Idents` ⇒ 新 parser 锁与
      `derive::tests::align_requires_power_of_two` 同时红。
      实测：`cargo test --offline --lib -j 1` **551 passed / 0 failed**（基线 548，+3 = `derive` 57→58 ·
      `parser` 9→10 · `sema` 22→23）、`cargo check --offline --lib` **0 error / 0 warning**、tour 的
      `check|build|run|test` + `--verify-reproducible` 全 exit 0、C11 **12512** / 产物 **200644** /
      build-id **`d7c4408e…370015`** / 节点表 **7-8-9-10-16-20** 四组未移位、`conformance --report` 仍
      **83 = 77/0/6 ⇒ exit 1**、`fmt --check examples/tour` exit 0、C 侧零改动复跑四条链（两份 `-c` 各
      stderr **0 字节**、rt **32340/0**、两条 IFBC 各 **180/180** + `cmp` 无差异）。
      **本轮量出三条未修缺陷，只登记**：**F49**（派生节点共用宿主 span ⇒ `ty_of` 键碰撞）、**F50**
      （`infy init <path>` 忽略目录部分）、**F51**（宽于 `u128` 的显式判别式被静默降级）。

- [x] F10 **`sema` 收集枚举判别式时 `u128 as u64` 截断**（C1 轮定位；**F10/F51 轮（2026-10-17）已改，
      交付提交 `50c87b4`**）：
      `Variant.disc` 是 `Option<u128>`，`sema.rs:625` 直接 `as u64`（F9 轮把锚点从条目原文的 `616`
      校正到现值 —— 那一带被 F9 删了两条臂），所以宽于 `u64` 的字面量**先回绕**才交给 HIR，
      D-25 的 `u32` 容纳检查拦不住已回绕的值。
      **F9 轮实测（不是推理）**：`enum Fits { A = 18446744073709551616, B }`（`2^64`，装得进 `u128`）
      在 `target/scratch/f9/disc5` 上 `infy check` 与 `infy build` 都 **0 诊断 / exit 0** ⇒ 回绕确实发生
      且无人报告；同文件的 `A = 2^128` 是另一条根因（parser 就丢了，见 **F51**）。
      验收：宽于 `u64` 的判别式报 `E-0042`（而不是回绕）；成对断言 `A = 4294967296` → `E-0042`（HIR，C1 已有）
      与 `A = 2^64` → `E-0042`（sema，待补）。
      **F10/F51 轮（2026-10-17）验收本体已补齐**：阶段 [4] 不再 `as u64`，而是对"装不进收集宽度 `u64`"与
      "连 `u128` 都放不下"两种各打一条 `E-0042`，然后按隐式续号继续收集（诊断是阻断的，继续只为让同文件其余
      声明照常被检查）。`A = 2^64` 实测从 **exit 0 / 0 诊断** 变成 **exit 2**（渲染 = `:7:17`「字面量超出
      可表示范围：18446744073709551616」）；成对的另一半（`A = 2^32` → 阶段 [7]）仍由 C1 那条
      `hir::tests::a_discriminant_wider_than_the_tag_is_e0042` 钉，本条新增
      `sema::tests::over_wide_enum_discriminants_are_e0042_and_never_a_wrap`（码集逐字相等 + 续号不级联）与
      `cli::tests::over_wide_discriminants_stop_check_instead_of_wrapping`（端到端 exit 2）。**顺带收掉一个
      本轮才可达的 panic**：`next_disc = disc + 1` 在 `A = u64::MAX`（阶段 [4] 合法、只有 [7] 会拒）上
      debug 构建算术溢出 ⇒ 改 `saturating_add(1)`，实测 `f10b` = `check ok — 1 file(s), 0 error(s)` 而
      `infy build` = **exit 6**、阶段 [7] 对 `Max::A`/`Max::B` 各报一条。裁定 = 偏差 **D-52(b)(c)**；
      变异探针 M1（换回 `x as u64`）实测让 `sema`+`cli` 两条红并已复原。

- [x] F11 **`[T; N]` 的 N 不是字面量时被 `unwrap_or(0)` 静默当成长 0**（C1 轮定位；**F11 轮（2026-10-17）已改，交付提交 `af7a668`**）：
      `sema.rs:439` 是 `let n = self.const_eval_usize(len).unwrap_or(0);`，而 `const_eval_usize` 在 §2.12 闭集之外返回 `None`
      —— 于是 `let a: [u32; SOME_CONST]` 的类型变成 `[u32; 0]`，不报 `E-0131`，布局与边界检查全按 0 元素算。
      HIR 侧本轮至少不再猜：`hir::hir_ty_from_ast` 遇到非字面量长度返回 `None` → `UnresolvedType`。
      验收：`[u32; 常量表达式]` 要么按 §2.12 求值成功，要么显式 `E-0131`，不得静默取 0；补 `sema` 的成对测试。
      **F11 轮（2026-10-17）验收本体（release 二进制实跑，不是测试内断言）**：`target/scratch/f11` 十一份最小 module
      逐条量过 ⇒ 修前 `c2_2p64`（`[u32; 2^64]`）/ `c3_over_u128`（`2^128+1`）/ `c4_unknown`（`[u32; NOPE]`）/
      `c8_field`（同形状做字段）/ `c10_order`（`struct` 写在 `const N` 之前）**全部 `check` exit 0、0 诊断**，
      修后各 **exit 2 且恰 1 条 `E-0131`**（渲染指得住长度那一格的 caret）；求值成功那一半同时钉住：
      `c1_const`（`const SIZE = 4`）/ `c6_binop`（`2 + 3` = 5）/ `c7_lit` / `c9_legal`（含写得出来的 `[u32; 0]`）
      两轮都 **exit 0** ⇒ 收紧的是"求不出来"而不是"不许用常量"。
      **形状选择按 D-53(c)**：失败 ⇒ `Ty::Invalid`，**不**保留 `Array { n: 0 }` —— `0` 本身是合法写出来的长度
      （`c9_legal` 就是它），同一形状表示两个构造正是 D-52(a) 那一课。读取口两处都不折位：
      `const_eval_usize` 的 `ConstValue::UInt(u) => Some(u as u64)` 换 `u64::try_from(u).ok()`（`2^64` 那一半的根因），
      `hir::literal_len` 的 `i.value.map(|v| v as u64)` 换 `and_then(u64::try_from)`（今天已被阶段 [4] 挡在前面，
      改它的理由是第二个读取口不该留着同族折位，并补一条直接打 `hir_ty_from_ast` 的锁点）。
      **邻面两条按 §2 要求一起核了，结论不同形**：`sema.rs` 的重复表达式那一支（条目原写 `1665`）本来就在
      `n.is_none()` 时发 `E-0060` ⇒ 它是"响过之后取 0"，本轮只把占位形状换成 `Invalid` 并让它**不再重复响**
      （const-eval 自己报过的长度不再补 `E-0060`，实测 `[0u32; 1 / 0]` = 1 条 `E-0062`，`[0u32; NOPE]` = 1 条 `E-0060`）；
      `hir.rs:1198` 那条按上一条改完。新锁点 6 条 = `sema` 24 → **29**、`hir` 21 → **22**；
      变异探针五条各自红（`scripts/f11-mutation-probe.ps1`，副本树里跑：M1 恢复 `unwrap_or(0)` ⇒ 4 红、
      M2 恢复 `as u64` ⇒ 1 红、M3 去掉按 `Span` 的一次性上报 ⇒ 2 红、M4 去掉字段兜底的"已解释"判据 ⇒ 2 红、
      M5 恢复绑定兜底原判据 ⇒ 1 红；control 561/0 绿）。裁定 = 偏差 **D-53(a)–(e)**。
      **本轮量出两条残留，登记为 F52 未修**：同一份字段类型在注册通道与 `check_item` 各解析一次 ⇒
      `[u32; 1 / 0]` 的 `E-0062` 今天仍打 2 条（**新旧二进制实测同为 2**，不是本轮引入）；`prog.consts` 按 item
      顺序填充 ⇒ `struct S { a: [u32; N] }` 写在 `const N` 之前求不到值，本轮之后**显式失败**（修前实证：
      `uint32_t a[0]` + `sizeof(S) == 0`，见 `target/scratch/f11/before-c10`）。

- [x] F12 **owned 值的移动在 stage [8] 被拒绝，根因是运行时清理队列只支持弹栈顶**（C2 轮定位，实现选择见偏差 **D-31**）：
      `infy_rt.h:115-118` 的清理 API 是 `infy_cleanup_push(fn, &obj, is_defer)` + `infy_cleanup_pop_run()` /
      `infy_cleanup_pop_noop()`，登记的是**地址**且只能弹**栈顶**。于是这三类合法 INFY 写法无法发射：
      (a) `let d: String = s;`（换地址）；(b) `take(s)` 按值传形参（ callee 与 caller 各有一份清理项 → 双 `infy_free`）；
      (c) `return s;`（移动出作用域后仍会跑它的 drop → 悬垂）。
      现状：codegen 对三者一律报 `CgError`（§4.7.1 / §4.7.4），锁定点 = `codegen::tests::moving_an_owned_binding_is_refused`。
      验收：给运行时加"按地址取消/搬迁清理项"的入口（如 `infy_cleanup_relocate(void* old, void* new)` 或
      `infy_cleanup_cancel(fn, obj)`），实现三条移动形式，并把上面那条测试从"必须报错"改成"必须生成 + 成对断言
      旧地址不再被释放"；改 `infy_rt.h` 后**四条 C 链都要复跑**。
      **F12 轮（2026-10-18）落地 = 提交 `13fba7b`**（半成品的来源：cron-34 之后有一批**未提交**的 F12 改动
      留在树里，2026-10-17 15:38–15:48 写入，带一条自标 `TEMP PROBE — delete before commit` 的临时测试；
      本轮按"优先收敛而不是重写"处理，探针已删，**没有回退别人的半成品**）。选的实不是搬迁而是**按地址摘除**：
      C 侧新增 `uint8_t infy_cleanup_cancel(void* obj)`（取第一条 `obj` 相等且 `is_scope == 0` 的项，摘掉、
      **不跑 Drop**；`obj == 0` 直接返回 0；`#[must_drop]` 照 `pop_noop` 同形报 `R-0730`），Rust 侧 `Binding`
      多带 `pop: Option<(usize, usize)>` = 它欠的那条 `pop_run` 的槽位（`pops` 换 `Vec<Vec<Option<String>>>`）
      ⇒ 取消 = 摘运行时的项 **+** 清槽位**同一动作**，"一条 push 恰好一条答案"这个 `close_scope`/`drain_pops`
      依赖的不变量在三种形式下都成立。`relocate(old, new)` 从未实现也不需要：代码里只需要"让源那条不再作答"，
      目的地由 codegen 另 `push` 一条（裁定 = 偏差 **D-31** 的"现行"段）。
      **验收本体 = release 二进制实跑**（`target/scratch/f12/m1_let|m2_call|m3_ret|z_shapes`，`infy build`
      全 exit **0**，逐行读生成的 C）：`let d = s` = push(&s)+push(&d)+**cancel(&s)**+1 次 pop；`take(s)` =
      callee 自己 push/pop、caller **cancel**；`return s` = push+**cancel**+`return s_1;`、pop **0 次**；
      `return P { s }`（把绑定装进字面量带走）同样 cancel；**`take(&s)` 不 cancel**（借用 = 所有权不动，
      取消它就是漏）⇒ 六条 `cleanup_ledger` 锁点（`push` == `pop_run` + `pop_noop` + `cancel`）实测
      `(2,2)/(2,2)/(1,1)/(1,1)/(1,1)/(0,0)`。旧锁点 `moving_an_owned_binding_is_refused` 随缺口下线 ——
      **不是放宽断言**：同一份源码现在必须**生成**且旧地址的 `pop_run` 必须**消失**。
      **两条拒绝实测不可达 ⇒ 删**（不是改注释）：① 把 owned 按值交给 A 轨 `extern` —— 阶段 [4] 就 `E-0723`
      （实测 `infy check target/scratch/f12/y_atrack` = exit 2，"`String` 不得跨 A 轨边界：行 3/末条"）；
      ② 把 owned 移进链帧槽位 —— `emit_chain` 在**铺帧之前**就对任何带析构器的帧局部报「帧由调度器释放
      （`infy_free(f->frame)`），释放时机未实现」，而这条**真**拒绝此前零测试 ⇒ 本轮补
      `a_chain_frame_local_with_a_destructor_is_refused_by_name`。
      **数字**：`cargo test --offline --lib` **570 passed / 0 failed**（`codegen` 27→**33**）、
      `cargo check --offline --lib` **0 error / 0 warning**、`cargo build --offline --release` exit 0、
      四条 C 链全绿（两份 `-c` 各 stderr **0 字节**、rt **32353 assertions / 0 failures**（+13 = cancel 四组）、
      两条 IFBC 各 **180/180** + `cmp` 无差异）、tour 的 `fmt --check|check|build|run|test` +
      `--verify-reproducible` + `artifact info --nodes` 全 exit **0**、**C11 12512 / build-id `d7c4408e…370015` /
      节点表 7-8-9-10-16-20 一字未动**、**产物 200644 → 200700**（宿主镜像 199898 = `infy_rt.c` 多一个函数，
      build-id 的输入里没有宿主镜像 ⇒ 它不动）、`infy conformance --report` 仍 **83 = 77/0/6 ⇒ exit 1**。
      验收证据另立 `docs/coverage.md` **P36**。**没关掉的面**：移动后使用仍归借用检查（本条只保证 emitted C
      不双释放/不悬垂）；带析构器的链帧局部与跨 A 轨的 owned 值仍被**上游**拒着（措辞红线见 D-31/`docs/status.md`）。

- [x] F13 **`-128` 这类无后缀负字面量被阶段 [4] 判成 `E-0110`**（C2 轮写测试时确认；**F13 轮（2026-10-18）已改，交付提交 `d8b6287`**）：
      `src/sema.rs` 的一元负号只接受 `is_signed() || is_float()` 的 `Ty::Prim`，而 §4.13 规则 2 让无后缀字面量取
      `Ty::IntLit`（尚未定型），于是 `fn g() -> i32 { -128 }` 报 `E-0110 · 一元负号作用于非数值类型`。
      §2.8 明写"`-128i8` 例外由常量求值折叠"，说明规范认为这类写法合法；C1 的判别式测试（`A = 3`）也说明
      "字面量在类型约束之前就被拒"是本仓库反复出现的一类坑。
      验收：`-<IntLit>` 取上下文类型（或按 §4.13 规则 2 末档回落 `i32`）后做 §2.8 的范围检查。
      **本条原先写的"`fn g() -> u32 { -1 }` 报 `E-0111`"作废**：`E-0111` 的标题被 §4.2 的 UB-002 钉死为
      隐式浮点/整数互转，`E-0043` 被钉死为**带后缀**字面量溢出 ⇒ 实际落码 `E-0042`「字面量超出可表示范围」，
      裁定与七处定死见偏差 **D-55(a)–(g)**。实测（`target/scratch/f13/` 十九份最小 module，release 二进制）：
      修前 `-128`/`let x: i8 = -128`/`let x = -1`/`take(-128)`/`-0x10` 全部 `check` **exit 2**，而
      `fn g() -> u8 { 300 }`、`take(300)`、`P { a: 300 }`、`[1u8, 300]`、`x + 300`、`x = 300`、
      `const K: u8 = -1` 全部 `check` **exit 0**（其中 `const` 那条约 **build 也 exit 0、值直接进产物**）；
      修后前五条 **exit 0** 且 `build` 也 **exit 0**（生成的 C 逐行读过：`int8_t x_1 = INT8_C(-128);`、
      `return INT8_C(-128);`），后七条各 **exit 2 / 恰 1 条 `E-0042`**，`-1u32` **`E-0043`**、
      `-129i8` **`E-0043`**、`x << 200`（`x: u8`）按 §4.12 仍 **exit 0**。锁点 = `sema` 六条新测试 +
      `codegen::tests::literals_carry_their_resolved_width` 改认带符号发射形并加"旧幅度形不许复现"的反向断言。
      **同批修掉的形状缺陷**：`(Ty::IntLit, Some(标注))` 此前把标注丢掉 ⇒ `var x: u8 = 0;` 绑成 `IntLit`，
      `x = 300`（`E-0042`）与 `let y: u32 = x;`（`E-0110`）都因此**没有判据可依**（见 D-55(e)）；
      超 `i64` 的十进制无后缀字面量报完 `E-0042` 仍返回 `IntLit` ⇒ 与新增规则对同一根因报两条（D-55(f)，
      外部用例 `2.8-literals-0011` 当场逮住）。范围规则没覆盖到的四类位置登记为 **F55/F56/F57**。

- [x] F14 **构造器模式的绑定没有进入作用域**（C2 轮写测试时确认，未改实现）：
      `fn g(q: Q) -> u32 { match (q) { Q::X => 0, Q::Y(n) => n } }` 报 `E-0101 · 未声明的标识符 n`，
      即 §3.12 的绑定形如 `Variant(b)` 在臂体里不可用（同函数里 `Q::X => 0` 正常）。
      后果：codegen 的绑定发射（`pat_bind`）在真实程序上无法被端到端验证，目前只有构造器**条件**部分被 tour 之外的
      合成测试覆盖（`codegen::tests::enums_elide_the_union_when_no_variant_carries_a_payload` 因此改用
      `Q::Y(n) => 1` 的"绑定不使用"形式）。
      验收：`sema` 在检查臂体前把模式绑定压入局部表，令上例通过；补 `E-1001`（移动后使用）与穷尽性的成对测试。
      **F14 轮（2026-10-19）勾 `[x]`，裁定 = 偏差 D-56(a)–(g)，新登记 F61/F62 未修。**
      根因 = `bind_pat` 把 `PatKind::Constructor` 的 `path.last()` 当**枚举名**查，而 `Q::Y(n)` 的最后一段是
      **变体名** ⇒ 两支（结构体模式 / 变体模式）共用一个 `name` 时其中一支必然查空；臂作用域本来就在，缺的只是
      往局部表**声明**这一步。落地 = `sema::ctor_payload(path, ty)` 按 owner（除最后一段以外的全部段）解析变体，
      内建 `Some`/`None`/`Ok`/`Err` 按 scrutinee 自己的载荷解析；`Option`/`Result` 从此是**闭集**（列全即穷尽，
      不需要 `_` ⇒ `covers_named_variants`）；`parser::BUILTIN_CTOR_PAT` 让裸 `None` 是单元构造器而不是新绑定
      （绑定臂在 codegen 是恒真形状，会把同 `match` 后面的臂整条吞掉而 `check` 全绿）。
      实测：`cargo test --offline --lib -j 1` **583 passed / 0 failed**（+4 = `sema` 35→**37**、`codegen` 33→**34**、
      `borrow` 22→**23**；本笔开工基线亦 583，其间 F58 轮 +3 全在 `btrack`）、check **0/0**、
      `scripts/f14-mutation-probe.ps1 -Apply` = control 583/0 且 M1–M5 各自红（3/1/3/3/1 条，脚本 exit 0）、
      release 二进制实跑 `target/scratch/f14e2e/{a_ctor_bind,c_option,e_chain}` check **exit 0**、
      `{b_leak,c2_nonexhaustive,d_move}` 各 **exit 2** 并分别打 `E-0101`/`E-0070`/`E-1001`，`e_chain` 的
      `build` 与 `run` 各 **exit 0**（生成的 C 里 `uint32_t v_3 = o_1.val;` 紧跟 `mres_2 = v_3;`）。
      **剩余面（不许读成"构造器模式全部打通"）**：F62 = 带载荷的用户变体**无法构造**（`Q::Y(7u32)` 报
      `E-0101 · 调用未声明的函数 Y`，而 `Q::X` 与 `Some(1u32)` 都 `check ok`）⇒ 用户枚举那一半仍到不了运行期，
      端到端只借 `Option`/`Result` 跑通；F61 = owner/变体与 scrutinee 不符时只由臂体的 `E-0101` 暴露，
      §3.12 的 `007x` 家族没有"模式与 scrutinee 不符"这一档码。

- [x] F15 **`fmt!` 有 lowering 路径了**（C2 轮确认；F15 轮 2026-10-19 落地，裁定 = 偏差 **D-58(a)–(h)**）：
      原状：§10.11 的 `fmt!("fetch #{}", j.id)` 在 §14.2 是规范样例，但 `macro_expand` 不认 `fmt!`（它是编译器内建而非
      `macro_rules!`），`src/sema.rs` 对任何残留 `MacroCall` 发 `E-0402`。因此 `infy check` 就拒绝，
      codegen 只能在"未展开的宏调用"上报 `CgError`。运行时侧的接口一直是齐的：`infy_rt.h` 的
      `InfyFmtSpec`/`InfyFmtArg`/`infy_fmt_run`，§10.11 也规定格式串在编译期解析。
      落地 = 四段，每段都有锁点：**`src/fmtstr.rs`（新，10 项）** = 格式串的唯一解析者，阶段 [4] 与阶段 [8]
      共用同一份实现（`InfyFmtWhich` 的枚举名由 `include_str!("../runtime/infy_rt.h")` 读回头文件比序列，
      改名/换序就红）；**`macro_expand::lower_builtin_fmt`（+5 项）** = 阶段 [2] 把**无同名定义**的 `fmt!(…)`
      改写成 §2.5 的 `fmt(…)` 调用形态，改写发生在**取调用点之前**，所以 `fmt!` 实参里嵌套的用户宏仍被展开，
      而用户 `macro_rules! fmt` 优先（实测 `r.expansions == 1` 且产物是用户的 `[7u32]`）；
      **`sema::check_builtin_fmt`（+3 项）** = 阶段 [4] 编译期解析：非字面量格式串 ⇒ `E-0181`、
      占位符与实参不符 ⇒ `E-0180`（数量、`{0}` 越界、`{name}` 无同名具名实参、实参未用尽、`fmt()` 缺格式串），
      类型取 `String`；内建在函数表**之后**解析，用户 `fn fmt` 不被顶掉；
      **`codegen::builtin_fmt`/`fmt_arg`（+3 项）** = 阶段 [8] 发 `static const InfyFmtSpec …[]`（designated
      initializer，逐字段名）+ `(const InfyFmtArg[n]){…}` 复合字面量 + `infy_fmt_run` 调用，尾段用
      `INFY_FMT_TAIL_ONLY` 哨兵行、无占位符时 `n_args = 0u`；`u128`/`i128`（union 无槽）与 ADT/容器
      （要 `InfyDebugVt` = F35 的另一半）在阶段 [8] 点名拒绝，不降级成别的 `InfyFmtKind`。
      **验收（实测）**：§14.2 的 `describe` 样例（`fmt!` 在三条臂里、返回 `String`）`infy check` **exit 0**、
      `infy build` **exit 0**（宿主 gcc 编过），生成的 C 里 3 张 `InfyFmtSpec` 表 + 3 处 `infy_fmt_run(infy_fmt_spec…)`；
      这一条由 `cli::tests::the_14_2_describe_sample_checks_and_builds` 常驻复跑。反例两条也是实测的：
      `fmt!("x", 1u32)` ⇒ **`E-0180` exit 2**、`fmt(s, x)`（`s` 非字面量）⇒ **`E-0181` exit 2** ——
      这两条码此前全仓零发点。**顺带关掉两条被这条验收踩出来的缺陷**：**F63**（阶段 [1] 的宏调用吞掉它后面的臂）
      与 **F64**（阶段 [4] 的 `E-0210` 拿类型名比包路径），细节见下面两条。**剩余面（不许读成「`fmt` 全部打通」）**
      见 **F65**（`write_fmt`/`fmt_dynamic` 无落点）与 **F35**（trait 面只对实参载体成立那一半）。
      数字：`cargo test --offline --lib -j 1` **583 → 606 passed / 0 failed**（+23 = `fmtstr` 10 新模块 ·
      `macro_expand` 35→40 · `sema` 37→40 · `codegen` 34→37 · `parser` 14→15 · `cli` 47→48），
      `cargo check --offline --lib` 0 error / 0 warning，tour 与 C 侧数字一字未动（详见 `docs/coverage.md` **P40**）。

- [x] F16 **阶段 [10] 的 lock 比对有入口了**（C3 轮落地 [9] 时确认；F16 轮 2026-10-19 落地，裁定 = 偏差 **D-59(a)–(g)**）：
      原状：`cli.rs::stage9` 只把 `MODULE.infy.lock` 的 `dirh` 三元组抄进 `.inf sum`（12 字节/行 =
      `package_pool, version_pool, dirhash_pool`），**没有任何一侧拿它去比对**，`infy_rt.c` 读 meta 后也不校验
      sum 区；tour 无依赖 → 该路径在现有一切实例上是**空集**，所以 [9] 的绿不代表 [10] 通。
      落地 = 三处，每处都有锁点：**`artifact::Artifact::sums()`** = `.inf sum` 的读侧解码器（与 `nodes()` 同形，
      12 字节 = 三个池索引；短尾 chunk **丢弃不猜**，"区长度不是 12 的整数倍"由调用方用 region 长度否掉）；
      **`cli::dirhash_shape`** = §5.8 第 1 项的形态门禁（`h1:` + 标准 base64 + 解出来必须 32 字节）；
      **`cli::sum_verify_text` + `artifact_cmd` 的 `verify` 分支** = **双向**逐条比对（产物里每行去 lock 找、
      lock 里每行回来在产物找），不符 ⇒ `E-0560` + exit 7。
      **验收（实测，命令级 17 条探针全 PASS = `bash scripts/f16-artifact-verify-demo.sh --apply`）**：
      `examples/tour` 的 scratch 副本 + 一份两条 `dirh` 的 `MODULE.infy.lock` ⇒ `infy build` exit 0（产物
      200863 字节）⇒ `infy artifact verify <产物> <lock>` **exit 0** 且打「逐条一致」，不给 lock 参数时按产物
      路径向上找到同一份 lock、仍 **exit 0**；换掉 lock 里的 hash ⇒ **exit 7 + `error[E-0560]`**；删掉 lock 的
      `dirh` 行 ⇒ **exit 7 +「比 lock 多」**；真 tour 产物（`examples/tour` 从来没有 lock）⇒ **exit 1** 并明说
      不放行；`runtime/fixtures/artifact_rust_writer.bin` 里那行 `h1:AAAA` ⇒ **exit 7 +「读不了」且不带 E-0560**。
      空集那一格按验收原文打「**0 条依赖，无可校验**」并写明"不声称校验过任何依赖完整性"（exit 0 只表示
      两侧都没有记录，不代表通过）。七处变异各自实测能红（`python scripts/f16-mutation-probe.py --apply`，
      复原后按字节 + sha256 复验）。
      **码数这一笔要更正**：本项原验收行写的「已有的 §5.8 族码 `E-0580`/`E-0583`」是**假账** —— 这两个码在
      `spec/infinity_lang_spec.md` 的 §9.7 与 `src/codes.rs` 里都不存在（05xx 到 `E-0570` 为止），规范定义的
      §5.8 族是 `E-0560`/`E-0561`/`E-0562` ⇒ 本轮落 `E-0560`（不新增码、不挪用它码），假账本身登记为 **F68**。
      数字：`cargo test --offline --lib -j 1` **606 → 613 passed / 0 failed**（+7 全在 `cli` 48→**55**），
      `cargo check --offline --lib -j 1` 0 error / 0 warning，tour 七连与 C 侧数字一字未动（产物仍 200700、
      rt 32353/0、两条 IFBC 180/180 + `cmp` 无差异、`conformance --report` 仍 83 = 77/0/6 ⇒ exit 1）。
      **剩余面（不许读成「§5.8 校验已通」）**：见 **F69**（运行时自校验：C 侧把 `off_sum`/`len_sum` 读进
      `InfyMetaFixed` 之后没人碰）与 **G21/G27**（sumdb 记录与 inclusion proof、`INFY_NOSUMDB`/`[net] nosumdb`
      的消费者），`E-0561`/`E-0562` **至今零发射点**；比对范围也只到 `dirh`，`dirh-m` 不在 `.inf sum` 里。

- [x] F17 **容器里的 `ResourceKeys` 与 `EnvOffsets` 是空集**（C3 轮确认）：冻结的 208 字节 `.inf meta` 没有 `EnvOffsets` 槽位，
      `ResourceKeys` 连名字都没被前端收集（`std.chain.lock("db")` 的键名在 `sema`/`hir` 里没有出口），
      所以 `artifact::Content.resource_keys` 恒为 `Vec::new()`，`EnvOffsets` 只能让运行时走默认值。
      而 `src/hir.rs` 其实**已经算出** §4.6/§10 的 11 个偏移并有金样（`hir::tests`），只是没写进产物。
      验收：`EnvTable` 写进 blob（新区或 meta 尾部扩展，须与 C 侧同时改并记偏差），`infy artifact info` 打印 11 个偏移；
      `std.chain.lock` 键名收集进 `ResourceKeys`，并由 `infy_rt.c` 用于锁键校验。
      **F17 轮（cron-42，2026-10-19）验收拆成三格，两格已过、一格被 F70 卡住 ⇒ 本条保持 `[ ]`**：
      ① `EnvOffsets` 已进 blob（`artifact::EnvRec` + 自描述行数区段，位置与字节 = 偏差 **D-60(a)(b)**），
      `infy artifact info` 打 **11 行**（`n_env_offsets 11` + `env.iter off=0 size=4 u32` …），
      C 侧 `infy_art_env_check` 在 `infy_runtime_start` 读到自身容器后按 `offsetof(InfyEnvSnapshot,…)` 对账，
      不符 ⇒ `R-0905`；③ 已做：`infy_art_lock_key_index` + `infy_lock_acquire` 的声明校验（码的选取 =
      **D-60(f)**），`test_rt.c` 用夹具里那条真实键有正/反两条断言；
      ② **没做**：前端收集不到任何键，因为 `std.chain.lock` 从源码就不可达（实测 exit 2 + `E-0101`/`E-0110`），
      登记为 **F70**，`cli::stage9` 因此显式写 `resource_keys: Vec::new()`。
      数字：`cargo test --offline --lib -j 1` **619 passed / 0 failed**（`artifact` 18 → **24**）、
      rt **32382 / 0**、两条 IFBC **180/180** + `cmp` 无差异、tour 六连全 exit 0、产物 **204548** 字节
      （宿主镜像 203397 + blob 1087 + 段尾 64；blob 的 +349 = 180 字节的表 + 11 个池项）。
      **cloud-daily-20261229 完成（补上被 F70 卡住的第②格）**：`src/sema.rs` 的 `Program.resource_keys` 收集通过阶段 [4]
      的 `std.chain.lock` 字面量参数（按字节序去重），`src/cli.rs::build_c` 把排序去重后的键传给 `stage9` 写入
      `artifact::Content.resource_keys`，`artifact::dump_info` 在 `n_resource_keys` 后逐条打印 `resource_keys[i] <key>`；
      `scripts/f70-f72-std-native-probe.sh --apply` 实测 keys `alpha,beta,zeta` 字节序去重、把产物 blob 池里的
      `beta` 改成 `betx` 后运行时拒绝（exit 3 + `is not in the artifact's ResourceKeys table`），**7/7 PASS、`SUMMARY fails=0`**；
      `cargo test --offline --lib -j 1` **726 passed / 0 failed**。

- [x] F18 **C 侧 `infy_art_dump_meta` 的 `meta` 段行写死 `off=0 len=0`**（C3 轮读真实产物时发现，`infy_rt.c:3119`）：
      真实容器里 meta 是 `off=0 len=208`。这是**打印错误**不是容器错误（Rust 侧 `artifact::dump_sections` 打的是真 208），
      但两份工具的输出因此不可比对。
      验收：改成打真实的 `INFY_META_FIXED_BYTES`，并让 `infy artifact sections` 与 C 侧 dump 在同一夹具上逐行可比。
      **F18 轮（cron-43，2026-10-19）已修**：C 侧段表块与 `dump_sections` 的块对齐 —— ① `meta` 行改打
      `INFY_META_FIXED_BYTES`（208）；② 块标题从 `segments` 改成 `segments (blob-relative)`（与 Rust 同串）；
      ③ 补上此前只有 Rust 侧才有的三行 `resource_keys` / `env_offsets` / `rodata`（前两行按 D-32/D-60 的推导
      现算，`rodata` 要求 `InfyMetaFixed` 新增 `off_rodata/len_rodata` 并在 `parse_meta_record` 里按
      `INFY_META_OFF_RODATA=120` 解析 —— 那个枚举常量早就在 `infy_rt_internal.h:341`，只是没人读它）；
      ④ 顺手修了同一函数上游的报错装配：`infy_art_read_file` 把非终止的 `InfyString` 当 `%s` 打（实测行尾拖出
      缓冲区外的字节 `open for read failedE…`）⇒ 改 `%.*s` 并补 `infy_string_drop`。
      **证据**：`bash scripts/f18-dump-compare.sh --apply` ⇒ 7 条探针全 PASS、exit 0
      （冻结夹具 `runtime/fixtures/artifact_rust_writer.bin` 与 tour 真产物两份容器上，两份工具的 segments 块
      **各 12 行逐字节相同**；把 C 块的 `len=208` 手写回 `len=0` 后 `diff` 变红 = 判据有牙齿；读不存在的容器
      ⇒ exit 1 且 stderr 整行 82 字节干净）；`test_rt.c` 里新增一段**手写**的 12 行期望块（数字抄自另一侧工具，
      不由被测代码算出）⇒ rt **32382 → 32387 assertions / 0 failures**（+5 全在那一段）；
      `cargo test --offline --lib -j 1` **619 / 0** 不变（本轮零 Rust 改动）；`infy build examples/tour` 六连
      全 exit 0，产物 **204548 → 205060**（宿主镜像 203397 → 203909，blob 1087 一字未动 = `infy_rt.c` 的
      机器码 +512）；两份 `-c` 编译各 0 告警。新工具 `runtime/art_dump_main.c` 只由该脚本编译，不进任何 CI 编译行。
      **同一夹具上两份输出第一次可比**，此前 F17 轮的红线②「只做到同一份字节给同一个结论」现在扩展到段表。

- [x] F19 **没有任何 INFY 构造能写 stdout，且 §13.4 的 `--arg` / `--feature` 没有消费者**（C4 轮实现 `infy run` 时确认）：
      (a) §14.3 的导览不打字，`codegen` 的 tour 子集里也没有任何通往 stdout 的入口，而 §7.7.1 第 4 项把 B 轨
      `print()` 判给**日志汇**（`infy_rt.c` 的 `infy_log` → stderr）。后果：`infy run` 的程序 stdout 对**现有一切实例**
      恒为 0 字节 —— 转发链只能靠非空的 stderr（panic 的 §9.2 报告）反向钉住，`cli::tests` 里的
      `TOUR_EXPECTED_STDOUT` 是空串并被注释写明原因，不是漏测。
      (b) §13.4 给 `infy run` 列了 `--arg K=V` 与 `--feature f`，但 `env` 的字段集合按 §4.6 是**封闭**的且不含运行参数，
      `[features]` 的求值（`pkg::constraint_matches` 收 `features`）从来没从命令行接进 `load()`/`Manifest`。
      本轮按硬约束显式拒绝（exit 1 + 指到 D-35(c)），没有静默忽略。
      验收：(a) 定一条 stdout 通道（`std.io` 的写入口 + codegen 发射，或把 F15 的 `fmt!` 产物接到 stdout sink），
      让某条真实程序的 stdout 非空并被测试逐字节断言；(b) 要么把两个开关接进 §2.2/§4.6 的真实消费者，
      要么在 `docs/spec-deviations.md` 里记"§13.4 的这两个开关在本实现无对应语义"。

      **cron-44 轮批注（2026-10-19，数字全部本轮实测；本条保持 `[ ]`）：(b) 已满足，(a) 被两格顶住。**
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
      ⇒ 做 F40 不是插队，而是把这三条从「假性卡住」里解出来。
      **cloud-daily-20261230 完成**：(a) 经已落地的 F40/F72 通道新增 `std.io.write(s: &str) -> Result<(), IoErr>` 与
      `std.io.write_line(...)`（`src/stdlib.rs` 签名表、`runtime/infy_rt.c` raw OS write——POSIX `write(1,…)` / Windows
      `WriteFile(GetStdHandle(STD_OUTPUT_HANDLE),…)`，不经 CRT 文本模式所以 Windows 不把 LF 翻 CRLF；失败填 `IoErr`），
      `codegen` 发射 `infy_io_write`/`infy_io_write_line`，裁定 = 偏差 **D-80**；`cli::tests::run_forwards_std_io_stdout_bytes_exactly`
      断言 `std.io.write("alpha ")` + `std.io.write_line(fmt!("beta-{}", 7u32))` 的 stdout 逐字节为 `"alpha beta-7\n"`；
      `scripts/f19-stdout-probe.sh --apply` exit 0（UTF-8 两行逐字节相等、stdout→`/dev/full` 写失败返回 `Err` → `R-0002` exit 3）。
      (b) 维持 D-35(c) 的显式拒绝口径。

- [ ] F20 **运行时的 §9.2 报告读不到源行**（C4 轮的 panic 现场实证）：节点表里的 `file` 是 **module 相对**显示路径
      （`cmd/boom/main.infy`），而 `infy_rt.c:238` 的 `read_source_line()` 直接拿它去 `fopen`，进程 CWD 不在 module 根
      就必然失败 → §9.2 的源码行恒为 `<source unavailable>`。规范允许"读不到就打占位"，所以这是**可用性缺口而不是
      合规违规**，但两份工具（编译器诊断 vs 运行时诊断）因此在真实程序上不可比对。
      同处另记：`read_source_line` 与 `infy_fs_*` 不一样，它按**字节**路径打开文件（`std.fs` 已走 `CreateFileW` +
      UTF-8→宽字符），非 ASCII 路径下 ACP 会咬人。
      验收：产物/容器里带上 module 根，运行时把相对显示路径解析成真实路径后读源行；
      成对测试 = 同一条 panic 在 CWD 为 module 根时打出源行、否则打占位且**不报错**。

- [ ] F21 **§14.7 的 `std/test` 在 §10 的 std 签名表里一条都没有**（C5 轮实现 `infy test` 时确认）：
      §14.7 的样例写 `import "std/test" as test;` 并用 `test::assert_eq(…) -> Result<(), test::Fail>` 与
      `test::Bench`+`b.iter()`，但 `src/stdlib.rs` 的 `STD` 表里没有任何 `std.test` 条目（`std.chain`/`math`/
      `mem`/`meta`/`env`/`fs`/`net`/`process`/`sync`/… 都有）。后果：规范的测试样例过不了 `infy check`，
      `#[bench]` 的签名无法表达，`infy test --bench` 只能拒绝（锁定点 =
      `codegen::tests::bench_functions_enter_the_suite_only_under_bench`，拒绝消息已点名本条）。
      本轮没有代规范发明 `assert_eq`/`Bench` 的签名（P5 零隐式 + "实现不得自定义语义"）。
      验收：先裁定 `std/test` 的签名表进 §10（或裁定测试判据改走别的路径），再实现
      `test::assert_eq`/`assert`/`Bench::iter`，让 §14.7 的样例 `infy check`+`infy test` 双绿。

- [ ] F22 **`infy test --cov` 没有消费者**（C5 轮）：§12.4 说覆盖率来自 `-O0` 构建的节点表插桩且
      "不改变可观察行为"，而阶段 [7]-[9] 都不产出插桩、也没有汇总器。当前显式 exit 1
      （`cli::tests::test_refuses_cov_and_runs_zero_tests_where_there_are_none`），不静默忽略、不假报数字。
      验收：节点表插桩 + 覆盖率汇总（或偏差条目里记"`--cov` 在本实现无对应语义"）。

- [ ] F23 **test 产物的 `.inf meta` 入口字段仍写 §7.4 的 `fn main`/首条链**（C5 轮）：冻结容器只有
      `ENTRY_MAIN`/链两档（`src/artifact.rs::ENTRY_MAIN`、C 侧同），没有"harness"这一档，所以
      `infy artifact info <test 产物>` 打出的"入口"与实际执行的 `main`（生成的 harness）不一致。
      容器本身没错（`infy_art_read_file` 读回同一份），是**声称不准确**；本轮既不改冻结布局也不改声称。
      验收：给容器加第三档入口（需与 C 侧同批改并记偏差），或让 `artifact info` 在 test 产物上明打
      "入口 = §5.9 harness（非 §7.4 入口）"。

- [x] F24 **`W-0003`（构建约束恒 false）未实现**（C5 轮接 §2.2 选择时确认）：§2.2 要求"约束恒假 → `W-0003`"，
      那是对约束表达式做**静态不可满足性**判定（如 `linux && windows`、`!x && x`），而
      `pkg::file_selected` 只对当前 `BuildConfig` 求值 —— 一个"对谁都不入选"的文件会被静默丢掉。
      同族的 `E-0011`/`E-0013`（位置/重复）由 `src/lexer.rs` 负责，已活。
      验收：`pkg` 里对约束做DNF式不可满足判定并打 `W-0003`（strict 下 exit 2），补 `pkg::tests` 成对断言。
      **cloud-daily-20261230 完成**：`src/pkg.rs` 新增 `constraint_satisfiable`（`CNode` → DNF，正确处理 `Not` 的 AND/OR
      对偶；建模 `OS{windows,linux,macos}`、`ARCH{x86_64,aarch64}`、`ABI{msvc,gnu}`、`TRACK{a_track,b_track}`、
      `PROFILE{debug,release}` 与自由布尔 `features`；`ignore` 恒 false）；`src/cli.rs` 在模块全文件约束循环中对解析通过且
      无未知名的恒假约束发 `W-0003`（strict exit 2，`[lints] W-0003="allow"` 可压住）。证据：
      `pkg::tests::unsatisfiable_constraints_are_detected_by_dnf`、
      `cli::tests::unsatisfiable_build_constraint_is_w0003_and_strict_exits_2`、
      `cli::tests::duplicate_root_cause_emits_one_diagnostic_for_reserved_and_derive` 均过；
      `scripts/f19-f24-f36-stdout-constraints-probe.sh --apply` 的 w3-strict/w3-allow/w3-sat 三项 PASS（`SUMMARY fails=0`）。

- [ ] F25 **`new.set ty` 没有元素个数的落点，而 `effect()` 把类型索引当弹出个数用**（D4(1) 轮补
      `CodeBuilder` 的 `max_stack` 峰值时定位；已在偏差 **D-40** 点名，本轮不改语义）：
      `src/ifbc.rs` 里 `Op::NewSet` 的 `operand_kinds()` 是 `[Type]`，但 `effect()` 与
      `CodeBuilder::note_height()` 都取 `ops[0]` 当作要弹出的元素个数 —— 于是
      `new.set <ty>` 的栈效果 = 弹出 `ty` 个、压入 1 个。`btrack.rs:2945` 发的正是
      `NewSet, &[t]`（`t` 是 `intern_type(List,"set",elem,…)` 的行号），所以 Python `BUILD_SET`
      的 `n` 在这条路上**丢了**：装载期校验按错误的高度判 `R-0705`/通过，运行时按 C 侧后来的实现解释。
      同一族的 `new.list ty,count` / `new.dict kt,vt,count` / `new.tuple n` 都有显式个数
      （D-38 补充裁定把前两个钉成 2/3 操作数），只有 `new.set` 缺。
      验收：把 `new.set` 钉成 `ty,count`（2 操作数，写进 D-40 的表 + `docs/internals/ifbc-encoding-rust.md`
      + C 侧同批实现），或钉成"空容器 + `seq.push`"并让 lowering 走后者；两种都要给 `btrack` 的
      BUILD_SET 路径补一条**带真实元素个数**的 `ifbc` 断言（现在 `btrack` 0 项单测，D1 会顺手做）。

- [ ] F26 **两侧"装载期校验结论"并不等价**（D4(1) 轮做 `call.embed` 的 import-kind 校验时确认；
      已在偏差 **D-40** 点名）：`src/ifbc.rs::effect()` 对 `call.virt`/`call.embed`/`invoke.dynamic`
      一律发 `R-0705`（"被调元数无法静态确定，校验项 2 无法完成"），而 `runtime/infy_ifbc.c` 会
      **校验并执行**它们（`sim_delta` 的 `SP_CALL_HOST`/`SP_INVOKE_DYN`，`call.virt` 记 δ=0）。
      另外本侧 `stack_effect()` 在 `coro.resume`/`coro.throw`/`throw.inf` 上是 `(0,0)`，C 的
      `sim_delta` 是 `-1/-1/-1`；同一镜像两侧的高度分析结论可以不同。
      这不是线格式问题（D4 的 (3) 只交叉验证**反汇编**，不被它挡），但**"两侧校验等价"这句话现在
      不能讲**，`docs/coverage.md` 的"被测对象是生产运行时吗"一行已按此写明。
      验收：要么 Rust 侧按 C 的 δ 表实现这三条 + 三处 dynamic call 的可证明性（能力表扩容，§7.7.2），
      要么在偏差里记"本侧装载期校验比运行时更严/更松"的具体清单，并让 D4(3) 的交叉验证把
      **verify 结论**也比一遍（逐条 (code, off) 相等），不许只比反汇编就声称对齐完成。
      **D4(3) 轮把后半个验收做了**（提交 `1f8988d`）：清单已逐条写进偏差 **D-42** 的 (a)–(e)，
      比较也真做了 —— `ifbc_verify_matrix.bin` 的 `.ver.txt` 两侧 10 条 `(code, func, off)` 逐条相等，
      而写入器夹具两侧**阻塞性**结论皆为空。**仍开着的是前半个**：本侧要按 C 的 δ 表实现那三条、
      并给三处 dynamic call 做出可证明性（能力表扩容，§7.7.2），才能讲"两侧校验等价"；在那之前
      `docs/coverage.md` 与 README 只能引用 D-42 的清单。本轮顺带在本侧揪出一条**重复报告**缺陷
      （同一 `(code, off)` 报 2–3 次，C 侧按边界各查一次报 1 次），已修并由矩阵钉住。

- [ ] F27 **C 侧对象模型缺三种载体，六条 IFBC 指令只能装载不能执行**（D4(2) 轮落地间隙指令时确认；
      实现选择记在偏差 **D-41** 第 2 项）：`runtime/infy_rt.h` 的 `InfyDyn` union 只有
      `i / f / s / list / dict / clo` 六种载荷，**没有属性表、没有迭代器、没有集合**，于是
      `import.attr`(0x69)、`inst.get`(0x8B)、`inst.set`(0x8C)、`seq.iter`(0x87)、`seq.next`(0x86)、
      `new.set`(0x93) 这六条在 C 侧**解码、校验、反汇编都通过，执行显式返回 R-0710 且不出值**。
      这挡住了 D1 的全部动态形状：Python 的 `LOAD_ATTR`/`STORE_ATTR`/`GET_ITER`/`FOR_ITER`/`BUILD_SET`
      都落到这六条上，也就是说 `@py` 片段即使装进 `.inf ifbc` 也只能跑不含属性访问与迭代的那一小部分。
      同族：`new.set` 的操作数形状本身是 **F25**（没有元素个数落点）。
      验收：给 `InfyDyn` 加一种属性表载荷（`DY_INSTANCE` 带 key→value 的 dict + `infy_dyn_attr_get/set`
      两个私有入口，冻结头改 = 四条 C 链同批），迭代器按"容器 + 下标"的显式 dyn 形状实现（须与 Rust 侧
      `seq.iter`/`seq.next` 的 δ (1,1)/(1,2) 对齐），集合用去重的 list 或新增 tag；六条都要有
      **执行成功**的 harness 断言（今天的锁点只断言"装载通过 + 执行被显式拒绝"，见
      `test_ifbc.c::test_model_refusal_is_explicit`）。

- [ ] F28 **随发布的三份能力表里，只有 `IFBC-CAP-py-3.14.toml` 满足附录 E.3 的数值键规范式**（D1(1) 轮补
      `btrack` 单测时确认）：E.3 明写 `[opcode]` 行以 `0xNN`（该 minor 的 `dis.opmap` 值）为规范式、
      `OPNAME` 只是别名，且 `CapTable::check_alias_agreement` 要求两式同值；实测
      `IFBC-CAP-py-3.13.toml` 与 `IFBC-CAP-lua-5.4.toml` 的 `[opcode]` 段**一行数值键都没有**（只有别名），
      而扫描器的查找顺序是"先数值、后别名"，所以对这两张表 `check_alias_agreement` **永不触发**，
      也没有任何一条断言能把表与那版本的 `dis.opmap` 对账（E.3 的可审计要求落空）。
      py-3.14 表是合规的（154 行数值键 + 别名，`the_number_keyed_table_agrees_between_its_number_and_name_rows`
      逐行钉两式同值）。
      **为什么不直接补数**：本机只有 CPython 3.14.6 与无 lua —— 3.13/lua 的 opcode 数值必须来自**那版本的
      解释器**，凭记忆填等于编造常数（B1 轮 `xxh64`/`golden_perm` 那一族的教训，§12.2 要求能力表可复核）。
      验收：在有 CPython 3.13（或取其 `dis.opmap` 的权威发布件）与 lua 5.4 的机器上跑一次表生成，
      把两份表重写成"数值键 + 别名"双式；然后把 `btrack::tests::the_name_keyed_tables_still_map_every_row`
      里那条"补上数值键就变红"的断言指向本条，把两张表移进 `the_number_keyed_table_agrees_…` 的列表，
      并确认 `check_alias_agreement` 对它们真的会触发（加一条人为造矛盾的测试）。
      **批注（cron-38，提交 `57f6a0d`）：py-3.13 那一半已由 F58 关闭** —— 数值行 0 → 150，两张 py 表都进了
      `the_number_keyed_table_agrees_…`，"人为造矛盾"的锁点也加了（`numeric_opcode_keys_canonicalize_…`），
      而且比验收要求多修了一处根因：**`check_alias_agreement` 在 0x10 以下永不触发**不是"表没数值键"造成的，
      实现按 `0x{:x}` 算键、表按 E.3 的 `0xNN` 写键，**两侧拼法不同**（见 D-57(e)）。
      剩下的 = `IFBC-CAP-lua-5.4.toml` 一张（本机无 lua 5.4，需按 F58 的做法取 lua 自己的发布件并校准），
      本条保持 `[ ]` 只为 lua。

- [ ] F29 **阶段 [8] 没有通往 IFBC VM 的调用通道，`.inf ifbc` 因此恒空**（D1(2) 轮接线时确认）：
      阶段 [6a] 现在能从 CLI 产出真镜像（`Loaded::embed_images`），但 `codegen` 对 embed 体仍报
      `CgError`（`src/codegen.rs:2334`，"A 轨单元调用未实现（D3）"同族），于是含 `@py` 的 module 在
      `infy build` 阶段 [8] 就 exit 6，永远走不到 [9] ⇒ `artifact.rs` 那两行 `.inf ifbc` 写入对本构建
      是**不可达路径**。规范侧的对应条款：§7.7.1 规则 1"不再是注入全局变量，而是函数调用约定"、
      §7.4 `.inf ifbc` 非空时装载期先跑 §7.8.3、§12.2 要求行映射回原语言。
      验收：给 codegen 一条 `infy_ifbc_invoke`/模块装载入口的发射形态（冻结头现在**没有**"从产物里取
      B 轨模块"的公共入口，见 `runtime/IFBC.md` §7 的记录 ⇒ 先补头并同批复跑四条 C 链），把 `@py` 单元
      接进调用约定，然后：同一个 module `infy build` exit 0、`infy artifact info` 打出
      `n_ifbc_modules >= 1`、`.inf ifbc` 的长度等于镜像字节数、`infy run` 里该单元真被调用；
      届时 199975 / `4d8250b5…55ba` / `blob 738` 三处数字会动（预期变化，同步改 status/coverage/README）。

- [ ] F30 **§7.7.1 的 `@py` 样例本体过不了能力扫描**（D1(2) 轮接线时实测）：
      `event normalize(batch: &[f32], scale: f32) -> Vec<f32> { @py(batch=batch, scale=scale) { out =
      [ (x / scale) for x in batch ]; return out } }` 在 `infy check` 上报
      `E-0712 字节码能力缺失：RERAISE`（扫描项 1 · code object `normalize` · `co_code+0x3c` · 原始语言行 3），
      另有一条同族：`f32` 形参与无后缀 `2.0` 混宽 ⇒ `操作数类型 [f32, f64] 不满足能力表给出的任何映射目标`。
      这不是接线缺陷，是 §7.7.2 设计的样子（"没实现的东西在构建期就红着退出"），但**规范的样例就是不能构建**
      属于文档级矛盾：§14 的导览、§7.7.1 的样例、§12.2 的合规用例（"能力扫描正反例（每类 `E-0712`）"）
      都默认这段能过。锁点 = `btrack::tests::the_list_comprehension_sample_is_refused_by_name_not_silently`
      （断言点名 `RERAISE` 且带原始语言行）。
      验收：要么扩能力表/`lowering` 让 `RERAISE` 与 `GET_ITER`/`FOR_ITER`/`END_FOR` 的收尾形态可映射
      （F27 的迭代器载体是前置），要么把 §7.7.1/§14.2 的样例改成可摄取形态并请维护者在规范里勘误；
      裁定写进 `docs/spec-deviations.md`，在此之前任何文档不得声称"§7.7.1 样例可构建"。

- [ ] F31 **§7.6.4 行 7 的 struct / ADT 不透明指针没有跨边界落点，于是 §7.6.1 的样例自己过不了**（D3 轮确认）：
      绑定头只携带**标量与标量指针**（`uint32_t`/`double`/`const uint8_t*`…），因为按值跨边界的
      `#[repr(C)]` struct 需要类型定义同时出现在头与生成码里，而生成码的 ADT typedef
      （`infy_<pkg>_<Name>`）是 ci.c 私有的 —— 两侧各写一份就是 `-Wall` 下的不兼容声明。
      后果实测：§7.6.1 的 `fn dec_open(...) -> *mut DecHandle` 与 `dec_close(h: *mut DecHandle)` 在阶段 [8]
      被 `§7.6.4` 指名拒绝（D-46(e) 的第二半），所以那一条 A 轨样例**不能构建** —— 与 F30 同族。
      验收：`DecHandle` 这类 ADT 的指针能跨边界（头里给 `struct DecHandle;` + 同名 `typedef`，生成码用同一个
      tag，或按 §4.8 把 `#[repr(C)]` 的布局表导出成头），并让 §7.6.1 的样例通过
      `infy check` + `infy build` + gcc；在此之前任何文档不得声称"§7.6.1 样例可构建"。

- [ ] F32 **§7.6.2 的工具链发现/注册与审计面全未接**（D3 轮确认）：`TOOLCHAIN.infy.toml`（module 根或
      `%LOCALAPPDATA%/Infinity/toolchain/`）、`infy toolchain probe` / `infy toolchain add <kind> --path <exe>`、
      构建期**版本核对**（实际编译器版本必须与 `.infib` 记录的 major/minor 一致，否则 `E-0604`；
      `--allow-toolchain-drift` 降级为 `W-0604` 并把产物标 `unreproducible`）、
      `<build>/a_track/<name>/recipe.toml`（编译命令行 / 环境变量 / 输入哈希，供复放与审计）都没有实现。
      现状：A 轨只驱动 `link_plan` 的 `--cc`/`$CC`（缺 → `E-0602` + exit 6，P15 已钉），而
      `#[link(toolchain = "…", flags = [...], isolation = "…")]` 的三个参数**被读出来却没有任何消费者**。
      验收：要么接上（`recipe.toml` 落文件 + 版本核对走 `E-0604`/`W-0604` + `flags` 进命令行），
      要么在偏差里记"这三个参数在本实现无对应语义"，不许静默忽略。

- [ ] F33 **§7.6.3 项 3/5 与 §7.6.1 的 `W-0720`、§7.6.5 反向导出、§7.6.6 进程隔离未做**（D3 轮确认）：
      项 3 的边界 thunk 现在只有"标量原样转发"一种形态，规范列的检查（长度 / 对齐 / null→`Option` /
      调用期借用有效性 `R-0720` / 错误码→`NativeErr` / 外部忘写 `err` → `R-0722` / 回调计数不为 0 时卸载 →
      `R-0723`）一条都没有落点；项 5 的调试映射（外部行号 → INFY 诊断位置，使 `R-` panic 能报
      `decoder.c:41`）未做；§7.6.1 的 `W-0720`（源码导出而签名未声明且无人引用）没有 C 侧符号扫描，
      而"签名声明了但源码未导出 → **链接期** `E-0604`"也没有映射 —— 今天由 `cc` 的 undefined reference
      原文冒出来（退出码 6，不是 `E-0604`）；§7.6.5 的 `#[export("name")]` 反向导出表进 `.inf meta` 与
      `E-0724`；§7.6.6 的 `#[link(isolation = "process")]`（独立子进程 + 长度前缀 IPC）全未实现。
      验收：逐条落地，或逐条在 `docs/spec-deviations.md` 记"无对应语义"，禁止假成功。

- [ ] F34 **§10 的 std 签名表里没有 `Vec::clone`（也没有别的 clone 入口），于是 §4.7 的"clone 后再各自使用"这一类正例不可表达**（E1 轮搬运 `borrow::tests::clone_before_second_use_is_clean` 时确认）：
      `fn take(v: Vec<u8>) -> Vec<u8> { v }` + `fn f(v: Vec<u8>) { let a = take(v); take(a.clone()); take(a); }`
      实测报 **3 条 `E-0110 · 类型 Vec<u8> 没有方法 clone`**。原单测只断言"结果里不含 `E-1001`"（`contains` 式），
      所以这三条一直在，只是从没被看见。后果不止用例：§4.7 的"正反 20 例"里 clone 那一档、
      §6.7 `#[derive(Clone)]` 的语义、以及 F12（owned 移动没有运行时入口）都缺这一条路。
      验收：把 `clone` 接进 §10 的 std 表（或裁定 §4.7 的解除形状走别的路径），令
      `conformance/cases/4.7-ownership/4.7-ownership-0002` 从 Blocked 转 Pass 并删掉它的 `defect` 标记。

- [ ] F35 **`#[derive(...)]` 生成的体调 §10 的 std 表里不存在的符号 ⇒ 任何 derive 都过不了 `infy check`**（E1 轮确认）：
      `derive.rs:1165` 发 `std::fmt::format_struct`（`repr(C)` 时 `format_tuple`）、`:1176/1183` 发
      `std::fmt::format_unit`，而 §10 的 std 签名表里**一条 `std.fmt.format_*` 都没有**（同 F21 的 `std.test` 那一族）。
      实测最小形状 `#[derive(Debug)] pub struct Job { pub id: u32, }` → `E-0053 缺少返回值` +
      `E-0101 调用未声明的函数 format/format_struct` ×3 + `E-0110 无法解析字段 id` ×4；enum 那一档再多出
      `E-0070 match 不穷尽` ×2。换 package 名、加 `import "std/fmt" as fmt;`、补 `[[bin]]`/`[[lib]]` 都不变
      （本轮逐条试过）。**为什么此前没人知道**：`derive.rs` 的 57 项单测断言的全是生成物的**文本**
      （`expand_derives` 的产物从不被阶段 [2]-[4] 回读），而 `examples/tour` 的 `Phase`/`Job`/`Fail`
      **根本没写 `#[derive]`** ⇒ "derive 已通"这一族声称从来没有端到端证据
      （认法 = 经验库 `infy-unreachable-implementation-branch`）。
      验收：给 §10 补 `std.fmt.format_struct`/`format_tuple`/`format_unit` 的签名（或裁定 derive 发别的形式），
      令 `conformance/cases/6.7-derive/6.7-derive-0001` 与 `-0003` 从 Blocked 转 Pass 并删标记；
      并给 derive 加一条"生成体再过一次 `analyse`"的常驻测试（否则下一族同形状还会重现）。

- [x] F36 **同一根因被两个阶段各报一次诊断**（E1 轮确认）：`let union = 1u32;` 报 **2 条 `E-0020`**
      且标题不同（一条"保留字 `union` 不可作标识符"、一条"保留字作标识符"）；`#[derive(Nope)]` 报
      **2 条 `E-0410`**。§9.2 没有"同一违规报两次"的规定，而 §12 的用例比较的是**诊断码全集** ⇒ 重复报告
      直接改变通过率，也让 `--diag-json` 的消费者看到幻影条目。与 D4(3) 轮修掉的 `verify_func` 重复报告同族
      （那次根因 = 检查写在走查里 + 后继被重复压栈）。
      验收：每个形状只报一条（后者降级为 note 或合并），令
      `conformance/cases/2-lexical/2-lexical-0010` 与 `conformance/cases/6.7-derive/6.7-derive-0002` 转 Pass、删标记。
      **cloud-daily-20261230 完成**：`src/parser.rs` 对 lexer 已发 `E-0020` 的四个保留词 `use/mod/union/linkage`
      在顶层 item、标识符、参数名三处消费后不再重复发射（参数名改为合成可解析名，避免级联 `E-0053`）；
      `src/derive.rs::expand_derives` 对未知 derive trait 只跳过，由 `validate_attrs` 单独发一次 `E-0410`。两用例已删
      `defect = "F36"` 转 Pass（`docs/coverage.md` §6：2-lexical 12 Pass/1 Blocked/92.3%，6.7-derive 1 Pass/2 Blocked/33.3%，
      总 81 Pass/4 Blocked/95.3%）。测试：
      `parser::tests::reserved_words_report_exactly_one_e0020_in_every_position`（4 词 × 3 位置恰一条 E-0020 且无 E-0053）、
      `derive::tests::unknown_derive_trait_is_reported_once_for_every_item_kind`（struct/enum/unit-struct）、
      `cli::tests::duplicate_root_cause_emits_one_diagnostic_for_reserved_and_derive` 与
      `conformance::tests::{every_case_in_the_corpus_meets_its_expectation_or_is_marked_blocked,
      the_pass_rate_table_in_coverage_md_matches_the_corpus}` 均过；探针 f36-reserved/f36-derive PASS。

- [ ] F37 **未知 `@` 嵌入前缀（`E-0702`）之后级联 8 条 `E-0053`**（E1 轮确认）：
      `fn main() { let v = @forth(a = 1) { 1u32 }; }` 实测 `E-0702` ×1 + `E-0053` ×**8** —— 一条词法错误
      把整条语句乃至整个文件炸成"期望顶层声明"，而 §9.6 只给了每码上限（`MAX_PER_CODE`），没有相邻去重
      也没有恢复点。影响面：§12.1 要求正反例成对，级联会让每条反例的期望里混进无关码
      （本仓库这条只能挂 `defect` 记成 Blocked）。
      验收：`E-0702` 之后把该嵌入表达式作为一个整体恢复（跳到 `;` 或块尾），令
      `conformance/cases/2-lexical/2-lexical-0013` 转 Pass；顺带审 `lexer.rs` 其它"一个错误吞一行"的恢复点。

- [ ] F38 **§1.3 领域中立的扫描有函数、没有调用点，而黑名单文件不在仓库里**（E1 轮确认）：
      `pkg::domain_neutrality_violations`（`pkg.rs:1171`）实现并单测了 §2.10 的 NFKCCaseFold 匹配，但
      **全仓库没有任何 CLI 调用点**（`grep -rn domain_neutrality src/` 只有定义与该函数自己的测试），
      而规范 §12.1 点名的 `std/domain_terms.txt` 根本不存在（`find . -name domain_terms*` 空）。
      ⇒ §1.3 要求的"静态扫描 `std.*` 与语言层导出符号表，命中黑名单即判不合规"在 `infy check`/`infy build`/
      `infy conformance` 三条路上都不发生，`conformance/cases/1.3-domain-neutral/` 因此是空分类（目录留着、缺口打印）。
      验收：把黑名单落成仓库内文件（并在 §10 的 std 表 + `stdlib.rs` 的导出符号上真跑一次），
      加 `infy conformance` 的一档或 `infy check` 的一条诊断，再为该分类补正反用例。

- [x] F39 **§9.5 第 2 条的「输入 tab 参与宽度测量」这一半没接**（F2 轮删死码时确认，未实现）：
      `src/fmt.rs` 里那个 `expand_tabs_for_width()`（输入 tab 进位到 4 的倍数、只为测量而存在）**从未被调用**，
      F2 轮把它删了而不是接通 —— 因为接通它要先回答一个规范没答的问题：§9.5 的 100/120/40 三档宽度是
      **输出**列数，而同一条规则的前半禁止输出里出现 tab，于是「含 tab 的注释按几列参与断行」没有金样可依。
      现状 = 宽度一律按 `base_columns()` 逐码点算，tab 按 1 列计。
      认法：`grep -rn "	" examples/ conformance/cases/` 为空 ⇒ 这条今天不可测，**别**为它编造期望。
      验收：先决定「含 tab 的注释按几列」并把裁定写成本文件的偏差条目，再让测量走那条规则并配正反例。
      **cloud-daily-20261230 完成**：裁定 = 偏差 **D-81**——输入测量中 tab 按当前起点列位置进位到下一个 4 列停止位
      （`TAB_STOP = 4`），formatter 本身不输出 tab 缩进，注释其余字节保持 opaque。`src/fmt.rs` 新增
      `display_width_at(s, start_col)`（`display_width` 改为从 0 起 wrapper），`fits` 携带 `start_col` 并在文本/潜在断点间
      维护 `cur_col`，`render` 的 Text/IfBreak 分支走 `display_width_at`。测试：
      `fmt::tests::width_combining_and_emoji_are_clusters` 加 tab 断言；
      `fmt::tests::tab_width_decides_whether_a_group_breaks` 以 `Doc::Text("a\tb cccc")` 在 width 9 断行、width 10 平铺作正反例。
      边界如实记录：注释当前是单个 `Doc::Text`，formatter 不自动在注释内部断行，故测试锁在 render/fits 测量层。
- [x] F40 **任何 `import "std/…"` 都不产生绑定 ⇒ 整个 §10 的 std 面从 INFY 源码够不到**（F4 轮实测）：
      阶段 [3] 的 `cli.rs:330` 是 `pkg::ImportSource::Std => {}` 空臂，`stdlib::std_packages()` / `lookup()` / `all_symbol_paths()`
      在 `stdlib.rs` 之外**零消费者**（只有 `nfkc_case_fold` 被 `pkg.rs:1182` 用）。后果：`import "std/fs" as fs;` 之后
      `fs.read_to_str("x.txt")` 吃 `E-0101 未声明的标识符 'fs'` + `E-0110 类型 <invalid> 没有方法 'read_to_str'`，
      与没有 native 的 `std.net.http_get` **一模一样**、`infy check` exit **2**；全限定 `std.fs.read_to_str(…)` 同样 `E-0101`（`'std'`）。
      ⇒ `native: Some("infy_fs_read_all")` 那些映射**从源码路径永远走不到**，`std` 只在运行时内部被用（`infy_rt.c` 自己调 `infy_fs_read_all`）。
      这也是 **F19(a)**"没有任何 INFY 构造能写 stdout"的上游根因，且它使 `stdlib.rs` 无法被 §12.1 的扫描消费（= **F38** 的另一半）。
      验收：`import "std/fs" as fs;` + 一次 `fs.read_to_str(…)` 的模块在 `infy check` 里 exit **0**（`std` 是 §5.2 的强制依赖、§5.3 第 2 步的虚拟 module），
      成对锁点 = 有 native 的项解析成功、`std.net` 的三条仍按 D-50(b) 显式拒绝（**不许**因为接了绑定就把 net 变成假成功）；
      改动时把 `cli::tests::a_std_package_call_is_refused_and_never_faked` 的期望码集与 D-50(b) **一起**改掉，不许只放宽测试。
      **cron-46 验收**：四条锁点全绿，release 命令级复验通过；net 三条各 `E-0202`，fs 合法调用 exit 0；偏差 **D-61**。阶段 [8] 未发射，新登记 **F72**。
      **cron-46 验收**：四条锁点全绿，release 命令级复验通过；net 三条各 `E-0202`，fs 合法调用 exit 0；偏差 **D-61**。阶段 [8] 未发射，新登记 **F72**。
- [x] F72 **阶段 [8] 尚未发射 F40 已绑定的 std 调用**（F40 轮实测确认）：
      阶段 [1]–[5] 已能解析 native + 调用形态的 23 项并检查参数/返回类型（偏差 **D-61**），
      但 `codegen` 没有与 `stdlib::fn_sig` 对应的通用调用发射面。⇒ `infy check` 可以成功，
      `infy build` 仍不能据此声称调用会生成或运行。验收：至少 `std.fs.read_to_str` 与
      `std.chain.id` 从同一 release 二进制走通 check → build → run，生成 C 中出现对应 native 符号；
      无 native 的 `std.net` 三条继续显式 `E-0202`，不得回退成假成功。
      **cloud-daily-20261229 完成**：`src/codegen.rs` 新增 `std_call`（`cur_file` + `std_pkg_of_recv` 识别 `std.<pkg>`
      与 `import "std/<pkg>" as alias`，`std_args` 按签名形参名/位置映射），已发射 **17 个** native 行：
      `std.chain.id/node_idx/yield_now/lock`、`std.env.tick`、`std.fs.exists/read_to_str/write_file/mkdir_p/open`、
      `std.process.exec`、`std.host.query/query_str/set`、`std.rt.mem_stats`、`std.time.now`；其中
      `std.chain.lock` 只收字符串字面量（动态键显式拒绝）、`File`/`IoErr`/`Guard`/`HostErr`/`ExecResult`/`MemStats`/`UnixTs`
      有 C 布局与 drop shim（`File` 关句柄、`ExecResult` drop 两个 String、`Result` 按 `is_ok` 分侧 drop）；
      其余已绑定的 std 项在阶段 [8] 显式 `CgError` 点名 `std.<pkg>.<name>` 与"尚未发射"，不回退假成功。
      顺带修两个既有后端缺陷：drop shim 统一先前置声明再定义（且不再在结构体 drop 体内重复声明 `p`）、
      `drain_pops` 改为快照而不清空（提前 `return` 不再让 fallthrough 路径少 pop 一层导致运行时二次 drop）；
      Unix 侧 `infy_process_exec` 的 select 循环在管道 EOF 后持续可读造成 100% CPU 死循环，超时也未 kill 子进程，
      一并修复（NT 分支未动）。验证：`cargo test --offline --lib -j 1` **726 passed / 0 failed**（新增
      `codegen` 5 条、`cli` 1 条、`sema` 1 条），`scripts/f70-f72-std-native-probe.sh --apply` **7/7 PASS**（含生成 C 中
      17 个 native 符号、产物运行 exit 0 并写出 `hi`/`made-dir`、缺文件走 `Err` → `R-0002` exit 3、改锁键 exit 3），
      C harness **32493 assertions / 0 failures**，`cargo check --offline --lib -j 1` 0 error / 0 warning；偏差 **D-78**。
- [x] F73 **TypeAlias/Static 的 Dyn 声明未在 trait 注册后校验**（F52 终审发现，cloud-daily-20261228 修复）：
      `type A = dyn Nope;` 与 `static S: dyn Nope` 在 collect 期只登记 `Ty::Dyn`，`check_item`
      没有对应分支，未知 trait/非对象安全 trait 均无 `E-0131`/`E-0167`。验收：两类声明各有未知 trait
      与非对象安全 trait 反例、合法 trait 正例，并确认下游只收到 prune 后的类型。
      **cloud-daily-20261228 完成**：`src/sema.rs` 的 `check_item` 补 `ItemKind::Static` 与 `ItemKind::TypeAlias`
      分支，在 trait 注册后调用 `validate_declared_dyn_types` 并写回 prune 后的类型（alias 同时写裸名与
      `package::name` 两个键）；新增 `sema::tests::type_alias_and_static_dyn_types_are_validated_after_trait_registration`
      锁定未知 trait `E-0131`、非对象安全 `E-0167`、`Option<dyn ...>` 嵌套与合法 `dyn Shape` 保持正例，失败类型为
      `<invalid>`；`cargo test --offline --lib -j 1` **719 passed / 0 failed**。
- [x] F74 **同包重名 const 的登记索引与求值索引不一致**（F52 终审发现，cloud-daily-20261228 修复）：
      `declare_const` 后者覆盖 `by_path`，而 `const_value`/`const_index` 的裸名查找取前者，值和类型
      可来自不同声明。验收：同包重名 const 在阶段 [4] 显式拒绝且不进入后续阶段，不借用跨包同名项。
      **cloud-daily-20261228 完成**：`declare_const` 在同 package 已登记同名 const 时发 `E-0053`（note 指明
      §5.4 唯一性）并立即返回，不 push 第二个 `ConstInfo`、不覆盖 `by_path`；`evaluate_consts` 跳过已拒绝项
      不再 `expect` panic；新增 `sema::tests::duplicate_const_in_one_package_is_rejected_before_const_eval`
      锁定只报 1 条 `E-0053`、`consts.len()==1`、第一声明值与类型保留、不同名与跨包同名正例不被误伤。
- [x] F41 **`dyn` 上转（强制转换）在阶段 [4] 已接通**（F4 轮定位，F41/cron-47 修复）：
      `let s: dyn Shape = Sq{ side: 1.0 };` 报 `E-0110 绑定类型不匹配：声明 Shape，实际 Sq`（诊断还把类型打成 `Shape` 而不是 `dyn Shape`），
      而 §4.1 明写 `dyn Trait` 是胖指针、§4.14 给了对象安全判据（`E-0167`）—— 规范要的是"具体类型 → `dyn T`"的隐式上转，
      修前本实现的 `sema::type_compatible` 只有 `(Ty::Dyn(d), Ty::Adt(a)) | (Ty::Dyn(d), Ty::Named(a)) => d == a`（`sema.rs:2290`）这一条**同名**判据，
      没有任何装箱/上转臂。⇒ 与 D-50(c) 是两件事：**偏移表已定，缺的是"造出一个 dyn 值"的入口**，
      不许把 F41 当成"vtable 发射未实现"的重复登记。
      验收：`let s: dyn Shape = Sq{ side: 1.0f32 };` 在 `infy check` exit 0 且 `E-0167` 的对象安全检查照旧生效（负例 = 泛型方法的 trait 仍被拒），
      随后 `infy build` 仍按 D-50(c) 以条款号拒绝发射（= `codegen::tests::a_dyn_type_is_refused_at_build_by_name` 的形状）。
      **cron-47 首轮验收**：真实 impl 上转 check exit 0；泛型方法 trait 仍 `E-0167`；build exit 6，按 D-50(c) 以 `§4.1 / §7.7.7` 拒绝 vtable 发射且无 E 码。偏差 **D-62**；实现提交 `e29f565594c5de31faafd9b40c89e22c20ee3bb6`。
      **cron-47 复核纠正**：parser 保留接收者引用形状与 `SelfTy`；按值 `self`、具名 `Self` 参数、`Self` 返回、无接收者方法均拒绝，`where Self: Sized` 正确豁免。库测试 **628 → 631/0**（`sema` 45→47、`parser` 15→16），release **9/9 PASS**；纠正提交 `bff38144adbfe28726c9b7dbf91ba20d49de36d4`。
- [x] F42 **`impl` 方法体里 `self.field` 恒 `E-0110` ⇒ 方法在源码里不可写**（F4 轮实测）：
      `struct Pt { pub x: u32 }` + `impl Pt { fn get(&self) -> u32 { self.x } }` ⇒ `error[E-0110]: 无法解析字段 'x'`，
      `&self` / `&mut self` / `self` 三种接收者**全中**（`mut self` 另吃 `E-0020 保留字作参数名`）；诊断的 note 还错指到 §4.6"env 字段集合封闭"。
      根因（读码定位，非猜测）：`check_body` 用 `self.ty_from_ast(&p.ty, …)` 直接声明形参（`sema.rs:960-962`），
      接收者类型因此是没替换过的 `Ty::Named("self")` / `Ref{Named("self")}`；`Self`→impl 类型的替换只在
      `register_fn_for_impl` 里做（`sema.rs:796-802`），而 `self.self_ty` 在 `812` 设、`822` 清，`ExprKind::Ident("self")`
      的回退（`sema.rs:1418`）在体检查时已经是 `None` ⇒ `Ty::Invalid`。
      ⇒ 这条挡住的是**一切带字段的 impl**（§14 导览没有 impl 方法体，所以从没走到）。验收：上面那段最小复例 `infy check` exit **0**，
      并补一条 `trait` 版（`impl Shape for Sq { fn area(&self) -> f32 { self.side * self.side } }`，即 §14/§7.7.1 样例里那种写法）成对锁点。
      **cron-48 验收**：检查 impl 体前安装具体 `self_ty` 并在退出时恢复，形参和返回类型统一递归替换 `Self`；解析器补 `mut self`，自由 `self` 明确报 `E-0101`。真实 `infy check`：inherent 四种接收者与 trait impl 均 **exit 0**；未知字段 **E-0110 / exit 2**，自由 `self` **E-0101 / exit 2**。库测试 **631 → 635 passed / 0 failed**（`sema` 47→51），`cargo check --offline --lib -j 1` **0 error / 0 warning**，文档数字门禁 **exit 0**。实现提交 `20da604567880f19dc726f18a28472ede5206d48`；规范语义明确，无新增偏差。
- [x] F43 **除 `infy conformance` 外，每个命令都静默忽略未知开关**（F5 轮定位，F43/cron-49 修复）：
      `infy check --bogus-flag examples/tour` → `check ok — 2 file(s) …` + exit **0**（同一条命令不带这个开关时输出逐字相同）。
      对照面 = `conformance_cmd`（`cli.rs` 里唯一显式拒绝未知 `-` 开头 token 的命令，实测会报"未知开关"并 exit 1）。
      危害不是"多了个没用开关"：`--arg`/`--feature` 这类**规范列了但本实现没有消费者**的开关（F19）从 `check`/`build` 进来时
      与打错的开关不可区分 ⇒ 使用者以为构建参数生效了。验收：`infy check --bogus-flag examples/tour` 与
      `infy build --strict-no-such examples/tour` 各 exit **1** 且错误串指名那个开关；已认得的开关逐条不受影响
      （`--strict`/`--deadlock`/`--lenient`/`--target`/`--diag-json`/`--verify-reproducible`/`--reproducible`/`-O0..-O3`/`-Oz`/`--profile`）。
      **cron-49 验收**：共享入口按命令白名单拒绝未知/跨命令开关、缺值与 `--target=x`，全部 exit 1 且点名 token；`conformance` 保留 D-48(f) 独立拒绝。release **23/23 PASS**，已知选项 15 条不受影响；两处变异均证红并复原。库测试 **635 → 638 passed / 0 failed**（`cli` 57→60），check **0 warning**。偏差 **D-63**；实现提交 `7f49ae3f8095717f6955e45e8c7e3ed8e6b84c45`。**边界**：优化档 token 只证明解析接受，不证明其语义已实现；`--arg`/`--feature` 仍按 F19 显式拒绝。
- [x] F44 **`infy fmt` 不带 `-w` 就原地改写文件**（F5 轮实测；`-w` 在 §13.4 是"写回"那一档）：
      复跑 = 复制一个 `.infy` 到 `target/scratch/` → `infy fmt <file>`（不给 `-w`、不给 `--check`）→ `cmp` 与副本。
      实测 `1 file(s) formatted` + exit 0，而**字节变了**：`fn main() { }` → `fn main() {}`，且 `#![infy_version]` 与 `package`
      之间的空行被折叠（§9.5 第 6 条）。根因：`fmt_cmd` 只按 `check_only` 分流，写文件那一支从不看 `in_place`
      （`opts.in_place = in_place` 设进了 `FmtOptions`，但 `format_file` 不读它）。
      验收：`infy fmt <file>` 不写盘（把规范字节打到 stdout，或明确报"要写请加 `-w`"并 exit 1，二选一，选定后写 `docs/spec-deviations.md`）；
      成对锁点 = 不带 `-w` 之后 `cmp` 原文件不变 + 带 `-w` 才变。
      **cron-50 验收**：裸 fmt 对唯一文件把规范 UTF-8 字节写 stdout，不混摘要、诊断走 stderr且零写盘；多文件默认 exit 1 且零写盘；只有 `-w` 写盘，`--check` 只检查且非规范 exit 2。release **7/7 PASS**，两处变异各 exit 101 并复原后 control exit 0；库测试 **638 → 640 passed / 0 failed**（`cli` 60→62），check **0 warning**。偏差 **D-64**；实现提交 `416b7ab`。F45 与 F72 仍未修。
- [x] F45 **§9.5 第 11 条"`.infy` 之外的文件不处理"与第 14 条 `.infyfmt` 从 CLI 不可达**（F5 轮定位；与 F44 同一支代码）：
      `fmt::check_file` 是实现了这两条的入口（`FmtStatus::NotInfy` / `Excluded` 两臂，`fmt.rs:4735` 起），
      但 `grep -rn "check_file" src/*.rs \| grep -v ^src/fmt.rs` = **0 个调用点** ⇒ 只有 `fmt.rs` 自己的测试走得到；
      `cli::fmt_cmd` 直接调 `format_file`，所以实测 `infy fmt --check target/scratch/f5-probe.txt`（内容是 `hello`）
      报的是 **2 条 `E-0053` 语法错误** + exit 2，而不是"不处理"。`InfyfmtConfig::parse`（§9.5 第 14 条的 `exclude`/`max_width`
      两个键）同样在 `src/` 里**零调用点** ⇒ `.infyfmt` 里写的 `exclude` 与 `max_width` 对 `infy fmt` 一行也不生效。
      验收：非 `.infy` 的显式路径被跳过并打印一条 `N-`（不产诊断、不改写）；`.infyfmt` 的 `exclude` 命中时打 `excluded`、
      `max_width` 与 `--max-width` 的优先级定死并写进偏差；`check_file`/`InfyfmtConfig` 两条臂接进 `fmt_cmd`（或删除并登记不可达）。
      **cron-51 验收**：逐文件取最近 `.infyfmt`，排除 glob 相对配置目录；显式 `--max-width` > 配置 `max_width` > 默认 100。非 `.infy` 与排除项只打 stderr `N-`，不读源码、不解析、不写盘，且不参与 stdout 多文件守卫；`--check` 实际调用 `check_file`。配置先统一加载，非法配置/CLI 宽度在写盘前 exit 1。release **18/18 PASS**，三处变异各 exit 101 并复原后 control exit 0；库测试 **640 → 644 passed / 0 failed**（`fmt` 41→43、`cli` 62→64），check **3 warnings（既有 `dump_of` 与两条 snake_case 测试名，非本轮新增）**。偏差 **D-65**；实现与文档同笔交付。F46 与 F72 仍未修。
- [x] F46 **`logs/*.log` 的中文以 ANSI(GBK) 落盘，跨工具读审计日志 = 乱码**（F6 轮实测）：
      `Add-Content` 在 Windows PowerShell 5.1 下缺省编码是 `Default`（ANSI），而三个既有脚本（`cleanup.ps1`、
      `push-branch.ps1`、`untrack-artifacts.ps1`）的 `Log` 函数都没写 `-Encoding` ⇒ 实测 `file logs/push-branch.log`
      = `ISO-8859 text`，中文行在 bash / GitHub Actions / 任何 UTF-8 审阅器里全是乱码（`file logs/*.log` 三份同结论）。
      第 0 条要求"动作与结果追加写 `logs/【脚本名】.log`"，写进去却读不出，等于审计面半截 —— 无人值守的判据是这份文件，
      不是终端字形。**本轮新脚本 `canonicalize-tour.ps1` 已用 `-Encoding utf8`**（实测新行 UTF-8 可读，旧行保持原样没动）。
      验收：三份既有脚本的 `Log` 都加 `-Encoding utf8`，并在 `scripts/README.md` 的 5.1 坑清单里补第三条
      （与"必须带 BOM"同族）；成对锁点 = `conformance::tests` 里那条"每个 `.ps1` 的 log 必须在 `logs/`"的测试
      扩成**同时**要求 `Add-Content` 带 `-Encoding utf8`（负对照：去掉一个就红）。
      **cron-52 验收**：三份 `Log` 均显式 `-Encoding utf8`；既有仓库卫生测试逐行检查真实 `Add-Content` 调用并跳过注释。`f46-log-encoding-e2e.py --apply` **3/3 PASS**，按追加前偏移只严格解码新后缀并确认旧前缀不变；`f46-mutation-probe.py --apply` 在 `target/scratch` 隔离副本逐项移除参数，三处均 **exit 101 / 1 failed**，按字节恢复后两次 control **1 passed / 0 failed**。库测试 **644 → 644 passed / 0 failed**（扩展现有测试，不增测试数），check **0 warning**。实现提交 **`9b6036d`**；F72 仍未修。
- [x] F47 **§4.7.5 六项 `unsafe` 门禁逐条定状态，并实现 `E-1031`**（F7 登记，cron-53 交付）：
      §4.7.5 给了一张**封闭列表**（裸指针解引用 `E-1030` / 调 A 轨 `E-0721` / 读写 `static mut` `E-1031` /
      `unsafe trait`·`unsafe fn` `E-1032` / `union` 非活跃变体 `E-1033` / `transmute` `E-1034`）。
      F7 时实测：`infy check` 对一个 `static mut COUNTER: u32` 在链体里自增的 module 打 **0 error / 0 warning / exit 0**
      （夹具 = `target/scratch/f7/mod`，单链、无人 start ⇒ F7 的 `E-0121` 正确地沉默，`E-1031` 也正确地缺席 = 谁都没管）。
      取证：`grep -rn "E-1031" src/` 只有 `codes.rs` 的表项与 `borrow.rs` 的注释，`check_statics` 是空臂
      （`let _ = name;`）—— 而 `borrow.rs` 的模块文档第 17 行把 `E-1031` 与 `E-1001…E-0121` 并列写成"已实现的判据集"，
      这是**假声称**（F7 轮已把该行改成"Not implemented"并指名本条）。同族取证（`grep -rn '"E-xxxx"' src/*.rs`
      去掉 `codes.rs` 的表项后计数）：六项里 `E-1030` 3 处、`E-0721` 2 处**在发**，
      F7 时 **`E-1031`/`E-1032`/`E-1033`/`E-1034` 四项 0 处**；cron-53 已补 `E-1031`，当前缺的是后三项，不是全表。
      验收：(1) 六项逐条定"实现 / 显式未实现并登记"，不许留空臂注释；(2) 至少落 `E-1031` 一条（读写 `static mut`
      不在 `unsafe` 块内 ⇒ 报，`unsafe` 块内的写要能穿过 `StmtKind::Unsafe` 的 `in_unsafe` 状态）；
      (3) 成对断言 + 一条 §12 外部用例；(4) 与 §9.6 的 `[lints]`、`diagnostic_level` 关系一并核。
      注意别把它并进 `E-0121`：`E-0121` 管"多焦点写同一绑定"（竞争），`E-1031` 管"未经 `unsafe` 触碰全局可变"
      （责任声明），规范给的是两个格子。
      **cron-53 验收**：`E-1030`/`E-0721`/`E-1031` 已实现；`E-1032`/`E-1033`/`E-1034` 显式未实现。`E-1031` 覆盖全局读、写、借用、显式 move、static 初值与复杂 place 索引读；局部遮蔽不误报，unsafe 内放行且退出恢复，并与 `E-0121` 独立。sema 的真实 `StmtKind::Unsafe` 已保存/恢复 `in_unsafe`。release **7/7 PASS**，`[lints] E-1031="allow"` 仍报 `E-0093 + E-1031`，lenient 仍报 `E-1031`；五处变异各 **exit 101 / 指定测试 FAILED**，复原后 control **exit 0**。库测试 **644 → 654 passed / 0 failed**（`borrow` 23→31、`sema` 51→53），收尾 check **exit 0（缓存无输出）**、全量测试编译仍输出 **3 条既有 warning**；§12 新增 0008/0009，0006 原期望不变，conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。实现提交 **`008e548`**；F72 仍未修。

- [x] F48 **修复 `g_host_mu` 非递归导致的 host↔INFY 同线程重入死锁**（F8 轮定位，cron-54 实现，推送待补）：
      `infy_host_call_event` 把 `g_host_mu` 持在**被调回调的整个期间**（`infy_rt.c:2810` 的
      `infy_mtx_lock` → `g_host.call_native_event(…)` → `infy_mtx_unlock`），而 `infy_mtx_lock` 就是
      `AcquireSRWLockExclusive`（`infy_rt_internal.h:61`，非递归、同线程重入即死锁）。§11.1 的"host 回调再调回
      INFY、INFY 再调 host"要到第 9 层才判 `R-0902` ⇒ 第 2 层就先挂在锁上。**实测证据（不是推理）**：F8 的变异探针
      M2 只去掉解锁、保留计数回滚，rt harness 就在下一次 `infy_host_call_event` 处**挂死 60 s 被脚本杀掉**
      （`logs/f8-mutation-probe.log`），而 harness 里唯一能打出 `R-0902` 的用例 `e_call_deep` 靠
      `infy_test_set_host_nesting(8)` **伪造**深度 —— 现有测试从来没有真的嵌套过两层 host 调用。
      后果分两面：① 规范 §11.1 的这条上限在真实程序里是**空条款**（症状从"假报 R-0902"变成"进程挂起"，比报码更坏）；
      ② `infy conformance` 无法为它写出可过的用例，只能写 Blocked。
      验收（择一并写进 `docs/spec-deviations.md`，别同时做两套）：(a) 记 owner 线程 id + 重入层数，
      同线程重入时只加层数不取锁（`R-0902` 的判定本来就早于取锁，所以语义不变）；(b) 把回调移出锁外，
      用"每次调用一个事件锁"换成"只在读 `g_host` 时取锁"。**先量再改**：用 `pthread_mutex_t` 的
      `PTHREAD_MUTEX_RECURSIVE` 在 Windows 这条路不存在，别照抄。成对断言 = 第 2 层嵌套调用返回成功、
      第 9 层报 `R-0902`，两条都要在**真嵌套**的 host 回调里跑，不许再用 setter 伪造深度。

      **cron-54 验收**：选方案 (a)，每线程 TLS 锁深度作为 owner 标记；同线程重入只加逻辑层数，其他线程仍等待同一把平台锁。nesting/lock depth 均入 TLS，`InfyTry` 保存快照，正常返回与 `longjmp` 回滚都只在最外层解锁一次。删除 `infy_test_set_host_nesting`，真回调第 2 层返回 18009（峰值 2）、第 9 层报 `R-0902`（峰值 8）；panic 后两计数归 0，跨线程回调无重叠。rt **32387 → 32398 assertions / 0 failures**，IFBC **180/180 ×2** + `cmp` 相同。四处变异分别以重入超时、深度 7 断言红、跨线程重叠断言红、panic 回滚断言红被抓住，control exit 0 且生产源 SHA-256 不变。库测试 **654/0**、check **exit 0（缓存无输出）**、测试编译 **3 条既有 warning**、release exit 0；tour 七连全 0，C11 **12512**、产物 **205001**（镜像 203850）、build-id 与节点表未变；conformance **85 = 79/0/6，exit 1**。裁定 = 偏差 **D-66**；F72 仍未修。实现提交 `1e6962a`；17:30 唯一一次推送调用两次 HTTPS 传输均失败，独立 `gh api` 确认远端仍为 `936464a`、欠账 1，下一班先补推。
- [x] F49 **derive 生成节点使用可区分身份，`Program::ty_of` 不再碰撞**（F9 登记，cron-55 交付）：
      `derive` 的每个构造助手都收同一个 `span`（`check_and_generate`/`gen_*` 里 `let span = agg.span`，
      而 `Agg::from_item` 存的是 `item.span`，`derive.rs:691`），于是生成的 `return 2;` 与生成的 `"a"`
      **共用一个 `(file, start, end)`**；`sema` 的 `ty_of` 正是按这个三元组存（`sema.rs:309`），
      `codegen` 的字面量取型又回头读它（`codegen.rs` 的 `literal()`：`self.prog.ty(e.span)`）⇒
      两条不同字面量只有一个能占住那个键，谁后访问谁赢。
      **实测证据（不是推理）**：F9 轮把 `lit_u` 改成产 `ExprKind::Ident` 做负对照时，
      `prog.ty(派生整数字面量的 span)` 返回的是 `Some(Str)` —— 那个键被同 span 的**字符串**表项占了。
      F9 时锁点 `sema::tests::a_derived_body_reaches_stage_4_on_one_shared_span` 钉住了"两节点一键"这一事实；F49 已替换为成对类型读回锁点。
      后果面：F35（derive 的体调不存在的 std 符号）解决之后，派生体的**取型**会先撞上这一条；
      阶段 [4] 今天确实在派生体上跑（`E-0101` 就是从那儿来的），但读回方 `codegen::literal()` 在阶段 [8]，
      而 F35 让任何带 derive 的 module 在 [4] 就有阻断项、§7.1 因此中止后续阶段；F49 已按完整 Span 修复类型键与 codegen 函数体配对，F35 的端到端阻断仍保留未修。
      验收：生成节点带**可区分**的 span（方案要么合成源区间 + 显式"生成"标记，要么给派生体单独一张
      类型表），成对断言 = 同一 `#[derive(HasField)]` 里 `field_count` 的整型字面量与 `field_name` 的
      字符串字面量各自能从 `ty_of` 读回**自己**的类型。

      **cron-55 验收**：`Span` 保留 `file/start/end` 诊断坐标并新增 `generation`；源码为 0，derive 展开按文件序集中分配稳定非零身份，`Program::ty_of` 与阶段 [8] 函数体配对均使用完整 Span。同一 HasField 派生体的整型/字符串字面量坐标相同但身份不同，分别读回 `IntLit`/`Str`；十种 derive 跨文件身份唯一且确定；codegen 对同坐标不同身份的两个 impl 方法配对各自函数体。release 展开两次各 423 字节且相同；三处变异均 exit 101 / 指定测试 FAILED，复原后两条 control exit 0。库测试 **654 → 656 passed / 0 failed**（`derive` 58→59、`codegen` 38→39、`sema` 53 不变），check exit 0 / 3 条既有 warning；tour 七连全 0，rt **32398/0**，IFBC **180/180 ×2**；conformance **85 = 79/0/6，exit 1**。F35 边界 check/build 仍 exit 2，端到端未解除；F72 未修。裁定 = **D-67**；实现提交 **`bc80fa52b31c80810bd488a2025831be8639510a`**。
- [x] F50 **`infy init <path>` 在请求的位置创建模块，并原样保留 module path**（F9 登记，cron-56 交付）：
      `./target/release/infy.exe init target/scratch/f9/disc3` 打出 `created disc3 (module path target/scratch/f9/disc3)`，
      而 `find target/scratch/f9/disc3` 报 `No such file or directory`，实际落在**仓库根**的 `disc3/`
      （`disc3/MODULE.infy.toml` + `disc3/cmd/disc3/main.infy`）；清单里 `path = "target/scratch/f9/disc3"`
      记的是调用者给的字符串，与磁盘位置不符。
      后果 = 在共享工作树里跑一次 init 就往仓库根长一个未跟踪目录（本轮由
      `scripts/remove-dir-strays.ps1` 先干跑再 `-Apply` 清掉，`logs/remove-dir-strays.log` 有文件清单）。
      验收：`infy init <path>` 的创建位置必须与它自己打印的 module path 一致；
      成对断言 = 在临时父目录下 init 一个子目录 ⇒ 仓库根零新增、`<父>/<子>/MODULE.infy.toml` 存在，
      且清单里的 `path` 与真实位置逐字相同。§13.4 未给 `init` 的路径语义 ⇒ 裁定写进 `docs/spec-deviations.md`。

- [x] F51 **宽于 `u128` 的显式枚举判别式被 parser 静默降级成"无显式判别式"，`check` 与 `build` 全程 0 诊断**
      （F9 轮实测；**F10/F51 轮（2026-10-17）已修，交付提交 `50c87b4`**）：
      `parser::variant()` 只把 `i.value: Option<u128>` 存进 `Variant::disc`（字面量本体被丢），
      而 `value: None` 正是词法器"放不下 `u128`"的表示（`token.rs:160`）⇒ `A = 2^128` 与"没写 `= …`"
      在 AST 里**同一个形状**。代码注释说"`value: None` 交给 sema 判范围"，但表达式已经从结构体里丢了，
      sema 拿不到任何字面量 ⇒ 那条移交落空。
      **实测**：`target/scratch/f9/disc5` 的 `enum Wide { A = 340282366920938463463374607431768211456, B, C }`
      ⇒ `infy check` **0 error / exit 0**，`infy build` 也 **exit 0**（阶段 [7] 只见 `disc = None`，
      于是 `A = 0, B = 1, C = 2` 静默成立）。同文件里 `enum Fits { A = 2^64, B }` 也 **exit 0** —— 那条是
      **F10** 的 `u128 as u64` 回绕（`2^64 as u64 == 0`），两条同族但根因不同层。
      验收：`A = 2^128` 报 `E-0042`（§2.8 的字面量范围），成对断言 = `A = 2^64` 也报 `E-0042` 而不是回绕成 0
      （后半正是 F10 的验收，动手时两条一起做、按层分配提交）。
      **F10/F51 轮（2026-10-17）已修**：形状合并是根因，所以修在形状上而不是判据上 —— `ast::Variant::disc`
      从 `Option<u128>` 改成 `Option<ast::Discriminant>`（`{ lit: token::IntLit, span: Span }`，保存**写下来的
      字面量本身**），"有没有写"从此只由 `disc.is_some()` 回答，`lit.value` 的 `None` 只表示"放不下 `u128`"；
      读取口只有一个 `Discriminant::value()`，`sema`/`derive`/`fmt` 三处共用（F9 那条经验的反方向：
      **同一形状表示两个构造 ⇒ 判据同样必漂**，而且这次漂在唯一读取口上，谁都没有诊断可打）。
      实测 `enum Wide { A = 2^128, B, C }` ⇒ `infy check` 与 `infy build` 都 **exit 2**、渲染 = `:5:17`
      「字面量超出 i128：340282366920938463463374607431768211456」且 caret 宽 **39** 列 = 数字本身（修前两条命令
      全 exit 0）。**格式化面同一族**：修前那支 ` = …` 会被整段删掉（`fmt` 只认 `Some(u128)`）⇒ 现在没值就打
      写下来的形态，有值照旧打十进制规范形；锁点 = `fmt::tests::a_discriminant_wider_than_u128_is_reprinted_not_dropped`
      + corpus 新增 `enum-disc` 行（同过 §9.5 规则 12 幂等与规则 13 指纹）。AST 侧锁点 =
      `parser::tests::a_discriminant_wider_than_u128_is_still_recorded_as_written`（`is_some()` 而 `value() == None`
      且 `Span.start` 逐字节对上字面量起点）。变异探针 **M2**（把 `variant()` 换回 `i.value.map(..)`，即复刻本条的
      形状合并）实测让 **`parser`/`fmt`/`sema`/`cli` 四层同时红**，已复原。裁定 = 偏差 **D-52(a)(d)**；
      `derive` 那层的 `as u32` 保持不变，理由是可达性而不是等价（F35 仍挡着所有 derive）⇒ D-52(e) 加了措辞红线。

      **cron-56 验收**：相对路径按 CWD、绝对路径直接解析，完整参数同时是创建目标与 `[module].path`；清单复用 TOML basic-string 编码器，Windows 反斜杠原样往返。临时父目录 init `parent/child` 后只出现 `parent`，真实 `<父>/<子>/MODULE.infy.toml` 与 `cmd/child/main.infy` 均存在，仓库根零新增，打印位置与清单 `path = "parent/child"` 一致；重复 init exit 4 且两文件字节不变，嵌套 check/build 均 0；Windows 绝对路径打印/TOML/check 均通过；缺参、空串、`.`、`..` 均 exit 1 且零新增，`std/example` exit 2 且零新增。库测试 **656 → 659 passed / 0 failed**（`cli` 64→67），check exit 0 / 3 条既有 warning；release build exit 0，e2e **12/12 PASS**；两处变异均 exit 101 / 指定测试 FAILED，按字节 + SHA-256 + CRLF 复原后两条 control exit 0。tour 七连全 0，C11 **12512**、产物 **205001**；C 四链全 0，rt **32398/0**，IFBC **180/180 ×2**；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。裁定 = **D-68**；实现提交 **`d9a80b073a93eb5ba01e0aa07be6e6c8b73dd5a3`**。
- [x] F52 **声明类型在阶段 [4] 只解析一次，const 前置登记后定点求值**（F11 轮登记，cron-57 交付）：
      `sema.rs:607`（注册通道，产出的 `Ty` 进 `prog.structs` 并被阶段 [7] 的布局器消费）与 `sema.rs:923`
      （`check_item` 的字段校验）对同一份 `f.ty` 各调一次 `ty_from_ast`。两遍的代价有实测形状：
      `struct S { pub a: [u32; 1 / 0] }` 打 **2 条 `E-0062`**（同一坐标同一码），而 F11 刚加上长度诊断时
      同一坐标也打了 2 条 `E-0131` —— 本轮是靠"按 `Span` 只上报一次 + 把该 `Type` 登记成已解释"压住的
      （`Checker::unresolved_ty_spans`），**没有修根因**，所以任何在 `ty_from_ast` 里发诊断的新代码都必须
      自带去重，否则立刻翻倍（M3 变异实测：撤掉去重 ⇒ 2 条测试红）。
      第二条同族：`prog.consts` 随 item 顺序 push，于是 `struct S { pub a: [u32; N] }` 写在
      `const N: u32 = 4;` **之前**时读不到值。修前实证 = `target/scratch/f11/before-c10`：`infy check`
      **exit 0** 而 `infy build` 发出 `uint32_t a[0]` + `sizeof(…) == 0u`；修后（F11 轮）该形状 **exit 2、
      1 条 `E-0131`** ⇒ 从"静默错布局"变成"显式拒绝"，但 §2.12 明写"`const`/`static` 读取"属合法常量化构造，
      **声明顺序不该决定能否求值**，所以本条不许被当成已解决。
      验收：① 字段类型只解析一遍（把 `check_item` 的字段循环并进注册通道，或让后者复用 `prog.structs` 里
      已算好的 `Ty`），并**撤掉**本轮的 `unresolved_ty_spans` 去重 —— 撤得掉才算根因修了，同时
      `[u32; 1 / 0]` 的 `E-0062` 应变成 1 条；② 常量前置 pass 或定点迭代，使 `target/scratch/f11/c10_order`
      那份源码 `check` **exit 0** 且发出的 C 是 `uint32_t a[4]`（本轮把该形状同时用作正反例语料）；
      两条各自成对测试。

      **cron-57 验收**：字段、函数签名与 impl 自身类型在注册阶段解析一次，检查阶段复用；撤掉 `unresolved_ty_spans`，`[u32; 1 / 0]` 恰一条 `E-0062`。const 全部前置登记后定点求值，`struct S { pub a: [u32; N] } const N: u32 = 4;` 与链式 const 的 release check/build 均 0，生成 `uint32_t a[4]`/`a[6]` 且布局断言一致；未知长度/除零各一条根因诊断，const 环显式 `E-0060`。常量值和类型共用 package 限定查找，qualified path 后缀唯一；impl Event 先注册。库测试 **659 → 664 passed / 0 failed**（`sema` 53→57、`codegen` 39→40），check exit 0 / 3 条既有 warning；release build exit 0，e2e **6/6 PASS**；十一处变异均 exit 101 / 指定测试 FAILED，按字节 + SHA-256 + CRLF 复原后七条 control exit 0。tour 七连全 0，C11 **12512**、产物 **205001**；C 四链全 0，rt **32398/0**，IFBC **180/180 ×2**；conformance **85 = 79 Pass / 0 Fail / 6 Blocked，exit 1**。裁定 = **D-69**；实现提交 **`b149b21fc3cbc00f5dd96f4acc2439b358599b23`**。
- [x] F53 **连携语句写在 `chain` 顶层把前端打成非终止（`infy check` 与 `infy fmt --check` 双双挂死）**（F12 轮的临时探针撞出来，探针已删；根因与定死见偏差 **D-54**）：
      `parser.rs` 的链体循环 `while !at(RBrace) && !at_end()` 只写 `if let Some(s) = self.stmt() { … }` ——
      **没有前进守卫**。`goto` / `start` / `start_flag` 是 §8.1 的**连携语句**，`stmt()` 没有这三条臂，
      落到表达式那支也起始不了 ⇒ 返回 `None` 且**不消费记号** ⇒ 每圈攒一条诊断、`pos` 不动，诊断 Vec
      翻倍到 **33 GB** 把进程打死。**修前实测**：九个最小形状（`chain C { goto(+0); }`、`goto(1)`、
      `goto("x")`、`start(chain = C, node = 0)`、`start_flag;` 及它们的越界/多节点变体）对
      `infy check` 与 `infy fmt --check` **全部 rc=124（超时）**；同一条 `goto` 写在 `fn` 体里只是
      `E-0053`（exit 2、不挂）—— 因为 `block()` 与 `linkage_block()` 都有那个守卫，**只有 `chain` 这一处漏了**。
      这也解释了为什么既有测试一条都不红：规范的连携形状（`宿主语句; { goto(…) }`）走的是有守卫的那条路。
      **规范早就给了码**：§8.1 分类表 + §9.6 的 `E-0300`「连携语句独立出现（UB-011）」，note 的样例正是
      `goto("x");` 写在 chain 顶层，而 `src/codes.rs:768` 有这一条却**零发射点**（§9.5 的 UB-011 同）。
      **F53 轮（2026-10-18）落地 = 提交 `13fba7b`**，两处一起：① 命中这三个关键字时发 **`E-0300`**
      （标题逐字取码表，help 用「包进宿主语句的 `{ … }` 连携块」），并用 `linkage_stmt()` 把**整条构造消费掉**
      —— 只 `bump()` 一格会把 `(+0)` 留在流里级联一串 `E-0053`（F36/F37 那一族"一个错爆 N 条"）；
      ② 补一条与 `linkage_block` 同形的**通用**前进守卫（`syntax_err` + `synchronize()`，仍不动再 `bump()`），
      兜住任何无法起始语句的记号 —— 这一层不是为 `goto` 服务的。
      **锁定点**（`parser::tests` 三条）：`a_linkage_statement_at_chain_top_level_is_e0300_and_terminates`
      （三个关键字各一份）、`junk_at_chain_top_level_reports_once_and_advances`（语料 = 一个裸 `)`）、
      `a_goto_mounted_on_a_host_statement_is_not_e0300`（合法形状**不许**被新诊断波及 —— 防的是把修复做成
      "一律拒绝"）。**验收本体 = 同一份语料修前/修后对照**（`target/scratch/f12/g_*|v_*|w_*|p2_goto`）：
      修前九个 **rc=124** ⇒ 修后九个 **rc=2**，其中八个打 `E-0300`（`p2_goto` 先撞语料自己的 `E-0101`）；
      两个 `fn` 体对照 `x_fnbody|x_blocktail` 仍 `E-0053` / exit 2 ⇒ 证明改的是链体那一处。记 **P37**。
      数字：`cargo test --offline --lib` **570 passed / 0 failed**（`parser` 11→**14**）、
      `cargo check --offline --lib` 0 error / 0 warning、tour 六条 + `artifact info --nodes` 全 exit 0、
      四条 C 链全绿（rt **32353/0**、两条 IFBC 各 **180/180** + `cmp` 无差异、两份 `-c` 各 stderr **0 字节**）
      —— F53 本身**没动 C**，本轮 C 侧的全部改动来自 F12 那一格。
      **红线**：不许说"链体顶层的连携语句语义已完整" —— `resume` 那一半仍漏（**F54**）；也不许把这条说成
      "测试驱动发现的红灯" —— 修前它一条测试都不红，是探针把进程打死后回推出来的。
      **仍在的同类风险（本轮没收，留给下一轮顺手收）**：全仓 `while !at(…) && !at_end()` 形状的循环还有
      多少处没有前进守卫，本轮只按语料命中面数了链体这一处，未做全量清点。

- [x] F54 **`resume` 在 §8.1 属于连携语句，却被 `stmt()` 当普通语句 ⇒ `chain C { resume(); }` 静默通过**（2026-11-29，cron-58 完成）：
      裁定取 §8.1 连携分类：`resume` 只能出现在宿主语句的 `{ … }` 连携块中；§8.2 对
      `stop` 明写的普通语句例外不类推到 `resume`（偏差 **D-70**）。实现删除普通
      `StmtKind::Resume` 及其全部消费方，chain 顶层由 `linkage_stmt()` 消费整条构造后报
      `E-0300`；合法块接受 `resume` 与 `resume()`，空括号不再落成第二条普通表达式。
      **成对验收**：`bad_chain` release exit **2** 且恰一条 `E-0300`；`good_linkage`
      check/build 均 **exit 0**，生成 C11 **2395 字节** / 产物 **202479 字节**；普通函数体
      `bad_fn` exit **2**，走既有通用语法拒绝。全库 **664 → 665 passed / 0 failed**
      （`parser` 16 → **17**），check exit 0；tour 七连全 0，conformance **85 = 79/0/6，
      exit 1**。实现提交 **`25c9683b4d4cffe0e539978580f4821a06cf85ef`**。

- [x] F55 **以 `return v;` 收尾、没有尾表达式的函数体不再误报 `E-0053 · 缺少返回值`**（2026-11-29，cron-59 完成；实现提交 **`cfcd41da813c8f21390bfbd93724e44553935193`**）：
      `sema.rs` 的函数体检查只看 `Block::tail`，`None` 那一支无条件报 `E-0053`，于是
      `fn g() -> i64 { return 5; }` 被拒 —— 而诊断自己的 `note` 写着"函数体没有尾表达式**也没有 return**"，
      与现场矛盾（实测 `infy check target/scratch/f13/m1` = exit **2**；用 `target/scratch/f11/infy-old.exe`
      复跑同一份语料得同一结论 ⇒ **早于 F13 那批改动**，不是回归）。§1.1 的 P5 禁的是"隐式 return"，
      不是"必须有尾表达式"，`return v;` 是显式写法（§3.5 的 statement 集合里有 `return`）。
      后果面：F13 的返回站点范围检查（D-55(d)）只能测 `fn g() -> u8 { return 300; }` 的 `E-0042` 那一半，
      "合法负值经 `return` 返回"这条正例今天无法 `check ok`。
      验收：`return v;` 收尾（含分支里每条路径都 return）的函数体不再报 `E-0053`，成对锁点 =
      `fn g() -> i64 { return -128; }` 干净 / `fn g() -> i64 { }` 仍 `E-0053`；改动面 =
      体尾判据要引入"该路径是否已发散"（`Ty::Never` 已有），别把 `if` 缺一支也放过去。
      实测 **672 passed / 0 failed**（`sema` +6、`codegen` +1），release e2e **14/14**、9 处变异证红且 control 全绿；缺 else、guard、fallthrough、空体与 break 均仍被拒绝。实现提交 **`cfcd41da813c8f21390bfbd93724e44553935193`**。

- [x] F56 **`const`/`static` 初值不做类型检查，构造器实参与模式字面量不在 D-55(d) 的上下文清单里**（F13 轮量到，未改）：
      ① `const K: u8 = 1i32;` 实测 `infy check` **exit 0** 且 `infy build` **exit 0** —— 初值走 §2.12 的
      `const_eval`，从不经过 `check_expr`，所以标注类型与初值类型之间**没有任何判据**（F13 只把字面量
      幅度那一半补上了，见 D-55(d) 末段）。② `fn f() -> Option<u8> { Some(300) }` 实测 `check` **exit 0** /
      `build` **exit 6**（`codegen: 字面量 300 放不进 UINT8_C`）：`Some`/`Ok` 的实参类型被当作容器的
      参数类型往上算，上下文（返回类型 `Option<u8>`）在字面量被检查时还没进来。③ `match (x) { 300 => … }`
      （`x: u8`）同形：模式侧字面量不参与范围检查，`check` **exit 0** / `build` **exit 6**。
      ④ §2.8 的加宽特例对**无后缀**那一档仍未接：`fn g() -> i64 { -9223372036854775808 }` 实测
      `E-0042`（字面量自身的十进制上限判据先响，一元负号在这里不可见）—— 带后缀的 `-9223372036854775808i64`
      同理。验收：①要么把 `const`/`static` 初值接进 `check_expr`（**先量前向引用**：706 行那段注释说明
      初值可能引用尚未登记的 `const`，直接接会爆一串假 `E-0101`），要么显式记录"初值只按 §2.12 求值，
      类型匹配由产物侧承担"；②③给构造器实参与模式补上下文（要先把期望类型往下传，与 F13 的
      `check_int_in_ctx` 同一族）；④把 §2.8 的加宽特例从"字面量自己的判据"挪到"上下文已知之后"。
      实测 **678 passed / 0 failed**（`sema` +4、`codegen` +2），release e2e **23/23**、5 处变异证红且 5 条 control 全绿；前向 const/static 不产生假 `E-0101`，错误初值仍为 `E-0110`。实现提交 **`4131eb4243107b7cdca9a4afdce3ad836e1228d8`**。

- [x] F57 **宽度小于 64 的移位已有宽度特定 codegen 入口**（F13 轮顺手量到，未改）：`fn m(x: u8) -> u8 { x << 40 }`
      实测 `infy check` **exit 0**（§4.12 明写"移位量 ≥ 类型宽度 → 运行时 `R-0007`"，所以这不是范围错误，
      F13 特意把 `<<`/`>>` 两侧排除出上下文检查，见 D-55(d)）而 `infy build` **exit 6**，消息自己点名
      `infy_rt.h` 只提供 `infy_shl_u64`/`infy_shr_u64`/`infy_shr_i64`。验收：要么给 8/16/32 位宽度补
      带 `R-0007` 检查的入口（C 侧改动 ⇒ **产物字节必动**，见经验库 infy-v2-toolchain-state 第 8 条），
      要么在 `docs/spec-deviations.md` 记明"移位只对 64 位宽度可发射"并让 `check` 阶段就拒绝而不是
      留到 [8]。
      实测 **680 passed / 0 failed**（`codegen` +2），release e2e **19/19**（17 个窄位/64 位正例与 2 个不支持类型负例）、3 处变异全部证红且 control 全绿；8/16/32 位均发射真实 C 类型与 `infy_shl_uN`/`infy_shr_uN`/`infy_shr_iN`，移位量达到宽度时运行时 `R-0007`。C 四链 rt **32426/0**、IFBC **180/180 ×2**、cmp 相同；tour 产物 **205951**（宿主镜像 204800 + blob 1087 + trailer 64），build-id 未变。实现提交 **`fcd318b372d5fe6764263942e398d454f534ee11`**。

- [x] F58 **`capabilities/IFBC-CAP-py-3.13.toml` 是一份改了标题的 3.14 表 ⇒ 真 3.13 主机上 `x[i]`、`with`、`assert` 全部假红 `E-0712`**（阶段 G 调研实测出的最重一条，本轮独立复核）：
      **两份证据**：① 本机 diff 两张表 —— 3.13 表**数值 opcode 行数 = 0**（3.14 表 = 154），且 3.13 表里出现
      `BUILD_TEMPLATE`、`ANNOTATIONS_PLACEHOLDER`、`LOAD_FAST_BORROW`、`LOAD_SMALL_INT` 这四个 3.14 才有的名字；
      ② 直接取上游 `https://raw.githubusercontent.com/python/cpython/3.13/Include/opcode_ids.h` 核对 ——
      3.13 **有** `BINARY_SUBSCR`、`RETURN_CONST`、`BUILD_CONST_KEY_MAP`、`LOAD_ASSERTION_ERROR`、`BEFORE_WITH`、
      `LOAD_METHOD`，而当前 3.13 表**一个都没有**。
      后果方向要写清：这不是"漏放行了不安全代码"，而是**规范 §7.7.2 的假红**（把合法 Python 判成不支持），
      与 P3 的方向相反、比漏检更难被发现（用户只会以为 INFY 不支持下标语法）。
      文件自己的头注释已经承认根因："CPython 3.13 is NOT installed here… deliberately has NO numbered (0xNN) rows"
      ⇒ 名字集合是从 3.14 探到的，版本号是手写的。
      验收：① 3.13 表按 3.13 的名字集与数值重建（数值只能来自 3.13 自己，缺解释器就**拒生成**，不许用邻居版本顶）；
      ② 新增一条**每代必有名**清单（3.13：上面那六个；3.14：`BINARY_OP` 吸收 `[]` 之后不许再要求 `BINARY_SUBSCR`），
      `CapTable` 装载时校验，缺名 ⇒ 报"能力表与声明版本不符"的专门码（**不复用** `E-0712`，那是"这条指令不支持"）；
      ③ 反例夹具：把 3.14 表改名成 3.13 必须红；④ `table_hash` 重算测试随表变化更新，不许手填。
      **提交 `57f6a0d`（cron-38 轮）**，四条逐项对回：
      ① 数值键行 **0 → 150**（每名 `0xNN` + `OPNAME` 双式）。数据来源 = CPython **3.13 自己**发布件
      `Include/opcode_ids.h`（sha256 `e30e7b48f764be2b…`）+ `Python/bytecodes.c`（`fd819b75d19b96af…`），
      不是本机解释器（本机只有 3.14.6）；opmap 的**筛选规则**用可观察的那一代校准 ——
      按 tag `v3.14.6` 推导 `dis.opmap` 与本机 CPython 3.14.6 **逐名逐值相符（154/154）**，不符即退码 4 拒生成；
      另加一道 3.13 分支头 vs `v3.13.0` 两次推导必须一致（不一致退码 3）。生成器
      `scripts/gen-cap-table-py313.py`：默认干跑、`--apply` 才写、幂等（连跑两次产物字节相同，实测
      toml `4df0410870ec…` / `cap_opmap.rs` `bf72898fa669…`）、动作追加 `logs/gen-cap-table-py313.log`。
      **三条拒生成分支里本轮真实触发过的只有退码 5 那一条**（缺映射来源 ⇒ 不写文件）；3 与 4 是实现在案、
      本轮未触发 = 未实测。
      ② 契约不写进表（写进表 = 自我声明，正是 G32 要封的那类），定成工具链侧
      `src/cap_opmap.rs::opcode_contract(lang, minor)`（同一生成器产出，py-3.13 = 150 名、py-3.14 = 154 名，
      **与表不同源**），`CapTable::load()` 装载即校验**三个方向**：该 minor 必有名缺席 / 别个 minor 的名出现 /
      该 minor 从未分配过的数值键。验收原文只要"必有名清单"，本轮定成**完整名集 + 数值**（更强且不可被表绕过）；
      3.14 侧因此要求 `BINARY_OP` 而**不许** `BINARY_SUBSCR` 出现，与验收括注同向。码 = **`E-0713`**
      （新增 `IngestErr::CapVersionMismatch`），`E-0712` 未被挪用。
      ③ 反例夹具 = `btrack::tests::a_capability_table_naming_the_wrong_minor_is_rejected_with_e_0713`：
      把 shipped 3.14 表按 `py-3.13` 校验必须红，且 `note` 里点名六个必有名与外来名、并带未知数值键；
      反向（3.13 表按 3.14 校验）亦红。两条断言各测一次，`code()` 均为 `E-0713`。
      ④ `table_hash` 由生成器按**装载侧同一条归一规则**（去掉 `table_hash` 行、按 `\n` 重拼）算出，
      现值 `sha256:c78c1b69ecab9eb9…`（表头注释后又随 `[builtin]` 段的 F59 注记变过一次，故以文件为准），
      `each_table_hash_matches_the_body_it_claims_to_cover` 复跑绿，**无手填**。
      **本轮没做的事要写清**：本机没有 3.13 解释器，所以 3.13 表**没有在 3.13 上端到端跑过一次**。
      能证的只有两件事 —— 名字与数值同 CPython 3.13 发布件一致（双源一致 + 生成器可复跑）、
      `opcode_row(0x05, "BINARY_SUBSCR") == Some("idx.get")`（`x[i]` 那条假红在机读判据上消失）。
      **措辞红线（新增）**：不许写"3.13 的 B 轨摄取已验证"；`with` / `assert` / `return <常量>` 在 3.13 上
      仍走 `E-0712`，但方向变了 —— 从"表里根本没这一行（从未映射）"变成"表显式声明未映射"，
      出路仍按 §7.7.4，差额登记为 **F60**。顺带消掉 F28 的 py-3.13 那一半（见该条批注），lua 那一半仍开。

- [x] F59 **能力表的 `[builtin]` / `[import]` / `[exception]` 三段仍是从未核对过版本的 3.14 名单**（F58 的
      同一缺陷在 opcode 之外的三段上，本轮只把 `[opcode]` 修掉，剩下三段**逐字搬过来**）：
      实测 `capabilities/IFBC-CAP-py-3.13.toml` 的 `[builtin]` 段 = 旧表原样，也就是**由 3.14.6 解释器生成的
      名单**（本轮没有 3.13 的 builtins 名单，因此**既没证明它缺名、也没证明它不缺** —— 现状只能写到这一句），
      而 F58 的契约 `opcode_contract()` 只覆盖 `[opcode]`。方向与 F58 相同：**缺名 = 合法 Python 被判成不支持**（`LOAD_GLOBAL` 的名字查不到 ⇒ `E-0712`），
      多出的名只是噪声。生成器已把这条写在段内（两行注记，指向本条而不是自称正确）。
      验收：① 三段各有一条**与表不同源**的每代名单（`py` 轨的 builtins 可取 CPython 发布件
      `Python/bltinmodule.c` 的注册宏 + `Lib/builtins.py`（若该代有），并按 F58 的做法先在**本机装得上的
      那一代**用 `dir(builtins)` 校准规则，复不出就拒生成）；② `CapTable::load()` 一并校验，缺名/外来名同样
      打 `E-0713`；③ 3.14 表与 3.13 表的 builtins 差集逐条给出"这一代有没有这个名字"的出处。

      **F59 轮交付**：`scripts/gen-cap-sections.py --apply --offline` 从 CPython v3.13.0/v3.14.6 四份发布源分别推导 builtin 名集，并以本机 3.14.6 `dir(builtins)` 精确校准；两代各 160 名、对称差为空。`[import]`/`[exception]` 明标为 INFY 政策并在 `src/cap_sections.rs` 外部契约中版本锁定。`CapTable::load()` 对三段缺名/外来名均报 `E-0713`。
      实测 **680 → 683 passed / 0 failed**（`btrack` 34→**37**）；release e2e 通过（合法 3.14 `@py` 单元产出 1062 字节 IFBC 镜像，错误 minor 被 `E-0713` 拒绝）；3 处变异均杀红，恢复后 control **3/0**。生成器四输出重复执行字节相同；3.13 未安装，未声称 3.13 端到端摄取已验证。独立代码审查子代理因远端 403 未产出结论，未声称审查完成。裁定 **D-71**。

- [x] F60 **3.13 上 `return <常量>`、`with`、`assert` 三条常见构造仍是显式未映射，缺的是 IFBC 的融合 lowering，
      不是表里的一行**（F58 重建表时逐条实测出来的差额，登记以免被读成"表修好了"）：
      `RETURN_CONST`（3.13 的 `0x67`）需要"压常量并返回"的**一条**指令，
      而附录 D 只有 `push` 与 `ret` 两条，`"a|b"` 的语法意思是**候选**（取第一个可用的）不是**序列**，
      所以往表里填 `push` 就是丢掉返回（假成功，硬约束 (d) 禁止）；`BUILD_CONST_KEY_MAP`（"键元组 + N 值"融合建
      字典）同理；`BEFORE_WITH` / `LOAD_ASSERTION_ERROR` 则整条协议未实现（`SETUP_WITH`、`RAISE_VARARGS`
      在两份表里都是 `"-"`，`[exception]` 段的注记也这么写）。本轮一律显式 `"-"` 并把理由写进表头。
      验收（任选一条做完整即可，不许三条都半途）：① 在 §7.8/附录 D 里定一条 `ret.const` 形态（或让 lowering
      层允许一行映射展开成指令序列 —— 那是 §7.8.2 的编码规则变更，要连 `ifbc.rs` 的编码器与 C 侧 VM 一起改），
      配 §7.8.3 的装载自检与两侧 `cmp`；② 或走 §7.7.4 的出路：给 `with`/`assert` 出一条"改写为 A 轨 /
      `isolation="process"`"的定向 help，并把它接进 `infy explain`（G1）；③ 无论走哪条，
      `capabilities/*.toml` 的对应行必须从 `"-"` 改成真映射，且有 3.13 语料的端到端红/绿对照。

      **F60 轮（cron-63）按验收①交付**：IFBC 新增 `0x6A ret.const k,ty`（字符串池 + 类型表两个 u32），净栈效果 `(0,0)`、终止、`ret_arity == 1`；Rust 编码/解码/装载校验与 C VM 直接构造 `unit/bool/i64/f64/str` 返回已接通，不用只构造字符串的 `push` 伪造返回。复合常量在 lowering 期显式 `E-0712`，显式零返回值 Unit/Void/Never 签名显式拒绝；`with`/`assert` 仍未实现，F60 不据此勾选它们。两侧共用 all-ops 镜像与 canonical 文本，夹具 **2083 → 2099 字节**。实测 **683 → 689 passed / 0 failed**（`btrack` 37→**40**、`ifbc` 22→**25**），F60 定向 Rust **6/0**，C 生产/替身链各 **267 asserts / 267 pass / 0 FAIL** 且 stdout 相同；3 处变异全部证红并逐字节恢复，恢复后 Rust 6/6、C 267/267 控制通过。3.13 红/绿使用真实 opcode/magic 的合成 `CodeObjDump`；本机无 3.13 解释器，**未声称真实 3.13 `.pyc` 端到端已验证**。裁定 **D-72**。

- [x] F61 **模式与 scrutinee 不符时没有精确诊断，只由臂体的使用暴露 `E-0101`**（F14 轮量到，未改）：
      `enum Q { X, Y(u32) }` / `enum R { Z(u32) }` 的 `match (q) { R::Z(n) => n, _ => 0 }` **不声明** `n`
      （owner 不是 scrutinee 自己的类型 ⇒ `sema::ctor_payload` 返回 `None`），于是唯一的可观察结果是臂体里
      的 `n` 报 `E-0101 · 未声明的标识符`。同族四个形状一样只有 `E-0101`：未知 owner、未知变体名、
      内建构造器（`Some`/`None`/`Ok`/`Err`）对着非 `Option`/`Result` 的 scrut、`P { a }` 的 owner 不是结构体。
      根因在规范侧：§3.12 的 `007x` 家族只有 `E-0070`（不穷尽）/`E-0071`（不可达臂）/`E-0072`（或模式绑定集）/
      `E-0073`（深度）/`E-0074`（`defer`），**没有**"模式与 scrutinee 类型不符"这一档；§4.2 的 `E-0110` 判的是
      "类型不符"而非"这个名字不在这里"，`E-0101` 判的是"标识符未声明"。⇒ 借用任何一条都要新裁定。
      验收：定一条码（候选 = 在 `007x` 段内新开 `E-0075`，需先确认它与 §9 的 `R-0007`/`W-007x` 无冲突）并在
      上述五个形状各发一条，成对锁 = 形状**存在且匹配**时不发、形状不匹配时不发 `E-0101`（现在的
      `constructor_pattern_bindings_reach_the_arm_body` 里那条 `R::Z(n)` 断言要随之改写）。
      现状锁点：`sema::tests::constructor_pattern_bindings_reach_the_arm_body` 的"foreign owner must not bind"
      一支 + `docs/spec-deviations.md` **D-56(d)**。**不许**为了让臂体绿而放宽 `ctor_payload` 的判据。
      **F61 轮（cron-64）交付**：新增 `E-0075`（§3.12，规范 210 + 本码 = 211），五类不匹配在模式位置精确诊断；失败绑定恢复为 `Invalid`，不产生 `E-0101`/`E-0110` 级联，`ctor_payload` owner 判据未放宽。`@` 子模式递归检查/绑定/穷尽性，枚举具名变体字段按字段名保留声明类型。实测 **689 → 693 passed / 0 failed**（`sema` 67→**71**）、release CLI **29/29**、12 处变异全部证红并逐字节恢复；tour 与 C 回归通过，conformance **85 = 79/0/6，exit 1**。结构体模式 C 生成仍未实现；两路独立审查子代理 403，未声称审查完成。裁定 **D-73**；实现与本段同一提交（HEAD）。

- [x] F62 **带载荷的用户枚举变体无法构造 ⇒ F14 打开的那一半在真实程序里仍到不了运行期**（F14 轮实测，未改）：
      `enum Q { X, Y(u32) }` 的 `let q = Q::Y(7u32);` 在阶段 [4] 报 `E-0101 · 调用未声明的函数 Y`
      （`infy check target/scratch/f14ctor/qualified` **exit 2**），而同一份源码的单元变体 `Q::X` 与内建构造器
      `Some(1u32)` 都 `check ok`（**exit 0**）。⇒ 用户枚举的**带载荷值造不出来**，模式绑定只能借
      `Option`/`Result` 的形状端到端跑通（`target/scratch/f14e2e/e_chain` 的 `check|build|run` 全 exit 0 用的正是
      `Some(7u32)`）。认法：这是"构造器既是模式又是表达式"这一族里**只有模式侧接了线**的形状 ——
      `sema` 认得 `Q::Y(..)` 的载荷，`check_expr` 的路径解析只把 `::` 链上的最后一段当函数/单元变体查。
      验收：`Q::Y(7u32)` 在阶段 [4] 定型为 `Ty::Adt("Q")`、阶段 [7] 落进 `HirCrate` 的 tag+payload、阶段 [8] 发射
      联合初始化（`docs/internals/runtime-abi.md` §1 的 `InfyAdt` 形状），端到端 = 一条真实链节点里
      `match (Q::Y(7u32)) { Q::Y(n) => n, Q::X => 0 }` 的 `infy run` exit 0；成对锁 = 载荷类型不符要报
      `E-0110` 而不是静默接受。做完这一条才能写"用户枚举的构造与解构已打通"。
      **F62 轮（cron-65）交付**：`check_call` 先按完整 owner 分派用户枚举构造器，返回 `Ty::Adt(owner)`；载荷按声明类型检查并贯通字面量范围，数量/具名实参显式拒绝，未知 owner/variant 为 `E-0101` 且不回退同名裸函数。HIR 复用既有 tag+payload 布局，阶段 [8] 发 `.tag` 与 `.v.Y.a0` 联合初始化。实测 **693 → 698 passed / 0 failed**（`sema` 71→**75**、`codegen` 45→**46**）、release CLI **13/13**（真实链节点 check/build/run 全 0）、9 处变异全部证红并逐字节恢复；tour 七连、C 四链通过，conformance **85 = 79/0/6，exit 1**。两路独立审查子代理 403，未声称审查完成。裁定 **D-74**；实现提交 **`16c57af8529a60a34dbbf1484e35bd659bdf0f00`**。

- [x] F63 **阶段 [1]：宏调用做 `match` 臂体时，把它后面的臂整条吞掉，而且不发任何诊断**（F15 轮实测并修掉）：
      症状不是解析错误而是**穷尽性假红**：§14.2 的 `describe`（`Phase::Fetch => fmt!("a"), _ => fmt!("c")`）报
      `E-0070 枚举 Phase 有未覆盖的变体`，而把臂体换成 `1u32` 就 `check ok`；带 `_ =>` 也照报（`_` 那条臂已经
      不在 AST 里了）。把解析后的 AST 打出来才定死：**阶段 [1] 之后 `arms.len() == 1`** —— 不是 `sema` 的判定问题，
      也不是阶段 [2] 的改写问题。根因在 `parser::delimited_group()`：它拿 `lexer::build_token_tree(&self.toks[self.pos..])`
      建记号树，而那份函数是给 `macro_rules!` **体**写的，会一路扫到下一个不配对的闭符；调用点只取
      `ts.into_iter().next()` 第一棵树，**却把 `n`（被吃掉的记号数）整份前进掉** ⇒ 中间的记号被消费又丢弃，
      三种定界符（`!(…)`/`![…]`/`!{…}`）与语句位的 `match` 全部同样失效，`E-0053` 一条也不发。
      修法 = 新增 `lexer::build_call_group()`：按深度扫到**本组自己的**闭符为止，返回 `(Delim, trees, 消耗数)`；
      未闭合/前置错配闭符 ⇒ 返回 `None`，调用点显式发既有的"宏调用定界符"语法错（不静默）。
      验收锁点：`parser::tests::a_macro_call_arm_body_does_not_swallow_the_later_arms`（臂数 = 2，且
      `MacroCall.tokens` 只有一个 `Group(Paren)`、组内只有那个字符串）；`cli::tests::the_14_2_describe_sample_checks_and_builds`
      从命令层再跑一次同一形状。**这一族的认法**（写进经验库）：*共享 helper 的契约是为另一种用途写的，
      换个调用点就变成"吞掉兄弟节点"*——凡是"返回 (树, 消耗数)"成对返回的函数，调用点只取第一份而仍前进计数，
      就是同一种病。

- [x] F64 **阶段 [4] 的 `E-0210` 拿**类型名**去比**包路径** ⇒ 同包内每次读私有字段都红**（F15 轮实测并修掉）：
      `sema.rs` 的判据是 `matches!(vis, Visibility::Private) && tn != self.package_type_owner(&tn)`，而
      `package_type_owner()` 在查得到该结构时返回的是 `self.package`（一个包路径），查不到返回空串 ——
      于是 `"Job" != "github.com/acme/ci/app"` 恒真 ⇒ **任何**私有字段访问都发 `E-0210`，包括声明它的那个包。
      §14.2 的 `j.id` / `j.phase` 因此全都过不去（这也是 F15 验收的真实上游阻塞之一）。规范侧没有歧义：
      §5.5「未标注 `pub` 的 … = package 私有：同目录内所有文件可见，跨目录不可见」⇒ 判据必须是**声明包 vs 引用包**。
      修法 = `StructInfo` 增加 `package` 字段（两处构造点各填 `package.to_string()`），判据换成
      `owner != self.package`，并把诊断的 note 写成两个路径的对照（`Job` 声明于 X，引用点在 Y），
      `package_type_owner()` 随之删除。**此前 `E-0210` 在全仓一条测试都没有**（只有发射点），所以假红了很久；
      现在两侧都有锁点：`sema::tests::private_fields_are_visible_to_the_declaring_package` 同包正例 +
      跨包反例（新增的 `codes_across_packages()` 双包夹具：私有字段 ⇒ 必发 `E-0210`，加 `pub` ⇒ 必不发）。
      **仍未做完的那一半**：§5.5 的可见性面只覆盖 struct 字段，`fn`/`struct`/`enum`/`trait`/`const`/`static`/`chain`
      的跨包私有引用、`pub(crate)`、`pub(<path>)` 定向导出都还没有判据（`E-0508` 的 `internal` 目录规则在
      `cli.rs` 有发射点，但那只是路径检查）⇒ 登记为 **F67**。

- [x] F65 **§10.11 的动态格式化缺口已显式记录，`E-0181` 不再推荐不存在的 `fmt_dynamic`**（F15 轮量到）：
      §10.11 给了 `write_fmt(w: &mut Writer, ...) -> Result<(), IoErr>`，又说"非字面量格式串 → `E-0181`，
      必须用 `fmt_dynamic` 且放弃编译期校验"。现状（cron-44 轮复核，原句对 `write_fmt` 已是假账）：`std.fmt.fmt` 有表行且映射到 `infy_fmt_run`
      （`src/stdlib.rs:88`），`std.fmt.write_fmt` **也有表行了**、但 `native: None`（`src/stdlib.rs:89`）；
      `fmt_dynamic` 仍无表行（全仓只在 help 文本里：`src/codes.rs:725`、`src/sema.rs:2213-2214`）；
      `grep -n "write_fmt\|Writer" runtime/infy_rt.h` = **0 命中** ⇒「无运行时入口」这一句仍然成立，
      `E-0181` 的 help 因此依旧指向一个不存在的东西（本条保持 `[ ]`，改的只是现状描述）。
      `E-0181` 的 help 文本因此指向一个不存在的东西。⇒ 现在只能给出显式拒绝，不能给出出路。
      验收：要么把 `fmt_dynamic` 落成"运行时解析 + 明确放弃编译期校验"的真实入口（需要新的运行时例程与一条
      `Display` 载体路径 = F35 的一半），要么在 `docs/spec-deviations.md` 记"`E-0181` 的 help 在本实现无对应出路"；
      两条都行，**唯独不许留着 help 当作已实现**。现状锁点：`sema::tests::builtin_fmt_types_as_string_and_validates_at_compile_time`
      的 `E-0181` 一支（它只断言诊断存在，不断言 help 可执行）。
      **F65 已于 2026-11-29（cron-66）按验收②完成**：保留 `write_fmt` 的显式 `E-0202` 拒绝，把 `E-0181` 的 note/help 改为只推荐字符串字面量格式串，并在偏差 **D-75** 明确记录本实现没有动态格式串入口。实测 **698 → 700 passed / 0 failed**（`codes` 9→10、`sema` 75→76）、release CLI **5/5 PASS**、2 处变异全部证红并恢复。

- [x] F66 **`src/btrack.rs` 的 `dump_of` 测试档案告警已清零**（cron-67，2026-11-29）：
      原描述已过期：F60 的 `f60_return_const_dump` 已调用 `dump_of`，它不再是未使用 helper。
      本轮实测剩余告警只有 `cli.rs` 两条测试函数名含大写 `E_0560`；仅把这两个测试函数改为 snake_case，
      断言与测试数量均未改。`cargo test --offline --lib -j 1` 从 **700 passed / 0 failed + 2 warnings**
      变为 **700 passed / 0 failed + 0 warnings**，`cargo check --offline --lib -j 1` 保持 **exit 0 / 0 warning**。
      实现与本轮文档同一提交；提交号见 RUNLOG `cron-67`。

- [x] F67 **§5.5 的可见性面只实现了 struct 字段那一格**（F15 轮顺手量到，未改）：
      `E-0210` 的发射点全仓只有 `sema.rs` 的字段读取那一处（F64 修的就是它），而 §5.5 要求的是
      「未标注 `pub` 的 `event / fn / struct / enum / trait / const / static / chain` = package 私有，
      跨 package 引用私有项 → `E-0210`」，外加 `pub(crate)` 与 `pub(<path>)` 定向导出。
      现状：跨包调用一个非 `pub` 的 `fn`、跨包引用非 `pub` 的 `struct`、`pub(crate)`/`pub(<path>)` 的可见集合，
      **一个判据都没有**（`Visibility` 变体在 AST 里是齐的，只是没人读它做判定）；`E-0508` 那条只按路径查 `internal` 目录。
      验收：每类 item 各一条"跨包引用 ⇒ `E-0210`、同包引用 ⇒ 不发"的成对锁点（可直接扩
      `sema::tests::codes_across_packages` 那份双包夹具），`pub(crate)`/`pub(<path>)` 各补一档；
      做完之前**不许**在任何文档里写"§5.5 可见性已实现"。
      **cloud-daily-20261227 完成**：`sema.rs` 新增 `visibility_allows` / `require_visible`，8 类 item
      （`fn / event / struct / enum / trait / const / static / chain`）在名字解析、路径、调用、构造器、
      类型位置、`dyn`、`impl Trait for T`、`start(chain = …)` 九个接入点全部按 §5.5 判定；`pub(crate)` 以
      声明所在 module 与当前 package 都在 manifest module 子树内为准，`pub(<path>)` 以当前 package 等于该路径
      或位于其子树为准；同一 span 只发一条 `E-0210`。新增 11 条锁点（每类 item 一对 跨包报 / 同包不报，
      另加 `pub(crate)` 与 `pub(<path>)` 两档），全量 Linux 单测 **684 passed / 26 failed**（开工基线
      674/26，26 条失败仍是既有的平台基线，0 新增失败；Windows 口径 700/0 不变）。

- [x] F68 **本 BACKLOG 自己写过不存在的诊断码，且 §9.7 缺「dirhash 形态不合法」那一档码**（F16 轮实测）：
      F16 的旧验收行原文是「不一致 → 用已有的 §5.8 族码（`E-0580`/`E-0583`）」，而这两个码**全仓零命中**：
      `spec/infinity_lang_spec.md` 的 §9.7 那张 05xx 表（1436–1452）到 `E-0570` 为止，`src/codes.rs` 的 05xx
      段也只到 `E-0570`（`codes.rs:1050`）—— 唯一的命中处就是这一行本身。F16 轮按规范落 `E-0560`，
      并把这行改写成实际码（见上）。**这条没关**的两个理由：① 同一份文件里还有没有别的"引用的码不存在"，
      本轮只核了自己踩到的这一处，需要一次全量回核（把 §1 每一行出现的 `E-xxxx`/`W-xxxx`/`R-xxxx` 拿去
      `codes.rs` 查存在性，写成脚本，不是抽查）；② 真缺陷仍在 —— `infy artifact verify` 遇到
      `h2:…`/`h1:` 后面不是合法 base64/解出来不是 32 字节的 dirhash 时**只能不带码地硬阻断**（G28 要求
      "形态不合法"与"校验和不匹配"分两条，而 §9.7 没有前者那一档；本轮不挪用 `E-0560` 去凑，也不新增码，
      因为新增要连动 `codes.rs:2054 table_is_complete` 的 210/146 两条合计，且规范没给语义）。
      验收：① 一条脚本/测试把 §1 与 `docs/RUNLOG.md` 里引用的每个码号回核到 `codes.rs`；② §9.7 的 05xx
      补一档"dirhash 形态不合法"并把 `sum_verify_text` 的那三条无码消息换成它（须先记偏差）。
      **cloud-daily-20261227 完成**：① `scripts/check-doc-codes.py` 回核 `src/codes.rs`（212 条）、规范表行
      （181 行）、`docs/BACKLOG.md` §1（379 处已解析 + 4 处历史假账白名单）、`docs/RUNLOG.md`（312 处已解析 +
      2 处白名单），输出 `PASS codes=212 ... problems=0`；② §9.7 追加 `E-0571`（偏差 **D-76**），规范码数
      210→211，`codes.rs` 212 条（E 148 / W 22 / R 40 / N 2），`sum_verify_text` 的区长度非 12 倍数与 dirhash
      形态非法两类消息都改为 `error[E-0571]:`，对应两条 cli 锁点断言新码且仍不出现 `error[E-0560]`。

- [x] F69 **`.inf sum` 的运行时自校验没有落点：C 侧把 sum 区读进 meta 之后没人碰**（F16 轮量到，cloud-daily-20261228 修复）：
      `runtime/infy_rt.c` 的 `parse_meta_record`（:3034-3035）与 `infy_art_parse_trailer`（:2988）都取了
      `off_sum`/`len_sum`，`infy_art_read_file`（:3102-3111）也做了越界检查，但 `infy_runtime_start`（:3664-3680）
      只把 meta 交给 `infy_set_profile_from_meta`，**没有任何代码读 sum 区的 12 字节行**。§7.4 明写
      `.inf sum` 是"运行时自校验用"，§5.8 第 2 项的"每次比对"因此只覆盖了 CLI 这一侧（`infy artifact verify`，
      F16 轮）；产物被换包后直接执行，运行时不会发现。`runtime/test_rt.c:1470-1599` 那份 `test_artifact`
      也**一条都没断言** `off_sum`/`len_sum` 的内容。
      验收：C 侧有一条真读 sum 的入口（逐行取三个池串，与进程内记录的期望依赖集比对，不符 ⇒ §9.2 形态的
      拒绝 + 非 0 退出），并且 `test_rt.c` 有正例（一致）与反例（改一行 hash ⇒ 红）成对锁点；
      做完之前**不许**在任何文档里写"产物有运行时自校验"。
      **cloud-daily-20261228 完成**：`runtime/infy_rt.h` 新增 `InfyExpectedSum` 与 `infy_sum_expect_register` /
      `infy_sum_self_check` / `infy_art_sum_{count,row,compare}`；`runtime/infy_rt.c` 实现 sum 自校验——逐行取三个
      池串（索引与范围校验）比对构建期登记的期望依赖集，校验 `len_sum % 12 == 0`、范围、条数与逐字段，任意不符
      以 §9.2 形态打印 `error[E-0560]: 校验和不匹配` 并按 `exit::RUNTIME` 返回 **3**（不新增 R 码，偏差 **D-77**）；
      `src/codegen.rs` 把 `MODULE.infy.lock` 的 `dirh` 行编成宿主镜像 C 代码中的期望表，在 `emit_driver` 与
      `emit_test_driver` 开头注册并调用，`runtime_start` 兜底再查一次（memoized）；`src/cli.rs` 的 `lock_sum_rows`
      让代码生成与阶段 [9] 共用同一份 lock 解析顺序。验收：`test_rt.c` sum 正例（两行解码/匹配/错 hash 拒绝）与
      反例 mode 6/7/8（坏池索引、`SUM+4=13` 非 12 倍数、条数不符）全部证红，C harness **32482 assertions /
      0 failures**、`gcc -std=c11 -O1 -Wall -Wextra` 零告警；`cargo test --offline --lib -j 1` 含新增
      `codegen::tests::build_time_dirhash_rows_are_compiled_in_for_the_runtime_sum_self_check` 与
      `cli::tests::runtime_sum_self_check_refuses_a_swapped_or_ragged_sum_section`；命令级探针
      `scripts/f69-sum-selfcheck-probe.sh --apply` 实测 good rc=0、bad-swap rc=3 + `E-0560`、bad-ragged/bad-count
      rc=3 且原因分别命中 ⇒ `SUMMARY fails=0`。

- [x] F70 **`std.chain.lock` 从 INFY 源码不可达 ⇒ `ResourceKeys` 永远是空集，F17 的第二半没有输入**（F17 轮实测）：
      `target/scratch/f17/probe`（`fn claim() { let g = std.chain.lock("db"); }`）走 `infy check` 得
      **exit 2 + 2 条**（`E-0101 未声明的标识符 std` + `E-0110 类型 <invalid> 没有方法 lock`），
      所以没有任何真程序能带着资源名走到阶段 [9]。根因不在这条，在 **F40**（任何 `import "std/…"`
      都不产生绑定），而 `stdlib.rs` 的 `STD` 表里 `std.chain.lock → infy_lock_acquire` 那一行
      **没有任何消费者**（`grep -rn "\.native" src/ | grep -v stdlib.rs` = 0 命中）。
      F17 轮已把两侧都做齐：Rust 写/读 `ResourceKeys`、C 侧 `infy_art_lock_key_index` + `infy_lock_acquire`
      的声明校验 + `test_rt.c` 正/反断言（用的就是 `runtime/fixtures/artifact_rust_writer.bin` 里那条真实键），
      差的只是"前端把字面量收集起来"这一格。**下一格的判据**：先让 `std.chain.lock("db")` 过 `infy check`
      （接 F40 的绑定面），再在 `cli::stage9` 把字面量按**字节序排序去重**收进
      `Content.resource_keys`（排序是必须的：`write()` 的字节是内容的函数，收集顺序若来自一次 AST 遍历就
      不再可复现），并给 `infy artifact info` 的 `resource_keys` 出行 + 一条命令级探针。
      做完之前**不许**写"锁键声明已被真程序校验"——今天校验的代码在，喂它的表还恒空。
     **cloud-daily-20261229 完成**：`std.chain.lock("db")` 现在过 `infy check`；`src/sema.rs` 新增
     `Program.resource_keys: BTreeSet<String>`，在 `check_std_member` 对通过阶段 [4] 的 `std.chain.lock` 调用收集
     字面量参数（命名实参优先 `resource`，否则首个实参；只收 `Lit::Str`/`Lit::Cord`，非字面量不猜），
     `src/cli.rs::build_c` 将排序去重后的键传给 `stage9` 写入 `artifact::Content.resource_keys`，
     `artifact::dump_info` 打印 `resource_keys[i]`。新增 `sema::tests::std_chain_lock_literals_are_collected_sorted_and_deduplicated`、
     `cli::tests::std_native_calls_check_build_run_and_declare_resource_keys` 与命令级探针
     `scripts/f70-f72-std-native-probe.sh`；实测 keys `alpha,beta,zeta` 字节序且去重，篡改产物 blob 池锁键
     `beta`→`betx` 后运行时按 §11.2 拒绝（exit 3，`is not in the artifact's ResourceKeys table`）。

- [x] F71 **C 侧 `infy_art_read_file` 的 meta 区段越界校验比 Rust 少两格（`events` 与 `rodata`）⇒ 同一份坏字节两侧结论不同**（F18 轮读代码时发现）：
      Rust 侧 `src/artifact.rs:869-882` 对 **8** 个区段做 `off+len > blob_len ⇒ Bad::SegmentRangeEscapesBlob`
      （strings/chains/nodes/ifbc/sum/export/**events**/**rodata**），注释还写着"The range check
      `infy_art_read_file` performs"；C 侧 `runtime/infy_rt.c:3125-3130` 那一条只列了 **6** 个 ——
      `events` 与 `rodata` 没进判据（trailer 那一路的 `rodata` 反而在 `infy_rt.c:3015-3018` 校验了）。
      后果：一份把 meta 的 `events` 或 `rodata` 写成越界的容器，Rust 拒、C 收，F18 之后 C 还会把那个越界的
      `rodata` 打进段表（只打数字，不解引用 ⇒ 不是 OOB 读，但"两份工具同一判据"这条又被破了一格）。
      验收：C 侧补齐两格（与 Rust 同一张表），并加一条**反例**断言 —— 手写把夹具的 `INFY_META_OFF_RODATA`
      那一格改成 `blob_len+1`，期望 `infy_art_read_file` 返回 -1 且 `infy artifact sections` 也拒绝同一份字节；
      改前该断言必须红（现形判据 = `scripts/f18-dump-compare.sh` 的 `compare` 之外再加一条拒绝探针）。
      注意这条一动 `infy_rt.c` 就动产物字节（宿主镜像），换数走 `scripts/sync-doc-numbers-f18.py` 的形状另写一份。
      **cloud-daily-20261227 完成**：`runtime/infy_rt.c` 的 8 段范围校验补齐 `events` + `rodata`（与 Rust
      `artifact.rs:869-882` 同一张表）；`test_rt.c` 新增 mode 4/5 两个坏产物（events/rodata len=blob_len+1）
      断言 `infy_art_read_file` 返回 -1 且 blob 保持 0（C harness **32436 assertions / 0 failures**，F71 前
      为 32426，+10）；`cli::tests::artifact_sections_refuses_events_or_rodata_segment_escaping_the_blob`
      锁定命令级 `infy artifact sections|info` 对两份坏字节都退 **7**；`scripts/f71-refuse-probe.sh --apply`
      在真 tour 产物上实测 `good`（C rc=0 / Rust rc=0）、`bad-events`（C rc=1 / Rust rc=7）、
      `bad-rodata`（C rc=1 / Rust rc=7）⇒ `SUMMARY fails=0`。Linux 全量单测 **714 passed / 0 failed**。

### 阶段 G：竞品对标 —— 竞品的优点逐个超越，竞品的已知缺陷逐个封死

> 来源：2026-10-18 对项目所有者点名的竞品（rustc/cargo、Go、Zig/Nim、CPython/Lua/JS/TS、JVM/.NET/Swift、
> 以及诊断/LSP/合规/供应链这一整层工程实践）做的一轮定向调研。每条给出**竞品机制 + 竞品公开痛点（带出处）+
> INFY 现状（实测到文件/行）+ 验收命令**，没有实测过的现状写"未核实"，不许照抄调研结论。
> **排产规则**：G 排在阶段 F 之后，§1 第一个 `[ ]` 空了才轮到 G1；一轮一格，与 §0 协议同权重。
> **不许做的**：附录 F.1 的封闭清单（`async`、GC、全局随机、`eval`、隐式转换、第三方过程宏……）
> 不因"竞品有"而加回 —— 那是 MAJOR 变更，不属于本阶段。G0 就是把这条边界写成一条可执行的检查。

- [ ] G0 **把"竞品有但规范明确不做"钉成一条合规检查**（防的是以后有人拿"Go 有 goroutine"当理由往语言层塞特性）：
      新增 `conformance/cases/nongoals/**`，每个附录 F.1 条目一份"试图使用"的语料（`async fn`、`await`、
      `spawn`、`eval`、`"{x}"` 插值、无 `Option` 的 `null`、`#[cfg]`），判据 = **必有一条诊断且退出码非 0**
      （禁止静默通过、禁止退化成 `E-0053` 这种"语法不认识"的通用红）。
      验收：`infy conformance --report` 里新增一类，条数 = 附录 F.1 表行数；每条能指出它锁的是 F.1 哪一行。
      现状：**未核实**——现有 83 条用例里是否已覆盖这些形状（`conformance/cases/` 未逐条读）。

- [ ] G1 **`infy explain <CODE>`：把 210 条码表的长文说明变成可查的第一方接口**（Rust 的 `rustc --explain` 是它诊断体系里最便宜、也最被模仿的一环）。
      竞品机制与代价：Rust 的诊断码带独立的 long-error 索引，`--explain` 离线可查；rustc 的 JSON 诊断（`--error-format=json`）是
      rust-analyzer/cargo 的消费面，**不是给人看的第二等输出**。
      INFY 现状（实测）：`src/codes.rs` 每条码已带 `title/note/help/clause`，但**只有渲染进诊断横幅这一条消费路径**；
      `src/cli.rs:76` 的 `NOT_IMPLEMENTED` 里没有 `explain`，所以这个子命令根本不存在。
      验收：`infy explain E-0111` 打印"标题 + 条款号 + note + help + 相关码"，未知码报专门诊断而不是打印空串；
      再加一条**码表自检**：`infy explain --all` 必须 210 条全有非空 note（把"有条目但正文空"这一类封死），
      并与 §9.6 的"只有 W-/N- 可调"不冲突。

- [ ] G2 **`--diag-json` 补结构与金样测试**（Rust 的教训：JSON 是消费面，字段漂了没人红 = LSP 静默错位）。
      竞品公开痛点：rustc 的 JSON 诊断字段变更会直接打挂下游工具，所以它有 `--error-format=json` 的**版本化**约定与专门的 UI 测试；
      Go 的 `go vet`/`gopls` 走的是另一条 `analysis` 注册表，靠"诊断必须可 quickfix"保持一致。
      INFY 现状（实测）：`src/diag.rs:render_json` 按附录 E.5 产出，但 `docs/coverage.md` 自己写着
      "`--diag-json` 有发射点、**无金样/结构测试**"；`origin`/`expand_chain`/`phase` 三个必需字段没有一条测试断言它们存在。
      验收：① 一份金样（文本 + JSON 双份，同一语料）；② 一条**结构不变式**测试：每条诊断的
      `phase ∈ {typck,borrow,link,embed,fmt,runtime}`、`spans[].origin` 非空、`code` 必在 210 表内；
      ③ §9.4 的同码同文：对同一份语料断言 `infy check --diag-json` 的 message 与 `infy fmt`/（G3 之后的 lsp）逐字节一致。

- [ ] G3 **`infy lsp` 落地，并把"IDE 与 CLI 不同码不同文"当成一条被测面**（这是竞品层最贵的坑：rust-analyzer 的 salsa 缓存与
      `cargo check` 结果不一致是长期 bug 源；TypeScript 的 `--incremental` `.tsbuildinfo` 与 `tsc` 全量结果也会漂）。
      竞品机制：gopls 用 analysis pass 失效、tsserver 用语义缓存 + `LSP host` 的"版本化 snapshot"来保证可重放；
      公开痛点：这两家都有"缓存脏了不重算"的长期 issue 类别。
      INFY 现状（实测）：`src/cli.rs:76` 把 `lsp` 放在 `NOT_IMPLEMENTED` 里显式拒绝（D-50(a)），`src/cli.rs:3583` 有锁点
      保证它不会被误报成"能跑"。⇒ 优点未补齐，但**没有假成功**。
      验收（按可交付顺序拆两格）：① 先做**增量正确性**的判据本身：一条测试用"改一个字节 ⇒ 只重算受影响阶段"
      与"全量 `infy check`"两条路径，断言诊断集合**逐字节相同**（这条不需要 lsp，先把它变红再修）；
      ② `infy lsp` 实现 stdio JSON-RPC 的最小面（`initialize`/`textDocument/didOpen`/`didChange`/`publishDiagnostics`），
      诊断取自与 CLI 同一个 `Handler`，退出拒绝臂时同步把 `NOT_IMPLEMENTED` 与 `docs/status.md` 改掉。

- [ ] G4 **`.infib` 清单补齐 `[[deps]]` 与 `sig` 占位，`target` 不再写宿主架构**（.NET 强名的教训：身份与完整性两件事必须分开，
      但**字段先占位**才不会破坏容器格式；规范附录 C-5 已裁定"占位、不改容器版本号"）。
      竞品公开痛点：.NET strong naming "不是安全边界"且精确版本绑定造成 binding-redirect 地狱（
      https://learn.microsoft.com/en-us/dotnet/core/compatibility/core-libraries/6.0/strong-name-signing-exceptions）；
      CPython 的 Stable ABI "解释器并不检查扩展是否真守约定"（https://docs.python.org/3/c-api/stable.html）。
      INFY 现状（实测，`src/btrack.rs:4430 infib_manifest`）：只写 `[lib]`/`[lib.profiles]`/`[[code]]`，
      **`target` 取 `std::env::consts::ARCH`（构建主机），不是请求的 triple**；没有 `[[deps]]` 行、没有 `sig` 字段。
      验收：① `target` 用 `infy build --target` 传下来的 triple（缺省才回落主机），② 附录 E.2 的 `[[deps]]` 行按实际依赖写出，
      ③ `sig = ""` 占位且 `src/toml.rs` 的 round-trip 测试认它，④ 缺 `ifabi`/`abi_hash`/`deps.dirhash` 任一经 E-0554 拒绝
      （规范已写，需实现接上）。

- [ ] G5 **build-id 必须覆盖"产物自身"：主机镜像摘要 + `.inf ifbc` 段摘要**（这是对标 Go sumdb / Debian 可复现构建时唯一真正的输点）。
      竞品机制：Go 的 sumdb 用平铺 Merkle 树给"内容"背书；Debian 可复现构建把**非确定性来源**列成清单（路径、时间戳、排序、locale、PE 时间戳）。
      INFY 现状（实测，`src/artifact.rs:385-400 BuildInputs` 与 `:931 build_id()`）：输入面含
      dirhash/lock/manifest/target/opt/profile/toolchain/IFABI/编译器版本，**不含**被塞进容器的宿主镜像与 `.inf ifbc` 字节
      ⇒ 两个内嵌运行时的产物可以共享同一个 build-id（除非恰好跑了 `--verify-reproducible`）。
      验收：同一 build-id ⇒ `cmp` 两棵不同构建目录下的产物**逐字节相同**（反向用例：改动 `.inf ifbc` 一个字节 ⇒ build-id 必变，
      写成探针而不是注释）；§7.3 的输入清单同步到 `docs/spec-deviations.md`（这是裁定，不是补洞）。

- [ ] G6 **`infy artifact info` 报告 OS 签名区与 `INFYART2` 尾部的相对位置**（竞品层最容易翻车的一环：PE 的 Authenticode
      不是"整文件哈希"，签名 SIP 会跳过 checksum 字段与证书表，所以**签名之后追加内容不破坏签名**——CVE-2013-3900 就是这么来的，
      后来才有 `EnableCertPaddingCheck`；arm64 macOS 直接拒绝跑未签名代码）。
      竞品公开痛点：https://learn.microsoft.com/en-us/windows/win32/secbp/understanding-pe-signatures
      INFY 现状（实测）：全仓 `docs/` 与规范里 `authenticode|codesign|notarization|signtool` **零命中** ⇒ 完全没有这一层。
      验收（ std-only 可做的范围）：① 解析 PE 数据目录 `IMAGE_DIRECTORY_ENTRY_SECURITY`，若证书表存在且
      `INFYART2` 尾部落在签名区**之外/之内**，分别给一条确定诊断（`W-` 提示"签名后追加"与 `E-` 拒绝"尾部覆盖了证书表"）；
      ② 用一份手工构造的带证书目录假 PE 夹具做正反两条测试；③ Mach-O/ELF 分别给"未做签名"的显式说明，**不许静默 0**。

- [ ] G7 **确定性调度要在多 worker 下被测，而不是只在单 worker 下被断言**（这是 INFY 相对 Temporal/Kotlin coroutines 的立身之本，
      现状却是最薄的一格：Kotlin 的 dispatcher 碎片化逼用户注入 `TestDispatcher` 才谈可测性；
      Temporal 因为"在途工作流遇到代码变更就不可重放"而不得不推 worker versioning）。
      竞品公开痛点：https://developer.android.com/kotlin/coroutines/test 、
      https://temporal.io/blog/safe-deployments-with-temporal-worker-versioning-on-kubernetes
      INFY 现状（实测）：缺省 worker = `min(logical_cpus, 8)`，`INFY_THREADS` 可覆盖（`runtime/infy_rt.c:1954-1967`）；
      而 `infy_rt.c:2243` 自己写着 chain 半径的清理路径"单 worker —— 即确定性配置 —— **永远走不到**"
      ⇒ 与规范 §8.5 的五类抢占点相比，实现有整条路径只在非确定配置下被触及，且**没有跨 worker 等价测试**。
      验收：`runtime/test_rt.c` 加一类"同一份链拓扑 + 同一份事件序列，在 `INFY_THREADS=1` 与 `=4` 下
      节点访问序列与 drop 顺序**逐条相同**"；不等价就红，**不许**把断言改成"只比集合不比序"（§12.3 的可观察行为含顺序）。

- [ ] G8 **每包级增量与缓存真正落地（§5.10）**（Rust 的公开第一痛点就是增量：1.52.1 因 `found unstable fingerprints`
      直接把增量降为默认关闭；2025 编译器性能调查里 55% 的人改一行要等 >10s，链接还完全增量不了）。
      竞品公开痛点：https://blog.rust-lang.org/2021/05/10/Rust-1.52.1.html 、
      https://blog.rust-lang.org/2025/06/16/rust-compiler-performance-survey-2025/
      INFY 现状（实测）：`infy clean --cache` 只打印 §5.10 的缓存目录路径、**不删也不复用**（`src/cli.rs:2594`）；
      `docs/coverage.md` 的 §5.10 行是"未做"。⇒ 竞品会痛的这一格，INFY 目前不是"做得差"，是**没有**。
      验收（必须带失效判据，否则就是给增量编译埋雷）：① 指纹 = 该包源文件 dirhash + manifest + 请求 target + IFABI +
      编译器版本，五项任一变 ⇒ 该包阶段 [1]-[6] 重算；② 连续两次 `infy build` 第二次打印 `cached` 且产物字节不变；
      ③ **反向用例**：只改 `MODULE.infy.toml` 的一个依赖范围 ⇒ 不许命中缓存；④ 缓存损坏（截断文件）时报专门码并回落全量，
      不许假成功。

- [ ] G9 **`unsafe` 区域要有可跑的审计，而不是只有码表**（Rust 的结构性缺口：`unsafe` 不可验证、`cargo miri test` 极少进 CI、
      `unsafe_op_in_unsafe_fn` 到 Ed.2024 仍只是 warn）。INFY 说"对标 Rust"，那么"边界内全管"必须有**执行面证据**，
      否则这句话与竞品一样是空头。
      INFY 现状：F47 已实现 `E-1031` 并补正反外部用例与五处变异；`E-1032`/`E-1033`/`E-1034` 仍未实现。
      本条要求的 `E-1031`…`E-1034` 全套语料、对应分类从 0 变非 0 与逐码变异仍**未完成**，不能勾掉。
      验收：`E-1031`…`E-1034` 每条各有一正一负两条语料 + 一份变异探针（把检查点删掉必须有测试变红，
      沿用 `scripts/f14-mutation-probe.ps1` 那一族的做法），且 `infy conformance --report` 里对应类目从 0 变非 0。

- [ ] G10 **把"零发射点"扫成一条常驻门禁**（竞品层的共性反模式：Rust 的 lint 表里有条目但 `--cap-lints` 才能压、
      合规套件里 `.stderr` 金样靠 `--bless` 重新生成 —— 这两条 INFY 已经用 D-48(e) 的"拒绝 `--update-golden`"封了一半，
      但**诊断码可达性**没有全量扫过）。
      验收：`scripts/` 下新增一个只读扫描脚本，输出"210 条码里有多少条在 `src/` 里既不是字面量发射点、也不在拒绝臂里"，
      数字进 `docs/status.md` 并随轮次变化；**目标不是 0**，而是"每一条要么可发射、要么显式登记为未实现"。
      现状（实测）：`src/codes.rs` 2128 行、210 条码齐全；可达性只有 F47/F13 轮手工数过的那几条。

- [ ] G11 **A 轨的编译期策略要有第二 TU 与 LTO 的出口**（Rust 在这一层的优点值得追：`rust-lld` 进 stable、PGO/BOLT 可用、
      `cdylib/staticlib` 分工明确；它的缺点也值得避：单 crate 一次编译 ⇒ 改一行全量重编）。
      INFY 现状（实测）：D-26 记的是**整 crate 单个 C11 TU** ⇒ 编译时间随规模线性炸、且没法只重编一个包；
      `docs/coverage.md` 阶段 [9] 行写"无 LTO/PGO/多对象"。
      验收（先量再改，别先做）：① 给一个"最坏的单一真实语料"计时基线进 `docs/status.md`（命令 + 秒数），
      ② 拆成**每包一个 TU** + 链接期合装，产物字节在 `-O0` 下与拆分前**不要求相同**但 build-id 判据必须更新（见 G5），
      ③ 显式声明 `-flto`/PGO 属 v2.1（不做就写清不做，禁止静默降级）。

- [ ] G12 **全局错误上限 + 同根因去重**（clang `-ferror-limit`、GCC `-fmax-errors` 是几十年的答案，专门对付"一个根因爆 N 条"）。
      INFY 现状（实测）：`src/parser.rs:44` 只有一个布尔 `stop`（"同一根因过多时硬停"），**没有可配的数字上限**，
      也没有跨阶段的全局封顶；本文件已登记的同族缺陷 F37（一个 `E-0702` 级联出 8 条 `E-0053`）、
      F52（同一错误经两条通道各报一次）正是这两家 flags 对付的形状。
      验收：① `infy check --max-errors=N`（缺省给一个确定值并写进 `docs/status.md`），超限后打印"还有 K 条因同类被抑制"
      并以专门码退出，**不许**静默截断；② F37/F52 的语料在该 flag 下的诊断条数成为断言；
      ③ 与 §9.4 不冲突：`--max-errors=0`（不限）时输出与今天逐字节一致（金样回归不许动）。

- [ ] G13 **每条诊断码至少一份"渲染金样"语料**（Elm 把整仓库做成 error-message-catalog 语料库，是这一层最强的一招：
      https://github.com/elm/error-message-catalog ）。
      INFY 现状（实测）：`src/codes.rs` 有 210 条码，`src/diag.rs` 只有 **1 份** §9.2 逐字节金样 + 1 条插入符规则测试；
      `docs/coverage.md` §9.2/§9.4 两行自己写着"金样缺"。⇒ 208 条码的**文本形态无人背书**。
      验收：`conformance/cases/diag/<CODE>.infy` + 同名 `.ver.txt` 存**渲染后的字节**；
      `infy conformance --report` 新增一类 `diag`，报告"N/210 条码有金样"，一轮加一批（不许一次塞 200 份粗样，
      每份要能指出它锁的是哪条 note/help 分支）。

- [ ] G14 **`infy fix`：把机器可应用的 suggestion 变成真正的修复器**（Rust 的 `cargo fix` + `rustfix` 让 `suggestions`
      字段有消费方；否则建议只是写给人眼的第二等信息）。
      INFY 现状（实测）：`src/diag.rs:129` 的 `Applicability {Machine,Casual,Unspecified}` 已实现并随附录 E.5 输出，
      但 `src/cli.rs` 里 `"fix"` 零命中 ⇒ **建议是只写不读的**。
      验收：① `infy fix --dry-run` 列出将做的替换（只吃 `machine`，`casual` 必须**不**自动应用），
      ② 应用后 `infy check` 的对应码消失且 `infy fmt --check` 仍干净（防止修复器产出非不动点文本 —— §9.5 第 13 条），
      ③ 幂等：连跑两次第二次 0 改动；④ 至少三条真实语料（E-0042 加宽、E-0063 级 lint 迁移、`as` 显式转换）。

- [ ] G15 **lint 抑制要有"理由"与"作用域"，还要能压依赖**（Rust 的现行答案是 **RFC 2383**，1.81 稳定：
      `allow/warn/deny/expect` 都带 `reason = "…"`，`#[expect]` 在未命中时反过来报警；
      工作区 `[lints]` 表 1.74 起由 Cargo 跟踪进重建判据，`--cap-lints` 专门压非本包 lints。
      https://blog.rust-lang.org/2024-09-05/Rust-1.81.0.html 、https://rust-lang.github.io/rfcs/2383-lint-reasons.html）。
      INFY 现状（实测）：§9.6 的 `[lints]` 已接（D-49，`cli.rs` 的 `lint.set`），
      且 **E 与 W 的不对称是被测的**（`W-0002` 可 allow、`E-… = "allow"` → `E-0093`，F2/P1 锁点）—— 这一半已合规；
      缺的是 `reason` 字段、`#[expect]` 的"未命中即报警"、以及**导入符号（A/B 轨摄取来的码）无上限抑制**。
      验收：① `#[allow(E-…, reason = "…")]` 语法接进解析器（保留字位置要用 `word_at()` 那一族，见经验库
      infy-spec-ident-vs-keyword-trap），reason 只做文档、**不许**改变判定；
      ② `#[expect(code)]` 未命中 ⇒ 报专门 W-；③ 摄取来的模块自带的 W- 一律封顶为 allow（`--cap-lints` 等价），
      并把这条判据写进 `docs/internals/runtime-abi.md` 之外的清单文档。

- [ ] G16 **一份可调文件，且未知键必须红**（clippy.toml / `.golangci.yml` / ESLint 的共性是"tunable 与 severity 分家"；
      https://doc.rust-lang.org/clippy/lint_configuration.html 、https://golangci-lint.run/usage/false-positives/）。
      INFY 现状（实测）：只有 level 重映射与 `--max-width` 一个命令行旋钮；**没有 knob 文件**。
      验收：`INFY-LINT.toml`（沿用 `src/toml.rs` 子集解析器）承载 line-width / 数值上限类旋钮，
      未知键与非法值各报专诊断（禁止静默忽略 —— 这是"属性被静默丢掉"那一族缺陷的配置面同族）。

- [ ] G17 **语法错误后的可用性（编辑器要求的最小正确性）**（tree-sitter 的立身之本是
      "有语法错误时仍给出有用的树"，https://github.com/tree-sitter/tree-sitter ；rust-analyzer family 靠 on-demand
      memoized query（Salsa，https://github.com/salsa-rs/salsa）保证局部改动只重算受影响面，gopls 则是
      "每次编辑把 analyzers 全跑一遍"的粗但**可预测**模型，https://github.com/golang/tools/blob/master/gopls/doc/analyzers.md）。
      INFY 现状（实测）：恢复只有 `parser.rs` 的 `synchronize()` 一处窄路径（F37 就是它的现场）；
      两种增量模型**一个都没选**。
      验收：① 明确选边并把裁定写进 `docs/spec-deviations.md`（批次裁定：先做 gopls 式"全量重算但缓存阶段 [1]-[2]"，
      因其与 §9.4 的逐字节一致性最容易互证）；② 三条语料：坏在第一个 `fn` ⇒ 后面的 `fn`/`impl`/`use` 仍被解析出条目、
      仍参与类型检查；③ G3 的 IDE≡CLI 判据复用同一份语料。

- [ ] G18 **`infy doc` + 将文档示例当作测试跑**（rustdoc 的 doctest 与 `--document-private-items` 是表桩：
      https://doc.rust-lang.org/rustdoc/command-line-arguments.html ；Go 的 example 函数是可执行文档：
      https://go.dev/blog/examples ）。
      INFY 现状（实测）：`src/doc.rs` 与 `src/host.rs` 各 **1 行**（`wc -l` 都是 1），`infy doc` 在
      `NOT_IMPLEMENTED`（`src/cli.rs:76`）里显式拒绝；`cargo test` 的 doctest 数 = 0（P30 记录）。
      验收（分两格，先做有牙齿的那格）：① **可执行文档**：`docs/**/*.md` 里标了 ```` ```infy ```` 的块必须
      经 `infy check` 且失败即红，接入现有 `conformance` 计数之外的一条独立门禁；
      ② `infy doc` 生成 Markdown 站点骨架 + 条款反链（§条款号已在 `codes.rs` 里）。

- [ ] G19 **把 §9.2 的几何从"实现选定"升级为"可推导 + 属性测试"**（这是本阶段最要紧的一条诚实记录：
      规范的 §9.2 样例自身与实现不完全一致，`src/diag.rs` 的头注释明写几何是由实现固定的）。
      后果：一旦有人按规范样例改渲染，§9.4 的"逐字节一致"承诺就同时坏两处。
      验收：① `docs/internals/diag-geometry.md` 写出**算法**（ gutter 宽度 = 位数最大值、RI 旗宽度、
      插入符对齐、多 span 时的续行规则），② 属性测试：随机生成 200 组 span（含 9/10/99/100 行号边界、
      跨行 span、`origin` 四种取值），断言"同一算法两次渲染逐字节相同"且"列数变化不改变前缀字节"，
      ③ 偏差登记（样例与实现的差异不许偷偷改实现，要在 `docs/spec-deviations.md` 新增一格）。

- [ ] G20 **`SOURCE_DATE_EPOCH` 与跨机器可复现**（Debian 把非确定性来源列成清单：时间戳、文件顺序、构建路径，
      https://wiki.debian.org/ReproducibleBuilds ；事实规范 https://reproducible-builds.org/specs/source-date-epoch/ ）。
      INFY 现状（实测）：全仓无 `SOURCE_DATE_EPOCH` 使用；`docs/coverage.md` 自认 build-id 是**主机 `cc` 的函数**
      （P30：远端产物 221666 vs 本机 199975 字节），`--verify-reproducible` 只证同机确定性。
      验收：① 读取 `SOURCE_DATE_EPOCH`（存在则参与 build-id 输入并钉住任何内嵌日期；不存在 ⇒ 行为与今天相同），
      ② 两条测试：同一份输入在 `SOURCE_DATE_EPOCH=0` 与 `=1700000000` 下 build-id **不同**（可追踪），
      而同一值下跑两次字节相同；③ `docs/status.md` 把"跨主机产物字节不等（因为 `cc` 不等）"写成显式不承诺，
      并把判据换成"同一 toolchain 声明 ⇒ 同 build-id"（G5 的输入面补全后才能成立）。

- [ ] G21 **`infy sumdb`：本地透明日志 + 平铺 Merkle 包含证明**（Go sumdb 是这一层公认答案：
      平铺树、包含/一致性证明、离线镜像；https://go.dev/blog/module-mirror-launch ）。
      INFY 现状（实测）：`src/cli.rs:76` 把 `sumdb` 列在 `NOT_IMPLEMENTED`；§5.8 与附录 E.1 已把
      `sumdb <path>@<ver> tree_head=… inset=… proof=…` 的**行格式定好了**（⇒ 这是"格式先行、实现未接"），
      `src/pkg.rs` 已有 Merkle dirhash 可复用。
      验收：① `infy sumdb add|lookup|verify --db <目录>` 三动作本地可用（无网络），行格式与附录 E.1 逐字节一致；
      ② 篡改 `MODULE.infy.lock` 里一行 dirhash ⇒ `infy mod verify` 报 `E-0560`，篡改数据库 tree_head ⇒ `E-0562`；
      ③ 包含证明长度随条目数对数增长（写成断言，不是描述）；④ 签名身份仍不做（附录 C-5 的裁定不变），
      但 `docs/status.md` 要明写"透明日志证完整性、不证作者"。

- [ ] G22 **给合规套件一个"只增不减"的棘轮**（现状是 D-48(a) 故意让 `infy conformance --report` exit 1 且不进 CI
      ⇒ 剩下 2217 条用例**没有任何回归信号**，谁都能把它改小）。
      竞品对照：外部成熟项目很少报"覆盖百分比"（LLVM 基本不报），而 §12.5 强制分类比率 + `docs/coverage.md` 的表
      由测试重算 —— INFY 在这点已严于竞品，缺的只是**门禁**。
      验收：CI 新增一步（**不改** D-48(a) 的 exit 语义）：比较本次与上一份 `CATEGORY.toml` 的每类用例数，
      任一类减少 ⇒ 红并指出哪一类少了几条；总数增加则把新数字写进 job summary。
      现状（实测）：`.github/workflows/ci.yml` 明写 conformance 刻意不进 CI，并给了理由（第 20 行附近）。

- [ ] G23 **把两处"已严于竞品"的机制登记成不可回退面**（不是新功能，是防拆护栏）：
      ① `--update-golden` 两侧均拒绝（D-48(e)），且 `conformance::tests::the_ci_workflow_never_sets_the_regeneration_switches`
      把 `INFY_REGENERATE_FIXTURE` / `_CANONICAL` / `_CATEGORIES` / `INFY_CONFORMANCE_PROBE` 四个开关钉成"workflow 里绝不赋值"
      （实测：`.github/workflows/ci.yml:13-15` 注释 + 该测试存在）—— Rust 生态的 `--bless`/`trybuild` 恰恰**没有**这层锁；
      ② §12.5 的"分类比率、禁止只报总数"由 `the_pass_rate_table_in_coverage_md_matches_the_corpus` 重算校对。
      验收：两条各有一条"删掉检查就必须红"的变异探针（沿用 `scripts/` 里 f11/f14 探针那一族），
      并在 `docs/internals/` 写一段"为什么拒绝重新生成金样"，防止后来者当遗留清理掉。

- [ ] G24 **从产物本身读回"这是怎么造出来的"**（Go 的 `go version -m <exe>` 把 module 与构建设置嵌进可执行文件，
      是"部署的东西能自证出身"这一层的标准答案；Go 还发过"完全可复现、已验证的工具链"（https://go.dev/blog/rebuild ）
      与调试可观测性（https://go.dev/blog/debug-bootstrap 一类））。
      INFY 现状（实测）：`.inf meta` 里已有 build-id/IFABI/节点表（`docs/internals/runtime-abi.md` §5），
      但 `docs/coverage.md` 自认**产物字节是主机 `cc` 的函数**（本机 gcc 16.2 → 200700，CI gcc 15.2 → 221666），
      且没有"从产物读回编译器串/依赖清单"的入口 ⇒ 拿到一个 exe 无法判断它由哪个工具链造。
      验收：① `infy artifact info <exe>` 多打印"编译器版本串 + module@version+dirhash 列表 + toolchain 声明摘要"，
      全部从文件字节读出（不是从当前目录重算）；② 一份手工截断的产物 ⇒ 显式 `E-`（禁止读半截当完整）；
      ③ 与 G5 的 build-id 输入面互证（同一 exe 的 build-id 与它自报的字段一致）。

- [ ] G25 **离线安全通告面：`infy mod audit` + 调用图感知**（Go 在这一层的答案是 govulncheck：
      不是"匹配包名版本"，而是"这个漏洞函数**是否真被你的代码路径调用**"（https://go.dev/blog/govulncheck 、
      https://go.dev/blog/vuln ）。Go 调查里"找不到可信模块"占 26%（https://go.dev/blog/survey2025 ））。
      INFY 现状（实测）：规范 + `docs/` 全量 `grep -i 'vuln\|CVE'` **零命中** ⇒ 这一轴完全空白；
      同时 crates.io 被策略拦截 ⇒ **不可能**联网取 OSV。
      验收（离线形态）：① 通告库是一个本地 TOML（复用 `src/toml.rs`），条目含 `module-path`、版本范围、
      `symbols[]`（受影响函数全限定名）、码；② `infy mod audit --db <目录>` 报"命中且**可达**"与"命中但不可达"两档，
      可达性用已有的符号表/调用图算（做不到可达性分析就明确降级为"包级命中"并写进偏差，禁止把包级命中说成调用级证据）；
      ③ 无通告库时报专诊断、exit 非 0，**不许**打印 0 findings 冒充干净。

- [ ] G26 **`infy bind cc`：A 轨绑定的脚手架生成器**（这是规范自己欠的一条：附录 C-1 的主路径 (a) 要求
      "`infy` 必须提供 C API 绑定生成的脚手架（目前 §13.4 无对应子命令）"。Zig 的对照教训很直接：
      `@cImport` 已被弃用、改走 `b.addTranslateC` —— 它退出了"语言层直接吃 C"，而 INFY 押的是相反方向，
      所以必须把"生成 + 校验"做实（https://ziglang.org/download/0.16.0/release-notes.html ））。
      INFY 现状（实测）：A 轨有 `#[repr(C)]` + `extern "C"` + 名字哈希块校验（D-38/D-42 两侧 dump/verify），
      `src/atrack.rs` 有绑定消费端，但**没有任何生成入口**，`infy` 的 `NOT_IMPLEMENTED`（`src/cli.rs:76`）里也没有 `bind`。
      验收：① `infy bind cc --header <file> --out <package>` 产出手写形的 `.infy` 声明（不做 C 预处理器全量解析，
      范围 = `docs/internals/` 里写死的可解析子集，越界项**逐条报"未生成"并计数**）；② 产物再过 `infy check` 必须 0 诊断；
      ③ 与 §13.4 的冲突登记偏差（新增子命令是文档级变更，不动容器格式）。

- [ ] G27 **实验性/未完成的开关一律要么有后果、要么显式拒**（Go 的文化是 `GOEXPERIMENT=greenteagc,swissmap,jsonv2` 全在
      release notes 里标"experimental"，SIMD 至今只在实验通道 —— 好处是**用户不会把半成品当成成品**）。
      INFY 现状（实测，两处真洞）：① `infy check --deadlock` 只把 `handler.lint.deadlock_analysis = true`
      写进 `src/diag.rs:329` 的字段，**没有任何分析消费它**，而 `W-0800` 在全仓只出现在 `src/codes.rs:1552`
      ⇒ 这是经验库 infy-unreachable-implementation-branch 里"开关读进结构体没人查"那一格；
      ② `src/lib.rs:99-100` 声明的 §13.4 环境面（`INFY_CACHE`/`INFY_PRIVATE`/`INFY_NOSUMDB`/`INFY_TOOLCHAIN`/
      `INFY_TARGET_DIR`/`INFY_DIAG_COLOR`/`INFY_THREADS`）里，`INFY_NOSUMDB` 与 `INFY_PRIVATE` 目前只出现在
      `src/codes.rs` 的 help 文本，`grep` 不到读取点 ⇒ **文档承诺了、代码没读**。
      验收：① `--deadlock` 在分析落地前改为**具名拒绝**（打印"本 build 未接锁序图分析"并 exit 非 0），
      落地后再摘掉；② 一条常驻测试：枚举 `src/lib.rs` 声明的每个 `INFY_*`，断言它要么被真实读取、
      要么不出现在声明里；③ 一条常驻测试：`usage()` 打印的每个 flag 至少改变一处可观察输出或退出码（金样对照）。

- [ ] G28 **锁文件/哈希格式的"代数"纪律**（Zig 与 Nim 的包管理都栽在格式突变上：Zig 重写 hash 格式后旧哈希全废、
      依赖迁到项目本地 `zig-pkg`，issue 族 #17135/#17942/#25973 都是"同一份依赖两种 hash / 传递依赖必须在根清单列全"；
      Nim 的 nimble 连 semver 都不强制（https://github.com/nim-lang/nimble/issues/130 ）且锁文件有洞）。
      INFY 现状（实测）：附录 E.1 的行格式与 `h1:` 前缀已经**自带代数**（这是优点，要保住），
      `src/pkg.rs` 的 dirhash 有测试；但"未知前缀/旧代数"的处理路径没有专门码与测试。
      验收：① `h1:` 之外的前缀（如 `h2:`）必须**明确拒绝并报"需要更新工具链"**，不许当 dirhash 比对后误报 `E-0560`
      （把"格式不认识"与"内容被换包"混成同一个码是典型可诊断性缺陷）；② 一份旧代数锁文件夹具 + 正反两条测试；
      ③ 迁移规则写进 `docs/internals/`（改格式 = 新前缀，永不就地重定义旧前缀语义）。

- [ ] G29 **目标三元组从"写死在代码"改为"表驱动"**（Go 的教训是端口流失会造成用户侧硬失败：
      windows/arm 从有到废（https://github.com/golang/go/issues/71671 ），每次都是 breaking）。
      INFY 现状（实测）：`--target` 是 5 个 triple 的封闭集、未注册的报 `E-0601`，`//infy:build riscv` 走 `E-0012`
      ⇒ 加一个架构要改代码 + 改规范，这方向对（语言层封闭），但**注册表本身应数据化**。
      验收：① 三元组与其能力（可执行格式、C ABI 串、`ld` 形态、IFBC 是否可用）收进一张表（`src/target.rs` 或数据文件），
      `infy target list --json` 读它；② 新增一个**测试专用** triple 只加表不改判据；③ `E-0601`/`E-0012` 现有测试不退化。

- [ ] G30 **可观测性预算要被测量并写下来**（Go 公开了 gopls 可扩展性预算：v0.12 重写在 28 个头部仓库上平均省 ~75%
      内存/启动（https://go.dev/blog/gopls-scalability ）；这类数字是新工具链取得信任的方式，也是 rust-analyzer 族
      被长期诟病的点）。INFY 现状（实测）：**没有任何性能基线**，`bench` 甚至不在 §13.4（`cli.rs` 的拒绝臂里写明
      "`bench` = §13.4 无此子命令"）。
      验收（按经验库 controlled-variable-experiments 的口径）：① `scripts/perf-baseline.ps1` 固定语料（阶段 [1]-[5]
      全跑一次 + 单文件 [1]-[9] 各计时），**先测噪声底**；两次运行差值 > 噪声底才允许写结论，否则脚本只打印不判定；
      ② 基线数字进 `docs/status.md`（命令 + 秒数 + 机器串）；③ 不承诺门槛，只承诺"可复跑"。

- [ ] G31 **wheel 摄取必须读 `.dist-info`**（Python 生态里"一个 wheel 的运行契约"就是它的 `.dist-info`：
      `RECORD` = 路径+哈希+大小，`importlib.metadata` 靠扫 `*.dist-info` 提供 `version()/requires()/files()/entry_points()`；
      https://packaging.python.org/en/specifications/binary-distribution-format/ 、
      https://docs.python.org/3/library/importlib.metadata.html ）。
      INFY 现状（实测）：`src/btrack.rs:4224 ingest_py_wheel` 对 `dist-info|METADATA|RECORD` 的 `grep` **零命中**
      ⇒ 摄取完的包，任何用 `importlib.metadata` 读自身的代码在 lowering 之后**静默拿不到东西**，构建期无人报警。
      验收：① `RECORD` 逐条核哈希与大小，不符 ⇒ `E-0560` 族（"内容被换包"与"清单缺失"必须两个码）；
      ② `METADATA` 的 `Requires-Dist` 落进 G4 的 `[[deps]]` 行；③ `entry_points.txt` / `METADATA` 缺失 ⇒
      具名诊断（禁止"没有就没有"的静默通过）；④ 一份真 wheel 夹具 + 一份删掉 `.dist-info` 的同款，两条测试各认一边。

- [ ] G32 **能力表的可信度要能自证，而不是靠头注释声称**（这一条是 F58 的制度化：调研发现
      `CapTable::check_alias_agreement` 已经会拒绝"数值行与名字行互相矛盾"，但**没有任何机制发现"整张表版本对不上"**）。
      INFY 现状（实测）：`src/btrack.rs:1231` 能力表按 `(lang, minor)` 取；表头自称"由构建主机上真实安装的工具链生成，不是猜"，
      而 3.13 表恰恰是零数值行 + 3.14 名字集（F58）。
      验收：① 每张表带 `generated_from`（解释器版本串 + `dis.opmap` 的条目数 + 采集时间）且 `table_hash` 覆盖它；
      ② 装载时交叉检查：`generated_from` 的版本与 `[cap] format` 声明的 minor **不等** ⇒ 拒绝装载并报"表是从别的版本搬来的"；
      ③ F58 的每代必有名清单作为第二道；④ `infy ifbc cap check --all` 一次跑完全部表的这类自检。

- [ ] G33 **探针必须声明它拿到的信息是否降级**（PEP 657 的列范围是**可关的**：`PYTHONNODEBUGRANGES` / `-X no_debug_ranges`
      会让位置退化成行级；https://peps.python.org/pep-0657/ 、https://docs.python.org/3/using/cmdline.html ）。
      INFY 现状（实测）：`src/btrack.rs:780,837` 用 `Command::new(python).arg("-E")` 起探针（好 —— 屏蔽用户 site/env），
      但列范围缺失时是**静默回落 `co_lines()`** ⇒ §9.2 的列对齐与 `caret` 规则悄悄变粗，用户看不出差别。
      验收：① 探针回报一个 `positions_degraded: bool`；② 为真时发一条 `W-`（"本次摄取无列范围，行号映射为行级"），
      且 `--diag-json` 的 `spans[].col_*` 不许写猜测值（宁可写 0 并在 note 里说明）；③ 反例：人为设
      `PYTHONNODEBUGRANGES=1` 的语料必须让这条 W- 出现（用 `-E` 时它被屏蔽 ⇒ 测试要显式构造，别指望环境）。

- [ ] G34 **free-threading 是第三个维度，不是"同一个 3.13"**（PEP 703 在 3.13 是实验、PEP 779 在 3.14 转正，
      官方明确 free-threaded 构建**与原构建不 ABI 兼容**：https://peps.python.org/pep-0703/ 、
      https://peps.python.org/pep-0779/ ）。
      INFY 现状（实测）：能力表键只有 `(lang, minor)`；全仓 `grep -i 'gil\|free.thr'` 零命中 ⇒ 拿 free-threaded 解释器
      探针时，INFY 会把它当普通 3.13/3.14 用（opcode 集相近但**对象模型与引用语义不同**，B 轨 lowering 假设的是 GIL 模型）。
      验收：① 探针回报 `sys._is_gil_enabled()`/`Py_GIL_DISABLED` 之类的可判事实，② `[b_track]` 声明里加 `gil = "on"|"off"`，
      不匹配 ⇒ `E-0713` 族的一个专门分支；③ 未支持 free-threaded 前**默认拒绝**并给出路（`isolation = "process"` 或换解释器）。

- [ ] G35 **`@lua` 要从"有表"走到"有管线"**（Lua 官方比 CPython 更硬：`luac` 手册明写"Precompiled chunks are not
      portable across different architectures"，`lundump.c` 会因 `sizeof(Instruction)`/`lua_Integer`/`lua_Number`、
      `LUAC_DATA`、整数与浮点格式不符直接拒载 —— 这恰恰证明 INFY 定宽+大端 IFBC 的方向是对的，
      https://www.lua.org/manual/5.4/luac.html 、https://www.lua.org/source/5.4/lundump.c.html ）。
      INFY 现状（实测）：`src/btrack.rs`（5462 行）里**没有任何** `luac` / `string.dump` 调用；
      `capabilities/IFBC-CAP-lua-5.4.toml` 数值 opcode 行数 = 0（F28 已登记），而头注释自称"Lua 5.4 = 0x19"。
      ⇒ 规范 C-2 定的实现顺序是"`@lua` 先打通管线"，现状是**表先行、管线为零**。
      验收：① 一条 `@lua` 端到端：`luac -o` 产出的预编译块 → 解析头部 → lowering → `infy ifbc verify` → 装载执行 →
      输出与 `lua` 直接跑同一份脚本比对；② 反例：把块的 `LUAC_DATA`/宽度字段改一个字节 ⇒ 专门拒绝码（不许当"不支持的指令"报 `E-0712`）；
      ③ 数值 opcode 必须来自本机 Lua 5.4 实测，不许从手册抄（手册不列全部）。

- [ ] G36 **`isolation = "process"` 这个逃生舱要真的能跑**（规范附录 C-1 的 (b) 出路，也是 CPython 扩展、
      Node addon 这类"原生依赖"唯一诚实的兜底；竞品反例是 Go 的 `plugin`（平台限制一大把）与 Zig 弃用 `@cImport`）。
      INFY 现状（实测）：`src/btrack.rs:3664-3709` 对 `@js/@ts` 发 `E-0716` 并提示走进程隔离，
      但 `src/atrack.rs` 只会 spawn `gcc` ⇒ **没有 process runner**，help 指向了一个不存在的能力（这违反 §0 的"禁止假成功"精神）。
      验收：① 最小 runner：宿主可执行 + §11 的 `HostApi` 事件（JSON over stdio），能跑一个 `@js` hello；
      ② 跑不出来之前，把 `E-0716` 的 help 改成"本 build 未接进程隔离，出路是 A 轨 `@c` 或等 v2.1"，
      **不许**继续指一条没有的路。

- [ ] G37 **类型擦除类语言只能收"可擦除语法"**（这是 JS/TS 轨最大的坑，且业界已经给出闸门：Node 原生跑 TS 的
      Amaro/swc 只处理 erasable syntax，官方点名 `enum`、参数属性、带运行时代码的 `namespace`、import alias 不支持，
      并写明"Node.js does not type check your code"；esbuild 逐文件编译 ⇒ 跨文件 `const enum` 失效；
      TypeScript 5.8 因此新增 `--erasableSyntaxOnly` 做构建期闸门（https://nodejs.org/en/learn/typescript/run-natively 、
      https://esbuild.github.io/content-types/ 、https://devblogs.microsoft.com/typescript/announcing-typescript-5-8/ ）。
      INFY 现状：`@js/@ts` 在 v2.0 明确不摄取（C-2 排到 v2.1）⇒ **不做可以，做半截不行**。
      验收（v2.1 的前置闸）：① 一份"可擦除语法"封闭清单进 `capabilities/`，清单外构造逐个具名码拒绝；
      ② 语料含 `enum`/`namespace`/参数属性/`import =` ⇒ 四条诊断、零 AST 静默丢弃（这是经验库
      infy-spec-ident-vs-keyword-trap 那一族在 B 轨的翻版：解析器吃掉构造 = 下游永不会报警）。

- [ ] G38 **原生互操作要有一层"可钉住 ABI"的稳定面**（Node 的 native addon ABI **每个大版本都变**，官方推荐 Node-API 作稳定层
      （https://nodejs.org/docs/latest/api/addons.html ）；CPython 的 `abi3`/PEP 384 存在但**不被强制**，
      audit wheel 若违规会"崩溃、不可预期行为、甚至可利用的内存破坏"（https://peps.python.org/pep-0384/ 、
      https://github.com/trailofbits/abi3audit ）；平台标签也不是文件名策略：PEP 600 用
      `manylinux_${GLIBCMAJOR}_${GLIBCMINOR}_${ARCH}` 取代 571/599，`auditwheel` 靠容器构建 + patchelf 兜住
      （https://peps.python.org/pep-0600/ 、https://github.com/pypa/auditwheel ））。
      INFY 现状（实测）：A 轨只有 `abi = "C"` + `#[repr(C)]`；`E-0714 BinaryWheel` 拒绝一切非 pure wheel（`btrack.rs:640`），
      没有 abi3 概念，也没有 glibc/符号审计的等价物 ⇒ **拒绝是对的**，但拒绝之后用户没有任何"我这层 ABI 稳不稳"的判据。
      验收：① `infy artifact info` 打印 A 轨链接的每个外部符号（名字 + 绑定来源 + `#[link]` 声明），
      ② 一份 `docs/internals/abi-classes.md` 写明三档（纯 C ABI / 厂商稳定层（abi3、Node-API）/ 无稳定层 ⇒ 只能进程隔离），
      ③ 无稳定层的绑定在 `infy check` 阶段就发 `W-` 指路，别到 `[9]` 链接期才炸。

- [ ] G39 **把 IFBC 的字节格式补齐到"第三方能自己产出可装载镜像"**（Java 是这一层的行业参考：JVMS 把 §4.9 结构校验与
      §4.10 类型检查分开，后者靠 `StackMapTable`（class 文件 ≥ 50.0），甚至还有 §4.10.2 的类型推断兜底
      （https://docs.oracle.com/javase/specs/jvms/se21/html/jvms-4.html ）；反面教材是 GraalVM native-image：
      可达性元数据靠 `native-image-agent` 采集，缺条目不是构建失败而是**运行时** `MissingReflectionRegistrationError`
      （https://www.graalvm.org/latest/reference-manual/native-image/metadata/ ）—— INFY 的构建期扫描就是为了赢这一局）。
      INFY 现状（实测）：附录 C-7① 明写 `line_map` 压缩编码与 `exception_table` 字节布局**未定**；
      `runtime/fixtures/ifbc_py_unit.bin`（1062 B）是现有唯一的外部形态夹具。
      验收：① 两个布局在 `docs/internals/ifbc-encoding-rust.md` 与 C 侧文档里给出**逐字段偏移表**；
      ② 一份"由文档独立构造"的镜像（不是 INFY 自己吐的）能过 `infy ifbc verify` 并被装载执行；
      ③ 三条破坏夹具（越界跳转、异常表区间重叠、行映射不单调）各命中一个确定检查项与码。

- [ ] G40 **单文件产物的"自身定位"与"签名边界"要写清**（竞品公开痛点：PyInstaller onefile 每次运行解到
      `_MEIxxxxxx`、注入 `sys.meta_path` 钩子，未签名构建会撞 macOS 的 Smart App Control（issue #6747）；
      python-build-standalone 自己列的 quirks 里有"musl 静态构建禁扩展""Windows 无 `pip.exe`""libedit 而非 readline"；
      Bun 单文件要求 `.node` 直接 require、非嵌入路径按 CWD 解析（https://pyinstaller.org/en/stable/advanced-topics.html 、
      https://github.com/pyinstaller/pyinstaller/issues/6747 、https://gregoryszorc.com/docs/python-build-standalone/main/quirks.html 、
      https://bun.sh/docs/bundler/executables ）。
      INFY 现状（实测）：不解压、不注入钩子 ⇒ **这一类坑结构性不存在**（要在 README 明说，这是优点）；
      但没有"产物读自身路径"的入口，也没写"签名/公证不在 v2.0"。
      验收：① 一个只读的"自身定位"能力（`env` 或 `std.host` 下一档），返回产物路径且带"未链接文件系统时的显式失败"；
      ② README 的安全段补两段：结构性免疫（零依赖、无 build script、不解压、无运行时代码生成）
      与**不承诺**（不认证作者、v2.0 不做 OS 签名，见 G6/G21），并把 F58 这类"能力表版本谎报"列为已知限制。

### 阶段 G 的调研出处（逐条可回查）

- Rust 版本化事实：`[lints]` 工作区表 1.74；`#[expect]`/`lint_reasons` = RFC 2383、1.81 稳定；
  MSRV 感知解析与 strict provenance = 1.84；`#[diagnostic::on_unimplemented]` = 1.78；`rust-lld` 进 x86_64-linux = 1.90；
  增量被默认关闭 = 1.52.1。出处见 https://blog.rust-lang.org/ 各版本发布页。
- 供应链真实事件（本轮独立复核过出处）：官方博客条目《Supply chain attack on arrayref》（blog.rust-lang.org 首页
  2026-08-20 列出；同一 URL 被 JPCERT/CC 周报引用 http://www.jpcert.or.jp/m/wr/2026/wr260826.html ）。
  受影响的三个 crate 与恶意版本在线时长：**arrayref 0.3.10 = 86 分钟、internment 0.8.7 = 90 分钟、
  append-only-vec 0.1.9 = 107 分钟**；载荷写在**构建脚本**里、编译期即以完整机器权限执行。
  ⇒ INFY 零依赖 + 无 build script + 无第三方过程宏（附录 F.1）是**结构性免疫**，这段要写进 README 安全表（G40②），
  但"免疫"不等于"安全"：换包风险仍在，所以透明日志那一格是 G21。
- B 轨证据的**一手来源**已在各条内联（marshal/dis/py_compile 文档、PEP 384/600/657/703/735/740/779、
  luac 手册与 `lundump.c` 源码、JVMS 第 4 章、Node/esbuild/TypeScript 官方页）。
  **本轮亲测的一条**：`capabilities/IFBC-CAP-py-3.13.toml` 与上游
  `https://raw.githubusercontent.com/python/cpython/3.13/Include/opcode_ids.h` 对不上（F58）——
  这条是本阶段唯一"由调研发现、由本会话独立复核、结论可复跑"的缺陷，其余竞品结论**都要在下一次引用前重新回查**。
- `gh`/实时网络取不到的具体编号（rust-lang#14595、advisory-db#3161、#120924、#68560）在本文档里**不引用**，
  避免把未独立复核的编号当证据；Guppy / Roc / Kotlin K2 quick-fix / Scala 3 diff / Zed multi-buffer 这几家
  在本轮调研中**没能定位到一手页面**（swift-guppy 两处 404、仓库搜索零命中）⇒ 不作为任何一条 G 的立论依据。

## 2. 当前指针
> **cloud-daily-20261228 轮（云主机）：F69、F73、F74 勾 `[x]`，下一任务 F70（仍被 std.* 调用接入挡着），其后 F72；阶段 G 未动**。
> F69：`.inf sum` 运行时自校验（构建期 `dirh` 期望表编入宿主镜像、`infy_sum_self_check` 逐行比对、不符 `E-0560` + exit 3，偏差 D-77，`scripts/f69-sum-selfcheck-probe.sh`）；
> F73：TypeAlias/Static 的 `dyn` 在 trait 注册后校验（`E-0131`/`E-0167`）；F74：同包重名 const 阶段 [4] `E-0053` 拒绝；
> 编译器优化：常量折叠扩展到安全移位、一元 `!`/`-`、纯常量 `&&`/`||`、常量比较与 `as` 转换（越界/非纯常量仍走 checked 路径）；
> Unix 适配：`scripts/f18-dump-compare.sh` 在 Linux/Darwin 链接加 `-lpthread -lm`；`runtime/test_rt.c` 用 `_POSIX_C_SOURCE`
> 暴露 `nanosleep`、包装 `freopen`/`fread` 返回值，`gcc -Wall -Wextra` 零告警，C harness **32482 assertions / 0 failures**；
> Linux 单测 **719 passed / 0 failed**（开工 714/0，+5）。
>
> **cloud-daily-20261227 轮（云主机）：F67、F68、F71 勾 `[x]`，下一任务 F69（F70 需先把 std.* 调用接进 codegen）；F72/F73/F74 仍未修**。
> F67：§5.5 item 可见性在 Rust 前端按 8 类 item 落地（`sema.rs` 的 `visibility_allows` / `require_visible`）；
> F68：§9.7 新增 `E-0571`「dirhash 形态不合法」（D-76），`scripts/check-doc-codes.py` 机检文档码号引用；
> Unix 适配清掉 Linux 26 条基线失败（`infy_rt.c` 缺 `<stddef.h>`、链接器 PE 标志按平台分流、conformance
> `@HOST_OS@` 占位符、Python 解释器选择优先稳定且能力表随版本发布者），Linux 基线 **674/26 → 0 failed**；
> 编译器优化：`codegen` 整型字面量二元表达式常量折叠（溢出/除零/`MIN / -1`/移位仍走 checked 助手），
> 新增 `literal_integer_binary_expressions_fold_only_when_checked_safe`；F71 补 C 侧两格越界校验与
> `scripts/f71-refuse-probe.sh`；Linux 单测 **714 passed / 0 failed**。
>
> **cron-67 轮收尾（2026-11-29）：F66 勾 `[x]`，下一任务 F67；F72/F73/F74 仍未修**。
> `dump_of` 已由 F60 使用；本轮只将两个测试函数名改为 snake_case。**700 passed / 0 failed** 不变，test target 告警 **2 → 0**，check **exit 0 / 0 warning**。实现与本段同一提交；推送结果以日志与独立 API 回查为准。


> **cron-66 轮收尾（2026-11-29）：F65 勾 `[x]`，下一任务 F66；F72/F73/F74 仍未修**。
> F65 采用验收②：`write_fmt` 仍在阶段 [4] 以 `E-0202` 明确拒绝并注明无运行时入口；`E-0181` 不再推荐不存在的 `fmt_dynamic`，只建议字符串字面量格式串。偏差 **D-75** 已登记。
> **698 → 700 passed / 0 failed**（`codes` 9→10、`sema` 75→76）、check **exit 0 / 0 warning**（test target 2 条既有 warning）；release CLI **5/5 PASS**、2 处变异全部证红并恢复。实现与本段同一提交；推送结果以日志 VERIFY 行和独立 `gh api` 回查为准，未预填。

> **cron-65 轮收尾（2026-11-29）：F62 勾 `[x]`，下一任务 F65；F72/F73/F74 仍未修**。
> 用户枚举带载荷构造器在阶段 [4] 定为 ADT，阶段 [7] 复用 tag+payload，阶段 [8] 发联合初始化，真实链节点 match/run 成功。
> **693 → 698 passed / 0 failed**（`sema` 71→75、`codegen` 45→46）、check **exit 0 / 0 warning**（test target 2 条既有 warning）；release CLI **13/13**、9 处变异全部证红并恢复。tour 七连与 C 四链通过；conformance **85 = 79/0/6，exit 1**。两路独立审查子代理 403，未声称审查完成。
> 实现提交 **`16c57af8529a60a34dbbf1484e35bd659bdf0f00`**；推送脚本两次均因传输失败，独立 API 复核远端仍为 `2ae1330dd226776af6d23428948922478057d79a`，本地欠账 1；已停止重推。

> **cron-64 轮收尾（2026-11-29）：F61 勾 `[x]`，下一任务 F62；F72/F73/F74 仍未修**。
> 五类模式不匹配新增 `E-0075`，失败绑定恢复为 `Invalid`，`@` 子模式与枚举具名变体字段边界已接通；owner 判据未放宽。
> 基线 **689 → 693 passed / 0 failed**（`sema` 67→71）、check **exit 0 / 0 warning**（test target 2 条既有 warning）；release CLI **29/29**、12 处变异全部证红并恢复。tour 七连与 C 回归通过；conformance **85 = 79/0/6，exit 1**。两路独立审查子代理 403，未声称审查完成。
> 实现与本段同一提交；推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以日志 VERIFY 行和独立 `gh api` 回查为准，未预填。

> **cron-63 轮收尾（2026-11-29）：F60 按验收①勾 `[x]`，下一任务 F61；F72/F73/F74 仍未修**。
> IFBC `0x6A ret.const k,ty` 已贯通 Rust 编码/装载校验、C VM 标量构造返回与双侧 canonical 比较；`with`/`assert` 未实现，不在完成范围内。
> 基线 **683 → 689 passed / 0 failed**（`btrack` 37→40、`ifbc` 22→25）、check **exit 0 / 0 warning**（test target 3 条既有 warning）；F60 定向 Rust 6/0、C 两侧 267/267，三处变异证红并逐字节恢复。3.13 使用真实 opcode/magic 的合成 dump，本机无 3.13 解释器，未声称真实 `.pyc` 端到端。
> 交付实现与本段同一提交；推送只调用一次 `scripts/push-branch.ps1 -Branch toolchain`，实际结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填。

> **cron-56 轮收尾（2026-11-28）：F50 勾 `[x]`，下一任务 F52；F72 仍未修**。
> `infy init <path>` 保留完整路径：相对路径按 CWD 解析，绝对路径直接使用；磁盘位置、stdout 的 created 路径与清单 `[module].path` 指向同一目标，Windows 反斜杠经既有 TOML 编码器原样往返。
> 基线 **656 → 659 passed / 0 failed**（`cli` 64→67）、check **exit 0 / 3 条既有 warning**；release e2e **12/12 PASS**、两处变异证红并复原、control 全绿；tour 七连全 0，rt **32398/0**，IFBC **180/180 ×2**；conformance **85 = 79/0/6，exit 1**。
> 开工曾先误取 `prod-loop-99`，确认 RUNLOG 末行后立即释放，再取正确锁 `prod-loop-56`；没有删除他人锁。实现提交 **`d9a80b073a93eb5ba01e0aa07be6e6c8b73dd5a3`**。
> 本轮不跳号；F51 已完成，下一任务为 F52。推送结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填。

> **cron-57 轮收尾（2026-11-29）：F52 勾 `[x]`，下一任务 F54；F72/F73/F74 仍未修**。
> 声明类型在注册阶段只解析一次，检查阶段复用；const 全部前置登记后定点求值，值和类型共用 package 限定查找；阶段 [8] 按同一 package 身份发射符号；impl Event 与 Fn 都先注册。
> 基线 **659 → 664 passed / 0 failed**（`sema` 53→57、`codegen` 39→40）、check **exit 0 / 3 条既有 warning**；release e2e **6/6 PASS**、十一处变异证红并复原、七条 control 全绿；tour 七连全 0，rt **32398/0**，IFBC **180/180 ×2**；conformance **85 = 79/0/6，exit 1**。

> **cron-58 轮收尾（2026-11-29）：F54 勾 `[x]`，下一任务 F55；F72/F73/F74 仍未修**。
> `resume` 按 §8.1 归为连携语句：删除普通 AST 形状，chain 顶层报 `E-0300`，宿主连携块接受 `resume`/`resume()`。
> 基线 **664 → 665 passed / 0 failed**（`parser` 16→17）、check **exit 0 / 3 条既有 warning**；release 成对验收通过；tour 七连全 0；conformance **85 = 79/0/6，exit 1**。
> 开工按 RUNLOG 取 `prod-loop-58`，状态确认持锁；未删除他人锁。实现提交 **`25c9683b4d4cffe0e539978580f4821a06cf85ef`**。

> **cron-59 轮收尾（2026-11-29）：F55 勾 `[x]`，下一任务 F56；F72/F73/F74 仍未修**。
> 显式 return 与所有路径返回的 if/match/块不再误报；缺 else、guard、可穿过路径、空体与 break 仍拒绝；后端不为返回路径生成结果临时量，并区分标量与聚合零初始化。
> 基线 **665 → 672 passed / 0 failed**（`sema` 57→63、`codegen` 40→41）、check **exit 0 / 3 条既有 warning**；release e2e **14/14 PASS**、9 处变异证红并复原、control 全绿；tour 七连全 0；conformance **85 = 79/0/6，exit 1**。实现提交 **`cfcd41da813c8f21390bfbd93724e44553935193`**。
> 本轮不跳号；下一任务为 F56。推送结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填。

> **cron-61 轮收尾（2026-11-29）：F57 勾 `[x]`，下一任务 F59；F72/F73/F74 仍未修**。
> 8/16/32 位左移与有符号/无符号右移均接入宽度特定运行时入口，越界仍是运行时 `R-0007`；有符号右移用无符号视图显式符号扩展，不依赖 C 的实现定义行为。128 位与 bool 移位仍显式拒绝。
> 基线 **677/1（F50 夹具残留，单测复跑通过）→ 680/0**、check **exit 0 / 3 条既有 warning**；release e2e **19/19 PASS**、3 处变异证红并复原、control 全绿；tour 七连全 0，C11 **12512** / 产物 **205951** / build-id 未变 / 节点表 7/8/9/10/16/20；C 四链 rt **32426/0**、IFBC **180/180 ×2**、cmp 相同；conformance **85 = 79/0/6，exit 1**。实现提交 **`fcd318b372d5fe6764263942e398d454f534ee11`**。
> 下一任务为 F59。推送结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填。

> **cron-60 轮收尾（2026-11-29）：F56 勾 `[x]`，下一任务 F57；F72/F73/F74 仍未修**。
> const/static 先登记声明与类型再检查初值，前向引用不误报；构造器载荷与 match 整数字面量获得期望类型；无后缀 `i64::MIN` 按 §2.8 在 `i64`/`isize` 上下文通过，C11 发 `INT64_MIN`。
> 基线 **672 → 678 passed / 0 failed**（`sema` 63→67、`codegen` 41→43）、check **exit 0 / 3 条既有 warning**；release e2e **23/23 PASS**、5 处变异证红并复原、5 条 control 全绿；tour 七连全 0；C 四链 rt **32398/0**、IFBC **180/180 ×2**、cmp 相同；conformance **85 = 79/0/6，exit 1**。实现提交 **`4131eb4243107b7cdca9a4afdce3ad836e1228d8`**。
> 本轮不跳号；F53/F54 已完成，下一任务为 F55。推送结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填。

> 开工按 RUNLOG 取 `prod-loop-57`，脚本判为 RENEW/TAKE；日志显示 2026-11-28 22:49 有同名未收尾遗留锁，已确认无活跃会话后按超期遗留接手，未手动删除他人锁。实现提交 **`b149b21fc3cbc00f5dd96f4acc2439b358599b23`**。
> 本轮不跳号；F53 已完成，下一任务为 F54。推送结果以 `logs/push-branch.log` VERIFY 行和独立 `gh api` 回查为准，未预填。

> **cron-55 轮收尾（2026-11-28）：F49 勾 `[x]`，下一任务 F50；F72 仍未修**。
> F49 将诊断坐标与生成身份分离：源码 generation=0，derive 节点按文件序分配稳定非零身份，类型表与阶段 [8] 函数体配对均改用完整 Span；同一派生体的整型/字符串字面量各自读回类型，同坐标方法各自配对函数体。
> 基线 **654 → 656 passed / 0 failed**（`derive` 58→59、`codegen` 38→39、`sema` 53 不变）、check **exit 0 / 3 条既有 warning**；三处变异证红并复原，release e2e PASS；tour 七连全 0，rt **32398/0**，IFBC **180/180 ×2**；conformance **85 = 79/0/6，exit 1**。
> F48 欠账已补清：远端 `9c324073c723ba198e619b98286a2ad3f1c7bb3b`，覆盖该交付树的 run `46137265210` completed/success；其 head 是 docs-only `9c32407`，源码树包含 F48 实现 `1e6962a`，不存在独立的 implementation-head run。
> 实现提交 **`bc80fa52b31c80810bd488a2025831be8639510a`**。F49 只消除类型键碰撞，F35 仍阻断 derive 的 check/build；本轮不跳号，下一任务为 F50。

> **cron-54 轮收尾（2026-11-28）：F48 勾 `[x]`，实现提交 `1e6962a`，推送未完成；下一班先补推再取 F49；F72 仍未修**。
> F48 用每线程 TLS owner 标记允许 host 同线程互递归，其他线程仍串行；第 2 层真实返回、第 9 层报 `R-0902`，panic 回滚与跨线程串行均有锁点。
> 基线与收尾均 **654 passed / 0 failed**、check **exit 0（缓存无输出）**、测试编译 **3 条既有 warning**；e2e PASS、四处变异证红且 control 全绿，rt **32398/0**；tour 七连全 0，产物 **205001**（镜像 203850），build-id 未变；conformance **85 = 79/0/6，exit 1**。
> 本轮唯一一次推送调用在 17:30 执行，两次 HTTPS 传输均失败；独立 `gh api` 确认远端仍为 `936464a`，本笔交付欠账 1。下一班先补推，再按顺序取 F49；G9 与既有卫生欠账不在范围。

> **cron-47 轮收尾（2026-11-28）：F41 勾 `[x]`，下一任务 = F42；F72 仍未修**。
> F41 已把对象安全 trait 的真实 impl 上转接进阶段 [4]（D-62），声明类型保留为 `dyn`；阶段 [8] 仍按 D-50(c) 拒绝发射。
> 基线 **622 → 631 passed / 0 failed**（首轮 628，复核 +3）、check **0 warning**、release **9/9** 与 tour/C/conformance 回归通过。
> 本轮不跳号；按顺序取 F42（`impl` 方法体里的 `self.field`），不得把 F41 读成 vtable 已实现。

> **cron-44 轮收尾（2026-10-19）：本轮交付 = 指针 ① 的欠账（回查 + 换数）+ 三条现状更正；F17/F19 保持 `[ ]`；本段取代上面 F18 轮那段的「下一轮」** ——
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
> **①b 但本笔自己的推送失败（下一轮开头第一件事）**：`push-branch.ps1 -Branch toolchain` 本班次跑了**两批、共 4 次 TRY 全败**
> （TRY#1 `Recv failure: Connection was reset`、TRY#2 `Failed to connect to github.com:443 after 21054 ms`，
> 脚本 VERIFY = `push_rc=128 远端=6d8413b… 本地=6440593…`）⇒ **现算欠账 2**（`469e74c` + `6440593`，
> 加本行做账提交后 = 3，一律现算）。同一时刻 `gh api` 正常 ⇒ 仍是 `github.com:443` 抖动：不改 git 配置、不换凭据、
> 不循环轰炸。欠账清掉之前，本轮 README 那些"远端实录"数的**唯一凭据仍是本机那份 `target/scratch/run29.log`**。
> **② 取活实测**：F17 仍 `[ ]`（探针复跑 = **exit 2 + 2 条** `E-0101`/`E-0110` ⇒ ②格仍被 F70 挡）；顺延 F19
> ⇒ (b) 已由 D-35(c) 记录并单跑锁点 **1 passed**，(a) 需要两格且第①格 = **F40**（判据、grep 数都写在 F19 条目的 cron-44 批注里）。
> **③ 本轮据此把「下一轮该取哪条」改成 F40**：它排在 F70/F71 之前，不是插队；F19(a) 的第二格（stdout 通道本身）
> 要等绑定面通了才谈得上发射，且发射前先裁一条偏差（§10 没有 `std.io` 小节，STD 表 0 行 `std.io.*`）。
> **④ 还欠着（本轮没做，别当已做）**：`Bad::EnvTableEscapesBlob`、`infy_art_env_check`、`infy_lock_acquire` 三条声明校验的
> **变异探针**仍未证红（形状照 `scripts/f16-mutation-probe.py`）；F68（§1 引用的码号回核到 `codes.rs`）、F53 的前进守卫清点、
> F63 形状其余调用点照旧欠。**⑤ 措辞红线不变**：不许写「锁键声明已被真程序校验」（表仍恒空）、不许写「两侧段表判据等价」（F71）。
> **基线（本机 `-j 1`）**：开工 **619 passed / 0 failed**、`cargo check --offline --lib` **0 error / 0 warning** ⇒ 收尾同数
> （本轮零 Rust / 零 C 改动 ⇒ 产物字节不变，不触发本机数换数）。

> **F18 轮收尾（2026-10-19，cron-43）：F18 勾 `[x]`，新登记 F71 未修；本段取代上面 F17 轮那段的"下一轮"** ——
> 交付 = **两份工具第一次在同一夹具上逐行可比**（F17 的红线②只做到"同一份字节给同一个结论"，本轮把它扩展到段表）：
> C 侧 `infy_art_dump_meta` 的 `meta` 行改打真的 `INFY_META_FIXED_BYTES`（此前写死 `len=0`）、块标题改成
> `segments (blob-relative)`、补 `resource_keys`/`env_offsets`/`rodata` 三行（`rodata` 要 `InfyMetaFixed`
> 新增 `off_rodata/len_rodata` 并按 `INFY_META_OFF_RODATA=120` 解析 —— 常量早就在 `infy_rt_internal.h:341`，
> 只是没人读）；顺带修 `infy_art_read_file` 的报错装配（非终止 `InfyString` 被当 `%s` 打 ⇒ `%.*s` + `infy_string_drop`）；
> 新工具 `runtime/art_dump_main.c` 只由比对脚本编译，**不进任何 CI 编译行**。
> **基线（本机 `-j 1`）**：开工 **619 passed / 0 failed** ⇒ 收尾 **619 / 0**（本轮零 Rust 改动）、
> `cargo check --offline --lib -j 1` **0 error / 0 warning**、rt **32382 → 32387 / 0**（+5 = `test_rt.c` 里那段
> **手写** 12 行期望块的 CK，数字抄自另一侧工具、不由被测代码算出）、两份 `-c` 编译各 stderr **0 字节**、
> tour `fmt --check / check / build / run / test / build --verify-reproducible` 六连 exit **0**、
> 产物 **204548 → 205060**（宿主镜像 203397 → 203909，blob 1087 一字未动 = `infy_rt.c` 机器码 +512）、
> `bash scripts/f18-dump-compare.sh --apply` **exit 0 / 7 条探针全 PASS**（夹具与 tour 真产物两份各 **12 行逐字节相同**；
> 把 `len=208` 手写回 `len=0` 后 `diff` 变红；读不存在的容器 ⇒ exit 1 + stderr 整行 82 字节干净）、
> `python scripts/check-doc-numbers.py` 见下。**换数走 `scripts/sync-doc-numbers-f18.py`**（12 条规则逐条报命中数，
> 新串吃掉旧串才谈得上幂等，重跑报 ALREADY）。
> **远端回查（本轮做的，指针①那格已兑现）**：覆盖 F17 交付树的 run **#28**（`39181242747`，push `af8860d`）=
> **success**，步 7 **619 passed / 0 failed**、步 8 告警 **0**、步 10 rt **32382 assertions, 0 failures**、
> 步 11 两条 IFBC 各 **180/180**、步 12 tour 产物 **226689**（宿主镜像 225538 + blob 1087 + 段尾 64）
> ⇒ README 的"最新一条远端实录"已从 run #13 换成 #28（`scripts/sync-doc-numbers-f18.py` 第 7–10 条规则）。
> **措辞红线**：① 本轮**没有**给 C 侧的 `rodata` 解析补越界校验 ⇒ 不许说"两侧段表判据等价"，见 **F71**；
> ② F17 那条红线不变（`ResourceKeys` 的表还恒空，`std.chain.lock` 仍过不了 `infy check`，**F70/F40**）；
> ③ `runtime/art_dump_main.c` 是比对工具不是产品入口，别把它写成"infy artifact sections 的 C 版命令"。
> **下一轮 = ①** 现算欠账补推 + 回查**覆盖本轮交付树**的那条 run：步 7 应仍 **619/0**、步 8 告警 0、
> 步 10 rt **32387**、步 11 两条 IFBC **180/180** + `cmp`、步 12 tour 六条全 exit 0 且产物字节 = runner 的新数
> （本轮又改了 `infy_rt.c` ⇒ README/status.md 的**本机**数已是 205060，runner 侧要等那条 run 出来再换，
> 换数别再手改，照 `sync-doc-numbers-f18.py` 的形状写一份 f19 的）；`cancelled` 既不是红也不是绿。
> **②** §1 第一个 `[ ]` 仍是 **F17**（②格被 **F70** 挡着，F70 的根在 **F40** 的绑定面）；卡住就按 §1 顺延 **F19**
> （(a) 定一条 stdout 通道让某条真程序的 stdout 非空并被逐字节断言、(b) §13.4 的 `--arg/--feature` 接进真消费者或记偏差）；
> **F71 是本轮新登记的、位置在阶段 F 末尾**，按 §1 自上而下它排在 F19…F70 之后，别插队。
> **③ 上一轮欠的变异探针仍然欠着**：`Bad::EnvTableEscapesBlob`、`infy_art_env_check` 与 `infy_lock_acquire`
> 的声明校验都没证过"摘掉判据后测试会变红"（本轮只证了段表那条的牙齿）；形状照 `scripts/f16-mutation-probe.py`。
> **④ 卫生欠账不变**：F68（§1 引用的码号回核到 `codes.rs`，脚本化）、全仓 `while !at(…) && !at_end()` 的
> 前进守卫清点（F53）、"返回 `(树, 消耗数)`" helper 的其余调用点（F63 形状）。
> **⑤ 本轮踩到的环境事实**（已进经验库）：Git Bash 把 argv 按 **CP936** 交给原生 C 程序，而 `infy_fs_read_all`
> 按 UTF-8 解码 ⇒ 仓库根含中文时，**任何含中文的绝对路径都打不开**（实测 `CreateFileW` 失败）。C 侧工具的
> 路径参数一律用仓库相对路径 + `cd "$REPO"`。

> **F17 轮收尾（2026-10-19，cron-42）：F17 只过两格、保持 `[ ]`，新登记 F70 未修；本段的"下一轮"已被上面 F18 轮那段取代** ——
> 交付 = **§11.2 的 `EnvOffsets` 第一次进产物（Rust 写 + C 读 + 两侧同一判据）**，裁定 = 偏差 **D-60(a)–(h)**：
> `artifact::EnvRec` + `Content.env_offsets` + `write()` 在 `ResourceKeys` 之后发一条**自描述行数**的区段
> （208 字节冻结记录连条数槽位都没有 ⇒ 位置沿用 D-32 推导、条数写在区段自己的 4 字节头里），
> `env_region()/env_offsets()` 推导读法，`infy artifact info` 打 **11 行** `env.*`，`dump_sections` 与
> `describe_offset` 认这一格（顺带补上此前会打成"区段间隙"的 `ResourceKeys`）；C 侧同步：
> `infy_env_layout_hash()` 里那份匿名 `fields[11][2]` 提成 **`g_env_fields`**（一份表同时喂哈希与对账），
> 新增 `infy_art_env_at/count/row/offset_of/check` + `infy_art_lock_key_index`，`infy_art_read_file` 加
> "条数越界即拒"，`infy_art_dump_meta` 渲同 11 行并**多收一个 `blob_len`**，`infy_runtime_start` 按
> §11.3 第 3 步对账（不符 ⇒ `R-0905`；缺表 = 0，不是红），`infy_lock_acquire` 有声明表而名字不在表里
> ⇒ `R-0004` + 点名 §11.2。夹具 `INFY_REGENERATE_FIXTURE=1` 重生成 **730 → 1079 字节**，`test_rt.c` 的
> `build_artifact()` 改成**真的**按推导规则摆放（旧写法把空 `export` 顶在 200，两张推导表都会落进池里）。
> **基线（本机 `-j 1`）**：开工 **613 passed / 0 failed** ⇒ 收尾 **619 / 0**（+6 全在 `artifact` 18 → **24**）、
> `cargo check --offline --lib -j 1` **0 error / 0 warning**、`cargo build --offline --release -j 1` exit **0**、
> rt **32353 → 32382 / 0**（+29，两份 `-c` 仍 stderr 0 字节）、两条 IFBC **180/180** + `cmp` 无差异、
> tour `fmt --check / check / build / run / test / build --verify-reproducible` 六连 exit **0**、
> 产物 **200700 → 204548**（宿主镜像 203397 + blob **1087** + 段尾 64；**C11 12512 与 build-id
> `d7c4408e…370015` 一字未动** —— 增的是 `infy_rt.c` 的镜像 +3499 与区段 +349）、
> `infy conformance --report` 仍 **83 = 77/0/6 ⇒ exit 1**（92.8%）、`python scripts/check-doc-numbers.py`
> **exit 0 / PASS total=619 modules=23 table_rows=23 status_terms=23**。
> **措辞红线（本轮新增，别踩）**：① 不许写"锁键声明已被真程序校验"——校验代码在（C 侧三条断言用夹具里
> 那条真实键），但喂它的前端表**恒空**：`std.chain.lock("db")` 过不了 `infy check`（实测 exit 2 + `E-0101`/`E-0110`），
> 见 **F70/F40**；② 不许写"两侧装载期校验等价"——本轮只做到"同一份字节给同一个结论"（`Bad::EnvTableEscapesBlob`
> ↔ C 的 `artifact rejected: the EnvOffsets row count escapes the blob`）；③ §11.3 第 3 步的接线点是
> `infy_runtime_start` 读**自身**容器，动态装载 `.infib` 那一路仍无落点；④ `infy artifact info` 打 11 行只对
> **真程序产物**成立，手写/旧容器打 `n_env_offsets 0`（不是缺行，也不是红）。
> 既有红线不变：覆盖 83/2300 ⇒ 不得声称"INFY v2.0 兼容"；"两侧装载期校验等价"不许讲（F26 / D-42）；
> 派生代码的类型标注不可信（F49）；`return v;` 收尾仍无条件 `E-0053`（F55）；带载荷的用户变体仍造不出来（F62）；
> `fmt` 的 §10.11 trait 面只对实参是标量时成立（F65/F35）；`.inf sum` 的运行时自校验仍无落点（F69）。
> **下一轮 = ①** 现算欠账补推 + 回查**覆盖本轮交付树**的那条 run：步 7 应打 **619 passed / 0 failed**、步 8 告警 0、
> 步 10 rt **32382**、步 11 两条 IFBC **180/180** + `cmp`、步 12 tour 六条全 exit 0；**README 第 21 行那条 runner 产物
> 数字（221823 / blob 738）仍属 F16 的 run，本轮只就地标注"待回查换新"，下一班要把它换成新数**；
> `cancelled` 既不是红也不是绿。**②** §1 第一个 `[ ]` 仍是 **F17**（只剩"前端把 `std.chain.lock` 的字面量按字节序
> 排序去重收进 `Content.resource_keys`"那一格，被 **F70**（接 **F40**）挡着；卡住就按 §2 顺延 **F18**）——
> **F18 的落点已被本轮动过**：`infy_art_dump_meta` 现在收 `blob_len`，`meta` 段那行仍写死 `off=0 len=0`，改它不必再动签名。
> **③ 本轮欠的一次验证**：没跑变异探针——`Bad::EnvTableEscapesBlob`、`infy_art_env_check` 与 `infy_lock_acquire` 的
> 声明校验都只有"新增测试 + `mode 3` 反例"，没证过"摘掉判据后测试会变红"；形状照 `scripts/f16-mutation-probe.py`
> （要求指定那条测试变红、`finally` 按字节复原 + sha256 复验）。**④ 卫生欠账不变**：F68（§1 引用的码号回核到
> `codes.rs`，脚本化）、全仓 `while !at(…) && !at_end()` 的前进守卫清点（F53）、"返回 `(树, 消耗数)`" helper 的
> 其余调用点（F63 形状）。**⑤ 本轮脚本可复用**：`scripts/sync-doc-numbers-f17.py`（29 条规则逐条报命中数，两条锚点
> 不符被它自己挡下；字节级读写 + CRLF 计数守卫）。

> **F16 轮收尾（2026-10-19，cron-41）：F16 勾 `[x]`，新登记 F68/F69 未修；本段已被上面 F17 轮那段取代，其"下一轮"不再有效** ——
> 交付 = **阶段 [10] 的 `.inf sum` ↔ `MODULE.infy.lock` 逐条比对**（裁定 = 偏差 **D-59(a)–(g)**）：
> `artifact::Artifact::sums()`（读侧解码器第一次存在）+ `cli::dirhash_shape`（§5.8 第 1 项形态门禁）+
> `cli::sum_verify_text`（**双向**逐条）+ `artifact_cmd` 的 `verify` 分支 ⇒ `infy artifact verify <产物>
> [<MODULE.infy.lock>]`。**F16 的验收行本身是假账**：它写「用已有的 §5.8 族码 `E-0580`/`E-0583`」，这两个码
> 在 §9.7 与 `codes.rs` 里**都不存在**（05xx 止于 `E-0570`）⇒ 本轮按规范落 `E-0560`，假账登记为 **F68**。
> **基线（本机 `-j 1`）**：开工 `cargo test --offline --lib -j 1` **606 passed / 0 failed** ⇒ 收尾 **613 / 0**
> （+7 全在 `cli` 48→**55**）、`cargo check --offline --lib -j 1` **0 error / 0 warning**、
> `cargo build --offline --release -j 1` exit **0**、`python scripts/check-doc-numbers.py` **exit 0 / PASS**
> （613、23 模块、表 23 行、status 相加 23 项）。命令级 **17 条探针全 PASS**
> （`bash scripts/f16-artifact-verify-demo.sh --apply`）：带两条 `dirh` 的 scratch tour 副本 `infy build` exit 0
> （产物 200863）⇒ `artifact verify` **exit 0 +「逐条一致」**，不给 lock 参数走"按产物路径往上找"同一条路也
> **exit 0**；换 hash ⇒ **exit 7 + `error[E-0560]`**；删 lock 的 `dirh` ⇒ **exit 7 +「比 lock 多」**；真 tour 产物
> （没有 lock）⇒ **exit 1**；`artifact_rust_writer.bin` 那行 `h1:AAAA` ⇒ **exit 7 +「读不了」且不带 E-0560**。
> **`python scripts/f16-mutation-probe.py --apply` 七处变异各自实测能红**（反向比对摘掉 / hash 比对短路 /
> `h1:` 门禁摘掉 / 整除守卫摘掉 / 空集写成假成功 / 无 lock 返回 0 / 第三格读成第二格），复原后按字节 +
> sha256 + 行尾复验。C 侧零改动仍复跑：两份 `-c` 各 stderr **0 字节**、rt **32353/0**、两条 IFBC **180/180** +
> `cmp` 无差异；tour 七连全 exit **0** 且产物 **200700** 字节一字未动；`infy conformance --report` 仍
> **83 = 77/0/6 ⇒ exit 1**（92.8%）。开工现算欠账 = **0**（远端 `toolchain` == 本地 HEAD == `090ef7c`），
> 覆盖 F15 交付树那条 run **39168720186** 步 1–12 全 `success`。
> **措辞红线（本轮新增，别踩）**：① 不许写"§5.8 校验已通"或"产物有运行时自校验"—— 本轮只做了 **CLI 侧对
> lock 的比对**；sumdb 那一面**一次都没比对**（无客户端、无 inclusion-proof 验证器 = **G21**；
> `INFY_NOSUMDB`/`[net] nosumdb` 无消费者 = **G27**），`E-0561`/`E-0562` **至今零发射点**，而 C 侧读了
> `off_sum`/`len_sum` 之后没人碰（= **F69**）；② 不许把"空 sum 那格 exit 0"读成通过 —— 它只表示两侧都没有
> 记录，文本自己打「0 条依赖，无可校验」；③ 不许写"dirhash 不符会拿到一个码" —— 形态不合法（`h2:`、base64
> 解不开、长度不是 32 字节）走的是**不带码**的硬阻断（G28 的两条分离），补码要连动 `codes.rs` 的 210/146 合计
> （= **F68**）；④ 比对范围只到 `dirh`，`dirh-m` 不在 `.inf sum` 里（阶段 [9] 只抄 `dirh`）。
> 既有红线不变：覆盖 83/2300 ⇒ 不得声称「INFY v2.0 兼容」；"两侧装载期校验等价"不许讲（F26 / D-42 (a)–(e)）；
> 派生代码的类型标注不可信（F49）；`return v;` 收尾仍无条件 `E-0053`（F55）；带载荷的用户变体仍造不出来（F62）；
> `fmt` 的 §10.11 trait 面只对实参是标量时成立（F65/F35）。
> **下一轮 = ①** 现算欠账补推（本轮交付树若还没推，欠账 = 本轮那一笔）+ 回查**覆盖本轮交付树**的那条 run：
> 步 7 应打 **613 passed / 0 failed**、步 8 告警 0、步 10 rt **32353**、步 11 两条 IFBC **180/180** + `cmp`、
> 步 12 tour 七条全 exit 0；`cancelled` 既不是红也不是绿。**②** §1 第一个 `[ ]` = **F17**（容器里的
> `ResourceKeys` 与 `EnvOffsets` 是空集，§4.6/§10 的 11 个偏移 + `std.chain.lock` 键名）—— **注意它的落点会
> 同时动 `src/artifact.rs`（写侧）、前端收集面（`sema`/`hir`）与 `runtime/infy_rt.c`**，而且一旦 `write()` 的
> 字节输出变了，`runtime/fixtures/artifact_rust_writer.bin`（730 字节）与 `test_rt.c:1561-1595` 那条跨语言锁点
> 就必须一起重生成：开关是 `INFY_REGENERATE_FIXTURE`，**绝不能在 CI 里设**
> （`conformance::tests::the_ci_workflow_never_sets_the_regeneration_switches` 禁），本机重生成后要把两份产物
> 一起提交；顺带 tour 的**产物字节数会变**（现值 200700）⇒ `docs/coverage.md`/`docs/status.md`/`README.md`
> 里凡是写这个数的格子都要跟着改，别只改一处。**③** 卫生欠账不变：全仓 `while !at(…) && !at_end()` 形状仍缺
> 前进守卫清点（F53 只数了语料命中的那一处）；"返回 `(树, 消耗数)`"的 helper 仍只核过 `delimited_group`
> （F63 的形状）；**新增一条**：F68 要求把 §1 每行引用的码号回核到 `codes.rs`（脚本化，不是抽查）。
> **④** 本轮留下的两个脚本可以直接复用：`scripts/f16-artifact-verify-demo.sh`（命令级探针，默认干跑，
> 写只在 `target/scratch/f16/`）、`scripts/f16-mutation-probe.py`（变异探针，要求**指定那条测试**变红而不是
> 只看总数，`finally` 里按字节复原 + sha256 复验），`scripts/sync-doc-numbers-f16.py` 多了一类 **`LINE:` 整行
> 改写规则**（表行尾巴带着已经过期的声称时，逐段替换会留两截，连行一起换）。

> **F15 轮收尾（2026-10-19，cron-40）：F15 勾 `[x]`，顺带关掉本轮踩出来的 F63/F64，新登记 F65/F66/F67 未修；本段已被上面 F16 轮那段取代，其"下一轮"不再有效** ——
> 交付 = **`fmt!` 的三段 lowering 路径**（裁定 = 偏差 **D-58(a)–(h)**）：`src/fmtstr.rs`（新模块 = 格式串的唯一解析者，
> 阶段 [4] 与阶段 [8] 共用同一份实现）+ `macro_expand::lower_builtin_fmt`（阶段 [2] 把**无同名定义**的 `fmt!(…)` 改写成
> §2.5 的 `fmt(…)` 调用形态，且改写发生在**取调用点之前**，所以 `fmt!` 实参里嵌套的用户宏仍被展开）+
> `sema::check_builtin_fmt`（阶段 [4] 编译期解析：`E-0181` 非字面量 / `E-0180` 数量·索引·具名·未用尽，类型取 `String`）+
> `codegen::builtin_fmt`/`fmt_arg`（阶段 [8] 发 `static const InfyFmtSpec …[]` + `(const InfyFmtArg[n]){…}` + `infy_fmt_run`）。
> **`E-0180`/`E-0181` 由此第一次有发射点**（此前只在码表里躺着）。
> **两条不是"顺手的修复"而是验收的真上游**：**F63** = 阶段 [1] `delimited_group` 用 `build_token_tree` 建组却把
> 返回值当"只有一棵树"用 ⇒ 宏调用做臂体时**吞掉后面所有臂且不发诊断**，表现成 `E-0070` 穷尽性假红（AST 打出来才定死：
> `arms.len() == 1`）；**F64** = 阶段 [4] 的 `E-0210` 判据 `tn != package_type_owner(tn)` 拿**类型名**比**包路径** ⇒
> 恒真，同包读私有字段每次都红（`E-0210` 全仓一条测试都没有，所以假红了很久）。两条各自有正反锁点。
> **基线（本机 `-j 1`）**：`cargo test --offline --lib -j 1` **606 passed / 0 failed**（开工 583 ⇒ **+23** =
> `fmtstr` 10 新模块 · `macro_expand` 35→40 · `sema` 37→40 · `codegen` 34→37 · `parser` 14→15 · `cli` 47→48）、
> `cargo check --offline --lib -j 1` **0 error / 0 warning**、`cargo build --offline --release -j 1` exit **0**、
> `python scripts/check-doc-numbers.py` **exit 0 / PASS**（606、23 模块、表 23 行、status 相加 23 项）、
> tour 的 `fmt --check|check|build|run|test|build --verify-reproducible|artifact info --nodes` 全 exit **0** 且
> **C11 12512 / 产物 200700 / build-id `d7c4408e…370015` / 节点表 7-8-9-10-16-20** 一字未动、
> 四条 C 链（C 侧零改动）两份 `-c` 各 stderr **0 字节**、rt **32353/0**、两条 IFBC **180/180** + `cmp` 无差异、
> `infy conformance --report` 仍 **83 = 77/0/6 ⇒ exit 1**（92.8%）。
> **验收本体是命令层常驻的**：`cli::tests::the_14_2_describe_sample_checks_and_builds` = §14.2 的 `describe`
> 样例（`fmt!` 在三条臂里、返回 `String`）走 `infy check` **exit 0** + `infy build` **exit 0**（含宿主 `cc`），
> 并数生成的 C 里 **3 张 `InfyFmtSpec` 表 + 3 处 `infy_fmt_run(infy_fmt_spec…)`**。
> **措辞红线（本轮新增，别踩）**：① 不许写"`fmt` 已按 §10.11 全部实现"——§10.11 的 `write_fmt` 与 `fmt_dynamic`
> **一个落点都没有**，而 `E-0181` 的 help 正指向 `fmt_dynamic`（= **F65**，本轮只做到"显式拒绝"，没有给出出路）；
> ② 不许写"任何可 `Display` 的值都能格式化"——载体是按 `InfyFmtArg` 的 union 定的：ADT/`Option`/`Result`/容器
> 要 `InfyDebugVt`（= **F35** 的另一半）、`u128`/`i128` 没有 union 槽，两者在阶段 [8] 被**点名拒绝**，
> 所以 §10.11 的 `Display`/`Debug`/`LowerHex` trait 面今天**只对实参是标量时成立**；
> ③ 不许写"§5.5 可见性已实现"——`E-0210` 只有 struct 字段这一格有判据（本轮修的就是它），
> `fn`/`struct`/`enum`/`trait`/`const`/`static`/`chain` 的跨包私有引用与 `pub(crate)`/`pub(<path>)` **一个判据都没有**（= **F67**）。
> 既有红线不变：覆盖 83/2300 ⇒ 不得声称「INFY v2.0 兼容」；"两侧装载期校验等价"不许讲（F26 / D-42 (a)–(e)）；
> 派生代码的类型标注不可信（F49）；`return v;` 收尾仍无条件 `E-0053`（F55）；带载荷的用户变体仍造不出来（F62）。
> **下一轮 = ①** 现算欠账补推（本轮交付若只推一笔，欠账 = 本轮那一笔 + 之前剩的）+ 回查**覆盖本轮交付树**的那条 run：
> 步 7 应打 **606 passed / 0 failed**、步 8 告警 0、步 10 rt **32353**、步 11 两条 IFBC **180/180** + `cmp`、
> 步 12 tour 七条全 exit 0；`cancelled` 既不是红也不是绿。
> **②** §1 第一个 `[ ]` = **F16**（阶段 [10]：`.inf sum` 与 lock/sumdb 的比对 + `artifact verify`，§5.8/§7.1）——
> 注意它会同时动 `src/artifact.rs` 与 `runtime/infy_rt.c`（读回侧的校验），**并且需要一条真依赖的产物**：
> tour 无依赖 ⇒ 该路径在现有一切实例上是空集，所以 F16 得先自备夹具（`target/scratch/` 里造一个有依赖的 module），
> 不能拿 tour 的绿当它的绿。**③** 卫生欠账不变：全仓 `while !at(…) && !at_end()` 形状仍缺前进守卫清点（F53 只数了
> 语料命中的那一处）；**新增一条同族欠账**：凡是"返回 `(树, 消耗数)`"的 helper，都要查调用点有没有只取第一份
> 却前进整份（F63 的形状），本轮只修了 `delimited_group` 这一处。
> **④** 本轮留下的两个脚本可以直接复用：`scripts/sync-doc-numbers-f15.py`（规则表式文档改数，带 `skip_marker`/
> `tolerant`，insert 型规则的锚点在插入后仍存在 ⇒ 必须给 skip_marker，否则重跑就重复插行 —— 本轮真踩了，
> 由 `scripts/dedupe-f15-doc-rows.py` 收干净）、`scripts/check-doc-numbers.py` 每轮跑。

> **F14 轮收尾（2026-10-19，cron-39）：F14 勾 `[x]`，新登记 F61/F62 未修；本段已被上面 F15 轮那段取代，其"下一轮"不再有效** ——
> 交付 = **收敛另一班留下的在途半成品**（不是重写）：`src/{sema,parser,borrow,codegen}.rs` + 三份文档 +
> `scripts/{f14-mutation-probe.ps1,sync-doc-numbers-f14.py}` 在开工时就是脏的（写于 2026-10-18 19:38–19:55，
> 无提交）。判"没人还在写"的三条证据：`cron-lock.log` 里 23:49 之后除本班外没有第二次 `TAKE`、那批文件的
> mtime 到开工已 **6 小时**未动、会话表里唯一活着的那班（`全栈开发与GitHub提交`）状态 `cold` 且
> `pendingInteractionCount=0`。⇒ 按"优先收敛而不是重写"接手，`git checkout --` 一次没用过。
> **本轮自己补的三件**（其余是在途成品，逐条核过才收）：① `ctor_payload` 的注释里那条 **"F58" 引用是悬空的**
> （它写于 F58 立项之前，指的是"这些形状还缺精确拒绝"）⇒ 改成 **F61** 并真的把这一条登进 §1；
> ② `docs/spec-deviations.md` 里**根本没有 D-56**，而三份文档 6 处写着"裁定 = 偏差 **D-56**"⇒ 本轮补写成
> **D-56(a)–(g)**（owner 由除最后一段以外的全部段回答 / `BUILTIN_CTOR_PAT` 这份名单规范没给 / `Option`+`Result`
> 闭集穷尽 / 不符时只由臂体 `E-0101` 暴露 / 模式绑定是普通拥有者 / 结构体与变体共用一个 `Constructor` 形状 /
> owner 仍按简单名比）；③ 在途文档把总数写成 **580 = 576 + 4**，那是"F14 直接落在 F13 上"的假设，而 **F58 的 +3
> 先到** ⇒ `btrack` 表行仍 31、三份文档的总数与逐模块相加式全部落后 ⇒ 给 `sync-doc-numbers-f14.py` 加了
> **stage 2**（10 条规则，全或无、字节 I/O、幂等、干跑默认）改到 **583 / `btrack` 34**，顺带修掉 `README.md`
> 运行时那一格还写着 **F8 轮的 rt 32340**（同一份文件另一处已是 32353 = [[infy-doc-claims-vs-evidence]] 的 (h) 形态）。
> **基线（本机 `-j 1`）**：`cargo test --offline --lib -j 1` **583 passed / 0 failed**（开工 583 ⇒ 本轮 Rust 侧
> 零新增断言，改动只有注释一处 + 文档；探针 control 也是 583 ⇒ 同一棵树第三次跑出同数）、
> `cargo check --offline --lib` **0 error / 0 warning**、`cargo build --offline --release` exit **0**、
> `python scripts/check-doc-numbers.py` **exit 0 / PASS**、`scripts/f14-mutation-probe.ps1 -Apply` **exit 0**
> （control 583/0，M1 3 红 / M2 1 红 / M3 3 红 / M4 3 红 / M5 1 红）、tour 的
> `fmt --check|check|build|run|test|build --verify-reproducible|artifact info --nodes` 全 exit **0** 且
> **C11 12512 / 产物 200700 / build-id `d7c4408e…370015` / 节点表 7-8-9-10-16-20** 一字未动、
> 四条 C 链（C 侧零改动）两份 `-c` 各 stderr **0 字节**、rt **32353/0**、两条 IFBC **180/180** + `cmp` 无差异、
> `infy conformance --report` 仍 **83 = 77/0/6 ⇒ exit 1**（92.8%）。
> **措辞红线（本轮三条新的，别踩）**：① 不许写"构造器模式已全部打通"或"用户枚举能解构了" ——
> **F62** = `Q::Y(7u32)` 这类带载荷的用户变体**根本造不出来**（实测 `E-0101 · 调用未声明的函数 Y` exit 2），
> 端到端那一半是借 `Some(7u32)` 跑通的；② 不许写"模式与 scrutinee 不符会报错" —— 现在只有臂体的 `E-0101`，
> §3.12 的 `007x` 没有那一档码（= **F61**，本轮没有挪用 `E-0110` 去凑）；③ 不许写"`infy check` 对 `None` 的
> 处理已验证过运行期嵌套语义"之类 —— 本轮只验到 `check|build|run` 三个 exit 码与一份生成的 C。
> 既有红线不变：覆盖 83/2300 ⇒ 不得声称「INFY v2.0 兼容」；"两侧装载期校验等价"不许讲（F26 / D-42 (a)–(e)）；
> 派生代码的类型标注不可信（F49）；`[u32; 后声明的 const]` 仍只是显式拒绝（F52②）；`return v;` 收尾仍无条件
> `E-0053`（F55）。
> **下一轮 = ①** 现算欠账补推 + 回查**覆盖本轮交付树**的那条 run —— 本轮把 cron-38 欠的 3 笔与自己这笔合成
> **一次**推送，所以那条 run 的步 7 应打 **583 passed / 0 failed**、步 8 告警 0、步 10 rt **32353**、
> 步 11 两条 IFBC **180/180** + `cmp`、步 12 tour 六条 + `--verify-reproducible` + `artifact info --nodes` 全 exit 0；
> `cancelled` 既不是红也不是绿。**②** §1 第一个 `[ ]` = **F15**（`fmt!` 没有 lowering 路径，§10.11 + §14.2 样例；
> 落点 = `macro_expand` 不认 `fmt!` ⇒ `sema.rs` 对残留 `MacroCall` 发 `E-0402`，运行时侧 `InfyFmtSpec`/`InfyFmtArg`/
> `infy_fmt_run` 的接口是齐的）。**注意 F15 会动 `src/sema.rs` 与 `src/codegen.rs`**，开工前先看工作树是否又被
> 别的班次弄脏。**③** 卫生欠账不变：全仓 `while !at(…) && !at_end()` 形状仍缺前进守卫清点（F53 只数了语料命中的那一处）。

> **F58 轮收尾（2026-10-19，cron-38）：F58 勾 `[x]`，新登记 F59/F60 未修，F28 只关掉 py-3.13 那一半（本段已被上面那段取代）** ——
> 交付提交 **`57f6a0d`**（`capabilities/IFBC-CAP-py-3.13.toml` 重建 = 数值行 0 → 150；`src/cap_opmap.rs`（新）
> = 每代 opmap 契约，与表**不同源**；`src/btrack.rs` = `check_version_contract()` 接进 `load()`、
> 新 `IngestErr::CapVersionMismatch` → `E-0713`、`numeric_key` 归一成 E.3 的 `0x%02x`；
> `scripts/gen-cap-table-py313.py` = 唯一被授权的表生成入口，默认干跑）+ 本笔做账。
> **根因不是一句"表填错了"，是两件事**：① 这份表的**数据来源被顶替过**（本机没有 3.13 ⇒ 借了 3.14 的名字集、
> 手写版本号，头注释自己承认 "deliberately has NO numbered rows"）；② 校验键在**读写两侧拼法不同**
> （实现 `format!("0x{opcode:x}")` vs 表/E.3 的 `0xNN`）⇒ `check_alias_agreement` 对 0x10 以下的 15 个
> opcode **空转**。裁定 = 偏差 **D-57(a)-(g)**。
> **本轮的方法论（下一轮直接抄）**：要给一个本机装不上的版本生成数据表时 —— 取**那一代自己的发布件**
> （CPython `Include/opcode_ids.h`）作数值源，把"哪些名字算 `dis.opmap`"的**筛选规则**放到**本机装得上**
> 的那一代上校准（复不出 `dis.opmap` 的 154/154 逐名逐值 ⇒ 生成器退码 4 拒写），再加一道跨 tag 一致性
> （3.13 分支头 vs `v3.13.0`，不一致退码 3）。既不是"等那台机器"，也不是"照邻居抄"。
> **新基线（本机 `-j 1`）**：`cargo test --offline --lib` **583 passed / 0 failed**（= 开工 580 + 本笔 3，
> 全部在 `btrack` 31 → **34**）、`cargo check --offline --lib` **0 error / 0 warning**、
> `cargo build --offline --release` exit **0**、`infy check examples/tour` exit **0**（2 files, 0 error）。
> **本轮没重跑、也没声称的**：C 侧三项（rt / 两条 IFBC / `cmp`）、`conformance --report`、tour 的
> `fmt --check|build|run|test|artifact info` —— 改动面 = `src/btrack.rs` + `src/cap_opmap.rs` +
> `src/lib.rs` + 两份 `.toml` + 一个 python 脚本，与 C 侧、前端**零重叠**；`runtime/*.c` 与
> `examples/tour` 一字未动 ⇒ 既有口径不变（rt 32353、IFBC 180/180、C11 12512、产物 200700）。
> **文档数字欠账（本轮刻意不改，不是漏账）**：`README.md`、`docs/status.md`、`docs/coverage.md` 正被
> **F14 班在途改写**（未提交，见下面那段取代说明的第 ③ 点），它们现称 **580**。三种写法没有一种是真的：
> 本笔提交自己的树 = **579**（HEAD 576 + 3），工作树 = **583**（含在途 F14 的 +4），改任一总数都得同时改写
> 那一班正在写的句子。⇒ 这三处本轮**一字未动**，收口责任随 F14 交付：`btrack` 行 **31 → 34**、
> 总数按其实际交付数、逐模块相加与 `-- --list` 必须同数。`scripts/check-doc-numbers.py` 现测 **FAIL**
> （`coverage table btrack=31 but binary has 34`、`sums to 580 but the binary lists 583`、
> `status.md claims 580 but the binary lists 583`），三条差异全部归因到这一段。
> **本轮新增的常驻面（下一轮直接用）**：① 表的版本忠实性只有一个入口 =
> `cap_opmap::opcode_contract(lang, minor)` + `CapTable::check_version_contract()`，装载即校验三个方向
> （必有名缺席 / 外来名 / 未知数值键），**契约不许写进 TOML**（写进表 = 自我声明，G32 要封的就是这类）；
> ② 数值键规范式 = `0x%02x`，装载时归一 `0xHEX`，同一 opcode 两种拼法给两个值 ⇒ 解析期拒绝；
> ③ `E-0712` 与 `E-0713` 的分界从此有了实现：**"这条指令不支持" → 0712（出路 = 扩表/改写），
> "这张表描述的不是它声明的 minor" → 0713（出路 = 重生成/改声明）**，不许再互相挪用。
> **措辞红线（本轮加两条）**：不许写"3.13 的 B 轨摄取已验证"（本机没有 3.13 解释器，端到端一次都没跑过；
> 能证的只有 `opcode_row(0x05,"BINARY_SUBSCR") == Some("idx.get")` 这条机读判据）；
> 不许写"`x[i]`、`with`、`assert` 全部修好" —— 只有 `x[i]` 变了（从未映射 → `idx.get`），`with`/`assert`
> 仍是显式 `"-"`，只是从"表里没这行"变成"表声明不支持"，差额 = F60。既有红线不变：覆盖 83/2300 ⇒
> 不得声称「INFY v2.0 兼容」；"两侧装载期校验等价"不许讲（F26 / D-42 (a)-(e)）；派生代码的类型标注不可信（F49）；
> `[u32; 后声明的 const]` 仍只是显式拒绝（F52②）；`return v;` 收尾仍无条件 `E-0053`（F55）。
> **下一轮 = ①** 现算欠账补推（本笔两提交）+ 回查覆盖本轮交付树的那条 run —— 步 7 应打 **579 passed / 0 failed**
> （**推送只带 `57f6a0d` 这一笔，不含在途 F14 的 4 项**；这同时是"583 写进文档就是假数"的独立证据），
> 步 8 告警 **0**，步 10 rt **32353**，步 11 两条 IFBC **180/180** + `cmp`，步 12 tour 六条 +
> `--verify-reproducible` + `artifact info --nodes` 全 exit 0；`cancelled` 既不是红也不是绿；一次交付只推一笔。
> **②** §1 第一个 `[ ]` = **F14**（构造器模式的绑定没有进入作用域 ⇒ `Q::Y(n)` 在臂体里 `E-0101`；
> 落点 = `sema::check_match` 在检查臂体前把 `bind_pat` 的绑定压进局部表，配套 `E-1001` 与穷尽性的成对测试）。
> **那一班已有在途半成品（`src/{sema,codegen,parser,borrow}.rs`、三份文档、`scripts/*-f14.*`），
> 按 §0 第 2 条谁在写谁负责收敛：接手前先读它的半成品与 `scripts/f14-mutation-probe.ps1`，别 `git checkout --` 掉它。**
> **③** 顺手收的卫生欠账不变：全仓 `while !at(…) && !at_end()` 形状仍缺前进守卫清点（F53 只数了语料命中的那一处）。

> **登记轮（2026-10-18，项目所有者指定的两项任务落地；这不是生产轮，没有做账意义上的基线数字）—— 本段已被上面那段取代** ——
> **① 排产变更**：§1 取活顺序本轮起为 **F58 → F14 → 其余 F → 阶段 G**。理由写清：F58 是
> **假红方向**的规范级缺陷（合法 Python 被判成不支持，且现有测试一条都不会红），改的是
> `capabilities/IFBC-CAP-py-3.13.toml` 这份数据表，与在途的 F14 前端改动**零文件重叠**，插到队首不制造冲突。
> 阶段 G（G0…G40）整体排在阶段 F 全部勾完之后，不许"挑有意思的 G 先做"。
> **② 自动化拓扑变更（防止下一班重复建任务）**：现在有两个 INFY 班次 ——
> 生产循环 `44a36131-5c53-410c-a089-b5f702fabee7`（每 2 小时，取活+改码+交付）**与**
> 每日推送对账 `77526f62-119e-47bb-ac22-8928f4b90609`（每天 21:30 Asia/Shanghai，**只推送与对账，不写码、不代提交**）。
> 两班都按 §0.0.1 抢 `cron.lock`；推送班撞锁时先等（每 10 分钟重试，最多 3 次）再让路。
> **生产班不许再新建任何定时任务**，也不许为了"今天没推上"去改推送班的调度。
> **③ 交接事实**：本地 HEAD 已含 `7bf4662`（阶段 G 立项）与 `39de39d`（锁协议入库）；
> 远端 sha 与欠账**必须现算**（`gh api …/refs/heads/toolchain` + `git rev-list --count`），别引用本段的说法。
> 在途未提交的 F14 半成品（`src/sema.rs`、`src/codegen.rs`、`src/parser.rs`、`src/borrow.rs`、
> `README.md`、`docs/{status,coverage}.md`、`scripts/{f14-mutation-probe.ps1,sync-doc-numbers-f14.py}`）**不属于本轮**，
> 按 §0 第 2 条：谁在写谁负责收敛，别 `git checkout --` 掉它。

> **F13 轮收尾（2026-10-18）：F13 勾 `[x]`，新登记 F55/F56/F57 未修；本段已被上面那段取代** ——
> 交付提交 **`d8b6287`**（`sema`：负号不再冒充类型判据 + `check_int_in_ctx` 落到十个上下文站点 + 标注优先于
> 初值字面量 + 超 `i64` 十进制字面量改 `Ty::Invalid`；`codegen`：`numeric_text` 收 `i128` ⇒ 字面量发带符号值、
> `const_text` 删第二套"取幅度再补负号"表示 + 六条 `sema` 新锁点 + `literals_carry_their_resolved_width` 改认新形）。
> **根因一句话**：把"能不能取负"做成了**类型判据**，而 `Ty::IntLit` 的意思正是"类型还没人给" ⇒ 凡是这个形状的
> 负字面量一律 `E-0110`（`fn g() -> i32 { -128 }` 写不出来）；同一条 §2.8 范围规则的**另一半是空的**：
> `300` 放进 `u8` 的上下文里阶段 [4] 没有任何站点检查，直到 [8] 才显式拒 —— 而 `const K: u8 = -1;`
> 修前 **check 与 build 全绿、值直接进产物**。裁定 = 偏差 **D-55(a)–(g)**。
> **BACKLOG 自己的验收写错了码，本轮作废它**：原写"`fn g() -> u32 { -1 }` 报 `E-0111`" —— `E-0111` 的标题被 §4.2
> 的 UB-002 钉死为「隐式浮点/整数互转」，`E-0043` 被钉死为「**带后缀**字面量溢出」，两个都不能挪用；
> 实际落 **`E-0042`**「字面量超出可表示范围」，判别式是"这个类型是谁给的"（上下文 → `E-0042`，后缀 → `E-0043`）。
> **新基线（本机 `-j 1` 连跑两次同数）**：`cargo test --offline --lib` **576 passed / 0 failed**（`sema` 29 → **35**）、
> `cargo check --offline --lib` **0 error / 0 warning**、`cargo build --offline --release` exit 0、tour 的
> `fmt --check|check|build|run|test` + `--verify-reproducible` + `artifact info --nodes` 全 exit **0**、**C11 12512 /
> 产物 200700 / build-id `d7c4408e…370015` / 节点表 7-8-9-10-16-20 一字未动**（tour 源码没有负字面量，`infy_rt.c` 没动）、
> `infy conformance --report` 仍 **83 = 77/0/6 ⇒ exit 1**（92.8%）、四条 C 链（C 侧零改动）两份 `-c` 各 stderr
> **0 字节**、rt **32353 / 0**、两条 IFBC 各 **180/180** + `cmp` 无差异。
> **文档谎报当场抓出一处**：`docs/coverage.md` §2 那张表在 F12/F53 轮只改了正文，表里 `codegen` 仍写 27、
> `parser` 仍写 11 ⇒ **逐行相加 561，而正文声称 570**。本轮改齐（表内 22 行相加 = **576**，与 `-- --list` 一致），
> 并留了一条口径：**改数要改到行，别只改到段落**（见经验库 infy-doc-claims-vs-evidence）。
> **本轮新增的常驻面（下一轮直接用）**：① §2.8 的范围规则只有一个入口 = `sema::check_int_in_ctx`，
> 十个站点各调一次（标注绑定 / 缺省 `i32` / 尾表达式 / `return v;` / 两条赋值 / 实参 / 结构体字段 / 数组元素 /
> 二元两侧 / `const`+`static` 初值）；**`<<`/`>>` 两侧按 §4.12 排除**，新增站点时先问"这个位置的上下文类型是谁给的"。
> ② 值来自 `sema::adaptable_int_value(&Expr)`（纯函数：无后缀字面量或一元负号套在它上面），**没有**新增 `Ty` 形状；
> 带后缀的字面量在这里是 `None`，因为它自己已经有类型。③ 阶段 [8] 的字面量文本只有一个判断点 =
> `numeric_text(v: i128, …)`，凡"幅度 + 外层补负号"的两段式表示都是 `-128i8` 那一类的假红来源。
> ④ 语料 `target/scratch/f13/`（`gen.py` 生成十九份，每份自带 `MODULE.infy.toml`）。
> **措辞红线（本轮加两条）**：不许说"字面量的范围检查已覆盖所有上下文"（F56 三类位置仍会 check 绿 build 红，
> `const K: u8 = 1i32;` 仍全绿进产物）；不许说"`return v;` 收尾的函数体可用"（F55 = 无条件 `E-0053`，
> 诊断自己的 note 与现场矛盾）。既有红线不变：覆盖 83/2300 ⇒ 不得声称「INFY v2.0 兼容」；
> "两侧装载期校验等价"不许讲（F26 / D-42 (a)–(e)）；不许说"派生代码的类型标注可信"（F49）；
> `[u32; 后声明的 const]` 仍只是显式拒绝（F52②）。
> **下一轮 = ①** 现算欠账补推（本轮两笔：代码 `d8b6287` + 做账）+ 回查覆盖本轮交付树的那条 run
> （**步 7 现在应打 576 passed**、步 8 告警仍 **0**、步 10 rt **32353**、步 11 两条 IFBC **180/180** + `cmp`、
> 步 12 tour 六条 + `--verify-reproducible` + `artifact info --nodes` 全 exit 0；远端宿主 `cc` 的产物字节与本机
> 200700 本来就该差，别写成远端断言；`cancelled` 既不是红也不是绿；一次交付只推一笔）。
> **②** §1 第一个 `[ ]` = **F14**（构造器模式的绑定没有进入作用域 ⇒ `Q::Y(n)` 在臂体里 `E-0101`；
> 落点 = `sema::check_match` 在检查臂体前把 `bind_pat` 的绑定压进局部表，配套 `E-1001` 与穷尽性的成对测试）。
> **③** 顺手收的卫生欠账不变：全仓 `while !at(…) && !at_end()` 形状仍缺前进守卫清点（F53 只数了语料命中的那一处）。

> **F12/F53 轮收尾（2026-10-18）：F12 与 F53 各勾 `[x]`，新登记 F54 未修；本段已被上一段取代** ——
> 交付提交 **`13fba7b`**（C 侧 `infy_cleanup_cancel` + Rust 侧 `Binding.pop` 槽位 + 三种移动形式发射 +
> 两条不可达拒绝删除 + `parser.rs` 链体守卫与 `E-0300` + 十条新锁点）。
> **开工时树是坏的**：上一轮之后有一批**未提交**的 F12 半成品留在树里（`runtime/infy_rt.c/.h`、
> `runtime/test_rt.c`、`src/codegen.rs`，2026-10-17 15:38–15:48），其中一条自标
> `TEMP PROBE — delete before commit` 的测试撞出了 F53 ⇒ **开工基线不可测**
> （`cargo test` 跑到它时 `memory allocation of 33285996544 bytes failed` / `0xc0000409`，整个测试二进制
> 没跑完）。本轮按"优先收敛而不是重写"处理：**没有回退别人的半成品**，探针已删，缺的锁定点补齐。
> **F53 一句话**：`chain` 体循环缺前进守卫，`goto`/`start`/`start_flag` 让 `stmt()` 返回 `None` 且不消费记号
> ⇒ 每圈攒一条诊断、`pos` 不动 ⇒ 非终止；规范早就给了码（§8.1/UB-011 ⇒ `E-0300`，`codes.rs:768` 有条目、
> **零发射点**）。修前九个语料 `infy check`/`infy fmt --check` **全部 rc=124**，修后 **全部 rc=2**（八个 `E-0300`）。
> 同族漏网一条 = **F54**（`resume` 被 `stmt()` 当普通语句 ⇒ `chain C { resume(); }` 实测 exit **0** / 0 诊断）。
> **新基线（本机 `-j 1`）**：`cargo test --offline --lib` **570 passed / 0 failed**（= 561 + 9：
> `codegen` 27→**33** · `parser` 11→**14**）、全目标 = 570 + bin 0 + doc 0、`cargo check --offline --lib`
> **0 error / 0 warning**、`cargo build --offline --release` exit 0、tour 的
> `fmt --check|check|build|run|test` + `--verify-reproducible` + `artifact info --nodes` 全 exit **0**、
> **C11 12512 / build-id `d7c4408e…370015` / 节点表 7-8-9-10-16-20 一字未动**、**产物 200644 → 200700**
> （宿主镜像 199898 + blob 738 + 段尾 64 —— 只因为 `infy_rt.c` 多一个函数，build-id 的输入里没有宿主镜像）、
> `infy conformance --report` 仍 **83 = 77/0/6 ⇒ exit 1**（92.8% · 缺口 2217）、四条 C 链全绿
> （两份 `-c` 各 stderr **0 字节**、rt **32353 / 0**（+13 = cancel 四组）、两条 IFBC 各 **180/180** + `cmp` 无差异）。
> **开头清掉的债 + 关闭的判据**：远端 `toolchain` 回查 = **`1bf2bbc`** = 本地 HEAD ⇒ 现算欠账 **0**
> （cron-34 收尾那笔故意不推的补记已被后续推送带走）；**run #18**（`39010035031`，head `9d8dd91`）与
> **run #19**（`39013982172`，head `1bf2bbc`）都 = **completed success**，`gh run view … --log`
> （989 行 → `target/scratch/ci-run18.log` / `ci-run19.log`）两条的**步 7 均实录 `561 passed; 0 failed`**
> ⇒ **F11 的远端判据到此关闭**（`git merge-base --is-ancestor af7a668 1bf2bbc` rc **0** ⇒ #19 的树含 F11 交付）。
> **本轮新增的常驻面（下一轮直接用）**：① 清理项的"取消"入口只有 `infy_cleanup_cancel(void*)`
> （按地址、跳过 scope 哨兵、`obj == 0` 返回 0、`#[must_drop]` 仍 `R-0730`）—— **任何新增的移动/搬迁都必须
> 同时清 `Binding.pop` 槽位**，否则 emitted C 的 `push` 与答案不再一一配对（机检 = `cleanup_ledger`）；
> ② `chain` 体的语句循环现在自带两层守卫（关键字走 `E-0300` + `linkage_stmt()` 消费整条，其余走
> `synchronize()`/`bump()`）—— 别再假设 `stmt()` 返回 `None` 就等于"调用方会前进"；
> ③ `resume` 与 `goto`/`start`/`start_flag` **不同族**（`parser.rs:1835` 有普通语句臂），判 §8.1 时别混；
> ④ 语料 `target/scratch/f12/`（`m1_let|m2_call|m3_ret|z_shapes|g_*|v_*|w_*|x_*|p*|y_atrack`，
> **每份自带 `MODULE.infy.toml`**，少了会被父目录清单吸进去变 `E-0501`）；
> ⑤ 本轮新脚本 `scripts/sync-doc-numbers-f12.py`（默认干跑 / 幂等 / 逐条 expected / 落
> `logs/sync-doc-numbers-f12.log`，14 条规则全 ALL-OR-NOTHING）。
> **措辞红线（本轮）**：不许说"owned 值现在处处能移动"（跨 A 轨与链帧仍被上游拒：`E-0723` / `emit_chain`）；
> 不许说 `infy_cleanup_cancel` 会**搬迁**所有权（它只摘除，`relocate` 从未实现）；不许说"链体顶层的连携语句
> 语义已完整"（`resume` 那一半 = F54）；不许把 F53 说成"测试驱动发现的红灯"（修前一条测试都不红）。
> 既有红线不变：覆盖 83/2300 ⇒ 不得声称「INFY v2.0 兼容」；`[u32; 后声明的 const]` 仍只是显式拒绝（F52②）；
> 阶段 [4] 的字段类型仍解析两遍（F52①）；不许说"派生代码的类型标注可信"（F49 未修）。
> **下一轮 = ①** 现算欠账补推（本轮两笔：代码 `13fba7b` + 做账）+ 回查覆盖本轮交付树的那条 run
> （**步 7 现在应打 570 passed**；`cancelled` 既不是红也不是绿；红了先分辨是不是这十条新锁点，**不许**为此
> 放宽断言；一次交付只推一笔）。**②** §1 第一个 `[ ]` = **F13**（`-128` 这类无后缀负字面量被阶段 [4] 判
> `E-0110`：一元负号只接受 `is_signed() || is_float()` 的 `Ty::Prim`，而 §4.13 规则 2 让无后缀字面量取
> `Ty::IntLit` ⇒ `fn g() -> i32 { -128 }` 报错；验收 = 取上下文类型后做 §2.8 范围检查，成对测试
> `-128` 通过 / `fn g() -> u32 { -1 }` 报 `E-0111`）。**③** 卫生欠账顺手收：全仓 `while !at(…) && !at_end()`
> 形状的循环**还有几处没有前进守卫**（本轮只按语料命中面数了 `chain` 这一处，未做全量清点，见 F53 末段）。

> **F11 轮收尾（2026-10-17）：F11 勾 `[x]`，本段取代下一段** —— 交付提交 **`af7a668`**
> （`sema` 的 Array 类型臂改「求值或 `E-0131` + `Ty::Invalid`」+ `const_eval_usize` 的 `u128 as u64` 换
> `u64::try_from` + 重复表达式那一支不再二次响 + 字段/绑定兜底加"已解释"判据 + `hir::literal_len` 同批去折位 +
> 六条新锁点 + 新脚本 `scripts/f11-mutation-probe.ps1`）。**根因一句话**：求值失败被 `unwrap_or(0)` 做成一个
> **看起来合法的形状**（`0` 是写得出来的长度），于是阶段 [4] 没有诊断、阶段 [7] 按 0 元素布局 ——
> 与 D-52(a) 同一课（同一形状表示两个构造 ⇒ 判据必漂），裁定 = 偏差 **D-53(a)–(e)**。
> **验收本体 = release 二进制实跑**（`target/scratch/f11` 十一份最小 module）：修前 `[u32; 2^64]`、
> `[u32; 2^128+1]`、`[u32; NOPE]`、同形状做字段、`struct` 写在 `const` 之前这五条全 **exit 0 / 0 诊断**，
> 修后各 **exit 2 / 恰 1 条 `E-0131`**；`[u32; SIZE]`（=4）、`[u32; 2 + 3]`（=5）、`[u32; 4]`、`[u32; 0]`
> 两轮都 **exit 0** ⇒ 收紧的是"求不出来"，不是"不许用常量表达式"。**旧二进制的错布局实证**：
> `target/scratch/f11/before-c10` = `uint32_t a[0]` + `sizeof(…) == 0u`（那份 `check` 是绿的）。
> **新基线（本机 `-j 1` 连跑两次同数）**：`cargo test --offline --lib` **561 passed / 0 failed**
> （555 + 6：`sema` 24→**29** · `hir` 21→**22**）、全目标 = 561 + bin 0 + doc 0、`cargo check --offline --lib`
> **0 error / 0 warning**、`cargo build --offline --release` exit 0、tour 的 `check|build|run|test` +
> `--verify-reproducible` + `fmt --check examples/tour` + `artifact info --nodes` 全 exit **0**、**C11 12512 /
> 产物 200644 / build-id `d7c4408e…370015` / 节点表 7-8-9-10-16-20 四组一字未动**（没碰 tour 字节也没碰
> `infy_rt.c`）、`infy conformance --report` 仍 **83 = 77/0/6 ⇒ exit 1**（92.8% · 缺口 2217）、C 侧零改动
> 四条链未退化（两份 `-c` 各 stderr **0 字节**、rt **32340/0**、两条 IFBC 各 **180/180** + `cmp` 无差异）。
> **变异探针五条全实测**（`scripts/f11-mutation-probe.ps1 -Apply`，副本树里跑、仓库一字不动）：control
> 561/0 绿；M1 恢复 `unwrap_or(0)` ⇒ **4 红**；M2 恢复 `as u64` ⇒ **1 红**；M3 撤掉按 `Span` 的一次性上报 ⇒
> **2 红**；M4 撤掉字段兜底的"已解释"判据 ⇒ **2 红**；M5 恢复绑定兜底原判据 ⇒ **1 红**；脚本 exit **0**。
> **开头清掉的债 + 关闭的判据**：`push-branch.ps1` 干跑后第 **1** 次 TRY 即脚本 exit **0** ⇒ 远端 = `430d68e`
> = 本地 HEAD、现算欠账 **0**；**F10/F51 的远端判据同时关闭** = run **#16**（`39001097954`，head `4f99889`）=
> **success、步 1-12 逐条 success**，`gh run view … --log`（983 行）实录 步 7 = **555 passed / 0 failed**、
> 步 10 = **32340 assertions, 0 failures**（`ci-run16.log` 落在 `target/scratch/`）。
> **收尾那笔也推上去了**：同一脚本第 **1** 次 TRY 即 exit **0** ⇒ 远端 = **`9d8dd91`**（含代码交付 `af7a668`）= 本地 HEAD
> ⇒ 现算欠账 **0**；**run #17**（head `430d68e`，本轮开头那笔补推）= **success**，**run #18**
> （`39010035031`，head `9d8dd91`，`git merge-base --is-ancestor af7a668 9d8dd91` rc **0**）收尾时仍 **`in_progress`**
> ⇒ **F11 的远端判据（步 7 应打 561 passed）挂下一轮**，那条 RUNLOG 补记（`cron-34-push` 行）**故意不推** ——
> 连推两笔会因 `concurrency` + `cancel-in-progress` 取消掉覆盖交付树的 #18；若下一轮发现 #18 已被取消，
> 判据改认"覆盖同一棵树的那条 `success` run"，不要为了绿去重推。
> **本轮新增的常驻面（下一轮直接用）**：① `Checker::unresolved_ty_spans` —— **任何在 `ty_from_ast` 里发诊断的
> 新代码必须自带去重**，因为同一份字段类型在注册通道（`sema.rs:607`）与 `check_item`（`923`）各解析一次，
> 不去重就是同坐标两条（这是 **F52** 的由来，撤掉该集合是它的验收①）；② 数组长度读取口只有
> `const_eval_usize` 两个调用点（类型位置与 `[x; N]`），两处都不许再写 `as u64`；③ 类型位置失败 = `E-0131`、
> 表达式位置 = `E-0060`（按句法位置分码，理由 = D-53(b)，别再"统一"成一个码）；④ 探针语料
> `target/scratch/f11/c*`（每份自带 `MODULE.infy.toml`，**没有就走不到 module 根、会被父目录清单吸进去变成
> `E-0501`**）+ 保存的旧二进制 `target/scratch/f11/infy-old.exe`（对照实测全靠它）。
> **下一轮 = ①** 现算欠账补推 + 回查覆盖本轮交付树的那条 run（**步 7 现在应打 561 passed**；`cancelled` 既不是
> 红也不是绿，红了先分辨是不是那六条新锁点，**不许**为此放宽断言；一次交付只推一笔）。**②** §1 第一个 `[ ]` =
> **F12**（owned 值的移动在阶段 [8] 被拒，根因 = 运行时清理队列只能弹栈顶 ⇒ 要动 `infy_rt.h` 的清理 API 并
> **复跑四条 C 链**；锁定点 `codegen::tests::moving_an_owned_binding_is_refused` 要从"必须报错"改成"必须生成 +
> 成对断言旧地址不再被释放"）。F52 排在 F12…F51 之后（本仓库惯例：新登记的缺陷追加到 §1 尾部，不插队）。
> **卫生欠账原地不动**：`btrack.rs:4739` 的 `fn dump_of` 零调用点（只在 `cfg(test)` 里 ⇒ `check --lib` 口径看不见）、
> `codegen::emit_driver` 在 `chains.is_empty()` 时先 `return 1` 的入口顺序。
> **措辞红线加一条（本轮）**：不许说"`[u32; 后声明的 const]` 已经能按 §2.12 求值" —— 本轮只做到"显式拒绝"，
> 顺序无关的求值仍是 **F52②**。既有红线不变：覆盖 83/2300 ⇒ 任何文档不得声称「INFY v2.0 兼容」；
> "两侧装载期校验等价"仍不许讲（**F26** 前半，清单 = D-42 (a)–(e)）；不许说"派生代码的类型标注可信"（**F49**）；
> 不许说"派生体的判别式宽度已按 D-52(b) 校验过"（理由是可达性不是等价）。

> **F10/F51 轮收尾（2026-10-17）：F10 与 F51 双双勾 `[x]`，本段取代下一段** —— 交付提交 **`50c87b4`**
> （`src/ast.rs` 新增 `Discriminant { lit, span }` 取代 `Option<u128>` + `parser::variant()` 保存**写下来的字面量**
> + `sema` 的收集改检查并按层报 `E-0042`（含续号 `saturating_add`）+ `derive`/`fmt` 走同一个读取口 + 四条新锁）。
> **根因一句话**：同一形状表示两个构造（`disc = None` 同时是"没写 `= …`"与"放不下 `u128`"）+ 唯一读取口自己做截断
> （`v.disc.unwrap_or(next_disc as u128) as u64`）⇒ 两层各自把信息丢掉、全程 0 诊断（F9 那条经验的**反方向**）。
> 裁定 = 偏差 **D-52(a)–(e)**；`docs/spec-deviations.md` 顺带更正两处过期声称（D-24 第 3 点的 `Option<u128>` 形状、
> D-25 把这条缺陷写成"BACKLOG **F11**"的编号笔误 —— 那是 **F10**，F11 是 `[T; N]` 长度那一族）。
> **新基线（本机实测，`-j 1` 连跑两次同数）**：`cargo test --offline --lib` **555 passed / 0 failed**
> （551 + 4：`cli` 46→**47** · `fmt` 40→**41** · `parser` 10→**11** · `sema` 23→**24**）、全目标 = 555 + bin 0 + doc 0、
> `cargo check --offline --lib` **0 error / 0 warning**、`cargo build --offline --release` exit 0、
> tour 的 `check|build|run|test` + `--verify-reproducible` + `fmt --check examples/tour` 全 exit **0**、
> **C11 12512 / 产物 200644 / build-id `d7c4408e…370015` / 节点表 7-8-9-10-16-20 四组一字未动**（没碰 tour 字节也没碰
> `infy_rt.c`；且 tour 那两个 `enum` 都没有显式判别式 ⇒ `fmt` 的改动动不到它）、`infy conformance --report` 仍
> **83 = 77/0/6 ⇒ exit 1**（92.8% · 缺口 2217）、C 侧零改动四条链未退化（两份 `-c` 各 stderr **0 字节**、
> rt **32340/0**、两条 IFBC 各 **180/180** + `cmp` 无差异）。实测行为落成 `docs/coverage.md` **P34**。
> **开头清掉的债 + 关闭的判据**：`push-branch.ps1` 第 **1** 次 TRY 即脚本 exit **0** ⇒ 远端 = `5fba257` = 本地 HEAD、
> 现算欠账 **0**（cron-32 收尾留的 2 笔清完，没改 git 配置也没换凭据）；**F9 的远端判据同时关闭** = run **#14**
> （`38994727293`，head `344b889`，树含 `83e7dec` —— `git merge-base --is-ancestor` rc **0**）= **success、12 步逐条
> success**，`gh run view … --log`（979 行）实录 = 步 7 **551 passed / 0 failed**、步 10 **32340 assertions, 0 failures**、
> 步 11 **180 asserts / 180 pass**。
> **本轮新增的常驻面（下一轮直接用）**：`ast::Discriminant::value()` 是判别式的**唯一**读取口（`sema`/`derive`/`fmt`
> 三处共用，别再写第四份判据）；`fmt::disc_text` 与它下面的 `fmt::int_lit_text`（`lit_text` 的 `Int` 臂现在委托后者）；
> 阶段 [4] 的 `E-0042` 两条标题分别是「字面量超出 i128：…」与「字面量超出可表示范围：…」，阶段 [7] 那句仍是
> 「超出标签类型 u32 的范围」⇒ 同一份语料 `A = u64::MAX` 走 [7] 而 `A = 2^64` 走 [4]，两条命令的 exit 分别是 6 与 2。
> **下一轮 = ①** 现算欠账补推 + 回查覆盖本轮交付树的那条 run（**步 7 现在应打 555 passed**；`cancelled` 既不是红也不是绿，
> 红了先分辨是不是那四条新锁，**不许**为此放宽断言；一次交付只推一笔）。**②** §1 第一个 `[ ]` = **F11**
> （`sema.rs:448` 的 `const_eval_usize(len).unwrap_or(0)` ⇒ `[u32; 常量]` 静默变成长 0；按 §2.12 求值成功或显式
> `E-0131`）。**本轮顺手量到 F11 的邻面两条**，动手时一起核、别只改一处：`sema.rs:1665`（`[x; N]` 重复表达式那一支）
> 同样 `unwrap_or(0)`，但它**已经**在 `n.is_none()` 时发 `E-0060` ⇒ 是"响过之后取 0"，与 448 的"静默取 0"不同形；
> `hir.rs:1198` 的 `i.value.map(|v| v as u64)` 则把"放不下 `u128` 的数组长度"折成 `None`（与本轮 D-52(a) 同族的形状漏法）。
> F48 仍排在它们之后，且动手前要先用探针量"第 2 层 host 调用是否卡死"（Windows 没有递归 mutex 的现成路）。
> **卫生欠账原地不动**：`btrack.rs:4739` 的 `fn dump_of` 零调用点（只在 `cfg(test)` 里 ⇒ `check --lib` 口径看不见）、
> `codegen::emit_driver` 在 `chains.is_empty()` 时先 `return 1` 的入口顺序。
> **措辞红线加一条（本轮）**：不许说"派生体的判别式宽度已按 D-52(b) 校验过" —— `derive` 那层的 `as u32` 保持不变的
> 理由是**可达性**（F35 挡着所有 derive）而不是等价。既有红线不变：覆盖 83/2300 ⇒ 任何文档不得声称「INFY v2.0 兼容」；
> "两侧装载期校验等价"仍不许讲（**F26** 前半，清单 = D-42 (a)–(e)）；不许说"派生代码的类型标注可信"（**F49** 未修）。

> **F9 轮收尾（2026-10-17）：F9 勾 `[x]`，本段取代下一段** —— 交付提交 **`83e7dec`**（`src/ast.rs` 删变体 +
> `derive.rs` 的 `lit_u` 换形状 + `parser`/`sema`/`hir`/`fmt`/`codegen` 五处的判据收拢 + 三条新锁 +
> `scripts/remove-dir-strays.ps1`）。
> **裁定的形状**：没有逐处"证明可达或删"，而是**把第二个形状整个删掉** —— 两个形状表示同一构造时判据必然漂，
> 而本轮实测就是漂过：`codegen::expr()` 的 Int 臂缺 `Ty::IntLit → i32` 归一，`literal()` 的 `Lit::Int` 臂有。
> `derive::lit_u` 从此产 `ExprKind::Lit(Lit::Int(IntLit{..}))`（payload 就是同一个 `IntLit`，信息零损失）
> ⇒ `grep -rn "ExprKind::Int" src/*.rs` = **0 行**，F2 轮欠的那条 `primary` 臂顺序锁一并补齐。
> **审计推翻的条目原文前提**：`Attr::int_arg` **除定义行外 0 调用点**（已删），`ordinal` 在 spec 与 src 各
> **0** 次命中 ⇒ "`#[link(name = "…", ordinal = 3)]` 走 `Attr::int_arg`"那句是编的前提，别再去接它。
> **三条新缺陷只登记不修**：**F49** 派生节点共用宿主 item 的 span ⇒ `sema::ty_of` 一键两类型（负对照里实测
> `prog.ty(整数字面量的 span)` 返回 `Some(Str)`）；**F50** `infy init <path>` 只取 basename 就往 CWD 建模块
> （本轮在仓库根长出 `disc2/`、`disc3/`，新脚本先干跑后 `-Apply` 清掉、`-Name src` 实测拒绝且 exit 1）；
> **F51** 宽于 `u128` 的显式判别式被 parser 静默降级成"无显式判别式"，`check`/`build` 全 **0 诊断 / exit 0**。
> F10 条目补了同语料的实测半边（`A = 2^64` 也 exit 0 ⇒ 回绕确证）并把锚点从 `sema.rs:616` 校正到 **625**。
> **新基线（本机实测，`-j 1` 连跑两次同数）**：`cargo test --offline --lib` **551 passed / 0 failed**
> （548 + 3：`derive` 57→**58**、`parser` 9→**10**、`sema` 22→**23**）、全目标 = 551 + bin 0 + doc 0、
> `cargo check --offline --lib` **0 error / 0 warning**、tour 的 `check|build|run|test` +
> `--verify-reproducible` 全 exit **0**、**C11 12512 / 产物 200644 / build-id `d7c4408e…370015` /
> 节点表 7-8-9-10-16-20 四组一字未动**（既没碰 tour 字节也没碰 `infy_rt.c` ⇒ 这两组口径本来就不该动，
> 动了就是改错了地方）、`infy conformance --report` 仍 **83 = 77/0/6 ⇒ exit 1**（92.8%）、
> `infy fmt --check examples/tour` exit **0**；**C 侧零改动**仍复跑四条链（两份 `-c` 各 stderr **0 字节**、
> rt **32340/0**、两条 IFBC 各 **180/180** + `cmp` 无差异）。
> **远端回查（F8 遗留那条已关闭）**：**run #13** = run `38991050867`，head `2852b00`，树含 F8 的 `9c56b45`
> ⇒ **success**，步 **3-12 逐条 success**；日志实录：步 7 = **548 passed / 0 failed**、步 10 =
> **32340 assertions, 0 failures**、步 11 = **180 asserts, 180 pass, 0 FAIL**、步 12 tour 产物 **221823**
> （宿主镜像 221021 + blob 738 + 段尾 64）。它与本机 **200644** 的差仍是宿主 `cc` 的函数（runner gcc 15.2.0
> vs 本机 16.2.0）⇒ **别把本机常数写成远端断言**。步 8 那句 `generated 1 warning` 出自 **`cargo test`** 那一档
> 而不是 `cargo check --lib`：`btrack.rs:4739` 的 `fn dump_of` 从没被调用过，**run #13 里就在** ⇒ 早于本轮，
> 属 F2 口径之外的卫生欠账（见下面那条），本轮没动它。
> **推送/CI 现状**：本轮**开头**补推成功（脚本 exit 0，远端 = `2852b00`，现算欠账 **0** ⇒ cron-31 欠的
> 4 笔全清）；收尾把 `83e7dec` + 本笔做账**一起推一次**，成功与否只认 `gh api …/git/refs/heads/toolchain`
> 现算，覆盖本轮交付树的那条 run 留给下一轮回查（步 7 现在应打 **551 passed**）。
> **下一轮 = §1 第一个 `[ ]` = F10**（`sema.rs:625` 的 `u128 as u64` 判别式回绕 ⇒ 报 `E-0042` 而不是回绕；
> **F51 是它同族的 parser 那一半**，F10 条目已写明两条一起做、按层分配提交）；F11（`sema.rs:448` 的
> `unwrap_or(0)` 把非字面量数组长度静默当 0 ⇒ 显式 `E-0131`）排其后。**卫生欠账**（顺手收，别单开一轮）：
> ① `btrack.rs:4739` 的 `dump_of` 死测试助手（test target 唯一告警，远端 run #13 已有实录）；
> ② `codegen::emit_driver` 在 `chains.is_empty()` 时先 `return 1` 的入口顺序（D3 与 F1 两处指针都提过）。
> **措辞红线不变**：覆盖 83/2300 ⇒ 任何文档不得出现「INFY v2.0 兼容」的肯定式声称；「两侧装载期校验等价」
> 仍不许讲（F26 前半 / D-42 (a)–(e)）；不许说"`R-0902` 的嵌套上限已端到端验证"（F48）；**F9 再加一条**：
> 不许说"派生代码的类型标注可信" —— F49 的一键两类型今天真实存在，只是被 F35 挡在阶段 [8] 之外。
> **（以下为 F9 轮之前各轮的指针，已被上面一段取代，保留作历史）**
> **F8 轮收尾（2026-10-17）：F8 勾 `[x]`，本段取代下一段** —— 交付提交 **`9c56b45`**（`runtime/infy_rt.c` 的回滚 +
> `runtime/infy_rt_internal.h` 的 `InfyTry` 两个快照字段 + `runtime/test_rt.c` 的成对断言 + 两份脚本）。
> **实现形状**：`InfyTry` 在**安装期**快照 `host_depth` 与 `host_lock_depth`（新增的第二根计数器 = "`g_host_mu`
> 此刻在手上的层数"，是回滚的唯一单位），`infy_rt_catch` 与 `dispatch_node` 两条 catch 路径都调
> `host_call_rollback()`，**只降不升**（往回升会凭空造出这个 catch 点从没见过的层数）。为什么按"安装期快照"而不是
> "host 调用去写它所在的那一层 try"：`infy_panic` 只 longjmp 到**当时最内层**的 try（`infy_rt.c:466` 取
> `infy_tls_try`），而回调体内可能再装更深的 try 点 —— 更深的点用**它自己**的快照才正确（外层那一层还在飞行中，
> 不该被清）。
> **本轮真正多揪出来的是第二半**：`--` 被跳过时泄漏的不只是计数，还有那把**非递归**的 `AcquireSRWLockExclusive`
> ⇒ 症状不是"假报 R-0902"而是下一次 host 调用**挂死**；变异探针 M2（只回滚计数、不解锁）实测挂满 60 s 被脚本杀掉
> ⇒ 这条锁的形状单列成新缺陷 **F48**（`g_host_mu` 持在整个回调期间 ⇒ §11.1 的 host↔INFY 互递归到不了第 2 层 ⇒
> `R-0902` 在真程序里不可达，今天没有任何用例真嵌套过两层）。**别把 F48 当已修**：本轮只修了"跨边界不回滚"，
> 没修"到不了第 2 层"。`infy_tls_unwinding` 的核查结论也写在 F8 条目里（不可达，别再开条）。
> **新基线（本机实测）**：rt harness **32340 assertions / 0 failures**（基线 32335，+4 条 `CK_EQ` +1 条 `expect_panic`）；
> 两条 IFBC 链各 **180/180** + stdout `cmp` 无差异；`-c infy_rt.c` 与 `-c infy_ifbc.c` 各 stderr **0 字节**；
> `cargo check --offline --lib` **0 error / 0 warning**、`cargo test --offline --lib` **548 passed / 0 failed**（Rust 侧零改动）、
> tour 的 `check|build|run|test` + `--verify-reproducible` 全 exit **0**、`infy conformance --report` 仍 **83 = 77/0/6 ⇒ exit 1**（92.8%）、
> `infy fmt --check examples/tour` exit **0**。
> **产物口径变了**：**199975 → 200644 字节**（宿主镜像 199173 → 199842，段 blob 738 + 段尾 64 未变）——
> `infy_rt.c` 是静态链进镜像的，**改 C 运行时必然动产物字节**，而 C11 **12512** / build-id **`d7c4408e…370015`** /
> 节点表 **7-8-9-10-16-20** 三组没动（build-id 的九类输入里没有宿主镜像 ⇒ 只有 dirhash 那条会随 tour 源码动）。
> `docs/status.md`（头一块）/ `docs/coverage.md`（P4·P9·P13·P26·P30·P33·§7.1·§7.3·§11 行）/ `README.md` 的活声称已按此改，
> 历史小节里的旧数保留为当时实测；P30 那句远端实录**没改**（远端还没跑过 F8 ⇒ 不预填异步结果）。
> **推送/CI 现状**：本轮**开头**补推 `5192ddb` 失败（脚本 2 次 TRY，git rc **128**，`unable to connect`，同时刻 `gh api` 正常 ⇒ 抖动）；
> **`run #12`（head `0ff8690`）= `success`** ⇒ **F6 的远端门禁（步 12 的 `fmt --check examples/tour`）与 F7 的判据（步 7 = 548 passed）都已在远端落地**，
> F6/F7 两轮遗留的远端回查到此关闭。本轮收尾把 `5192ddb` + `9c56b45` + 本笔做账一起推（欠账现算，只认 `gh api …/git/refs/heads/toolchain`）。
> **下一轮 = §1 第一个 `[ ]` = F9**（`ExprKind::Int` 只由 `derive` 产生 ⇒ 凡**只**匹配它的判据逐条要么证明可达、要么删；
> 名单起点 = `grep -n "ExprKind::Int" src/*.rs`，`ast::Attr::int_arg`、`cli.rs`、`sema.rs` 在内；**还欠一条锁** =
> F2 轮没给 `primary` 的臂顺序留"整数字面量 = `ExprKind::Lit`"的回归测试）。F10（`sema.rs:616` 的 `u128 as u64` 判别式截断 ⇒
> 报 `E-0042` 而不是回绕）与 F11（`sema.rs:439` 的 `unwrap_or(0)` 把非字面量数组长度静默当 0 ⇒ 显式 `E-0131`）都是同一族的
> "静默取值"缺陷，小、可单轮做完，排在 F9 之后。基线口径提醒：**本机 rustc 在并行编译 lib test 时会 OOM**
> （`memory allocation of 2097152 bytes failed` + `0xc0000409`，本机常驻 vmware-vmx 32 GB）⇒ `cargo test --offline --lib -j 1` 才是可复跑的口径，
> 这不是回归、别去改代码。
> **措辞红线不变**：覆盖 83/2300 ⇒ 任何文档不得出现「INFY v2.0 兼容」的肯定式声称；「两侧装载期校验等价」仍不许讲
> （F26 前半 / D-42 (a)–(e)）；**F8 再加一条**：不许说"`R-0902` 的嵌套上限已端到端验证" —— 它今天只有**伪造深度**的测试，
> 真嵌套被 F48 挡在门外。
> **（以下为 F8 轮之前各轮的指针，已被上面一段取代，保留作历史）**
> **F7 轮收尾（2026-10-17）：F7 勾 `[x]`，本段取代它下面那一段（现已被上面的 F8 段取代）** —— 交付提交 **`13ab2cf`**（`src/borrow.rs` 的新判据 +
> `src/sema.rs` 的 `ConstInfo.is_mut` + `src/cli.rs`/测试的 `file_pkg` 随动 + 用例 4.7-ownership-0006 换形）。
> **三条各自裁"实现错"**：(a) 数值不排除、非原子 `Rc` 不豁免；(b) 链内局部 `var` 不报（§8.2:1297 各焦点独立栈与
> 独立所有权作用域 + `codegen.rs:1639` 帧槽 ⇒ "两条链写同一个链内 `var`"不可构造，旧判据报的就是这个不可达形状）；
> span = 写入处主区域 + 声明处第二区域，且 `render_one`（`diag.rs:478`）只渲染 primary ⇒ 声明座标**同时**进 note。
> 判据的可达形状 = **`static mut` 全局可变路径**：可调用体写 / ≥2 条不同链写 / 唯一写链被任一 `start(chain=C)` 点名 ⇒ 报；
> "单链且没人 start 它"是能证明的单焦点 ⇒ 沉默。**D-19 由 OPEN 改为已裁决**（含"若审签否决 (b) 该改哪两处"）。
> **新基线**：`cargo test --offline --lib` **548 passed / 0 failed**（= 541 + 7，`borrow` 15 → **22**）、
> `cargo test --offline` 全目标 = 548 + bin 0 + doc-test 0、`cargo check --offline --lib` **0 error / 0 warning**、
> tour 的 `check|build|run|test` + `infy fmt --check examples/tour` 全 exit **0**、`infy conformance --report`
> 仍 **83 = 77 Pass / 0 Fail / 6 Blocked ⇒ exit 1**（92.8%，用例只换了源、没换期望）。C 侧零改动（本轮没跑 rt/IFBC 链，
> 下轮按 F8 的性质**必须**跑）。
> **本轮实测另揪出一条真缺陷，登记在 F46 之后：F47**（F7 时 §4.7.5 六项里 `E-1031`/`E-1032`/`E-1033`/`E-1034`
> **四项 0 发射点**；cron-53 已补 `E-1031`，当前状态见 §1 F47），实测 `infy check` 对"链体内写 `static mut`"给 0 error / exit 0；`src/borrow.rs` 的模块文档
> 此前把 `E-1031` 列为已实现 = 假声称，本轮已改为"Not implemented"）。`E-1030`(3) 与 `E-0721`(2) 在发，别写成"全表都缺"。
> **下一轮 = §1 第一个 `[ ]` = F8**（host 调用的嵌套计数在 panic 跨边界时不回滚）：正主
> `runtime/infy_rt.c:2654` 的 `static int32_t g_host_nesting` —— `infy_host_call_event` 先 `>= 8` 判 panic 再 `++`、
> 返回前 `--`，被 §4.16 的 `focus`/`chain` 半径 longjmp 打断时 `--` 被跳过 ⇒ 该焦点之后**所有** host 调用假报 `R-0902`。
> 验收要求：深度存进 `InfyTry`（`infy_rt_internal.h`）并在两条 catch 路径（`infy_rt_catch`、`dispatch_node` 的 `setjmp`）
> 上恢复；`test_rt.c` 加**成对**断言（深度 8 的 panic 被捕获后，下一次正常 `infy_host_call_event` 必须成功而不是 `R-0902`）；
> 顺带核同类风险 `infy_tls_unwinding`（`drain_scope`/`scope_end_common` 里 1→0 被 panic 打断同样悬挂）。
> **C 侧改动的纪律**：这是纯 C 的活，Rust 侧不动；`gcc -c` 三份的 stderr 0 字节、rt **32335/0**、两条 IFBC **180/180** +
> `cmp` 无差异这些既有链要复跑，harness 里 `infy_test_set_host_nesting(0)` 那个兜底（`test_rt.c` 的 `e_call_deep`
> 注明"尾部复位是死代码"）修好之后**必须撤掉**，否则新断言测的是替身。
> 措辞红线不变：覆盖 83/2300 ⇒ 任何文档不得出现「INFY v2.0 兼容」的肯定式声称（逐物理行判，否定标记须与声称同行）；
> 「两侧装载期校验等价」仍不许讲（F26 前半 / D-42 (a)–(e)）；**F7 新加一条**：不许说"INFY 有数据竞争检测器"，
> 本轮做的是"§4.3 可达形状 static 写"，读侧竞争与闭包捕获/跨链 `&mut` 两条面**没有发射点**（D-19 剩余面 ①②③）。
> **（以下为 F7 轮之前各轮的指针，已被上面一段取代，保留作历史）**

> **F6 轮收尾（2026-10-17）：F6 勾 `[x]`，本段取代下一段** —— 交付提交 **`8d9c8e7`**（`examples/tour` 两个 `.infy` 的
> 规范形态 + `scripts/canonicalize-tour.ps1` + `fmt`/`hir`/`codegen`/`conformance` 四处随动 + `ci.yml` 步 12 的新门禁）。
> **裁决 = §9.5 胜、样例侧改写**（D-17 由 OPEN 改判，六种改写形状逐条判了哪一侧错）：规则 6「`package` 前 0 个」
> （已由 **D-9** 裁过次序）+ 规则 10「`#[..]` 与 `pub` 各占一行前置」+ 规则 6「声明之间恰好 1 个空行」三条 ⇒ **样例错**；
> 块体恒逐行、连携块发射成 `gate() {…};` 两条 ⇒ **§9.5 未定，本实现选定**。反方证据照实登记：全规范 **0** 处把 `pub`
> 单独成行、**5** 处写同行（`spec:1796/2034/2037/2045/2047`）⇒ 审签若否决本条，要改的是 `fmt::vis_doc` 的 `HardLine`
> 与 `fmt::tests::attrs_and_pub_each_get_their_own_line` 两条既有锁点，而不是只回滚样例。
> **AST 不变是靠生成码证的，不是自证**：规范化前后各构建一次，`ci.c` 逐行 diff **只差一处**（`Pipeline_locs[6]` 的六个
> 行号常数），其余 **12512** 字节逐字节相同；`fmt` 的第 12/13 条自检（`E-0091`/`E-0092`）全程沉默。
> **本机三组常数随 tour 字节变了**（已同步 status/coverage/README 的现状段，历史行保留当时值）：生成 C11 **12513→12512**、
> `build-id 4d8250b5…55ba`→**`d7c4408e84614ac24fe0475c31e1af24c9ab27c2790c605d9e371b4fac370015`**、节点表 6 行
> **8/9/10/11/16/19→7/8/9/10/16/20**；产物 **199975** 与段 blob **738** 未变。远端口径仍别把本机数当断言（宿主 `cc` 的函数）。
> **新基线（本轮收尾复跑）**：`cargo test --offline --lib` **541 passed / 0 failed**（= 540 + 1，`fmt` 39 → **40** =
> 那条不动点锁点）、`cargo test --offline` 全目标 = 541 + bin 0 + doc-test 0、`cargo check --offline --lib` **0 error /
> 0 warning**、`cargo build --offline --release` exit 0、tour 的 `check|build|run|test` + `--verify-reproducible` 全 exit **0**、
> `infy fmt --check examples/tour` **exit 0**（debug 与 release 各一次 —— 这就是 F6 的验收本体）、`gcc -c` 三份
> （生成的 `ci.c` / `infy_rt.c` / `infy_ifbc.c`）各 stderr **0 字节**、C 侧零改动仍复跑四条链（rt **32335/0**、两条 IFBC
> **180/180** + `cmp` 无差异）、`infy conformance --report` 仍 exit **1**（83 = 77/0/6 · 92.8%）。
> **两处锁点都做过负对照**：把 tour 的 `pub\nenum Phase` 拼回一行 ⇒ `fmt` 那条红；从 yaml 删掉 `fmt --check` 那行 ⇒
> `conformance` 的覆盖面测试红。**新门禁的一条前提要一直带着**：`fmt --check examples/tour` 在 runner 上绿，靠的是 F1 轮加的
> `*.infy text eol=lf` —— 检出成 CRLF 时 §2.1 的 `W-0001` 先手，动 `.gitattributes` 就是动这条门禁。
> **本轮实测收窄了 F44 的范围**（不改它的 `[ ]`）：**`fmt --check` 不写盘**（改前/改后 md5 逐字节相同），
> 写盘的是裸 `fmt` 与 `fmt -w`。另：`examples/tour` 现在是格式化器自己的不动点 ⇒ `fmt -w examples/tour` 变 no-op，
> 但**别的 module 上 F44 的自伤面原样存在**，那条"任何 fmt 实验只做在 `target/scratch/` 副本上"的口径不许撤。
> **本轮新登记 F46**（`logs/*.log` 的中文按 ANSI(GBK) 落盘 ⇒ 审计日志跨工具读不出；`file` 三份同结论，
> 新脚本已用 `-Encoding utf8`）。F43/F44/F45 仍开，别跳指针去抓。
> **推送纪律（F5 轮的 `cancelled` 教训本轮照做）**：本轮只推 **1 笔**（这笔做账提交），勾 F6 的远端判据挂下一轮 ——
> 回查 `gh api …/actions/runs?branch=toolchain` 里 head 覆盖本轮交付的那条 run 的结论，`cancelled` 既不是红也不是绿；
> 现在那条 run 还会多跑一步 `fmt --check`（步 12），红了先分辨是不是 EOL 或样例被动过，**不许**为此放宽任何断言。
> **下一轮 = §1 第一个 `[ ]` = F7**（`E-0121` 的判据与 §4.3/UB-006 不一致，**D-19 仍 OPEN**）：正主
> `src/borrow.rs:460` 的 `mutable && !ty.is_numeric() && !matches!(ty, Ty::Rc{..})` —— (a) 数值 `var` 跨链静默通过、
> (b) 链内局部 `var` 反被当跨链共享（偏严）、同一诊断的 span 走 `b_span_default()` = `Span::empty_at(0,0)` 指不到绑定处。
> 验收要求成对断言「数值绑定也报 / 局部 `var` 不报」并把结论写回 D-19；现状四条相关测试名在 BACKLOG 的 F7 条目里。
> 措辞红线不变：覆盖 83/2300 ⇒ 任何文档不得出现「INFY v2.0 兼容」的肯定式声称（逐物理行判，否定标记须与声称同行）；
> 「两侧装载期校验等价」仍不许讲（F26 前半 / D-42 (a)–(e)）。**F6 单独解禁一句**：可以说"仓库里 `examples/tour` 的副本是
> §9.5 的规范写法"，不可以说"规范 §14 的围栏代码块本身是规范写法"。
> **（以下为 F6 轮之前各轮的指针，已被上面一段取代，保留作历史）**

> **F5 轮收尾（2026-10-17）：F5 勾 `[x]`，本段取代下一段** —— 交付提交 **`1282b92`**（只含 `src/cli.rs`：`VALUE_OPTS` +
> `split_positional()` + fmt 的目录展开 + `--derive` 显式拒绝 + 5 条测试）。根因比原条目宽：**共享 positional 把取值型
> 选项的值当成路径** ⇒ `check --target <T> <dir>` / `build` 同一条当时也是 exit 1，不只是 fmt/expand 少写目录分支。
> **上一轮留的第一件事（回查 run #7）已有答案，而且不是红**：`scripts/push-branch.ps1` 之后的三个 run 里
> **#7（`e77d180`）与 #8（`98037dd`）= `conclusion cancelled`**，机制在 `.github/workflows/ci.yml:35-37`
> （`concurrency.group = infy-ci-${{ github.ref }}` + `cancel-in-progress: true` ⇒ 同一分支上后来的推送取消还在跑的那条，
> 不是构建失败）；**#9（`76bbad4`）= `success`，步 1-12 逐条 `success`，步 7 = 535 passed / 0 failed**。
> `git merge-base --is-ancestor e77d180 76bbad4` 实测为真 ⇒ **#9 的树包含 F4 轮那笔 `src/` 改动**，所以 F1 的判据
> （"任何一次 run 变红就把本条重新打开"）由 #9 给出，**F1 保持 `[x]`，不重开**。别把 cancelled 读成回归，也别拿它当"CI 绿"的证据 —— 绿的是 #9。
> **下一轮 = §1 第一个 `[ ]` = F6**（§14 导览源码不是 §9.5 的格式化不动点 ⇒ 先判定"规范互相矛盾"还是"格式化器/样例有一处写错"，
> 裁决进 `docs/spec-deviations.md`）。起手现成件（本轮已量，不必重审）：`infy fmt --check examples/tour` 现在直接可用，
> 报 **"2 file(s) are not canonical"** + exit 2，脏的两个文件 = `cmd/runner/main.infy`、`core/build/mod.infy`，
> 与 `(cd examples/tour && infy fmt --check)` **逐字同结论**（只差路径显示：前者相对、后者绝对，因为无参数形态从
> `find_module_root(None)` 拿到的是绝对路径 —— 显示差异，不是判据差异）。
> **本轮实测出三条真缺陷，已按顺序登记在 F42 之后：F43 / F44 / F45**（F43 = 除 conformance 外每个命令静默忽略未知开关，
> 实测 `check --bogus-flag examples/tour` exit 0；F44 = **`infy fmt` 不带 `-w` 也原地改写文件**，`cmp` 实测字节变了，
> 根因是 `fmt_cmd` 的写盘支从不读 `in_place`；F45 = §9.5 第 11/14 条的两个入口 `fmt::check_file` 与 `InfyfmtConfig::parse`
> 在 `src/` 里**零调用点** ⇒ 非 `.infy` 文件被当源码解析出 2 条 `E-0053`、`.infyfmt` 一行也不生效）。
> **别跳指针去抓它们**；但 F44/F45 与 F6 都在 `fmt_cmd` 这一支上 ⇒ 做 F6 时若顺手看清了那两条臂，就把复例贴进 RUNLOG，**不要半修**。
> 一条**动手前的安全口径**（本轮差点自伤）：`infy fmt -w` 与不带 `-w` 都会写盘（F44），所以**任何 `fmt` 实验只准在
> `target/scratch/` 的副本上做**，`examples/tour` 的源码在 F6 裁决前不许被格式化器改写。
> **基线（本轮收尾复跑）**：`cargo test --offline --lib` **540 passed / 0 failed**（= 535 + 5，`cli` 41 → **46**）、
> `cargo check --offline --lib` **0 error / 0 warning**、`cargo build --offline --release` exit 0、
> tour 的 `check`/`build`/`run`/`test` + `--verify-reproducible` 全 exit **0**（本机产物仍 **199975**）、C 侧零改动仍复跑四条链
> （两份 `-c` 各 **0 告警**、rt **32335/0**、两条 IFBC **180/180** + `cmp` 无差异）、
> `infy conformance --report` 仍 exit **1**（83 = 77/0/6 · 92.8%）、`fmt --check examples/tour` 仍 exit **2**（F6）。
> 措辞红线不变：「两侧装载期校验等价」仍不许讲（F26 前半 / D-42 (a)–(e)）；覆盖 83/2300 ⇒ 任何文档
> 不得出现「INFY v2.0 兼容」的肯定式声称（逐物理行判，否定标记必须与声称同一行）。
> **F5 勾 `[x]` 不声称的两件**：`infy fmt` 现在会写盘这件事本身是对的（F44 未修）；`.infyfmt` 生效（F45 未修）。
> **（以下为 F5 轮之前各轮的指针，已被上面一段取代，保留作历史）**

> **F4 轮收尾（2026-10-16）：F4 勾 `[x]`，本段取代下一段** —— 走的是验收允许的**记录**路（裁定 = 偏差 **D-50(a)–(c)**，
> 4 条锁点 + 1 次实测负对照）。**为什么不走实现路**：附录 C-7「仍缺 ④」把 LSP 的增量诊断/§9.4 逐字节一致性定义为空白，
> §10.4 又要求 TLS 后端内置在 `.inf rt` 段而 §1.3 禁止第三方依赖 ⇒ 这两件在规范/约束改口之前只能记录；
> vtable 那件本轮**定死了偏移表**（`docs/internals/runtime-abi.md` §1，唯一真值 = `hir::Layouter::vtable_record`，
> 文档是被读回来比对的那一侧）。
> **推送与 run（2026-10-17 00:0x 收尾）**：`scripts/push-branch.ps1 -Branch toolchain` 第 **1** 次即脚本 exit 0 ⇒
> 交付提交 **`e77d180`** 已在远端（脚本自报回查 `debt 0`）。**它触发的 run `38928670201`（run_number 7，head `e77d180`）
> 收尾时仍 `in_progress`** ⇒ **下一轮开头先回查逐步结论**：绿 = 无事；**红就按 F1 的验收读法把 F1 重新打开**并按逐条根因处置
> （本轮**动了 `src/`**，所以 run #7 不是"纯做账 run"，它对 F1 有判据力）。紧随的补记提交所触发的 run 只是确认，不是新前置。
> **下一轮 = §1 第一个 `[ ]` = F5**（`infy fmt` / `infy expand` 的目录参数与 `infy check` 不一致）。起手现成件（本轮已定位，不必重审）：
> 失败点 = `cli.rs:1616 fmt_cmd`（`1641` 那句 `error: 无法读取 …` 就是把目录当文件 `read` 的现场）与 `cli.rs:1711 expand_cmd`；
> `check` 那条走的是 `load_scoped()` 的 module 根发现（`MODULE.infy.toml`），三条命令要一致就得让 fmt/expand 也接同一套发现，
> 而不是各写一份。验收按 F5 原文：三条命令各带目录参数行为一致 + 进 `src/cli.rs` 的测试。
> **本轮实测出三条真缺陷，已按顺序登记在 F39 之后：F40 / F41 / F42**（F40 = 任何 `import "std/…"` 都不产生绑定 ⇒
> 整个 §10 面从源码够不到，`cli.rs:330` 的 `ImportSource::Std => {}` 空臂是正主，也是 F19(a) 的上游；
> F41 = `dyn` 上转缺失；F42 = `impl` 方法体里 `self.field` 恒 `E-0110`，根因已读到行）。**别跳指针去抓它们**，
> 但 F40 与 F5 都要动 `load`/阶段 [3]，接 F5 时如果顺手看清了绑定面，就把 F40 的复例贴在 RUNLOG 里，不要半修。
> **一条口径给下一轮（本轮自伤一次记下的）**：`rt_tests` / 两份 IFBC 二进制**必须在 `target/scratch` 下运行** ——
> `test_rt.c:1501` 的夹具路径写死 `../../runtime/fixtures/…`，在仓库根跑会 segfault + 一串假 FAIL（看着像回归，其实是 CWD）。
> **基线（本轮收尾复跑）**：`cargo test --offline --lib` **535 passed / 0 failed**（= 531 + 4）、
> `cargo check --offline --lib` **0 error / 0 warning**、`cargo build --offline --release` exit 0、
> tour 四条 + `--verify-reproducible` 全 exit **0**（本机产物仍 **199975** / C11 **12513**）、rt **32335/0**、
> 两条 IFBC **180/180** + `cmp` 逐字节相同、`infy conformance --report` 仍 exit **1**（83 = 77/0/6 · 92.8%）、`fmt --check` 仍 exit **2**（F6）。
> 措辞红线不变：「两侧装载期校验等价」仍不许讲（F26 前半 / D-42 (a)–(e)）；覆盖 83/2300 ⇒ 任何文档
> 不得出现「INFY v2.0 兼容」的肯定式声称（逐物理行判，否定标记必须与声称同一行）。
> **F4 勾 `[x]` 不声称的三件**：`infy lsp` 能用、`std.net` 能调用、跨 `.infib` 的 `dyn` 链接成立 —— 三条都是
> **明确未实现**（D-50），本轮只把"拒绝的形态"钉住。
> **（以下为 F4 轮之前各轮的指针，已被上面一段取代，保留作历史）**

> **cron-26 轮收尾（2026-10-16）：F1 已勾 `[x]`，本段取代下一段（同轮的「F1 回到 `[ ]`」那段）** ——
> 含 EOL 次序修复的那个 commit（`c7312eb`）触发的 **run `38912466381`（run_number 4）= `success`，步 3-12 逐条 `success`**，
> 远端打印 `core.autocrlf = true`（守卫在真条件下跑）；远端实数：步 7 **531 passed / 0 failed**、步 8 告警 **0**、
> 步 9 两份 `.c` 各 **0 告警**、步 10 rt **32335/0**、步 11 两条 IFBC **180/180** + `cmp`、步 12 tour 四条 +
> `--verify-reproducible`（**221666** 两目录相同）+ `artifact info --nodes` 全 exit 0；日志 957 行、`FAILED`/`panicked` **0** 处。
> **验收读法定死（防下一轮拿"做账提交也要绿"无限自指）**：勾 `[x]` 认的是**包含该轮交付的那个 commit 触发的 run**；
> 之后的纯文档 run 只是确认。**任何一次 run 变红就重新打开本条。**
> **下一轮 = §1 第一个 `[ ]` = F4**（`infy lsp` / `std.net` TLS / `dyn Trait` vtable 偏移表：要么实现，要么在
> `docs/spec-deviations.md` 保持"明确未实现"记录）。起手现成件见下一段末尾（本轮 grep 过，不必重审）。
> 一条**已量过、留给下一轮判断**的待办：CI 步 3 的判据现在是 `git status --porcelain`，本轮实测它在两个方向上都不可靠
> （run #1 型：改写了字节却"干净"；本轮 run #2 型：该报的会因 racy-clean 漏报）。要不要换成内容级判据由下一轮定，
> 但**别**为了让它绿而放宽（经验库 [[checkout-eol-is-an-executed-surface]] 第 5 形态）。
> 措辞红线不变：「两侧装载期校验等价」仍不许讲（F26 前半 / D-42 (a)–(e)）；覆盖 83/2300 ⇒ 任何文档
> 不得出现「INFY v2.0 兼容」的肯定式声称（该测试**逐物理行**判，否定标记必须与声称同一行）。
> **（以下为 cron-26 轮前半/中段与 cron-25 轮的指针，已被上面一段取代，保留作历史）**
> **cron-26 轮后半（2026-10-16）：F1 回到 `[ ]`，本段取代下一段（同轮前半那段「F1 勾 `[x]`」）** ——
> 因为**做账提交自己触发的 run #3（`38910330820`）= `failure`**，红在 CI 步 3「检出没改写工作树」，
> 而根因是 **F1 的修法本身有缺陷**：`.gitattributes` 后匹配优先，全局 `*.infy text eol=lf` 写在
> `conformance/cases/** -text` 之后 ⇒ 盖掉语料例外 ⇒ 故意带 **6 个 CRLF 对**的 `2-lexical-0002/main.infy`
> 被 clean 过滤器抹成 LF ⇒ 归一化 ≠ blob ⇒ **在 autocrlf=true 的检出里永久 dirty**。
> 本机 `git clone` 到 `target/scratch/eolprobe` 复现（`porcelain` 恰这一条）；对照组 `2-lexical-0001` =
> **1 个裸 CR / 0 个 CRLF 对** ⇒ 不脏（远端也只报一个文件）。**字节没被 smudge 改写**（工作树仍是 6 个 CR）
> ⇒ 用例语义还活着 ⇒ **run #2 步 3 没红 = 运气**（**观察**：同一棵树、同一份属性表，run #2 绿而 run #3 红，且隔离探针里
> `git status` 的读数随时间翻转 ⇒ 守卫的结论不由内容单独决定；**机制归因 = 推断**，stat 缓存可信时 `git status` 不比内容
> （racy-clean 那一族），本轮没直接量到 git 内部）⇒ **「守卫绿」≠「树干净」**，这句是给下一轮的判据、不是给 CI 加冕。
> **修法**：语料例外的 `-text` 重新声明在全局规则**之后**（三行：`conformance/cases/**`、`**.infy`、`**.infy.toml`）；
> 新测试 `the_corpus_eol_exception_is_declared_after_the_global_infy_rule` 两头钉（次序 + 工作树里两条正反例的形状），
> **两条负对照都实测变红**（翻次序 → 红并报行号；抹 0002 的 CR → 红并报「0 个 CRLF 对」），`cmp` 验证复原。
> **新基线**：`cargo test --offline --lib` **531 passed / 0 failed**（+1 = `conformance` 18 → **19**）、
> `cargo check --offline --lib` **0 error / 0 warning**、`cargo build --offline --release` exit 0、
> tour 四条 + `--verify-reproducible` 全 exit 0（本机产物 **199975**）、C 四链复跑（两份 `-c` 各 stderr **0 字节**、
> rt **32335/0**、两条 IFBC **180/180** + `cmp` 无差异）、`conformance --report` 仍 exit **1**（83 = 77/0/6 · 92.8%）、
> `fmt --check` 仍 exit **2**（F6）。
> **下一轮第一件事 = 回查 run #4**（本轮修复推上去之后由推送触发；`gh api …/actions/runs?branch=toolchain`，
> 逐步结论用 `…/runs/<id>/jobs`，日志用 `gh run view <id> --job <jobId> --log`）：**绿了才把 F1 勾 `[x]`**，
> 红了按逐条根因处置、**不许**为了让守卫变绿而放宽步 3（也不许把 199975 那种本机常数写成远端断言，见下一段那条口径纠正）。
> F1 之后 §1 第一个 `[ ]` = **F4**（`infy lsp`、`std.net` TLS、`dyn Trait` vtable 偏移表：要么实现，要么在
> `docs/spec-deviations.md` 保持"明确未实现"记录）。起手现成件（本轮 grep 过，不必重审）：`infy lsp` 已在
> `cli::NOT_IMPLEMENTED` 名单里（显式拒绝，不是假成功）；`stdlib.rs:64-66` 的 `std.net.*` 三条 `native: None`；
> `hir::vtable_layout` **已实现且有测试**（`drop`/`size`/`align` + 方法指针 = `24 + 8n`，`hir.rs:656`），
> 缺的是 `codegen.rs:670` 与 `:2395` 的发射（两处都已是显式 `CgError`，不是静默）⇒ vtable 是三件里唯一有真实落点的。
> 一条待办留给下一轮**判断**（本轮不扩大改动面）：步 3 的守卫要不要从 `git status --porcelain` 换成
> 「按 `git diff --no-textconv --binary` 或直接查字节」这种**内容级**判据 —— 本轮实测已经证明 porcelain 会漏报
> （racy-clean），这与经验库 [[checkout-eol-is-an-executed-surface]] 的「porcelain 空≠字节没改写」是同一件事的两面。
> 措辞红线不变：「两侧装载期校验等价」仍不许讲（F26 前半 / D-42 (a)–(e)）；覆盖 83/2300 ⇒ 任何文档
> 不得出现「INFY v2.0 兼容」的肯定式声称（这条是 `no_markdown_doc_claims_the_compatibility_name` 的判据：
> **逐物理行**看，所以否定标记必须和那句声称**同一行**，换行就红）。
> **（以下为 cron-26 轮前半与 cron-25 轮的指针，已被上面一段取代，保留作历史）**
> **cron-26 轮（2026-10-16）= F1 勾 `[x]`，本段取代下一段的「下一轮第一件事：还是先补推 `toolchain`」**：
> 开头 `scripts/push-branch.ps1` 第 **1** 次即 exit 0 ⇒ 远端 `toolchain` = `6efb926` = 本地 HEAD、现算欠账 **0**
> （cron-24/25 两批全败欠的 **7** 个提交全清；**没**动 git 配置、**没**换凭据，`github.com:443` 这轮不抖）。
> 推送当场触发的 **run `38908208089`（run_number 2 / event push / head_sha `6efb926`）= conclusion `success`，12 步逐条 `success`**，
> **run #1 里 skipped 的步 8-12 第一次在远端跑且全部拿到实数**：check 告警 **0** · 两份 `.c` 各 0 告警 · rt **32335/0** ·
> IFBC 两条链各 **180/180** + `cmp` 过 · tour 四条 + `--verify-reproducible` + `artifact info --nodes` 全 exit 0 且
> **节点表 8/9/10/11/16/19 与 §8.4 金样逐行相同**、C11 **12513** 字节与本机相符；步 7 `cargo test --offline` =
> **530 passed / 0 failed** ⇒ run #1 那三条 `W-0001` 假红消失（EOL 锁在远端实测生效）。日志已取回本机
> （`gh run view --log` → 956 行，`FAILED`/`panicked` 命中 **0** 处），下列数字全部取自该日志而非引用上一轮。
> **两条只认远端的供给事实**：runner 上 `gcc` 在 PATH（步 5 success）、`setup-python@v7` 给的是 **CPython 3.14.8**（本机 3.14.6）
> 而 `btrack::tests::py_unit_fixture_is_exactly_what_the_ingest_produces` 在它上面仍 `ok` ⇒「B 轨夹具只对本机那个 patch 成立」不成立。
> **一条要传给下一轮的口径纠正**：远端 tour 产物 **221666 字节 / build-id `e39398bc…a5be`** vs 本机一直记的
> **199975 / `4d8250b5…55ba`** ⇒ **产物字节与 build-id 是宿主 `cc` 的函数，不是跨机常数**（远端 `.inf meta` 自带
> `source_toolchain gcc 15.2.0`，本机 MSYS2 是 16.2.0；镜像 220864 vs 199173，而**段 blob 738 + 段尾 64 两侧逐字节相同**）。
> CI 对这些数**只打印不门禁**是正确设计，别"顺手补上"；把 199975 当远端断言 = 把 CI 永久钉红。
> **下一轮 = §1 第一个 `[ ]` = F4**（`infy lsp`、`std.net` TLS、`dyn Trait` vtable 偏移表：要么实现，要么在
> `docs/spec-deviations.md` 里保持"明确未实现"的记录）。起手现成件（本轮 grep 过，不必重审）：`infy lsp` 已在
> `cli::NOT_IMPLEMENTED` 名单里（显式拒绝，不是假成功）；`stdlib.rs` 的 `std.net.*` 三条 `native: None`；
> `hir::vtable_layout` **已实现且有测试**（`drop`/`size`/`align` + 方法指针 = `24 + 8n`），缺的是 `codegen.rs:670/2395`
> 的发射（两处都已是显式 `CgError`，不是静默）。措辞红线不变：「两侧装载期校验等价」仍不许讲（F26 前半 / D-42 (a)–(e)）；
> 覆盖 83/2300 ⇒ 任何文档不得出现「INFY v2.0 兼容」的肯定式声称。
> **（以下为 cron-25 轮的指针，已被上面一段取代，保留作历史）**
> **下一轮第一件事：还是先补推 `toolchain`**（F3 轮开头走 `scripts/push-branch.ps1`，两次全败 = 第 1 次
> `Recv failure: Connection was reset`、第 2 次 `Failed to connect to github.com:443 after 21071 ms`，而同一时刻
> `gh api` 正常 ⇒ 仍是 `github.com` 侧抖动，**不动 git 配置、不换凭据**；远端 `toolchain` 回查仍 = `1896c2a`
> ⇒ **EOL 修复还没上远端、run #2 还没被触发**。欠账每次**现算**（`gh api …/git/refs/heads/toolchain --jq .object.sha`
> + `git rev-list --count <远端SHA>..HEAD`），别抄固定数），再用 `gh api …/actions/runs?branch=toolchain` 取 **run #2**
> 的逐步结论 ⇒ 做到了才把 F1 勾 `[x]`。**「runner 供给」那两条疑问 run #1 已经答过了**（步 1-6 全 success ⇒
> `windows-latest` 有 `gcc`、`setup-python@v7` 装得上 CPython 3.14），run #2 真正要看的是**步 8-12**：它们在 run #1
> 里因 `set -e` 全 `skipped`，**在远端从没跑过一次**（`cargo check` 告警数、两份 `-Wall -Wextra -c`、rt harness 的
> `cd target/scratch`、IFBC 两条链 + `cmp`、tour 四条 + `--verify-reproducible` + `artifact info --nodes`）。
> 红了按逐条根因处置、照实记，**不许**放宽断言。之后就做 §1 的第一个 `[ ]` = **F4**
> （`infy lsp`、`std.net` TLS、`dyn Trait` vtable 偏移表：要么实现，要么在 `docs/spec-deviations.md` 里保持"明确未实现"的记录）。
> **F3 轮（2026-10-16）已勾 `[x]`**：`.gitignore` 改成按**产物形状**列（`*.log` + `logs/` + `*.tmp` + `*.o` +
> `/rt_tests` `/ifbc_tests` `/ifbc_real` `/a.out` `/chunk.txt`），5 项仍在跟踪的一次性产物由新脚本
> `scripts/untrack-artifacts.ps1` **只摘索引**（`git rm --cached` ⇒ 文件留磁盘、逐条写回滚命令；干跑命中 5 拒绝 0、
> `-Apply` exit 0、复跑 `NOOP` exit 0、`git ls-files` 产物形状 = 0 行），新测试把名单**两头**钉住
> （六条必需整行相等 + 十四种禁止形状不许出现 + 每个 `.ps1` 的 log 必须在 `logs/`）= `conformance` **17 → 18**、
> 基线换为 **530 passed / 0 failed**、check **0 error / 0 warning**（口径未变）。证据 = `docs/coverage.md` **P31**
> 与 `docs/status.md` 的 F3 一节。**一条实测掉的假设**：CRLF 版 `.gitignore` 在隔离仓库里模式照常命中 ⇒ 没给它补
> `text eol=lf`。`src/` 生产代码一字未动 ⇒ 12513 / 199975 / `4d8250b5…55ba` 逐字节不变是**预期**，四条 C 链仍复跑未变。
> **F1 轮（2026-10-16）= 落地但仍未勾 `[ ]`**（远端回查没做到）：`.github/workflows/ci.yml` 落成 = `cargo build --offline --release` + `cargo test --offline` + `-Wall -Wextra` 的 C 侧编译自检（stderr 非空即红）+ rt/IFBC 两份 harness（IFBC 两条链 + `cmp`）+ tour 端到端 9 个 run 段，全部在本地按 GitHub 的执行方式逐步 exit 0；`conformance` **14 → 17** 把 yaml 的命令覆盖面、四个重写夹具的开关、Windows-only 与两条防假红守卫钉住。基线 **527 passed / 0 failed**、check **0 error / 50 warning**（只报不门禁）、`infy conformance --report` 仍 83 = Pass 77 / Fail 0 / Blocked 6 ⇒ **exit 1**、`fmt --check` 仍 **exit 2**（F6 未裁决）。证据 = `docs/coverage.md` **P30** 与 `docs/status.md` 的 F1 一节；远端 run 的结论只认 RUNLOG `cron-23-push` 行的 `gh api` 回查。
> **E3 轮（2026-10-16）已勾 `[x]`**：§12 逐分类通过率落进 `docs/coverage.md` **§6**（20 行 × 11 列 + 三档小计 + 合计 + 缺口三分类）与 README 的「距 §12 的 100% 还差哪些类」，副本配了逐格回核 + 红线机检 ⇒ `conformance` **11 → 14**、基线 **524 passed / 0 failed**、`cargo check` **0 error / 50 warning**（HEAD 全量重检的告警**集合**与工作树逐条 `diff` 相同）、`infy conformance --report` 的数字**一字未变**（83 = Pass 77 / Fail 0 / Blocked 6 · 92.8% · 覆盖 83/2300 ⇒ exit 1）。证据提交 `008bd93`。
> **F2 轮（2026-10-16）已勾 `[x]`**：`cargo check --offline --lib` 的告警 **50 → 0**（0 error，未用 `#[allow(...)]` 消数、未新增），基线换为 **529 passed / 0 failed**（+2 = `cli` 39、`btrack` 31）。逐条去处 = `docs/status.md` 的 F2 一节，对外行 = `docs/coverage.md` **P1/P2/P30**；两处判成「没接上」的已接线 = 偏差 **D-49**（§9.6 的 `[lints]`）与 `btrack` 的 ZIP 成员偏移（`lho` → `data_off`，带**负对照实测**）。
> F2 轮留下的**新欠账**（四条都量过，不用重审）：
> (1) **F2 的口径只覆盖 `--lib`** —— `cargo build --offline --release` 与 bin 目标里若另有告警，本轮没逐条清（release 构建本身 exit 0）。
> (2) **`primary` 的臂顺序仍无回归锁** —— 死臂删了，但「整数字面量 = `ExprKind::Lit(Lit::Int)`」这句话今天没有测试钉住（= F9 验收的第二半）。
> (3) **§9.5 第 2 条的 tab 测量半边** = 新登记 **F39**（删掉的 `expand_tabs_for_width` 是它的残骸，不是它的实现）。
> (4) 一处入口顺序问题仍未动：`codegen::emit_driver` 在 `chains.is_empty()` 时直接 `return 1;`，而 `HirEntry::Main` 那条分支在它**后面**（D3 轮记的）。
> **E3 轮的现成件（别再造）**：`docs/coverage.md` §6 = 逐分类数字的对外副本（§1 的证据命令表仍按 P 编号引用）；`conformance::tests` 的三条文档回核/红线测试 = CI 该跑的红线看门狗；E2 的 `cli::NOT_IMPLEMENTED` / `conformance_report_text` / `conformance_exit` 不变；跑用例集的三条测试共用 `CORPUS_SERIAL` 锁（`run_case` 的 scratch 目录只按用例 id 命名，同进程并发会互删 module，现场症状是**语义码** `E-0600` 而不是文件锁错误）。
> **E2 轮（2026-10-16）已勾 `[x]`**：`infy conformance --report` 接进 `cli.rs`，实测 20 行逐分类 + 三档小计 + 合计 ⇒ **exit 1**（裁定 = 偏差 **D-48 (a)–(g)**）。
> **E2 轮新增的常驻面（别再造）**：`cli::NOT_IMPLEMENTED`（拒绝臂名单常量，`conformance_is_no_longer_a_refused_command` 钉它
> —— 拒绝臂与已接线命令共享 exit 1，只有名单能让"命令又躺回拒绝臂"变红）；`cli::conformance_report_text(ran, selected)`
> 是唯一渲染入口（空分类的 `n/a`、`defect=`、"不得声称兼容"这些**措辞本身**被测试逐子串断言）；
> `cli::conformance_exit(fail, blocked, short_rows)` 把退出码规则与用例集状态**分开**钉（规则变了必须同时改 D-48(a)）。
> **E2 轮的实测事实**：命令打的三档数字与 `conformance::tests` 在测试里算的逐位相同 = 同源要求（D-47(h)：运行器只有
> `cli::check_verdict` 一条路径），不是巧合；本轮**零实现缺陷修复**（`conformance::*`、前端、C 侧一字未动）。
> **E1 轮留下的现成件（别再造）**：`cli::check_verdict(root, scope) -> Option<Verdict{codes, exit, rendered}>`
> = `infy check` 的同一条链（`load_scoped` + `analyse` + 干净时 `ingest_b_track`），E3 也不要写第二套前端；
> `CATEGORIES`（20 行）与 `CATEGORY.toml` 的双向锁（改表 → `INFY_REGENERATE_CATEGORIES=1` 重渲染；
> 不改而漂 → 加载失败）；`conformance::tests::probe_corpus_dump_verdicts` 是**作者工具** =
> `INFY_CONFORMANCE_PROBE=1 cargo test --offline --lib -- --nocapture conformance::tests::probe_corpus`
> 每行打 `id / 实得码 / exit / 结论`，新用例的期望先在这里量、再对照它声称的条款**审**，不许盲抄。
> **E1 轮新登记的缺口 F34–F38**（E3 只是把它们列进缺口表，别当已完成）：F34 `Vec::clone` 不在 §10 表里；
> **F35 任何 derive 都过不了 `infy check`**（生成体调 `std.fmt.format_*` 而 std 表没有 ⇒ derive 的 57 项单测
> 全是文本断言、生成体从未被 [2]-[4] 回读，`examples/tour` 也没写 derive）；F36 同一根因两阶段各报一次；
> F37 未知 `@` 前缀级联 8 条 `E-0053`；F38 §1.3 领域扫描零调用点 + `std/domain_terms.txt` 不在仓库。
> **用例格式的坑**：`.gitattributes` 的 `conformance/cases/** -text` 别删（`core.autocrlf=true` 把行尾变成
> CRLF，而 §2.1 的 `W-0001` 就把行尾当被测面 ⇒ 每条用例多一条诊断）；B 轨用例的清单写 `@PY_MINOR@`
> 而不是硬编码 minor（否则用例集在测机器而不是测实现）；`expect = []` 必须显式写（空是声称、缺是漏）；
> 编号 = 目录名且**只增不复用**（§12 明令"已有用例的编号与期望不得改变"）。
> **D3 轮留下的 A 轨余项（E1 用不到，但别当已完成）**：**F31**（`#[repr(C)]` struct / ADT 不透明指针没有
> 跨边界落点 ⇒ §7.6.1 样例自己的 `-> *mut DecHandle` 过不了 = 规范样例不能构建）、
> **F32**（§7.6.2 工具链发现/注册、`recipe.toml` 审计、版本核对 `E-0604` 与 `--allow-toolchain-drift` 全未接，
> A 轨只驱动 `--cc`/`$CC` 那一个 `cc`；`#[link(toolchain=…, flags=[…], isolation=…)]` 三个参数**读出来但没有消费者**）、
> **F33**（§7.6.3 项 3 非标量 thunk、项 5 外部行号→INFY 位置、§7.6.1 的 `W-0720` 与"声明了但未导出 →
> 链接期 `E-0604`"映射、§7.6.5 `E-0724`、§7.6.6 `isolation = "process"`）。
> **D3 轮的现成件（别再造）**：A 轨的命名 / 类型表 / 产物文本一律从 `atrack::*` 取（`wrapper_symbol`、
> `normalized_block`、`boundary_c`、`decl_gaps`、`binding_header`、`unit_c_source`、`pair`、`wrapper_plan`）——
> `codegen` 与 `cli` 从同一批函数取，所以头里的原型与 `ci.c` 的调用点不可能不一致；
> `sema::FnInfo::link_unit` 与 `hir::HirFn::link_unit` 是"这条声明属于哪个 `#[link]` 单元"的唯一来源。
> 加 A 轨源会**动**链接输入 ⇒ 产物字节与 build-id 会变（预期变化，须同步 status/coverage/README/本节）；
> 不加 A 轨源则 12513 / 199975 / `4d8250b5…55ba` 必须逐字节不变，D3 轮已按这条验过。
> **仍有效的 D3 手法（写 A 轨相关的任何东西前先看）**：判据"写死 / 恒假 / 占位"那一族本轮清了三个 ——
> `sema::in_extern_block`（恒 `false`，且它只在顶层 `;` 体那条路上被读，答案本来就是 `false` ⇒ 删除而不是
> "修好"）、`E-0721` 的 `link_names().iter().any(|_| true)`（与"被调者是不是 A 轨"无关 ⇒ 换成 `is_foreign`）、
> `hir::HirFn::signature_text`（零调用点 ⇒ 现在是包装哈希的输入）。认法见经验库
> `infy-unreachable-implementation-branch`。缺 `cc` 时先查 PATH（`gcc` 在 `/c/msys64/ucrt64/bin`）。
> **D2 轮的现成件（别再造）**：`infy ifbc dump|verify` 已可用（P22/P23/P24），§12.3 的黄金文件现在能直接从
> 命令行取；`--canonical` 是双侧共用文本且此时 stdout 是纯的 ⇒ **E2/E3 的期望文件可以直接用命令生成**，
> 不必再进 C 目录跑 harness；要与 C 侧对表形状时，`docs/internals/ifbc-encoding-rust.md` 与
> `runtime/IFBC.md` 那两份镜像表是参照。
> **仍然不许讲的话**："两侧装载期校验等价"（**F26 前半**，清单 = D-42 (a)–(e)）—— D2 的实现把这句 note
> 直接打进命令输出了，措辞照 `docs/coverage.md` 的"被测对象是生产运行时吗"那一行。
>
> **D2 轮实测（本轮复跑，非引用）= 新基线**：`cargo test --offline --lib` **468 passed / 0 failed**
> （基线 460，+8 全在 `cli`：20 → **28**；全分布 `lexer` 79 · `derive` 57 · `fmt` 39 · `macro_expand` 35 ·
> `btrack` 30 · `cli` **28** · `pkg` 24 · `sema` 22 · `ifbc` 22 · `codegen` 22 · `hir` 20 · `artifact` 18 ·
> `toml` 15 · `borrow` 15 · `sha256` 12 · `codes` 9 · `parser` 8 · `base64` 7 · `stdlib` 4 · `diag` 2 = 468）；
> `cargo check --offline --lib` 0 error / **50 warning**（未新增）；`infy check|build|run|test examples/tour`
> 全 exit 0、`--verify-reproducible` exit 0、`infy artifact info … --nodes` exit 0、生成 C11 仍 **12513** 字节 /
> 产物仍 **199975** 字节 / `blob 738` / `build-id 4d8250b5…55ba` 逐字节未变（本轮没碰 [7]-[9]）、
> 生成 C 的 `gcc -std=c11 -Wall -Wextra -I runtime -c` exit 0（0 error / 0 warning）、
> `(cd examples/tour && infy fmt --check)` 仍 exit **2**（F6 未裁决）；**C 侧零改动**（`.c`/`.h` 一行没动）
> 仍复跑四条链：`-c infy_rt.c` 与 `-c infy_ifbc.c` 各 **0 告警** exit 0、rt harness **32335/0**
> （必须在 `target/scratch` 里跑）、替身链与生产链 IFBC 各 **180/180** 且两份 stdout `cmp` **无差异**。
>
> **D2 轮新增的常驻面**：
> (1) `cli.rs` 的 §7.8.4 检视层：`IfbcInput{images, container}` / `IfbcOpenErr::{Neither, Framing}` /
>     `classify_ifbc`（先容器后裸镜像；容器只接受"恰好 1 个模块"）/ `ifbc_dump_text(image, canonical)` /
>     `ifbc_verify_image(image, all_errors)` / `ifbc_verify_canonical_text(images)` /
>     `ifbc_empty_region_text(sub, n)`（空区那两行做成**函数**，因为措辞本身就是断言对象）/ `ifbc_cmd`。
> (2) 测试件：`cli::tests::{fixture_bytes, fixture_path, container_with_ifbc, scratch_file}` ——
>     `container_with_ifbc` 用 `artifact::write` 现造带非空 `.inf ifbc` 的容器（今天没有任何真实构建会写它），
>     这是命令的"产物路径"唯一可测形态；F29 落地后这些测试不必改。
> (3) 裁定 = 偏差 **D-45** 的 (a)–(e)：输入形态与多模块点名拒绝 / `--canonical` 是哪份文本且 stdout 必须纯 /
>     退出码归属（§7.8.3 阻断 → 2、读不出的文件 → 7 且两条理由都打、用法错 → 1）/ host 表取
>     `HostSigTable::std_default()`（`src/host.rs` 是占位 ⇒ 校验的是"镜像对 std 表"）/ "首个"裁成首个**失败函数**。
> (4) 本轮**没有**修掉任何实现缺陷（`ifbc::*` 与 `artifact::*` 行为一字未动，只加命令层）；记一条实测事实：
>     `infy ifbc verify runtime/fixtures/ifbc_all_ops.bin` 本侧报 **26** 条阻断而 C 侧对同一镜像不报同一集合
>     （该夹具双侧只比过反汇编）⇒ 这就是 F26 前半的具体体量，别把它当测试写错、也不要去放宽本侧判据。
>
> **仍然有效的接手要点（逐条沿用，不要再审计）**：
> (旧 1) CPython **3.14.6** 在位；`INFY_PYTHON` 覆盖解释器路径（`find_python`）。本机无 3.13 / lua。
> (旧 3) **预期的显式失败，不要去绕**：`RERAISE` 未映射 + `f32` 与无后缀字面量混宽算术被自检拒 ⇒
>     §7.7.1 的推导式样例过不了扫描（**F30**）；`import.attr`/`inst.get`/`inst.set`/`seq.iter`/`seq.next`/
>     `new.set` 六条装载通过而执行 `R-0710`（**F27**）；`new.set` 没有元素个数落点（**F25**）；
>     `call.virt`/`call.embed`/`invoke.dynamic` 本侧判 `R-0705`（**F26**）。
> (旧 5) `cli.rs` 可复用面：`frontend(positional, rest, scope)`、`load_scoped`、`run_module`、
>     `forward_program`、`codegen::Config`（加开关同时给 `Default`）、`codegen::tests::emit_with(src, cfg)`。
> (旧 6) "哪些文件参与构建"只有一个入口 = `pkg::BuildConfig` + `pkg::file_selected`；未知名 `E-0012`
>     在选择之前对每个 discovered 文件做；过滤 `Loaded::files` 后要顺着查 dirhash / build-id / lock。
> (旧 7) **第一次执行 / 装载 / 接线必然现形**：D1(2) 与 D2 各再一次实证 —— `btrack` 30 项单测全绿对
>     "CLI 能不能走到它"没有预测力，`ifbc` 22 项 + C 侧 180 断言全绿也对"`infy ifbc` 这条命令存不存在"
>     没有预测力（§13.4 列了它、§7.8.4 承诺了它、§12.3 把它当黄金文件，而它一直躺在"未实现"臂里）。
>     认法与手法已并进经验库 `infy-unreachable-implementation-branch`（D2 轮又更新了一次）。
> (旧 8) 手法：改 `infy_ifbc.c`/`infy_rt.c`（哪怕只改 `.h`）就复跑四条 C 链；二进制产在 `target/scratch/`
>     并从那里跑；编 C 测试**四个 `.c` 一起给**；跨语言一致性靠逐字节夹具 + 双侧差分文本。
> (旧 9) `infy test` 的 harness 输出在 Windows 上是 CRLF（归一后逐字节比），而 **IFBC 规范化文本是 LF**
>     （按原始字节比）；`.gitattributes` 把 `runtime/fixtures` 钉成 `binary`/`-text`，别删。
> (旧 11) `core.autocrlf=true` 这台机上别用文本模式脚本整篇重写文件；收尾看 `git diff --numstat` 的删除列。
> (旧 12) **D1(2) 轮自己犯的错**：向大文件插入整段时把"锚点行"当成边界 ⇒ 函数体被拼到同一行
> （`fn f() {        let mut …`）、以及同一段测试被插入两次。修法 = 按行号切片 + 二进制写回，
> 改完立刻 `grep -c` 数函数名并跑全量 `cargo test`；已写进经验库 `feedback-edit-insert-deletes-lines`
> （user 域）与 BACKLOG §0 的纪律之外，不新增规则。
> (新) **D2 轮自己犯的错（同一族的两个新形态）**：① 把 Edit 的 `old_string`/`new_string` 内容弄反
> （拿"要插入的新代码"当锚点）⇒ 报 0 occurrences，白跑一次；② 长 `println!` 多行字符串字面量
> 当锚点时把续行 `\` 的数量抄错 ⇒ 同样 0 occurrences。**D2 轮改用"短锚点 + 行号切片"两种手法**：
> 插入大段用 python 按行号 splice（`docs/BACKLOG.md` §2 的 60→54 行就是这么换的），改完立即
> `git diff --numstat` 看删除列并逐条核对被删的行（本轮 cli.rs 9 / status.md 11 / BACKLOG 全部对得上）。
>
> **推送欠账**：只认现算 `git rev-list --count <远端SHA>..HEAD`；远端 SHA 用
> `gh api repos/YuanShenNiuBi1314/infinity-lang/git/refs/heads/toolchain --jq .object.sha` 回查，
> `Everything up-to-date` 不算成功。**cron-20 轮开头第 1 次推送即成功**（`1bc2206..ea76ab9`），`gh api` 回查
> 远端 = 本地 HEAD ⇒ cron-19 欠的 **3** 个提交（`e669834` + `b785421` + `ea76ab9`）已清，
> 本轮的提交推完再现算。
> `github.com:443` 仍是**间歇**不通而不是坏：C4/C5/D4(1)/(2)/(3)/cron-17/D2
> 都第 1 次即成、C3 第 6/7 次、cron-12/cron-16/cron-19 全败 ⇒ 先推一次、失败再试一次即停，连败时首个候选
> `git -c http.version=HTTP/1.1 push origin HEAD:toolchain`（cron-19 两条都试过，都败）。
>
> 未修只登记：D-18、D-19/F7、F8、F9/F10/F11、F12…F15、F16/F17/F18、F19/F20、F21/F22/F23/F24、F25、
> F26（"把 verify 结论也比一遍"那半已做）、F27、F28、**F29**（阶段 [8] 没有通往 IFBC VM 的调用通道 ⇒
> `.inf ifbc` 恒空）、**F30**（§7.7.1 的推导式样例过不了能力扫描，规范样例不能构建）、
> **F31/F32/F33**（D3 轮的 A 轨余项：`#[repr(C)]` struct 跨边界 / §7.6.2 工具链注册与审计 /
> §7.6.3 项 3·5 与 §7.6.5/§7.6.6）；
> `main` 与本地分叉（另一会话推了 `faa34ad` / `05da606`），**合并主干由人决定**。
> 优先级最高的已知地雷：**F1**（§1 唯一的下一个 `[ ]` = `.github/workflows/ci.yml`；只能跑 Windows，且**验收验不到"CI 绿"**，见上面 F1 的 (4)），
> 紧随其后的 **F2**（50 条告警）、**F3**（一次性产物的 `.gitignore`：本轮 E3 就在仓库根落过一个 `tmp_rt.out`，靠手工删）、
> A 轨余项 **F31/F32/F33**，
> **F26 的前半**（"两侧校验等价"仍不许讲）、
> **F12**（移动语义没有运行时入口，`String`/`Vec` 的真实程序写不出来）、**F15**（`fmt!` 被阶段 [4] 挡住，
> §14.2 样例不能 `check`）、**F19**（没有任何 INFY 构造能写 stdout ⇒ `infy run` 的程序输出对现有一切实例
> 恒为 0 字节）、**F21**（`std/test` 在 §10 一条没有 ⇒ §14.7 样例过不了 `check`）、**F29/F30**（B 轨的
> 产物半边与规范样例）、**F5 / F6**、**F7**、**F8**。F9 已在 C2 落地时按"只匹配 `Lit::Int`、
> `ExprKind::Int` 分支只作防御"绕过，死臂本身仍未清。
