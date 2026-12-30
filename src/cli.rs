//! §13.4 — the `infy` command line.
//!
//! Exit codes are normative (§13.4): 0 ok · 1 generic failure · 2 diagnostics blocked ·
//! 3 runtime panic · 4 permission/cache · 5 network/dependency · 6 toolchain or link failure ·
//! 7 checksum / reproducibility mismatch.
//!
//! What this build actually does end to end: the front end — stages [1]–[5] of §7.1 — over a whole
//! module, stages [7]–[9] (`hir` lowering + C11 codegen + link + the §7.4 container) behind
//! `infy build`, `infy run` = the same pipeline into a temporary directory plus execution
//! (§13.4), `infy test` = the §5.9 test build plus the generated `#[test]` harness, plus `init`,
//! `fmt`, `expand`, `mod tidy`, `toolchain probe|list` and `artifact info|sections|verify` (the last one compares the container's `.inf sum` with
//! `MODULE.infy.lock` — §5.8 item 2 landed at stage [10], F16).
//! `infy ifbc dump|verify` (§7.8.4) inspects IFBC images — a §7.4 artifact's `.inf ifbc` region or a
//! bare module image — as the human-readable disassembly, the machine-comparable canonical text both
//! sides of the cross-check render, or the §7.8.3 load-time verdicts.
//! `infy doc`/`lib pack` still report that the stage behind them is open work rather than pretending
//! to succeed (see `docs/status.md`). `infy conformance` (E2) runs §12's case corpus through
//! [`check_verdict`] — the same chain `infy check` runs — and prints §12.5's per-category pass rates.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::ast::ParsedFile;
use crate::diag::{Diagnostic, Handler, LintConfig, Phase};
use crate::span::Position;
use crate::span::{FileId, Sources};
use crate::{artifact, atrack, base64, borrow, codegen, conformance, derive, hir, ifbc, lexer, macro_expand, parser, pkg, sema};

/// §13.4: the options that take the next token as their value. A value belongs to its option, never
/// to the positional list — `infy check --target <triple> <mod>` used to read `<triple>` as the
/// module path and answer 「找不到 MODULE.infy.toml」 (§5.1) for a module that exists. Because one
/// parser feeds every command, the mistake was shared by `check`/`build`/`run`/`fmt`/`expand`
/// (BACKLOG F5). `cli::tests` pins this list from both ends: the exact contents, and that every
/// `flag_value`/`opt_value` site in this file names an option it declares here.
///
/// `--arg`/`--feature` are §13.4's `infy run` options with no consumer yet (F19); they are listed
/// because they *do* take a value, which is a parsing fact independent of whether one is honoured.
const VALUE_OPTS: &[&str] = &[
    "--arg",
    "--as",
    "--cc",
    "--derive",
    "--diag-json",
    "--feature",
    "--macro",
    "--max-width",
    "--out",
    "--profile",
    "--py",
    "--runtime",
    "--stage",
    "--target",
    "-o",
];

const FLAG_OPTS: &[&str] = &[
    "-V",
    "--version",
    "-h",
    "--help",
    "-w",
    "--check",
    "--strict",
    "--deadlock",
    "--lenient",
    "-O0",
    "-O1",
    "-O2",
    "-O3",
    "-Oz",
    "--reproducible",
    "--verify-reproducible",
    "--allow-toolchain-drift",
    "--bench",
    "--cov",
    "--cache",
    "--nodes",
    "--canonical",
    "--all-errors",
    "--private",
    "--off",
];

fn allowed_options(cmd: &str) -> &'static [&'static str] {
    match cmd {
        "check" => &["--strict", "--deadlock", "--lenient", "--target", "--diag-json"],
        "build" => &[
            "--target", "--cc", "--diag-json", "--out", "--runtime", "-O0", "-O1", "-O2", "-O3", "-Oz",
            "--profile", "--reproducible", "--verify-reproducible", "--allow-toolchain-drift", "--lenient",
        ],
        "run" => &[
            "--arg", "--feature", "--target", "--cc", "--out", "--runtime", "-O0", "-O1", "-O2", "-O3", "-Oz",
            "--profile", "--reproducible", "--verify-reproducible", "--allow-toolchain-drift", "--lenient",
        ],
        "test" => &[
            "--bench", "--cov", "--target", "--cc", "--out", "--runtime", "-O0", "-O1", "-O2", "-O3", "-Oz",
            "--profile", "--reproducible", "--verify-reproducible", "--allow-toolchain-drift", "--lenient",
        ],
        "fmt" => &["-w", "--check", "--max-width"],
        "expand" => &["--macro", "--derive", "--stage"],
        "artifact" => &["--nodes"],
        "ifbc" => &["--canonical", "--all-errors"],
        "clean" => &["--cache"],
        "doc" => &["-o", "--private"],
        "ingest" => &["--as", "--py"],
        "sumdb" => &["--off"],
        "-V" | "--version" | "version" | "help" | "--help" | "-h" => &["-V", "--version", "-h", "--help"],
        _ => &[],
    }
}

fn validate_options(cmd: &str, rest: &[String]) -> Result<(), String> {
    let allowed = allowed_options(cmd);
    let mut i = 0;
    while i < rest.len() {
        let a = &rest[i];
        if a != "-" && a.starts_with('-') {
            if VALUE_OPTS.contains(&a.as_str()) {
                if rest.get(i + 1).is_none() {
                    return Err(format!("选项 `{a}` 后面缺少值"));
                }
                i += 1;
            } else if !FLAG_OPTS.contains(&a.as_str()) {
                return Err(format!("不认识开关 `{a}`"));
            }
            if !allowed.contains(&a.as_str()) && !matches!(a.as_str(), "-h" | "--help") {
                return Err(format!("`infy {cmd}` 不认识开关 `{a}`"));
            }
        }
        i += 1;
    }
    Ok(())
}

/// `rest` minus the flags and the values they consume: the positional arguments (§13.4's `[mod]`,
/// `[src.infy]`, `<artifact>`). Only the exact token counts as an option that consumes a value —
/// `--target=x` is not recognised anywhere in this CLI, so it must not eat the token after it.
fn split_positional(rest: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        let a = &rest[i];
        if a.starts_with('-') {
            if VALUE_OPTS.contains(&a.as_str()) {
                i += 1;
            }
        } else {
            out.push(a.clone());
        }
        i += 1;
    }
    out
}

/// §13.4's commands this build refuses **by name** instead of pretending (hard constraint (d): a
/// feature that is not implemented must say so). `conformance` left this list in E2; re-adding a
/// command whose stage actually exists is what `cli::tests::conformance_is_no_longer_a_refused_command`
/// forbids, because the refusal arm and a wired command can share an exit code and only the name
/// list separates them.
const NOT_IMPLEMENTED: &[&str] = &["bench", "doc", "lib", "ingest", "lsp", "pack", "unpack", "install", "sumdb", "database"];

/// §13.4 exit codes.
pub mod exit {
    pub const OK: i32 = 0;
    pub const GENERIC: i32 = 1;
    pub const DIAGNOSED: i32 = 2;
    pub const RUNTIME: i32 = 3;
    pub const PERMISSION: i32 = 4;
    pub const NETWORK: i32 = 5;
    pub const TOOLCHAIN: i32 = 6;
    pub const CHECKSUM: i32 = 7;
}

/// `infy run` builds into a fresh temporary directory per invocation (§13.4: 开发态), so two runs
/// inside one process (a test suite, a script) must not share or overwrite one another's image.
static RUN_SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn run(args: &[String]) -> i32 {
    let argv: Vec<String> = args.iter().skip(1).cloned().collect();
    let cmd = argv.first().map(|s| s.as_str()).unwrap_or("--help");
    let rest: Vec<String> = if argv.is_empty() { Vec::new() } else { argv[1..].to_vec() };
    let _ = rest;
    let flag = |name: &str| rest.contains(&name.to_string());
    let opt_value = |name: &str| -> Option<String> {
        rest.iter().position(|a| a == name).and_then(|i| rest.get(i + 1)).cloned()
    };
    let positional: Vec<String> = split_positional(&rest);
    if cmd != "conformance" {
        if let Err(message) = validate_options(cmd, &rest) {
            eprintln!("error: {message}（§13.4；未声明或不属于当前命令的开关不会被静默忽略）");
            return exit::GENERIC;
        }
    }
    match cmd {
        "-V" | "--version" | "version" => {
            println!("{}", crate::VERSION.banner());
            exit::OK
        }
        "init" => init(&positional),
        "check" => check(&positional, &rest, false),
        "build" => check(&positional, &rest, true),
        "fmt" => fmt_cmd(&positional, flag("-w"), flag("--check"), opt_value("--max-width")),
        "expand" => expand_cmd(&positional, opt_value("--macro"), opt_value("--stage"), opt_value("--derive")),
        "mod" => mod_cmd(&positional),
        "toolchain" => toolchain_cmd(&positional),
        "target" => target_cmd(&positional),
        "artifact" => artifact_cmd(&positional, &rest),
        "ifbc" => ifbc_cmd(&positional, &rest),
        "conformance" => conformance_cmd(&rest),
        "clean" => clean_cmd(flag("--cache")),
        "run" => run_cmd(&positional, &rest),
        "test" => test_cmd(&positional, &rest),
        other if NOT_IMPLEMENTED.contains(&other) => {
            eprintln!(
                "notice: `infy {cmd}` is not implemented in this build — stages [7]-[9] are wired \
                 (`infy build`, `infy run`), `infy test` runs the §5.9 `#[test]` harness, \
                 `infy ifbc dump|verify` inspects IFBC images (§7.8.4) and `infy conformance` prints \
                 §12's per-category pass rates (§12.5), but this command still \
                 needs its own stage: `ingest` = the §7.7.4 wheel→`.infib` path (the stage-[6a] \
                 ingest itself is wired and reachable from `infy check`), `bench` = §13.4 has no \
                 such subcommand (it is `infy test --bench`), \
                 `doc`/`lib`/`lsp`/… = see docs/status.md. Commands \
                that do work: check, build, run, test, fmt, expand, init, mod tidy, toolchain, target, \
                 artifact info|verify, ifbc dump|verify, conformance."
            );
            exit::GENERIC
        }
        "--help" | "-h" | "help" => {
            print!("{}", usage());
            exit::OK
        }
        other => {
            eprintln!("error: unknown subcommand `{other}`\n{}", usage());
            exit::GENERIC
        }
    }
}

fn usage() -> String {
    let mut s = String::new();
    s.push_str(&format!("{}\n\nUSAGE:\n  infy <command> [options] [paths…]\n\nCOMMANDS (§13.4):\n", crate::VERSION.banner()));
    for (name, note) in [
        ("init <module-path>", "scaffold a module + MODULE.infy.toml (§5.2)"),
        ("check [--strict] [--diag-json f] [--deadlock]", "stages [1]-[5], emits no code, needs no cc (§9.4)"),
        ("build [--target T] [--cc P] [--reproducible] [--verify-reproducible]", "stages [1]-[9]: codegen, link, §7.4 container"),
        ("run [mod] [--target T] [--cc P]", "stages [1]-[9] into a temporary directory, then executes the artifact (§13.4)"),
        ("test [mod] [--bench] [--target T] [--cc P]", "§5.9 test build (`*_test.infy` + `tests/…` in scope) + run the `#[test]` harness (§13.4)"),
        ("fmt [-w] [--check] [mod|src.infy…]", "official formatting, byte-unique (§9.5)"),
        ("expand [--macro name] [--stage all|macro|derive]", "auditable macro/derive output (§6.8)"),
        ("mod tidy|why|verify|upgrade|vendor", "dependency resolution, MVS (§5.7)"),
        ("toolchain probe|list|add|remove", "A-track compilers + B-track bytecode toolchains (§7.6.2)"),
        ("target list|add <triple>", "target triples (§7.2)"),
        ("artifact info|sections|verify <file> [<lock>] [--nodes]", ".inf meta and segment layout (§7.4); verify compares `.inf sum` with `MODULE.infy.lock` (§5.8)"),
        ("ifbc dump|verify <file> [--canonical] [--all-errors]", "IFBC image / `.inf ifbc` inspection: disassembly + §7.8.3 load-time checks (§7.8.4/§12.3)"),
        ("conformance [cases/] [--category X] [--report]", "§12 suite: run every case through `infy check`'s own chain and print per-category pass rates (§12.5); `--update-golden` is refused (§12.4, D-48(e))"),
        ("lib pack|verify|dump|diff", ".infib containers (§13.2) — not implemented yet"),
        ("bench / doc / ingest / sumdb / lsp", "not implemented yet (`--cov` is refused outright: no instrumentation stage)"),
        ("clean [--cache]", "remove build output (§5.10)"),
        ("-V, --version", "language, tool, IFABI and IFBC versions"),
    ] {
        s.push_str(&format!("  {name:56} {note}\n"));
    }
    s.push_str("\nEXIT CODES: 0 ok · 1 generic · 2 diagnostics blocked · 3 runtime panic · 4 permission/cache · 5 network · 6 toolchain/link · 7 checksum/reproducibility\n");
    s
}

// ---------------------------------------------------------------- module loading

/// A loaded module: manifest, packages, and every `.infy` file parsed.
pub struct Loaded {
    pub root: PathBuf,
    pub manifest: pkg::Manifest,
    pub sources: Sources,
    pub files: BTreeMap<FileId, ParsedFile>,
    /// file → package path
    pub file_pkg: BTreeMap<FileId, String>,
    /// §5.9: the build configuration this module was loaded for (the test build sees more files).
    pub scope: Scope,
    /// §7.1 [6a]: the IFBC images stage [6a] ingested for this build, one per B-track embed unit.
    pub embed_images: Vec<crate::btrack::IngestedImage>,
    pub handler: Handler,
}

/// §9.6: `[lints]` may adjust only `W-`/`N-` (plus the `E-0063` exception the spec names). An entry
/// that tries to downgrade `E-`/`R-` is not dropped silently — `LintConfig::set` hands back the
/// reason, which [`lint_config`] collects into `rejected` for the caller to emit as `E-0093`.
fn lint_config(base: LintConfig, manifest: &pkg::Manifest) -> LintConfig {
    let mut lint = LintConfig {
        strict: matches!(manifest.profile.diagnostic_level, crate::pkg::DiagLevel::Strict),
        ..base
    };
    for (code, level) in &manifest.lints {
        if let Some(msg) = lint.set(code, level) {
            lint.rejected.push(msg);
        }
    }
    lint
}

/// Walk up from `path` looking for `MODULE.infy.toml` (§5.1: a module is the directory tree that
/// has one).
pub fn find_module_root(path: Option<&str>) -> Option<PathBuf> {
    let start = match path {
        Some(p) => PathBuf::from(p),
        None => std::env::current_dir().ok()?,
    };
    let mut cur = if start.is_file() { start.parent()?.to_path_buf() } else { start };
    loop {
        if cur.join(pkg::MANIFEST_NAME).is_file() {
            return Some(cur);
        }
        if !cur.pop() {
            return None;
        }
    }
}

/// §5.9 + §13.4: which build a command is asking for. Only `infy test` sets `test`; that one flag
/// decides both file selection (`*_test.infy` and `tests/…` are out of the ordinary build) and
/// what the generated `main` does (run the `#[test]` harness instead of the §7.4 entry).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    /// §5.9: the test build.
    pub test: bool,
    /// §13.4's `infy test --bench`: run `#[bench]` functions too.
    pub bench: bool,
}

/// §2.2: the parts a build constraint tests against a target triple (`arch-vendor-os[-abi]`).
/// `darwin` is reported as `macos` because `macos` is the name §2.2's closed set uses.
fn triple_parts(triple: &str) -> (String, String, String) {
    let segs: Vec<&str> = triple.split('-').collect();
    let arch = segs.first().copied().unwrap_or("").to_string();
    let os = match segs.get(2).copied().unwrap_or("") {
        "darwin" => "macos".to_string(),
        s => s.to_string(),
    };
    (arch, os, segs.get(3).copied().unwrap_or("").to_string())
}

/// Read, lex and parse every `.infy` file of a module: stages [1] and the package layer of [3].
pub fn load(root: &Path, handler: &mut Handler) -> Option<Loaded> {
    load_scoped(root, handler, &Scope::default(), &host_triple())
}

/// [`load`] for one build configuration: §5.9's test scope plus §2.2's constraint evaluation, so
/// `infy test` sees `*_test.infy` / `tests/…` and `infy check|build|run` do not.
pub fn load_scoped(root: &Path, handler: &mut Handler, scope: &Scope, triple: &str) -> Option<Loaded> {
    let text = std::fs::read_to_string(root.join(pkg::MANIFEST_NAME)).ok()?;
    let manifest = pkg::parse_manifest(&text, pkg::MANIFEST_NAME, handler)?;
    let graph = pkg::discover(root, &manifest, handler);
    let (arch, os, abi) = triple_parts(triple);
    let features = manifest.feature_names();
    let cfg = pkg::BuildConfig {
        os: &os,
        arch: &arch,
        abi: &abi,
        features: &features,
        a_track: manifest.declares_a_track(),
        b_track: !manifest.b_track.is_empty(),
        profile: profile_name(&manifest.profile),
        test: scope.test,
    };
    let mut sources = Sources::default();
    let mut files: BTreeMap<FileId, ParsedFile> = BTreeMap::new();
    let mut file_pkg: BTreeMap<FileId, String> = BTreeMap::new();
    // §2.2: a name outside the closed set plus `[features]` is `E-0012`, checked for **every**
    // discovered file — including the ones this configuration excludes, or a typo in a constraint
    // would silently drop the file instead of diagnosing. (`lexer::lex_file_with_features` can also
    // report it, but only for files that reach the lexer, and twice is worse than once.)
    for package in &graph.packages {
        for f in &package.files {
            if let Some(text) = &f.constraint {
                let unknown = pkg::unknown_constraint_names(text, &features);
                for name in &unknown {
                    handler.emit(
                        Diagnostic::new("E-0012", Phase::Lex, 0, Position { line: 1, column: 1 })
                            .titled(format!("{}: 未知构建约束名 `{name}`", f.display))
                            .note("§2.2 的封闭集之外，只有 module 清单 `[features]` 里声明的名字可用")
                            .help("改用封闭集里的名字，或在 `MODULE.infy.toml` 的 `[features]` 声明它"),
                    );
                }
                // §2.2 `W-0003`: independently of the host triple, a constraint that no
                // configuration satisfies (`linux && windows`, `!x && x`, `ignore`, …) silently
                // drops the file in every build, so report it while every condition parses and
                // names are known (unknown names already have E-0012).
                if unknown.is_empty() {
                    if let Ok(false) = pkg::constraint_satisfiable(text, &features) {
                        handler.emit(
                            Diagnostic::new("W-0003", Phase::Lex, 0, Position { line: 1, column: 1 })
                                .titled(format!("{}: 构建约束恒 false（文件必然被排除）", f.display))
                                .note(format!("//infy:build {text} 在 §2.2 的任意配置下都不可满足"))
                                .help("删除该约束或改为其取值在 §2.2 封闭集内可满足的条件"),
                        );
                    }
                }
            }
        }
    }
    for package in &graph.packages {
        for f in &package.files {
            match pkg::file_selected(f, package, &cfg) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(m) => {
                    // §2.2 names no code for a constraint expression that does not parse; it is
                    // reported with the other constraint errors (docs/spec-deviations.md D-37) and
                    // the file is *not* silently included.
                    handler.emit(
                        Diagnostic::new("E-0012", Phase::Lex, 0, Position { line: 1, column: 1 })
                            .titled(format!("{}: 构建约束表达式无法解析", f.display))
                            .note(format!("{m}（§2.2 的表达式文法：{}`）", "//infy:build <约束>"))
                            .help("ident / `!` / 括号 / `&&`|`,` / `||`；约束名限 §2.2 封闭集加 `[features]`"),
                    );
                    continue;
                }
            }
            let body = match std::fs::read_to_string(&f.abs) {
                Ok(b) => b,
                Err(e) => {
                    handler.emit(Diagnostic::new("E-0570", Phase::Lex, 0, Position { line: 1, column: 1 }).titled(format!("无法读取 {}: {e}", f.display)));
                    continue;
                }
            };
            let id = sources.add(f.display.clone(), body);
            let lexed = lexer::lex_file(&sources, id, handler);
            let pf = parser::parse(&sources, id, &lexed, handler);
            file_pkg.insert(id, package.import_path(&manifest.module_path));
            files.insert(id, pf);
        }
    }
    let lint = lint_config(handler.lint.clone(), &manifest);
    for msg in &lint.rejected {
        handler.emit(
            Diagnostic::new("E-0093", Phase::Lex, 0, Position { line: 1, column: 1 }).note(msg.clone()),
        );
    }
    handler.lint = lint;
    Some(Loaded { root: root.to_path_buf(), manifest, sources, files, file_pkg, scope: *scope, embed_images: Vec::new(), handler: std::mem::take(handler) })
}

/// Run stages [2]–[5] over an already-loaded module and return it with diagnostics filled in.
pub fn analyse(l: &mut Loaded) -> sema::Program {
    // [2] macro expansion + derive, then attribute validation (§6.5/§6.6/§6.7)
    let mut opts = macro_expand::ExpandOptions::default();
    opts.stage = macro_expand::Stage::All;
    macro_expand::expand_all(&mut l.files, &l.sources, &mut l.handler, &opts);
    derive::expand_derives(&mut l.files, &mut l.handler);
    derive::validate_attrs(&l.files, &l.sources, &mut l.handler);

    // [3] import resolution and visibility (§5.3/§5.5)
    for (id, pf) in &l.files {
        let importer_rel = l.file_pkg.get(id).map(|p| p.strip_prefix(&format!("{}/", l.manifest.module_path)).unwrap_or(p).to_string()).unwrap_or_default();
        for import in &pf.imports {
            match pkg::classify_import(&import.path, &l.manifest) {
                pkg::ImportSource::Undeclared => {
                    let pos = l.sources.line_col(import.path_span).0;
                    l.handler.emit(
                        Diagnostic::new("E-0201", Phase::Name, *id, pos)
                            .titled(format!("导入未声明的 module：`{}`", import.path))
                            .region(*id, pos.line, pos.column, pos.column + 1, "清单 [dependencies] 中没有它")
                            .help("运行 `infy mod tidy` 补全（§5.3 第 5 步）"),
                    );
                }
                pkg::ImportSource::Dependency | pkg::ImportSource::Local => {
                    // `internal` may only be imported by its parent subtree (§5.5)
                    let target_rel = import.path.strip_prefix(&format!("{}/", l.manifest.module_path)).unwrap_or(&import.path).to_string();
                    if target_rel.split('/').any(|s| s == "internal") && !internal_visible(&target_rel, &importer_rel) {
                        let pos = l.sources.line_col(import.path_span).0;
                        l.handler.emit(
                            Diagnostic::new("E-0508", Phase::Name, *id, pos)
                                .titled("越界访问 internal".to_string())
                                .region(*id, pos.line, pos.column, pos.column + 1, &format!("`{target_rel}` 只对上级子树可见"))
                                .help("提升为公开 API，或移入同子树（§5.5）"),
                        );
                    }
                }
                pkg::ImportSource::Std => {
                    // F40 (§5.3 step 2 + §10): the import binds a §10 package, so a path naming
                    // anything outside §10.1–§10.14's closed list is a declared target that cannot
                    // be obtained — §5.3 step 6's `E-0202`. The binding itself is built in
                    // `sema::Checker::collect`; members resolve in stage [4].
                    let pkg_name = import.path.strip_prefix("std/").unwrap_or("");
                    if !pkg_name.is_empty() && !crate::stdlib::is_package(pkg_name) {
                        let pos = l.sources.line_col(import.path_span).0;
                        l.handler.emit(
                            Diagnostic::new("E-0202", Phase::Name, *id, pos)
                                .titled(format!("§10 没有 `std.{pkg_name}` 这个包"))
                                .region(*id, pos.line, pos.column, pos.column + 1, "§10.1–§10.14 的 std 面是封闭列表")
                                .help("改用 §10 列出的包（§5.3 第 2 步与第 6 步）"),
                        );
                    }
                }
            }
        }
    }

    // §5.4: package cycles are refused, never lazily initialised around
    check_import_cycles(l);

    // [4] type check, [5] borrow check (§4.2: type checking must run first)
    let a_track = l.manifest.declares_a_track();
    let b_tracks: Vec<(String, String)> = l.manifest.b_track.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let link_units = collect_link_units(&l.files);
    let tuple: Vec<(FileId, String, ParsedFile)> = l.files.iter().map(|(f, pf)| (*f, l.file_pkg.get(f).cloned().unwrap_or_default(), pf.clone())).collect();
    let prog = sema::check_files(&l.sources, &mut l.handler, &l.manifest.module_path, &tuple, a_track, b_tracks, link_units);
    borrow::check(&l.files, &l.file_pkg, &l.sources, &mut l.handler, &prog);

    // §7.6.1 pairing, the other direction: `sema` reports "@c 找不到配对的签名块" (it holds the
    // source block's own span), and this reports "#[link] 落空 / ABI 不受支持 / 前缀未注册". Both
    // halves read `atrack::pair`, so "what counts as a pair" exists in exactly one place.
    let blocks = atrack::signature_blocks(&l.files);
    let sources = atrack::atrack_sources(&l.files);
    let pairing = atrack::pair(&blocks, &sources);
    if !pairing.1.is_empty() {
        emit_atrack_gaps(l, &pairing.1);
    }

    // §7.4 entry rules: #![entry_chain] > fn main > first chain of the main package
    resolve_entry(l, &prog);
    prog
}

/// Render an `atrack::Gap` as a diagnostic. Stage [4] has its own emitter inside `sema`; the CLI
/// needs one because pairing is a whole-module question (the signature block and the `@c` source
/// may live in different files, so no per-item checker owns the verdict).
fn emit_atrack_gaps(l: &mut Loaded, gaps: &[atrack::Gap]) {
    for g in gaps {
        let p = l.sources.line_col(g.span).0;
        let mut d = Diagnostic::new(g.code, Phase::Name, g.span.file, p)
            .titled(g.title.clone())
            .region(
                g.span.file,
                p.line,
                p.column,
                p.column + (g.span.end - g.span.start).max(1),
                g.label.clone(),
            );
        if let Some(n) = &g.note {
            d = d.note(n.clone());
        }
        if let Some(h) = &g.help {
            d = d.help(h.clone());
        }
        l.handler.emit(d);
    }
}

fn internal_visible(target_rel: &str, importer_rel: &str) -> bool {
    let segs: Vec<&str> = target_rel.split('/').collect();
    let idx = match segs.iter().rposition(|s| *s == "internal") {
        Some(i) => i,
        None => return true,
    };
    let owner = if idx == 0 { String::new() } else { segs[..idx].join("/") };
    importer_rel == owner || importer_rel.starts_with(&format!("{owner}/"))
}

fn collect_link_units(files: &BTreeMap<FileId, ParsedFile>) -> Vec<String> {
    let mut out = Vec::new();
    for pf in files.values() {
        for it in &pf.items {
            if let Some(a) = it.attr("link") {
                if let Some(n) = a.str_arg("name") {
                    out.push(n);
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// §5.4: package-level cycle → `E-0502`, module-level cycle → `E-0503`.
fn check_import_cycles(l: &mut Loaded) {
    let mut edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, pf) in &l.files {
        let from = l.file_pkg.get(id).cloned().unwrap_or_default();
        for import in &pf.imports {
            if matches!(pkg::classify_import(&import.path, &l.manifest), pkg::ImportSource::Local) {
                edges.entry(from.clone()).or_default().push(import.path.clone());
            }
        }
    }
    let mut seen: BTreeMap<String, u8> = BTreeMap::new(); // 0 visiting, 1 done
    for start in edges.keys().cloned().collect::<Vec<_>>() {
        let mut stack: Vec<String> = vec![start];
        let mut path: Vec<String> = Vec::new();
        let mut visited: BTreeMap<String, usize> = BTreeMap::new();
        while let Some(node) = stack.pop() {
            if let Some(at) = visited.get(&node) {
                let _ = at;
                continue;
            }
            visited.insert(node.clone(), path.len());
            path.push(node.clone());
            if seen.get(&node) == Some(&1) {
                path.pop();
                continue;
            }
            for next in edges.get(&node).cloned().unwrap_or_default() {
                if let Some(i) = visited.get(&next) {
                    let cycle = path[*i..].iter().cloned().chain(std::iter::once(next.clone())).collect::<Vec<_>>();
                    let (id, span_file) = l.file_pkg.iter().find(|(_, p)| *p == &node).map(|(f, _)| (*f, node.clone())).unwrap_or((0, node.clone()));
                    l.handler.emit(
                        Diagnostic::new("E-0502", Phase::Name, id, Position { line: 1, column: 1 })
                            .titled("循环包依赖".to_string())
                            .note(format!("完整环路径：{}", cycle.join(" → ")))
                            .help("提取第三个包，或反转依赖（§5.4：没有惰性初始化绕过循环的降级）"),
                    );
                    let _ = span_file;
                    return;
                }
                stack.push(next);
            }
        }
        for k in visited.keys() {
            seen.insert(k.clone(), 1);
        }
    }
}

/// §7.4: exactly one entry, with a fixed precedence.
fn resolve_entry(l: &mut Loaded, prog: &sema::Program) {
    let declared: Vec<String> = l.files.iter().filter(|(_, pf)| pf.file_attr("entry_chain").is_some()).map(|(_, pf)| pf.file_attr("entry_chain").and_then(|a| a.positional.first()).and_then(|v| match v { crate::ast::AttrValue::Str(s) => Some(s.clone()), _ => None }).unwrap_or_default()).collect();
    let declared: Vec<String> = declared.into_iter().filter(|s| !s.is_empty()).collect();
    if declared.len() > 1 {
        l.handler.emit(
            Diagnostic::new("E-0601", Phase::Link, *l.files.keys().next().unwrap_or(&0), Position { line: 1, column: 1 })
                .titled("入口声明冲突".to_string())
                .note(format!("多个 #![entry_chain]：{}", declared.join(", ")))
                .help("只留一个，或拆成多个 [[bin]]（§7.4）"),
        );
        return;
    }
    if let Some(name) = declared.first() {
        if prog.lookup_chain(name).is_none() {
            l.handler.emit(
                Diagnostic::new("E-0800", Phase::Link, *l.files.keys().next().unwrap_or(&0), Position { line: 1, column: 1 })
                    .titled(format!("入口链不存在：`{name}`"))
                    .help("先声明该链，或修正 #![entry_chain]（§8.2）"),
            );
        }
        return;
    }
    if prog.entry.is_none() {
        // §5.9: the test build's entry is the generated `#[test]` harness, not a chain or `fn
        // main`, so "the artifact has no entry" is not a diagnosis here — `infy test` on a module
        // with no `#[test]` function runs zero tests and exits 0 (§13.4: 0 = success).
        if l.scope.test {
            return;
        }
        let has_main = prog.fns.iter().any(|f| f.name == "main" && f.self_ty.is_none());
        if !has_main && prog.chains.is_empty() {
            l.handler.emit(
                Diagnostic::new("E-0600", Phase::Link, *l.files.keys().next().unwrap_or(&0), Position { line: 1, column: 1 })
                    .titled("产物无入口".to_string())
                    .note("既没有 #![entry_chain]，也没有 fn main，也没有任何链".to_string())
                    .help("声明 #![entry_chain = \"…\"]（§7.4 入口规则）"),
            );
        }
    }
}

// ---------------------------------------------------------------- commands

fn init(positional: &[String]) -> i32 {
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(e) => {
            eprintln!("error: 无法读取当前目录：{e}");
            return exit::PERMISSION;
        }
    };
    init_at(positional, &cwd)
}

fn init_at(positional: &[String], cwd: &Path) -> i32 {
    let path = match positional.first() {
        Some(p) => p.clone(),
        None => {
            eprintln!("error: infy init <module-path>（§13.4）");
            return exit::GENERIC;
        }
    };
    if path.starts_with("std") || path == "std" {
        eprintln!("error[E-0507]: module path 与 std 冲突：`{path}`\n  = help: 改用自有域名前缀（§5.3）");
        return exit::DIAGNOSED;
    }
    let requested = PathBuf::from(&path);
    let last = match requested.file_name().and_then(|s| s.to_str()) {
        Some(last) if !last.is_empty() => last.to_string(),
        _ => {
            eprintln!("error: module path 必须以目录名结尾：`{path}`");
            return exit::GENERIC;
        }
    };
    let dir = if requested.is_absolute() { requested } else { cwd.join(requested) };
    if dir.join(pkg::MANIFEST_NAME).exists() {
        eprintln!("error: {} 已存在", dir.join(pkg::MANIFEST_NAME).display());
        return exit::PERMISSION;
    }
    if let Err(e) = std::fs::create_dir_all(dir.join("cmd").join(&last)) {
        eprintln!("error: 无法创建目录：{e}");
        return exit::PERMISSION;
    }
    let mut encoded_path = String::new();
    crate::toml::emit_basic_string(&path, &mut encoded_path);
    let manifest = format!(
        "[module]\npath    = {encoded_path}\nversion = \"0.0.0-dev\"\ninfy    = \"{}\"\n\n[dependencies]\n\"std\" = \"{}\"\n\n[profile]\noverflow         = \"panic\"\ndiagnostic_level = \"strict\"\nopt_level        = 2\nstack_bytes      = 8388608\nreproducible     = true\n\n[[bin]]\nname = \"{last}\"\npath = \"cmd/{last}\"\n",
        crate::VERSION.lang, crate::VERSION.std_version
    );
    // §5.1 R3: directory names that can appear in an import path
    let main = format!("#![entry_chain = \"Main\"]\n\npackage {last}\n\nchain Main {{\n  step();\n}}\n\nfn step() {{\n}}\n");
    let writes = [
        (dir.join(pkg::MANIFEST_NAME), manifest),
        (dir.join("cmd").join(&last).join("main.infy"), main),
    ];
    for (p, text) in writes {
        if let Err(e) = std::fs::write(&p, text) {
            eprintln!("error: 无法写入 {}: {e}", p.display());
            return exit::PERMISSION;
        }
    }
    println!("created {} (module path {path})", dir.display());
    println!("next: infy check · infy build · infy run");
    exit::OK
}

/// Stages [1]-[5] (§7.1) plus the §9.2 report: shared by `infy check`, `infy build`, `infy run`
/// and `infy test` so all four agree on what a module is and on the exit code the diagnostics
/// give. `Err(code)` is the exit code the caller must return without proceeding.
fn frontend(positional: &[String], rest: &[String], scope: &Scope) -> Result<(Loaded, sema::Program, String, i32), i32> {
    let root = match pkg_root(positional) {
        Some(r) => r,
        None => {
            eprintln!("error: 找不到 {}——先 infy init <module-path>，或在 module 目录内运行（§5.1）", pkg::MANIFEST_NAME);
            return Err(exit::GENERIC);
        }
    };
    let mut handler = Handler::default();
    if rest.contains(&"--deadlock".to_string()) {
        handler.lint.deadlock_analysis = true;
    }
    let triple = flag_value(rest, "--target").unwrap_or_else(host_triple);
    let mut l = match load_scoped(&root, &mut handler, scope, &triple) {
        Some(l) => l,
        None => {
            let text = handler.render(&handler_empty_sources(&root));
            eprint!("{text}");
            return Err(exit::DIAGNOSED);
        }
    };
    if rest.contains(&"--lenient".to_string()) {
        l.handler.lint.strict = false;
    }
    let prog = analyse(&mut l);
    // §7.1's stage note puts [6a] inside `infy check` as well ("[6a] 在 `infy check` 下需要源语言
    // 工具链在场才能做能力扫描"), but §7.1 also aborts every later stage on a blocking diagnostic,
    // so the ingest only runs when [1]-[5] came back clean.
    if l.handler.exit_code() == exit::OK {
        ingest_b_track(&mut l, &prog);
    }
    let rendered = l.handler.render(&l.sources);
    eprint!("{rendered}");
    if let Some(out) = flag_value(rest, "--diag-json") {
        let json = l.handler.render_json(&l.sources, &crate::VERSION);
        if let Err(e) = std::fs::write(&out, json) {
            eprintln!("error: 无法写 {out}: {e}");
            return Err(exit::PERMISSION);
        }
    }
    let summary = l.handler.summary();
    let code = l.handler.exit_code();
    Ok((l, prog, summary, code))
}

/// §12: the front-end verdict for one module directory, in process — the diagnostic **codes** and
/// the exit code `infy check` would give, without rendering to a stream.
pub struct Verdict {
    /// Visible diagnostics in `Handler::sorted` order (suppressed-by-`[lints]` ones excluded, so a
    /// case that `[lints]`-allows a code is not credited with reporting it).
    pub codes: Vec<String>,
    pub exit: i32,
    pub rendered: String,
}

/// [`Verdict`] for `root` under build configuration `scope`. `None` only when there is no module to
/// load at all (no `MODULE.infy.toml`); a manifest that *fails to parse* still yields a verdict,
/// because those diagnostics are what such a case is about.
///
/// This deliberately calls the same functions `frontend()` calls rather than a re-implementation: a
/// corpus run against a second pipeline would stay green while `infy check` itself is broken.
pub fn check_verdict(root: &Path, scope: &Scope) -> Option<Verdict> {
    if !root.join(pkg::MANIFEST_NAME).is_file() {
        return None;
    }
    let mut handler = Handler::default();
    let mut l = match load_scoped(root, &mut handler, scope, &host_triple()) {
        Some(l) => l,
        None => {
            let codes = handler.visible().iter().map(|d| d.code.clone()).collect();
            return Some(Verdict {
                codes,
                exit: handler.exit_code(),
                rendered: handler.render(&handler_empty_sources(root)),
            });
        }
    };
    let prog = analyse(&mut l);
    // §7.1 puts [6a] inside `check`, and §7.1 also aborts later stages on a blocking diagnostic —
    // same rule as `frontend()`, so a B-track case's `E-0711`/`E-0712`/`E-0713` arrive exactly the
    // way a user sees them.
    if l.handler.exit_code() == exit::OK {
        ingest_b_track(&mut l, &prog);
    }
    Some(Verdict {
        codes: l.handler.visible().iter().map(|d| d.code.clone()).collect(),
        exit: l.handler.exit_code(),
        rendered: l.handler.render(&l.sources),
    })
}

/// §7.1 stage **[6a]**: every B-track embed unit in this build, as the **INFY side** declares it
/// (§7.7.1 rule 1 — the parameter table is built from the types the item's arguments were inferred
/// to, never from the code object). The refusals that belong to the front end rather than to the
/// ingest are reported here and nowhere else:
///
/// * a B-track prefix this build cannot lower (`@lua`: §7.7.1's ingest table names `luac`, the
///   probe only drives CPython) — `E-0712` naming the prefix, so the unit cannot be forgotten;
/// * a bound argument sema recorded no type for, or a type with no row in §2 of
///   `runtime/IFBC.md` (`u128`/`i128`, `auto`, an unresolved name) — `E-0712` naming the concrete
///   item, never a boxed guess (P3: 红着退出，不留到运行时).
///
/// §3.6 allows an embed block in two positions (the whole body, or a statement expression); both
/// are collected from every nesting of blocks. A-track `@c` is D3 and process-only prefixes are
/// §7.7.5 — neither is a B-track ingest unit, so neither appears here.
fn embed_sites(
    files: &BTreeMap<FileId, ParsedFile>,
    sources: &Sources,
    prog: &sema::Program,
    handler: &mut Handler,
) -> Vec<crate::btrack::EmbedSite> {
    let mut out = Vec::new();
    for (file, pf) in files {
        for item in &pf.items {
            sites_of_item(sources, prog, handler, *file, item, &mut out);
        }
    }
    out
}

fn sites_of_item(
    sources: &Sources,
    prog: &sema::Program,
    handler: &mut Handler,
    file: FileId,
    item: &crate::ast::Item,
    out: &mut Vec<crate::btrack::EmbedSite>,
) {
    use crate::ast::ItemKind;
    const META: &[&str] = &["name", "timeout_ms", "isolation"];
    let (sig, body) = match &item.kind {
        ItemKind::Fn { sig, body } | ItemKind::Event { sig, body } => (sig, body),
        ItemKind::Impl { items, .. } | ItemKind::Trait { items, .. } => {
            for inner in items {
                sites_of_item(sources, prog, handler, file, inner, out);
            }
            return;
        }
        ItemKind::ExternBlock { decls, .. } => {
            for inner in decls {
                sites_of_item(sources, prog, handler, file, inner, out);
            }
            return;
        }
        _ => return,
    };
    let mut blocks = Vec::new();
    embeds_in_body(body, &mut blocks);
    if blocks.is_empty() {
        return;
    }
    // The declared return type comes from stage [4]'s record; an item sema never collected has no
    // declared type to read, and `()` is the §3.3 reading of "no `->` written".
    let ret = prog
        .fns
        .iter()
        .find(|f| f.file == file && f.name == sig.name)
        .or_else(|| prog.fns.iter().find(|f| f.name == sig.name && f.self_ty.is_none()))
        .map(|f| f.ret.clone())
        .unwrap_or(sema::Ty::Unit);
    // §7.7.1 rule 2: the unit's `return` is the item's return value, so an unmappable return type is
    // a gap in the parameter table too — falling back to `()` here would silently change the
    // calling convention the loader validates (item 5 compares the digest of exactly this table).
    let ret_kind = match crate::btrack::embed_ty_kind(&ret) {
        Some(k) => k,
        None => {
            for e in &blocks {
                if !e.is_b_track() || e.lang != "py" {
                    continue;
                }
                handler.emit(embed_gap(
                    file,
                    sources.line_col(e.span).0,
                    format!("`{}` 的返回类型无法表达", sig.name),
                    format!(
                        "§7.7.1 规则 2：声明的返回类型 `{ty}` 在 `runtime/IFBC.md` §2 的封闭签名集里没有对应行",
                        ty = ret.text()
                    ),
                ));
            }
            return;
        }
    };
    for e in blocks {
        if !e.is_b_track() {
            continue;
        }
        let pos = sources.line_col(e.span).0;
        if e.lang != "py" {
            handler.emit(embed_gap(
                file,
                pos,
                format!("@{} 的字节码摄取未实现", e.lang),
                format!(
                    "§7.7.1 的摄取路径里 {lang} 一列写的是 `{probe}`，本实现只驱动 CPython；该单元不会静默丢弃",
                    lang = e.lang,
                    probe = if e.lang == "lua" { "luac -o" } else { "该语言的字节码编译器" }
                ),
            ));
            continue;
        }
        let unit_name = e.unit_name().unwrap_or_else(|| sig.name.clone());
        let mut params = Vec::new();
        let mut refused = false;
        for a in &e.args {
            if META.contains(&a.name.as_str()) {
                continue;
            }
            let Some(t) = prog.ty(a.value.span) else {
                handler.emit(embed_gap(
                    file,
                    pos,
                    format!("`{unit_name}` 的形参表无法构造"),
                    format!("§7.7.1 规则 1 要求形参表来自 INFY 侧类型，而实参 `{arg}` 在阶段 [4] 没有类型（未声明即已被拒绝）", arg = a.name),
                ));
                refused = true;
                break;
            };
            let Some(k) = crate::btrack::embed_ty_kind(t) else {
                handler.emit(embed_gap(
                    file,
                    pos,
                    format!("`{unit_name}` 的形参表无法构造"),
                    format!(
                        "§7.7.1 规则 1：实参 `{arg}` 的类型 `{ty}` 在 `runtime/IFBC.md` §2 的封闭签名集里没有对应行（无 128 位宽度、`auto` 与未定型者皆然）",
                        arg = a.name,
                        ty = t.text()
                    ),
                ));
                refused = true;
                break;
            };
            params.push((a.name.clone(), k));
        }
        if refused {
            continue;
        }
        out.push(crate::btrack::EmbedSite {
            lang: e.lang.clone(),
            unit_name,
            body: e.body.clone(),
            params,
            ret: ret_kind,
            file,
            pos,
        });
    }
}

/// `E-0712` (§7.7.2's "字节码能力缺失", the family the §9.4 table gives an ingest that cannot
/// proceed) with the concrete item named in the title, per P3.
fn embed_gap(file: FileId, pos: Position, title: String, note: String) -> Diagnostic {
    Diagnostic::new("E-0712", Phase::Embed, file, pos)
        .with_origin(crate::diag::Origin::EmbedPy)
        .titled(title)
        .note(note)
        .help("等能力表 / §2 签名集扩容，或改写该单元（§7.7.1、§7.7.2）")
}

fn embeds_in_body<'a>(body: &'a crate::ast::Body, out: &mut Vec<&'a crate::ast::EmbedBlock>) {
    match body {
        crate::ast::Body::Embed(e) => out.push(e),
        crate::ast::Body::Block(b) => embeds_in_block(b, out),
        crate::ast::Body::Foreign => {}
    }
}

fn embeds_in_block<'a>(b: &'a crate::ast::Block, out: &mut Vec<&'a crate::ast::EmbedBlock>) {
    use crate::ast::ExprKind;
    for st in &b.stmts {
        embeds_in_stmt(st, out);
    }
    if let Some(t) = &b.tail {
        if let ExprKind::Embed(e) = &t.kind {
            out.push(e);
        }
    }
}

fn embeds_in_stmt<'a>(st: &'a crate::ast::Stmt, out: &mut Vec<&'a crate::ast::EmbedBlock>) {
    use crate::ast::{ArmBody, ElseBranch, ExprKind, StmtKind};
    match &st.kind {
        StmtKind::Expr { expr, .. } => {
            if let ExprKind::Embed(e) = &expr.kind {
                out.push(e);
            }
        }
        StmtKind::If { then, else_, .. } => {
            embeds_in_block(then, out);
            if let Some(branch) = else_ {
                match &**branch {
                    ElseBranch::Block(b) => embeds_in_block(b, out),
                    ElseBranch::If(inner) => embeds_in_stmt(inner, out),
                }
            }
        }
        StmtKind::While { body, .. } | StmtKind::Loop { body, .. } | StmtKind::For { body, .. } => {
            embeds_in_block(body, out)
        }
        StmtKind::Unsafe(b) | StmtKind::Defer(b) => embeds_in_block(b, out),
        StmtKind::Match { arms, .. } => {
            for a in arms {
                match &a.body {
                    ArmBody::Block(b) => embeds_in_block(b, out),
                    ArmBody::Expr(e) => {
                        if let ExprKind::Embed(emb) = &e.kind {
                            out.push(emb);
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

/// §7.1 [6a] over the whole module. A module with no B-track unit never touches the source-language
/// toolchain — §7.1's note that `infy check` needs it is about modules that **use** `@py`.
///
/// Where the images go: §7.4's `.inf ifbc` region is the artifact's home for them, but reaching
/// stage [9] requires stage [8] to emit the *call* into the IFBC VM, and a `@py` body is exactly
/// the host event §3.3/§7.6.5 describes — which `codegen` refuses by name (F29). So `.inf ifbc`
/// stays empty for every module this build can compile, and the committed consumer of a real
/// stage-[6a] image is `runtime/test_ifbc.c`, which loads `ifbc_py_unit.bin` with the production
/// VM. No fake success: nothing claims the artifact carries B-track bytecode.
fn ingest_b_track(l: &mut Loaded, prog: &sema::Program) {
    let Loaded { files, sources, handler, manifest, embed_images, .. } = l;
    let sites = embed_sites(files, sources, prog, handler);
    if sites.is_empty() {
        return;
    }
    let python = match crate::btrack::find_python() {
        Some(p) => p,
        None => {
            // §7.1's stage note and §7.7.3: the missing build-time interpreter is `E-0713`.
            for s in &sites {
                handler.emit(
                    crate::btrack::IngestErr::ToolchainMissing {
                        lang: s.lang.clone(),
                        declared: manifest.b_track.get(&s.lang).cloned().unwrap_or_default(),
                    }
                    .diagnostic(s.file, s.pos),
                );
            }
            return;
        }
    };
    let mut images = Vec::new();
    for s in &sites {
        if let Ok(img) = crate::btrack::ingest_embed_site(s, manifest, &python, handler) {
            images.push(img);
        }
    }
    *embed_images = images;
}

fn check(positional: &[String], rest: &[String], building: bool) -> i32 {
    let (l, prog, summary, code) = match frontend(positional, rest, &Scope::default()) {
        Ok(x) => x,
        Err(c) => return c,
    };
    if code == exit::OK {
        println!("check ok — {} file(s), {}", l.files.len(), summary);
        for img in &l.embed_images {
            println!(
                "ingest ok — 阶段 [6a] `{}`：IFBC 镜像 {} 字节 / {} 函数（{}，§7.7.1）",
                img.unit,
                img.image.len(),
                img.n_funcs,
                img.source_toolchain
            );
        }
    } else {
        println!("check FAILED — {summary}");
    }
    if building && code == exit::OK {
        return build_c(&l, &prog, rest, "infy build");
    }
    if building {
        eprintln!("error: `infy build` 中止于阶段 [1]-[5]：诊断里有阻断项（§7.1：任一阶段出现 `E-` 即中止后续阶段）");
        return code;
    }
    code
}

/// §13.4 `infy run`: what the executed program produced, kept byte-exact so a test can assert on
/// it (`code` is the §13.4 exit code `infy run` itself returns).
#[derive(Debug)]
pub struct RunOutcome {
    pub code: i32,
    pub exe: PathBuf,
    pub program_stdout: Vec<u8>,
    pub program_stderr: Vec<u8>,
}

/// §13.4: `infy run` = build to a temporary directory, then execute. The stages are the same
/// [1]-[5] + [7]-[9] that `infy build` runs; only the output directory and the execution differ.
/// `infy test` shares this path with a test [`Scope`] — §5.9/§13.4 define it as "build + execute"
/// as well, only with a different entry (the `#[test]` harness).
fn run_module(positional: &[String], rest: &[String], scope: &Scope) -> RunOutcome {
    let label = if scope.test { "infy test" } else { "infy run" };
    for f in ["--arg", "--feature"] {
        if rest.iter().any(|a| a == f) {
            eprintln!(
                "error: `{label} {f}` 未实现：§13.4 列了这两个开关，但 {f} 在当前实现里没有任何消费者 \
                 （`env` 的字段集合 §4.6 是封闭的、不含参数；`[features]` 也没有从命令行接进 §2.2 的约束求值）。\
                 拒绝而不是静默忽略 —— 见 docs/BACKLOG.md F19。"
            );
            return RunOutcome { code: exit::GENERIC, exe: PathBuf::new(), program_stdout: Vec::new(), program_stderr: Vec::new() };
        }
    }
    let (l, prog, summary, diag_code) = match frontend(positional, rest, scope) {
        Ok(x) => x,
        Err(c) => return RunOutcome { code: c, exe: PathBuf::new(), program_stdout: Vec::new(), program_stderr: Vec::new() },
    };
    if diag_code != exit::OK {
        println!("check FAILED — {summary}");
        eprintln!("error: `{label}` 中止于阶段 [1]-[5]：诊断里有阻断项（§7.1）");
        return RunOutcome { code: diag_code, exe: PathBuf::new(), program_stdout: Vec::new(), program_stderr: Vec::new() };
    }
    println!("check ok — {} file(s), {}", l.files.len(), summary);

    let triple = flag_value(rest, "--target").unwrap_or_else(host_triple);
    let stem = l.manifest.module_path.rsplit('/').next().unwrap_or("crate").to_string();
    let seq = RUN_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let work = std::env::temp_dir().join(format!("infy-run-{}-{seq}", std::process::id()));
    if let Err(e) = std::fs::create_dir_all(&work) {
        eprintln!("error: 无法创建临时构建目录 {}: {e}（§13.4 退出码 4：缓存/写入错误）", work.display());
        return RunOutcome { code: exit::PERMISSION, exe: PathBuf::new(), program_stdout: Vec::new(), program_stderr: Vec::new() };
    }
    let mut build_args = rest.to_vec();
    build_args.push("--out".to_string());
    build_args.push(work.join(format!("{stem}.c")).to_string_lossy().into_owned());
    // `--verify-reproducible` is a build-time audit, not something `run` promises; two extra
    // link passes would only slow the dev loop down.
    build_args.retain(|a| a != "--verify-reproducible");
    let code = build_c(&l, &prog, &build_args, label);
    let exe = work.join(host_file_name(&stem, &triple));
    if code != exit::OK {
        return RunOutcome { code, exe, program_stdout: Vec::new(), program_stderr: Vec::new() };
    }
    let out = match std::process::Command::new(&exe).output() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: 产物 {} 无法启动：{e}（§13.4 退出码 6：工具链/链接一类）", exe.display());
            let _ = std::fs::remove_dir_all(&work);
            return RunOutcome { code: exit::TOOLCHAIN, exe, program_stdout: Vec::new(), program_stderr: Vec::new() };
        }
    };
    let _ = std::fs::remove_dir_all(&work);
    // §13.4: 3 = runtime panic, and `infy_runtime_start` returns exactly that for a failed focus.
    // A child that died from a signal has no exit code; it is a runtime failure, so 3 as well
    // (the spec has no separate code — recorded in docs/spec-deviations.md D-35).
    let code = match out.status.code() {
        Some(c) => c,
        None => {
            eprintln!("error: 程序被信号/异常终止（无退出码），按 §13.4 记为 3");
            exit::RUNTIME
        }
    };
    RunOutcome { code, exe, program_stdout: out.stdout, program_stderr: out.stderr }
}

/// §13.4: `infy run` and `infy test` both forward the program's two streams byte-for-byte and then
/// print their own status line. §13.4 does not say which stream the tool's line belongs to, so it
/// goes to stderr and the program's bytes stay undiluted (docs/spec-deviations.md D-35(a)).
fn forward_program(out: &RunOutcome, label: &str, fail_note: &str) -> i32 {
    use std::io::Write;
    let stdout = std::io::stdout();
    let mut so = stdout.lock();
    let _ = so.write_all(&out.program_stdout);
    let _ = so.flush();
    let stderr = std::io::stderr();
    let mut se = stderr.lock();
    let _ = se.write_all(&out.program_stderr);
    let _ = se.flush();
    drop(se);
    if out.code == exit::OK {
        eprintln!(
            "{label} ok — 程序退出码 0（stdout {} 字节 / stderr {} 字节，§13.4）",
            out.program_stdout.len(),
            out.program_stderr.len()
        );
    } else if out.program_stderr.is_empty() && out.exe.as_os_str().is_empty() {
        eprintln!("{label} FAILED — 退出码 {}", out.code);
    } else {
        eprintln!("{label} FAILED — 程序退出码 {}（§13.4{fail_note}）", out.code);
    }
    out.code
}

fn run_cmd(positional: &[String], rest: &[String]) -> i32 {
    let out = run_module(positional, rest, &Scope::default());
    let note = match out.code {
        exit::RUNTIME => "：3 = 运行时 panic",
        _ => "",
    };
    forward_program(&out, "run", note)
}

/// §13.4 + §5.9: `infy test [pkg] [--bench] [--cov]` builds the **test** scope — which is the only
/// build that sees `*_test.infy` and `tests/…` (§5.9 items 1-2) — and runs the generated `#[test]`
/// harness; the exit code is §13.4's. `--cov` is refused rather than ignored: §12.4 takes coverage
/// from `-O0` node-table instrumentation that no stage of this build emits (BACKLOG F22).
fn test_cmd(positional: &[String], rest: &[String]) -> i32 {
    if rest.iter().any(|a| a == "--cov") {
        eprintln!(
            "error: `infy test --cov` 未实现：§12.4 要求覆盖率来自 `-O0` 构建的节点表插桩，而阶段 [7]-[9] \
             都不产出插桩，`--cov` 在本实现里没有任何消费者。拒绝而不是静默忽略出一个假的覆盖率 —— \
             见 docs/BACKLOG.md F22。"
        );
        return exit::GENERIC;
    }
    let scope = Scope { test: true, bench: rest.iter().any(|a| a == "--bench") };
    let out = run_module(positional, rest, &scope);
    let note = match out.code {
        exit::RUNTIME => "：3 = 运行时 panic（某个 `#[test]` 里 panic，harness 之外没有 catch 点 ⇒ 整条套件中止）",
        exit::GENERIC => "：1 = 一般性失败 = 有测试返回 Err",
        _ => "",
    };
    forward_program(&out, "test", note)
}

/// Stages [7], [8] and [9] of §7.1: lower to HIR, emit C11, write it under `.infy-build/`, then
/// link it against the runtime with the A-track `cc` and append the §7.4 segment container.
///
/// `--cc`/`$CC` select the compiler (default `gcc`); a missing one is `E-0602` (§7.6.2), not a
/// silent skip. `--verify-reproducible` re-runs stage [9] in two independent build directories and
/// compares bytes (§7.3 item 3, mismatch → `E-0603`/exit 7).
fn build_c(l: &Loaded, prog: &sema::Program, rest: &[String], cmd: &str) -> i32 {
    let triple = match flag_value(rest, "--target") {
        Some(t) => t,
        None => host_triple(),
    };
    let (triple, target) = match codegen::target_from_triple(&triple) {
        Some(x) => x,
        None => {
            eprintln!(
                "error: E-0601 · target `{triple}` 不在 §7.2 的内建集里，也没有 TOOLCHAIN.infy.toml 可注册（内建集：{}）",
                codegen::BUILTIN_TARGETS.join(", ")
            );
            return exit::TOOLCHAIN;
        }
    };
    let entry_chain = l
        .files
        .values()
        .find_map(|pf| pf.file_attr("entry_chain"))
        .and_then(|a| a.positional.first())
        .and_then(|v| match v {
            crate::ast::AttrValue::Str(s) => Some(s.clone()),
            _ => None,
        });
    let cfg = hir::HirConfig { target, entry_chain };
    let hc = hir::lower(prog, &cfg);
    if !hc.errors.is_empty() {
        // §7.2: no silent degradation — an item that failed to lay out is a build failure.
        for e in hc.errors.iter() {
            eprintln!("error: 阶段 [7] 布局失败：{}（{}）", e.message(), e.spec_code().unwrap_or("§4.8"));
        }
        return exit::TOOLCHAIN;
    }
    let files: Vec<(FileId, String, ParsedFile)> = l
        .files
        .iter()
        .map(|(f, pf)| (*f, l.file_pkg.get(f).cloned().unwrap_or_default(), pf.clone()))
        .collect();
    let cfg = codegen::Config {
        target_triple: triple.clone(),
        target,
        header_include: "infy_rt.h".to_string(),
        overflow_panic: matches!(l.manifest.profile.overflow, pkg::Overflow::Panic),
        module: l.manifest.module_path.clone(),
        test_harness: l.scope.test,
        bench: l.scope.bench,
        // F69: the lock is read before stage [8] so the expected `.inf sum` set is compiled into
        // the host image; stage [9] writes the same rows into the container.
        expected_sums: lock_sum_rows(l)
            .into_iter()
            .map(|(package, version, dirhash)| codegen::ExpectedSum { package, version, dirhash })
            .collect(),
    };
    let text = match codegen::emit(prog, &hc, &files, &l.sources, &cfg) {
        Ok(t) => t,
        Err(es) => {
            for e in es.iter() {
                eprintln!("{}", e.render());
            }
            eprintln!(
                "error: `{cmd}` 中止于阶段 [8]：codegen 覆盖了 §14 导览子集，上述构造在范围之外（拒绝而不是生成近似代码，见 docs/BACKLOG.md C2）"
            );
            return exit::TOOLCHAIN;
        }
    };
    let out = match flag_value(rest, "--out") {
        Some(p) => PathBuf::from(p),
        None => {
            let stem = l.manifest.module_path.rsplit('/').next().unwrap_or("crate").to_string();
            l.root.join(".infy-build").join(&triple).join(format!("{stem}.c"))
        }
    };
    if let Some(dir) = out.parent() {
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("error: 无法创建 {}: {e}", dir.display());
            return exit::PERMISSION;
        }
    }
    if let Err(e) = std::fs::write(&out, &text) {
        eprintln!("error: 无法写 {}: {e}", out.display());
        return exit::PERMISSION;
    }
    let chains = hc.items.iter().filter(|i| matches!(i, hir::HirItem::Chain(_))).count();
    let nodes = hc.items.iter().filter_map(|i| match i {
        hir::HirItem::Chain(c) => Some(c.nodes.len()),
        _ => None,
    }).sum::<usize>();
    println!(
        "codegen ok — {} byte(s) of C11 written to {} (stages [7]-[8]; {chains} chain(s), {nodes} node(s))",
        text.len(),
        out.display(),
    );
    let work = out.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
    let stem = l.manifest.module_path.rsplit('/').next().unwrap_or("crate").to_string();
    let unreproducible = rest.contains(&"--allow-toolchain-drift".to_string());
    let plan = match link_plan(rest, &l.manifest.profile) {
        Ok(p) => p,
        Err(m) => {
            eprintln!("error: E-0602 · {m}（§7.6.2：A 轨工具链缺失或未注册，绝不静默跳过链接）");
            return exit::TOOLCHAIN;
        }
    };
    let bid = compute_build_id(l, &plan, &triple);
    // F70 (§11.2): keys were collected only from calls that passed stage [4]; the BTreeSet order
    // is bytewise and already deduplicated.
    let resource_keys: Vec<String> = prog.resource_keys.iter().cloned().collect();
    let bytes = match stage9(l, &hc, &out, &plan, target, &triple, &stem, &work, &resource_keys, bid, unreproducible) {
        Ok(b) => b,
        Err(m) => {
            eprintln!("error: 阶段 [9] 失败：{m}");
            return exit::TOOLCHAIN;
        }
    };
    let art_path = work.join(host_file_name(&stem, &triple));
    if let Err(e) = std::fs::write(&art_path, &bytes) {
        eprintln!("error: 无法写产物 {}: {e}", art_path.display());
        return exit::PERMISSION;
    }
    let a = match artifact::read(&bytes, crate::VERSION.ifabi) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: 阶段 [9] 写出的容器读不回自己（{e}）—— 这是实现 bug，不是输入问题");
            return exit::TOOLCHAIN;
        }
    };
    let tr = a.trailer;
    println!(
        "artifact ok — {} byte(s) 写到 {}（§7.4：宿主镜像 {} + 段 blob {} + 段尾 {}，{} 段）",
        bytes.len(),
        art_path.display(),
        tr.blob_off,
        tr.blob_len,
        artifact::TRAILER_SIZE,
        tr.seg_count
    );
    println!("  build-id {}", a.meta.build_id);
    println!(
        "  = note: 容器已按冻结布局读回（.inf meta {} 字节 | 节点表 {} 行 | .inf sum {} 条依赖 dirhash | 入口 {}）",
        artifact::META_FIXED_BYTES,
        a.meta.n_nodes,
        a.meta.sum.len / artifact::SUM_REC_BYTES as u32,
        match a.entry() {
            Some((artifact::ENTRY_MAIN, name)) => format!("fn main `{name}`"),
            Some((_, name)) => format!("chain `{name}`"),
            None => "-".to_string(),
        }
    );
    println!(
        "  = note: .inf ifbc 为空（{} 个 B 轨模块）—— 阶段 [6a] 已能摄取 `@py` 单元，缺的是阶段 [8] 通往 IFBC VM 的调用通道\
               （docs/BACKLOG.md F29）；.inf rt 来自 {} 的 infy_rt.c + infy_dyn.c",
        a.meta.n_ifbc_modules,
        plan.runtime_dir.display()
    );
    if rest.contains(&"--verify-reproducible".to_string()) {
        let a = stage9(l, &hc, &out, &plan, target, &triple, &stem, &work.join("verify-a"), &resource_keys, bid, unreproducible);
        let b = stage9(l, &hc, &out, &plan, target, &triple, &stem, &work.join("verify-b"), &resource_keys, bid, unreproducible);
        let (a, b) = match (a, b) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(e), _) | (_, Err(e)) => {
                eprintln!("error: 阶段 [9] 复核失败：{e}");
                return exit::TOOLCHAIN;
            }
        };
        if a == b {
            println!("verify-reproducible ok — 两个独立构建目录产物字节相同（{} 字节）", a.len());
        } else {
            let off = a.iter().zip(b.iter()).position(|(x, y)| x != y).unwrap_or(0);
            eprintln!(
                "error: E-0603 · 可复现构建不一致：首个差异在偏移 {off}（{}）§7.3",
                artifact::describe_offset(&a, off)
            );
            return exit::CHECKSUM;
        }
    }
    exit::OK
}

/// §7.1 stage [9] inputs: the A-track `cc`, its version string (a §7.3 build-id input), the
/// runtime sources that make up `.inf rt`, and the module's optimization flag (§7.2).
struct LinkPlan {
    cc: String,
    cc_version: String,
    runtime_dir: PathBuf,
    opt: &'static str,
}

fn flag_value(rest: &[String], name: &str) -> Option<String> {
    rest.iter().position(|a| a == name).and_then(|i| rest.get(i + 1)).cloned()
}

fn link_plan(rest: &[String], prof: &pkg::Profile) -> Result<LinkPlan, String> {
    let cc = flag_value(rest, "--cc")
        .or_else(|| std::env::var("CC").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "gcc".to_string());
    let probe = std::process::Command::new(&cc).arg("-dumpversion").output();
    let probe = match probe {
        Ok(o) if o.status.success() => o,
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
            return Err(format!("`{cc} -dumpversion` 退出码 {:?}{err}", o.status.code()));
        }
        Err(e) => return Err(format!("`{cc}` 无法启动：{e}")),
    };
    let v = String::from_utf8_lossy(&probe.stdout).trim().to_string();
    if v.is_empty() {
        return Err(format!("`{cc} -dumpversion` 没有打印版本字符串（§7.6.2 版本核对需要它）"));
    }
    let cc_version = format!("{cc} {v}");
    let runtime_dir = match flag_value(rest, "--runtime") {
        Some(d) => PathBuf::from(d),
        None => {
            let mut found = None;
            let mut cur = std::env::current_dir().ok();
            while let Some(dir) = cur {
                let cand = dir.join("runtime");
                if cand.join("infy_rt.h").is_file() {
                    found = Some(cand);
                    break;
                }
                cur = dir.parent().map(|p| p.to_path_buf());
            }
            found.unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("runtime"))
        }
    };
    for f in ["infy_rt.h", "infy_rt.c", "infy_dyn.c"] {
        if !runtime_dir.join(f).is_file() {
            return Err(format!("{} 里没有 {f}（§7.4 `.inf rt` 的来源）", runtime_dir.display()));
        }
    }
    Ok(LinkPlan { cc, cc_version, runtime_dir, opt: prof.opt_level.flag() })
}

/// §13.4 / ABI §6: the host image keeps its platform's executable suffix.
fn host_file_name(stem: &str, triple: &str) -> String {
    if triple.contains("windows") {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    }
}

/// §5.4/§5.8: one dirhash per package, packages in path order (§7.3 names the dirhash set as a
/// build-id input, so the order itself is part of the identity).
/// §5.8 item 1: the dirhash covers the module's **全部文件**. It therefore cannot be derived from the
/// selected file set — §5.9 keeps `*_test.infy` out of a build, but those files are still part of
/// what a published module is, and a hash that depends on which command ran would break §7.3 too.
/// So this re-discovers the tree instead of reading `Loaded::files`.
fn package_dirhashes(l: &Loaded) -> Vec<String> {
    let mut throwaway = Handler::default();
    let graph = pkg::discover(&l.root, &l.manifest, &mut throwaway);
    let mut by_pkg: BTreeMap<String, Vec<(String, Vec<u8>)>> = BTreeMap::new();
    for package in &graph.packages {
        let pkg = package.import_path(&l.manifest.module_path);
        for f in &package.files {
            let body = std::fs::read(&f.abs).unwrap_or_default();
            by_pkg.entry(pkg.clone()).or_default().push((f.display.clone(), body));
        }
    }
    by_pkg.values_mut().map(|files| pkg::dirhash(files)).collect()
}

/// §7.2: the manifest records profile *fields*, not the selected section name, so the name goes
/// back out of the opt level (D-32).
fn profile_name(p: &pkg::Profile) -> &'static str {
    match p.opt_level {
        pkg::OptLevel::O0 => "debug",
        pkg::OptLevel::Oz => "release-small",
        _ => "release",
    }
}

/// §7.3 item 1: the build-id over the normalised inputs. Paths and timestamps are not in the set.
fn compute_build_id(l: &Loaded, plan: &LinkPlan, triple: &str) -> [u8; 32] {
    let dirh = package_dirhashes(l);
    let lock = std::fs::read_to_string(l.root.join(pkg::LOCK_NAME)).unwrap_or_default();
    let manifest = std::fs::read_to_string(l.root.join(pkg::MANIFEST_NAME)).unwrap_or_default();
    let mut tools = vec![plan.cc_version.clone()];
    for (k, v) in &l.manifest.b_track {
        tools.push(format!("{k} {v}"));
    }
    let compiler = format!("{} {}", crate::VERSION.name, crate::VERSION.version);
    artifact::build_id(&artifact::BuildInputs {
        dirhashes: &dirh,
        lock: &lock,
        manifest: &manifest,
        target: triple,
        opt_level: plan.opt,
        profile: profile_name(&l.manifest.profile),
        toolchains: &tools,
        ifabi: crate::VERSION.ifabi,
        compiler: &compiler,
    })
}

/// §7.1 stage [9]: link the emitted C against the runtime sources with the A-track `cc`, then
/// append the §7.4 blob + trailer to the image in place. Returns the whole container's bytes.
/// §7.6.3 项 1/2：把绑定头与每个 A 轨单元的翻译单元写进 `<build>/a_track/`，返回要交给编译器的
/// `.c` 列表（按单元名字典序 —— §7.4 的段顺序要求“依赖拓扑逆序 + 名称字典序”，而链接命令本身也必须
/// 定序，否则 §7.3 的可复现承诺会在第二次构建里断掉）。
///
/// 写文件放在 `stage9` 里而不是 `build_c`，因为 `--verify-reproducible` 用**两个**构建目录各跑一次
/// 阶段 [9]：只有一份的话第二个目录里就没有这些输入。
fn a_track_units(l: &Loaded, hc: &hir::HirCrate, work: &Path) -> Result<Vec<PathBuf>, String> {
    let blocks = atrack::signature_blocks(&l.files);
    if blocks.is_empty() {
        return Ok(Vec::new());
    }
    let sources = atrack::atrack_sources(&l.files);
    let (units, gaps) = atrack::pair(&blocks, &sources);
    if !gaps.is_empty() {
        // Stage [4] already rendered these; reaching here means an A-track declaration survived into
        // the link stage, which would produce an unresolved reference instead of a diagnosis.
        return Err(format!(
            "A 轨配对失败：{}",
            gaps.iter().map(|g| g.summary()).collect::<Vec<_>>().join(" / ")
        ));
    }
    let dir = work.join("a_track");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return Err(format!("无法创建 A 轨目录 {}: {e}", dir.display()));
    }
    let plan = atrack::wrapper_plan(&hc.items, &blocks);
    let mut out: Vec<PathBuf> = Vec::new();
    let mut all: Vec<atrack::Wrapper> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for u in &units {
        let (ws, refusals) = plan.get(&u.name).cloned().unwrap_or_default();
        if !refusals.is_empty() {
            return Err(format!(
                "A 轨单元 `{}` 被 §7.6.4 的封闭表拒绝：{}",
                u.name,
                refusals.iter().map(|(n, t)| format!("{n}：{t}")).collect::<Vec<_>>().join(" / ")
            ));
        }
        let path = dir.join(format!("{}.c", atrack::unit_file_stem(&u.name)));
        let text = atrack::unit_c_source(&u.name, &u.source, &ws);
        if let Err(e) = std::fs::write(&path, &text) {
            return Err(format!("无法写 {}: {e}", path.display()));
        }
        out.push(path);
        names.push(u.name.clone());
        all.extend(ws);
    }
    if !out.is_empty() {
        let header = dir.join("infy_binding.h");
        if let Err(e) = std::fs::write(&header, atrack::binding_header(&names, &all)) {
            return Err(format!("无法写 {}: {e}", header.display()));
        }
        println!(
            "a_track ok — 阶段 [8] 绑定：{} 个单元（{}）、{} 个包装符号、{} 字节写入 {}（§7.6.3）",
            units.len(),
            names.join(", "),
            all.len(),
            std::fs::read(&header).map(|v| v.len()).unwrap_or(0),
            dir.display()
        );
    }
    Ok(out)
}

/// §5.8/§7.4: the lock's `dirh` records in file order. Both stage [8] (the expected table compiled
/// into the image, F69) and stage [9] (the `.inf sum` rows written into the container) consume this
/// one helper, so the two sides can never drift on ordering or normalization.
fn lock_sum_rows(l: &Loaded) -> Vec<(String, String, String)> {
    let lock = pkg::Lock::parse(&std::fs::read_to_string(l.root.join(pkg::LOCK_NAME)).unwrap_or_default());
    lock.dirh
}

fn stage9(
    l: &Loaded,
    hc: &hir::HirCrate,
    gen_c: &Path,
    plan: &LinkPlan,
    target: hir::Target,
    triple: &str,
    stem: &str,
    work: &Path,
    resource_keys: &[String],
    build_id: [u8; 32],
    unreproducible: bool,
) -> Result<Vec<u8>, String> {
    if let Err(e) = std::fs::create_dir_all(work) {
        return Err(format!("无法创建构建目录 {}: {e}", work.display()));
    }
    let exe = work.join(host_file_name(stem, triple));
    // §7.6.3 项 4：A 轨的翻译单元与生成码一起进链接命令（规范不许用户手写胶水，也不许把它留给
    // `dlopen`）。没有 A 轨单元时链接输入一字不变 —— tour 的 199975 字节 / `build-id 4d8250b5…55ba`
    // 因此不受本条影响。
    let a_track_c = a_track_units(l, hc, work)?;
    let mut cmd = std::process::Command::new(&plan.cc);
    cmd.arg("-std=c11")
        .arg(plan.opt)
        .arg("-I")
        .arg(&plan.runtime_dir)
        .arg(gen_c)
        .arg(plan.runtime_dir.join("infy_rt.c"))
        .arg(plan.runtime_dir.join("infy_dyn.c"));
    if !a_track_c.is_empty() {
        // `@c` 源码里的 `#include "infy_binding.h"` 按同目录规则就能命中，但 `ci.c` 在上一层，
        // 所以显式给一条 `-I`，让两种包含写法都成立。
        cmd.arg("-I").arg(work.join("a_track"));
        for p in &a_track_c {
            cmd.arg(p);
        }
    }
    // §7.3 forbids timestamps in the identity; GNU ld writes one into the COFF header unless
    // told not to, and a stamped image can never be byte-reproducible. PE-only: binutils on ELF
    // targets rejects `--no-insert-timestamp` (and on macOS ld64 does not know either flag).
    // Linux ELF instead carries a `.note.gnu.build-id` by default whose value depends on the link
    // inputs; dropping it keeps two builds of the same tree byte-identical.
    if triple.contains("windows") {
        cmd.arg("-Wl,--no-insert-timestamp");
    } else if triple.contains("linux") {
        cmd.arg("-Wl,--build-id=none");
    }
    if !triple.contains("windows") {
        // mingw folds libm into the C runtime; ELF toolchains keep `fmod`/`fmodf` (used by
        // `infy_remf64`/`infy_remf32`) in a separate libm that must be linked explicitly.
        cmd.arg("-lm");
    }
    cmd.arg("-o").arg(&exe);
    let out = cmd
        .output()
        .map_err(|e| format!("`{} …` 无法启动：{e}", plan.cc))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "`{} -std=c11 {} -I {} …` 退出码 {:?}：\n{}",
            plan.cc,
            plan.opt,
            plan.runtime_dir.display(),
            out.status.code(),
            err.trim()
        ));
    }
    let image = std::fs::read(&exe).map_err(|e| format!("无法读回 {}: {e}", exe.display()))?;

    let mut chains: Vec<artifact::ChainRec> = Vec::new();
    let mut nodes: Vec<artifact::NodeRec> = Vec::new();
    let mut chain_id = 0u32;
    for it in &hc.items {
        let hir::HirItem::Chain(c) = it else { continue };
        chains.push(artifact::ChainRec {
            name: c.name.clone(),
            package: c.package.clone(),
            node_count: c.nodes.len() as u32,
            frame_bytes: c.frame.size as u32,
        });
        for n in &c.nodes {
            nodes.push(artifact::NodeRec {
                chain_id,
                node_idx: n.idx,
                name: n
                    .anchor
                    .clone()
                    .or_else(|| n.host_event.clone())
                    .unwrap_or_else(|| format!("{}#{}", c.name, n.idx)),
                file: l.sources.get(n.file).map(|s| s.display_path.clone()).unwrap_or_default(),
                line: n.line,
                col: n.col,
                linkage_count: n.linkage_count,
                host_event_id: n.event_id,
            });
        }
        chain_id += 1;
    }
    // §11 EventTable: the row index *is* the host event id, so rows cannot be filtered out.
    let events: Vec<artifact::EventRec> = hc
        .events
        .iter()
        .map(|i| match hc.items.get(*i) {
            Some(hir::HirItem::Fn(f)) => artifact::EventRec {
                name: f.name.clone(),
                arity: (f.params.len() + usize::from(f.self_ty.is_some())) as u32,
            },
            _ => artifact::EventRec { name: String::new(), arity: 0 },
        })
        .collect();
    let entry = match hc.entry {
        Some(hir::HirEntry::Chain(i)) => hc.items.get(i).map(|it| (artifact::ENTRY_CHAIN, it.name().to_string())),
        Some(hir::HirEntry::Main(i)) => hc.items.get(i).map(|it| (artifact::ENTRY_MAIN, it.name().to_string())),
        None => None,
    };
    let sums = lock_sum_rows(l)
        .into_iter()
        .map(|(package, version, dirhash)| artifact::SumRec { package, version, dirhash })
        .collect();
    let p = &l.manifest.profile;
    let env_offsets = env_offset_rows(&hc.env)?;
    let content = artifact::Content {
        host_image: &image,
        ifabi: crate::VERSION.ifabi,
        opt_level: artifact::opt_level_index(p.opt_level),
        overflow: if matches!(p.overflow, pkg::Overflow::Saturate) {
            artifact::OV_SATURATE
        } else {
            artifact::OV_PANIC
        },
        panic_radius: match p.panic_radius {
            pkg::PanicRadius::Focus => artifact::RADIUS_FOCUS,
            pkg::PanicRadius::Chain => artifact::RADIUS_CHAIN,
            pkg::PanicRadius::Process => artifact::RADIUS_PROCESS,
        },
        usize_bits: (target.pointer_width * 8) as u8,
        fast_math: p.fast_math,
        lto: artifact::lto_index(p.lto),
        stack_bytes: p.stack_bytes as u32,
        focus_stack_bytes: p.focus_stack_bytes as u32,
        focus_quota: p.focus_quota,
        iter_guard_steps: p.iter_guard_steps,
        target_triple: triple,
        build_id,
        platform: std::env::consts::OS,
        lang_version: crate::VERSION.lang,
        source_toolchain: &plan.cc_version,
        unreproducible,
        ifbc: &[],
        n_ifbc_modules: 0,
        chains,
        events,
        nodes,
        sums,
        // F70: literals accepted by stage [4] for `std.chain.lock(…)`, bytewise sorted + deduped.
        resource_keys: resource_keys.to_vec(),
        env_offsets,
        entry,
    };
    artifact::write(&content).map_err(|e| e.to_string())
}

/// §11.2 `EnvOffsets` rows, taken straight out of the table stage [4] measured for this build
/// target — the same numbers codegen bakes into the C as `env.x` offset loads, so the container
/// states what the code was compiled against instead of leaving the host to guess (§11.3 step 3).
/// A §4.6 field whose type has no tag here is a spec change nobody adjudicated: refuse the build.
fn env_offset_rows(env: &hir::EnvTable) -> Result<Vec<artifact::EnvRec>, String> {
    env.fields
        .iter()
        .map(|f| {
            let tag = match &f.ty {
                sema::Ty::Prim(crate::ast::Prim::U32) => artifact::ENV_TY_U32,
                sema::Ty::Prim(crate::ast::Prim::U64) => artifact::ENV_TY_U64,
                sema::Ty::Prim(crate::ast::Prim::F32) => artifact::ENV_TY_F32,
                sema::Ty::Str => artifact::ENV_TY_STR,
                other => {
                    return Err(format!(
                        "§4.6 的 `env.{}` 取型 {}，§11.2 的 `EnvOffsets` 类型标签表没有这一档（BACKLOG F17）",
                        f.name,
                        other.text()
                    ))
                }
            };
            Ok(artifact::EnvRec {
                name: f.name.to_string(),
                offset: u32::try_from(f.offset)
                    .map_err(|_| format!("`env.{}` 的快照偏移 {} 超出 u32", f.name, f.offset))?,
                size: u32::try_from(f.layout.size)
                    .map_err(|_| format!("`env.{}` 的快照宽度 {} 超出 u32", f.name, f.layout.size))?,
                tag,
            })
        })
        .collect()
}

/// The §7.2 triple of the machine running the compiler.
fn host_triple() -> String {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        other => other,
    };
    match std::env::consts::OS {
        "windows" => format!("{arch}-pc-windows-gnu"),
        "macos" => format!("{arch}-apple-darwin"),
        "linux" => format!("{arch}-unknown-linux-gnu"),
        other => format!("{arch}-unknown-{other}-gnu"),
    }
}

fn handler_empty_sources(root: &Path) -> Sources {
    let mut s = Sources::default();
    s.add(root.join(pkg::MANIFEST_NAME).to_string_lossy().replace('\\', "/"), String::new());
    s
}

fn pkg_root(positional: &[String]) -> Option<PathBuf> {
    let explicit = positional.first().map(|s| s.as_str());
    match explicit {
        Some(p) => {
            let path = Path::new(p);
            if path.is_file() {
                path.parent().map(|d| d.to_path_buf()).and_then(|_| find_module_root(Some(p)))
            } else {
                find_module_root(Some(p))
            }
        }
        None => find_module_root(None),
    }
}

fn fmt_cmd(positional: &[String], in_place: bool, check_only: bool, max_width: Option<String>) -> i32 {
    let width = match max_width {
        Some(w) => match w.parse::<u32>() {
            Ok(v @ (80 | 100 | 120)) => Some(v),
            _ => {
                eprintln!("error: max_width 只允许 80/100/120 三档（§9.5 第 14 条）");
                return exit::GENERIC;
            }
        },
        None => None,
    };
    let paths: Vec<PathBuf> = if positional.is_empty() {
        match find_module_root(None) {
            Some(root) => fmt_targets(&[root.to_string_lossy().into_owned()]),
            None => {
                eprintln!("error: 找不到 {}——先 infy init <module-path>，或在 module 目录内运行（§5.1）", pkg::MANIFEST_NAME);
                return exit::GENERIC;
            }
        }
    } else {
        fmt_targets(positional)
    };
    if paths.is_empty() {
        eprintln!("error: `{}` 下没有 .infy 文件（§9.5 第 11 条只处理 `.infy`）", positional.join("`, `"));
        return exit::GENERIC;
    }
    let mut targets = match fmt_targets_with_options(&paths, width) {
        Ok(targets) => targets,
        Err(message) => {
            eprintln!("error: {message}");
            return exit::GENERIC;
        }
    };
    targets.retain(|target| {
        if !crate::fmt::is_infy_path(&target.display) {
            eprintln!("N-: skipped {}：不是 .infy 文件（§9.5 第 11 条）", target.path.display());
            false
        } else if target.opts.exclude.iter().any(|g| crate::fmt::glob_matches(g, &target.display)) {
            eprintln!("N-: excluded {}：命中 .infyfmt exclude", target.path.display());
            false
        } else {
            true
        }
    });
    let to_stdout = !in_place && !check_only;
    if to_stdout && targets.len() != 1 {
        if targets.is_empty() {
            return exit::OK;
        }
        eprintln!("error: `infy fmt` 不带 `-w` 时只把一个文件的规范字节写到 stdout；多文件请加 `-w` 或逐个指定文件");
        return exit::GENERIC;
    }
    let mut changed = 0;
    let mut failures = 0;
    for target in targets {
        let text = match std::fs::read_to_string(&target.path) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("error: 无法读取 {}: {e}", target.path.display());
                failures += 1;
                continue;
            }
        };
        let mut sources = Sources::default();
        let id = sources.add(target.display.clone(), text);
        let mut handler = Handler::default();
        if check_only {
            match crate::fmt::check_file(&sources, id, &mut handler, &target.opts) {
                crate::fmt::FmtStatus::Canonical => {}
                crate::fmt::FmtStatus::NeedsFormatting => {
                    changed += 1;
                    println!("would reformat: {}", target.path.display());
                }
                crate::fmt::FmtStatus::Failed => failures += 1,
                _ => unreachable!(),
            }
            eprint!("{}", handler.render(&sources));
            continue;
        }
        let out = crate::fmt::format_file(&sources, id, &mut handler, &target.opts);
        eprint!("{}", handler.render(&sources));
        if !handler.diags.is_empty() {
            failures += 1;
            continue;
        }
        match out {
            Some(bytes) => {
                let differs = bytes != sources.get(id).map(|f| f.text.clone()).unwrap_or_default();
                if differs {
                    changed += 1;
                }
                if in_place {
                    if differs {
                        if let Err(e) = std::fs::write(&target.path, bytes) {
                            eprintln!("error: 无法写 {}: {e}", target.path.display());
                            failures += 1;
                        }
                    }
                } else {
                    use std::io::Write;
                    if let Err(e) = std::io::stdout().write_all(bytes.as_bytes()) {
                        eprintln!("error: 无法写 stdout: {e}");
                        failures += 1;
                    }
                }
            }
            None => failures += 1,
        }
    }
    if failures > 0 {
        return exit::DIAGNOSED;
    }
    if check_only && changed > 0 {
        println!("{changed} file(s) are not canonical");
        return exit::DIAGNOSED;
    }
    if !to_stdout {
        println!("{changed} file(s) formatted");
    }
    exit::OK
}

struct FmtTarget {
    path: PathBuf,
    display: String,
    opts: crate::fmt::FmtOptions,
}

fn fmt_targets_with_options(paths: &[PathBuf], width: Option<u32>) -> Result<Vec<FmtTarget>, String> {
    let mut out = Vec::with_capacity(paths.len());
    for path in paths {
        let mut opts = crate::fmt::FmtOptions::default();
        let absolute = absolute_fmt_path(path)?;
        let config = nearest_fmt_config(&absolute)?;
        let display = if let Some((root, config)) = &config {
            config.apply_to(&mut opts);
            absolute.strip_prefix(root).unwrap_or(&absolute).to_string_lossy().replace('\\', "/")
        } else {
            path.to_string_lossy().replace('\\', "/")
        };
        if let Some(width) = width {
            opts.max_width = width;
        }
        opts.in_place = false;
        opts.check = false;
        opts.validate().map_err(|message| format!("{}：{message}", path.display()))?;
        out.push(FmtTarget { path: path.clone(), display, opts });
    }
    Ok(out)
}

fn absolute_fmt_path(path: &Path) -> Result<PathBuf, String> {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map_err(|e| format!("无法读取当前目录：{e}"))?.join(path)
    };
    let mut normalized = PathBuf::new();
    for component in joined.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Ok(normalized)
}

fn nearest_fmt_config(path: &Path) -> Result<Option<(PathBuf, crate::fmt::InfyfmtConfig)>, String> {
    let mut dir = absolute_fmt_path(path)?;
    dir.pop();
    loop {
        let candidate = dir.join(".infyfmt");
        match std::fs::read_to_string(&candidate) {
            Ok(text) => {
                let config = crate::fmt::InfyfmtConfig::parse(&text).map_err(|errors| {
                    format!("{}：{}", candidate.display(), errors.join("；"))
                })?;
                return Ok(Some((dir, config)));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("无法读取 {}：{e}", candidate.display())),
        }
        if !dir.pop() {
            return Ok(None);
        }
    }
}

/// What `infy fmt` formats for each path it was given (§13.4/§9.5): a directory contributes every
/// `.infy` under it — the same walk `pkg::discover` starts from for `infy check` (§5.1) — and a file
/// contributes itself. Reading a directory as if it were a source file is what made
/// `infy fmt examples/tour` die on `os error 5` while `infy check examples/tour` passed (F5).
fn fmt_targets(positional: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in positional {
        let path = PathBuf::from(p);
        if path.is_dir() {
            collect_infy(&path, &mut out);
        } else {
            out.push(path);
        }
    }
    out
}

fn collect_infy(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if pkg::dir_is_skipped(&name) {
                continue;
            }
            collect_infy(&p, out);
        } else if name.ends_with(".infy") {
            out.push(p);
        }
    }
    out.sort();
}

fn expand_cmd(positional: &[String], only_macro: Option<String>, stage: Option<String>, only_derive: Option<String>) -> i32 {
    // §6.8 lists `--derive Type`, but `macro_expand` has no per-type filter, so accepting the flag
    // and printing the whole module's expansion would claim a selection that never happened.
    if let Some(t) = only_derive {
        eprintln!(
            "error: `infy expand --derive {t}` 未实现：§6.8 列了这个开关，`macro_expand` 里却没有按类型筛选的入口；\
             拒绝而不是把它当成 module 路径或静默忽略（--stage derive 会展开全部 derive）。"
        );
        return exit::GENERIC;
    }
    let root = match pkg_root(positional) {
        Some(r) => r,
        None => {
            eprintln!("error: 找不到 module 根（§5.1）");
            return exit::GENERIC;
        }
    };
    let mut handler = Handler::default();
    let l = match load(&root, &mut handler) {
        Some(l) => l,
        None => return exit::DIAGNOSED,
    };
    let mut opts = macro_expand::ExpandOptions { only_macro, stage: macro_expand::Stage::All };
    if let Some(s) = stage {
        opts.stage = match s.as_str() {
            "macro" => macro_expand::Stage::Macro,
            "derive" => macro_expand::Stage::Derive,
            _ => macro_expand::Stage::All,
        };
    }
    let text = macro_expand::render_expanded(&l.files, &l.sources, &opts);
    // §6.8: the output must be byte-stable for identical input
    let again = macro_expand::render_expanded(&l.files, &l.sources, &opts);
    if text != again {
        eprintln!("error[E-0091]: infy expand 输出不唯一（§6.8 字节稳定要求）");
        return exit::DIAGNOSED;
    }
    print!("{text}");
    let _ = l.handler.diags.len();
    exit::OK
}

fn mod_cmd(positional: &[String]) -> i32 {
    let sub = positional.first().map(|s| s.as_str()).unwrap_or("");
    let root = match find_module_root(None) {
        Some(r) => r,
        None => {
            eprintln!("error: 找不到 module 根（§5.1）");
            return exit::GENERIC;
        }
    };
    let mut handler = Handler::default();
    let text = match std::fs::read_to_string(root.join(pkg::MANIFEST_NAME)) {
        Ok(t) => t,
        Err(_) => return exit::GENERIC,
    };
    let Some(manifest) = pkg::parse_manifest(&text, pkg::MANIFEST_NAME, &mut handler) else {
        eprint!("{}", handler.render(&handler_empty_sources(&root)));
        return exit::DIAGNOSED;
    };
    match sub {
        "tidy" => {
            // §5.7: MVS over the declared demands; the result is written to MODULE.infy.lock
            let demands: Vec<(String, String)> = manifest.dependencies.iter().filter(|d| !d.is_std).map(|d| (d.module.clone(), d.spec.clone())).collect();
            let mut available: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for d in &demands {
                available.entry(d.0.clone()).or_default().push(d.1.replace('^', ""));
            }
            match pkg::mvs(&demands, &available) {
                Ok(chosen) => {
                    let mut lock = pkg::Lock::default();
                    for (m, v) in &chosen {
                        lock.req.push((m.clone(), v.clone(), None));
                    }
                    for d in &demands {
                        if !chosen.iter().any(|(m, _)| m == &d.0) {
                            let _ = d;
                        }
                    }
                    let path = root.join(pkg::LOCK_NAME);
                    if let Err(e) = std::fs::write(&path, lock.render()) {
                        eprintln!("error: 无法写 {}: {e}", path.display());
                        return exit::PERMISSION;
                    }
                    println!("wrote {} ({} requirement(s))", path.display(), chosen.len());
                    exit::OK
                }
                Err(conflicts) => {
                    for c in conflicts {
                        eprintln!("error[E-0510]: 版本需求不可满足：{c}\n  = help: 放宽 [dependencies] 区间（§5.7 第 3 步）");
                    }
                    exit::DIAGNOSED
                }
            }
        }
        "why" => {
            let want = positional.get(1).cloned().unwrap_or_default();
            let lock_path = root.join(pkg::LOCK_NAME);
            let lock = pkg::Lock::parse(&std::fs::read_to_string(&lock_path).unwrap_or_default());
            let hit = lock.req.iter().filter(|(m, _, _)| m == &want).count();
            if hit == 0 {
                println!("{want}: 不在 MODULE.infy.lock 中");
                return exit::GENERIC;
            }
            println!("{want}: 由 {} 的 [dependencies] 直接要求（§5.7）", manifest.module_path);
            exit::OK
        }
        "verify" => {
            let lock_path = root.join(pkg::LOCK_NAME);
            let lock = pkg::Lock::parse(&std::fs::read_to_string(&lock_path).unwrap_or_default());
            lock.check_against_manifest(&manifest, &mut handler);
            eprint!("{}", handler.render(&handler_empty_sources(&root)));
            if handler.has_errors() {
                return exit::CHECKSUM;
            }
            println!("lock is consistent with the manifest ({} requirement(s))", lock.req.len());
            exit::OK
        }
        other => {
            eprintln!("notice: `infy mod {other}` 尚未实现（download/upgrade/vendor/accept-changes 需要网络与缓存层，§5.10）");
            exit::GENERIC
        }
    }
}

fn toolchain_cmd(positional: &[String]) -> i32 {
    let sub = positional.first().map(|s| s.as_str()).unwrap_or("list");
    let mut found: Vec<(String, String, String)> = Vec::new();
    for (kind, exe, version_args) in [("cc", "gcc", &["-dumpversion"][..]), ("cc", "clang", &["--version"][..]), ("py", "python", &["--version"][..]), ("lua", "lua", &["-v"][..])] {
        if let Some(path) = which(exe) {
            let version = probe_version(&path, version_args);
            found.push((kind.to_string(), path.display().to_string(), version));
        }
    }
    match sub {
        "probe" => {
            if found.is_empty() {
                println!("no A-track or B-track toolchains found on PATH");
                println!("  = help: infy toolchain add cc --path <exe>（§7.6.2）");
                return exit::TOOLCHAIN;
            }
            let mut out = String::from("[[toolchain]]\n");
            for (kind, path, version_str) in &found {
                out.push_str(&format!("kind = \"{kind}\" ; name = \"{path}\" ; version_str = \"{version_str}\"\n"));
            }
            let target = crate::resource_dir().join("TOOLCHAIN.infy.toml");
            println!("probed {} toolchain(s); registry path {}", found.len(), target.display());
            print!("{out}");
            exit::OK
        }
        "list" => {
            if found.is_empty() {
                println!("(none registered on PATH)");
            }
            for (kind, path, version) in &found {
                println!("{kind:6} {version:12} {path}");
            }
            exit::OK
        }
        other => {
            eprintln!("notice: `infy toolchain {other}` 尚未实现（写入 TOOLCHAIN.infy.toml 需要注册表路径策略，§7.6.2/E.4）");
            exit::GENERIC
        }
    }
}

fn which(exe: &str) -> Option<PathBuf> {
    let name = if cfg!(windows) { format!("{exe}.exe") } else { exe.to_string() };
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(&name);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn probe_version(path: &Path, args: &[&str]) -> String {
    let ok = std::process::Command::new(path).args(args).output();
    match ok {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout).to_string();
            let text = if text.trim().is_empty() { String::from_utf8_lossy(&out.stderr).to_string() } else { text };
            text.lines().next().unwrap_or("").chars().take(40).collect::<String>().trim().to_string()
        }
        Err(_) => "unknown".to_string(),
    }
}

fn target_cmd(positional: &[String]) -> i32 {
    const BUILTIN: &[&str] = &[
        "x86_64-pc-windows-msvc",
        "x86_64-pc-windows-gnu",
        "x86_64-unknown-linux-gnu",
        "aarch64-apple-darwin",
        "aarch64-unknown-linux-gnu",
    ];
    match positional.first().map(|s| s.as_str()) {
        Some("list") | None => {
            for t in BUILTIN {
                println!("{t}");
            }
            println!("\n(自定义 triple 必须先在 TOOLCHAIN.infy.toml 注册，否则 E-0601，§7.2)");
            exit::OK
        }
        Some(other) => {
            eprintln!("notice: `infy target {other}` 需要工具链注册表写入（§7.2），尚未实现");
            exit::GENERIC
        }
    }
}

/// §5.8 item 1's shape for a dirhash: `h1:` + standard base64 of the raw 32-byte Merkle root
/// (`sha256::merkle_dirhash` is what produces it). `Err` carries why the string is **undecidable**,
/// which is deliberately not an `E-0560` mismatch — a hash this tool cannot read and a package that
/// was replaced must not print the same line (BACKLOG G28).
fn dirhash_shape(h: &str) -> Result<(), String> {
    let raw = h.strip_prefix("h1:").ok_or_else(|| "前缀不是 `h1:`（§5.8 第 1 项只定义这一种）".to_string())?;
    let bytes = base64::decode(raw).map_err(|e| format!("`h1:` 后面不是合法的标准 base64：{e}"))?;
    if bytes.len() != 32 {
        return Err(format!("`h1:` 解出来是 {} 字节，§5.8 的 Merkle 根是 SHA-256 = 32 字节", bytes.len()));
    }
    Ok(())
}

/// Which `MODULE.infy.lock` an artifact's `.inf sum` gets compared against: the explicit third
/// positional, else the lock of the module the artifact file lives under (§5.1's walk-up), else
/// the one in the current directory. `None` means there is nothing to compare with — and
/// `artifact verify` refuses that instead of calling it a pass.
fn resolve_lock_path(explicit: Option<&String>, artifact_path: &Path) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(PathBuf::from(p));
    }
    if let Some(s) = artifact_path.to_str() {
        if let Some(root) = find_module_root(Some(s)) {
            let p = root.join(pkg::LOCK_NAME);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let cwd = PathBuf::from(pkg::LOCK_NAME);
    if cwd.is_file() {
        Some(cwd)
    } else {
        None
    }
}

/// §5.8 item 2 at stage [10]: every `.inf sum` row is compared against the lock's `dirh` record for
/// the same `package@version`, **and** every lock `dirh` row is looked for in the artifact — one
/// direction alone cannot catch an under-declared dependency set. Returns the report text plus
/// §13.4's exit code (7 = the checksum family; 0 = every row matched, or there was nothing to
/// match, which the text says out loud instead of leaving to the exit code).
///
/// A dirhash this tool cannot even parse is **not** an `E-0560` mismatch: F68 added `E-0571`
/// (D-76) for the shape violation and the ragged `.inf sum` region, keeping “can't read the hash”
/// and “hash differs” on separate lines (BACKLOG G28). `E-0560` stays for real disagreements;
/// `E-0561`/`E-0562` are the sumdb half and stay un-emitted on purpose — the note appended below
/// says why that is not a pass.
fn sum_verify_text(rows: &[artifact::SumRec], region_len: u32, lock: &pkg::Lock, lock_src: &Path) -> (String, i32) {
    const REC: usize = artifact::SUM_REC_BYTES;
    let mut out = String::new();
    let mut fails: Vec<String> = Vec::new();
    if region_len as usize % REC != 0 {
        out.push_str(&format!(
            "error[E-0571]: `.inf sum` 区 {region_len} 字节不是 {REC} 的整数倍 —— 容器里的依赖清单本身坏了，逐行比对没法开始\n  \
             = note: §7.4 定死一行 = `package_pool, version_pool, dirhash_pool` 三个 u32 = {REC} 字节。这是**容器完整性**\
             问题（形态不合法），不计进 E-0560 的“dirhash 不符”，两条别混\n"
        ));
        return (out, exit::CHECKSUM);
    }
    out.push_str(&format!(
        "artifact verify — 产物 `.inf sum` {} 行 vs {} 的 `dirh` {} 条\n",
        rows.len(),
        lock_src.display(),
        lock.dirh.len()
    ));
    for r in rows {
        if let Err(why) = dirhash_shape(&r.dirhash) {
            fails.push(format!(
                "error[E-0571]: {}@{} 的 dirhash `{}` 读不了：{why} —— 本命令**判不了**它，因此也不放行。\n  \
                 = note: 这**不是** E-0560 的“不符”：拿一个比不了的串去报“校验和不匹配”，会把语法错伪装成换包\
                 （BACKLOG G28 要求的两条分离）。§9.7 的 05xx 以 E-0571 专管“dirhash 形态不合法”（F68，D-76）\n",
                r.package, r.version, r.dirhash
            ));
            continue;
        }
        match lock.checksum_of(&r.package, &r.version) {
            None => fails.push(format!(
                "error[E-0560]: 产物记了 {}@{} `{}`，{} 里没有对应的 `dirh` 行 —— 依赖清单比 lock 多\n",
                r.package, r.version, r.dirhash, lock_src.display()
            )),
            Some(h) if h != r.dirhash => fails.push(format!(
                "error[E-0560]: {}@{} 校验和不匹配 —— 产物 `.inf sum` 记 `{}`，{} 记 `{}`\n  \
                 = note: §5.8 第 2 项硬阻断，没有 `--force`；只有人工编辑 lock 再走 `infy mod accept-changes` 二次确认\
                 这一条路\n",
                r.package, r.version, r.dirhash, lock_src.display(), h
            )),
            Some(_) => out.push_str(&format!("  ok   {}@{} {}\n", r.package, r.version, r.dirhash)),
        }
    }
    for (m, v, h) in &lock.dirh {
        if !rows.iter().any(|r| r.package == *m && r.version == *v) {
            fails.push(format!(
                "error[E-0560]: {} 记了 `dirh {m}@{v} {h}`，产物 `.inf sum` 里却没有这一行 —— 依赖清单比 lock 少\n",
                lock_src.display()
            ));
        }
    }
    if rows.is_empty() && lock.dirh.is_empty() {
        out.push_str(
            "  .inf sum 为空、lock 也没有 `dirh` 记录：**0 条依赖，无可校验**\n  \
             = note: 本命令**不声称**校验过任何依赖完整性。阶段 [9] 只在 `MODULE.infy.lock` 存在时才抄出这些行，\
             读不到 lock 时是 `unwrap_or_default()` ⇒ 静默 0 条，所以“空”既可能是真没依赖，也可能是 lock 没生成\
             （BACKLOG F16 说的 tour 空集就是这一格）\n",
        );
    } else if fails.is_empty() {
        out.push_str(&format!("  产物 `.inf sum` 与 lock 的 `dirh` 逐条一致（{} 行）\n", rows.len()));
    }
    out.push_str(
        "  = note: **sumdb 那一面没有比对**：本工具链没有 sumdb 客户端，也没有 §5.8 第 3 项的 inclusion-proof \
         验证器（`lock.sumdb` 的 `tree_head`/`inset`/`proof` 只被 `pkg.rs` 解析、无人校验 = BACKLOG G21），\
         `INFY_NOSUMDB` 与 `[net] nosumdb` 也还没有消费者（G27）。所以 E-0561/E-0562 在这条命令上**永远不会报**——\
         那是“本轮没做”，不是“校验通过”\n",
    );
    for f in &fails {
        out.push_str(f);
    }
    if fails.is_empty() {
        (out, exit::OK)
    } else {
        (out, exit::CHECKSUM)
    }
}

/// §13.4 `infy artifact info|sections|verify <artifact>`: read the §7.4 container back, and (for
/// `verify`) compare its `.inf sum` against `MODULE.infy.lock`. §9.7's 06xx table
/// has no dedicated code for "this file is not an INFY artifact", so the container refusals borrow
/// `E-0605` (ABI/布局不一致) and exit 7 (§13.4 校验和不一致) — recorded as D-32.
fn artifact_cmd(positional: &[String], rest: &[String]) -> i32 {
    // `positional` already excludes the `artifact` word itself (§13.4 dispatch), so [0] is the
    // subcommand and [1] the file.
    let sub = positional.first().map(|s| s.as_str()).unwrap_or("info");
    if !matches!(sub, "info" | "sections" | "verify") {
        eprintln!("error: infy artifact 子命令不认识 `{sub}`（可用：info | sections | verify）");
        return exit::GENERIC;
    }
    let path = match positional.get(1) {
        Some(p) => PathBuf::from(p),
        None => {
            eprintln!("error: infy artifact info|sections|verify <file> [<MODULE.infy.lock>] [--nodes]（§13.4）");
            return exit::GENERIC;
        }
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: 无法读取 {}: {e}", path.display());
            return exit::GENERIC;
        }
    };
    let a = match artifact::read(&bytes, crate::VERSION.ifabi) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error[E-0605]: {} 不是可读的 INFY 产物：{e}", path.display());
            return exit::CHECKSUM;
        }
    };
    if sub == "verify" {
        let lock_src = match resolve_lock_path(positional.get(2), &path) {
            Some(p) => p,
            None => {
                eprintln!(
                    "error: `.inf sum` 要比对的是 `MODULE.infy.lock`（§5.8 第 2 项），产物所在目录往上与当前目录里都没有它。\n  \
                     = note: 没有 lock 就没得比 —— 这一条**不返回 0**，也不把“容器读回来了”当成校验通过。把 lock 作为\
                     第三个位置参数传进来即可。\n"
                );
                return exit::GENERIC;
            }
        };
        let text = match std::fs::read_to_string(&lock_src) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("error: 无法读取 {}: {e}", lock_src.display());
                return exit::GENERIC;
            }
        };
        let lock = pkg::Lock::parse(&text);
        let (report, code) = sum_verify_text(&a.sums(), a.meta.sum.len, &lock, &lock_src);
        print!("{report}");
        println!(
            "  = note: 上面报的是**依赖清单与 lock 的一致性**（§5.8）；容器自身那套（INFYART2 段尾魔数/追加区唯一性、\
             trailer_crc、hdr_ver={}、ifabi={}、区段范围、INFYMETA 记录）是另一件事，读回时已经过了\n",
            artifact::HDR_VER,
            crate::VERSION.ifabi
        );
        return code;
    }
    match sub {
        "info" => {
            print!("{}", artifact::dump_info(&a));
            if rest.contains(&"--nodes".to_string()) {
                print!("{}", artifact::dump_nodes(&a));
            }
        }
        "sections" => {
            print!("{}", artifact::dump_sections(&a));
            println!("string pool ({} 项)", a.pool.len());
        }
        _ => unreachable!("the two accepted subcommands are checked above"),
    }
    println!("  = note: 校验通过项：INFYART2 段尾魔数/追加区唯一性、trailer_crc、hdr_ver={}、ifabi={}、区段范围、INFYMETA 记录",
        artifact::HDR_VER, crate::VERSION.ifabi);
    exit::OK
}

// ---------------------------------------------------------------- §7.8.4 IFBC inspection

/// What `infy ifbc dump|verify` was handed: a §7.4 container whose `.inf ifbc` region carries the
/// B-track module images, or a file that *is* one IFBC module image (a committed `runtime/fixtures`
/// `.bin`, an image written out of stage [6a]).
#[derive(Clone, Debug)]
struct IfbcInput {
    /// The images, in `.inf ifbc` order. Empty when a container's region is empty — which is every
    /// artifact this build produces, because stage [8] has no call channel into the VM (F29).
    images: Vec<Vec<u8>>,
    /// `Some((n_ifbc_modules, region_len))` when the bytes parsed as a §7.4 container.
    container: Option<(u32, u32)>,
}

/// Why the command cannot name a single image to inspect.
#[derive(Debug)]
enum IfbcOpenErr {
    /// Neither reading worked. Both reasons print, so a wrong `--out` path explains itself.
    Neither(String, String),
    /// `.inf ifbc` is non-empty but holds something other than exactly one module: §7.4 defines no
    /// framing across several modules and neither reader implements one, so the command says so
    /// instead of inventing a delimiter (F29; deviation D-45).
    Framing { n: u32, len: u32 },
}

/// Read a file as one of the two accepted shapes. The container is tried first: `artifact::read`
/// only inspects the trailer at end-of-file (D-33), so a bare image is never mistaken for one.
fn classify_ifbc(bytes: &[u8]) -> Result<IfbcInput, IfbcOpenErr> {
    let container = artifact::read(bytes, crate::VERSION.ifabi);
    if let Ok(a) = &container {
        let (n, len) = (a.meta.n_ifbc_modules, a.meta.ifbc.len);
        if len == 0 {
            return Ok(IfbcInput { images: Vec::new(), container: Some((n, len)) });
        }
        if n != 1 {
            return Err(IfbcOpenErr::Framing { n, len });
        }
        return Ok(IfbcInput {
            images: vec![a.region_bytes(a.meta.ifbc).to_vec()],
            container: Some((n, len)),
        });
    }
    match ifbc::decode(bytes) {
        Ok(_) => Ok(IfbcInput { images: vec![bytes.to_vec()], container: None }),
        Err(e) => Err(IfbcOpenErr::Neither(
            container.err().map(|x| x.to_string()).unwrap_or_default(),
            e.to_string(),
        )),
    }
}

/// What `infy ifbc dump|verify` prints for a container whose `.inf ifbc` region is empty. It is a
/// function rather than inline `println!` because the wording is the point: exit 0 here means
/// "nothing to inspect", and the note says so and names F29, so an empty region can never be read
/// as "the artifact's bytecode passed §7.8.3".
fn ifbc_empty_region_text(sub: &str, n: u32) -> String {
    format!(
        "ifbc {sub} — .inf ifbc 为空（{n} 个 B 轨模块 / 区域 0 字节）：没有可{}/§7.8.3 的字节码\n  \
         = note: 阶段 [6a] 已能从 CLI 摄取 `@py` 单元（`infy check` 打 `ingest ok —` 行），缺的是阶段 \
         [8] 通往 IFBC VM 的调用通道，所以含 B 轨单元的 module 在 [8] 就 exit 6、走不到 [9]\
         （BACKLOG F29）。[6a] 今天的镜像由 `runtime/fixtures/ifbc_py_unit.bin` 双侧锁点覆盖，不是这个\
         产物；本命令因此**不声称**校验过任何产物里的 B 轨字节码。\n",
        if sub == "dump" { "反汇编" } else { "校验" }
    )
}

/// The text `infy ifbc dump` writes for one image: the human-readable disassembly, or with
/// `--canonical` the machine-comparable text whose line grammar `runtime/IFBC.md` §6.1 defines and
/// `runtime/infy_ifbc.c` renders from the same bytes. Canonical mode returns that text with **no**
/// header and no decoration, because the committed `.can.txt` fixtures are the C side's rendering
/// and the comparison is a byte diff, not a claim.
fn ifbc_dump_text(image: &[u8], canonical: bool) -> Result<String, String> {
    let m = ifbc::decode(image).map_err(|e| e.to_string())?;
    if canonical {
        m.dump_canonical()
            .map_err(|e| format!("镜像可解码、指令流却不线性（{e}）—— 两侧没有共用文本可差"))
    } else {
        Ok(m.disassemble())
    }
}

/// §7.8.3's six load-time checks for one image, against this side's std host-signature table.
/// `all_errors == false` stops at the first failing function, exactly like the runtime (D.10).
fn ifbc_verify_image(image: &[u8], all_errors: bool) -> Result<Vec<ifbc::VerifyViolation>, String> {
    let m = ifbc::decode(image).map_err(|e| e.to_string())?;
    Ok(ifbc::verify(&m, &ifbc::HostSigTable::std_default(), all_errors))
}

/// The same verdicts as the machine-comparable text: sorted `V <code> f=<func> off=<off>` lines,
/// byte for byte what `infy_ifbc_verify_canonical` renders on the C side (`docs/internals/
/// ifbc-encoding-rust.md` §6). There is no shared text for an image either side cannot load, so
/// that is reported as an error rather than rendered as a partial match.
fn ifbc_verify_canonical_text(images: &[Vec<u8>]) -> Result<String, String> {
    let mut out = String::new();
    for img in images {
        let m = ifbc::decode(img).map_err(|e| e.to_string())?;
        out.push_str(&ifbc::verify_canonical(&m, &ifbc::HostSigTable::std_default()));
    }
    Ok(out)
}

/// §13.4/§7.8.4: `infy ifbc dump|verify <artifact|image> [--canonical] [--all-errors]`.
///
/// §13.4 names the two subcommands and §12.3 makes `infy ifbc dump` a golden-file target, but says
/// nothing about the accepted file shapes, the `--canonical` text or which exit code a §7.8.3
/// rejection carries — those choices are recorded in `docs/spec-deviations.md` D-45.
fn ifbc_cmd(positional: &[String], rest: &[String]) -> i32 {
    let sub = positional.first().map(|s| s.as_str()).unwrap_or("");
    if !matches!(sub, "dump" | "verify") {
        eprintln!("error: infy ifbc 子命令不认识 `{sub}`（可用：dump | verify，§13.4/§7.8.4）");
        return exit::GENERIC;
    }
    let path = match positional.get(1) {
        Some(p) => PathBuf::from(p),
        None => {
            eprintln!("error: infy ifbc dump|verify <artifact|镜像文件>（§13.4）");
            return exit::GENERIC;
        }
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: 无法读取 {}: {e}", path.display());
            return exit::GENERIC;
        }
    };
    let canonical = rest.iter().any(|a| a == "--canonical");
    let all_errors = rest.iter().any(|a| a == "--all-errors");
    let input = match classify_ifbc(&bytes) {
        Ok(i) => i,
        Err(IfbcOpenErr::Neither(art, image)) => {
            eprintln!(
                "error[E-0605]: {} 既不是可读的 §7.4 产物，也不是可解码的 IFBC 镜像。\n  \
                 = 按产物读：{art}\n  = 按镜像读：{image}",
                path.display()
            );
            return exit::CHECKSUM;
        }
        Err(IfbcOpenErr::Framing { n, len }) => {
            eprintln!(
                "error: {} 的 `.inf ifbc` 区有 {len} 字节而 meta.n_ifbc_modules = {n} —— §7.4 没有定义\
                 一个区里多个模块如何分帧，两侧读取器也都没实现，本命令不猜分隔符（BACKLOG F29 / 偏差 D-45）。",
                path.display()
            );
            return exit::GENERIC;
        }
    };
    if input.images.is_empty() {
        // Not a fake pass: the region is empty, so there is no bytecode to disassemble or check.
        let (n, _) = input.container.unwrap_or((0, 0));
        print!("{}", ifbc_empty_region_text(sub, n));
        return exit::OK;
    }
    if sub == "dump" {
        for (i, img) in input.images.iter().enumerate() {
            match ifbc_dump_text(img, canonical) {
                Ok(text) => {
                    if !canonical {
                        println!(
                            "; IFBC 镜像 #{i} —— {} 字节（{}）",
                            img.len(),
                            if input.container.is_some() { "来自 .inf ifbc 区" } else { "裸镜像" }
                        );
                    }
                    use std::io::Write;
                    print!("{text}");
                    let _ = std::io::stdout().flush();
                }
                Err(e) => {
                    println!("R-0704: 镜像 #{i} 无法装载：{e}");
                    println!("ifbc dump FAILED — 镜像 #{i} 不是可反汇编的 IFBC 镜像");
                    return exit::DIAGNOSED;
                }
            }
        }
        return exit::OK;
    }
    let mut blocking = 0usize;
    let mut warnings = 0usize;
    if canonical {
        // stdout stays pure in canonical mode: the text is the diff target against the C side.
        match ifbc_verify_canonical_text(&input.images) {
            Ok(out) => {
                print!("{out}");
                use std::io::Write;
                let _ = std::io::stdout().flush();
                blocking = out.lines().filter(|l| l.starts_with("V R")).count();
                warnings = out.lines().filter(|l| l.starts_with("V W")).count();
            }
            Err(e) => {
                eprintln!(
                    "error: 镜像无法解码（{e}）—— --canonical 只在两侧都能装载的镜像上有共用文本，\
                     这里不渲染半份。"
                );
                return exit::DIAGNOSED;
            }
        }
    } else {
        for (i, img) in input.images.iter().enumerate() {
            let vs = match ifbc_verify_image(img, all_errors) {
                Ok(v) => v,
                Err(e) => {
                    // A module that will not decode never reaches the six items; item 1's static
                    // counterpart is what the loader refused with, so this is a rejection (R-0704),
                    // not a tool error.
                    println!("R-0704: 镜像 #{i} 无法装载：{e}");
                    blocking += 1;
                    continue;
                }
            };
            println!("; §7.8.3 校验 —— 镜像 #{i}（{} 字节，按 func_table 顺序逐函数）", img.len());
            for v in &vs {
                if v.code.starts_with('W') {
                    warnings += 1;
                    if all_errors {
                        println!("  {}", v.render());
                    }
                } else {
                    blocking += 1;
                    println!("{}", v.render());
                }
            }
        }
    }
    // Canonical mode has already written its (pure) text, so the status lines go to stderr there.
    let say = |m: String| {
        if canonical {
            eprintln!("{m}")
        } else {
            println!("{m}")
        }
    };
    if blocking > 0 {
        say(format!(
            "ifbc verify FAILED — {blocking} 条阻断违规（R-07xx）/ {warnings} 条 W-0705\
             （§7.8.3 第 6 项，不阻断）"
        ));
        if !all_errors && !canonical {
            say(String::from(
                "  = note: 按附录 D.10 默认只报首个失败函数，保持与运行时一致；`--all-errors` 一次列全。",
            ));
        }
        return exit::DIAGNOSED;
    }
    say(format!(
        "ifbc verify ok — {} 个镜像通过 §7.8.3 的 1→5 与结构 mandate（{warnings} 条 W-0705 不阻断）",
        input.images.len()
    ));
    say(String::from(
        "  = note: 这是**本侧**装载期校验的结论。它与 C 侧虚拟机不等价（`call.virt`/`call.embed`/\
         `invoke.dynamic` 本侧判 R-0705、`coro.*`/`throw.inf` 的 δ 不同、`W-0705` 粒度不同 —— \
         不可比清单 = 偏差 D-42 (a)–(e)，BACKLOG F26）。两侧一致的只有逐 (code, func, off) 的\
         规范化文本与反汇编文本。",
    ));
    exit::OK
}

// ---------------------------------------------------------------- §12 conformance

/// §13.4's `infy conformance [tests/] [--category X] [--update-golden]` plus §12.5's `--report`.
///
/// The data side is E1's (`conformance::{load_cases, run_case, tally}`); this layer only renders the
/// per-category table and assigns the exit code. §13.4 never gives `conformance` an exit code and
/// never says what a filtered run means, and §12.4 names `--update-golden` without saying what it
/// updates here — those choices are `docs/spec-deviations.md` D-48.
fn conformance_cmd(rest: &[String]) -> i32 {
    let mut root: Option<String> = None;
    let mut category: Option<String> = None;
    let mut update_golden = false;
    let mut authorized = false;
    let mut i = 0;
    while i < rest.len() {
        let a = rest[i].as_str();
        if a == "--report" {
            // §12.5 names the flag; running the suite and printing the per-category report is all
            // this command does, so it is also the behaviour with no flag at all.
        } else if a == "--update-golden" {
            update_golden = true;
        } else if a == "--i-know-this-is-breaking" {
            authorized = true;
        } else if a == "--category" {
            let Some(v) = rest.get(i + 1) else {
                eprintln!("error: `--category` 后面要跟一个 §12 的分类目录名（§13.4）");
                return exit::GENERIC;
            };
            if v.starts_with('-') {
                eprintln!("error: `--category` 后面要跟分类目录名，实得 `{v}`");
                return exit::GENERIC;
            }
            category = Some(v.clone());
            i += 1;
        } else if let Some(v) = a.strip_prefix("--category=") {
            category = Some(v.to_string());
        } else if a.starts_with('-') {
            eprintln!(
                "error: `infy conformance` 不认识开关 `{a}`。§13.4 只列了 `[cases/] [--category X] \
                 [--update-golden]`，§12.5 另加 `--report`；没有消费者的开关不会被静默忽略（D-48(f)）。"
            );
            return exit::GENERIC;
        } else if root.is_some() {
            eprintln!("error: `infy conformance` 只接受一个用例根，`{a}` 是第二个位置参数（§13.4）");
            return exit::GENERIC;
        } else {
            root = Some(a.to_string());
        }
        i += 1;
    }
    if update_golden {
        return conformance_update_golden_refused(authorized);
    }
    let dir = root.map(PathBuf::from).unwrap_or_else(conformance::corpus_root);
    let cases = match conformance::load_cases(&dir) {
        Ok(c) => c,
        Err(errs) => {
            // No report at all: printing a rate over the cases that did parse would be the "只报能报的"
            // lie §12.5 is aimed at.
            eprintln!("error: 用例根 {} 加载失败（{} 条格式问题），没有报告可打：", dir.display(), errs.len());
            for e in &errs {
                eprintln!("  {e}");
            }
            return exit::GENERIC;
        }
    };
    if let Some(s) = &category {
        if conformance::CATEGORIES.iter().all(|c| c.slug != *s) {
            let slugs: Vec<&str> = conformance::CATEGORIES.iter().map(|c| c.slug).collect();
            eprintln!("error: `--category {s}` 不是 §12 的分类目录名。可用：{}", slugs.join(", "));
            return exit::GENERIC;
        }
    }
    let ran: Vec<(conformance::Case, conformance::Outcome)> = cases
        .iter()
        .filter(|c| category.as_ref().map(|s| c.category.slug == *s).unwrap_or(true))
        .map(|c| (c.clone(), conformance::run_case(c)))
        .collect();
    if ran.is_empty() {
        // An empty suite is the one shape that reads as "checked and clean" while checking nothing.
        match &category {
            Some(s) => eprintln!("error: 分类 `{s}` 里一条用例都没有（目录在场不等于有用例，D-48(d)）。"),
            None => eprintln!("error: 用例根 {} 里一条用例都没有（§12.5 的通过率没有分母）。", dir.display()),
        }
        return exit::GENERIC;
    }
    let (text, code) = conformance_report_text(&ran, category.as_deref());
    print!("{text}");
    use std::io::Write;
    let _ = std::io::stdout().flush();
    code
}

/// §12.4: "`infy conformance --update-golden` 需要显式授权（写 `--i-know-this-is-breaking`），否则拒绝".
/// The refusal is implemented; the rewrite is not, because this build has nothing inside
/// `conformance/cases/**` to rewrite: §12 forbids changing an existing case's expectation at all, and
/// §12.3's goldens (`.inf meta` + disassembly + `infy ifbc dump`) are the `runtime/fixtures` texts
/// generated by the two per-side writers (D-47(h)). D-48(e).
fn conformance_update_golden_refused(authorized: bool) -> i32 {
    if !authorized {
        eprintln!(
            "error: `infy conformance --update-golden` 被拒绝：§12.4 要求显式授权\
             （`--i-know-this-is-breaking`），因为改动黄金文件等于改语义。"
        );
        return exit::GENERIC;
    }
    eprintln!(
        "error: 已授权，但 `--update-golden` 在本实现里没有可更新的对象，所以仍然拒绝（D-48(e)）：\n  \
         = §12 明令「已有用例的编号与期望不得改变」⇒ `case.toml` 的期望是 append-only，没有「按当前行为重新生成期望」这一档（那等于把实现写成权威）；\n  \
         = §12.3 的黄金文件是 `.inf meta` + 反汇编 + `infy ifbc dump`，本仓库里由两份写入器生成：`runtime/fixtures/*.bin` = Rust 侧 `INFY_REGENERATE_FIXTURE=1`，`.can.txt`/`.ver.txt` = C 侧 `INFY_REGENERATE_CANONICAL=1`，都不在 `conformance/cases/**` 里；\n  \
         = 命令行重新取黄金文本走 `infy ifbc dump --canonical <镜像>`（D2 轮，P22-P24）；真把产物里的 `.inf ifbc` 当黄金还需要阶段 [8] 的执行通道（BACKLOG F29）。\n  \
         = 本轮既不假装更新，也不假装成功。"
    );
    exit::GENERIC
}

/// §12.5's report: one row per declared category — including the empty ones and, on a filtered run,
/// the unrun ones. `conformance::tally` is what guarantees no row can be lost.
fn conformance_report_text(
    ran: &[(conformance::Case, conformance::Outcome)],
    selected: Option<&str>,
) -> (String, i32) {
    let rows = conformance::tally(ran);
    let unrun = |slug: &str| selected.map(|s| s != slug).unwrap_or(false);
    let mut out = String::new();
    out.push_str(&format!(
        "conformance report — §12 用例集 {} 条 / {} 个分类（§12.5：必须输出逐分类通过率，只报总数视为不合规）\n",
        ran.len(),
        conformance::CATEGORIES.len()
    ));
    out.push_str("  运行器 = `infy check` 自己那条链（`cli::check_verdict` = 阶段 [1]-[5] + 干净时的 [6a]），比较面 = 诊断码的排序多重集 + §13.4 退出码（用例格式 = 偏差 D-47）。\n");
    out.push_str("  rate = pass / cases；Blocked 进分母、绝不进分子。req = §12 的数量目标，short = req - cases。\n\n");
    out.push_str(&format!(
        "  {:7}  {:<28} {:>5} {:>5} {:>5} {:>5} {:>5} {:>8} {:>6}   {}\n",
        "table", "slug", "req", "cases", "pass", "fail", "block", "rate", "short", "分类名（§12 原文）"
    ));
    for r in &rows {
        let skipped = unrun(r.category.slug);
        let cases_cell = if skipped { String::from("-") } else { r.cases.to_string() };
        let rate_cell = if skipped {
            String::from("未运行")
        } else {
            conformance_rate(r.pass, r.cases)
        };
        out.push_str(&format!(
            "  {:7}  {:<28} {:>5} {:>5} {:>5} {:>5} {:>5} {:>8} {:>6}   {}",
            r.category.table,
            r.category.slug,
            r.category.required,
            cases_cell,
            r.pass,
            r.fail,
            r.blocked,
            rate_cell,
            r.shortfall(),
            r.category.title
        ));
        if skipped {
            out.push_str("  ← 本轮被 --category 过滤，没跑（不是「没有用例」）");
        } else if r.cases == 0 {
            out.push_str("  ← 空分类：整行都是缺口，空不等于通过");
        } else if r.fail + r.blocked > 0 {
            out.push_str(&format!("  ← 非通过 {} 条", r.fail + r.blocked));
        }
        out.push('\n');
    }
    for table in ["§12.1", "§12.2", "§12.5"] {
        let mut s = [0usize; 4];
        let mut short = 0usize;
        let mut skipped = 0usize;
        let mut declared = 0usize;
        for r in &rows {
            if r.category.table != table {
                continue;
            }
            declared += 1;
            if unrun(r.category.slug) {
                skipped += 1;
                continue;
            }
            s[0] += r.cases;
            s[1] += r.pass;
            s[2] += r.fail;
            s[3] += r.blocked;
            short += r.shortfall();
        }
        out.push_str(&format!(
            "  小计 {table}（{} 个分类 / 声明 {} 个，其中 {skipped} 个未运行）：规范目标 {} · 用例 {} · Pass {} · Fail {} · Blocked {} · 缺口 {}\n",
            declared - skipped,
            declared,
            conformance::required_total(table),
            s[0],
            s[1],
            s[2],
            s[3],
            short
        ));
    }
    let pass: usize = rows.iter().map(|r| r.pass).sum();
    let fail: usize = rows.iter().map(|r| r.fail).sum();
    let blocked: usize = rows.iter().map(|r| r.blocked).sum();
    let short_rows = rows.iter().filter(|r| r.shortfall() > 0).count();
    let req_all: usize = conformance::CATEGORIES.iter().map(|c| c.required).sum();
    out.push_str(&format!(
        "\n  合计：用例 {} · Pass {pass} · Fail {fail} · Blocked {blocked} · 通过率 {} · 规范目标 {req_all}（覆盖 {}，缺口 {}）\n",
        ran.len(),
        conformance_rate(pass, ran.len()),
        ran.len(),
        req_all.saturating_sub(ran.len())
    ));
    let empties: Vec<String> = rows
        .iter()
        .filter(|r| !unrun(r.category.slug) && r.cases == 0)
        .map(|r| format!("{}（缺口 {}）", r.category.slug, r.shortfall()))
        .collect();
    if !empties.is_empty() {
        out.push_str(&format!("  空分类（一条用例都没有，所以 §12 这一行完全没有被检查）：{}\n", empties.join(" · ")));
    }
    let bad: Vec<&(conformance::Case, conformance::Outcome)> =
        ran.iter().filter(|(_, o)| o.status != conformance::Status::Pass).collect();
    if bad.is_empty() {
        out.push_str("\n  非通过用例：0 条。\n");
    } else {
        out.push_str(&format!("\n  非通过用例（{} 条 · Blocked ≠ Pass ≠ Fail）：\n", bad.len()));
        for (c, o) in &bad {
            let defect = match &c.defect {
                Some(d) => d.clone(),
                None => "-（缺构建期工具：§7.7.3/§7.6.2 把工具在场列为前提）".to_string(),
            };
            out.push_str(&format!(
                "    {}  {}  {}  kind={}  {:?}  defect={}\n",
                c.id,
                c.category.slug,
                c.clause,
                c.kind.as_str(),
                o.status,
                defect
            ));
            if let Some(line) = o.detail.lines().next() {
                out.push_str(&format!("        {line}\n"));
            }
        }
    }
    let code = conformance_exit(fail, blocked, short_rows);
    out.push_str(&format!(
        "\n  §12.4：合规率必须 100% 才能声称「INFY v2.0 兼容」⇒ 本轮通过率 {}、覆盖 {} / {req_all} ⇒ **不得声称兼容**。\n",
        conformance_rate(pass, ran.len()),
        ran.len()
    ));
    out.push_str("  退出码（§13.4 从未给 `infy conformance` 分配过，裁定 = 偏差 D-48(a)）：0 = 20 个分类都达到 §12 的规范目标且全通过；2 = 有用例 Fail（实现给出的诊断与规范期望不符）；1 = 其余（有 Blocked、或覆盖不足、或用例集加载/用法错）。\n");
    if let Some(s) = selected {
        out.push_str(&format!(
            "  本轮是 `--category {s}` 的过滤运行：其余 {} 个分类未运行 ⇒ 这份数字不构成任何合规结论，只用于单分类调试（D-48(d)）。\n",
            conformance::CATEGORIES.len() - 1
        ));
    }
    out.push_str(&format!(
        "\nconformance report — {} 条用例：Pass {pass} · Fail {fail} · Blocked {blocked} ⇒ exit {code}\n",
        ran.len()
    ));
    (out, code)
}

/// `n/a` for a category with no cases: 0/0 must never render as 100%.
/// `pub(crate)` because E3's doc lock (`conformance::tests::the_pass_rate_table_in_coverage_md_matches_the_corpus`)
/// re-derives the `rate` column of `docs/coverage.md` from this formatter — a second copy of the
/// rounding would let the report and the documented table disagree on the same shortfall.
pub(crate) fn conformance_rate(pass: usize, cases: usize) -> String {
    if cases == 0 {
        String::from("n/a")
    } else {
        format!("{:.1}%", 100.0 * pass as f64 / cases as f64)
    }
}

/// D-48(a). A `0` here is a claim about the whole §12 suite, so it requires the suite to *be* the
/// suite: every declared category at its `required` count, no Fail, no Blocked.
fn conformance_exit(fail: usize, blocked: usize, categories_short: usize) -> i32 {
    if fail > 0 {
        exit::DIAGNOSED
    } else if blocked > 0 || categories_short > 0 {
        exit::GENERIC
    } else {
        exit::OK
    }
}

fn clean_cmd(cache: bool) -> i32 {
    let root = find_module_root(None).unwrap_or_else(|| PathBuf::from("."));
    let build = root.join(".infy-build");
    if build.exists() {
        if let Err(e) = std::fs::remove_dir_all(&build) {
            eprintln!("error: 无法删除 {}: {e}", build.display());
            return exit::PERMISSION;
        }
        println!("removed {}", build.display());
    } else {
        println!("nothing to clean in {}", build.display());
    }
    if cache {
        println!("--cache: 缓存目录是 {}（§5.10）。为避免误删，本命令只报告路径，不删除；确认后可手工删除。", crate::cache_root().display());
    }
    exit::OK
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(args: &[&str]) -> Vec<String> {
        let mut v = vec!["infy".to_string()];
        v.extend(args.iter().map(|s| s.to_string()));
        v
    }

    fn init_test_dir(label: &str) -> PathBuf {
        static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("scratch")
            .join("f50-unit")
            .join(format!("{label}-{}-{}", std::process::id(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).expect("init test directory");
        dir
    }

    fn manifest_module_path(dir: &Path) -> String {
        let text = std::fs::read_to_string(dir.join(pkg::MANIFEST_NAME)).expect("generated manifest");
        let mut handler = Handler::default();
        pkg::parse_manifest(&text, &dir.join(pkg::MANIFEST_NAME).display().to_string(), &mut handler)
            .expect("generated manifest parses")
            .module_path
    }

    #[test]
    fn init_creates_the_requested_nested_path_and_preserves_its_module_path() {
        let cwd = init_test_dir("nested");
        assert_eq!(init_at(&["parent/child".to_string()], &cwd), exit::OK);
        let mut entries: Vec<_> = std::fs::read_dir(&cwd).unwrap().map(|e| e.unwrap().file_name()).collect();
        entries.sort();
        assert_eq!(entries, vec![std::ffi::OsString::from("parent")], "init must not create the basename in cwd");
        let dir = cwd.join("parent").join("child");
        assert!(dir.join("cmd").join("child").join("main.infy").is_file());
        assert_eq!(manifest_module_path(&dir), "parent/child");
        let verdict = check_verdict(&dir, &Scope::default()).expect("generated module loads");
        assert_eq!(verdict.exit, exit::OK, "{:?}", verdict.codes);

        let manifest = dir.join(pkg::MANIFEST_NAME);
        let source = dir.join("cmd").join("child").join("main.infy");
        let before = (std::fs::read(&manifest).unwrap(), std::fs::read(&source).unwrap());
        assert_eq!(init_at(&["parent/child".to_string()], &cwd), exit::PERMISSION);
        assert_eq!(before, (std::fs::read(manifest).unwrap(), std::fs::read(source).unwrap()));
    }

    #[test]
    fn init_round_trips_an_absolute_windows_path_through_toml() {
        let cwd = init_test_dir("absolute");
        let dir = cwd.join("absolute");
        let path = dir.display().to_string();
        assert_eq!(init_at(&[path.clone()], &cwd), exit::OK);
        assert!(dir.join(pkg::MANIFEST_NAME).is_file());
        assert_eq!(manifest_module_path(&dir), path);
    }

    #[test]
    fn init_refuses_terminal_paths_and_std_without_creating_entries() {
        let cwd = init_test_dir("refused");
        for path in ["", ".", ".."] {
            assert_eq!(init_at(&[path.to_string()], &cwd), exit::GENERIC, "{path:?}");
        }
        assert_eq!(init_at(&["std/example".to_string()], &cwd), exit::DIAGNOSED);
        assert_eq!(std::fs::read_dir(&cwd).unwrap().count(), 0);
    }

    /// The C4 acceptance strings, read off the real processes in docs/RUNLOG.md cron-10 rather
    /// than written first. `infy run` forwards the program's streams byte-for-byte; the panic
    /// report line is §9.2's own bytes as `infy_rt.c` renders them.
    const TOUR_EXPECTED_STDOUT: &str = "";
    const TOUR_EXPECTED_STDERR: &str = "";
    const PANIC_EXPECTED_STDOUT: &str = "";
    const PANIC_EXPECTED_LINE: &str = "runtime[R-0001]: 整数溢出（`overflow=panic`）";

    #[test]
    fn version_banner_lists_lang_tool_ifabi_ifbc() {
        let b = crate::VERSION.banner();
        assert!(b.contains("INFY-v2.0"), "{b}");
        assert!(b.contains("IFABI"), "{b}");
        assert!(b.contains("IFBC"), "{b}");
    }

    #[test]
    fn unknown_subcommand_is_a_generic_failure() {
        assert_eq!(run(&argv(&["frobnicate"])), exit::GENERIC);
    }

    #[test]
    fn every_non_conformance_command_rejects_an_unknown_option_before_doing_work() {
        for cmd in [
            "init", "check", "build", "run", "test", "fmt", "expand", "mod", "toolchain", "target",
            "artifact", "ifbc", "clean", "bench", "doc", "lib", "ingest", "lsp", "pack", "unpack",
            "install", "sumdb", "database", "help", "version", "--help", "--version",
        ] {
            assert_eq!(
                run(&argv(&[cmd, "--bogus-flag"])),
                exit::GENERIC,
                "`infy {cmd}` must reject the option before touching a module or build output"
            );
        }
        let err = validate_options("check", &opts(&["examples/tour", "--bogus-flag"])).unwrap_err();
        assert!(err.contains("--bogus-flag"), "the error must name the offending option: {err}");
    }

    #[test]
    fn declared_options_are_not_misclassified_as_unknown_and_values_are_required() {
        let expected_flags = [
            "-V", "--version", "-h", "--help", "-w", "--check", "--strict", "--deadlock", "--lenient",
            "-O0", "-O1", "-O2", "-O3", "-Oz", "--reproducible", "--verify-reproducible",
            "--allow-toolchain-drift", "--bench", "--cov", "--cache", "--nodes", "--canonical",
            "--all-errors", "--private", "--off",
        ];
        assert_eq!(FLAG_OPTS, expected_flags, "the accepted flag set must match §13.4 and the wired CLI extensions");
        for flag in expected_flags {
            let cmd = if matches!(flag, "--strict" | "--deadlock" | "--lenient" | "--diag-json") {
                "check"
            } else if matches!(flag, "-w" | "--check") {
                "fmt"
            } else if matches!(flag, "--bench" | "--cov") {
                "test"
            } else if matches!(flag, "--nodes") {
                "artifact"
            } else if matches!(flag, "--canonical" | "--all-errors") {
                "ifbc"
            } else if flag == "--cache" {
                "clean"
            } else if flag == "--private" {
                "doc"
            } else if matches!(flag, "-V" | "--version") {
                "version"
            } else if flag == "--off" {
                "sumdb"
            } else {
                "build"
            };
            assert_eq!(validate_options(cmd, &opts(&[flag])), Ok(()), "known flag `{flag}`");
        }
        for opt in VALUE_OPTS {
            let cmd = match *opt {
                "--as" | "--py" => "ingest",
                "--derive" | "--macro" | "--stage" => "expand",
                "--max-width" => "fmt",
                "--arg" | "--feature" => "run",
                "-o" => "doc",
                _ => "build",
            };
            assert_eq!(validate_options(cmd, &opts(&[opt, "VALUE"])), Ok(()), "known value option `{opt}`");
            let err = validate_options(cmd, &opts(&[opt])).unwrap_err();
            assert!(err.contains(opt) && err.contains("缺少值"), "missing value must name `{opt}`: {err}");
        }
        assert_eq!(validate_options("check", &opts(&["-", "--target=x"])), Err("不认识开关 `--target=x`".to_string()));
        for (cmd, option) in [("fmt", "--target"), ("check", "--arg"), ("build", "--check"), ("fmt", "--strict")] {
            let err = validate_options(cmd, &opts(&[option, "VALUE"])).unwrap_err();
            assert!(err.contains(cmd) && err.contains(option), "wrong-command option must be named: {err}");
        }
    }

    #[test]
    fn conformance_keeps_its_own_option_parser() {
        assert!(validate_options("conformance", &opts(&["--category", "2-lexical"])).is_err());
        assert_eq!(run(&argv(&["conformance", "--category"])), exit::GENERIC);
    }

    #[test]
    fn unimplemented_commands_say_so_and_exit_1() {
        // no fake success: §13.4 exit 1 = generic failure, and the message names the missing stage.
        // `infy test` left this list in the C5 round (§5.9 harness); `infy bench` stayed, because
        // §13.4 has no `bench` subcommand at all — it is `infy test --bench`.
        assert_eq!(run(&argv(&["build"])), exit::GENERIC);
        assert_eq!(run(&argv(&["bench"])), exit::GENERIC);
        assert_eq!(run(&argv(&["doc"])), exit::GENERIC);
    }

    /// §13.4: `--arg K=V` and `--feature f` are listed for `infy run` but have no consumer in this
    /// implementation (`env` is a closed field set without arguments, §4.6, and `[features]` never
    /// reaches §2.2 constraint evaluation from the command line). They must fail loudly, not be
    /// ignored — the check runs before the front end, so this costs no compiler.
    #[test]
    fn run_refuses_flags_it_cannot_honour() {
        assert_eq!(run(&argv(&["run", "--arg", "K=V", "examples/tour"])), exit::GENERIC);
        assert_eq!(run(&argv(&["run", "--feature", "gpu", "examples/tour"])), exit::GENERIC);
    }

    /// §13.4 + §7.4 + §8.2: `infy run examples/tour` runs stages [1]-[9] into a temporary
    /// directory, executes the artifact, and the chain *terminates* — `goto("done")` in node 3's
    /// linkage block moves the focus, so the `goto(+1)` after it never overwrites the target.
    /// Exit 0 (§13.4: success). These three constants are the expected strings the C4 acceptance
    /// asks for; they were read off the real process output (docs/RUNLOG.md cron-10).
    ///
    /// `TOUR_EXPECTED_STDOUT` is empty because **no INFY construct in the codegen subset can write
    /// to stdout yet** — §14.3's tour prints nothing and §7.7.1 item 4 sends B-track `print()` to
    /// the log sink, not to stdout (registered as BACKLOG F19, not hidden). The byte-exact
    /// *forwarding* is pinned by the panic test below. Empty stderr is itself an assertion here:
    /// a container the runtime cannot read prints `artifact rejected: …` / `runtime: no INFY
    /// artifact container …` (§7.4), so this pins "the profile came from `.inf meta`".
    #[test]
    fn run_executes_the_tour_and_exits_zero() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples").join("tour");
        let p = root.to_string_lossy().to_string();
        let out = run_module(&[p], &[], &Scope::default());
        assert_eq!(out.code, exit::OK, "infy run examples/tour: {:?}", String::from_utf8_lossy(&out.program_stderr));
        assert_eq!(String::from_utf8_lossy(&out.program_stdout), TOUR_EXPECTED_STDOUT);
        assert_eq!(String::from_utf8_lossy(&out.program_stderr), TOUR_EXPECTED_STDERR);
    }

    /// F19 (§10.15 / D-80): the first INFY construct that writes stdout. Both the explicit
    /// `std.io.write` spelling and an `import "std/io" as io` alias write raw UTF-8 bytes through
    /// the runtime channel; stdout is asserted byte-exact (no CRLF translation on Windows).
    #[test]
    fn run_forwards_std_io_stdout_bytes_exactly() {
        let src = "#![entry_chain = \"Main\"]\n\npackage embed\n\n                   import \"std/io\" as io;\n\n                   chain Main {\n    emit();\n}\n\n                   fn emit() -> u32 {\n    let a = std.io.write(\"alpha \");\n                       let b = io.write_line(fmt!(\"beta-{}\", 7u32));\n                       match (a) {\n        Ok(_) => 0u32,\n        Err(_) => 1u32,\n    }\n}\n";
        let dir = scratch_module("cli-f19-stdout", "opt_level = 0\n", src);
        let p = dir.to_string_lossy().to_string();
        let out = run_module(&[p], &[], &Scope::default());
        let se = String::from_utf8_lossy(&out.program_stderr);
        assert_eq!(out.code, exit::OK, "std.io program must exit 0; stderr: {se}");
        assert_eq!(
            out.program_stdout,
            b"alpha beta-7\n".to_vec(),
            "stdout must be byte-exact; stderr: {se}"
        );
        assert!(out.program_stderr.is_empty(), "no diagnostics expected: {se}");
    }

    /// F72 second wave (§10.11): `std.fmt.fmt("v={} u={}", 42u32, 7u32)` accepts variadic
    /// operands and lowers to the same runtime formatter as `fmt!`; the result is then written to
    /// stdout through F19's `std.io.write_line`, proving the two increments compose end to end.
    #[test]
    fn run_std_fmt_fmt_variadic_result_through_std_io() {
        let src = "#![entry_chain = \"Main\"]\n\npackage embed\n\n                   chain Main {\n    emit();\n}\n\n                   fn emit() -> u32 {\n                       let s = std.fmt.fmt(\"v={} u={}\", 42u32, 7u32);\n                       let w = std.io.write_line(s);\n                       match (w) {\n        Ok(_) => 0u32,\n        Err(_) => 1u32,\n    }\n}\n";
        let dir = scratch_module("cli-f72-fmt-direct", "opt_level = 0\n", src);
        let p = dir.to_string_lossy().to_string();
        let out = run_module(&[p], &[], &Scope::default());
        let se = String::from_utf8_lossy(&out.program_stderr);
        assert_eq!(out.code, exit::OK, "stderr: {se}");
        assert_eq!(out.program_stdout, b"v=42 u=7\n".to_vec(), "stderr: {se}");
        assert!(out.program_stderr.is_empty(), "no diagnostics expected: {se}");
    }

    /// Direct `std.fmt.fmt` still enforces that the format string slot is present: no args is
    /// E-0900, not a panic in codegen; a missing placeholder operand is fmt's own E-0180 family.
    #[test]
    fn std_fmt_fmt_requires_the_format_string() {
        let dir = scratch_module(
            "cli-f72-fmt-arity",
            "",
            "#![infy_version = \"2.0\"]\n\npackage embed\n\nfn f() { let s = std.fmt.fmt(); }\n",
        );
        let v = check_verdict(&dir, &Scope::default()).expect("module loads");
        assert!(v.codes.contains(&"E-0900".to_string()), "missing format string must be E-0900: {}", v.rendered);
        assert_eq!(v.exit, exit::DIAGNOSED);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// §13.4 exit code 3 = runtime panic, and the report is the §9.2 bytes. `overflow = "panic"`
    /// (§4.4 / UB-003) turns `u32::MAX + 1` in a chain node into `R-0001`; the focus fails, so
    /// `infy_sched_run_until_idle` returns 3 and `infy run` forwards it. A missing `cc` makes the
    /// build step fail this test instead of silently skipping it.
    #[test]
    fn run_forwards_the_program_streams_and_a_runtime_panic_maps_to_exit_3() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("scratch")
            .join("cli-run-boom");
        std::fs::create_dir_all(dir.join("cmd").join("boom")).expect("scratch module dir");
        std::fs::write(
            dir.join(pkg::MANIFEST_NAME),
            "[module]\npath    = \"example/boom\"\nversion = \"0.1.0\"\ninfy    = \"2.0\"\n\n\
             [profile]\noverflow = \"panic\"\nopt_level = 0\n\n[[bin]]\nname = \"boomer\"\npath = \"cmd/boom\"\n",
        )
        .expect("manifest");
        std::fs::write(
            dir.join("cmd").join("boom").join("main.infy"),
            "#![entry_chain = \"Boom\"]\n\npackage boom\n\nchain Boom {\n    tick();\n}\n\n\
             fn tick() -> u32 {\n    let a: u32 = 4294967295u32;\n    a + 1u32\n}\n",
        )
        .expect("source");
        let out = run_module(&[dir.to_string_lossy().to_string()], &[], &Scope::default());
        let err = String::from_utf8_lossy(&out.program_stderr).replace("\r\n", "\n");
        assert_eq!(out.code, exit::RUNTIME, "stderr was: {err}");
        assert_eq!(String::from_utf8_lossy(&out.program_stdout), PANIC_EXPECTED_STDOUT);
        assert!(err.starts_with(PANIC_EXPECTED_LINE), "first §9.2 line must be the panic report: {err}");
        assert!(err.contains("infy_add_u32 overflowed"), "the note names the operation: {err}");
        assert!(err.contains("(node_idx 0)"), "§12.4: the report carries the node: {err}");
    }


    // ---------------------------------------------------------------- §5.9 `infy test`

    /// §5.9/§13.4: `infy test`'s expected strings, read off the real processes in
    /// `docs/RUNLOG.md` cron-11 rather than written first. The harness is generated C writing in
    /// text mode, so the report is compared after `\r\n` → `\n` (same convention as the `run`
    /// tests' §9.2 comparison).
    const TEST_GREEN_REPORT: &str = "test example/ctest/cmd/ctest::calls_work ... ok\n\
                                     test example/ctest/cmd/ctest::result_ok ... ok\n\
                                     test result: 2 passed, 0 failed, 2 total\n";
    const TEST_RED_REPORT: &str = "test example/ctest/cmd/ctest::a_ok ... ok\n\
                                   test example/ctest/cmd/ctest::b_err ... FAILED\n\
                                   test result: 1 passed, 1 failed, 2 total\n";
    const TEST_NO_TESTS_REPORT: &str = "test result: 0 passed, 0 failed, 0 total\n";

    /// A scratch module for `infy test`: one ordinary package plus §5.9's `mod_test.infy`, whose
    /// import path is `example/ctest/cmd/ctest`. `fn main` is there so the *ordinary* build of the
    /// same module is a legal §7.4 artifact and the test build is the only thing under test.
    fn ctest_module(name: &str, sources: &[(&str, &str)]) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("scratch").join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("cmd").join("ctest")).expect("scratch module dir");
        std::fs::write(
            dir.join(pkg::MANIFEST_NAME),
            "[module]\npath    = \"example/ctest\"\nversion = \"0.1.0\"\ninfy    = \"2.0\"\n\n\
             [profile]\noverflow = \"panic\"\nopt_level = 0\n\n[[bin]]\nname = \"ctest\"\npath = \"cmd/ctest\"\n",
        )
        .expect("manifest");
        for (rel, text) in sources {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().expect("parent dir")).expect("source dir");
            std::fs::write(&p, text).expect("source");
        }
        dir
    }

    const CTEST_MOD: &str = "package ctest\n\nfn main() { }\n\npub fn double(x: u32) -> u32 { x + x }\n\nfn work() { }\n";

    /// Same scratch-module builder, with the `[profile] a_track = "unsafe-trusted"` declaration §7.6.6
    /// makes a precondition of using the A track at all (`E-0722` without it).
    fn a_track_module(name: &str, sources: &[(&str, &str)]) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("scratch").join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("cmd").join("ctest")).expect("scratch module dir");
        std::fs::write(
            dir.join(pkg::MANIFEST_NAME),
            "[module]\npath    = \"example/ctest\"\nversion = \"0.1.0\"\ninfy    = \"2.0\"\n\n\
             [profile]\noverflow = \"panic\"\nopt_level = 0\na_track = \"unsafe-trusted\"\n\n[[bin]]\nname = \"ctest\"\npath = \"cmd/ctest\"\n",
        )
        .expect("manifest");
        for (rel, text) in sources {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().expect("parent dir")).expect("source dir");
            std::fs::write(&p, text).expect("source");
        }
        dir
    }

    /// The minimal A-track unit for D3's acceptance. The observable is the C side's own `printf`:
    /// INFY has no construct that writes stdout (F19), while A-track C code legitimately can — so a
    /// printed line proves the unit was compiled, linked into the image **and** called from it.
    /// A chain entry rather than `fn main`, because `emit_driver` gives a chain-less module
    /// `return 1;` without reaching the function.
    const ATRACK_MOD: &str = "#![entry_chain = \"Dec\"]\n\npackage ctest\n\n#[link(name = \"decoder\", static = true, toolchain = \"cc\")]\nextern \"C\" {\n    fn dec_mark(v: u32) -> u32;\n}\n\nchain Dec {\n    step();\n}\n\nfn step() -> u32 {\n    @c(name = \"decoder\") {\n        #include <stdio.h>\n        uint32_t dec_mark(uint32_t v) {\n            printf(\"dec_mark(%u) -> %u\\n\", (unsigned)v, (unsigned)(v + 1u));\n            return v + 1;\n        }\n    }\n    unsafe { dec_mark(41u32) }\n    // infy-safety: dec_mark 只做算术与打印，不持有跨界指针\n}\n";

    /// D3 的验收：一个最小 `@c` 单元被 gcc 编译、链接、在产物里被调通。
    #[test]
    fn an_a_track_unit_is_compiled_linked_and_called() {
        let dir = a_track_module("cli-atrack", &[("cmd/ctest/main.infy", ATRACK_MOD)]);
        let p = dir.to_string_lossy().to_string();
        let out = run_module(&[p], &[], &Scope::default());
        let so = String::from_utf8_lossy(&out.program_stdout).to_string();
        let se = String::from_utf8_lossy(&out.program_stderr).to_string();
        assert_eq!(out.code, exit::OK, "infy run on the A-track module must exit 0\n--- stderr ---\n{se}\n--- stdout ---\n{so}");
        assert_eq!(
            so.replace("\r\n", "\n"),
            "dec_mark(41) -> 42\n",
            "the wrapper must have been called through, from inside the linked image\n--- stdout ---\n{so}\n--- stderr ---\n{se}"
        );
    }

    /// F15 acceptance (§14.2 + §10.11): the `describe` sample — `fmt!` in three match arms, `String`
    /// return — has to survive `infy check` **and** `infy build`, the stage that hands the generated C
    /// to the host `cc`. The three spec tables are the proof that all three arms were lowered; a
    /// parser that swallowed the arms after a macro-call body (F63) used to make this sample report
    /// `E-0070` with no fmt involved at all.
    #[test]
    fn the_14_2_describe_sample_checks_and_builds() {
        let src = "#![infy_version = \"2.0\"]\n\npackage embed\n\n\
             enum Phase { Fetch, Compile, Link, Publish }\n\n\
             struct Job { id: u32, phase: Phase }\n\n\
             fn describe(j: &Job) -> String {\n    match (j.phase) {\n        Phase::Fetch => fmt!(\"fetch #{}\", j.id),\n        Phase::Compile => fmt!(\"compile #{}\", j.id),\n        Phase::Link | Phase::Publish => fmt!(\"late #{}\", j.id),\n    }\n}\n\n\
             fn main() { }\n";
        let dir = scratch_module("cli-fmt-describe", "opt_level = 2\n", src);
        let p = dir.to_string_lossy().to_string();
        assert_eq!(run(&argv(&["check", &p])), exit::OK, "§14.2 的 describe 必须过 infy check");
        assert_eq!(run(&argv(&["build", &p])), exit::OK, "并且必须过 infy build（含宿主 cc）");
        let ci = std::fs::read_to_string(dir.join(".infy-build").join(host_triple()).join("embed.c"))
            .expect("generated C");
        assert_eq!(ci.matches("static const InfyFmtSpec").count(), 3, "每条臂一张表：{ci}");
        assert_eq!(ci.matches("infy_fmt_run(infy_fmt_spec").count(), 3, "{ci}");
        assert!(ci.contains(".kind = FA_U64"), "{ci}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// §7.6.3 项 1/2/4：绑定头与包装 TU 是**编译器产出**，落在 `<build>/a_track/`（§7.6.1 点名的路径），
    /// 且头文件里的包装原型必须与 `ci.c` 调用的符号逐字符相同 —— 不一致是**链接期**错误，
    /// 任何一侧的单测都看不见（`docs/spec-deviations.md` D-46(a)）。
    #[test]
    fn the_build_writes_the_binding_header_and_the_wrapper_unit() {
        let dir = a_track_module("cli-atrack-files", &[("cmd/ctest/main.infy", ATRACK_MOD)]);
        let p = dir.to_string_lossy().to_string();
        // `cli::run` takes the whole argv including argv[0].
        let code = run(&["infy".to_string(), "build".to_string(), p]);
        assert_eq!(code, exit::OK, "infy build must accept the A-track module");
        let at = dir.join(".infy-build").join(host_triple()).join("a_track");
        let header = std::fs::read_to_string(at.join("infy_binding.h")).unwrap_or_else(|e| panic!("{}: {e}", at.display()));
        let unit = std::fs::read_to_string(at.join("decoder.c")).expect("a_track/decoder.c");
        let ci = std::fs::read_to_string(dir.join(".infy-build").join(host_triple()).join("ctest.c")).expect("generated C");
        // 头文件里两半都在：用户必须定义的符号 + 包装符号。
        assert!(header.contains("uint32_t dec_mark(uint32_t v);"), "{header}");
        // §7.6.1：用户源码逐字节进 a_track/<name>.c。
        assert!(unit.contains("printf(\"dec_mark(%u) -> %u"), "{unit}");
        assert!(unit.contains("#include \"infy_binding.h\""), "{unit}");
        // 同一份包装符号：头、包装本体、生成码的调用点三处必须一字不差。
        let (_, after) = unit.split_once("uint32_t infy_e_dec_mark_").unwrap_or_else(|| panic!("{unit}"));
        let (hash, _) = after.split_once("(uint32_t v)").unwrap_or_else(|| panic!("{unit}"));
        let sym = format!("infy_e_dec_mark_{hash}");
        assert!(header.contains(&sym), "the header must declare {sym}:\n{header}");
        assert!(ci.contains(&format!("extern uint32_t {sym}")), "the generated C must declare {sym}:\n{ci}");
        assert!(ci.contains(&format!("{sym}(UINT32_C(41))")), "and call it:\n{ci}");
    }

    /// §7.6.1: `#[link]` 有块而 `@c` 落空 → `E-0720`，且 `infy check` 以诊断退出码收。
    /// 这一半此前**从未被报过**：`sema` 只查“源码块找不到签名块”那个方向。
    #[test]
    fn a_signature_block_without_a_source_block_is_e0720() {
        let dir = a_track_module(
            "cli-atrack-unpaired",
            &[("cmd/ctest/main.infy", "package ctest\n\n#[link(name = \"decoder\", static = true)]\nextern \"C\" {\n    fn dec_mark(v: u32) -> u32;\n}\n\nfn main() { }\n")],
        );
        let mut h = Handler::default();
        let mut l = load(&dir, &mut h).expect("loads");
        analyse(&mut l);
        let codes: Vec<String> = l.handler.diags.iter().map(|d| d.code.clone()).collect();
        assert!(codes.iter().any(|c| c == "E-0720"), "the other half of §7.6.1 pairing must fire, got {codes:?}");
        let text = l.handler.render(&l.sources);
        assert!(text.contains("decoder") && text.contains("@c"), "{text}");
    }

    /// UB-010: 返回裸指针而不写移交方式 → `E-0723`。这条码在本仓库**此前全仓库零发点**
    /// （`grep -rn "E-0723" src/` 只剩 `codes.rs` 的码表行），所以这一条是 D3 验收里唯一真正空的判据。
    #[test]
    fn a_pointer_return_without_ownership_is_e0723_from_the_cli() {
        let dir = a_track_module(
            "cli-atrack-ownership",
            &[("cmd/ctest/main.infy", "package ctest\n\n#[link(name = \"decoder\", static = true)]\nextern \"C\" {\n    fn dec_open(v: u32) -> *mut u8;\n}\n\n@c(name = \"decoder\") {\n    struct H { int x; };\n    struct H* _dec_open(unsigned v) { (void)v; return 0; }\n}\n\nfn main() { }\n")],
        );
        let mut h = Handler::default();
        let mut l = load(&dir, &mut h).expect("loads");
        analyse(&mut l);
        let hits: Vec<String> = l.handler.diags.iter().filter(|d| d.code == "E-0723").map(|d| d.title.clone()).collect();
        assert_eq!(hits.len(), 1, "exactly one UB-010 finding, got {hits:?}");
        assert_eq!(l.handler.exit_code(), exit::DIAGNOSED, "E-0723 must be a blocking diagnostic");
    }

    /// §4.7.5: 调用 A 轨 `extern` 函数不在 `unsafe` 内 → `E-0721`。原来的判据写的是
    /// `self.link_names().iter().any(|_| true)`（等价于“模块里存在过任何一个 `#[link]`”），
    /// 这里钉的是修好后的语义：调用点自己决定的那一条。
    #[test]
    fn an_unsafe_less_a_track_call_is_e0721() {
        let dir = a_track_module(
            "cli-atrack-unsafe",
            &[("cmd/ctest/main.infy", "package ctest\n\n#[link(name = \"decoder\", static = true)]\nextern \"C\" {\n    fn dec_mark(v: u32) -> u32;\n}\n\nfn main() {\n    dec_mark(1u32);\n}\n")],
        );
        let mut h = Handler::default();
        let mut l = load(&dir, &mut h).expect("loads");
        analyse(&mut l);
        let codes: Vec<String> = l.handler.diags.iter().map(|d| d.code.clone()).collect();
        assert!(codes.iter().any(|c| c == "E-0721"), "a bare A-track call must be E-0721, got {codes:?}");
    }

    /// §5.9 items 1-2 read against the file set: the `mod_test.infy` file is in the test build and
    /// out of `infy check|build|run`. Asserted on `Loaded` directly, because the `run`/`check`
    /// paths print the same count and must agree with it.
    #[test]
    fn test_files_are_out_of_the_ordinary_build() {
        let dir = ctest_module("cli-test-scope", &[("cmd/ctest/mod.infy", CTEST_MOD), ("cmd/ctest/mod_test.infy", "package ctest\n\n#[test]\nfn one() { work(); }\n")]);
        let mut h = Handler::default();
        let normal = load(&dir, &mut h).expect("the module loads");
        assert_eq!(normal.files.len(), 1, "§5.9: `*_test.infy` is not in the ordinary build");
        assert!(normal.handler.diags.iter().all(|d| d.code != "E-0501"), "one package over two files is legal (§5.1 R2), got {:?}", normal.handler.diags.iter().map(|d| d.code.clone()).collect::<Vec<_>>());
        let mut h2 = Handler::default();
        let scoped = load_scoped(&dir, &mut h2, &Scope { test: true, bench: false }, &host_triple()).expect("test build loads");
        assert_eq!(scoped.files.len(), 2, "§5.9: `infy test` compiles the test file");
        assert_eq!(scoped.scope.test, true, "the scope is recorded on the module");
    }

    /// §5.8 item 1 + §7.3: the dirhash is over the module's **whole** file set, so it must not move
    /// with the build scope. §5.9 keeps `*_test.infy` out of the ordinary build, but the file is
    /// still part of what gets published — and a hash that depended on which command ran would make
    /// the build-id depend on it too.
    #[test]
    fn dirhash_covers_files_the_build_excludes() {
        let dir = ctest_module("cli-test-dirhash", &[("cmd/ctest/mod.infy", CTEST_MOD), ("cmd/ctest/mod_test.infy", "package ctest\n\n#[test]\nfn one() { work(); }\n")]);
        let mut h = Handler::default();
        let normal = load(&dir, &mut h).expect("ordinary build loads");
        let mut h2 = Handler::default();
        let scoped = load_scoped(&dir, &mut h2, &Scope { test: true, bench: false }, &host_triple()).expect("test build loads");
        assert_eq!(normal.files.len(), 1, "the test file is out of the ordinary build");
        assert_eq!(scoped.files.len(), 2, "and in for `infy test`");
        assert_eq!(package_dirhashes(&normal), package_dirhashes(&scoped), "§5.8: same hashes for both scopes");
        assert_eq!(package_dirhashes(&normal).len(), 1, "one package in this module");
    }

    /// §2.2's constraint expression is a second, independent gate on the file set, and it is
    /// checked for every file — including excluded ones, so an unknown name diagnoses instead of
    /// quietly dropping the file. `//infy:build ignore` stays out of both builds, which is what lets
    /// a draft that cannot type-check sit in the tree.
    #[test]
    fn build_constraints_gate_the_file_set_from_the_cli() {
        let dir = ctest_module(
            "cli-test-constraints",
            &[
                ("cmd/ctest/mod.infy", CTEST_MOD),
                ("cmd/ctest/draft.infy", "//infy:build ignore\n\npackage ctest\n\npub fn never(x: NoSuch) -> u32 { x }\n"),
                ("cmd/ctest/gated.infy", "//infy:build test\n\npackage ctest\n\n#[test]\nfn gated() { work(); }\n"),
            ],
        );
        let mut h = Handler::default();
        let normal = load(&dir, &mut h).expect("loads");
        assert_eq!(normal.files.len(), 1, "§2.2: `ignore` is out of every build; `test` is out of this one");
        assert!(!normal.handler.diags.iter().any(|d| d.code.starts_with('E')), "{:?}", normal.handler.diags.iter().map(|d| d.code.clone()).collect::<Vec<_>>());
        let mut h2 = Handler::default();
        let scoped = load_scoped(&dir, &mut h2, &Scope { test: true, bench: false }, &host_triple()).expect("loads");
        assert_eq!(scoped.files.len(), 2, "§2.2: `//infy:build test` is in only for `infy test`");
        assert!(!scoped.handler.diags.iter().any(|d| d.code.starts_with('E')), "{:?}", scoped.handler.diags.iter().map(|d| d.code.clone()).collect::<Vec<_>>());

        let dir2 = ctest_module(
            "cli-test-badconstraint",
            &[
                ("cmd/ctest/mod.infy", CTEST_MOD),
                ("cmd/ctest/odd.infy", "//infy:build riscv\n\npackage ctest\n\npub fn q() -> u32 { 1u32 }\n"),
            ],
        );
        let mut h3 = Handler::default();
        let l3 = load(&dir2, &mut h3).expect("loads");
        assert!(
            l3.handler.diags.iter().any(|d| d.code == "E-0012" && d.title.contains("riscv")),
            "§2.2: an unknown constraint name must be diagnosed, not silently excluded: {:?}",
            l3.handler.diags.iter().map(|d| d.code.clone()).collect::<Vec<_>>()
        );
    }

    /// §5.9 + §13.4: every test passes ⇒ exit 0, and the harness's own report is forwarded
    /// byte-for-byte on stdout (the program's stream stays undiluted, D-35(a)). Empty program
    /// stderr is itself an assertion, as in the `run` tests: an artifact the runtime cannot read,
    /// or a profile it refuses, prints there.
    #[test]
    fn test_build_runs_the_harness_and_exits_zero() {
        let dir = ctest_module(
            "cli-test-green",
            &[
                ("cmd/ctest/mod.infy", CTEST_MOD),
                (
                    "cmd/ctest/mod_test.infy",
                    "package ctest\n\n#[test]\nfn calls_work() { work(); }\n\n#[test]\nfn result_ok() -> Result<u32, u32> { Ok(double(1u32)) }\n",
                ),
            ],
        );
        let out = run_module(&[dir.to_string_lossy().to_string()], &[], &Scope { test: true, bench: false });
        assert_eq!(out.code, exit::OK, "program stderr: {}", String::from_utf8_lossy(&out.program_stderr));
        assert_eq!(String::from_utf8_lossy(&out.program_stdout).replace("\r\n", "\n"), TEST_GREEN_REPORT);
        assert!(out.program_stderr.is_empty(), "§7.4/§9.2: no container or policy complaint, got {:?}", String::from_utf8_lossy(&out.program_stderr));
    }

    /// §13.4: a test that returns `Err` is a *general failure* (1), not a runtime panic (3) — and
    /// the suite still runs the remaining tests, so the report names both verdicts.
    #[test]
    fn a_failing_test_is_exit_1_not_a_panic() {
        let dir = ctest_module(
            "cli-test-red",
            &[
                ("cmd/ctest/mod.infy", CTEST_MOD),
                (
                    "cmd/ctest/mod_test.infy",
                    "package ctest\n\n#[test]\nfn a_ok() -> Result<u32, u32> { Ok(double(1u32)) }\n\n#[test]\nfn b_err() -> Result<u32, u32> { Err(7u32) }\n",
                ),
            ],
        );
        let out = run_module(&[dir.to_string_lossy().to_string()], &[], &Scope { test: true, bench: false });
        assert_eq!(out.code, exit::GENERIC, "§13.4: 1 = a test failed");
        assert_eq!(String::from_utf8_lossy(&out.program_stdout).replace("\r\n", "\n"), TEST_RED_REPORT);
    }

    /// §13.4's 3 = runtime panic, and the C4 lesson repeated: a panic is only visible by *running*
    /// the artifact. `overflow = "panic"` (§4.4) turns `u32::MAX + 1` inside a `#[test]` into
    /// `R-0001`; §4.16 has no catch point outside a focus, so the suite stops — the test that sorts
    /// after the panicking one must not appear in the report, and the §9.2 bytes are forwarded.
    #[test]
    fn a_panic_inside_a_test_is_exit_3_and_stops_the_suite() {
        let dir = ctest_module(
            "cli-test-panic",
            &[
                ("cmd/ctest/mod.infy", CTEST_MOD),
                (
                    "cmd/ctest/mod_test.infy",
                    "#![infy_version = \"2.0\"]\n\npackage ctest\n\n#[test]\nfn a_first() { work(); }\n\n#[test]\nfn m_boom() -> Result<u32, u32> {\n    let a: u32 = 4294967295u32;\n    Ok(a + 1u32)\n}\n\n#[test]\nfn z_after() { work(); }\n",
                ),
            ],
        );
        let out = run_module(&[dir.to_string_lossy().to_string()], &[], &Scope { test: true, bench: false });
        assert_eq!(out.code, exit::RUNTIME, "§13.4: 3 = 运行时 panic");
        let so = String::from_utf8_lossy(&out.program_stdout).replace("\r\n", "\n");
        assert!(so.contains("test example/ctest/cmd/ctest::a_first ... ok\n"), "the suite ran up to the panic: {so}");
        assert!(!so.contains("z_after"), "the tests after the panicking one must not run, and the summary must not be printed: {so}");
        let err = String::from_utf8_lossy(&out.program_stderr).replace("\r\n", "\n");
        assert!(err.starts_with(PANIC_EXPECTED_LINE), "§9.2 report first: {err}");
        assert!(err.contains("infy_add_u32 overflowed"), "the note names the operation: {err}");
    }

    /// §13.4: `--cov` has no consumer (no stage emits §12.4's `-O0` node-table instrumentation), so
    /// it is refused before any compilation happens. A module with no `#[test]` function is *not*
    /// an error: zero tests run and §13.4's 0 comes back — the harness never starts the §7.4 entry,
    /// which the byte-exact report proves (the tour's chain would otherwise print nothing and the
    /// summary would still be the only line).
    #[test]
    fn test_refuses_cov_and_runs_zero_tests_where_there_are_none() {
        assert_eq!(run(&argv(&["test", "--cov", "examples/tour"])), exit::GENERIC);
        let out = run_module(&["examples/tour".to_string()], &[], &Scope { test: true, bench: false });
        assert_eq!(out.code, exit::OK, "no `#[test]` function is success, program stderr: {}", String::from_utf8_lossy(&out.program_stderr));
        assert_eq!(String::from_utf8_lossy(&out.program_stdout).replace("\r\n", "\n"), TEST_NO_TESTS_REPORT);
        assert!(out.program_stderr.is_empty(), "the artifact loaded and its policy came from `.inf meta`: {:?}", String::from_utf8_lossy(&out.program_stderr));
    }

    #[test]
    fn internal_visibility_rule_matches_the_spec_example() {
        assert!(internal_visible("a/b/internal/c", "a/b"));
        assert!(internal_visible("a/b/internal/c", "a/b/d"));
        assert!(!internal_visible("a/b/internal/c", "a/x"));
        assert!(internal_visible("a/b", "a/x"));
    }

    /// §13.4 的位置参数索引（F5 那一族的现场）：`infy artifact info <f>` 里 positional = ["info","f"]，
    /// 不是 ["artifact","info","f"]。缺文件 / 未知子命令 / 非产物三条都要各有其退出码。
    #[test]
    fn artifact_cmd_indexes_positionals_and_refuses_non_artifacts() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("scratch")
            .join("cli-artifact");
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let junk = dir.join("junk.bin");
        std::fs::write(&junk, vec![0u8; 256]).expect("junk");
        let j = junk.to_string_lossy().to_string();
        assert_eq!(artifact_cmd(&["info".to_string(), j.clone()], &[]), exit::CHECKSUM, "非产物 = E-0605/7");
        assert_eq!(artifact_cmd(&["sections".to_string(), j.clone()], &[]), exit::CHECKSUM);
        assert_eq!(artifact_cmd(&["info".to_string()], &[]), exit::GENERIC, "缺文件参数不该被当成路径");
        assert_eq!(artifact_cmd(&["bogus".to_string(), j.clone()], &[]), exit::GENERIC);
        assert_eq!(artifact_cmd(&[], &[]), exit::GENERIC);
        let missing = dir.join("does-not-exist.bin");
        assert_eq!(
            artifact_cmd(&["info".to_string(), missing.to_string_lossy().to_string()], &[]),
            exit::GENERIC,
            "读不到文件是通用失败，不是校验失败"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F71: the Rust reader already refuses both `events` and `rodata` escaping the blob; this locks
    /// in the *command* answer on the same bytes — `infy artifact sections` must reject both shapes
    /// (exit 7 via `E-0605`), not just the `nodes` segment the artifact unit test exercises.
    #[test]
    fn artifact_sections_refuses_events_or_rodata_segment_escaping_the_blob() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("scratch")
            .join("cli-artifact-f71");
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let base = container_with_sums(&[]);
        for (tag, off) in [("events", artifact::meta_off::EVENTS), ("rodata", artifact::meta_off::RODATA)] {
            let mut bytes = base.clone();
            let t = artifact::parse_trailer(&bytes, crate::VERSION.ifabi).expect("valid base trailer");
            let meta_at = t.blob_off as usize + t.meta.off as usize;
            bytes[meta_at + off + 4..meta_at + off + 8].copy_from_slice(&(t.blob_len + 1).to_le_bytes());
            let tr = bytes.len() - artifact::TRAILER_SIZE;
            let crc = crate::btrack::crc32(&bytes[tr..tr + 56]);
            bytes[tr + 56..tr + 60].copy_from_slice(&crc.to_le_bytes());
            let path = dir.join(format!("extend-{tag}.inf"));
            std::fs::write(&path, &bytes).expect("write corrupt artifact");
            assert_eq!(
                artifact_cmd(&["sections".to_string(), path.to_string_lossy().to_string()], &[]),
                exit::CHECKSUM,
                "F71: {tag} 越界必须被 `infy artifact sections` 拒绝"
            );
            assert_eq!(
                artifact_cmd(&["info".to_string(), path.to_string_lossy().to_string()], &[]),
                exit::CHECKSUM,
                "F71: {tag} 越界必须被 `infy artifact info` 拒绝"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---------------------------------------------------------------- §5.8 阶段 [10]：.inf sum ↔ lock

    /// §5.8 item 1's shape: `h1:` + standard base64 of the raw 32-byte Merkle root. `seed` only has
    /// to make two hashes differ, so a repeated byte is enough — this is not a crypto fixture.
    fn dirhash(seed: u8) -> String {
        format!("h1:{}", base64::encode_standard(&[seed; 32]))
    }

    /// Stage [10]'s fixture: a container whose `.inf sum` holds exactly `rows`, assembled by the
    /// production writer — so `infy artifact verify` decodes real bytes rather than a hand-made
    /// struct, and the pool-index triples are the ones under test.
    fn container_with_sums(rows: &[artifact::SumRec]) -> Vec<u8> {
        let content = artifact::Content {
            host_image: b"MZ\0\0\0\0",
            ifabi: crate::VERSION.ifabi,
            opt_level: 2,
            overflow: artifact::OV_PANIC,
            panic_radius: artifact::RADIUS_FOCUS,
            usize_bits: 64,
            fast_math: false,
            lto: 1,
            stack_bytes: 8 * 1024 * 1024,
            focus_stack_bytes: 256 * 1024,
            focus_quota: 1,
            iter_guard_steps: 1 << 32,
            target_triple: "x86_64-pc-windows-gnu",
            build_id: [0xAC; 32],
            platform: "windows",
            lang_version: "2.0",
            source_toolchain: "gcc 14.2.0",
            unreproducible: false,
            ifbc: &[],
            n_ifbc_modules: 0,
            chains: vec![],
            events: vec![],
            nodes: vec![],
            sums: rows.to_vec(),
            resource_keys: vec![],
            env_offsets: vec![],
            entry: None,
        };
        artifact::write(&content).expect("容器写入应成功")
    }

    /// The mapping stage [9] applies to `lock.dirh` (`cli.rs::stage9`); the fixture goes through the
    /// same three lines so a rename on one side cannot silently break the other.
    fn sums_of(lock: &pkg::Lock) -> Vec<artifact::SumRec> {
        lock.dirh
            .iter()
            .map(|(m, v, d)| artifact::SumRec { package: m.clone(), version: v.clone(), dirhash: d.clone() })
            .collect()
    }

    /// `dirh` rows for two packages, in the order §5.8's lock keeps them.
    fn two_dirh() -> Vec<(String, String, String)> {
        vec![
            ("github.com/user/mathx".to_string(), "1.5.0".to_string(), dirhash(1)),
            ("github.com/user/units".to_string(), "0.2.1".to_string(), dirhash(2)),
        ]
    }

    /// F16's data path end to end, with no `cc` involved: lock text → `Lock::parse` → stage [9]'s
    /// mapping → the §7.4 writer → `artifact::read` → `sums()` → the comparison. The middle step is
    /// the one that used to be a write-only dead end — nothing ever read those rows back.
    #[test]
    fn the_dirh_rows_a_lock_renders_are_the_rows_verify_reads_out_of_the_container() {
        let lock = pkg::Lock { dirh: two_dirh(), ..Default::default() };
        let text = lock.render();
        let parsed = pkg::Lock::parse(&text);
        assert_eq!(parsed.dirh.len(), 2, "lock 往返后仍要有两条 dirh");
        let rows = sums_of(&parsed);
        let bytes = container_with_sums(&rows);
        let a = artifact::read(&bytes, crate::VERSION.ifabi).expect("容器读回");
        assert_eq!(a.meta.sum.len as usize, 2 * artifact::SUM_REC_BYTES, "区长度 = 行数 × 12");
        assert_eq!(a.sums(), rows, "三个池索引的三元组必须原样读回");

        let exe = scratch_file("cli-f16-pass.exe", &bytes);
        let lk = scratch_file("cli-f16-pass.lock", text.as_bytes());
        assert_eq!(artifact_cmd(&["verify".to_string(), exe.clone(), lk.clone()], &[]), exit::OK);
        let (report, code) = sum_verify_text(&rows, a.meta.sum.len, &parsed, Path::new(&lk));
        assert_eq!(code, exit::OK);
        assert_eq!(report.matches("  ok   ").count(), 2, "{report}");
        assert!(!report.contains("error[E-0560]"), "{report}");
        assert!(report.contains("逐条一致"), "{report}");
        assert!(report.contains("G21"), "sumdb 那一面没比对必须说出来：{report}");
        let _ = std::fs::remove_file(&exe);
        let _ = std::fs::remove_file(&lk);
    }

    /// §5.8 item 2 的硬阻断本体：同一个 `package@version`，lock 与产物的 dirhash 不同 ⇒ `E-0560` +
    /// exit 7（§13.4 的校验和档），且给出「只有人工编辑 lock + accept-changes」那条路。
    #[test]
    fn verify_reports_e_0560_when_the_lock_and_the_container_disagree_on_a_dirhash() {
        let lock = pkg::Lock { dirh: two_dirh(), ..Default::default() };
        let mut rows = sums_of(&lock);
        rows[1].dirhash = dirhash(9);
        let bytes = container_with_sums(&rows);
        let exe = scratch_file("cli-f16-bad.exe", &bytes);
        let lk = scratch_file("cli-f16-bad.lock", lock.render().as_bytes());
        assert_eq!(artifact_cmd(&["verify".to_string(), exe.clone(), lk.clone()], &[]), exit::CHECKSUM);
        let (report, code) = sum_verify_text(&rows, 2 * artifact::SUM_REC_BYTES as u32, &lock, Path::new(&lk));
        assert_eq!(code, exit::CHECKSUM);
        assert!(report.contains("error[E-0560]"), "{report}");
        assert!(report.contains("校验和不匹配"), "{report}");
        assert!(report.contains("accept-changes"), "{report}");
        assert_eq!(report.matches("  ok   ").count(), 1, "另一条仍然对得上：{report}");
        let _ = std::fs::remove_file(&exe);
        let _ = std::fs::remove_file(&lk);
    }

    /// 两个方向都要查，只查一个方向会漏掉「产物少报依赖」。第二格正是 tour 那一类的空集：`.inf sum`
    /// 一条没有，而 lock 记了两条 —— 这时候报的是不一致，不是「0 条依赖，无可校验」。
    #[test]
    fn verify_compares_both_directions_between_the_sum_rows_and_the_lock() {
        let lock = pkg::Lock { dirh: two_dirh(), ..Default::default() };
        let extra = artifact::SumRec {
            package: "github.com/user/ghost".to_string(),
            version: "9.9.9".to_string(),
            dirhash: dirhash(3),
        };
        let (report, code) = sum_verify_text(&[extra], artifact::SUM_REC_BYTES as u32, &lock, Path::new("MODULE.infy.lock"));
        assert_eq!(code, exit::CHECKSUM);
        assert!(report.contains("比 lock 多"), "{report}");
        assert_eq!(report.matches("比 lock 少").count(), 2, "lock 的两条都没被产物记录：{report}");

        let (report, code) = sum_verify_text(&[], 0, &lock, Path::new("MODULE.infy.lock"));
        assert_eq!(code, exit::CHECKSUM, "空 sum + 非空 lock 是不一致，不是无可校验");
        assert!(!report.contains("0 条依赖"), "{report}");
        assert_eq!(report.matches("比 lock 少").count(), 2, "{report}");
    }

    /// 空集那一格要说人话（BACKLOG 的验收原文就是「0 条依赖，无可校验」）。exit 0 只表示「比对做完且
    /// 没有不一致」，文本必须自己说清这次什么都没比对 —— 照 `ifbc_empty_region_text` 那条先例办。
    #[test]
    fn an_empty_sum_against_an_empty_lock_says_out_loud_that_nothing_was_verified() {
        let lock = pkg::Lock::default();
        let bytes = container_with_sums(&[]);
        let a = artifact::read(&bytes, crate::VERSION.ifabi).expect("容器读回");
        assert_eq!(a.meta.sum.len, 0);
        let exe = scratch_file("cli-f16-empty.exe", &bytes);
        let lk = scratch_file("cli-f16-empty.lock", lock.render().as_bytes());
        assert_eq!(artifact_cmd(&["verify".to_string(), exe.clone(), lk.clone()], &[]), exit::OK);
        let (report, code) = sum_verify_text(&[], a.meta.sum.len, &lock, Path::new(&lk));
        assert_eq!(code, exit::OK);
        assert!(report.contains("0 条依赖，无可校验"), "{report}");
        assert!(report.contains("不声称"), "{report}");
        assert!(!report.contains("逐条一致"), "空集不能写成一致：{report}");
        let _ = std::fs::remove_file(&exe);
        let _ = std::fs::remove_file(&lk);
    }

    /// 读不懂的 dirhash ≠ 校验和不匹配（G28 要求的两条分离）。F68 补上 §9.7 的 `E-0571`
    /// 「dirhash 形态不合法」；它专管形态，仍然不许被报成 `E-0560`。
    #[test]
    fn an_undecidable_dirhash_is_refused_without_being_called_e_0560() {
        let lock = pkg::Lock { dirh: vec![("github.com/user/x".to_string(), "1.0.0".to_string(), dirhash(1))], ..Default::default() };
        for (bad, why) in [
            ("h2:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".to_string(), "前缀"),
            (format!("h1:{}", base64::encode_standard(&[4u8; 31])), "解出来是 31 字节"),
            ("h1:not base64!!".to_string(), "不是合法的标准 base64"),
        ] {
            let rows = vec![artifact::SumRec {
                package: "github.com/user/x".to_string(),
                version: "1.0.0".to_string(),
                dirhash: bad.to_string(),
            }];
            let (report, code) = sum_verify_text(&rows, artifact::SUM_REC_BYTES as u32, &lock, Path::new("MODULE.infy.lock"));
            assert_eq!(code, exit::CHECKSUM, "{bad} 不该放行");
            assert!(report.contains("error[E-0571]:"), "{bad} 必须带形态码 E-0571：{report}");
            assert!(report.contains("判不了"), "{bad}: {report}");
            assert!(report.contains(why), "{bad} 的理由该是「{why}」：{report}");
            // 盯发射形态 `error[E-0560]:` 而不是裸码：这三条自己的免责声明里就写着 E-0560 这个名，
            // 拿子串断言会把「没有误报成校验和不匹配」读成失败。
            assert!(!report.contains("error[E-0560]"), "{bad} 不能被报成校验和不匹配：{report}");
        }
    }

    /// `.inf sum` 区长度不是 12 的整数倍 = 容器坏了，跟 lock 比对还没开始。`sums()` 会把短尾丢掉，
    /// 所以这里必须由区长度自己否掉 —— 否则「少了一行」会被读成「lock 少记了一行」。
    #[test]
    fn a_ragged_sum_region_is_refused_as_container_damage() {
        let lock = pkg::Lock { dirh: two_dirh(), ..Default::default() };
        let rows = sums_of(&lock);
        let (report, code) = sum_verify_text(&rows, 2 * artifact::SUM_REC_BYTES as u32 + 1, &lock, Path::new("MODULE.infy.lock"));
        assert_eq!(code, exit::CHECKSUM);
        assert!(report.contains("error[E-0571]:"), "{report}");
        assert!(report.contains("不是 12 的整数倍"), "{report}");
        assert!(report.contains("容器完整性"), "{report}");
        assert!(!report.contains("error[E-0560]"), "{report}");
        assert!(!report.contains("  ok "), "{report}");
    }

    /// 没有 lock 可比 = 通用失败（exit 1），不是校验通过：§13.4 把 7 留给「不一致」，而这里连比对都
    /// 没开始。显式给了路径却读不到，同样是 1。
    #[test]
    fn verify_refuses_when_there_is_no_lock_to_compare_against() {
        let rows = sums_of(&pkg::Lock { dirh: two_dirh(), ..Default::default() });
        let bytes = container_with_sums(&rows);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("scratch")
            .join("cli-f16-nolock");
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let exe = dir.join("art.exe");
        std::fs::write(&exe, &bytes).expect("写产物");
        assert_eq!(
            artifact_cmd(&["verify".to_string(), exe.to_string_lossy().to_string()], &[]),
            exit::GENERIC,
            "找不到 lock 不能返回 0"
        );
        let missing = dir.join("MODULE.infy.lock");
        assert_eq!(
            artifact_cmd(&["verify".to_string(), exe.to_string_lossy().to_string(), missing.to_string_lossy().to_string()], &[]),
            exit::GENERIC,
            "显式的 lock 路径读不到也不该是 7"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn link_units_are_collected_deterministically() {
        let mut files = BTreeMap::new();
        let mut src = Sources::default();
        let f = src.add("m/a.infy".to_string(), "package a\n\n#[link(name = \"z\", static = true)]\nextern \"C\" { }\n\n#[link(name = \"a\", static = true)]\nextern \"C\" { }\n".to_string());
        let mut h = Handler::default();
        let lexed = lexer::lex_file(&src, f, &mut h);
        files.insert(f, parser::parse(&src, f, &lexed, &mut h));
        let names = collect_link_units(&files);
        assert_eq!(names, vec!["a".to_string(), "z".to_string()], "sorted, not source order (§7.3)");
    }

    // ---------------------------------------------------------------- §7.1 [6a] B 轨摄取

    /// A scratch module under `target/scratch/` (§5.1's shape: manifest + one package directory).
    fn scratch_module(name: &str, manifest_tail: &str, src: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("scratch")
            .join(name);
        std::fs::create_dir_all(dir.join("core").join("embed")).expect("scratch module dir");
        std::fs::write(
            dir.join(pkg::MANIFEST_NAME),
            format!(
                "[module]\npath    = \"example/embed\"\nversion = \"0.1.0\"\ninfy    = \"2.0\"\n\n\
                 [dependencies]\n\"std\" = \"1.0\"\n\n[profile]\noverflow = \"panic\"\n{manifest_tail}"
            ),
        )
        .expect("manifest");
        std::fs::write(dir.join("core").join("embed").join("mod.infy"), src).expect("source");
        dir
    }

    /// §9.6: `[lints]` is not decorative. `W-0002` (missing trailing LF, §2.1) is the smallest
    /// warning a module can produce, so one source under three manifests pins both halves of the
    /// rule: an adjustable entry reaches the handler, and an entry that tries to downgrade an `E-`
    /// is refused out loud as `E-0093` instead of being dropped.
    #[test]
    fn manifest_lints_reach_check_and_a_downgrade_is_refused() {
        let src = "#![infy_version = \"2.0\"]\n\npackage embed\n\nfn main() { }\n";
        let no_final_lf = src.trim_end_matches('\n');
        let plain_dir = scratch_module("cli-lints-plain", "", no_final_lf);
        let allow_dir = scratch_module("cli-lints-allow", "[lints]\nW-0002 = \"allow\"\n", no_final_lf);
        let plain = check_verdict(&plain_dir, &Scope::default()).expect("module loads");
        let allowed = check_verdict(&allow_dir, &Scope::default()).expect("module loads");
        assert_eq!(plain.codes, vec!["W-0002".to_string()], "无 `[lints]`：只有缺尾换行这一条");
        assert_eq!(plain.exit, exit::DIAGNOSED);
        assert!(allowed.codes.is_empty(), "`allow` 必须真的压住它：{:?}", allowed.codes);
        assert_eq!(allowed.exit, exit::OK, "压住唯一一条警告后应当通过");

        let refuse_dir = scratch_module("cli-lints-downgrade", "[lints]\nE-0101 = \"allow\"\n", src);
        let refused = check_verdict(&refuse_dir, &Scope::default()).expect("module loads");
        assert!(refused.codes.contains(&"E-0093".to_string()), "试图降级 `E-` 必须显式报 E-0093：{:?}", refused.codes);
        assert_eq!(refused.exit, exit::DIAGNOSED, "E-0093 是 E 级，不许静默通过");
        for d in [&plain_dir, &allow_dir, &refuse_dir] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// §7.1's stage note: `infy check` runs [6a], so a module with a `@py` unit gets its IFBC image
    /// from the front end — and the image's own function record carries the **INFY-side declared**
    /// table (§7.7.1 rule 1: arity and the return's scalar code), which is what §7.8.3 item 5
    /// later compares a digest against. The declared minor is read off the interpreter this build
    /// finds, because §7.7.3 makes an agreement between the two a precondition, not a coincidence.
    #[test]
    fn check_ingests_a_py_unit_and_keeps_the_declared_table() {
        let py = crate::btrack::find_python().expect("阶段 [6a] 需要构建期 CPython（§7.7.3）");
        let observed = crate::btrack::probe_version(&py).expect("探针应报出解释器版本");
        let minor = observed.split('.').take(2).collect::<Vec<_>>().join(".");
        let dir = scratch_module(
            "cli-6a-py",
            &format!("[b_track]\npy = \"{minor}\"\n"),
            "#![infy_version = \"2.0\"]\n\npackage embed\n\n\
             event normalize(scale: f64, n: u32) -> f64 {\n    @py(scale=scale, n=n) {\n        return scale * 2.0\n    }\n}\n\nfn main() { }\n",
        );
        let (l, _prog, summary, code) =
            frontend(&[dir.to_string_lossy().to_string()], &[], &Scope::default())
                .expect("frontend 应返回结果");
        assert_eq!(code, exit::OK, "该模块在 [1]-[6a] 应是干净的：{summary}");
        assert_eq!(l.embed_images.len(), 1, "一个 @py 单元 = 一份镜像：{:?}", l.embed_images);
        let img = &l.embed_images[0];
        assert_eq!(img.unit, "normalize");
        assert!(!img.image.is_empty(), "阶段 [6a] 必须产出镜像字节");
        assert!(
            img.source_toolchain.starts_with("CPython "),
            "§7.7.3：源工具链串要进 `.inf meta` 与 build-id：{}",
            img.source_toolchain
        );
        let m = crate::ifbc::decode(&img.image).expect("[6a] 的镜像必须可解码");
        assert_eq!(m.funcs.len(), 1, "只有单元自己那一条函数记录（探针按写入的单元名取体）");
        assert_eq!(m.funcs[0].nargs, 2, "§7.7.1 规则 1：形参个数来自 INFY 侧声明");
        assert_eq!(m.funcs[0].ret_sig, 13, "f64 的标量码是 13（`runtime/IFBC.md` §2）");
        assert!(!m.lines.is_empty(), "§7.4：镜像必须带原始语言行映射");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A B-track prefix this build cannot lower is an **explicit** refusal naming that prefix
    /// (`E-0712`), not a unit that quietly vanishes: §7.7.1's ingest table names `luac` for `@lua`
    /// while the probe only drives CPython.
    #[test]
    fn a_lua_unit_is_refused_by_name_and_blocks_the_build() {
        let dir = scratch_module(
            "cli-6a-lua",
            "[b_track]\npy = \"3.14\"\nlua = \"5.4\"\n",
            "#![infy_version = \"2.0\"]\n\npackage embed\n\n\
             event shake(v: f64) -> f64 {\n    @lua(v=v) {\n        return v * 2.0\n    }\n}\n\nfn main() { }\n",
        );
        let (l, _prog, summary, code) =
            frontend(&[dir.to_string_lossy().to_string()], &[], &Scope::default())
                .expect("frontend 应返回结果");
        assert_eq!(code, exit::DIAGNOSED, "未实现的 B 轨前缀必须变红：{summary}");
        assert!(l.embed_images.is_empty(), "被拒绝的前缀不产出镜像：{:?}", l.embed_images);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// §7.7.1 rule 1 with nothing to map: `u128` has no row in §2's closed signature set, so the
    /// table cannot be built and the build stops **naming the item and which part of the table**。
    /// Two shapes, because the parameter refusal and the return refusal are separate branches
    /// (folding either into `dyn`/`()` would be the 假成功 P3 forbids).
    #[test]
    fn a_type_with_no_ifabi_row_stops_the_ingest_by_name() {
        let py = crate::btrack::find_python().expect("阶段 [6a] 需要构建期 CPython（§7.7.3）");
        let observed = crate::btrack::probe_version(&py).expect("探针应报出解释器版本");
        let minor = observed.split('.').take(2).collect::<Vec<_>>().join(".");
        let tail = format!("[b_track]
py = \"{minor}\"
");
        for (name, src, want) in [
            (
                "cli-6a-u128-param",
                "#![infy_version = \"2.0\"]

package embed

                 event widen(v: u128) -> u32 {
    @py(v=v) {
        return 1u32
    }
}

fn main() { }
",
                "形参表",
            ),
            (
                "cli-6a-u128-ret",
                "#![infy_version = \"2.0\"]

package embed

                 event widen(v: u32) -> u128 {
    @py(v=v) {
        return v
    }
}

fn main() { }
",
                "返回类型",
            ),
        ] {
            let dir = scratch_module(name, &tail, src);
            let (l, _prog, summary, code) =
                frontend(&[dir.to_string_lossy().to_string()], &[], &Scope::default())
                    .expect("frontend 应返回结果");
            let text = l.handler.render(&l.sources);
            assert_eq!(code, exit::DIAGNOSED, "{name}：无可表达类型必须变红（{summary}）");
            assert!(text.contains("E-0712"), "{name} 应报 E-0712：{text}");
            assert!(
                text.contains(want) && text.contains("u128"),
                "{name} 的诊断必须点名{want}与 `u128`：{text}"
            );
            assert!(l.embed_images.is_empty(), "{name}：拒绝就没有镜像：{:?}", l.embed_images);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The other half of §7.1's stage note: a module with **no** B-track unit must not touch the
    /// source-language toolchain at all — `examples/tour` is exactly that, and its images list is
    /// empty even on a machine without Python. This is what keeps P6 (运行期零依赖) honest.
    #[test]
    fn a_module_without_embeds_produces_no_images() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples").join("tour");
        let (l, _prog, _summary, code) =
            frontend(&[root.to_string_lossy().to_string()], &[], &Scope::default())
                .expect("frontend 应返回结果");
        assert_eq!(code, exit::OK);
        assert!(l.embed_images.is_empty(), "纯 INFY 模块没有 [6a] 镜像：{:?}", l.embed_images);
    }

    // ------------------------------------------------------- §7.8.4 `infy ifbc dump|verify`

    /// A committed `runtime/fixtures` image (`.bin` = this side's writer output) or text
    /// (`.can.txt`/`.ver.txt` = the **C** side's rendering, written only by
    /// `INFY_REGENERATE_CANONICAL=1`).
    fn fixture_bytes(name: &str) -> Vec<u8> {
        std::fs::read(fixture_path(name)).unwrap_or_else(|e| panic!("runtime/fixtures/{name}: {e}"))
    }

    fn fixture_path(name: &str) -> String {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("runtime")
            .join("fixtures")
            .join(name)
            .to_string_lossy()
            .to_string()
    }

    /// A §7.4 container whose `.inf ifbc` region carries `ifbc` bytes. No real build reaches that
    /// state today (F29: stage [8] refuses an embed body long before [9]), so the artifact side of
    /// `infy ifbc` is pinned by writing the container here.
    fn container_with_ifbc(ifbc: &[u8], n: u32) -> Vec<u8> {
        let content = artifact::Content {
            host_image: b"MZ\0\0\0\0",
            ifabi: crate::VERSION.ifabi,
            opt_level: 2,
            overflow: artifact::OV_PANIC,
            panic_radius: artifact::RADIUS_FOCUS,
            usize_bits: 64,
            fast_math: false,
            lto: 1,
            stack_bytes: 8 * 1024 * 1024,
            focus_stack_bytes: 256 * 1024,
            focus_quota: 1,
            iter_guard_steps: 1 << 32,
            target_triple: "x86_64-pc-windows-gnu",
            build_id: [0xAB; 32],
            platform: "windows",
            lang_version: "2.0",
            source_toolchain: "gcc 14.2.0",
            unreproducible: false,
            ifbc,
            n_ifbc_modules: n,
            chains: vec![],
            events: vec![],
            nodes: vec![],
            sums: vec![],
            resource_keys: vec![],
            env_offsets: vec![],
            entry: None,
        };
        artifact::write(&content).expect("容器写入应成功")
    }

    /// One-off inputs for the command go to `target/scratch/` (gitignored), never into the tree.
    fn scratch_file(name: &str, bytes: &[u8]) -> String {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("scratch");
        std::fs::create_dir_all(&dir).expect("target/scratch");
        let p = dir.join(name);
        std::fs::write(&p, bytes).expect("写 scratch 文件");
        p.to_string_lossy().to_string()
    }

    /// D2's acceptance at the **command** level: `infy ifbc dump --canonical` writes exactly the text
    /// the C loader rendered from the same bytes. D4(3) pinned that inside the C harness and in
    /// `ifbc::tests`; this is the first time the CLI itself is the producer of the diff. Canonical
    /// mode prints no header and no status line, which is what makes stdout byte-comparable.
    #[test]
    fn cli_canonical_dump_equals_the_text_the_c_loader_rendered() {
        for (bin, txt) in [
            ("ifbc_rust_writer.bin", "ifbc_rust_writer.can.txt"),
            ("ifbc_all_ops.bin", "ifbc_all_ops.can.txt"),
            ("ifbc_py_unit.bin", "ifbc_py_unit.can.txt"),
        ] {
            let image = fixture_bytes(bin);
            let want = String::from_utf8(fixture_bytes(txt)).expect("规范化文本是 UTF-8");
            let got = ifbc_dump_text(&image, true).unwrap_or_else(|e| panic!("{bin}: {e}"));
            assert_eq!(want, got, "`infy ifbc dump --canonical {bin}` 不再是 C 侧渲染的那一份文本");
            let path = fixture_path(bin);
            assert_eq!(run(&argv(&["ifbc", "dump", "--canonical", &path])), exit::OK, "{bin}");
        }
    }

    /// The default (human) form is §12.3's golden-file target. It has no cross-language byte lock —
    /// the C dumper is a deliberately different text (D-42) — so what is pinned is that the image
    /// renders and that the rendering depends on the bytes only, which is what a golden file needs.
    #[test]
    fn cli_human_dump_renders_the_module_and_is_deterministic() {
        let image = fixture_bytes("ifbc_py_unit.bin");
        let a = ifbc_dump_text(&image, false).expect("人类可读反汇编");
        let b = ifbc_dump_text(&image, false).expect("人类可读反汇编");
        assert_eq!(a, b, "反汇编文本必须只由镜像字节决定（§12.3 黄金文件）");
        assert!(a.contains("IFBC module"), "{}", a.lines().next().unwrap_or(""));
        assert!(a.contains("normalize"), "单元名必须在反汇编里（§7.7.1）");
        assert!(a.contains("func_table") || a.contains("funcs=1"), "{a}");
        let path = fixture_path("ifbc_py_unit.bin");
        assert_eq!(run(&argv(&["ifbc", "dump", &path])), exit::OK);
    }

    /// §7.8.3's verdicts as CLI output: the canonical form is the C side's `.ver.txt`, byte for byte,
    /// and the clean writer image is clean here too (the C harness asserts the same about its own
    /// render). This is **not** "the two sides' load-time checks are equivalent" — that claim is
    /// barred by F26 / deviation D-42; it is one committed text both sides reproduce.
    #[test]
    fn cli_canonical_verify_equals_the_verdict_text_the_c_loader_rendered() {
        let image = fixture_bytes("ifbc_verify_matrix.bin");
        let got = ifbc_verify_canonical_text(&[image.clone()]).expect("规范化结论");
        let want = String::from_utf8(fixture_bytes("ifbc_verify_matrix.ver.txt")).expect("UTF-8");
        assert_eq!(want, got, "`infy ifbc verify --canonical` 不再是 C 侧渲染的那一份结论文本");
        assert_eq!(got.lines().count(), 10, "{got}");
        let path = fixture_path("ifbc_verify_matrix.bin");
        assert_eq!(run(&argv(&["ifbc", "verify", "--canonical", &path])), exit::DIAGNOSED);
        let clean = fixture_bytes("ifbc_rust_writer.bin");
        assert_eq!(ifbc_verify_canonical_text(&[clean]).expect("干净镜像"), "");
    }

    /// D.10 + §13.4: the default reports only the first failing function (like the runtime),
    /// `--all-errors` lists every one, and a blocking finding is exit 2 (deviation D-45 — §13.4's
    /// list has no code for a load-time rejection).
    #[test]
    fn verify_reports_the_first_finding_by_default_and_all_of_them_with_the_flag() {
        let image = fixture_bytes("ifbc_verify_matrix.bin");
        let renders = |vs: &[ifbc::VerifyViolation]| -> Vec<String> {
            vs.iter().map(|v| v.render()).collect()
        };
        let one = ifbc_verify_image(&image, false).expect("可解码");
        assert_eq!(one.len(), 1, "默认只报首个失败函数：{:?}", renders(&one));
        assert_eq!(one[0].code, "R-0704");
        assert_eq!(one[0].func, 0);
        let all = ifbc_verify_image(&image, true).expect("可解码");
        assert_eq!(
            all.iter().filter(|v| !v.code.starts_with('W')).count(),
            10,
            "{:?}",
            renders(&all)
        );
        assert!(all.iter().all(|v| !v.code.starts_with('W')), "矩阵不该出 W-0705：{:?}", renders(&all));
        for c in ["R-0704", "R-0705", "R-0706", "R-0707", "R-0710", "R-0713"] {
            assert!(all.iter().any(|v| v.code == c), "校验矩阵没覆盖 {c}：{:?}", renders(&all));
        }
        let path = fixture_path("ifbc_verify_matrix.bin");
        assert_eq!(run(&argv(&["ifbc", "verify", &path])), exit::DIAGNOSED);
        assert_eq!(run(&argv(&["ifbc", "verify", "--all-errors", &path])), exit::DIAGNOSED);
    }

    /// F29's visible half, and the premise D2 had to accept: every artifact this build produces has
    /// an empty `.inf ifbc`. Exit 0 means "there is no bytecode here", and the text says exactly
    /// that plus why — so an empty region can never be read as "the artifact passed §7.8.3".
    #[test]
    fn an_artifact_with_an_empty_ifbc_region_is_reported_as_empty() {
        let bytes = container_with_ifbc(&[], 0);
        let input = classify_ifbc(&bytes).expect("空区仍是合法容器");
        assert!(input.images.is_empty(), "空区不该读出镜像：{input:?}");
        assert_eq!(input.container, Some((0, 0)));
        let text = ifbc_empty_region_text("verify", 0);
        assert!(text.contains("0 个 B 轨模块"), "{text}");
        assert!(text.contains("F29") && text.contains("不声称"), "{text}");
        let path = scratch_file("d2-empty.exe", &bytes);
        assert_eq!(run(&argv(&["ifbc", "dump", &path])), exit::OK);
        assert_eq!(run(&argv(&["ifbc", "verify", &path])), exit::OK);
    }

    /// The artifact path of the command is reachable even while real builds cannot fill the region:
    /// a container whose `.inf ifbc` holds exactly one module must inspect **those** bytes. This is
    /// the shape §13.4's `infy ifbc verify runner` example takes once F29 lands.
    #[test]
    fn a_one_module_artifact_is_read_from_the_ifbc_region() {
        let image = fixture_bytes("ifbc_rust_writer.bin");
        let want = String::from_utf8(fixture_bytes("ifbc_rust_writer.can.txt")).expect("UTF-8");
        let bytes = container_with_ifbc(&image, 1);
        let input = classify_ifbc(&bytes).expect("一个模块的容器");
        assert_eq!(input.images, vec![image.clone()], "区里读回的字节必须就是写进去的那一份");
        assert_eq!(input.container, Some((1, image.len() as u32)));
        assert_eq!(ifbc_dump_text(&input.images[0], true).expect("dump"), want);
        assert_eq!(
            ifbc_verify_image(&image, true)
                .expect("verify")
                .iter()
                .filter(|v| !v.code.starts_with('W'))
                .count(),
            0,
            "干净镜像在本侧也不该有阻断结论"
        );
        let path = scratch_file("d2-one-module.exe", &bytes);
        assert_eq!(run(&argv(&["ifbc", "dump", "--canonical", &path])), exit::OK);
        assert_eq!(run(&argv(&["ifbc", "verify", &path])), exit::OK);
    }

    /// §7.4 frames no delimiter for several modules in one region and neither reader implements one,
    /// so a container claiming more than one is refused **by name**: guessing a split would let the
    /// command hand back a clean bill of health for a prefix of the region (deviation D-45).
    #[test]
    fn several_modules_in_one_region_are_refused_by_name() {
        let image = fixture_bytes("ifbc_rust_writer.bin");
        let mut two = image.clone();
        two.extend_from_slice(&image);
        for n in [2u32, 0u32] {
            let bytes = container_with_ifbc(&two, n);
            match classify_ifbc(&bytes) {
                Err(IfbcOpenErr::Framing { n: got, len }) => {
                    assert_eq!(got, n);
                    assert_eq!(len as usize, two.len());
                }
                other => panic!("n_ifbc_modules={n} 必须走 Framing，实际 {other:?}"),
            }
            let path = scratch_file(&format!("d2-{n}modules.exe"), &bytes);
            assert_eq!(run(&argv(&["ifbc", "verify", &path])), exit::GENERIC, "n={n}");
        }
    }

    /// §13.4's codes for the failure modes the spec does not assign: an unrecognisable file keeps
    /// `artifact info`'s borrowing (E-0605 / exit 7, D-32), a bad subcommand or a missing path is 1.
    #[test]
    fn ifbc_refuses_a_file_that_is_neither_and_an_unusable_invocation() {
        let readme = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("README.md");
        let readme = readme.to_string_lossy().to_string();
        assert_eq!(run(&argv(&["ifbc", "dump", &readme])), exit::CHECKSUM);
        assert_eq!(run(&argv(&["ifbc", "frobnicate", &readme])), exit::GENERIC);
        assert_eq!(run(&argv(&["ifbc", "dump"])), exit::GENERIC);
        assert_eq!(
            run(&argv(&["ifbc", "verify", "target/scratch/definitely-not-here-ifbc.bin"])),
            exit::GENERIC
        );
    }

    // -------------------------------------------------------------- E2: §12 conformance report

    /// One row of the report, as printed: `table slug req cases pass fail block rate short 分类名…`.
    fn report_row(text: &str, slug: &str) -> Vec<String> {
        let line = text
            .lines()
            .find(|l| l.starts_with("  §12.") && l.split_whitespace().nth(1) == Some(slug))
            .unwrap_or_else(|| panic!("逐分类表里少了 `{slug}` 这一行（§12.5：必须输出逐分类通过率，只报总数视为不合规）"));
        line.split_whitespace().map(|s| s.to_string()).collect()
    }

    /// §12.5's requirement is per-category, so the command must show all 20 declared rows with the
    /// spec's own target counts — and a category with no cases must not be able to read as a pass.
    #[test]
    fn the_conformance_report_prints_every_declared_category_and_keeps_blocked_out_of_the_numerator() {
        let cases = conformance::load_cases(&conformance::corpus_root()).expect("用例集应能加载");
        let ran: Vec<(conformance::Case, conformance::Outcome)> =
            cases.iter().map(|c| (c.clone(), conformance::run_case(c))).collect();
        let (text, code) = conformance_report_text(&ran, None);
        for cat in conformance::CATEGORIES {
            let cols = report_row(&text, cat.slug);
            assert_eq!(cat.table, cols[0], "{} 的来源表", cat.slug);
            assert_eq!(cat.required.to_string(), cols[2], "{} 的 §12 数量目标", cat.slug);
        }
        for table in ["§12.1", "§12.2", "§12.5"] {
            assert!(text.contains(&format!("小计 {table}")), "少了 {table} 的小计（三张表各有目标数）");
        }
        assert!(text.contains("规范目标 2300"), "合计行没有对回 §12 自己的总数目标");
        let rows = conformance::tally(&ran);
        let empties: Vec<&str> = rows.iter().filter(|r| r.cases == 0).map(|r| r.category.slug).collect();
        assert!(!empties.is_empty(), "用例集若已给 20 个分类都补上了用例，这条 n/a 断言要连同 D-48(c) 一起改");
        for slug in &empties {
            let cols = report_row(&text, slug);
            assert_eq!("0", cols[3], "{slug} 应为空分类");
            assert_eq!("n/a", cols[7], "空分类的通过率必须是 n/a —— 0/0 渲染成 100.0% 或 0.0% 都是谎报");
        }
        for d in ["F34", "F35", "F37"] {
            assert!(text.contains(&format!("defect={d}")), "阻塞用例没有点名 {d}（§12 的缺口要可追）");
        }
        assert!(!text.contains("defect=F36"), "F36 已修，2-lexical-0010 与 6.7-derive-0002 不再挂 Blocked");
        assert!(text.contains("Blocked ≠ Pass ≠ Fail"), "报告没有把 Blocked 与 Pass/Fail 分列");
        assert!(text.contains("不得声称兼容"), "报告里缺了 §12.4 的那句限制");
        let pass: usize = rows.iter().map(|r| r.pass).sum();
        let fail: usize = rows.iter().map(|r| r.fail).sum();
        let blocked: usize = rows.iter().map(|r| r.blocked).sum();
        assert_eq!(0, fail, "用例集里有失败的用例（命令行层的数字，`conformance::tests` 也会红）");
        assert!(pass > 0 && blocked > 0, "Pass/Blocked 的形状变了（{pass}/{blocked}），退出码断言需要一起审");
        assert_eq!(exit::GENERIC, code, "有 Blocked 时 `infy conformance` 绝不能给 0（D-48(a)）");
    }

    /// D-48(a)'s rule pinned apart from the corpus state, so a green-but-incomplete suite can never
    /// turn this test into a licence to exit 0.
    #[test]
    fn conformance_exit_refuses_zero_for_anything_short_of_the_whole_suite() {
        assert_eq!(exit::DIAGNOSED, conformance_exit(1, 0, 0), "有用例 Fail → 2");
        assert_eq!(exit::DIAGNOSED, conformance_exit(1, 5, 3), "Fail 优先于 Blocked");
        assert_eq!(exit::GENERIC, conformance_exit(0, 1, 0), "有 Blocked → 1，不是 0");
        assert_eq!(exit::GENERIC, conformance_exit(0, 0, 1), "全通过但有用例数没达到 §12 目标 → 仍然不是 0");
        assert_eq!(exit::OK, conformance_exit(0, 0, 0), "套件完整且全通过 → 0");
    }

    /// A `--category` run is a debugging aid, not a verdict: the unrun categories show `-`/未运行
    /// rather than 0/100%, and the exit code is never 0.
    #[test]
    fn a_filtered_conformance_run_marks_the_unrun_categories_and_offers_no_verdict() {
        let cases = conformance::load_cases(&conformance::corpus_root()).expect("用例集应能加载");
        let slug = "7.8-ifbc";
        let ran: Vec<(conformance::Case, conformance::Outcome)> = cases
            .iter()
            .filter(|c| c.category.slug == slug)
            .map(|c| (c.clone(), conformance::run_case(c)))
            .collect();
        assert!(!ran.is_empty(), "{slug} 这一分类应该有 E1 搬运来的用例");
        let (text, code) = conformance_report_text(&ran, Some(slug));
        let cols = report_row(&text, slug);
        assert_eq!("0", cols[5], "{slug} 的 Fail 应为 0");
        let other = report_row(&text, "2-lexical");
        assert_eq!("-", other[3], "没跑的分类要打 `-` 而不是 0（0 会被读成「查过了，没有用例」）");
        assert_eq!("未运行", other[7], "没跑的分类不该有通过率");
        assert!(text.contains("不构成任何合规结论"), "过滤运行必须自己声明它不是结论（D-48(d)）");
        assert_eq!(exit::GENERIC, code, "过滤运行永远不给 0：其余分类没跑");
        assert_eq!(exit::GENERIC, run(&argv(&["conformance", "--category", slug])));
    }

    /// §13.4 lists `[cases/] [--category X] [--update-golden]` and nothing else. Every deviation from
    /// that is refused by name, and `--update-golden` refuses even when authorized (D-48(e)).
    #[test]
    fn conformance_refuses_misuse_and_golden_updates_by_name() {
        for args in [
            vec!["conformance", "--category", "2-lexicali"],
            vec!["conformance", "--category"],
            vec!["conformance", "--category", "--report"],
            vec!["conformance", "--json"],
            vec!["conformance", "a", "b"],
            vec!["conformance", "target/scratch/no-such-corpus-e2"],
            vec!["conformance", "--update-golden"],
            vec!["conformance", "--update-golden", "--i-know-this-is-breaking"],
            vec!["conformance", "--update-golden", "--category", "7.8-ifbc"],
        ] {
            let mut v = vec!["infy".to_string()];
            v.extend(args.iter().map(|s| s.to_string()));
            assert_eq!(exit::GENERIC, run(&v), "{args:?}");
        }
    }

    /// The D2/D1(2) lesson, this time for `conformance`: a wired command and the refusal arm can share
    /// an exit code, so the pin has to be the name list itself, not a code.
    #[test]
    fn conformance_is_no_longer_a_refused_command() {
        assert!(!NOT_IMPLEMENTED.contains(&"conformance"), "`infy conformance` 又躺回拒绝臂里了（E2 已接运行器）");
        assert!(NOT_IMPLEMENTED.contains(&"doc"), "拒绝臂本身要留着：doc/lib/lsp 仍未实现");
        let u = usage();
        assert!(u.contains("conformance [cases/]"), "usage() 缺 §13.4 的 conformance 那一行");
        assert!(!u.contains("doc / conformance"), "usage() 仍把 conformance 说成未实现");
    }

    /// D-50(a)：`infy lsp` 的**拒绝形态**是 notice + §13.4 的 1 档。规范面只有 §13.1 的
    /// `infy lsp   Language Server（可选）` 一行，而附录 C-7「仍缺 ④」明写"LSP 的增量诊断与 §9.4
    /// 的逐字节一致性"没有定义 ⇒ 规范先于实现。这条锁的是两个方向：不许哪天变成退出 0 的空
    /// server（假成功），也不许 `usage()` 不再把 lsp 列在未实现行。
    #[test]
    fn lsp_is_refused_out_loud_and_never_as_a_working_server() {
        assert!(NOT_IMPLEMENTED.contains(&"lsp"), "lsp 未实现 ⇒ 必须留在拒绝臂里（D-50(a)）");
        let bare = vec!["infy".to_string(), "lsp".to_string()];
        assert_eq!(exit::GENERIC, run(&bare), "`infy lsp` 走 §13.4 的 1 档");
        let with_dir = vec!["infy".to_string(), "lsp".to_string(), "examples/tour".to_string()];
        assert_eq!(exit::GENERIC, run(&with_dir), "带目录参数也不许假装在服务");
        assert!(
            usage().contains("bench / doc / ingest / sumdb / lsp"),
            "usage() 必须继续把 lsp 列在未实现那一行"
        );
    }

    /// D-50(b) 在 **F40 把绑定面接上之后**的样子：`std.net` 的三条仍是显式拒绝，但理由换成真的那一个。
    /// 这条锁点原先期望的是 `E-0101 未声明的标识符` + `E-0110`，而那是 F40 的假账 —— 任何
    /// `import "std/…"` 都不产生绑定，连有 native 入口的 `std.fs.read_to_str` 也吃同一对码。
    /// 实测（本条）：三条 net 调用各一条 `E-0202`（§5.3 步骤 6「声明了但取不到物」），而同一模块里
    /// `fs.read_to_str(…)` 与 `fs.exists(…)` 一条诊断都不产生。
    #[test]
    fn a_std_package_call_is_refused_and_never_faked() {
        let dir = scratch_module(
            "cli-f4-std",
            "",
            "#![infy_version = \"2.0\"]\n\npackage embed\n\nimport \"std/net\" as net;\nimport \"std/fs\" as fs;\n\n\
             fn main() {\n    let a = net.http_get(\"https://example.com\");\n    let b = net.http_post(\"https://example.com\", \"\");\n    \
             let c = net.websocket_connect(\"wss://example.com\");\n    let d = fs.read_to_str(\"x.txt\");\n    let e = fs.exists(\"x.txt\");\n}\n",
        );
        let v = check_verdict(&dir, &Scope::default()).expect("module loads");
        let es: Vec<String> = v.codes.iter().filter(|c| c.starts_with("E-")).cloned().collect();
        assert_eq!(
            es,
            vec!["E-0202", "E-0202", "E-0202"],
            "net 的三条各一条 E-0202，有 native 的 fs 两条不许跟着报：{}",
            v.rendered
        );
        assert!(
            v.rendered.contains("§10 该行没有运行时入口"),
            "拒绝必须指名理由，不许只剩一个码：{}",
            v.rendered
        );
        assert_eq!(v.exit, exit::DIAGNOSED, "够不到的 std 调用不许被判成通过");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// BACKLOG **F40** 的验收本体：`import "std/fs" as fs;` + 一次 `fs.read_to_str(…)` 的模块在
    /// `infy check` 里 exit **0**。三种写法一起带上，防「只修了 `as` 那一档」：§5.3 的 `as` 改名、
    /// §5.3 的默认名（路径末段）、§5.3 步骤 2 那个不需要导入就存在的 `std` 根（§10 前言：内置虚拟
    /// module）。具名实参 `path:` 一并锁住，因为 §10 的每行都写了参数名。
    #[test]
    fn an_imported_std_package_reaches_check_with_zero_diagnostics() {
        let dir = scratch_module(
            "cli-f40-bind",
            "",
            "#![infy_version = \"2.0\"]\n\npackage embed\n\nimport \"std/fs\" as fs;\nimport \"std/host\";\n\n\
             fn via_names() {\n    let a = fs.read_to_str(\"x.txt\");\n    let b = fs.exists(\"x.txt\");\n    let c = host.query(\"k\");\n}\n\n\
             fn via_root() {\n    let d = std.fs.mkdir_p(\"d\");\n    let e = std.chain.focus_count(\"t\");\n    \
             let f = std.env.tick();\n    let g = std.host.query_str(\"k\");\n    let h = fs.read_to_str(path = \"x.txt\");\n}\n\nfn main() { }\n",
        );
        let v = check_verdict(&dir, &Scope::default()).expect("module loads");
        assert_eq!(v.codes, Vec::<String>::new(), "§10 里有 native 的项现在应当写得出来：{}", v.rendered);
        assert_eq!(v.exit, exit::OK, "F40 的验收是 exit 0，不是「少了几条」");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F40 的另一半：接通绑定面**不等于**什么都通过。九个形状各自单独成模块（一个模块一条真值），
    /// 全部实测 `infy check` exit 2：§10 没有的包（导入面与根写法各一）、§10 该包没有的成员、
    /// §10 写成散文的那一行（带 native 也不从散文里猜签名）、包名当值用、`as _` 不绑定（§5.3 的
    /// blank import），再加 `E-0900` 的 arity 两档与 `E-0110` 的实参类型一档 —— 后三条证明 §10 的
    /// 签名真进了检查，而不是只把名字放进作用域。
    #[test]
    fn the_std_binding_refuses_every_shape_it_cannot_deliver() {
        let cases: Vec<(&str, &str, Vec<&str>)> = vec![
            (
                "cli-f40-unknown-pkg",
                "import \"std/io2\" as io;\n\nfn f() { let a = io.stdout(\"hi\"); }",
                vec!["E-0202", "E-0101", "E-0110"],
            ),
            (
                "cli-f40-io-unknown-member",
                "import \"std/io\" as io;\n\nfn f() { let a = io.stdout(\"hi\"); }",
                vec!["E-0110"],
            ),
            ("cli-f40-root-pkg", "fn f() { let a = std.network.stdout(\"hi\"); }", vec!["E-0202"]),
            (
                "cli-f40-unknown-member",
                "import \"std/fs\" as fs;\n\nfn f() { let a = fs.read_all(\"x\"); }",
                vec!["E-0110"],
            ),
            ("cli-f40-prose-row", "fn f() { let a = std.coll.Vec(1u32); }", vec!["E-0202"]),
            (
                "cli-f40-ns-as-value",
                "import \"std/fs\" as fs;\n\nfn f() { let a = fs; }",
                vec!["E-0110"],
            ),
            (
                "cli-f40-blank-import",
                "import \"std/fs\" as _;\n\nfn f() { let a = fs.exists(\"x\"); }",
                vec!["E-0101", "E-0110"],
            ),
            (
                "cli-f40-missing-arg",
                "import \"std/fs\" as fs;\n\nfn f() { let a = fs.read_to_str(); }",
                vec!["E-0900"],
            ),
            (
                "cli-f40-extra-arg",
                "import \"std/fs\" as fs;\n\nfn f() { let a = fs.read_to_str(\"x\", 1u32); }",
                vec!["E-0900"],
            ),
            ("cli-f40-arg-type", "fn f() { let a = std.host.query(5u32); }", vec!["E-0110"]),
        ];
        for (name, body, want) in cases {
            let dir = scratch_module(
                name,
                "",
                &format!("#![infy_version = \"2.0\"]\n\npackage embed\n\n{body}\n\nfn main() {{ }}\n"),
            );
            let v = check_verdict(&dir, &Scope::default()).expect("module loads");
            let es: Vec<String> = v.codes.iter().filter(|c| c.starts_with("E-")).cloned().collect();
            assert_eq!(es, want, "{name}：期望的拒绝形态变了：{}", v.rendered);
            assert_eq!(v.exit, exit::DIAGNOSED, "{name}：拒绝不许被判成通过");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// F24 (§2.2): a `//infy:build` constraint that is false for every configuration is `W-0003`
    /// and strict mode refuses the build with exit 2 — it must not be silently dropped as "this
    /// host excludes it". The paired satisfiable constraint produces no diagnostic.
    #[test]
    fn unsatisfiable_build_constraint_is_w0003_and_strict_exits_2() {
        let dir = scratch_module(
            "cli-f24-w0003",
            "",
            "#![infy_version = \"2.0\"]\n\npackage embed\n\nfn main() { }\n",
        );
        std::fs::write(
            dir.join("core").join("embed").join("dead.infy"),
            "//infy:build linux && windows\n\npackage embed\n\npub fn dead() { }\n",
        )
        .expect("dead file");
        let v = check_verdict(&dir, &Scope::default()).expect("module loads");
        assert_eq!(v.codes, vec!["W-0003".to_string()], "恒假约束必须打 W-0003：{}", v.rendered);
        assert!(v.rendered.contains("构建约束恒 false"), "消息点明恒假：{}", v.rendered);
        assert_eq!(v.exit, exit::DIAGNOSED, "strict 下 W-0003 必须 exit 2");
        let _ = std::fs::remove_dir_all(&dir);

        let ok_dir = scratch_module(
            "cli-f24-w0003-ok",
            "",
            "#![infy_version = \"2.0\"]\n\npackage embed\n\nfn main() { }\n",
        );
        std::fs::write(
            ok_dir.join("core").join("embed").join("live.infy"),
            "//infy:build linux || windows\n\npackage embed\n\npub fn live() { }\n",
        )
        .expect("live file");
        let ok = check_verdict(&ok_dir, &Scope::default()).expect("module loads");
        assert!(ok.codes.is_empty(), "可满足约束不许误报 W-0003：{:?}", ok.codes);
        assert_eq!(ok.exit, exit::OK);
        let _ = std::fs::remove_dir_all(&ok_dir);

        // W-0003 is a warning, so `[lints]` may explicitly allow it (strict default still exits 2).
        let allow_dir = scratch_module(
            "cli-f24-w0003-allow",
            "[lints]\nW-0003 = \"allow\"\n",
            "#![infy_version = \"2.0\"]\n\npackage embed\n\nfn main() { }\n",
        );
        std::fs::write(
            allow_dir.join("core").join("embed").join("dead.infy"),
            "//infy:build linux && windows\n\npackage embed\n\npub fn dead() { }\n",
        )
        .expect("dead file");
        let allowed = check_verdict(&allow_dir, &Scope::default()).expect("module loads");
        assert!(allowed.codes.is_empty(), "allow 必须压住 W-0003：{:?}", allowed.codes);
        assert_eq!(allowed.exit, exit::OK, "压住 W-0003 后检查应通过");
        let _ = std::fs::remove_dir_all(&allow_dir);
    }

    /// F36: one root cause must produce one diagnostic. Both shapes used to double-report because
    /// two stages each emitted the same code (`union` in lexer + parser; unknown derive trait in
    /// expand + validate_attrs). Pin the exact single-code multiset for both.
    #[test]
    fn duplicate_root_cause_emits_one_diagnostic_for_reserved_and_derive() {
        let dir = scratch_module(
            "cli-f36-reserved",
            "",
            "#![infy_version = \"2.0\"]\n\npackage embed\n\nfn main() { let union = 1u32; }\n",
        );
        let v = check_verdict(&dir, &Scope::default()).expect("module loads");
        assert_eq!(v.codes, vec!["E-0020".to_string()], "union 只许一条 E-0020：{}", v.rendered);
        assert_eq!(v.exit, exit::DIAGNOSED);
        let _ = std::fs::remove_dir_all(&dir);

        let dir = scratch_module(
            "cli-f36-derive",
            "",
            "#![infy_version = \"2.0\"]\n\npackage embed\n\n#[derive(Nope)]\npub enum Phase { Fetch }\n\nfn main() { }\n",
        );
        let v = check_verdict(&dir, &Scope::default()).expect("module loads");
        assert_eq!(v.codes, vec!["E-0410".to_string()], "未知 derive 只许一条 E-0410：{}", v.rendered);
        assert_eq!(v.exit, exit::DIAGNOSED);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// BACKLOG **F10**/**F51** 的端到端那一半：`infy check` 走的这条链（`check_verdict` = 阶段 [1]-[5]）
    /// 必须把两个超宽判别式都拦下来。修前实测：`A = 2^64` 在阶段 [4] `as u64` 回绕成 0、
    /// `A = 2^128` 在解析器就变成"没写判别式"，两条都是 0 诊断 / exit 0。
    #[test]
    fn over_wide_discriminants_stop_check_instead_of_wrapping() {
        let dir = scratch_module(
            "cli-f10-disc",
            "",
            "#![infy_version = \"2.0\"]\n\npackage embed\n\nenum Wide { A = 340282366920938463463374607431768211456, B, C }\n\
             enum Fits { A = 18446744073709551616, B }\n\nfn main() { }\n",
        );
        let v = check_verdict(&dir, &Scope::default()).expect("module loads");
        let es: Vec<String> = v.codes.iter().filter(|c| c.starts_with("E-")).cloned().collect();
        assert_eq!(es, vec!["E-0042", "E-0042"], "两个超宽判别式各一条：{}", v.rendered);
        assert!(
            v.rendered.contains("340282366920938463463374607431768211456"),
            "渲染里要看得见写下的数字本身：{}",
            v.rendered
        );
        assert_eq!(v.exit, exit::DIAGNOSED, "超宽判别式不许被判成通过");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // --------------------------------------------------------------- §13.4 F5：目录参数与选项值

    /// `run()`'s `rest` (the argv without the program name) — what [`split_positional`] reads.
    fn opts(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    /// F5 的根因单独钉住：§13.4 里取值型选项吃掉的那个 token 属于选项，永远不是 `[mod]` 路径。
    #[test]
    fn an_option_value_is_never_read_as_the_module_path() {
        for &opt in VALUE_OPTS {
            assert_eq!(
                split_positional(&opts(&[opt, "VAL", "examples/tour"])),
                vec!["examples/tour".to_string()],
                "`{opt}` 的取值被当成了 positional —— check/fmt/expand 全从这一份列表里取 module 路径"
            );
        }
        // 反向半边：布尔开关不许吃掉下一个 token，否则 `infy fmt --check <dir>` 会把 <dir> 当成它。
        assert_eq!(split_positional(&opts(&["--check", "--deadlock", "dir"])), vec!["dir".to_string()]);
        // `--target=x` 这一族本 CLI 不认（`flag_value` 只比全等 token），所以它也不许吃掉下一个 token。
        assert_eq!(split_positional(&opts(&["--target=x", "dir"])), vec!["dir".to_string()]);
        // 选项出现在末尾、没有值：不能 panic，也不能凭空多出一个 positional。
        assert_eq!(split_positional(&opts(&["dir", "--target"])), vec!["dir".to_string()]);
        // 名单两头钉死，加一项就必须同时回答「它真的从命令行取一个值吗」。
        let mut sorted: Vec<&str> = VALUE_OPTS.to_vec();
        sorted.sort();
        assert_eq!(
            sorted,
            vec![
                "--arg", "--as", "--cc", "--derive", "--diag-json", "--feature", "--macro", "--max-width",
                "--out", "--profile", "--py", "--runtime", "--stage", "--target", "-o"
            ]
        );
    }

    /// 上面那份名单只有在覆盖**全部**取值点时才成立。不靠人记得住：把本文件读回来，取每个
    /// `flag_value`/`opt_value` 调用点的第一个字面量，逐条要求它在 `VALUE_OPTS` 里。
    #[test]
    fn every_option_whose_value_the_cli_reads_is_declared_in_value_opts() {
        // 模式自己拼出来：写成字面量会让本行成为自己的匹配点（扫出 `", "` 这种假名）。
        let readers: Vec<String> = ["flag_value", "opt_value"].iter().map(|n| format!("{n}(")).collect();
        let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("cli.rs"))
            .expect("读得到自己的源码：这条锁的判据就建立在它上面");
        let mut read: Vec<String> = Vec::new();
        for line in text.lines() {
            if line.trim_start().starts_with("fn ") {
                continue; // `fn flag_value(...)` 的定义行不取值
            }
            for pat in readers.iter() {
                let mut from = 0;
                while let Some(i) = line[from..].find(pat.as_str()) {
                    let after = &line[from + i + pat.len()..];
                    let open = after.find('"');
                    let close = open.and_then(|o| after[o + 1..].find('"'));
                    let (Some(o), Some(c)) = (open, close) else { break };
                    read.push(after[o + 1..o + 1 + c].to_string());
                    from += i + pat.len();
                }
            }
        }
        let mut found = read.clone();
        found.sort();
        found.dedup();
        // 逐条相等 = 两头：多一个取值点 ⇒ 红；某个取值点改成不读字面量（锁变弱）⇒ 也红。
        assert_eq!(
            found,
            vec![
                "--cc", "--derive", "--diag-json", "--macro", "--max-width", "--out", "--runtime",
                "--stage", "--target"
            ],
            "取值点和 VALUE_OPTS 的关系变了；扫描实得 {:?}",
            read
        );
        for name in &read {
            assert!(VALUE_OPTS.contains(&name.as_str()), "`{name}` 从命令行取一个值却没声明在 VALUE_OPTS（F5 就是这么复发的）");
        }
    }

    /// F5 的验收本体：三条命令各带**目录**参数，指向同一个 module 时必须给出同一个结论。
    /// 修前实测（docs/RUNLOG.md F5 行）：`fmt --check <dir>` → `无法读取 … 拒绝访问 (os error 5)`
    /// exit 2、`expand --stage macro <dir>` → `找不到 module 根` exit 1、`check --target <T> <dir>`
    /// → `找不到 MODULE.infy.toml` exit 1；下面每一条都跑的是当时那几条命令行。
    ///
    /// 夹具先用 `fmt -w` 让格式化器把它写成自己的不动点，再谈一致 —— 这样这条测试不依赖 §14 导览
    /// 的规范状态（那是 F6，仍未勾）。
    #[test]
    fn a_directory_argument_reaches_check_fmt_and_expand_the_same_way() {
        let dir = scratch_module("cli-f5-dir", "", "#![infy_version = \"2.0\"]\n\npackage embed\n\nfn main() { }\n");
        let p = dir.to_string_lossy().to_string();
        assert_eq!(run(&argv(&["fmt", "-w", &p])), exit::OK, "infy fmt -w <目录>");
        for (label, args) in [
            ("check <dir>", argv(&["check", &p])),
            ("fmt --check <dir>", argv(&["fmt", "--check", &p])),
            ("expand <dir>", argv(&["expand", &p])),
            ("expand --stage macro <dir>", argv(&["expand", "--stage", "macro", &p])),
            ("check --target <T> <dir>", argv(&["check", "--target", &host_triple(), &p])),
            ("fmt --check --max-width 100 <dir>", argv(&["fmt", "--check", "--max-width", "100", &p])),
            (
                "expand --macro any --stage all <dir>",
                argv(&["expand", "--macro", "any", "--stage", "all", &p]),
            ),
        ] {
            assert_eq!(run(&args), exit::OK, "{label}");
        }
        // 指向整个目录与指向目录里那一个文件，fmt 的结论必须相同（§9.5 是逐文件的规则）。
        let file = dir.join("core").join("embed").join("mod.infy");
        assert_eq!(run(&argv(&["fmt", "--check", &file.to_string_lossy()])), exit::OK, "fmt --check <file>");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 目录参数不能是「静默的 0 个文件」：写错的目录、空的目录、不在 module 里的当前目录，都要
    /// 显式失败（硬约束 (d)）。修前三条里后两条报的是 `0 file(s) formatted` + exit 0。
    #[test]
    fn fmt_refuses_an_empty_directory_and_a_missing_module() {
        let empty = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("scratch").join("cli-f5-empty");
        std::fs::create_dir_all(&empty).expect("空目录夹具");
        assert_eq!(
            run(&argv(&["fmt", "--check", &empty.to_string_lossy()])),
            exit::GENERIC,
            "目录里没有 .infy 也要报出来，不能 `0 file(s) formatted` + exit 0"
        );
        // 仓库根不是 INFY module（往上走到盘根都没有 MODULE.infy.toml），所以无参数必须报 §5.1。
        assert_eq!(run(&argv(&["fmt", "--check"])), exit::GENERIC, "不在 module 内时 fmt 要和 check 说同一句话");
        let _ = std::fs::remove_dir_all(&empty);
    }

    #[test]
    fn fmt_without_w_never_writes_and_w_alone_writes() {
        let dir = scratch_module("cli-f44-pair", "", "#![infy_version = \"2.0\"]\n\npackage embed\n\nfn main() { }\n");
        let file = dir.join("core").join("embed").join("mod.infy");
        let original = std::fs::read(&file).expect("夹具可读");
        assert!(original.ends_with(b"fn main() { }\n"));
        assert_eq!(fmt_cmd(&[file.to_string_lossy().into_owned()], false, false, None), exit::OK);
        assert_eq!(std::fs::read(&file).expect("裸 fmt 后仍可读"), original, "裸 fmt 不许写盘");
        assert_eq!(fmt_cmd(&[file.to_string_lossy().into_owned()], true, false, None), exit::OK);
        let formatted = std::fs::read(&file).expect("-w 后可读");
        assert!(formatted.ends_with(b"fn main() {}\n"), "只有 -w 才把源码改成规范字节");
        assert_ne!(formatted, original);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fmt_stdout_mode_refuses_multiple_files_without_writing_any() {
        let dir = scratch_module("cli-f44-multi", "", "#![infy_version = \"2.0\"]\n\npackage embed\n\nfn main() { }\n");
        let first = dir.join("core").join("embed").join("mod.infy");
        let second = dir.join("core").join("embed").join("extra.infy");
        std::fs::write(&second, std::fs::read(&first).expect("夹具可读")).expect("复制夹具");
        let before = std::fs::read(&first).expect("夹具可读");
        let second_before = std::fs::read(&second).expect("第二文件可读");
        assert_eq!(
            fmt_cmd(&[dir.to_string_lossy().into_owned()], false, false, None),
            exit::GENERIC,
            "多文件默认模式必须拒绝，不能把规范源码无分隔拼到 stdout"
        );
        assert_eq!(std::fs::read(&first).expect("拒绝后仍可读"), before);
        assert_eq!(std::fs::read(&second).expect("第二文件仍可读"), second_before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fmt_explicit_non_infy_path_is_skipped_without_writing() {
        let dir = scratch_module("cli-f45-not-infy", "", "");
        let file = dir.join("notes.txt");
        std::fs::write(&file, b"hello").expect("写入非源码夹具");
        assert_eq!(fmt_cmd(&[file.to_string_lossy().into_owned()], false, false, None), exit::OK);
        assert_eq!(fmt_cmd(&[file.to_string_lossy().into_owned()], true, false, None), exit::OK);
        assert_eq!(std::fs::read(&file).expect("跳过后仍可读"), b"hello");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fmt_loads_nearest_infyfmt_and_cli_width_overrides_it() {
        let dir = scratch_module("cli-f45-config", "", "");
        std::fs::write(dir.join(".infyfmt"), b"exclude = [\"gen/**\"]\nmax_width = 80\n").expect("写入配置");
        std::fs::create_dir_all(dir.join("gen").join("deep")).expect("创建排除目录");
        let excluded = dir.join("gen").join("deep").join("x.infy");
        std::fs::write(&excluded, b"not valid source").expect("写入排除夹具");
        let kept = dir.join("core").join("embed").join("mod.infy");
        let targets = fmt_targets_with_options(&[excluded.clone(), kept.clone()], None).expect("配置可加载");
        assert_eq!(targets[0].display, "gen/deep/x.infy");
        assert_eq!(targets[0].opts.max_width, 80);
        assert!(targets[0].opts.exclude.iter().any(|g| crate::fmt::glob_matches(g, &targets[0].display)));
        assert_eq!(targets[1].opts.max_width, 80);
        let overridden = fmt_targets_with_options(&[kept.clone()], Some(120)).expect("CLI 覆盖可加载");
        assert_eq!(overridden[0].opts.max_width, 120);
        assert_eq!(fmt_cmd(&[excluded.to_string_lossy().into_owned()], true, false, None), exit::OK);
        assert_eq!(std::fs::read(&excluded).expect("排除文件仍可读"), b"not valid source");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F69 (§5.8/§7.4): a real `infy build` compiles the lock's dirh row into the host image and
    /// writes the same row into `.inf sum`; running the artifact succeeds, while swapping the
    /// blob's dirhash string or ragged-ing the section length is refused at startup with the
    /// §9.2-shaped `error[E-0560]` and exit 3 (never a silent run).
    #[test]
    fn runtime_sum_self_check_refuses_a_swapped_or_ragged_sum_section() {
        let dir = scratch_module(
            "cli-f69-sumcheck",
            "",
            "#![entry_chain = \"Boom\"]\n\npackage embed\n\nchain Boom {\n    tick();\n}\n\n\
             fn tick() -> u32 {\n    let a: u32 = 1u32;\n    a + 1u32\n}\n",
        );
        let h = "h1:ERERERERERERERERERERERERERERERERERERERERERE=";
        std::fs::write(
            dir.join(pkg::LOCK_NAME),
            format!("req dep/core 1.2.3\ndirh dep/core 1.2.3 {h}\n"),
        )
        .expect("写 lock");
        let p = dir.to_string_lossy().to_string();
        let (l, prog, _summary, code) =
            frontend(&[p.clone()], &[], &Scope::default()).expect("frontend 应返回结果");
        assert_eq!(code, exit::OK, "fixture must check clean before build");
        let cfile = dir.join("artifact.c");
        let rest = vec!["--out".to_string(), cfile.to_string_lossy().into_owned()];
        assert_eq!(build_c(&l, &prog, &rest, "infy build"), exit::OK, "fixture build must succeed");
        let exe = cfile
            .parent()
            .expect("artifact dir")
            .join(host_file_name("embed", &host_triple()));
        let good = std::process::Command::new(&exe).output().expect("run built artifact");
        assert_eq!(good.status.code(), Some(0), "good artifact stderr: {}", String::from_utf8_lossy(&good.stderr));

        let bytes = std::fs::read(&exe).expect("读回产物");
        let a = artifact::read(&bytes, crate::VERSION.ifabi).expect("产物必须可解析");
        assert_eq!(a.sums().len(), 1, "one lock dirh row reaches .inf sum");
        assert_eq!(a.sums()[0].dirhash, h, "the row carries the lock's dirhash");
        let pool_entry = a
            .pool
            .iter()
            .copied()
            .find(|(off, len)| {
                let s = &a.blob[*off as usize..(*off + *len) as usize];
                s == h.as_bytes()
            })
            .expect("dirhash string must be interned in the blob pool");
        let flip_at = a.trailer.blob_off as usize + pool_entry.0 as usize + pool_entry.1 as usize - 2;
        let mut swapped = bytes.clone();
        swapped[flip_at] = if swapped[flip_at] == b'A' { b'B' } else { b'A' };
        std::fs::write(&exe, &swapped).expect("写回被换行的产物");
        let bad = std::process::Command::new(&exe).output().expect("run swapped artifact");
        let err = String::from_utf8_lossy(&bad.stderr);
        assert_eq!(bad.status.code(), Some(exit::RUNTIME), "swapped .inf sum must exit 3: {err}");
        assert!(err.contains("error[E-0560]: 校验和不匹配"), "diagnostic must be §9.2-shaped E-0560: {err}");
        assert!(err.contains(".inf sum"), "the note names the section: {err}");
        assert!(err.contains("构建期记录的期望依赖集不符"), "the note names the comparison: {err}");

        let mut ragged = bytes.clone();
        let len_at = a.trailer.blob_off as usize + a.trailer.meta.off as usize + 112 + 4;
        ragged[len_at..len_at + 4].copy_from_slice(&13u32.to_le_bytes());
        std::fs::write(&exe, &ragged).expect("写回 len 非 12 倍数的产物");
        let bad2 = std::process::Command::new(&exe).output().expect("run ragged artifact");
        let err2 = String::from_utf8_lossy(&bad2.stderr);
        assert_eq!(bad2.status.code(), Some(exit::RUNTIME), "ragged .inf sum must exit 3: {err2}");
        assert!(err2.contains("error[E-0560]: 校验和不匹配"), "{err2}");
        assert!(err2.contains("12 的整数倍"), "the note names the ragged shape: {err2}");

        // A region length that is a multiple of 12 but claims two rows while the lock has one is
        // a row-count disagreement, not a shape error: still E-0560 and still exit 3.
        let mut counted = bytes;
        counted[len_at..len_at + 4].copy_from_slice(&24u32.to_le_bytes());
        std::fs::write(&exe, &counted).expect("写回条数不符的产物");
        let bad3 = std::process::Command::new(&exe).output().expect("run count-mismatch artifact");
        let err3 = String::from_utf8_lossy(&bad3.stderr);
        assert_eq!(bad3.status.code(), Some(exit::RUNTIME), "count mismatch must exit 3: {err3}");
        assert!(err3.contains("error[E-0560]: 校验和不匹配"), "{err3}");
        assert!(err3.contains("条数不符"), "the note names the row-count mismatch: {err3}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// §6.8 列了 `infy expand --derive Type`，但 `macro_expand` 没有按类型筛选的入口。它取值，
    /// 所以既不能吃掉 module 路径（F5 的同一个根因），也不能被静默忽略（= 假装按类型筛过）。
    #[test]
    fn expand_refuses_the_derive_filter_it_does_not_implement() {
        let dir = scratch_module("cli-f5-derive", "", "#![infy_version = \"2.0\"]\n\npackage embed\n\nfn main() { }\n");
        let p = dir.to_string_lossy().to_string();
        assert_eq!(run(&argv(&["expand", "--derive", "Shape", &p])), exit::GENERIC, "`--derive` 必须显式拒绝");
        // 拒绝发生在取 module 根之前还是之后都不影响结论，但 `--derive` 的值绝不能当路径：
        // 同一条命令不带 `--derive` 时是 exit 0。
        assert_eq!(run(&argv(&["expand", &p])), exit::OK, "去掉 `--derive` 后同一个目录要能用");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F70 + F72 end to end with the real host compiler: a module using an aliased `std/fs` import,
    /// `read_to_str` (success via match), `exists`, `mkdir_p`, `chain.id/node_idx` and two locks
    /// (plus two dormant functions reusing `alpha` to prove stage [4] dedups) must check, build,
    /// run with exit 0, create its directory, and carry sorted `ResourceKeys` in the artifact.
    /// The early `return` in `run()` also pins the cleanup-deque fix (the fall-through path keeps
    /// `r` and `d` drops in balance instead of double-dropping at runtime).
    #[test]
    fn std_native_calls_check_build_run_and_declare_resource_keys() {
        let dir = scratch_module("cli-f70-f72", "", "");
        let seed = dir.join("seed.txt");
        std::fs::write(&seed, b"hello").expect("seed");
        let made = dir.join("made-dir");
        let seed_s = seed.to_string_lossy().replace('\\', "/");
        let made_s = made.to_string_lossy().replace('\\', "/");
        let src = format!(
            "#![entry_chain = \"Main\"]\n\npackage embed\n\nimport \"std/fs\" as fs;\n\n\
             chain Main {{\n    run();\n}}\n\n\
             fn dormant_a() -> u32 {{\n    let g1 = std.chain.lock(\"alpha\");\n    0u32\n}}\n\n\
             fn dormant_b() -> u32 {{\n    let g2 = std.chain.lock(\"alpha\");\n    0u32\n}}\n\n\
             fn run() -> u32 {{\n\
             \x20   let r = std.fs.read_to_str(\"{seed_s}\");\n\
             \x20   let id = std.chain.id();\n\
             \x20   let n = std.chain.node_idx();\n\
             \x20   let e = fs.exists(\"{seed_s}\");\n\
             \x20   if ((!e)) {{\n        let z: u32 = 0u32;\n        return 1u32 / z;\n    }}\n\
             \x20   let g = std.chain.lock(\"zeta\");\n\
             \x20   let g2 = std.chain.lock(\"beta\");\n\
             \x20   let d = fs.mkdir_p(\"{made_s}\");\n\
             \x20   match (r) {{\n        Ok(_) => id + n,\n        Err(_) => {{\n            let z: u32 = 0u32;\n            1u32 / z\n        }}\n    }}\n}}\n"
        );
        std::fs::write(dir.join("core").join("embed").join("mod.infy"), src).expect("source");
        let p = dir.to_string_lossy().to_string();
        let (l, prog, _summary, code) = frontend(&[p.clone()], &[], &Scope::default()).expect("frontend");
        assert_eq!(code, exit::OK, "fixture must check clean");
        assert_eq!(
            prog.resource_keys.iter().cloned().collect::<Vec<_>>(),
            vec!["alpha".to_string(), "beta".to_string(), "zeta".to_string()],
            "stage [4] resource keys must be sorted and deduplicated"
        );
        let cfile = dir.join("f70f72.c");
        let rest = vec!["--out".to_string(), cfile.to_string_lossy().into_owned()];
        assert_eq!(build_c(&l, &prog, &rest, "infy build"), exit::OK, "build must succeed");
        let ctext = std::fs::read_to_string(&cfile).expect("generated C");
        for sym in ["infy_fs_read_all", "infy_current_chain", "infy_current_node", "infy_lock_acquire", "infy_fs_exists", "infy_fs_mkdir_p"] {
            assert!(ctext.contains(sym), "generated C missing {sym}");
        }
        let exe = cfile.parent().expect("artifact dir").join(host_file_name("embed", &host_triple()));
        let bytes = std::fs::read(&exe).expect("artifact exists");
        let a = artifact::read(&bytes, crate::VERSION.ifabi).expect("artifact parses");
        assert_eq!(a.resource_keys(), vec!["alpha".to_string(), "beta".to_string(), "zeta".to_string()]);
        let meta = artifact::dump_info(&a);
        assert!(meta.contains("n_resource_keys    3"), "{meta}");
        assert!(meta.contains("resource_keys[0]   alpha"), "{meta}");
        assert!(meta.contains("resource_keys[2]   zeta"), "{meta}");
        let out = std::process::Command::new(&exe).output().expect("run artifact");
        assert_eq!(out.status.code(), Some(0), "artifact stderr: {}", String::from_utf8_lossy(&out.stderr));
        assert!(made.is_dir(), "std.fs.mkdir_p must have created {}", made.display());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
