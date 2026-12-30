# Infinity Language (INFY) — v2.0 工具链

`infy` 是 [INFY Language Spec v2.0](spec/infinity_lang_spec.md) 的参考实现：**静态类型、编译型**语言的工具链 ——
词法 / 语法 / 宏 / 类型与所有权检查 / C 后端 / 单文件自包含产物 / IFBC 字节码与双轨嵌入 / `infy` CLI。

- 语言版本 `2.0` · 工具链 `2.0.0` · **IFABI-2** · IFBC v1 · std 1.0
- 实现语言 Rust（规范指定的参考实现语言），**零第三方依赖**（`.cargo/config.toml` 里 `offline = true`；编译器是信任边界，供应链模型只适用于用户代码）
- AOT 路径：INFY → C11 → 宿主 `cc` → 单个可执行文件 + 追加的 `.inf` 段（§7.4）
- CI：`.github/workflows/ci.yml` 在每次 push 到 `main`/`toolchain` 时跑 `cargo build --offline --release` +
  `cargo test --offline` + `-Wall -Wextra` 的 C 侧编译自检 + 两份 C harness（rt 与 IFBC 两条链，含 stdout 逐字节比对）+
  tour 的 `check|build|run|test` 与 `--verify-reproducible`。**只有 Windows runner**（阶段 [9] 产 PE + `INFYART2`
  追加段，`std.fs` 走 `CreateFileW` ⇒ 别的平台上跑的不是这套测试测过的形状）。
  **run #2（`38908208089`，push `6efb926`）= 全 12 步 `success`**：远端 `cargo test --offline` **530 passed / 0 failed**、
  `cargo check` 告警 **0**、两份 `.c` 各 0 告警、rt **32335/0**、IFBC 两条链各 **180/180** + `cmp` 过、
  tour 端到端 exit 0 且节点表 = §8.4 金样（8/9/10/11/16/19）。**但同轮做账提交触发的 run #3 红在步 3 的工作树守卫**
  （`.gitattributes` 后匹配优先 ⇒ 全局 `*.infy text eol=lf` 盖掉了语料例外 `-text` ⇒ 故意带 CRLF 的那条用例永久 dirty），
  已修并配回归测试；**修复提交 `c7312eb` 触发的 run `38912466381`（run_number 4）= 步 3-12 逐条 `success`**
  （该步在远端打印 `core.autocrlf = true` ⇒ 守卫是真条件下过的；步 7 远端 `cargo test --offline` = **531 passed / 0 failed**）
  **最新一条远端实录（cron-45-push 回查）**：run #30（`42485394990`，push `4e389f9` = 那笔 docs 做账树）= **success**，
  步 1-12 逐条 `success` ⇒ 步 7 = **619 passed / 0 failed**、步 8 `cargo check --offline --lib` 告警 **0**、步 10 = rt **32387 assertions, 0 failures**、
  步 11 = IFBC 两条链各 **180 asserts, 180 pass, 0 FAIL** 且 `cmp stubs.out real.out` 无差异、步 12 tour 产物 **227713**（宿主镜像 226562 + blob 1087 + 段尾 64；`run` stdout 0 字节 / `test` stdout 42 字节 / `--verify-reproducible` 两份都 227713）
  ⇒ BACKLOG **F1 已勾 `[x]`**，读法是「**认包含交付的那个 commit 触发的 run**」，任何一次 run 变红就重新打开。**读远端日志时记住一条口径**：产物字节与 `build-id`
  是宿主 `cc` 的函数（runner 的 `gcc 15.2.0` 产 227713 字节，本机 MSYS2 `gcc 16.2.0` 产 205951 字节（F57 轮又改 `infy_rt.c`：镜像 +950；F48 轮又改 `infy_rt.c`：镜像 -59；F18 轮曾 +512；F17 轮 +3499 与 blob +349；F8 轮改后 200700，改前 199975）；段 blob 1087 +
  段尾 64 与生成的 C11 12512 字节两侧相同 —— **F6 轮把 tour 按 §9.5 规范化后是 12512**，D-17 裁决前两侧都是 12513），所以 CI 只打印这些数、不门禁它们
- License: MIT

## 快速开始

```
cargo build --release --offline
target/release/infy -V
infy init github.com/me/hello
infy check            # §7.1 阶段 [1]–[5]，可用；exit 0
infy fmt --check      # §9.5，可用；文件不是规范写法时 exit 2（目录参数自 F5 轮起就吃 `examples/tour`；`examples/tour` 本身自 F6 轮起是规范写法 ⇒ 对它跑这条 exit 0）
infy expand --stage macro   # §6.8，可用（与 fmt 一样：positional 目前只吃文件，目录参数会报"找不到 module 根"，BACKLOG F5）
infy build            # 阶段 [1]-[5] + [7] hir + [8] codegen + [9] 链接与 §7.4 段容器：exit 0，产出单文件产物
infy artifact info <产物> [--nodes]   # §7.4：读回 .inf meta 与节点表；非产物 → E-0605 + exit 7
infy run              # §13.4 开发态：[1]-[9] 建到临时目录 + 立即执行，程序的 stdout/stderr 逐字节转发；exit 0（tour），运行时 panic 时 exit 3
infy test             # §5.9：测试构建（`*_test.infy` 与 `tests/…` 只在这里入选）+ 跑生成的 `#[test]` harness；全过 exit 0、有 Err exit 1、panic exit 3（§13.4）
infy doc              # 未实现：notice + exit 1
infy ifbc dump <产物|镜像> [--canonical]   # §7.8.4：反汇编；--canonical = 与 C 侧同一份双侧文本（D2 轮）
infy ifbc verify <产物|镜像> [--all-errors] # §7.8.3 六项装载期校验：默认只报首个（D.10），阻断结论 exit 2；`.inf ifbc` 恒空时明打"0 个 B 轨模块"（F29）
infy conformance --report   # §12.5：逐分类通过率（20 行一行不少，空分类的通过率列是 n/a）。今天 85 条 = Pass 79 / Blocked 6 / Fail 0 ⇒ exit 1（裁定 = 偏差 D-48(a)：0 要求 20 个分类都达到 §12 目标且全通过）
infy conformance --category 7.8-ifbc   # 过滤运行：其余 19 个分类打 `-`/「未运行」，退出码恒不为 0（D-48(d)）
infy conformance --update-golden       # §12.4 要求显式授权；带 --i-know-this-is-breaking 也仍拒绝——本实现的 cases/** 里没有黄金文件可更新（D-48(e)）
```

## 规范覆盖状态（如实记录）

下表只说"实现 + 证据"，**逐条款、逐模块的完整矩阵在 `docs/coverage.md`**（含每条声称对应的命令与数字）。

| 条款 | 内容 | 状态 |
| --- | --- | --- |
| §9.1–§9.3, §9.7 | **211 个诊断码**（规范 210 + F61 `E-0075`）全表（E/W/R/N，含 §9.3 保留不复用的 `E-0701`/`R-0702`） | ✅ 10 项测试断言规范 210 码 + F61 `E-0075` = 211（F65 新增 `E-0181` help 不宣传未实现 API） |
| §9.2 | 诊断渲染的字节级版式（gutter、caret 行、`note`/`help`、建议行） | 🟡 仅 §9.2 那条规范样例逐字节对齐（2 项测试） |
| §9.4 / E.5 | `--diag-json` 结构（`phase` / `origin` / `expand_chain` / `suggestions` / `runtime_ctx`） | 🟡 能输出，无金样测试 |
| §2 | 词法：编码与换行、嵌套注释、`//infy:build` 约束、XID 标识符与保留字、生命周期记法、数值/字符串/原字符串/字节串/`char`/`cord` 的完整文法与转义封闭表、`@embed` 词法不透明区 | ✅ 79 项测试 |
| §3 | EBNF 递归下降（含 §3.6 嵌入、§3.9 宏、§3.11/3.12/3.13 补全），§3.10 消歧，错误恢复 | 🟡 7 项测试 + `examples/tour` 全量解析（A4 轮补 `start(chain = …)` 与嵌套泛型闭合 2 项）；没有"全产生式都落到 AST"的审计 |
| §5 | module/package/file 三层、`MODULE.infy.toml`、§5.3 导入解析次序、`internal` 可见性、§5.7 MVS、§5.8 dirhash、lock 读写、§2.2 约束表达式 | 🟡 **24 项独立单测**（A4 轮补：清单逐段/`E-0506`/`E-0507`/`W-0500`、§5.3 次序、`^` 区间、MVS 最小选择与冲突、dirhash、lock 往返与 `E-0200`；C5 轮补：`//infy:build` 表达式对 `BuildConfig` 求值、§5.9 测试文件只进测试构建、`discover()` 的 §5.1 R1/R2 形状与 `read_dir` 排序）。C5 轮之前的实情：`constraint_matches`/`unknown_constraint_names`/`is_test` **存在但零调用点**，§2.2/§5.9 的文件选择从未生效，`E-0012` 在 CLI 上从不触发 |
| §5.9 / §13.4 `infy test` | 测试构建的文件选择 + `#[test]` harness（入口替换、`()`/`Result` 两种判据、退出码 0/1/3）+ `--bench` 开关 | 🟡 C5 轮落地：`codegen::emit_test_driver` 按 (package, name) 序逐个调用，`Result` 取 `.is_ok`，报告由生成的 C `fputs` 到 stdout；`cli::test_cmd` = 建到临时目录 + 执行 + 逐字节转发（同一 module 上 `infy check` 1 file / `infy test` 2 files 已实测）。**仍 🟡**：`std/test` 在 §10 无任何条目 ⇒ §14.7 的样例（`test::assert_eq`、`Bench`）过不了 `check`，`#[bench]` 有参数即拒（F21）；`--cov` 显式拒（F22）；panic 不逐测试隔离（要动冻结头，见偏差 D-36）；test 产物的 `.inf meta` 入口字段仍写 §7.4 那一档（F23）|
| §4 | 类型全集、字面量范围、无隐式数字转换、运算符语义、`?` 展开、生命周期 elision、§4.12 数字细节、穷尽性、§2.12 const-eval、`env` 封闭字段集、`unsafe` 六禁令 | 🟡 **76 项独立单测**（**F65 轮 +1** = 非常量格式串诊断不再推荐未实现的 `fmt_dynamic`；**F62 轮 +4** = 用户枚举构造器 ADT 定型、载荷类型/范围、数量/具名实参与未知路径；**F61 轮 +4** = 五类模式不匹配、失败绑定恢复、`@` 子模式与枚举具名变体字段；**F56 轮 +4** = const/static 初值全类型检查且先登记前向引用、`Option`/`Result` 构造器载荷期望类型、match 整数字面量按 scrutinee 检查、无后缀 `i64::MIN` 的 §2.8 加宽特例；A4 轮补：内建构造、未声明名、字面量取型与后缀范围、`type_compatible` 逐臂、`E-0120`、`env`/`E-0140`、`goto`/`start`；**F41 轮 +7** = 真实 impl 的 dyn 上转、同名反例、赋值/参数/返回/字段、对象安全与诊断限定词；复核 +2 = 不可分发接收者/`Self` 参数/无接收者反例与 `where Self: Sized` 豁免；**F42 轮 +4** = 四种接收者的字段解析、trait impl、参数/返回类型中的 `Self` 替换与未知字段/自由 `self` 负例）；**F47 轮 +2** = `E-1030` 的 unsafe 外裸指针反例与真实 `StmtKind::Unsafe` 的进入/恢复；§4.7.5 的 `E-1030`/`E-1031` 已有锁点，`E-1032`/`E-1033`/`E-1034` 仍显式未实现；`?` 展开、elision、穷尽性与其余 const-eval 面仍只有 tour 证据 |
| §4.7 | 借用检查 + `static mut` 的 unsafe 边界 | 🟡 **31 项**：`E-1001`/`E-1002`/`E-1004`/`E-1005`/`E-1006` 正反例 + `E-0121` 11 项（D-19）+ **F47 轮 8 项 `E-1031`**（unsafe 外读/写、语句 unsafe 恢复、局部遮蔽、与 `E-0121` 独立、索引读、显式 move、static 初值）。`E-1031` 与 `E-0121` 是两个格子；`E-1032`/`E-1033`/`E-1034` 仍未实现 |
| §5.8 | SHA-256 / base64 / Merkle dirhash 自研实现（NIST 与 RFC 4648 向量） | ✅ 12 + 7 项 |
| §5.2/E.2–E.4 | 无依赖 TOML 子集解析 + 稳定输出（`parse→emit→parse` 幂等） | ✅ 15 项 |
| §6.1–§6.5 / §6.7 | `macro_rules!` 展开与 derive 生成 | ✅ 35 + 59 项（F49 为生成节点分配稳定非零身份；F35 的端到端阻断仍在） |
| §9.5 | 格式化十四条规则 | ✅ **40** 项（F6 轮 +1 = `examples/tour` 的不动点锁点） |
| §10 | `std` 签名表 | 🟡 表有 4 项测试；消费者 `infy doc` 未实现，codegen 只发射 §10 里有 `infy_rt.h` 入口的那部分（**F15 轮起 `fmt` 的构造入口已接** = `fmt!`/`fmt(...)` 发射成 `InfyFmtSpec` 表 + `infy_fmt_run`，见 `docs/coverage.md` 的 P40；`Vec`/`String` 的构造入口仍缺 → 见下，而 §10.11 的 `write_fmt`/`fmt_dynamic` 仍无运行时落点 = **F65 已按验收②记录为偏差 D-75**，`E-0181` 不再推荐 `fmt_dynamic`） |
| §1.3 | 领域中立判据（`NFKCCaseFold` 匹配 `domain_terms` 黑名单） | ✅ 4 项 |
| §8.4 | 节点表编号 | 🟡 7 项（`parser` 编号 1 项 + `sema` 的 `goto` 三条 `E-0301` 越界路径、`start` 链名/锚点、序言不移动编号） |
| §7.4 / §7.3 | 产物容器：宿主可执行文件 + `INFYART2` 段尾 + `.inf meta/rodata 索引/ifbc/sum`；`build-id` | 🟡 C3 轮落地：`src/artifact.rs` 写 + 读，`infy build` 阶段 [9] 产出 200644 字节容器（**本机口径**：产物字节与 `build-id` 是宿主 `cc` 的函数 —— CI 的 runner 是 `gcc 15.2.0`、同一份源码产 221666 字节，而段 blob 1087 + 段尾 64 + 生成的 C11 12513 字节两侧逐字节相同）并 exit 0，`infy artifact info --nodes` 读回自家产物（节点表 6 行 = §8.4 金样），`--verify-reproducible` 两个独立目录字节相同，`build-id` 绑满 §7.3 的九类输入。**仍 🟡**：阶段 [10] 到 F16 轮为止只落了 `.inf sum` ↔ `MODULE.infy.lock` 的逐条比对（`infy artifact verify`，不符 = `E-0560` + exit 7，裁定 = 偏差 **D-59**，实测见 `docs/coverage.md` 的 **P41**），sumdb 记录/inclusion proof（G21）与运行时自校验仍未做（现有一切实例上 tour 无依赖 = 空集）、`.inf ifbc` 恒空（阶段 [6a] 已产出镜像，缺阶段 [8] 的调用通道 = F29）、`ResourceKeys`/`EnvOffsets` 写空集；A 轨 `@c` 静态单元的编译与链接自 D3 轮起已进链接命令（`stage9` 把 `a_track/<name>.c` 与 `-I a_track` 加进去），§7.2 的 LTO 编排与 `infyl` 独立链接器驱动仍无；另裁掉一条规范级缺陷 **D-33**（重复段尾扫描范围会否掉每个真产物），偏差表见 **D-32** |
| §7.8 / 附录 D | IFBC 编码、反汇编、装载期六项校验（`R-0704`…`R-0708`）、UB-019 | 🟡 **D4(1)+D4(2)+D4(3) 已把两侧改成 D-38 裁定的同一份线格式，并且读成同一份文本**：`runtime/fixtures/ifbc_rust_writer.bin` 是 Rust 写入器的逐字节输出，C 侧用生产装载器读回并**执行**其中函数；D4(3) 另加两份规范化文本入口（C 侧 `infy_ifbc_dump_canonical`/`infy_ifbc_verify_canonical`，Rust 侧 `ifbc::dump_canonical`/`ifbc::verify_canonical`）与三份共用夹具 —— **附录 D 全部 opcode 的逐指令反汇编相等**、**校验矩阵 10 条 `(code, func, off)` 逐条相等**（Rust 侧 25 项单测 / C 侧 267 断言，F60 起）。当场抓到 `coro.resume`/`coro.throw` 的 C 侧操作数个数（= 指令流错位）与 D.9 助记符命名，外加本侧 `verify_func` 的重复报告缺陷，全部记入偏差 **D-42**；**D2 轮把这份比对抬到命令行层** = `infy ifbc dump|verify`（§7.8.4/§12.3），命令的 `--canonical` 输出与 C 侧渲染的夹具逐字节 `cmp`，规范未定的四处（输入形态 / `--canonical` 是哪份文本 / 拒绝的退出码 / 一个区里多模块怎么分帧）记偏差 **D-45**。**仍 🟡**：两侧装载期校验结论仍有 D-42 (a)–(e) 五类不可比（F26 未消）、六条间隙指令在 C 侧装载通过而执行显式拒绝（F27 / 偏差 D-41）、`.inf ifbc` 也仍恒空（阶段 [6a] 已产出镜像，缺阶段 [8] 的调用通道 = F29 ⇒ `infy ifbc verify <产物>` 今天只能报"0 个 B 轨模块"） |
| §7.6 A 轨（编译型语言嵌入） | `#[link]` 与 `@c` 成对、`infy_binding.h` 反向生成、`infy_e_<name>_<8hex>` 包装、§7.6.4 跨边界类型封闭表、UB-010 移交判据（`E-0720`/`E-0721`/`E-0722`/`E-0723`） | 🟡 D3 轮把 `src/atrack.rs` 从 1 行占位落成绑定的**唯一真值源**（**27 项**单测）：配对两个方向都报 `E-0720`（`sema` 那半边一直在，`#[link]` 落空这半边此前从不报）、`extern "C"` 之外的 ABI 与 `@cpp`/`@rust`/`@zig` 点名拒绝；包装符号哈希按规范化**签名块**（裁定见偏差 **D-46(a)(b)**）；绑定头 + `a_track/<name>.c` 由编译器写、`cc` 编译并**链接进产物**，最小 `@c` 单元端到端被调通（`coverage.md` P25/P26，程序 stdout = `dec_mark(41) -> 42`）。`E-0723` 此前**全仓库零发点**，现在是 UB-010 的移交判据（只落返回方向，D-46(c)）。**仍 🟡**：§7.6.4 里 ptr+len 展开 / null→`Option` / `Result` 出参 / 回调 ctx / `#[repr(C)]` struct 按值这五类**规范允许但没有发射形态**的行以 `§7.6.4` 指名拒绝而不是发码（D-46(e)），于是 §7.6.1 样例自己的 `-> *mut DecHandle` 过不了（**F31**）；§7.6.2 的工具链注册 / `recipe.toml` / 版本核对未接（**F32**）；§7.6.3 项 3 的非标量 thunk 与项 5 的调试映射、§7.6.1 的 `W-0720` 与链接期 `E-0604` 映射、§7.6.5 反向导出（`E-0724`）、§7.6.6 `isolation = "process"` 全未做（**F33**） |
| §11 | `HostApi` C ABI、三步握手（`R-0903/0904/0905`）、`EnvSnapshot` 固定偏移 | ⬜ `src/host.rs` 是占位文件 —— **未实现**（偏移表本身已由 `src/hir.rs::env_table` 落成并有金样） |
| §12 / §12.5 | 合规套件：用例格式 + 分类表 + 运行器 + `infy conformance --report` 的**逐分类**通过率 + 通过率表落进文档 | 🟡 E1 轮落成 `src/conformance.rs`（分类表逐字抄 §12.1/§12.2/§12.5 的 20 行，合计 1244/256/800/2300 由单测钉住；用例格式 = 一个用例一个目录 `case.toml` + 逐字节源文件，裁定见偏差 **D-47**；运行器走 `cli::check_verdict` = `infy check` 自己那条链，不是第二套前端）+ `conformance/cases/**` 当前 **85 条 / 17 个分类**；**E2 轮把命令行接上** = 逐分类通过率 20 行一行不少、空分类的通过率列打 `n/a`、`Blocked` 进分母不进分子并逐条打 `defect=F34/F35/F36/F37`、退出码裁定 = 偏差 **D-48(a)**（今天 `85 条：Pass 79 / Fail 0 / Blocked 6` ⇒ **exit 1**）；**E3 轮把那份数字落成对外表格** = `docs/coverage.md` §6（20 行 × 11 列 + 三档小计 + 合计 + 缺口三分类），表里每个数字由 `conformance::tests::the_pass_rate_table_in_coverage_md_matches_the_corpus` 逐格对回 `conformance::tally`（副本漂了就红），红线本身由 `no_markdown_doc_claims_the_compatibility_name` + `the_front_facing_docs_restate_the_refusal` 机检。**仍 🟡 而且不能声称合规**：覆盖 **85/2300 ≈ 3.7%**，三个分类结构性缺用例（F38 / F19 / `host.rs` 占位），比较面只有【诊断码 + 退出码】而 §12.3 的黄金文件与 §12.4 的等价性矩阵不进 `cases/**`（`--update-golden` 两分支都拒 = D-48(e)；矩阵四档一档都跑不了 = F12/F19/F29/F31/F32）|
| 运行时 | 检查型算术、drop/defer 序、Vec/String 增长因子、NFC 比较、Map/VecMap/Deque 序、`xxHash64`、`std.fmt` 字节精确、SplitMix64+PCG32、无偏 Fisher–Yates、ResourceLock FIFO、焦点调度与 `focus`/`chain` 半径、§9.2 渲染、产物容器、host 三步握手、`std.fs` | ✅ 对 harness 而言：`gcc -std=c11 -O1 -Wall -Wextra runtime/infy_rt.c runtime/test_rt.c` → **32426 assertions / 0 failures**（F18 轮 32382 → 32387；0 error / 0 warning，链的是生产 `infy_rt.c`；**F12 轮 32340 → 32353、F17 轮 32353 → 32382** = `infy_cleanup_cancel` 的四组）。IFBC 那 267 断言 B2 轮起也链生产 `infy_rt.c`（同为 180/180，输出逐字节相同），且 D4(3) 轮起两侧读**同一份规范化文本**。仍不等于 §12 合规：外部用例已有 85 条而 §12 要求 2300（P28/E1） |

`cargo test --offline --lib` 目前 **738 passed / 0 failed**（**cloud-daily-20261230 轮 726 → 738**：F19 `std.io.write/write_line` stdout 通道、F24 约束 DNF/`W-0003`、F36 单条诊断去重、F39 tab 4 列停止位、F72 第二批 `chain.focus_count` 与 `fmt.fmt` 直调 + `derive`/`fmt`/`pkg`/`parser` 回归锁点；**cloud-daily-20261228 轮 714 → 719**：F69 `.inf sum` 运行时自校验（`codegen` 47→**49**、`cli` 68→**69**）+ F73/F74（`sema` 86→**88**）+ 移位/一元/逻辑/比较/`as` 常量折叠扩展 + Unix 适配 `f18` 链接参数与 C harness 零告警；**cloud-daily-20261227 轮 700 → 714**：F67 §5.5 item 可见性 `sema` 76→**86** + Unix 适配清掉 Linux 26 条平台失败并补 `btrack`/`conformance` 两条锁点 + 整型字面量常量折叠 `codegen` 46→**47** + F71 命令级拒绝锁点 `cli` 67→**68**；**F65 轮 698 → 700**（`codes` 9→**10**、`sema` 75→**76** = 动态格式化缺口显式化）；**F62 轮 693 → 698**（`sema` 67→**75**、`codegen` 45→**46** = 用户枚举构造器全链与联合初始化）；**F61 轮 689 → 693**（`sema` 67→**71** = 五类模式不匹配、失败绑定恢复、`@` 子模式与枚举具名变体字段）；**F60 轮 683 → 689**（`btrack` 37→**40** = 3.13 `RETURN_CONST` 的 `ret.const` lowering、能力表红/绿与显式 Unit 签名拒绝；`ifbc` 22→**25** = 新指令的编码/终止/标量字面量/返回元数契约）；**F59 轮 680 → 683**（`btrack` 34→**37** = builtin/import/exception 外部版本契约与 `E-0713` 装载校验）；**F57 轮 678 → 680**：`codegen` 43 → **45** = 宽度特定移位入口与不支持类型拒绝；**F56 轮 672 → 678**：`sema` 63 → **67**、`codegen` 41 → **43**；**F55 轮 665 → 672**：`sema` 57 → **63** = 显式 return 路径完备性六锁；`codegen` 40 → **41** = 返回路径无结果临时量与类型正确零初始化；**F54 轮 664 → 665**：`parser` 16 → **17** = `resume` 只在宿主语句连携块内合法，chain 顶层为 `E-0300`；**F52 轮 659 → 664**：`sema` 53 → **57** = 字段/签名/impl 类型单次解析、const 前置定点、包边界与 impl Event 注册；`codegen` 39 → **40** = 常量引用复用 package 限定符号；**F50 轮 656 → 659**：`cli` 64 → **67** = 嵌套相对路径在真实目标位置创建、Windows 绝对路径经 TOML 原样往返、缺参/终端路径/std 冲突零新增拒绝；**F49 轮 654 → 656**：`derive` 58 → **59** = 生成节点身份跨文件唯一且确定；`codegen` 38 → **39** = 同坐标不同 generation 的方法按完整 Span 配对各自函数体；**F47 轮 644 → 654**：`borrow` 23 → **31**、`sema` 51 → **53** = `E-1031` 的全局读/写/借用/复杂 place/显式 move/static 初值门禁与真实 `StmtKind::Unsafe` 状态恢复；**F45 轮 640 → 644**：`fmt` 41 → **43**、`cli` 62 → **64** = 非 `.infy`/排除项零诊断跳过、真实 CLI 消费最近 `.infyfmt` 与 `--max-width` 覆盖、`--check` 走 `check_file` 四条锁点（偏差 **D-65**）；**F44 轮 638 → 640**：`cli` 60 → **62** = `fmt_without_w_never_writes_and_w_alone_writes` 与 `fmt_stdout_mode_refuses_multiple_files_without_writing_any` 两条锁点（偏差 **D-64**）；**F43 轮 635 → 638**：`cli` 57 → **60** = 未知开关、按命令白名单、缺值与独立 conformance 解析器三条锁点；**F42 轮 631 → 635**：`sema` 47 → **51**；**F41 复核轮 628 → 631**：`sema` 45 → **47**、`parser` 15 → **16**；**F41 首轮 622 → 628**：`sema` 40 → **45**、`codegen` 37 → **38**；**F40 轮 619 → 622**：`cli` 55 → **57**、`stdlib` 4 → **5**；**F17 轮 613 → 619**：`artifact` 18 → **24**；**上一档 F16 轮 606 → 613**（`cli` 48 → **55** = 阶段 [10] 的 `.inf sum` ↔ `MODULE.infy.lock` 比对有了入口（`infy artifact verify`：双向逐条、不符 = `E-0560` + exit 7、空集明打「0 条依赖，无可校验」、形态不合法走不带码的硬阻断、无 lock 不放行；裁定 = 偏差 **D-59(a)–(g)**，实测见 **P41**）；**上一档 F15 轮 583 → 606**（新模块 `fmtstr` 0 → **10** · `macro_expand` 35 → **40** · `sema` 37 → **40** · `codegen` 34 → **37** · `parser` 14 → **15** · `cli` 47 → **48** = §10.11 的 `fmt!` 三段都有锁点了：阶段 [2] 把无定义的 `fmt!(…)` 改写成 §2.5 的 `fmt(…)` 调用形态、阶段 [4] 在编译期解析格式串（`E-0180`/`E-0181` 由此第一次有发射点）、阶段 [8] 发 `InfyFmtSpec` 表 + `infy_fmt_run` 调用（裁定 = 偏差 **D-58(a)–(h)**，实测见 `docs/coverage.md` 的 **P40**）；**上一档 F14 轮 579 → 583**（其间 `btrack` 31 → **34**（**F58 轮**：3.13 能力表按 CPython 3.13 自己的发布件重建，外加 `cap_opmap::opcode_contract` 这份与表不同源的版本契约，装载期三方向校验报 `E-0713`） ⇒ 576 → 579）：`sema` 35 → **37** · `codegen` 33 → **34** · `borrow` 22 → **23** = 构造器模式的绑定进臂体作用域，裁定 = 偏差 **D-56**；**上一档 F13 轮 570 → 576**：`sema` 29 → **35** = 负字面量取上下文类型 + §2.8 范围检查落到每个"上下文类型已知"的站点（裁定 = 偏差 **D-55**，实测对照见 `docs/coverage.md` 的 **P38** 与 `docs/status.md` 的 F13 一节；`codegen` 33 不变，但 `literals_carry_their_resolved_width` 改认带符号发射形 `INT8_C(-128)` 并加"旧幅度形不许复现"的反向断言）；上一档 **F12/F53 轮 561 → 570**：`codegen` 27 → **33** · `parser` 11 → **14**；再上一档 **F11 轮 555 → 561**：`sema` 24 → **29** · `hir` 21 → **22** = `[T; N]` 的长度"要么按 §2.12 求出来、要么显式 `E-0131`"的六条锁点，两处长度读取口同时去掉 `as u64` 折位，裁定 = 偏差 **D-53**，实测行为见 `docs/coverage.md` 的 **P35** 与 `docs/status.md` 的 F11 一节；**F10/F51 轮 551 → 555**：`cli` 46 → **47** · `fmt` 40 → **41** · `parser` 10 → **11** · `sema` 23 → **24** = 超宽枚举判别式按层报 `E-0042` 的四条锁点，裁定 = 偏差 **D-52**，实测行为见 `docs/coverage.md` 的 **P34** 与 `docs/status.md` 的 F10/F51 一节；**F9 轮 548 → 551**：整数字面量收成单一形状 `ExprKind::Lit(Lit::Int)`，删掉 `ast::ExprKind::Int` 变体连同 14 处判据，并补上 F2 轮欠的 `parser::primary()` 臂顺序锁，见 `docs/status.md` 的 F9 一节。另有 **85 条 §12 外部用例**：79 Pass / 6 Blocked / 0 Fail，`infy conformance --report` 打的正是这一份数字，见下）（`cargo check --offline --lib` 0 error / **0 warnings**（`cargo check --lib` 不编译 `cfg(test)`；test target 仍有 2 条既有 warning（两条 snake_case 测试名））—— F2 轮曾把 50 条一次清零，两处「没接上」因此接上：§9.6 的 `[lints]` 与 wheel 归档的成员偏移，见 `docs/status.md` 的 F2 一节；
D4(1) 轮把 `ifbc` 从 6 项抬到 **19** 项，并删掉 `CodeBuilder` 的一个死字段，告警 −1；D4(2) 轮 +1 = 钉
"Rust 写入器的字节 == 已提交夹具"；D4(3) 轮 +2 = `ifbc` **22** 项，钉"本侧渲染的规范化文本 == C 侧渲染并
提交的那份"；**F60 轮 +3 = `ifbc` 25**，钉 `ret.const` 的编码、标量装载与返回元数；D1(1) 轮 +23 = `btrack` 从 **0** 到 **23**、D1(2) 轮到 **30** 项，钉 §7.7.1 探针、§7.7.2 五个扫描项、§7.7.3 版本锁
与附录 E.3 的表语法/表体 hash —— 它们当场揪出三个把 D1 整条路挡死的缺陷，见 `docs/status.md` 的 D1(1) 一节；
**D2 轮 +8 = `cli` 到 28 项**，钉 `infy ifbc dump|verify` 命令层：`--canonical` 的输出与 **C 侧**渲染的
`.can.txt`/`.ver.txt` 逐字节相同、默认只报首个 vs `--all-errors` 全量、空 `.inf ifbc` 的明打措辞、
容器区的读回与多模块点名拒绝，见 `docs/status.md` 的 D2 一节；
**D3 轮 +37 = 新建 `atrack` 27 项**（§7.6.1/§7.6.3/§7.6.4/UB-010）、`cli` 到 **33** 项（A 轨端到端 +
绑定文件三处符号一致 + `E-0720`/`E-0721`/`E-0723` 各一条）、`codegen` 到 **26** 项（A 轨调用走包装符号、
`void` 转发、无配对块点名拒绝、块状尾表达式的结果临时量作用域）、`parser` 到 **9** 项（§3.6 的 `@c`
语句形态，偏差 D-46(f)），见 `docs/status.md` 的 D3 一节）。
"绿灯"只表示已写测试的模块自洽：A4 轮之后 `sema`(22，F41 复核轮 **47**) 与 `pkg`(24，C5 轮 +5) 已不再是零单测，C2 轮之后 `codegen` 也不再是
（**22** 项 = 19 + C5 轮的 3 项 harness 断言，锁 §4.1/§4.8 布局自检、§4.9/§7.2 检查永不关、§4.11 `?`、§3.12 `match`、
§4.7.4 清理序、§8.4 节点表、§8.2 `goto` 转移控制、§5.3 调用解析、§5.9 测试 harness、§7.3 字节稳定），
C3 轮新建的 `artifact` 直接带 **18** 项（§7.4 容器逐字段读回、七个拒绝理由各一条、§7.3 九类输入逐个绑定、
`INFY_META_OFF_*` 钉回冻结头文本），C4/C5 轮把 `cli` 抬到 **16** 项（`infy run`/`infy test` 的端到端退出码与逐字节转发、
§5.9/§2.2 的文件选择、§5.8 的 dirhash 不随构建范围变、`--cov`/`--arg`/`--feature` 的显式拒绝），仍在进行中或未开始的只剩
`host`、`doc`（`conformance` 于 E1 轮从 1 行占位新建到 11 项 + 83 条外部用例，E3 轮到 **14** 项（+3 = 文档表的逐格回核、
红线的机检、四份面向读者的文档各须重申红线）；`atrack` 于 D3 轮从 1 行占位新建到 **27** 项，并第一次让 `infy build` 真把 C 源编进产物；
`btrack` 于 D1(1) 轮从 0 抬到 **23** 项，但它锁的是**库内**的
探针/扫描/降级路径 —— 阶段 [6a] 至今没有 CLI 调用点；`hir` 于 C1 轮补了 20 项声明层金样，语句/表达式级 IFIR 仍未落 ——
阶段 [8] 是 AST→C 直接发射）。
C 侧另有两份独立 harness，**两份都直接链生产 `runtime/infy_rt.c`**：`runtime/test_rt.c` →
**32426 assertions / 0 failures**（B1 轮收敛，`-Wall -Wextra` 零告警；**F12 轮 32340 → 32353、F17 轮 32353 → 32382、F18 轮 32382 → 32387、F48 轮 32387 → 32398、F57 轮 32398 → 32426**；C3 轮起其中 27 项是把 **Rust 写入器**的
逐字节夹具 `runtime/fixtures/artifact_rust_writer.bin` 交给生产读取器 `infy_art_read_file` = Rust 写 ↔ C 读）；
`runtime/test_ifbc.c` →
**180 asserts, 180 pass, 0 FAIL**（B2 轮真实链接、D4(2) 轮对齐 D-38 的唯一线格式后 82 → 146，D4(3) 轮的
双侧文本夹具再 +21 = **180**，零告警；同一 harness 链 `test_ifbc_stubs.c` 替身也同为 180/180，两份输出逐字节
相同。两份锁点并存：字节夹具 `runtime/fixtures/ifbc_rust_writer.bin` 交给**生产装载器**读回并执行
（Rust 写 ↔ C 读+跑），而 `ifbc_all_ops.bin` / `ifbc_verify_matrix.bin` 的 `.can.txt` / `.ver.txt` 由 **C 侧**
渲染、Rust 侧断言同一份文件（两侧读同一文本，谁漂谁红）。
以上都只说明"已写用例自洽"，**不等于 §12 合规**：外部用例（§12 的 `cases/**`）E1 轮首批 83 条，F47 轮现有 **85 条 / 17 个分类**，对 §12 要求的 2300 是 3.7%；`infy conformance --report` 自 **E2 轮**起把逐分类通过率打到命令行（今天 `Pass 79 / Fail 0 / Blocked 6` ⇒ exit 1），但那份数字的覆盖面就是 85/2300，不是合规声称。

明确未实现（不使用即报错，不做静默降级）：
`src/host.rs`（§11 `HostApi`）、`src/doc.rs`（`infy doc`）——这两个文件仍是 1 行占位（`src/conformance.rs` 的占位状态在 E1 轮结束：§12 分类表 + 用例格式 + 运行器，11 项单测 + `conformance/cases/**` 85 条用例）；
A 轨只落了 `@c` + `cc` + 标量/指针跨边界那一半（§7.6.2 工具链注册、§7.6.5 反向导出、§7.6.6 进程隔离未做，见 **F32/F33**）；
`infy build` 的阶段 [10]：容器里写的依赖 dirhash 清单从 **F16 轮**起**有人拿它比了**（`infy artifact verify` ↔ `MODULE.infy.lock` 的 `dirh`，不符 = `E-0560` + exit 7，裁定 = 偏差 **D-59**）；**仍未做**的是 sumdb 记录/inclusion proof（G21）与运行时自校验（`infy_rt.c` 读到 `off_sum`/`len_sum` 之后没人碰）；
`src/hir.rs` 与 `src/codegen.rs` 不再是占位文件：前者只落**声明层**（类型布局、链节点表、`env` 偏移、符号名），
后者发射 C11 但**没有独立的语句/表达式级 IR**；
`src/codegen.rs` 明确拒绝的构造（逐条指名条款，见偏差 D-26…D-31/D-46/D-55 与 BACKLOG F14/F15/F31；F12 已在
F12 轮从这份名单里出去，见下）：闭包、`dyn`、
`@embed` 的 B 轨半边（F29）、A 轨 §7.6.4 里那五类「规范允许但还没有发射形态」的跨边界类型（ptr+len 展开、
null→`Option`、`Result` 出参、回调 ctx、struct 按值）、`event` 调用、`for`/`defer`/`const_assert`、128 位算术/字面量与位移、
`overflow = "saturate"`、含 NUL 的 `str` 字面量、字节串字面量；
**owned 值的三种移动形式以前也在这条名单里（F12 / D-31），现在不是了** —— `let d = s`、把 owned 值按值
传给形参、`return s`（含 `return P { s }`）都会发射 `infy_cleanup_cancel(&源)`，且目的地仍各答一次清理，
成对关系由 `codegen::tests` 核对 `push` 数 == `pop_run` + `pop_noop` + `cancel` 数的六条锁点钉住；
**但两条"移动"仍被上游拒**（不是 codegen 的事）：跨 A 轨边界的 owned 形参在阶段 [4] 就 `E-0723`
（§7.6.4 的行 3/末条），带析构器的链帧局部由 `emit_chain` 在铺帧前拒；
`infy test --cov`（§12.4 的 `-O0` 节点表插桩没有阶段产出，显式 exit 1，BACKLOG F22）、
`infy test --bench` 依赖的 `std/test`（§14.7 的 `test::Bench`/`b.iter()` 与 `test::assert_eq` 在 §10 的 std
签名表里**一条都没有**，故有参数的 `#[bench]` 一律拒绝并点名本条，BACKLOG F21）、
`std.net` 的 TLS 后端（§10.4）、`infy lsp`（§13.4 标注为可选）、`dyn Trait` 的跨实现 vtable 偏移表（规范缺口 C-7 ②）、
`line_map`/`exception_table` 的规范字节格式（缺口 C-7 ①，本实现自行固定并写入 `runtime/IFBC.md`）。

## 距 §12 的 100% 还差哪些类（E3）

**因此本实现不声称「INFY v2.0 兼容」**：§12.4 把那句话留给 100% 通过 §12 套件（2300 条 = §12.1 的 1244 +
§12.2 的 256 + §12.5 的 800）且 §12.3 的黄金文件与可复现构建全过的实现，而这里是 **85/2300 ≈ 3.7%**。
逐分类通过率本身已经能从命令输出（`infy conformance --report`，E2 轮），完整的 20 行表在
`docs/coverage.md` §6 —— 那张表由 `conformance::tests::the_pass_rate_table_in_coverage_md_matches_the_corpus`
逐格对回 `conformance::tally`，所以文档里的数字不会烂在原地。今天的一份 =

`85 条用例 · Pass 79 · Fail 0 · Blocked 6 · 通过率 92.9% · 规范目标 2300（覆盖 85，缺口 2215）` ⇒ **exit 1**

**先划一条读法上的线：通过率 ≠ 合规率。** 92.9% 说的是"已写的 85 条里过了 79 条"；§12.4 的 100% 说的是
"2300 条全过 + 黄金文件 + 等价性矩阵"。这就是为什么 `0` 退出码被裁成"20 个分类都达到 `required` 且
`Fail=0`、`Blocked=0`"（偏差 D-48(a)），而不是"没有失败"。

缺口分**三类**（外加一类用例格式表达不了的），逐分类点名在 `docs/coverage.md` §6 的"非满分的原因"列：

1. **覆盖缺口 —— 20/20 行都欠用例数，合计 2215 条。** 这一类欠的是**用例**，不是实现：17 个有内容的分类里
   14 行已经是 100.0%（已写的全过），把数量填到 §12 的 `required` 是搬运工作（E1 的 83 条来源就是仓库里
   已有的 **505 项**单测 —— 那是 E1 轮搬运时的实测数，与文件顶部那个本轮总数 561 别混。**但"通过率 100%"不等于该分类合规** —— 它只说明写的那几条过了。
2. **结构性空分类 —— 3 行一条用例都没有，整行都是缺口（196 条）。** 这三行欠的是**实现/文件**，先修好才谈得上写用例：
   `1.3-domain-neutral`（缺口 52）= **F38**（§1.3 的扫描有函数而零 CLI 调用点，且黑名单 `std/domain_terms.txt`
   不在仓库里）；`10.9-std`（缺口 84）= **F19**（四项检查全在执行面，而没有任何 INFY 构造能写 stdout）；
   `11.1-host-protocol`（缺口 60）= `src/host.rs` 是 1 行占位（§11 `HostApi` 未实现）。
   目录和 `CATEGORY.toml` 都留着、缺口逐行打印 —— 删目录让表变好看是 §12.5 要防的谎报。
3. **已知未修的 Blocked —— 6 条用例（defect：F34 ×1、F35 ×2、F36 ×2、F37 ×1）。** 期望写的就是规范的期望，
   不达是因为实现有缺陷；这六条**进分母不进分子**。`defect` 标记的反向机制：实现修好了而标记没删 ⇒ 测试变红，
   所以"把缺陷当通过"这条路也是堵死的。
4. **§12.3 / §12.4 不进 `cases/**` 的那一面（第四类，不在这 92.9% 里）**：黄金文件（`--update-golden` 两个分支
   都拒绝 = D-48(e)；黄金文本由 `runtime/fixtures` 的两侧写入器生成 = D-45(b)，真接还需要 **F29**）、
   §12.4 的等价性矩阵（wheel ≡ 源码、`-O0` ≡ `-O3`、`lto=false` ≡ `fat`、A 轨同进程 ≡ `isolation = "process"`
   ⇒ **一档都跑不了**，因为 **F19/F29/F31/F32** 都还开着（F12 已在 F12 轮关掉，但 §12.4 需要的"同一程序的
   可观察输出"仍缺 stdout 通道与 IFBC 调用通道）、以及比较面本身只有【诊断码多重集 + §13.4 退出码】
   （§9.2 的位置与文本、§9.4 的 `--diag-json` 结构在用例格式之外）。

红线现在是**机检**而不只是约定：`conformance::tests::no_markdown_doc_claims_the_compatibility_name` 扫全仓 `.md`
（`spec/` 那份规范原文除外），任何一行出现那句话而没有否定标记 ⇒ 测试红；
`conformance::tests::the_front_facing_docs_restate_the_refusal` 反过来要求 README / `docs/coverage.md` /
`conformance/README.md` / `docs/status.md` 各自都还写着那句红线（防止"把禁令删掉"被当成"通过了检查"）。
另一句仍然不许讲的话不变：**"两侧装载期校验等价"**（**F26** 前半，不可比清单 = 偏差 **D-42** 的 (a)–(e)）。

## 目录

```
src/            工具链（Rust，零依赖）。测试是各模块内的 `mod tests`，没有顶层 tests/ 目录
runtime/        内嵌运行时与 IFBC 虚拟机（C11）+ ABI 文档
capabilities/   §7.7.2 能力表（IFBC-CAP-<lang>-<minor>.toml）
conformance/    §12 合规用例集：cases/<分类>/<编号>/{case.toml + 源文件}，格式见 conformance/README.md
spec/           INFY Language Spec v2.0 全文
docs/           覆盖矩阵（coverage.md）、构建状态（status.md）、规范偏差、运行日志
examples/       §14 语言导览的可编译样例（F6 轮起也是 §9.5 的格式化不动点，见偏差 D-17）
.github/        CI（workflows/ci.yml：build + test + 两份 C harness + tour 端到端，只在 Windows runner 上）
```

## 规范偏差

实现必须对规范未定处做出选择，全部逐条记录在 `docs/spec-deviations.md`（含 §9.2 示例的两处内部不一致、§9.3 缺少通用语法错误码、`E/W/R/N` 中 14 个码落在 §9.1 区间表之外、附录 E 的伪 TOML `;` 分隔语法等）。

## 许可

MIT
