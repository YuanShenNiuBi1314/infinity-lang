//! Stage [3]+[4] of §7.1 — name resolution and type checking.
//!
//! What this module is responsible for, by spec clause:
//! * §5.3 import-path resolution order, §5.4 initialisation order + cycle refusal
//!   (`E-0502`/`E-0503`), §5.5 `pub` / `pub(crate)` / `pub(path)` / `internal` (`E-0210`, `E-0508`);
//! * §4.1 the closed type set, §4.2 "no implicit numeric conversion" (`E-0110`/`E-0111`, UB-001/2),
//!   §4.3 mutability (`E-0120`, `E-0121`), §4.4 operator semantics, §4.12 numeric details;
//! * §4.13 the single allowed inference algorithm (bottom-up, ≤2 passes, closed priority order);
//! * §4.14 method resolution: inherent impls first, then traits in declaration order, then the
//!   autoref ladder `T` → `&T` → `&mut T`, first match wins, ambiguity is `E-0162`;
//! * §3.12 exhaustiveness and reachability (`E-0070`, `E-0071`, `W-0070`, `W-0071`, `E-0072`, `W-0072`);
//! * §2.12 const-eval and `const_assert`; §4.11 the `?` desugaring rules; §4.6 the closed `env` set;
//! * §4.9 the statically decidable part of the UB ban list.
//!
//! The result is a [`Program`] of resolved items that `codegen` consumes; nothing here is
//! "advisory" — if a rule cannot be decided, §4.7.2/UB-017 require an error, not a pass.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::ast::*;
use crate::diag::{Diagnostic, Handler, Phase};
use crate::span::{FileId, Position, Sources, Span};
use crate::token::{IntLit, Lit};

/// Internal type representation. Distinct from `ast::Type` (surface syntax) and from the C type
/// strings `codegen` emits.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    Prim(Prim),
    Bool,
    Unit,
    Str,
    Named(String),
    Ref { inner: Box<Ty>, mutable: bool, lifetime: Option<String> },
    Ptr { inner: Box<Ty>, mutable: bool },
    Array { inner: Box<Ty>, n: u64 },
    Slice { inner: Box<Ty> },
    Tuple(Vec<Ty>),
    Option { inner: Box<Ty> },
    Result { ok: Box<Ty>, err: Box<Ty> },
    Boxed { inner: Box<Ty> },
    Rc { inner: Box<Ty>, atomic: bool },
    Vec { inner: Box<Ty> },
    String,
    Fn { params: Vec<Ty>, ret: Option<Box<Ty>> },
    Closure(usize),
    Dyn(String),
    Adt(String),
    Generic(String),
    /// `auto` in an argument position (§2.6) — resolves to the callee default.
    Auto,
    /// An unsuffixed integer literal whose type is still context-directed: §2.6 lets
    /// it match the parameter or field type, and §4.13 rule 7 gives it the default `i32` when
    /// nothing constrains it. It is deliberately not an `i64`, and it is not a licence for
    /// implicit conversion — it only ever resolves to an integer type.
    IntLit,
    Never,
    Invalid,
}

impl Ty {
    pub fn text(&self) -> String {
        match self {
            Ty::Prim(p) => p.text().to_string(),
            Ty::Bool => "bool".into(),
            Ty::Unit => "()".into(),
            Ty::Str => "str".into(),
            Ty::String => "String".into(),
            Ty::Named(n) | Ty::Adt(n) | Ty::Generic(n) => n.clone(),
            Ty::Dyn(n) => format!("dyn {n}"),
            Ty::Ref { inner, mutable, .. } => format!("&{}mut {}", if *mutable { "" } else { "" }, inner.text()).replace("mut ", if *mutable { "mut " } else { "" }),
            Ty::Ptr { inner, mutable } => format!("*{} {}", if *mutable { "mut" } else { "const" }, inner.text()),
            Ty::Array { inner, n } => format!("[{}; {n}]", inner.text()),
            Ty::Slice { inner } => format!("[{}]", inner.text()),
            Ty::Tuple(v) if v.is_empty() => "()".into(),
            Ty::Tuple(v) => format!("({})", v.iter().map(|t| t.text()).collect::<Vec<_>>().join(", ")),
            Ty::Option { inner } => format!("Option<{}>", inner.text()),
            Ty::Result { ok, err } => format!("Result<{}, {}>", ok.text(), err.text()),
            Ty::Boxed { inner } => format!("Box<{}>", inner.text()),
            Ty::Rc { inner, atomic } => format!("{}<{}>", if *atomic { "Arc" } else { "Rc" }, inner.text()),
            Ty::Vec { inner } => format!("Vec<{}>", inner.text()),
            Ty::Fn { params, ret } => format!("fn({}){}", params.iter().map(|t| t.text()).collect::<Vec<_>>().join(", "), ret.as_ref().map(|r| format!(" -> {}", r.text())).unwrap_or_default()),
            Ty::Closure(i) => format!("{{closure#{i}}}"),
            Ty::Auto => "auto".into(),
            Ty::IntLit => "<int-literal>".into(),
            Ty::Never => "!".into(),
            Ty::Invalid => "<invalid>".into(),
        }
    }
    pub fn is_integer(&self) -> bool {
        matches!(self, Ty::Prim(p) if p.is_integer()) || matches!(self, Ty::IntLit)
    }
    pub fn is_float(&self) -> bool {
        matches!(self, Ty::Prim(p) if p.is_float())
    }
    pub fn is_numeric(&self) -> bool {
        self.is_integer() || self.is_float()
    }
    /// §4.7.1: which types are implicitly `Copy`.
    pub fn is_copy(&self, prog: &Program) -> bool {
        match self {
            Ty::Prim(_) | Ty::Bool | Ty::Unit | Ty::Str | Ty::Auto | Ty::Never | Ty::IntLit => true,
            Ty::Ref { .. } | Ty::Ptr { .. } | Ty::Fn { .. } => true,
            Ty::Adt(name) => prog.adt_is_copy(name),
            Ty::Array { inner, .. } => prog.copy_of(inner) && prog.copy_of(inner),
            Ty::Tuple(v) => v.iter().all(|t| prog.copy_of(t)),
            _ => false,
        }
    }
    /// §4.1: uninitialised read is `E-0101`; these types have a defined zero value only via
    /// `Default`, so `let` without an initialiser is an error for them.
    pub fn needs_initialiser(&self) -> bool {
        !matches!(self, Ty::Unit)
    }
}

#[derive(Clone, Debug)]
pub struct StructInfo {
    pub name: String,
    pub module: String,
    /// The package (directory, §5.1) that declared it — §5.5's privacy boundary is the package, not
    /// the module, so a field check cannot compare against `module` or against the type's own name.
    pub package: String,
    pub vis: Visibility,
    pub fields: Vec<(String, Ty, Visibility)>,
    pub repr_c: bool,
    pub is_copy: bool,
    pub has_drop: bool,
    pub align: Option<u32>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct EnumInfo {
    pub name: String,
    pub package: String,
    pub module: String,
    pub vis: Visibility,
    /// variant name → (payload types, discriminant)
    pub variants: Vec<(String, Vec<Ty>, u64)>,
    pub variant_field_names: Vec<Vec<String>>,
    pub repr_c: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct FnInfo {
    pub name: String,
    pub package: String,
    pub module: String,
    pub vis: Visibility,
    pub params: Vec<(String, Ty)>,
    pub ret: Ty,
    pub is_event: bool,
    pub is_unsafe: bool,
    pub is_foreign: bool,
    pub file: FileId,
    pub span: Span,
    pub self_ty: Option<Ty>,
    /// `#[test]` / `#[bench]` (§5.9)
    pub test_kind: Option<TestKind>,
    pub must_use: bool,
    /// `#[export("name")]` — A-track reverse export (§7.6.5)
    pub export_symbol: Option<String>,
    /// §7.6.1: the `#[link(name = "…")]` unit this declaration belongs to. `None` for an ordinary
    /// function, and also for a `;`-bodied item that no signature block claims.
    pub link_unit: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestKind {
    Test,
    Bench,
}

#[derive(Clone, Debug)]
pub struct ChainInfo {
    pub name: String,
    pub package: String,
    pub vis: Visibility,
    /// §8.4 node table, computed here so `infy artifact dump --nodes` and codegen agree.
    pub nodes: Vec<NodeDesc>,
    pub labels: BTreeMap<String, usize>,
    pub stmts: Vec<Stmt>,
    pub file: FileId,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct NodeDesc {
    pub idx: u32,
    pub line: u32,
    pub col: u32,
    pub linkage_count: usize,
    pub host_event: Option<String>,
}

#[derive(Clone, Debug)]
pub struct TraitInfo {
    pub name: String,
    pub package: String,
    pub module: String,
    pub vis: Visibility,
    pub methods: Vec<String>,
    pub associated: Vec<String>,
    pub is_unsafe: bool,
    pub object_safe: bool,
    pub object_safe_method: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ImplInfo {
    pub trait_: Option<String>,
    pub self_ty: Ty,
    pub methods: Vec<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedItem {
    Fn(usize),
    Struct(usize),
    Enum(usize),
    Trait(usize),
    Const(usize),
    Static(usize),
    Chain(usize),
    TypeAlias(usize),
}

#[derive(Clone, Debug)]
pub struct ConstInfo {
    pub name: String,
    pub package: String,
    pub vis: Visibility,
    pub ty: Ty,
    pub value: Option<ConstValue>,
    pub file: FileId,
    pub span: Span,
    /// `static mut` only (§4.7.5): stage [5] needs it to find the process-global mutable paths
    /// that UB-006 turns into `E-0121`. Always `false` for `const`.
    pub is_mut: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ConstValue {
    Int(i128),
    UInt(u128),
    Float(f64),
    Bool(bool),
    Char(char),
}

/// Everything `codegen` needs, plus the type of every expression (keyed by span so no AST node
/// has to carry mutation).
pub struct Program {
    pub structs: Vec<StructInfo>,
    pub enums: Vec<EnumInfo>,
    pub fns: Vec<FnInfo>,
    pub chains: Vec<ChainInfo>,
    pub traits: Vec<TraitInfo>,
    pub impls: Vec<ImplInfo>,
    pub consts: Vec<ConstInfo>,
    pub statics: Vec<ConstInfo>,
    pub aliases: BTreeMap<String, Ty>,
    /// (package, name) → item, for cross-package resolution (§5.3).
    pub by_path: BTreeMap<(String, String), ResolvedItem>,
    /// local import alias → package path (§5.3 default name = last segment).
    pub import_map: BTreeMap<(FileId, String), (String, ImportAlias)>,
    /// F40: `(file, name)` → the §10 package an `import "std/<pkg>"` binds in that file. `std`
    /// itself needs no entry — §5.2 makes it a mandatory dependency and §5.3 step 2 a built-in
    /// virtual module, so `std.<pkg>.<item>` resolves in every file without an import.
    pub std_ns: BTreeMap<(FileId, String), String>,
    pub ty_of: HashMap<Span, Ty>,
    /// §11.2 / F70: every string literal passed to a bound `std.chain.lock("…")`, in bytewise
    /// order. Stage [9] writes this into the container's `ResourceKeys` region; a `BTreeSet` keeps
    /// the build a function of the program rather than of AST traversal order.
    pub resource_keys: BTreeSet<String>,
    pub entry: Option<EntryPoint>,
    pub package_order: Vec<String>,
    pub struct_of_trait_method: BTreeMap<(String, String), usize>,
    pub warnings: usize,
}

#[derive(Clone, Debug)]
pub enum EntryPoint {
    Chain(usize),
    Main(usize),
}

impl Program {
    fn new() -> Program {
        Program {
            structs: Vec::new(), enums: Vec::new(), fns: Vec::new(), chains: Vec::new(), traits: Vec::new(),
            impls: Vec::new(), consts: Vec::new(), statics: Vec::new(), aliases: BTreeMap::new(),
            by_path: BTreeMap::new(), import_map: BTreeMap::new(), std_ns: BTreeMap::new(),
            ty_of: HashMap::new(), resource_keys: BTreeSet::new(), entry: None,
            package_order: Vec::new(), struct_of_trait_method: BTreeMap::new(), warnings: 0,
        }
    }

    pub fn adt_is_copy(&self, name: &str) -> bool {
        self.structs.iter().any(|s| s.name == name && s.is_copy)
    }
    pub fn copy_of(&self, t: &Ty) -> bool {
        t.is_copy(self)
    }
    pub fn lookup_fn(&self, package: &str, name: &str) -> Option<usize> {
        match self.by_path.get(&(package.to_string(), name.to_string())) {
            Some(ResolvedItem::Fn(i)) => Some(*i),
            _ => None,
        }
    }
    pub fn lookup_chain(&self, name: &str) -> Option<usize> {
        (0..self.chains.len()).find(|i| self.chains[*i].name == name)
    }
    pub fn struct_by_name(&self, name: &str) -> Option<usize> {
        self.structs.iter().position(|s| s.name == name)
    }
    pub fn enum_by_name(&self, name: &str) -> Option<usize> {
        self.enums.iter().position(|e| e.name == name)
    }
    /// §4.14: `ty.method` where `ty` is a named ADT.
    pub fn method_of(&self, ty_name: &str, method: &str) -> Option<usize> {
        self.fns.iter().position(|f| f.self_ty.as_ref().map(|t| t.text()) == Some(ty_name.to_string()) && f.name == method)
    }

    pub fn set_ty(&mut self, span: Span, ty: Ty) {
        self.ty_of.insert(span, ty);
    }
    pub fn ty(&self, span: Span) -> Option<&Ty> {
        self.ty_of.get(&span)
    }
}

pub struct Checker<'a> {
    pub src: &'a Sources,
    pub h: &'a mut Handler,
    pub prog: Program,
    /// current package path (e.g. `github.com/acme/ci/core/build`)
    pub package: String,
    pub file: FileId,
    /// Local `self` type while checking an impl.
    self_ty: Option<Ty>,
    /// Bindings in scope: name → (type, declared mutable, moved?)
    scopes: Vec<Vec<(String, Ty, bool)>>,
    ret_ty: Ty,
    in_chain: bool,
    in_defer: bool,
    /// inside an `unsafe` block (§4.7.5)
    in_unsafe: bool,
    /// §8.4: nodes of the chain currently being checked.
    chain_nodes: Vec<NodeDesc>,
    /// index of the node whose body is being checked (drives goto(+N) bounds, §8.2)
    cur_node: i64,
    /// the chain currently being checked (drives goto("anchor") lookup, §8.2)
    cur_chain: Option<usize>,
    closure_counter: usize,
    /// Names declared `pub` per package for `internal`/visibility checks.
    pub manifest_module: String,
    /// `[profile] a_track = "unsafe-trusted"` (§4.7.5 / §7.6.6).
    pub a_track_declared: bool,
    /// `[b_track] py = "3.13"` etc. (§7.7.3).
    pub b_track_versions: Vec<(String, String)>,
    /// Every `#[link(name = "…")]` unit in scope (§7.6.1 pairing).
    pub link_unit_names: Vec<String>,
    /// The unit whose `extern` block is being registered right now (§7.6.1: the `#[link]` attribute
    /// is on the block, so its declarations inherit it).
    cur_link_unit: Option<String>,
    collecting: bool,
    expected_ty: Option<Ty>,
    /// §5.5: `(span.start, span.end, name)` already reported as `E-0210`, so one reference that is
    /// re-visited by several passes (declaration + body, or two type-resolution calls) yields one
    /// diagnosis, not a cascade.
    vis_seen: HashSet<(u32, u32, String)>,
}

impl<'a> Checker<'a> {
    pub fn new(src: &'a Sources, h: &'a mut Handler, module: &str) -> Checker<'a> {
        Checker {
            src, h, prog: Program::new(), package: String::new(), file: 0, self_ty: None,
            scopes: vec![Vec::new()], ret_ty: Ty::Unit, in_chain: false, in_defer: false,
            chain_nodes: Vec::new(), cur_node: 0, cur_chain: None, closure_counter: 0, manifest_module: module.to_string(), in_unsafe: false,
            a_track_declared: false, b_track_versions: Vec::new(), link_unit_names: Vec::new(),
            cur_link_unit: None, collecting: false, expected_ty: None,
            vis_seen: HashSet::new(),
        }
    }

    fn pos(&self, span: Span) -> Position {
        self.src.line_col(span).0
    }

    fn emit(&mut self, code: &str, span: Span, title: impl Into<String>, label: impl Into<String>, note: Option<String>, help: Option<String>) {
        let p = self.pos(span);
        let title: String = title.into();
        let label: String = label.into();
        let mut d = Diagnostic::new(code, Phase::Typeck, span.file, p)
            .titled(title)
            .region(span.file, p.line, p.column, p.column + (span.end - span.start).max(1), label);
        if let Some(n) = note {
            d = d.note(n);
        }
        if let Some(x) = help {
            d = d.help(x);
        }
        self.h.emit(d);
    }

    // ---------------------------------------------------------------- §5.5 item visibility

    /// §5.5: is an item declared in `decl_pkg` with `vis` visible from the package being checked?
    /// Same package is always visible; otherwise `pub` is open, `pub(crate)` is limited to the
    /// declaring module (the manifest module and the packages under it), `pub(<path>)` to that
    /// path and its subtree, and an unmarked item (or `priv`) is private.
    fn visibility_allows(&self, decl_pkg: &str, vis: &Visibility) -> bool {
        if decl_pkg == self.package {
            return true;
        }
        match vis {
            Visibility::Pub => true,
            Visibility::Private | Visibility::Priv => false,
            Visibility::PubCrate => {
                let under = |p: &str| p == self.manifest_module || p.starts_with(&format!("{}/", self.manifest_module));
                under(decl_pkg) && under(&self.package)
            }
            Visibility::PubTo(path) => {
                let path = path.trim_end_matches('/');
                self.package == path || self.package.starts_with(&format!("{path}/"))
            }
        }
    }

    /// Emit `E-0210` once per referenced item/span when §5.5 does not allow the reference.
    fn require_visible(&mut self, span: Span, name: &str, decl_pkg: &str, vis: &Visibility, kind: &str) {
        if self.visibility_allows(decl_pkg, vis) {
            return;
        }
        if !self.vis_seen.insert((span.start, span.end, name.to_string())) {
            return;
        }
        let note = match vis {
            Visibility::PubCrate => format!("§5.5：`{name}` 是 `pub(crate)`（仅声明所在 module 可见），声明于 `{decl_pkg}`，引用点在 `{}`", self.package),
            Visibility::PubTo(p) => format!("§5.5：`{name}` 是 `pub({p})`（仅该路径及其子树可见），声明于 `{decl_pkg}`，引用点在 `{}`", self.package),
            _ => format!("§5.5：`{name}` 声明于 `{decl_pkg}`，引用点在 `{}`，跨 package 引用私有项", self.package),
        };
        self.emit("E-0210", span, format!("访问 package 私有{kind}"), name, Some(note), Some("在声明处加 `pub`（或 `pub(crate)` / `pub(<路径>)`）".into()));
    }

    fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }
    fn pop_scope(&mut self) {
        self.scopes.pop();
    }
    fn declare(&mut self, name: &str, ty: Ty, mutable: bool) {
        if let Some(s) = self.scopes.last_mut() {
            s.push((name.to_string(), ty, mutable));
        }
    }
    fn lookup(&self, name: &str) -> Option<(Ty, bool)> {
        for s in self.scopes.iter().rev() {
            if let Some((_, ty, m)) = s.iter().rev().find(|(n, _, _)| n == name) {
                return Some((ty.clone(), *m));
            }
        }
        None
    }

    // ---------------------------------------------------------------- surface → internal
    fn ty_from_ast(&mut self, t: &Type, generics: &BTreeSet<String>) -> Ty {
        match &t.kind {
            TypeKind::Prim(p) => match p {
                Prim::Str => Ty::Str,
                Prim::Unit => Ty::Unit,
                Prim::Bool => Ty::Bool,
                other => Ty::Prim(*other),
            },
            TypeKind::Named { path, args } => {
                let joined = path.join("::");
                let base = path.last().cloned().unwrap_or_default();
                if generics.contains(&base) && args.is_empty() {
                    return Ty::Generic(base);
                }
                let argtys: Vec<Ty> = args.iter().map(|a| self.ty_from_ast(a, generics)).collect();
                match base.as_str() {
                    "Option" if argtys.len() == 1 => Ty::Option { inner: Box::new(argtys[0].clone()) },
                    "Result" if argtys.len() == 2 => Ty::Result { ok: Box::new(argtys[0].clone()), err: Box::new(argtys[1].clone()) },
                    "Box" if argtys.len() == 1 => Ty::Boxed { inner: Box::new(argtys[0].clone()) },
                    "Rc" if argtys.len() == 1 => Ty::Rc { inner: Box::new(argtys[0].clone()), atomic: false },
                    "Arc" if argtys.len() == 1 => Ty::Rc { inner: Box::new(argtys[0].clone()), atomic: true },
                    "Vec" if argtys.len() == 1 => Ty::Vec { inner: Box::new(argtys[0].clone()) },
                    "String" => Ty::String,
                    "Self" => self.self_ty.clone().unwrap_or(Ty::Named("Self".into())),
                    "str" => Ty::Str,
                    _ => {
                        // A path with more than one segment is qualified (`pkg::Item` or `T::Assoc`).
                        if path.len() > 1 {
                            if let Some(alias) = self.prog.aliases.get(&joined) {
                                return alias.clone();
                            }
                        }
                        if argtys.is_empty() {
                            if let Some(si) = self.prog.struct_by_name(&base) {
                                let (pkg, vis) = (self.prog.structs[si].package.clone(), self.prog.structs[si].vis.clone());
                                self.require_visible(t.span, &base, &pkg, &vis, "struct");
                            } else if let Some(ei) = self.prog.enum_by_name(&base) {
                                let (pkg, vis) = (self.prog.enums[ei].package.clone(), self.prog.enums[ei].vis.clone());
                                self.require_visible(t.span, &base, &pkg, &vis, "enum");
                            }
                            Ty::Named(base)
                        } else {
                            // Unknown generic name: keep it named so a missing type is `E-0131`.
                            Ty::Named(format!("{base}<{}>", argtys.iter().map(|a| a.text()).collect::<Vec<_>>().join(", ")))
                        }
                    }
                }
            }
            TypeKind::Ref { inner, mutable, lifetime } => Ty::Ref { inner: Box::new(self.ty_from_ast(inner, generics)), mutable: *mutable, lifetime: lifetime.clone() },
            TypeKind::Ptr { inner, mutable } => Ty::Ptr { inner: Box::new(self.ty_from_ast(inner, generics)), mutable: *mutable },
            TypeKind::Array { inner, len } => {
                let elem = self.ty_from_ast(inner, generics);
                // §4.5 makes N a compile-time constant and §2.12 is the only set that can produce one.
                // A length that is not in that set is an *unresolved* length: `0` would be a plausible
                // value for the layout engine to eat, so it is reported here and carried as `Invalid`.
                let before = self.h.diags.len();
                match self.const_eval_usize(len) {
                    Some(n) => Ty::Array { inner: Box::new(elem), n },
                    None => {
                        if self.h.diags.len() == before {
                            self.emit("E-0131", len.span, "数组长度无法编译期求值", "此处的长度不是 §2.12 封闭集合可求值的常量", Some("§4.5：`[T; N]` 的 N 必须编译期常量（字面量 / `const` 读取 / 算术 / `as` / `std.math` 的 const fn）".into()), Some("写成字面量，或引用一个已声明且可 const-eval 的 `const`".into()));
                        }
                        Ty::Invalid
                    }
                }
            }
            TypeKind::Slice { inner } => Ty::Slice { inner: Box::new(self.ty_from_ast(inner, generics)) },
            TypeKind::Tuple(v) if v.is_empty() => Ty::Unit,
            TypeKind::Tuple(v) => Ty::Tuple(v.iter().map(|t| self.ty_from_ast(t, generics)).collect()),
            TypeKind::FnPtr { params, ret } => Ty::Fn { params: params.iter().map(|t| self.ty_from_ast(t, generics)).collect(), ret: ret.as_ref().map(|r| Box::new(self.ty_from_ast(r, generics))) },
            TypeKind::Dyn { path, .. } => self.dyn_ty(&path.join("::"), t.span),
            TypeKind::Never => Ty::Never,
            TypeKind::Invalid => Ty::Invalid,
        }
    }

    fn dyn_ty(&mut self, name: &str, span: Span) -> Ty {
        if self.collecting {
            return Ty::Dyn(name.to_string());
        }
        if let Some((pkg, vis)) = self.prog.traits.iter().find(|tr| tr.name == name).map(|tr| (tr.package.clone(), tr.vis.clone())) {
            self.require_visible(span, name, &pkg, &vis, "trait");
        }
        if let Some(tr) = self.prog.traits.iter().find(|tr| tr.name == name) {
            if !tr.object_safe {
                let method = tr.object_safe_method.as_deref().unwrap_or("未知方法");
                self.emit("E-0167", span, "trait 非对象安全", format!("dyn {name}::{method}"), Some("泛型方法、Self 返回类型或不可分发方法使 dyn 不可用（§4.14）".into()), Some("移除该方法或把 trait 拆开".into()));
            }
        } else {
            self.emit("E-0131", span, "类型无法解析", format!("dyn {name}"), Some(format!("`{name}` 不是已声明的 trait（§4.1/§4.14）")), None);
        }
        match self.prog.traits.iter().find(|tr| tr.name == name) {
            Some(tr) if tr.object_safe => Ty::Dyn(name.to_string()),
            _ => Ty::Invalid,
        }
    }

    fn validate_declared_dyn_types(&mut self, ast: &Type, ty: &Ty) -> Ty {
        match &ast.kind {
            TypeKind::Dyn { path, .. } => {
                let _ = self.dyn_ty(&path.join("::"), ast.span);
            }
            TypeKind::Named { args, .. } => {
                for arg in args {
                    let _ = self.validate_declared_dyn_types(arg, &Ty::Invalid);
                }
            }
            TypeKind::Ref { inner, .. } | TypeKind::Ptr { inner, .. } | TypeKind::Slice { inner } | TypeKind::Array { inner, .. } => {
                let _ = self.validate_declared_dyn_types(inner, &Ty::Invalid);
            }
            TypeKind::FnPtr { params, ret } => {
                for param in params {
                    let _ = self.validate_declared_dyn_types(param, &Ty::Invalid);
                }
                if let Some(ret) = ret {
                    let _ = self.validate_declared_dyn_types(ret, &Ty::Invalid);
                }
            }
            TypeKind::Tuple(items) => {
                for item in items {
                    let _ = self.validate_declared_dyn_types(item, &Ty::Invalid);
                }
            }
            TypeKind::Prim(_) | TypeKind::Never | TypeKind::Invalid => {}
        }
        self.prune_invalid_dyn_types(ty)
    }

    fn prune_invalid_dyn_types(&self, ty: &Ty) -> Ty {
        match ty {
            Ty::Dyn(name) => match self.prog.traits.iter().find(|tr| tr.name == *name) {
                Some(tr) if tr.object_safe => ty.clone(),
                _ => Ty::Invalid,
            },
            Ty::Ref { inner, mutable, lifetime } => Ty::Ref { inner: Box::new(self.prune_invalid_dyn_types(inner)), mutable: *mutable, lifetime: lifetime.clone() },
            Ty::Ptr { inner, mutable } => Ty::Ptr { inner: Box::new(self.prune_invalid_dyn_types(inner)), mutable: *mutable },
            Ty::Array { inner, n } => Ty::Array { inner: Box::new(self.prune_invalid_dyn_types(inner)), n: *n },
            Ty::Slice { inner } => Ty::Slice { inner: Box::new(self.prune_invalid_dyn_types(inner)) },
            Ty::Boxed { inner } => Ty::Boxed { inner: Box::new(self.prune_invalid_dyn_types(inner)) },
            Ty::Rc { inner, atomic } => Ty::Rc { inner: Box::new(self.prune_invalid_dyn_types(inner)), atomic: *atomic },
            Ty::Vec { inner } => Ty::Vec { inner: Box::new(self.prune_invalid_dyn_types(inner)) },
            Ty::Option { inner } => Ty::Option { inner: Box::new(self.prune_invalid_dyn_types(inner)) },
            Ty::Result { ok, err } => Ty::Result { ok: Box::new(self.prune_invalid_dyn_types(ok)), err: Box::new(self.prune_invalid_dyn_types(err)) },
            Ty::Tuple(items) => Ty::Tuple(items.iter().map(|item| self.prune_invalid_dyn_types(item)).collect()),
            Ty::Fn { params, ret } => Ty::Fn { params: params.iter().map(|param| self.prune_invalid_dyn_types(param)).collect(), ret: ret.as_ref().map(|r| Box::new(self.prune_invalid_dyn_types(r))) },
            other => other.clone(),
        }
    }

    /// §2.12 const-eval: only the closed set of constructs is evaluated here. The result is a length,
    /// so a value too wide for one is `None` — never the low half of it (BACKLOG F10's truncation shape).
    pub fn const_eval_usize(&mut self, e: &Expr) -> Option<u64> {
        self.const_eval(e).and_then(|v| match v {
            ConstValue::UInt(u) => u64::try_from(u).ok(),
            ConstValue::Int(i) => u64::try_from(i).ok(),
            _ => None,
        })
    }

    pub fn const_eval(&mut self, e: &Expr) -> Option<ConstValue> {
        match &e.kind {
            ExprKind::Lit(Lit::Int(i)) => {
                let v = i.value?;
                Some(if i.suffix.as_deref().map(|s| s.starts_with('i')).unwrap_or(false) { ConstValue::Int(v as i128) } else { ConstValue::UInt(v) })
            }
            ExprKind::Lit(Lit::Float(f)) => f.mantissa.parse::<f64>().ok().map(ConstValue::Float),
            ExprKind::Lit(Lit::Bool(b)) => Some(ConstValue::Bool(*b)),
            ExprKind::Lit(Lit::Char(c)) => Some(ConstValue::Char(*c)),
            ExprKind::Unary { op, expr } => {
                let v = self.const_eval(expr)?;
                match (op, v) {
                    (crate::token::Punct::Minus, ConstValue::Int(i)) => Some(ConstValue::Int(-i)),
                    (crate::token::Punct::Minus, ConstValue::UInt(u)) => Some(ConstValue::Int(-(u as i128))),
                    (crate::token::Punct::Minus, ConstValue::Float(f)) => Some(ConstValue::Float(-f)),
                    (crate::token::Punct::Bang, ConstValue::Bool(b)) => Some(ConstValue::Bool(!b)),
                    _ => {
                        self.emit("E-0060", e.span, "编译期求值遇到禁止构造", "此处的常量表达式无法求值", None, Some("§2.12 规定了可常量化构造的封闭集合".into()));
                        None
                    }
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let a = self.const_eval(lhs)?;
                let b = self.const_eval(rhs)?;
                self.const_binop(*op, a, b, e.span)
            }
            ExprKind::Ident(name) => self.const_value(name, None),
            ExprKind::Path(p) => {
                let last = p.last().cloned().unwrap_or_default();
                let owner = if p.len() > 1 { Some(p[..p.len() - 1].join("::")) } else { None };
                self.const_value(&last, owner.as_deref())
            }
            _ => None,
        }
    }

    fn const_index(&self, name: &str, owner: Option<&str>) -> Option<usize> {
        if let Some(owner) = owner {
            let owner = owner.replace("::", "/");
            let suffix = format!("/{owner}");
            let mut matches = self.prog.consts.iter().enumerate().filter(|(_, c)| {
                c.name == name && (c.package == owner || c.package.ends_with(&suffix))
            });
            let first = matches.next()?.0;
            if matches.next().is_some() { None } else { Some(first) }
        } else {
            self.prog.consts.iter().position(|c| c.name == name && c.package == self.package)
        }
    }

    fn const_value(&self, name: &str, owner: Option<&str>) -> Option<ConstValue> {
        if let Some(idx) = self.const_index(name, owner) {
            if let Some(c) = self.prog.consts.get(idx) {
                return c.value;
            }
        }
        let s = if let Some(owner) = owner {
            let owner = owner.replace("::", "/");
            let suffix = format!("/{owner}");
            let mut matches = self.prog.statics.iter().filter(|s| s.name == name && (s.package == owner || s.package.ends_with(&suffix)));
            let first = matches.next()?;
            if matches.next().is_some() { return None; }
            first
        } else {
            self.prog.statics.iter().find(|s| s.name == name && s.package == self.package)?
        };
        s.value
    }

    fn const_binop(&mut self, op: crate::token::Punct, a: ConstValue, b: ConstValue, span: Span) -> Option<ConstValue> {
        use crate::token::Punct::*;
        // §2.12 item 3: constant overflow is a compile error now, not "kind compiler, strict runtime".
        let over = |me: &mut Self| {
            me.emit("E-0062", span, "编译期常量溢出", "常量表达式的结果超出该类型范围", Some("§2.12 第 3 条：不推迟到运行时".into()), Some("改值，或显式 std.num.wrapping_*".into()));
            None::<ConstValue>
        };
        Some(match (a, b) {
            (ConstValue::Int(x), ConstValue::Int(y)) => match op {
                Plus => ConstValue::Int(x.checked_add(y).unwrap_or_else(|| { over(self); 0 })),
                Minus => ConstValue::Int(x.checked_sub(y).unwrap_or_else(|| { over(self); 0 })),
                Star => ConstValue::Int(x.checked_mul(y).unwrap_or_else(|| { over(self); 0 })),
                Slash => match x.checked_div(y) { Some(v) => ConstValue::Int(v), None => { self.emit("E-0062", span, "编译期除零", "常量除法不可求值", None, None); return None; } },
                Percent => match x.checked_rem(y) { Some(v) => ConstValue::Int(v), None => { self.emit("E-0062", span, "编译期除零", "常量取模不可求值", None, None); return None; } },
                AmpAmp => ConstValue::Bool(x != 0 && y != 0),
                PipePipe => ConstValue::Bool(x != 0 || y != 0),
                Amp => ConstValue::Int(x & y),
                Hat => ConstValue::Int(x ^ y),
                Pipe => ConstValue::Int(x | y),
                Shl => ConstValue::Int(x << y),
                Shr => ConstValue::Int(x >> y),
                LtEq => ConstValue::Bool(x <= y),
                Lt => ConstValue::Bool(x < y),
                GtEq => ConstValue::Bool(x >= y),
                Gt => ConstValue::Bool(x > y),
                EqEq => ConstValue::Bool(x == y),
                BangEq => ConstValue::Bool(x != y),
                _ => return None,
            },
            (ConstValue::UInt(x), ConstValue::UInt(y)) => match op {
                Plus => ConstValue::UInt(x.checked_add(y).unwrap_or_else(|| { over(self); 0 })),
                Minus => ConstValue::UInt(x.checked_sub(y).unwrap_or_else(|| { over(self); 0 })),
                Star => ConstValue::UInt(x.checked_mul(y).unwrap_or_else(|| { over(self); 0 })),
                Slash => match x.checked_div(y) { Some(v) => ConstValue::UInt(v), None => { self.emit("E-0062", span, "编译期除零", "常量除法不可求值", None, None); return None; } },
                Percent => match x.checked_rem(y) { Some(v) => ConstValue::UInt(v), None => { self.emit("E-0062", span, "编译期除零", "常量取模不可求值", None, None); return None; } },
                EqEq => ConstValue::Bool(x == y),
                BangEq => ConstValue::Bool(x != y),
                Lt => ConstValue::Bool(x < y),
                LtEq => ConstValue::Bool(x <= y),
                Gt => ConstValue::Bool(x > y),
                GtEq => ConstValue::Bool(x >= y),
                AmpAmp => ConstValue::Bool(x != 0 && y != 0),
                PipePipe => ConstValue::Bool(x != 0 || y != 0),
                _ => return None,
            },
            (ConstValue::Float(x), ConstValue::Float(y)) => match op {
                Plus => ConstValue::Float(x + y),
                Minus => ConstValue::Float(x - y),
                Star => ConstValue::Float(x * y),
                Slash => ConstValue::Float(x / y),
                EqEq => ConstValue::Bool(x == y),
                BangEq => ConstValue::Bool(x != y),
                Lt => ConstValue::Bool(x < y),
                LtEq => ConstValue::Bool(x <= y),
                Gt => ConstValue::Bool(x > y),
                GtEq => ConstValue::Bool(x >= y),
                _ => return None,
            },
            (ConstValue::Bool(x), ConstValue::Bool(y)) => match op {
                AmpAmp => ConstValue::Bool(x && y),
                PipePipe => ConstValue::Bool(x || y),
                EqEq => ConstValue::Bool(x == y),
                BangEq => ConstValue::Bool(x != y),
                _ => return None,
            },
            _ => return None,
        })
    }

    // ---------------------------------------------------------------- declaration pass
    /// Pass 1: register every item so forward references resolve (§5.4 makes order observable but
    /// not restrictive for declarations).
    pub fn collect(&mut self, files: &[(FileId, String, ParsedFile)]) {
        self.collecting = true;
        for (file, package, pf) in files {
            self.file = *file;
            self.package = package.clone();
            for import in &pf.imports {
                self.prog.import_map.insert((*file, import.path.clone()), (import.path.clone(), import.alias.clone()));
                // F40: `import "std/fs" as fs;` binds a §10 package name in **this file** (§5.3's
                // import name defaults to the last segment; `as .` and `as _` bind no name). A path
                // naming no §10 package binds nothing — stage [3] already refused it with `E-0202`.
                if let Some(pkg) = import.path.strip_prefix("std/") {
                    if !pkg.is_empty() && !pkg.contains('/') && crate::stdlib::is_package(pkg) {
                        if let Some(name) = match &import.alias {
                            ImportAlias::None => pkg.split('/').last().map(|s| s.to_string()),
                            ImportAlias::Named(a) => Some(a.clone()),
                            ImportAlias::LinkOnly | ImportAlias::EffectOnly => None,
                        } {
                            self.prog.std_ns.insert((*file, name), pkg.to_string());
                        }
                    }
                }
            }
        }
        for (file, package, pf) in files {
            self.file = *file;
            self.package = package.clone();
            for it in &pf.items {
                if matches!(it.kind, ItemKind::Const { .. }) {
                    self.declare_const(it, package);
                }
            }
        }
        self.evaluate_consts(files);
        for (file, package, pf) in files {
            self.file = *file;
            self.package = package.clone();
            for it in &pf.items {
                if let ItemKind::Const { ty, .. } = &it.kind {
                    let t = match ty {
                        Some(t) => self.ty_from_ast(t, &BTreeSet::new()),
                        None => Ty::Invalid,
                    };
                    if let Some(c) = self.prog.consts.iter_mut().find(|c| c.file == *file && c.span == it.span) {
                        c.ty = t;
                    }
                }
                if let ItemKind::Static { name, ty, is_mut, .. } = &it.kind {
                    let t = match ty {
                        Some(t) => self.ty_from_ast(t, &BTreeSet::new()),
                        None => Ty::Invalid,
                    };
                    let idx = self.prog.statics.len();
                    self.prog.statics.push(ConstInfo { name: name.clone(), package: package.to_string(), vis: it.vis.clone(), ty: t, value: None, file: it.span.file, span: it.span, is_mut: *is_mut });
                    self.prog.by_path.insert((package.to_string(), name.clone()), ResolvedItem::Static(idx));
                }
            }
        }
        for (file, package, pf) in files {
            self.file = *file;
            self.package = package.clone();
            for it in &pf.items {
                self.collect_item(it, package);
            }
        }
        self.check_impl_trait_visibility(files);
        self.evaluate_statics(files);
        self.check_initializers(files);
        self.collecting = false;
    }

    /// §5.5: `impl Trait for T` names a trait; one declared in another package must be visible.
    /// Run after every declaration is registered so declaration order cannot hide the check.
    fn check_impl_trait_visibility(&mut self, files: &[(FileId, String, ParsedFile)]) {
        for (file, package, pf) in files {
            self.file = *file;
            self.package = package.clone();
            for it in &pf.items {
                let ItemKind::Impl { trait_: Some(path), .. } = &it.kind else { continue };
                let Some(tr_name) = path.last().cloned() else { continue };
                let Some((pkg, vis)) = self.prog.traits.iter().find(|t| t.name == tr_name).map(|t| (t.package.clone(), t.vis.clone())) else { continue };
                self.require_visible(it.span, &tr_name, &pkg, &vis, "trait");
            }
        }
    }

    fn evaluate_statics(&mut self, files: &[(FileId, String, ParsedFile)]) {
        let mut pending: Vec<(usize, &Expr)> = files.iter().flat_map(|(_, _, pf)| &pf.items).filter_map(|it| match &it.kind {
            ItemKind::Static { init: Some(init), .. } => Some((it.span, init)),
            _ => None,
        }).map(|(span, init)| {
            let idx = self.prog.statics.iter().position(|s| s.span == span).expect("declared static");
            (idx, init)
        }).collect();
        loop {
            let mut waiting = Vec::new();
            let mut progress = false;
            for (idx, init) in pending {
                self.package = self.prog.statics[idx].package.clone();
                self.file = self.prog.statics[idx].file;
                let before = self.h.diags.len();
                if let Some(value) = self.const_eval(init) {
                    self.prog.statics[idx].value = Some(value);
                    progress = true;
                } else if self.h.diags.len() == before {
                    waiting.push((idx, init));
                }
            }
            pending = waiting;
            if pending.is_empty() || !progress {
                break;
            }
        }
    }

    fn check_initializers(&mut self, files: &[(FileId, String, ParsedFile)]) {
        for (file, package, pf) in files {
            self.file = *file;
            self.package = package.clone();
            for it in &pf.items {
                let (name, ty, init) = match &it.kind {
                    ItemKind::Const { name, ty, init, .. } => (name, ty.as_ref().and_then(|_| self.prog.consts.iter().find(|c| c.file == *file && c.span == it.span).map(|c| c.ty.clone())), init),
                    ItemKind::Static { name, ty, init, .. } => (name, ty.as_ref().and_then(|_| self.prog.statics.iter().find(|s| s.file == *file && s.span == it.span).map(|s| s.ty.clone())), init),
                    _ => continue,
                };
                let Some(init) = init else { continue };
                let want = ty.unwrap_or(Ty::Invalid);
                let got = self.check_expr_in_ctx(init, &want);
                self.check_int_in_ctx(init, &got, &want, name);
                if !self.type_compatible(&want, &got) && !matches!(got, Ty::Invalid) {
                    self.emit("E-0110", init.span, format!("初值类型不匹配：声明 {}，实际 {}", want.text(), got.text()), name, Some("§4.2：声明与初值必须类型兼容，求值成功不能替代类型检查".into()), Some("显式 `as` 转换，或修正声明".into()));
                }
            }
        }
    }

    fn declare_const(&mut self, it: &Item, package: &str) {
        let ItemKind::Const { name, .. } = &it.kind else { return };
        // F74: a duplicate `const` in the same package used to be pushed as a second ConstInfo
        // while `by_path` was overwritten with its index — so path lookup could see the latter
        // while `const_index`/`const_value` (bare-name lookup) saw the former. Reject it here,
        // before it can enter const-eval or any downstream stage, and leave the first declaration
        // (and its by_path entry) untouched.
        if let Some(first) = self.prog.consts.iter().find(|c| c.name == *name && c.package == package) {
            let first_span = first.span;
            let _ = first_span;
            self.emit(
                "E-0053",
                it.span,
                "const 重复声明",
                name,
                Some(format!("同一 package `{package}` 内 const `{name}` 必须唯一（§5.4）")),
                Some("改其中一个 const 的名字，或移到不同 package".into()),
            );
            return;
        }
        let idx = self.prog.consts.len();
        self.prog.consts.push(ConstInfo { name: name.clone(), package: package.to_string(), vis: it.vis.clone(), ty: Ty::Invalid, value: None, file: it.span.file, span: it.span, is_mut: false });
        self.prog.by_path.insert((package.to_string(), name.clone()), ResolvedItem::Const(idx));
    }

    fn evaluate_consts(&mut self, files: &[(FileId, String, ParsedFile)]) {
        let mut pending: Vec<(usize, &Expr)> = files.iter().flat_map(|(_, _, pf)| &pf.items).filter_map(|it| match &it.kind {
            ItemKind::Const { init: Some(init), .. } => Some((it.span, init)),
            _ => None,
        }).filter_map(|(span, init)| {
            // F74: a rejected duplicate const never entered `prog.consts`, so its initializer
            // must not be queued for const-eval either (that is what "不进入后续阶段" means).
            self.prog.consts.iter().position(|c| c.span == span).map(|idx| (idx, init))
        }).collect();
        loop {
            let mut waiting = Vec::new();
            let mut progress = false;
            for (idx, init) in pending {
                self.package = self.prog.consts[idx].package.clone();
                self.file = self.prog.consts[idx].file;
                let before = self.h.diags.len();
                if let Some(value) = self.const_eval(init) {
                    self.prog.consts[idx].value = Some(value);
                    progress = true;
                } else if self.h.diags.len() == before {
                    waiting.push((idx, init));
                }
            }
            pending = waiting;
            if pending.is_empty() || !progress {
                for (idx, _) in pending {
                    let name = self.prog.consts[idx].name.clone();
                    self.emit("E-0060", self.prog.consts[idx].span, "编译期求值遇到禁止构造", name, Some("const 初始值必须是编译期可求值的封闭构造（§2.12）".into()), None);
                }
                break;
            }
        }
    }

    fn collect_item(&mut self, it: &Item, package: &str) {
        let span = it.span;
        match &it.kind {
            ItemKind::Fn { sig, body } => {
                let _ = self.register_fn(sig, false, matches!(body, Body::Foreign), it, package, span);
            }
            ItemKind::Event { sig, body } => {
                let _ = self.register_fn(sig, true, matches!(body, Body::Foreign), it, package, span);
            }
            ItemKind::Struct { name, fields, .. } => {
                let generics: BTreeSet<String> = BTreeSet::new();
                let fs = fields.iter().map(|f| (f.name.clone(), self.ty_from_ast(&f.ty, &generics), f.vis.clone())).collect();
                let repr_c = it.attrs.iter().any(|a| a.name() == "repr" && a.has_ident("C"));
                let idx = self.prog.structs.len();
                self.prog.structs.push(StructInfo {
                    name: name.clone(), module: self.manifest_module.clone(), package: package.to_string(),
                    vis: it.vis.clone(), fields: fs,
                    repr_c, is_copy: false, has_drop: false, align: it.attr("align").and_then(|a| a.args.first()).and_then(|a| match a.value { Some(AttrValue::Int(i)) => Some(i as u32), _ => None }),
                    span,
                });
                self.prog.by_path.insert((package.to_string(), name.clone()), ResolvedItem::Struct(idx));
            }
            ItemKind::Enum { name, variants, .. } => {
                let generics = BTreeSet::new();
                let mut vs = Vec::new();
                let mut field_names = Vec::new();
                let mut next_disc = 0u64;
                for v in variants {
                    let mut payload: Vec<Ty> = v.tuple.iter().map(|(_, t)| self.ty_from_ast(t, &generics)).collect();
                    let more: Vec<Ty> = v.struct_fields.iter().map(|f| self.ty_from_ast(&f.ty, &generics)).collect();
                    payload.extend(more);
                    field_names.push(v.struct_fields.iter().map(|f| f.name.clone()).collect());
                    let disc = match &v.disc {
                        // §2.8 + D-25: an out-of-range discriminant is `E-0042`, never a wrap. This
                        // line used to be `v.disc.unwrap_or(next_disc as u128) as u64`, which folded
                        // `2^64` back to `0` before stage [7] could see it (F10) and overflowed
                        // `disc + 1` at `u64::MAX`; a literal wider than `u128` reached here at all
                        // only became possible with F51's parser fix.
                        None => next_disc,
                        Some(d) => match d.value().and_then(|x| u64::try_from(x).ok()) {
                            Some(u) => u,
                            None => {
                                let title = match d.value() {
                                    None => format!("字面量超出 i128：{}", d.lit.digits),
                                    Some(_) => format!("字面量超出可表示范围：{}", d.lit.digits),
                                };
                                self.emit(
                                    "E-0042",
                                    d.span,
                                    title,
                                    format!("枚举 `{name}` 的判别式装不进收集宽度 u64（D-25：标签恒为 `uint32_t`）"),
                                    Some("§2.8：不回绕、不饱和——回绕只属于运行时的 `wrapping_*`".into()),
                                    Some("把判别式改到 u32 以内".into()),
                                );
                                next_disc
                            }
                        },
                    };
                    next_disc = disc.saturating_add(1);
                    vs.push((v.name.clone(), payload, disc));
                }
                let repr_c = it.attrs.iter().any(|a| a.name() == "repr" && a.has_ident("C"));
                let idx = self.prog.enums.len();
                self.prog.enums.push(EnumInfo { name: name.clone(), package: package.to_string(), module: self.manifest_module.clone(), vis: it.vis.clone(), variants: vs, variant_field_names: field_names, repr_c, span });
                self.prog.by_path.insert((package.to_string(), name.clone()), ResolvedItem::Enum(idx));
            }
            ItemKind::Trait { name, items, is_unsafe, .. } => {
                let methods = items.iter().map(|i| i.name().to_string()).collect();
                let associated = items.iter().filter(|i| matches!(i.kind, ItemKind::TypeAlias { .. })).map(|i| i.name().to_string()).collect();
                // §4.14 object safety
                let object_safe_method = items.iter().find_map(|i| match &i.kind {
                    ItemKind::Fn { sig, .. } if !method_is_object_safe(sig) => Some(sig.name.clone()),
                    _ => None,
                });
                let object_safe = object_safe_method.is_none();
                let idx = self.prog.traits.len();
                self.prog.traits.push(TraitInfo { name: name.clone(), package: package.to_string(), module: self.manifest_module.clone(), vis: it.vis.clone(), methods, associated, is_unsafe: *is_unsafe, object_safe, object_safe_method });
                self.prog.by_path.insert((package.to_string(), name.clone()), ResolvedItem::Trait(idx));
                if !object_safe && it.attrs.iter().any(|a| a.name() == "object_safe_required") {
                    self.emit("E-0167", span, "trait 非对象安全", name, Some("泛型方法、Self 返回类型或不可分发方法使 dyn 不可用（§4.14）".into()), None);
                }
            }
            ItemKind::Const { .. } => {}
            ItemKind::Static { .. } => {}
            ItemKind::TypeAlias { name, ty, .. } => {
                let generics = BTreeSet::new();
                let t = self.ty_from_ast(ty, &generics);
                self.prog.aliases.insert(name.clone(), t.clone());
                self.prog.aliases.insert(format!("{package}::{name}"), t);
            }
            ItemKind::Chain { name, stmts, .. } => {
                let idx = self.prog.chains.len();
                self.prog.chains.push(ChainInfo {
                    name: name.clone(), package: package.to_string(), vis: it.vis.clone(),
                    nodes: Vec::new(), labels: BTreeMap::new(), stmts: stmts.clone(), file: span.file, span,
                });
                self.prog.by_path.insert((package.to_string(), name.clone()), ResolvedItem::Chain(idx));
            }
            ItemKind::Impl { trait_, self_ty, items, .. } => {
                let generics: BTreeSet<String> = BTreeSet::new();
                let st = self.ty_from_ast(self_ty, &generics);
                let ty_name = type_base_name(&st);
                for m in items {
                    match &m.kind {
                        ItemKind::Fn { sig, body } => {
                            let _ = self.register_fn_for_impl(sig, trait_.as_ref().and_then(|p| p.last().cloned()).unwrap_or_default(), &st, false, matches!(body, Body::Foreign), m, package, m.span);
                        }
                        ItemKind::Event { sig, body } => {
                            let _ = self.register_fn_for_impl(sig, trait_.as_ref().and_then(|p| p.last().cloned()).unwrap_or_default(), &st, true, matches!(body, Body::Foreign), m, package, m.span);
                        }
                        _ => {}
                    }
                }
                let idx = self.prog.impls.len();
                self.prog.impls.push(ImplInfo { trait_: trait_.as_ref().and_then(|p| p.last().cloned()), self_ty: st, methods: items.iter().map(|i| i.name().to_string()).collect(), span });
                if let Some(tr) = trait_.as_ref().and_then(|p| p.last()) {
                    for m in items {
                        self.prog.struct_of_trait_method.insert((format!("{tr}::{ty_name}"), m.name().to_string()), self.prog.fns.len().saturating_sub(1));
                    }
                    // §4.14 orphan rule: trait or type must belong to this module.
                    let trait_local = self.prog.traits.iter().any(|t| &t.name == tr);
                    let type_local = self.prog.structs.iter().any(|s| &s.name == &ty_name) || self.prog.enums.iter().any(|e| e.name == ty_name);
                    if !trait_local && !type_local && !is_std_path(package) {
                        self.emit("E-0168", m_span(items), "违反孤儿规则", format!("{tr} for {ty_name}"), Some("外部 trait 对外部 type 的 impl 会破坏 .infib 跨库 ABI 稳定性（§4.14）".into()), Some("包一层 newtype（§4.14）".into()));
                    }
                }
                let _ = idx;
            }
            ItemKind::ExternBlock { decls, .. } => {
                // §7.6.1: `#[link(name = "…")]` sits on the block, so every declaration inside it is
                // a member of that unit — that is what makes an A-track call require `unsafe`
                // (§4.7.5) and what the wrapper symbol is grouped by (§7.6.3 item 2).
                let saved = std::mem::replace(&mut self.cur_link_unit, it.attr("link").and_then(|a| a.str_arg("name")));
                for d in decls {
                    if let ItemKind::Fn { sig, .. } = &d.kind {
                        let idx = self.register_fn(sig, false, true, d, package, d.span);
                        // §7.6.4 + UB-010: the closed cross-boundary table is a stage [4] rule. A
                        // signature the back end could not emit has to be red *here*, not at stage
                        // [8] — and it must not be papered over at emission time either.
                        let f = self.prog.fns[idx].clone();
                        for g in crate::atrack::decl_gaps(d, &f.params, &f.ret, d.span) {
                            self.emit(g.code, g.span, g.title, g.label, g.note, g.help);
                        }
                    }
                }
                self.cur_link_unit = saved;
            }
            ItemKind::Union { name, .. } => {
                let idx = self.prog.structs.len();
                self.prog.structs.push(StructInfo { name: name.clone(), module: self.manifest_module.clone(), package: package.to_string(), vis: it.vis.clone(), fields: Vec::new(), repr_c: true, is_copy: true, has_drop: false, align: None, span });
                self.prog.by_path.insert((package.to_string(), name.clone()), ResolvedItem::Struct(idx));
            }
            ItemKind::MacroRules { .. } | ItemKind::Mod { .. } => {}
        }
    }

    fn register_fn(&mut self, sig: &FnSig, is_event: bool, is_foreign: bool, it: &Item, package: &str, span: Span) -> usize {
        let mut generics: BTreeSet<String> = BTreeSet::new();
        for g in &sig.generics {
            if !g.is_lifetime {
                generics.insert(g.name.clone());
            }
        }
        let params: Vec<(String, Ty)> = sig.params.iter().map(|p| (p.name.clone(), self.ty_from_ast(&p.ty, &generics))).collect();
        let ret = match &sig.ret {
            Some(t) => self.ty_from_ast(t, &generics),
            None => Ty::Unit,
        };
        // §4.7.3 lifetime elision: rules 1–3, otherwise E-1003.
        self.check_elision(sig, &params, &ret, span);
        let idx = self.prog.fns.len();
        let export_symbol = it
            .attr("export")
            .and_then(|a| a.positional.first())
            .and_then(|v| match v {
                AttrValue::Str(s) => Some(s.clone()),
                _ => None,
            })
            .or_else(|| {
                it.attr("export")
                    .and_then(|a| a.args.first())
                    .and_then(|a| match &a.value {
                        Some(AttrValue::Str(s)) => Some(s.clone()),
                        _ => None,
                    })
            });
        let f = FnInfo {
            name: sig.name.clone(), package: package.to_string(), module: self.manifest_module.clone(),
            vis: it.vis.clone(), params, ret, is_event, is_unsafe: sig.is_unsafe, is_foreign,
            file: span.file, span, self_ty: None,
            test_kind: if it.has_attr("test") { Some(TestKind::Test) } else if it.has_attr("bench") { Some(TestKind::Bench) } else { None },
            // §4.11: every function returning Result/Option carries an implicit `#[must_use]`.
            must_use: returns_fallible(&sig.ret),
            export_symbol,
            // §7.6.1: a declaration inside a `#[link]` block inherits that unit from the block; a
            // top-level `;`-bodied item carries it on itself (`#[link(name = "…")] fn f();`).
            link_unit: self.cur_link_unit.clone().or_else(|| it.attr("link").and_then(|a| a.str_arg("name"))),
        };
        self.prog.by_path.insert((package.to_string(), sig.name.clone()), ResolvedItem::Fn(idx));
        self.prog.fns.push(f);
        idx
    }

    fn register_fn_for_impl(&mut self, sig: &FnSig, trait_name: String, self_ty: &Ty, is_event: bool, is_foreign: bool, it: &Item, package: &str, span: Span) -> usize {
        let mut generics: BTreeSet<String> = BTreeSet::new();
        for g in &sig.generics {
            if !g.is_lifetime {
                generics.insert(g.name.clone());
            }
        }
        let mut params: Vec<(String, Ty)> = Vec::new();
        for p in &sig.params {
            let pt = substitute_self(&self.ty_from_ast(&p.ty, &generics), self_ty);
            params.push((p.name.clone(), pt));
        }
        let ret = match &sig.ret {
            Some(t) => {
                let r = self.ty_from_ast(t, &generics);
                substitute_self(&r, self_ty)
            }
            None => Ty::Unit,
        };
        self.self_ty = Some(self_ty.clone());
        self.check_elision(sig, &params, &ret, span);
        let idx = self.prog.fns.len();
        let name = if trait_name.is_empty() { sig.name.clone() } else { format!("{trait_name}::{}", sig.name) };
        self.prog.fns.push(FnInfo {
            name, package: package.to_string(), module: self.manifest_module.clone(), vis: it.vis.clone(),
            params, ret, is_event, is_unsafe: sig.is_unsafe, is_foreign, file: span.file, span,
            self_ty: Some(self_ty.clone()), test_kind: None, must_use: returns_fallible(&sig.ret), export_symbol: None,
            link_unit: None,
        });
        self.self_ty = None;
        let _ = it.vis;
        idx
    }

    /// §4.7.3 — elision only when all three rules apply, never a guessed lifetime.
    fn check_elision(&mut self, sig: &FnSig, params: &[(String, Ty)], ret: &Ty, span: Span) {
        let fn_span = sig.name_span;
        let out_has_ref = contains_ref_needing_lifetime(ret);
        if !out_has_ref {
            return;
        }
        let input_lifetimes: Vec<Option<&str>> = params.iter().map(|(_, t)| match t { Ty::Ref { lifetime, .. } => lifetime.as_deref(), _ => None }).collect();
        let has_self = params.first().map(|(n, _)| n == "self").unwrap_or(false);
        let explicit_inputs = input_lifetimes.iter().filter(|l| l.is_some()).count();
        let refs_without = input_lifetimes.iter().filter(|l| l.is_none()).count();
        // rule 1 assigns a fresh lifetime to each elided input; rules 2/3 then decide the output
        if refs_without > 0 && explicit_inputs == 0 && !has_self {
            self.emit("E-1003", fn_span, "生命周期无法唯一确定", format!("{}", sig.name), Some("省略规则 1–3 无法全部适用（§4.7.3）".into()), Some("为返回值显式写出 `'a` 标注".into()));
            let _ = span;
        } else if refs_without > 1 && !has_self && explicit_inputs == 0 {
            self.emit("E-1003", fn_span, "生命周期无法唯一确定", format!("{}", sig.name), Some("多个未标注的输入借用，规则 2 不适用（§4.7.3）".into()), Some("显式标注 `'a`，或改为只借用一个参数".into()));
        } else if has_self && refs_without > 0 {
            // rule 3: self's lifetime is assigned to elided outputs — always decidable
        }
    }

    // ---------------------------------------------------------------- body checking
    pub fn check_bodies(&mut self, files: &[(FileId, String, ParsedFile)]) {
        for (file, package, pf) in files {
            self.file = *file;
            self.package = package.clone();
            // §8.4: build every chain node table FIRST — the node count and the label set are what
            // §8.2 resolves goto("anchor") / goto(+N) against at compile time (E-0301).
            for it in &pf.items {
                if let ItemKind::Chain { name, stmts, .. } = &it.kind {
                    if let Some(idx) = self.prog.lookup_chain(name) {
                        let (nodes, labels) = build_node_table(self.src, stmts);
                        self.prog.chains[idx].nodes = nodes;
                        self.prog.chains[idx].labels = labels;
                    }
                }
            }
            for it in &pf.items {
                self.check_item(it);
            }
        }
        // `Copy` derive / implicit-copy legality (§4.7.1, §6.7)
        let structs = self.prog.structs.clone();
        for i in 0..self.prog.structs.len() {
            let all_copy = self.prog.structs[i].fields.iter().all(|(_, t, _)| self.copy_of_shallow(t, &structs));
            let derived = self.prog.structs[i].is_copy;
            self.prog.structs[i].is_copy = derived && all_copy;
        }
    }

    /// A shallow copy test that tolerates the not-yet-fixed-point `is_copy` set.
    fn copy_of_shallow(&self, t: &Ty, structs: &[StructInfo]) -> bool {
        match t {
            Ty::Adt(n) | Ty::Named(n) => structs.iter().find(|s| &s.name == n).map(|s| s.is_copy).unwrap_or(false),
            Ty::Ref { .. } | Ty::Ptr { .. } | Ty::Prim(_) | Ty::Bool | Ty::Unit | Ty::Str => true,
            Ty::Array { inner, .. } | Ty::Boxed { inner } | Ty::Rc { inner, .. } | Ty::Vec { inner } | Ty::Slice { inner } | Ty::Option { inner } => self.copy_of_shallow(inner, structs),
            Ty::Tuple(v) => v.iter().all(|x| self.copy_of_shallow(x, structs)),
            Ty::Result { ok, err } => self.copy_of_shallow(ok, structs) && self.copy_of_shallow(err, structs),
            _ => false,
        }
    }

    fn check_item(&mut self, it: &Item) {
        match &it.kind {
            ItemKind::Fn { sig, body } | ItemKind::Event { sig, body } => {
                self.check_body(sig, body, it);
            }
            ItemKind::Struct { name, fields, .. } => {
                let struct_idx = self.prog.structs.iter().position(|s| s.span == it.span);
                let mut seen: HashSet<String> = HashSet::new();
                for (i, f) in fields.iter().enumerate() {
                    let registered = struct_idx.and_then(|idx| self.prog.structs[idx].fields.get(i)).map(|(_, t, _)| t.clone()).unwrap_or(Ty::Invalid);
                    let t = self.validate_declared_dyn_types(&f.ty, &registered);
                    if let Some(idx) = struct_idx {
                        if let Some((_, registered, _)) = self.prog.structs[idx].fields.get_mut(i) {
                            *registered = t.clone();
                        }
                    }
                    if t == Ty::Invalid && !type_has_inline_resolution_diagnostic(&f.ty) {
                        self.emit("E-0131", f.span, "类型无法解析", &f.name, Some(format!("字段 `{}` 的类型 `{name}` 未知", f.name)), None);
                    }
                    if !seen.insert(f.name.clone()) {
                        self.emit("E-0053", f.span, "字段重复", &f.name, Some("同一 struct 内字段名必须唯一".into()), None);
                    }
                    // §4.15 recursive size: `struct L { next: L }` is infinite
                    if type_base_name(&t) == *name {
                        self.emit("E-0175", f.span, "递归尺寸无限", format!("{name}.{}", f.name), Some("直接递归的字段使 size_of 无限（§4.15）".into()), Some("插入 Box/Option<Box<..>> 断开尺寸环（§4.15）".into()));
                    }
                }
            }
            ItemKind::Const { .. } => {}
            ItemKind::Static { ty, .. } => {
                // F73: collect registered the declared type before traits were all in the table, so
                // `dyn Nope` / `dyn Generic` sat on the static unresolved. Validate it now (once,
                // alongside the body pass) and store the pruned type so later stages never see an
                // unsafe or unknown trait in a static's layout.
                if let Some(idx) = self.prog.statics.iter().position(|s| s.file == it.span.file && s.span == it.span) {
                    let registered = self.prog.statics[idx].ty.clone();
                    let concrete = match ty {
                        Some(t) => self.validate_declared_dyn_types(t, &registered),
                        None => Ty::Invalid,
                    };
                    self.prog.statics[idx].ty = concrete;
                }
            }
            ItemKind::TypeAlias { name, ty, .. } => {
                // F73: aliases were inserted with the collecting-time raw `Ty::Dyn(name)` and no
                // check_item branch ever revisited them. Re-run the §4.14 resolution/pruning now
                // and replace both the bare and package-qualified entries with the validated type.
                let key = format!("{}::{}", self.package, name);
                let registered = self.prog.aliases.get(&key).or_else(|| self.prog.aliases.get(name)).cloned().unwrap_or(Ty::Invalid);
                let concrete = self.validate_declared_dyn_types(ty, &registered);
                self.prog.aliases.insert(name.clone(), concrete.clone());
                self.prog.aliases.insert(key, concrete);
            }
            ItemKind::Impl { self_ty, items, .. } => {
                let impl_idx = self.prog.impls.iter().position(|im| im.span == it.span);
                let registered = impl_idx.map(|idx| self.prog.impls[idx].self_ty.clone()).unwrap_or(Ty::Invalid);
                let concrete = self.validate_declared_dyn_types(self_ty, &registered);
                if let Some(idx) = impl_idx {
                    self.prog.impls[idx].self_ty = concrete.clone();
                }
                let saved = std::mem::replace(&mut self.self_ty, Some(concrete));
                for m in items {
                    self.check_item(m);
                }
                self.self_ty = saved;
            }
            ItemKind::Chain { name, stmts, .. } => {
                // §8.2: goto resolution needs this chain's node table and label set while its body
                // is being checked, so install it before descending.
                let saved = std::mem::replace(&mut self.chain_nodes, self.prog.lookup_chain(name).map(|i| self.prog.chains[i].nodes.clone()).unwrap_or_default());
                let saved_chain = std::mem::replace(&mut self.cur_chain, self.prog.lookup_chain(name));
                let saved_node = self.cur_node;
                // §8.4: walk the top-level statements keeping the node cursor — a relative
                // `goto(+N)` is bounded by the *current* node, not by the node count.
                let mut next_node = 0i64;
                self.in_chain = true;
                for s in stmts {
                    if matches!(&s.kind, StmtKind::Expr { .. }) {
                        self.cur_node = next_node;
                        next_node += 1;
                    }
                    self.check_stmt(s);
                }
                self.in_chain = false;
                self.cur_node = saved_node;
                self.cur_chain = saved_chain;
                self.chain_nodes = saved;
            }
            _ => {}
        }
    }

    fn check_body(&mut self, sig: &FnSig, body: &Body, it: &Item) {
        let fn_idx = self.prog.fns.iter().position(|f| f.file == it.span.file && f.span == it.span).expect("registered function");
        let mut f = self.prog.fns[fn_idx].clone();
        if let Some(ret) = &sig.ret {
            f.ret = self.validate_declared_dyn_types(ret, &f.ret);
        }
        for (param, (_, ty)) in sig.params.iter().zip(&mut f.params) {
            *ty = self.validate_declared_dyn_types(&param.ty, ty);
        }
        self.prog.fns[fn_idx] = f.clone();
        self.ret_ty = f.ret.clone();
        self.push_scope();
        for (param, (_, ty)) in sig.params.iter().zip(&f.params) {
            self.declare(&param.name, ty.clone(), param.mutable);
        }
        match body {
            Body::Block(b) => self.check_block_inner(b, Some(self.ret_ty.clone())),
            Body::Embed(e) => self.check_embed(e, it),
            Body::Foreign => {
                // §3.3: `;` means A-track extern or host-provided event. Only *top-level* items
                // reach here — `check_item` does not descend into an `extern` block's declarations
                // (they have no body to check), so the old `in_extern_block(it)` helper could only
                // ever answer for an item that is not in a block. It is deleted rather than kept as
                // a `false` constant: a constant judge is how the D3 audit found this one
                // (docs/BACKLOG.md D3 接手要点 (2)).
                if !it.attrs.iter().any(|a| a.name() == "link") {
                    // host event (§11) — no body is legal for `event`
                    if !matches!(it.kind, ItemKind::Event { .. }) {
                        self.emit("E-0720", sig.span, "无本地实现缺少声明", &sig.name, Some("函数体为 `;` 时必须由 #[link] extern 块或宿主提供（§3.3/§7.6.1）".into()), None);
                    }
                }
            }
        }
        // §4.10 rule 6 / §3.3: a tail expression supplies the return value; otherwise the body
        // must return unit or end in `return`.
        if let Body::Block(b) = body {
            match &b.tail {
                Some(t) => {
                    // The tail was already checked inside the block's own scope (see check_block);
                    // re-checking it here would evaluate it after that scope was popped and report a
                    // false "undeclared identifier" for every binding the block introduced.
                    if !expr_always_returns(t) {
                        let ty = self.prog.ty(t.span).cloned().unwrap_or(Ty::Invalid);
                        self.coerce_return(&ty, t.span, &sig.name, Some(t));
                    }
                }
                None => {
                    if !matches!(self.ret_ty, Ty::Unit | Ty::Never | Ty::Invalid) && !block_always_returns(b) {
                        self.emit("E-0053", sig.span, "缺少返回值", format!("{}", sig.name), Some("函数体没有尾表达式，也不是每条路径都显式 return（P5 零隐式 return，§1.1）".into()), Some("补尾表达式或让每条路径都显式 `return v;`".into()));
                    }
                }
            }
        }
        self.pop_scope();
    }

    fn type_compatible(&self, want: &Ty, got: &Ty) -> bool {
        if type_compatible(want, got) {
            return true;
        }
        match (want, got) {
            (Ty::Dyn(trait_name), Ty::Named(type_name) | Ty::Adt(type_name)) => {
                let trait_safe = self.prog.traits.iter().find(|tr| tr.name == *trait_name).map(|tr| tr.object_safe).unwrap_or(false);
                trait_safe && self.prog.impls.iter().any(|im| im.trait_.as_deref() == Some(trait_name) && type_base_name(&im.self_ty) == *type_name)
            }
            _ => false,
        }
    }

    /// §2.8 with §4.13: an adaptable integer literal takes the context type, but only as far as that
    /// type can represent it — the same "no wrap, no saturate" rule §2.8 states for suffixed
    /// literals. Only a value whose own inferred type is still `Ty::IntLit` is checked here: once
    /// §2.8 has given a literal a type of its own (non-decimal beyond `i32`), a miss against the
    /// context is the `E-0110` the caller reports, not a second diagnostic for one root cause (F36).
    fn check_int_in_ctx(&mut self, e: &Expr, got: &Ty, want: &Ty, site: &str) {
        if !matches!(got, Ty::IntLit) {
            return;
        }
        let p = match want {
            Ty::Prim(p) => *p,
            Ty::Ref { inner, .. } | Ty::Boxed { inner } => match &**inner {
                Ty::Prim(p) => *p,
                _ => return,
            },
            _ => return,
        };
        if !p.is_integer() {
            return;
        }
        let v = match adaptable_int_value(e) {
            Some(v) => v,
            None => return,
        };
        if !int_value_fits(p, v) {
            let pos = self.pos(e.span);
            if self.h.diags.iter().any(|d| d.code == "E-0042" && d.file == e.span.file && d.pos == pos) {
                return;
            }
            self.emit("E-0042", e.span, format!("字面量超出可表示范围：{}（目标类型 {}）", v, p.text()), site, Some("§2.8：不回绕、不饱和；§4.13 让无后缀字面量取上下文类型".into()), Some(format!("换个落得进 {} 的值，或把目标类型换宽", p.text())));
        }
    }

    /// §2.8: `-5` is unary minus over the literal `5`, and the negated value must still be
    /// representable in the literal's own type — that is what makes `-128i8` legal and `-1u32` a
    /// range error. A literal with no suffix has no type of its own yet, so it is the context's
    /// problem (`check_int_in_ctx`), not this one; a non-literal operand is left to stage [8],
    /// which refuses `-x` on an unsigned type by name.
    fn negated_literal_check(&mut self, operand: &Expr, p: Prim, span: Span) {
        if p.is_signed() || p.is_float() {
            return;
        }
        let i = match &operand.kind {
            ExprKind::Lit(Lit::Int(i)) => i,
            _ => return,
        };
        if i.value.map(|v| v == 0).unwrap_or(true) {
            return;
        }
        let (code, msg) = match &i.suffix {
            Some(suf) => ("E-0043", format!("带后缀字面量溢出：-{}{}", i.digits, suf)),
            None => ("E-0042", format!("字面量超出可表示范围：-{}（该字面量的类型是 {}）", i.digits, p.text())),
        };
        self.emit(code, span, msg, &i.digits, Some("§2.8：负数是一元负号加字面量；加宽后整体必须落在目标类型范围内".into()), Some("换更宽后缀，或改用 std.num 的显式包装运算".into()));
    }

    fn coerce_return(&mut self, ty: &Ty, span: Span, name: &str, value: Option<&Expr>) {
        if matches!(self.ret_ty, Ty::Unit | Ty::Invalid | Ty::Never) && matches!(ty, Ty::Unit | Ty::Invalid) {
            return;
        }
        if let Some(e) = value {
            let want = self.ret_ty.clone();
            self.check_int_in_ctx(e, ty, &want, name);
        }
        if !self.type_compatible(&self.ret_ty, ty) {
            self.emit("E-0110", span, format!("返回值类型不匹配：期望 {}，实际 {}", self.ret_ty.text(), ty.text()), name, Some("§4.2：赋值、参数、返回值、泛型实参必须 100% 类型兼容".into()), Some("显式 `as` 转换，或修正签名".into()));
        }
    }

    pub fn check_block(&mut self, b: &Block) {
        self.check_block_inner(b, None);
    }

    fn check_block_inner(&mut self, b: &Block, expected: Option<Ty>) {
        self.push_scope();
        for s in &b.stmts {
            self.check_stmt(s);
        }
        if let Some(t) = &b.tail {
            match expected {
                Some(want) => { let _ = self.check_expr_in_ctx(t, &want); }
                None => { let _ = self.check_expr(t); }
            }
        }
        self.pop_scope();
    }

    pub fn check_stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Let { is_var, name, ty, init, name_span } => {
                let declared = ty.as_ref().map(|t| self.ty_from_ast(t, &BTreeSet::new()));
                let actual = match init {
                    Some(e) => {
                        let t = match &declared {
                            Some(want) => self.check_expr_in_ctx(e, want),
                            None => self.check_expr(e),
                        };
                        if let Some(d) = &declared {
                            if !self.type_compatible(d, &t) && !matches!(t, Ty::Invalid) {
                                self.emit("E-0110", e.span, format!("绑定类型不匹配：声明 {}，实际 {}", d.text(), t.text()), name, Some("§4.2 无隐式转换（UB-001）".into()), Some("显式 `as`，或修正声明".into()));
                            }
                            self.check_int_in_ctx(e, &t, d, name.as_str());
                        }
                        t
                    }
                    None => declared.clone().unwrap_or(Ty::Invalid),
                };
                if ty.is_none() && init.is_none() {
                    // Every annotation that fails to resolve reports where it failed (a broken type is
                    // the parser's, an unevaluable array length is `ty_from_ast`'s), so this fallback is
                    // only for the shape its own note names — one root cause, one diagnostic (F36).
                    self.emit("E-0131", s.span, "绑定类型无法确定", name, Some("既无类型标注也无初始化表达式（§4.1）".into()), None);
                }
                // §4.13 rule 2's priority order: the explicit annotation outranks the literal. A
                // binding written `var x: u8 = 0;` is `u8` — leaving it as `Ty::IntLit` let the
                // annotation be dropped on the floor, and `let y: u32 = x;` then passed (UB-001).
                // With no annotation, an integer literal defaults to `i32`, and §2.8's range rule is
                // then checked against that default.
                let actual = match (&actual, &declared) {
                    (_, Some(d)) if matches!(d, Ty::Dyn(_)) && self.type_compatible(d, &actual) => d.clone(),
                    (Ty::IntLit, Some(d)) => d.clone(),
                    (Ty::IntLit, None) => {
                        if let Some(e) = init {
                            self.check_int_in_ctx(e, &Ty::IntLit, &Ty::Prim(Prim::I32), name.as_str());
                        }
                        Ty::Prim(Prim::I32)
                    }
                    _ => actual,
                };
                self.declare(name, actual, *is_var);
                let _ = name_span;
            }
            StmtKind::Assign { target, op, value } => {
                let tt = self.check_place(target);
                let vt = if matches!(tt, Ty::Invalid) { self.check_expr(value) } else { self.check_expr_in_ctx(value, &tt) };
                if !self.type_compatible(&tt, &vt) && !matches!(vt, Ty::Invalid) && !matches!(tt, Ty::Invalid) {
                    self.emit("E-0110", value.span, format!("赋值类型不匹配：左值 {}，右值 {}", tt.text(), vt.text()), "赋值", Some("§4.2 无隐式转换".into()), None);
                }
                self.check_int_in_ctx(value, &vt, &tt, "赋值");
                // §4.3: assigning to a `let` binding is E-0120
                let name = match &target.kind { ExprKind::Ident(x) => Some(x.clone()), ExprKind::Path(p) => p.last().cloned(), _ => None };
                if let Some(name) = name {
                    if let Some((ty, mutable)) = self.lookup(&name) {
                        if !mutable {
                            self.emit("E-0120", target.span, "修改 let 不可变绑定", &name, Some("§4.3：let 是不可变绑定".into()), Some(format!("改 `var {name} = …`，或使用 `std.sync.RefCell`")));
                        }
                        let _ = ty;
                    } else {
                        self.emit("E-0101", target.span, "未声明的标识符", &name, Some("INFY 无隐式变量声明（P5 零隐式，§1.1）".into()), None);
                    }
                }
                let _ = op;
            }
            StmtKind::Expr { expr, linkage } => {
                let t = self.check_expr(expr);
                // §4.11: Result/Option values are #[must_use] by default
                if matches!(t, Ty::Result { .. } | Ty::Option { .. }) {
                    self.emit("W-0170", expr.span, "丢弃 Result/Option 值", "该调用的结果未被使用", Some("所有返回 Result/Option 的函数默认带 #[must_use]（§4.11）".into()), Some("处理错误，或 `let _ = …;`".into()));
                }
                for lb in linkage {
                    self.check_linkage(lb);
                }
                if !linkage.is_empty() && !self.in_chain {
                    self.emit("E-0300", s.span, "连携块缺少链宿主", "连携块只能出现在 chain 体内", Some("§8.1：连携语句挂载于 chain 宿主语句之后".into()), Some("把该语句移入 `chain { … }`".into()));
                }
            }
            StmtKind::If { cond, then, else_ } => {
                let ct = self.check_expr(cond);
                if !matches!(ct, Ty::Bool) && !matches!(ct, Ty::Invalid) {
                    self.emit("E-0110", cond.span, "if 条件必须是 bool", format!("实际类型 {}", ct.text()), Some("§4.3：无隐式真值判断（P5 零隐式）".into()), None);
                }
                self.check_block(then);
                if let Some(e) = else_ {
                    match &**e {
                        ElseBranch::Block(b) => self.check_block(b),
                        ElseBranch::If(s) => self.check_stmt(s),
                    }
                }
            }
            StmtKind::While { cond, body } => {
                let ct = self.check_expr(cond);
                if !matches!(ct, Ty::Bool) && !matches!(ct, Ty::Invalid) {
                    self.emit("E-0110", cond.span, "while 条件必须是 bool", format!("实际类型 {}", ct.text()), None, None);
                }
                self.check_block(body);
            }
            StmtKind::Loop { body, .. } => self.check_block(body),
            StmtKind::For { pat, iter, body, .. } => {
                let it_ty = self.check_expr(iter);
                let item_ty = iterator_item(&it_ty, &self.prog).unwrap_or(Ty::Invalid);
                self.push_scope();
                self.bind_pat(pat, item_ty);
                self.check_block(body);
                self.pop_scope();
            }
            StmtKind::Match { scrut, arms } => {
                let st = self.check_expr(scrut);
                let _ = self.check_match(arms, &st, s.span, None);
            }
            StmtKind::Unsafe(b) => {
                // §4.7.5: every unsafe block must be followed by `// infy-safety:` — W-1030.
                let saved = std::mem::replace(&mut self.in_unsafe, true);
                self.check_block(b);
                self.in_unsafe = saved;
            }
            StmtKind::Defer(b) => {
                let saved = self.in_defer;
                self.in_defer = true;
                self.check_block(b);
                self.in_defer = saved;
            }
            StmtKind::ConstAssert { cond, .. } => {
                match self.const_eval(cond) {
                    Some(ConstValue::Bool(true)) | None => {}
                    Some(ConstValue::Bool(false)) => self.emit("E-0063", s.span, "const_assert 失败", "断言条件为假", Some("§2.12：编译期断言".into()), Some("修正断言或值；可用 [lints] allow（§9.6）".into())),
                    Some(_) => self.emit("E-0063", s.span, "const_assert 条件非 bool", "断言必须是布尔常量", None, None),
                }
            }
            StmtKind::Break { value, .. } | StmtKind::Return { value } => {
                if self.in_defer {
                    self.emit("E-0074", s.span, "defer 内非法控制流", "defer 块不得改变退出流", Some("§3.13：defer 的执行时机已定".into()), None);
                }
                if let Some(v) = value {
                    let t = if matches!(&s.kind, StmtKind::Return { .. }) {
                        let want = self.ret_ty.clone();
                        self.check_expr_in_ctx(v, &want)
                    } else {
                        self.check_expr(v)
                    };
                    if matches!(&s.kind, StmtKind::Return { .. }) {
                        self.coerce_return(&t, v.span, "return", Some(v));
                    }
                } else if matches!(&s.kind, StmtKind::Return { .. }) && !matches!(self.ret_ty, Ty::Unit | Ty::Never) {
                    self.emit("E-0053", s.span, "return 缺少值", format!("期望返回 {}", self.ret_ty.text()), None, None);
                }
            }
            StmtKind::Continue { .. } => {
                if self.in_defer {
                    self.emit("E-0074", s.span, "defer 内非法控制流", "defer 块不得 continue", Some("§3.13".into()), None);
                }
            }
            StmtKind::Pause | StmtKind::Stop => {}
            StmtKind::Label { .. } => {}
            StmtKind::NestedItem(it) => {
                self.emit("E-0053", it.span, "声明出现在语句位置", it.name(), Some("§3.5 的 statement 集合不含声明（嵌套函数不在 v2.0 文法内）".into()), Some("把该声明移到文件顶层".into()));
            }
        }
    }

    fn check_linkage(&mut self, lb: &LinkageBlock) {
        let n_nodes = self.chain_nodes.len().max(1) as i128;
        for s in &lb.stmts {
            match s {
                LinkageStmt::Goto(target) => match target {
                    GotoTarget::Named(name) => {
                        if !self.chain_nodes_labels().contains(name) {
                            self.emit("E-0301", lb.span, "goto 目标编译期不可解析", format!("链内无锚点 `{name}`"), Some("§8.2/UB-013：命名锚点必须在同链内声明".into()), Some("补 `label {name}:` 或改用现有锚点".into()));
                        }
                    }
                    GotoTarget::Abs(i) => {
                        if *i as i128 >= n_nodes.max(0) {
                            self.emit("E-0301", lb.span, "goto 绝对索引越界", format!("节点数 {}，目标 {i}", n_nodes), Some("§8.2".into()), None);
                        }
                        self.emit("N-0800", lb.span, "goto 使用绝对索引", "源码改动会移动节点（§8.4 第 6 条）", None, Some("改用命名锚点".into()));
                    }
                    GotoTarget::Rel(d) => {
                        // §8.2: `goto(+N)` / `goto(-N)` are relative to the CURRENT node index
                        let cur = self.cur_node as i128;
                        let tgt = cur + d;
                        if tgt < 0 || tgt >= n_nodes {
                            self.emit("E-0301", lb.span, "goto 相对偏移越界", format!("目标 {tgt} 不在 [0, {n_nodes})"), Some("§8.2 编译期即可判定".into()), None);
                        }
                    }
                },
                LinkageStmt::Start { chain, node, .. } => {
                    if let Some(ci) = self.prog.lookup_chain(chain) {
                        let (pkg, vis) = (self.prog.chains[ci].package.clone(), self.prog.chains[ci].vis.clone());
                        self.require_visible(lb.span, chain, &pkg, &vis, "chain");
                    }
                    if self.prog.lookup_chain(chain).is_none() {
                        self.emit("E-0800", lb.span, "链不存在", format!("start(chain = {chain})"), Some("§8.2：链名编译期必须可解析".into()), None);
                    } else if let Some(StartNode::Anchor(a)) = node {
                        let ok = self.prog.lookup_chain(chain).map(|i| self.prog.chains[i].labels.contains_key(a)).unwrap_or(false);
                        if !ok {
                            self.emit("E-0801", lb.span, "链锚点不存在", format!("链 {chain} 无锚点 `{a}`"), Some("§8.2".into()), None);
                        }
                    }
                }
                LinkageStmt::If { cond, then, else_ } => {
                    let t = self.check_expr(cond);
                    if !matches!(t, Ty::Bool) && !matches!(t, Ty::Invalid) {
                        self.emit("E-0110", lb.span, "连携 if 条件必须是 bool", format!("实际 {t}", t = t.text()), None, None);
                    }
                    for x in then {
                        let l = LinkageBlock { stmts: vec![x.clone()], span: lb.span };
                        self.check_linkage(&l);
                    }
                    for x in else_.iter().flatten() {
                        let l = LinkageBlock { stmts: vec![x.clone()], span: lb.span };
                        self.check_linkage(&l);
                    }
                }
                LinkageStmt::Plain(st) => self.check_stmt(st),
                LinkageStmt::StartFlag | LinkageStmt::Pause | LinkageStmt::Stop | LinkageStmt::Resume => {}
            }
        }
    }

    fn chain_nodes_labels(&self) -> Vec<String> {
        // §8.2: anchors belong to the chain being checked; `cur_chain` is installed by the
        // chain arm of check_item, so a second chain in the same file cannot borrow the first
        // chains labels.
        self.cur_chain.map(|i| self.prog.chains[i].labels.keys().cloned().collect()).unwrap_or_default()
    }

    fn check_place(&mut self, e: &Expr) -> Ty {
        let t = self.check_expr(e);
        match &e.kind {
            ExprKind::Ident(_) | ExprKind::Field { .. } | ExprKind::Index { .. } | ExprKind::Deref { .. } | ExprKind::Path(_) => t,
            _ => {
                self.emit("E-0053", e.span, "左值必须是 place expression", "此处不能赋值", Some("§3.5：assign_stmt = place_expr \"=\" expr".into()), None);
                Ty::Invalid
            }
        }
    }

    /// §3.12: exhaustiveness + reachability + or-pattern binding consistency.
    fn check_match(&mut self, arms: &[MatchArm], scrut: &Ty, span: Span, expected: Option<Ty>) -> bool {
        let mut invalid = false;
        for a in arms {
            self.push_scope();
            invalid |= self.bind_pat(&a.pat, scrut.clone());
            if let Some(g) = &a.guard {
                let t = self.check_expr(g);
                if !matches!(t, Ty::Bool) && !matches!(t, Ty::Invalid) {
                    self.emit("E-0110", g.span, "match 守卫必须是 bool", format!("实际 {t}", t = t.text()), None, None);
                }
            }
            match &a.body {
                ArmBody::Expr(e) => {
                    match &expected {
                        Some(want) => { let _ = self.check_expr_in_ctx(e, want); }
                        None => { let _ = self.check_expr(e); }
                    }
                }
                ArmBody::Block(b) => self.check_block_inner(b, expected.clone()),
            }
            self.pop_scope();
            // §3.12 or-pattern binding sets must be identical
            if let PatKind::Or(alts) = &a.pat.kind {
                let sets: Vec<BTreeSet<String>> = alts.iter().map(|p| pat_bindings(p)).collect();
                if let Some(first) = sets.first() {
                    for s in sets.iter().skip(1) {
                        if s != first {
                            self.emit("E-0072", a.pat.span, "或模式绑定集不一致", "两侧必须绑定同名同类型集合", Some("§3.12".into()), Some("补齐缺失绑定，或改为 `_` 以外的同一集合".into()));
                            break;
                        }
                    }
                }
            }
            if pat_depth(&a.pat) > 32 {
                self.emit("E-0073", a.pat.span, "模式嵌套过深", "深度超过 32", Some("§3.12".into()), Some("拆成嵌套 match".into()));
            }
        }
        // reachability: an arm whose pattern space is a subset of all earlier arms is unreachable
        for i in 1..arms.len() {
            if pat_is_subsumed(&arms[i].pat, &arms[..i]) {
                self.emit("E-0071", arms[i].span, "不可达匹配臂", "该臂与前面的臂完全重叠", Some("§3.12：按臂顺序构造互斥子空间".into()), Some("删除该臂".into()));
            }
        }
        // guards do not count toward exhaustiveness (§3.12)
        let has_wild = arms.iter().any(|a| a.guard.is_none() && pat_covers_all(&a.pat));
        let exhaustive = match scrut {
            Ty::Bool => covers_bool(arms),
            Ty::Adt(name) | Ty::Named(name) => covers_enum(arms, name, &self.prog) || has_wild,
            // §4.1: `Option`/`Result` are the built-in variants of a closed set, so listing
            // `Some`+`None` (or `Ok`+`Err`) is exhaustive without a `_` arm.
            Ty::Option { .. } => covers_named_variants(arms, &["Some", "None"]) || has_wild,
            Ty::Result { .. } => covers_named_variants(arms, &["Ok", "Err"]) || has_wild,
            Ty::Prim(p) => covers_int_range(arms, *p) || has_wild,
            _ => has_wild,
        };
        if !exhaustive {
            let missing = match scrut {
                Ty::Adt(name) | Ty::Named(name) => format!("枚举 {name} 有未覆盖的变体"),
                Ty::Option { .. } => "Option 有未覆盖的构造器".to_string(),
                Ty::Result { .. } => "Result 有未覆盖的构造器".to_string(),
                Ty::Bool => "缺少 `false` 或 `true` 臂".to_string(),
                _ => "存在未覆盖的取值".to_string(),
            };
            self.emit("E-0070", span, format!("match 不穷尽：{missing}"), "此处", Some("§3.12：守卫不参与穷尽性判定".into()), Some("补臂，或显式写 `_ => …`（枚举建议列全变体，§3.12 W-0070）".into()));
        }
        if scrut_is_enum(scrut) && has_wild && !arms.iter().any(|a| matches!(a.pat.kind, PatKind::Wildcard) && a.guard.is_none() && false) {
            self.emit("W-0070", span, "枚举 match 使用 `_` 掩盖新变体", "下游新增变体将被静默忽略", Some("§3.12：领域无关的健壮性要求".into()), Some("列全变体".into()));
        }
        invalid
    }

    fn bind_pat(&mut self, p: &Pat, ty: Ty) -> bool {
        if let PatKind::Lit(Lit::Int(i)) = &p.kind {
            let got = self.int_lit_ty(i, p.span, false);
            self.check_int_in_ctx(&Expr::new(ExprKind::Lit(Lit::Int(i.clone())), p.span), &got, &ty, "模式字面量");
            if !self.type_compatible(&ty, &got) && !matches!(got, Ty::Invalid) {
                self.emit("E-0110", p.span, format!("模式字面量类型不匹配：期望 {}，实际 {}", ty.text(), got.text()), "模式", Some("§3.12 字面量按 §4.4 与 scrutinee 比较；§4.2 禁止隐式转换".into()), Some("换成与 scrutinee 同类型的字面量".into()));
            }
        }
        match &p.kind {
            PatKind::Binding { name, sub, .. } => {
                self.declare(name, ty.clone(), false);
                match sub {
                    Some(sub) => self.bind_pat(sub, ty),
                    None => false,
                }
            }
            PatKind::Tuple(v) => {
                let mut invalid = false;
                for (i, sub) in v.iter().enumerate() {
                    let t = match &ty { Ty::Tuple(ts) => ts.get(i).cloned().unwrap_or(Ty::Invalid), _ => Ty::Invalid };
                    invalid |= self.bind_pat(sub, t);
                }
                invalid
            }
            PatKind::Constructor { path, args, fields, .. } => {
                if matches!(ty, Ty::Invalid) {
                    self.bind_invalid_pattern(p);
                    return true;
                }
                if !fields.is_empty() && path.len() >= 2 {
                    let payload = match self.ctor_payload(path, &ty) {
                        Ok(payload) => payload,
                        Err(reason) => {
                            self.pattern_mismatch(p, &ty, reason);
                            return true;
                        }
                    };
                    let owner = path[..path.len() - 1].join("::");
                    let ei = self.prog.enum_by_name(&owner).expect("checked by ctor_payload");
                    let variant = path.last().expect("constructor has a name");
                    let vi = self.prog.enums[ei].variants.iter().position(|(name, _, _)| name == variant).expect("checked by ctor_payload");
                    let names = self.prog.enums[ei].variant_field_names[vi].clone();
                    let mut invalid = false;
                    for (fname, sub) in fields {
                        let t = names.iter().position(|name| name == fname).and_then(|i| payload.get(i)).cloned().unwrap_or(Ty::Invalid);
                        invalid |= self.bind_pat(sub, t);
                    }
                    return invalid;
                }
                // §3.12: a struct pattern is `ident { pat_field }`, so its *last* segment is the
                // struct name and fields bind by name.
                if !fields.is_empty() {
                    let owner = path.last().cloned().unwrap_or_default();
                    let expected = match &ty { Ty::Adt(n) | Ty::Named(n) => Some(n.as_str()), _ => None };
                    let si = expected.filter(|n| *n == owner).and_then(|n| self.prog.struct_by_name(n));
                    let Some(si) = si else {
                        let reason = if self.prog.struct_by_name(&owner).is_none() {
                            format!("未知结构体 `{owner}`")
                        } else {
                            format!("结构体 `{owner}` 不属于 scrutinee 类型 {}", ty.text())
                        };
                        self.pattern_mismatch(p, &ty, reason);
                        return true;
                    };
                    let mut invalid = false;
                    for (fname, sub) in fields {
                        let t = self.prog.structs[si].fields.iter().find(|(n, _, _)| n == fname).map(|(_, ty, _)| ty.clone()).unwrap_or(Ty::Invalid);
                        invalid |= self.bind_pat(sub, t);
                    }
                    return invalid;
                }
                // A variant pattern is `Enum::Variant(pat_list)` — every segment but the last is
                // the *owner*, the last is the *variant* (D-56(a)).
                let payload = match self.ctor_payload(path, &ty) {
                    Ok(payload) => payload,
                    Err(reason) => {
                        self.pattern_mismatch(p, &ty, reason);
                        return true;
                    }
                };
                let mut invalid = false;
                for (sub, t) in args.iter().zip(payload.iter()) {
                    invalid |= self.bind_pat(sub, t.clone());
                }
                invalid
            }
            PatKind::Path(path) => self.check_path_pattern(p, path, &ty),
            PatKind::Slice(v, rest) => {
                let inner = match &ty { Ty::Array { inner, .. } | Ty::Slice { inner } | Ty::Vec { inner } => (**inner).clone(), _ => Ty::Invalid };
                let mut invalid = false;
                for sub in v {
                    invalid |= self.bind_pat(sub, inner.clone());
                }
                if let Some(r) = rest {
                    invalid |= self.bind_pat(r, Ty::Vec { inner: Box::new(inner) });
                }
                invalid
            }
            PatKind::Or(v) | PatKind::Exclude(v) => {
                let mut invalid = false;
                for sub in v {
                    invalid |= self.bind_pat(sub, ty.clone());
                }
                invalid
            }
            PatKind::Range { lo, hi, .. } => {
                let mut invalid = self.bind_pat(lo, ty.clone());
                invalid |= self.bind_pat(hi, ty.clone());
                invalid
            }
            _ => false,
        }
    }

    /// §3.12 + §4.1: the payload types a constructor pattern binds against, in the order its
    /// sub-patterns consume them. The owner must be the scrutinee's own type; failure is diagnosed
    /// as `E-0075` at the pattern instead of cascading to `E-0101` in its arm body (D-73).
    fn ctor_payload(&self, path: &[String], ty: &Ty) -> Result<Vec<Ty>, String> {
        let last = path.last().ok_or_else(|| "构造器模式缺少名字".to_string())?;
        if path.len() >= 2 {
            let owner = path[..path.len() - 1].join("::");
            let expected = match ty {
                Ty::Adt(n) | Ty::Named(n) => Some(n.as_str()),
                _ => None,
            };
            let ei = self.prog.enum_by_name(&owner).ok_or_else(|| format!("未知枚举 `{owner}`"))?;
            if expected != Some(owner.as_str()) {
                return Err(format!("枚举 `{owner}` 不属于 scrutinee 类型 {}", ty.text()));
            }
            return self.prog.enums[ei].variants.iter().find(|(v, _, _)| v == last).map(|(_, p, _)| p.clone()).ok_or_else(|| format!("枚举 `{owner}` 没有变体 `{last}`"));
        }
        match (ty, last.as_str()) {
            (Ty::Option { inner }, "Some") => Ok(vec![(**inner).clone()]),
            (Ty::Result { ok, .. }, "Ok") => Ok(vec![(**ok).clone()]),
            (Ty::Result { err, .. }, "Err") => Ok(vec![(**err).clone()]),
            _ => Err(format!("构造器 `{last}` 不能匹配 scrutinee 类型 {}", ty.text())),
        }
    }

    fn check_path_pattern(&mut self, p: &Pat, path: &[String], ty: &Ty) -> bool {
        if matches!(ty, Ty::Invalid) || path.is_empty() {
            return false;
        }
        let last = &path[path.len() - 1];
        if path.len() == 1 {
            let matches_builtin = match (ty, last.as_str()) {
                (Ty::Option { .. }, "Some" | "None") => true,
                (Ty::Result { .. }, "Ok" | "Err") => true,
                _ => false,
            };
            if matches!(last.as_str(), "Some" | "None" | "Ok" | "Err") && !matches_builtin {
                self.pattern_mismatch(p, ty, format!("构造器 `{last}` 不能匹配 scrutinee 类型 {}", ty.text()));
                return true;
            }
            return false;
        }
        let owner = path[..path.len() - 1].join("::");
        if self.const_index(last, Some(&owner)).is_some() {
            return false;
        }
        let expected = match ty { Ty::Adt(n) | Ty::Named(n) => Some(n.as_str()), _ => None };
        let reason = match self.prog.enum_by_name(&owner) {
            None => Some(format!("未知枚举 `{owner}`")),
            Some(_) if expected != Some(owner.as_str()) => Some(format!("枚举 `{owner}` 不属于 scrutinee 类型 {}", ty.text())),
            Some(ei) if !self.prog.enums[ei].variants.iter().any(|(v, _, _)| v == last) => Some(format!("枚举 `{owner}` 没有变体 `{last}`")),
            Some(_) => None,
        };
        if let Some(reason) = reason {
            self.pattern_mismatch(p, ty, reason);
            return true;
        }
        false
    }

    fn pattern_mismatch(&mut self, p: &Pat, ty: &Ty, reason: String) {
        self.emit("E-0075", p.span, "模式与 scrutinee 类型不匹配", reason, Some(format!("§3.12 + D-73：scrutinee 类型为 {}", ty.text())), Some("改用 scrutinee 自己类型的构造器、变体或结构体字段模式".into()));
        self.bind_invalid_pattern(p);
    }

    fn bind_invalid_pattern(&mut self, p: &Pat) {
        for name in pat_bindings(p) {
            self.declare(&name, Ty::Invalid, false);
        }
    }

    fn check_embed(&mut self, e: &EmbedBlock, it: &Item) {
        // §3.6: prefix whitelist (§7.5)
        const A: &[&str] = &["c", "cpp", "rust", "zig"];
        const B: &[&str] = &["py", "lua"];
        const P: &[&str] = &["ts", "js", "sh", "ps1", "bat", "cmd"];
        if !(A.contains(&e.lang.as_str()) || B.contains(&e.lang.as_str()) || P.contains(&e.lang.as_str())) {
            self.emit("E-0702", e.lang_span, "未知或不支持的嵌入前缀", format!("@{}", e.lang), Some("§7.5 白名单之外的前缀一律拒绝".into()), Some("A 轨：@c/@cpp/@rust/@zig；B 轨：@py/@lua；仅进程隔离：@ts/@js/@sh/@ps1/@bat/@cmd".into()));
            return;
        }
        if e.is_a_track() {
            // §4.7.5 / §7.6.6: A track requires the module's trust declaration.
            if !self.a_track_declared {
                self.emit("E-0722", e.span, "未声明 A 轨信任策略", &e.lang, Some("[profile] a_track = \"unsafe-trusted\" 是 A 轨的前置条件（§4.7.5）".into()), None);
            }
            // §7.6.1: `#[link(name)]` + `extern` signature block must pair by name.
            let name = e.unit_name().unwrap_or_default();
            if name.is_empty() {
                self.emit("E-0720", e.span, "A 轨缺少 name", "@c 块必须写 (name = \"…\")", Some("§7.6.1：签名块与源码块由同一 name 配对".into()), None);
            } else if !self.link_names().contains(&name) {
                self.emit("E-0720", e.span, "A 轨 name 不匹配", format!("没有 #[link(name = \"{name}\")] 与之配对"), Some("§7.6.1".into()), None);
            }
        }
        if e.is_b_track() {
            let declared = self.b_track_declared(&e.lang);
            if !declared {
                self.emit("E-0715", e.span, "未声明 B 轨工具链版本", format!("[b_track] {} = \"…\" 缺失", e.lang), Some("§7.7.3：字节码格式不跨版本稳定".into()), Some(format!("[b_track] {} = \"<minor>\"", e.lang)));
            }
            // §7.7.1: named embed arguments bind to the enclosing signature's parameters.
            for a in &e.args {
                let _t = self.check_expr(&a.value);
            }
        }
        if e.is_process_only() {
            let iso = e.arg("isolation");
            let is_process = iso.map(|v| matches!(&v.kind, ExprKind::Lit(Lit::Str(s)) if s == "process")).unwrap_or(false);
            if !is_process {
                self.emit("E-0716", e.span, "进程隔离前缀缺 isolation", format!("@{} 必须写 isolation = \"process\"", e.lang), Some("§7.7.5 R-JS：这些前缀不进入字节码摄取路径".into()), None);
            }
        }
        let _ = it;
    }

    /// Stage [4] for one expression: infer its type, enforce the §2.7/§2.8/§4.2/§4.4/§4.11/§4.14
    /// rules that are decidable here, and record the result so `codegen` never re-derives it.
    pub fn check_expr(&mut self, e: &Expr) -> Ty {
        let expected = self.expected_ty.take();
        let ty = self.check_expr_inner(e);
        self.expected_ty = expected;
        if !matches!(ty, Ty::Invalid) {
            self.prog.set_ty(e.span, ty.clone());
        }
        ty
    }

    fn check_expr_in_ctx(&mut self, e: &Expr, want: &Ty) -> Ty {
        let expected = self.expected_ty.replace(want.clone());
        let ty = self.check_expr_inner(e);
        self.expected_ty = expected;
        if !matches!(ty, Ty::Invalid) {
            self.prog.set_ty(e.span, ty.clone());
        }
        ty
    }

    fn check_expr_inner(&mut self, e: &Expr) -> Ty {
        use crate::token::Punct;
        match &e.kind {
            ExprKind::Lit(l) => match l {
                Lit::Int(i) => self.int_lit_ty(i, e.span, false),
                Lit::Float(f) => Ty::Prim(if f.suffix.as_deref() == Some("f32") { Prim::F32 } else { Prim::F64 }),
                Lit::Str(_) | Lit::Cord(_) => Ty::Str,
                Lit::ByteStr(_) => Ty::Vec { inner: Box::new(Ty::Prim(Prim::U8)) },
                Lit::Char(_) => Ty::Prim(Prim::Char),
                Lit::Bool(_) => Ty::Bool,
            },
            ExprKind::Auto => {
                self.emit("E-0030", e.span, "auto 出现在非法位置", "auto 只能用于具名实参", Some("§2.6：它不是任何类型，不能参与运算、绑定或返回".into()), None);
                Ty::Invalid
            }
            ExprKind::Ident(name) => {
                if let Some((t, _)) = self.lookup(name) {
                    return t;
                }
                if name == "self" {
                    if let Some(self_ty) = &self.self_ty {
                        return self_ty.clone();
                    }
                    self.emit("E-0101", e.span, "未声明的标识符 `self`", name, Some("§4.1：self 只在接收者参数的作用域内有效；P5 禁止隐式声明".into()), None);
                    return Ty::Invalid;
                }
                if let Some(idx) = self.const_index(name, None) {
                    let (pkg, vis) = (self.prog.consts[idx].package.clone(), self.prog.consts[idx].vis.clone());
                    self.require_visible(e.span, name, &pkg, &vis, "const");
                    return self.prog.consts[idx].ty.clone();
                }
                if let Some(si) = self.prog.statics.iter().position(|s| s.name == *name) {
                    let (pkg, vis) = (self.prog.statics[si].package.clone(), self.prog.statics[si].vis.clone());
                    self.require_visible(e.span, name, &pkg, &vis, "static");
                    return self.prog.statics[si].ty.clone();
                }
                if let Some(fi) = self.prog.fns.iter().position(|f| f.name == *name && f.self_ty.is_none()) {
                    let (pkg, vis) = (self.prog.fns[fi].package.clone(), self.prog.fns[fi].vis.clone());
                    let is_event = self.prog.fns[fi].is_event;
                    self.require_visible(e.span, name, &pkg, &vis, if is_event { "event" } else { "fn" });
                    let params = self.prog.fns[fi].params.iter().map(|(_, t)| t.clone()).collect();
                    let ret = Some(Box::new(self.prog.fns[fi].ret.clone()));
                    return Ty::Fn { params, ret };
                }
                if let Some(ei) = self.prog.enum_by_name(name) {
                    let (pkg, vis) = (self.prog.enums[ei].package.clone(), self.prog.enums[ei].vis.clone());
                    self.require_visible(e.span, name, &pkg, &vis, "enum");
                    return Ty::Named(name.clone());
                }
                // §4.1: Some/None/Ok/Err are constructors of the built-in Option/Result. Treating
                // them as ordinary identifiers would report a false E-0101 on every `Ok(v)`.
                match name.as_str() {
                    "Some" | "None" => return Ty::Option { inner: Box::new(Ty::Invalid) },
                    "Ok" | "Err" => return Ty::Result { ok: Box::new(Ty::Invalid), err: Box::new(Ty::Invalid) },
                    _ => {}
                }
                // F40: an `import "std/<pkg>"` binds a package *name*, which is a namespace rather
                // than a value — reading it as one gets the precise refusal, not `E-0101`.
                if name == "std" || self.prog.std_ns.contains_key(&(self.file, name.clone())) {
                    self.emit(
                        "E-0110",
                        e.span,
                        format!("`{name}` 是 std 的包名，不能当值使用"),
                        name,
                        Some("§5.3 步骤 2 + §10：这里绑定的是内置虚拟 module 的包，成员要写成 `<包>.<成员>(…)`".into()),
                        None,
                    );
                    return Ty::Invalid;
                }
                self.emit("E-0101", e.span, format!("未声明的标识符 `{name}`"), name, Some("§4.1 未初始化即读取 = E-0101；P5 禁止隐式声明".into()), None);
                Ty::Invalid
            }
            ExprKind::Path(segs) => self.check_path(e, segs),
            ExprKind::Unary { op, expr } => {
                let t = if matches!(op, Punct::Minus) {
                    if let ExprKind::Lit(Lit::Int(i)) = &expr.kind {
                        let ty = self.int_lit_ty(i, expr.span, true);
                        if !matches!(ty, Ty::Invalid) {
                            self.prog.set_ty(expr.span, ty.clone());
                        }
                        ty
                    } else {
                        self.check_expr(expr)
                    }
                } else {
                    self.check_expr(expr)
                };
                match op {
                    Punct::Minus | Punct::Star => {
                        if matches!(op, Punct::Star) {
                            // §4.7.5: dereferencing a raw pointer outside `unsafe` is E-1030.
                            if matches!(t, Ty::Ptr { .. }) && !self.in_unsafe {
                                self.emit("E-1030", e.span, "裸指针解引用缺少 unsafe", format!("*({})", t.text()), Some("§4.7.5 封闭列表第 1 项".into()), Some("包进 `unsafe { … }` 并写 `// infy-safety:`".into()));
                            }
                            return match &t {
                                Ty::Ptr { inner, .. } | Ty::Ref { inner, .. } => (**inner).clone(),
                                Ty::Invalid => Ty::Invalid,
                                other => {
                                    self.emit("E-0110", e.span, "对非引用类型解引用", format!("{}", other.text()), None, None);
                                    Ty::Invalid
                                }
                            };
                        }
                        match &t {
                            Ty::Prim(p) if p.is_numeric() => {
                                let p = *p;
                                self.negated_literal_check(expr, p, e.span);
                                t
                            }
                            // §4.13 rule 2: an unsuffixed literal has no type of its own yet, so
                            // minus over one is still an unsuffixed literal — §2.8's range rule then
                            // runs against the context (`check_int_in_ctx`). Reporting `E-0110` here
                            // was BACKLOG F13: `fn g() -> i32 { -128 }` could not be written at all.
                            Ty::IntLit => {
                                if let Some(want) = self.expected_ty.clone() {
                                    self.check_int_in_ctx(e, &t, &want, "字面量");
                                }
                                t
                            }
                            Ty::Invalid => Ty::Invalid,
                            other => {
                                self.emit("E-0110", e.span, "一元负号作用于非数值类型", format!("{}", other.text()), Some("§4.4：无隐式转换".into()), None);
                                Ty::Invalid
                            }
                        }
                    }
                    Punct::Bang => match &t {
                        Ty::Bool | Ty::Invalid => t,
                        Ty::Prim(p) if p.is_integer() => t,
                        other => {
                            self.emit("E-0110", e.span, "`!` 的操作数必须是 bool 或整型", format!("{}", other.text()), Some("§4.4：`!` 由类型决定是逻辑非还是位非".into()), None);
                            Ty::Invalid
                        }
                    },
                    Punct::Amp => t,
                    _ => t,
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let l = self.check_expr(lhs);
                let r = self.check_expr(rhs);
                // §2.8/§4.13: whichever side is an adaptable literal, its value must fit the other
                // side's type. `<<`/`>>` keep both sides out of this — §4.12 makes a shift count of
                // at least the type width a runtime `R-0007`, not a literal range error.
                if !matches!(op, Punct::Shl | Punct::Shr) {
                    self.check_int_in_ctx(lhs, &l, &r, "运算");
                    self.check_int_in_ctx(rhs, &r, &l, "运算");
                }
                self.binop_ty(*op, &l, &r, e.span)
            }
            ExprKind::Assign { target, op, value } => {
                let tt = self.check_place(target);
                let vt = if matches!(tt, Ty::Invalid) { self.check_expr(value) } else { self.check_expr_in_ctx(value, &tt) };
                if !self.type_compatible(&tt, &vt) && !matches!(vt, Ty::Invalid) && !matches!(tt, Ty::Invalid) {
                    self.emit("E-0110", value.span, format!("赋值类型不匹配：左值 {}，右值 {}", tt.text(), vt.text()), "赋值", Some("§4.2：无隐式数字转换（UB-001）".into()), Some("显式 `as`".into()));
                }
                self.check_int_in_ctx(value, &vt, &tt, "赋值");
                // §4.3: `let` is an immutable binding. This is the only reachable assignment path —
                // §3.5 parses `x = 2` as an assignment *expression*, so `StmtKind::Assign` never occurs.
                if let ExprKind::Ident(n) = &target.kind {
                    if let Some((_, mutable)) = self.lookup(n) {
                        if !mutable {
                            self.emit("E-0120", target.span, "修改 let 不可变绑定", n, Some("§4.3：let 是不可变绑定".into()), Some(format!("改 `var {n} = …`，或使用 `std.sync.RefCell`")));
                        }
                    }
                }
                // §4.6: the `env` accessors are read-only; UB-024 forbids quietly accepting a write.
                if let ExprKind::Field { base, name } = &target.kind {
                    if matches!(&base.kind, ExprKind::Ident(b) if b == "env") {
                        let f = match name {
                            FieldName::Named(f) => format!("env.{f}"),
                            FieldName::Index(i) => format!("env.{i}"),
                        };
                        self.emit("E-0140", target.span, "写入 env 只读变量", f, Some("§4.6：`env` 是只读访问器命名空间".into()), Some("领域指标走 std.host.query(&str)".into()));
                    }
                }
                if !matches!(op, Punct::Eq) {
                    let _ = self.binop_ty(compound_to_bin(*op), &tt, &vt, e.span);
                }
                tt
            }
            ExprKind::Call { callee, args } => self.check_call(e, callee, args),
            ExprKind::Method { recv, name, args, .. } => {
                // F40: a receiver that names a §10 package is the `std` binding, not a §4.14
                // receiver — `import "std/fs" as fs;` then `fs.read_to_str(…)`, or the
                // always-visible root as `std.fs.exists(…)`.
                if let Some(pkg) = self.std_pkg_of_recv(recv) {
                    return self.check_std_member(&pkg, name, Some(args), e.span);
                }
                let rt = self.check_expr(recv);
                let tn = base_of(&rt);
                let mut found: Vec<usize> = self
                    .prog
                    .fns
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.self_ty.as_ref().map(|t| base_of(t) == tn).unwrap_or(false) && (f.name == *name || f.name.ends_with(&format!("::{name}"))))
                    .map(|(i, _)| i)
                    .collect();
                found.sort();
                found.dedup();
                if found.is_empty() {
                    self.emit("E-0110", e.span, format!("类型 {} 没有方法 `{name}`", rt.text()), name, Some("§4.14：接收者查找顺序 inherent → trait(声明序) → 自动引用阶梯".into()), None);
                    return Ty::Invalid;
                }
                if found.len() > 1 && !self.resolvable_by_trait_path(&found, name) {
                    self.emit("E-0162", e.span, "方法名歧义", format!("`{name}` 由多个 trait 提供"), Some("§4.14：不做多候选权重排序".into()), Some(format!("写 `Trait::{name}(…)` 显式消歧")));
                }
                for a in args {
                    self.check_expr(&a.expr);
                }
                self.prog.fns[found[0]].ret.clone()
            }
            ExprKind::Field { base, name } => {
                // §4.6: `env` is a closed, read-only accessor namespace, not a binding — resolving
                // it as an identifier reported a false `E-0101` on every `env.iter`.
                if let (ExprKind::Ident(b), FieldName::Named(f)) = (&base.kind, name) {
                    if b == "env" {
                        if let Some(t) = env_field_ty(f) {
                            return t;
                        }
                        self.emit("E-0110", e.span, format!("`env.{f}` 不存在"), f, Some("§4.6/§1.3：`env` 字段集合封闭且领域中立，实现私自扩展 = UB-024".into()), Some("领域指标走 std.host.query(&str)".into()));
                        return Ty::Invalid;
                    }
                }
                // F40: the §10 item written without a call (`let h = std.fs.exists;`) resolves
                // against the same closed table.
                if let FieldName::Named(f) = name {
                    if let Some(pkg) = self.std_pkg_of_recv(base) {
                        return self.check_std_member(&pkg, f, None, e.span);
                    }
                }
                let bt = self.check_expr(base);
                match name {
                    FieldName::Index(i) => match &bt {
                        Ty::Tuple(v) => v.get(*i as usize).cloned().unwrap_or(Ty::Invalid),
                        other => {
                            self.emit("E-0110", e.span, "元组下标用于非元组类型", format!("{}", other.text()), Some("§3.11：`t.0` 是元组字段".into()), None);
                            Ty::Invalid
                        }
                    },
                    FieldName::Named(f) => {
                        let tn = base_of(&bt);
                        if let Some(si) = self.prog.struct_by_name(&tn) {
                            let owner = self.prog.structs[si].package.clone();
                            let fld = self.prog.structs[si].fields.iter().find(|(n, _, _)| n == f).map(|(_, t, v)| (t.clone(), v.clone()));
                            return match fld {
                                Some((ty, vis)) => {
                                    // §5.5: field visibility is independent of the type's visibility,
                                    // and the boundary is the **declaring package** — the judge used to
                                    // compare the type name against a package path, so every private
                                    // field in the type's own package was an `E-0210`.
                                    if matches!(vis, Visibility::Private) && owner != self.package {
                                        self.emit("E-0210", e.span, "访问 package 私有字段", format!("{tn}.{f}"), Some(format!("§5.5：`{tn}` 声明于 `{owner}`，引用点在 `{}`，跨 package 引用私有项", self.package)), Some("加 `pub` 或改 API".into()));
                                    }
                                    ty.clone()
                                }
                                None => {
                                    self.emit("E-0110", e.span, format!("类型 {tn} 无字段 `{f}`"), f, None, None);
                                    Ty::Invalid
                                }
                            };
                        }
                        if let Some(t) = env_field_ty(f) {
                            return t;
                        }
                        match &bt {
                            Ty::Invalid => Ty::Invalid,
                            _ => {
                                self.emit("E-0110", e.span, format!("无法解析字段 `{f}`"), format!("{}", bt.text()), Some("§4.6：`env` 的字段集合封闭且领域中立".into()), None);
                                Ty::Invalid
                            }
                        }
                    }
                }
            }
            ExprKind::Index { base, index } => {
                let bt = self.check_expr(base);
                let it = self.check_expr(index);
                if !matches!(it, Ty::Invalid) && !it.is_integer() {
                    self.emit("E-0110", index.span, "索引必须是整型", format!("{}", it.text()), None, None);
                }
                match &bt {
                    Ty::Array { inner, .. } | Ty::Slice { inner } | Ty::Vec { inner } | Ty::Ptr { inner, .. } => (**inner).clone(),
                    Ty::Str => Ty::Prim(Prim::Char),
                    Ty::Invalid => Ty::Invalid,
                    other => {
                        self.emit("E-0110", e.span, "该类型不可索引", format!("{}", other.text()), Some("§4.1：索引只对数组 / 切片 / Vec / 裸指针合法".into()), None);
                        Ty::Invalid
                    }
                }
            }
            ExprKind::Tuple(v) => {
                let expected = match &self.expected_ty { Some(Ty::Tuple(ts)) => Some(ts.clone()), _ => None };
                let ts: Vec<Ty> = v.iter().enumerate().map(|(idx, x)| match expected.as_ref().and_then(|ts| ts.get(idx)) {
                    Some(want) => self.check_expr_in_ctx(x, want),
                    None => self.check_expr(x),
                }).collect();
                if ts.is_empty() {
                    Ty::Unit
                } else {
                    Ty::Tuple(ts)
                }
            }
            ExprKind::Array(v) => {
                let mut inner: Option<Ty> = match &self.expected_ty {
                    Some(Ty::Array { inner, .. }) => Some((**inner).clone()),
                    _ => None,
                };
                for x in v {
                    let t = match &inner {
                        Some(want) => self.check_expr_in_ctx(x, want),
                        None => self.check_expr(x),
                    };
                    match &inner {
                        Some(i) => {
                            if !self.type_compatible(i, &t) && !matches!(t, Ty::Invalid) {
                                self.emit("E-0110", x.span, "数组元素类型不一致", format!("期望 {}，实际 {}", i.text(), t.text()), None, None);
                            }
                            self.check_int_in_ctx(x, &t, i, "数组元素");
                        }
                        None => inner = Some(t),
                    }
                }
                Ty::Vec { inner: Box::new(inner.unwrap_or(Ty::Unit)) }
            }
            ExprKind::ArrayRepeat { value, len } => {
                let t = self.check_expr(value);
                let before = self.h.diags.len();
                match self.const_eval_usize(len) {
                    Some(n) => Ty::Array { inner: Box::new(t), n },
                    None => {
                        if self.h.diags.len() == before {
                            self.emit("E-0060", len.span, "重复数组长度必须是编译期常量", "此处", Some("§3.11：`[x; N]` 的 N 必须 const-eval（§2.12 封闭集合）".into()), None);
                        }
                        Ty::Invalid
                    }
                }
            }
            ExprKind::StructLit { path, fields, rest } => {
                let tn = path.last().cloned().unwrap_or_default();
                let si = self.prog.struct_by_name(&tn);
                if let Some(si) = si {
                    let (pkg, vis) = (self.prog.structs[si].package.clone(), self.prog.structs[si].vis.clone());
                    self.require_visible(e.span, &tn, &pkg, &vis, "struct");
                }
                for (fname, v) in fields {
                    let field_ty = si.and_then(|si| self.prog.structs[si].fields.iter().find(|(n, _, _)| n == fname).map(|(_, ty, _)| ty.clone()));
                    let vt = match &field_ty {
                        Some(want) => self.check_expr_in_ctx(v, want),
                        None => self.check_expr(v),
                    };
                    if let Some(si) = si {
                        match self.prog.structs[si].fields.iter().find(|(n, _, _)| n == fname) {
                            Some((_, ty, _)) => {
                                let ty = ty.clone();
                                if !self.type_compatible(&ty, &vt) && !matches!(vt, Ty::Invalid) {
                                    self.emit("E-0110", v.span, format!("字段 `{fname}` 类型不匹配：期望 {}，实际 {}", ty.text(), vt.text()), fname, Some("§4.2".into()), None);
                                }
                                self.check_int_in_ctx(v, &vt, &ty, fname.as_str());
                            }
                            None => self.emit("E-0110", v.span, format!("{tn} 无字段 `{fname}`"), fname, None, None),
                        }
                    }
                }
                if let Some(b) = rest {
                    let bt = self.check_expr(b);
                    // §3.11: `..base` with a borrowed base would "lend out every field".
                    if matches!(bt, Ty::Ref { .. }) {
                        self.emit("E-1006", b.span, "从引用移动全部字段", format!("..{}", bt.text()), Some("§3.11：base 为引用时不允许借出全部字段".into()), Some("改 clone() 或取所有权".into()));
                    }
                }
                if let Some(si) = si {
                    if rest.is_none() {
                        let missing: Vec<String> = self.prog.structs[si].fields.iter().map(|(n, _, _)| n.clone()).filter(|n| !fields.iter().any(|(f, _)| f == n)).collect();
                        if !missing.is_empty() {
                            self.emit("E-0110", e.span, "结构体字面量字段不完整", missing.join(", "), Some("§4.1：无隐式默认值（P5）".into()), Some("补全字段，或写 `..base`".into()));
                        }
                    }
                } else if !tn.is_empty() && self.prog.enum_by_name(&tn).is_none() {
                    self.emit("E-0110", e.span, format!("未知类型 `{tn}`"), &tn, None, None);
                }
                Ty::Named(tn)
            }
            ExprKind::If { cond, then, else_ } => {
                let ct = self.check_expr(cond);
                if !matches!(ct, Ty::Bool) && !matches!(ct, Ty::Invalid) {
                    self.emit("E-0110", cond.span, "if 条件必须是 bool", format!("{}", ct.text()), Some("P5：无隐式真值判断".into()), None);
                }
                let expected = self.expected_ty.clone();
                self.check_block_inner(then, expected.clone());
                match else_.as_deref() {
                    Some(ElseBranch::Block(b)) => self.check_block_inner(b, expected),
                    Some(ElseBranch::If(s)) => self.check_stmt(s),
                    None => {}
                }
                then.tail.as_ref().and_then(|t| self.prog.ty(t.span).cloned()).unwrap_or(Ty::Unit)
            }
            ExprKind::Match { scrut, arms } => {
                let st = self.check_expr(scrut);
                let expected = self.expected_ty.clone();
                if self.check_match(arms, &st, e.span, expected) {
                    Ty::Invalid
                } else {
                    arms.first().map(|a| match &a.body {
                        ArmBody::Expr(e) => self.prog.ty(e.span).cloned().unwrap_or(Ty::Invalid),
                        ArmBody::Block(b) => b.tail.as_ref().map(|t| self.prog.ty(t.span).cloned().unwrap_or(Ty::Invalid)).unwrap_or(Ty::Unit),
                    }).unwrap_or(Ty::Unit)
                }
            }
            ExprKind::Block(b) => {
                let expected = self.expected_ty.clone();
                self.check_block_inner(b, expected);
                b.tail.as_ref().and_then(|t| self.prog.ty(t.span).cloned()).unwrap_or(Ty::Unit)
            }
            ExprKind::Unsafe(b) => {
                let saved = std::mem::replace(&mut self.in_unsafe, true);
                let expected = self.expected_ty.clone();
                self.check_block_inner(b, expected);
                self.in_unsafe = saved;
                b.tail.as_ref().and_then(|t| self.prog.ty(t.span).cloned()).unwrap_or(Ty::Unit)
            }
            ExprKind::Ref { expr, mutable, .. } => {
                let expected = self.expected_ty.clone();
                let t = match expected {
                    Some(Ty::Ref { inner, .. }) => self.check_expr_in_ctx(expr, &inner),
                    _ => self.check_expr(expr),
                };
                // §4.3: taking `&mut` of an immutable `let` binding is E-0120.
                if *mutable {
                    if let ExprKind::Ident(n) = &expr.kind {
                        if let Some((_, mutable_binding)) = self.lookup(n) {
                            if !mutable_binding {
                                self.emit("E-0120", expr.span, "对 let 不可变绑定取 &mut", n, Some("§4.3：`&mut` 只能指向 `var` 绑定或 `mut` 形参".into()), None);
                            }
                        }
                    }
                }
                Ty::Ref { inner: Box::new(t), mutable: *mutable, lifetime: None }
            }
            ExprKind::Deref { expr } => {
                let t = self.check_expr(expr);
                match &t {
                    Ty::Ref { inner, .. } | Ty::Boxed { inner } => (**inner).clone(),
                    Ty::Ptr { inner, .. } => {
                        if !self.in_unsafe {
                            self.emit("E-1030", e.span, "裸指针解引用缺少 unsafe", format!("*({})", t.text()), Some("§4.7.5".into()), None);
                        }
                        (**inner).clone()
                    }
                    Ty::Invalid => Ty::Invalid,
                    other => {
                        self.emit("E-0110", e.span, "该类型不可解引用", format!("{}", other.text()), None, None);
                        Ty::Invalid
                    }
                }
            }
            ExprKind::Move { expr } => self.check_expr(expr),
            ExprKind::Try { expr } => {
                let t = self.check_expr(expr);
                // §4.11: `?` expands against the enclosing function's return type only.
                if self.in_chain {
                    self.emit("E-0173", e.span, "`?` 出现在链顶层", "链层的错误处理属于连携语义", Some("§4.11：不允许 `?` 逃逸到调度器".into()), None);
                    return Ty::Invalid;
                }
                if self.in_defer {
                    self.emit("E-0074", e.span, "defer 内非法控制流", "`?` 在 defer 内", Some("§3.13：退出时点已定".into()), None);
                    return Ty::Invalid;
                }
                let want = self.ret_ty.clone();
                match (&want, &t) {
                    (Ty::Result { ok: _, err }, Ty::Result { ok, err: e2 }) => {
                        if !self.type_compatible(err, e2) && !matches!(&**e2, Ty::Invalid) {
                            // §4.11: conversion goes through `From<E, E2>`; no implicit stringifying.
                            self.emit("E-0170", e.span, format!("`?` 缺少 From<{}, {}> 实现", e2.text(), err.text()), "错误类型无法转换", Some("诊断必须列出缺失的 From<A,B>（§4.11）".into()), Some("写 impl From<A> for B，或显式 map_err".into()));
                        }
                        (**ok).clone()
                    }
                    (Ty::Option { .. }, Ty::Option { inner }) => (**inner).clone(),
                    (Ty::Result { .. }, Ty::Option { .. }) => {
                        self.emit("E-0171", e.span, "Option 值在返回 Result 的函数中使用 `?`", "类型族不匹配", Some("§4.11".into()), Some("显式 `.ok_or(…)`".into()));
                        Ty::Invalid
                    }
                    (Ty::Option { .. }, Ty::Result { .. }) => {
                        self.emit("E-0171", e.span, "Result 值在返回 Option 的函数中使用 `?`", "类型族不匹配", Some("§4.11：反向同理".into()), None);
                        Ty::Invalid
                    }
                    (Ty::Unit | Ty::Never | Ty::Invalid, _) => {
                        self.emit("E-0172", e.span, "`?` 所在函数返回类型非法", format!("当前返回 {}", self.ret_ty.text()), Some("§4.11：既非 Result 也非 Option".into()), Some("改签名".into()));
                        Ty::Invalid
                    }
                    (Ty::Result { ok, .. }, other) => {
                        self.emit("E-0172", e.span, "`?` 的操作数不是 Result/Option", format!("{}", other.text()), Some("§4.11".into()), None);
                        (**ok).clone()
                    }
                    (Ty::Option { inner }, _) => (**inner).clone(),
                    _ => {
                        self.emit("E-0172", e.span, " 所在函数返回类型非法", format!("当前返回 {}", self.ret_ty.text()), Some("§4.11：既非 Result 也非 Option".into()), None);
                        Ty::Invalid
                    }
                }
            }
            ExprKind::Cast { expr, ty } => {
                let from = self.check_expr(expr);
                let to = self.ty_from_ast(ty, &BTreeSet::new());
                // §4.4: `as` never panics; pointer↔integer requires unsafe.
                if (matches!(from, Ty::Ptr { .. } | Ty::Ref { .. }) && to.is_integer()) && !self.in_unsafe {
                    self.emit("E-1030", e.span, "指针到整数的转换缺少 unsafe", format!("{} as {}", from.text(), to.text()), Some("§4.4：指针→整数只允许在 unsafe 块内".into()), None);
                }
                if matches!(from, Ty::Ptr { .. }) && matches!(to, Ty::Ptr { .. }) {
                    return to;
                }
                if from.is_numeric() && to.is_numeric() {
                    return to;
                }
                if matches!(from, Ty::Bool) && to.is_integer() {
                    return to;
                }
                if matches!(to, Ty::Str) && matches!(from, Ty::Str | Ty::String) {
                    return Ty::Str;
                }
                if !matches!(from, Ty::Invalid) && !from.is_numeric() && !matches!(from, Ty::Bool) {
                    self.emit("E-0110", e.span, format!("不允许的 `as` 转换：{} → {}", from.text(), to.text()), "as", Some("§4.4：`as` 只对数字与 bool→u8 定义".into()), None);
                }
                to
            }
            ExprKind::Is { expr, ty } => {
                self.check_expr(expr);
                let _ = ty;
                Ty::Bool
            }
            ExprKind::Range { lo, hi, .. } => {
                let a = lo.as_ref().map(|x| self.check_expr(x)).unwrap_or(Ty::Invalid);
                let b = hi.as_ref().map(|x| self.check_expr(x)).unwrap_or(a.clone());
                if !matches!(a, Ty::Invalid) && !a.is_integer() {
                    self.emit("E-0110", e.span, "区间端点必须是整型", format!("{}", a.text()), Some("§2.7 优先级 3：`..` / `..=`".into()), None);
                }
                let _ = b;
                Ty::Named("Range".into())
            }
            ExprKind::Closure { params, body, ret, .. } => {
                self.push_scope();
                let mut pts = Vec::new();
                for (n, t) in params {
                    // §4.13 rule 5: an unannotated closure parameter is inferred from the first
                    // call site; if it cannot be, sema reports E-0161 at the call.
                    let pt = t.as_ref().map(|t| self.ty_from_ast(t, &BTreeSet::new())).unwrap_or(Ty::Invalid);
                    self.declare(n, pt.clone(), false);
                    pts.push(pt);
                }
                self.check_block(body);
                self.pop_scope();
                let r = match ret {
                    Some(t) => self.ty_from_ast(t, &BTreeSet::new()),
                    None => body.tail.as_ref().and_then(|x| self.prog.ty(x.span).cloned()).unwrap_or(Ty::Unit),
                };
                self.closure_counter += 1;
                let _ = self.closure_counter;
                Ty::Fn { params: pts, ret: Some(Box::new(r)) }
            }
            ExprKind::Embed(embed) => {
                // §3.6: embed blocks bind to an event/fn body or a statement; patterns and type
                // positions are the parser's `E-0700`, unreachable here.
                self.check_embed_expr(embed, e.span);
                // §7.7.1 rule 2: the unit's `return` *is* the enclosing item's return, so an
                // embed expression has that item's declared return type — not `()`. Typing it as
                // unit made every `-> T` item whose body is a `@py` block fail its own tail check
                // with `E-0110` (§7.7.1's sample `normalize` included), which is why stage [6a]
                // could never be reached from the CLI.
                self.ret_ty.clone()
            }
            ExprKind::MacroCall { name, .. } => {
                self.emit("E-0402", e.span, format!("未展开的宏调用 `{name}!`"), name, Some("§6.5：宏在阶段 [2] 展开，展开后必须是合法 AST 片段".into()), Some("检查 macro_rules! 是否可见，或 infy expand 观察展开结果".into()));
                Ty::Invalid
            }
            ExprKind::Invalid => Ty::Invalid,
        }
    }

    /// §2.8: literal range rules. Compile-time only — no wraparound, no saturation (§4.4).
    fn int_lit_ty(&mut self, i: &IntLit, span: Span, negated: bool) -> Ty {
        if let Some(suf) = &i.suffix {
            let p = match suf.as_str() {
                "u8" => Prim::U8, "u16" => Prim::U16, "u32" => Prim::U32, "u64" => Prim::U64, "u128" => Prim::U128,
                "i8" => Prim::I8, "i16" => Prim::I16, "i32" => Prim::I32, "i64" => Prim::I64, "i128" => Prim::I128,
                "usize" => Prim::Usize, "isize" => Prim::Isize, "f32" => Prim::F32, "f64" => Prim::F64,
                other => {
                    self.emit("E-0043", span, format!("未知字面量后缀 `{other}`"), other, Some("§2.8：后缀集合是封闭的".into()), None);
                    return Ty::Invalid;
                }
            };
            if let Some(v) = i.value {
                // §2.8's `-128i8` exception: the unary minus case is folded by const-eval, so a
                // magnitude that fits the *signed* range after negation is accepted here too.
                let fits = match p {
                    Prim::U8 => v <= u8::MAX as u128, Prim::U16 => v <= u16::MAX as u128, Prim::U32 => v <= u32::MAX as u128,
                    Prim::U64 => v <= u64::MAX as u128, Prim::U128 => true,
                    Prim::I8 => v <= if negated { 128 } else { i8::MAX as u128 },
                    Prim::I16 => v <= if negated { 32768 } else { i16::MAX as u128 },
                    Prim::I32 => v <= if negated { 2147483648 } else { i32::MAX as u128 },
                    Prim::I64 => v <= if negated { 9223372036854775808 } else { i64::MAX as u128 },
                    Prim::I128 => v <= if negated { 1u128 << 127 } else { i128::MAX as u128 },
                    Prim::Usize => true,
                    Prim::Isize => v <= if negated { 1u128 << 63 } else { i64::MAX as u128 },
                    Prim::F32 | Prim::F64 => true,
                    _ => false,
                };
                if !fits {
                    self.emit("E-0043", span, format!("带后缀字面量溢出：{}{suf}", i.digits), "超出该后缀范围", Some("§2.8：不回绕、不饱和——回绕只属于运行时的 wrapping_*".into()), Some("换更宽后缀".into()));
                }
            }
            return Ty::Prim(p);
        }
        match i.value {
            Some(v) => {
                if i.radix == crate::token::Radix::Dec {
                    if v > i64::MAX as u128 && v <= u128::MAX {
                        let widened_min = negated && v == 1u128 << 63 && matches!(self.expected_ty, Some(Ty::Prim(Prim::I64 | Prim::Isize)));
                        if !widened_min {
                            self.emit("E-0042", span, format!("字面量超出可表示范围：{}", i.digits), "无后缀十进制整型上限为 i64", Some("§2.8".into()), Some("加后缀，如 12345678901234u64".into()));
                            Ty::Invalid
                        } else {
                            Ty::IntLit
                        }
                    } else {
                        Ty::IntLit
                    }
                } else {
                    // non-decimal without suffix: i32, else u32, else E-0042 (§2.8)
                    if v <= i32::MAX as u128 {
                        // §2.8: non-decimal without a suffix defaults to i32
                        Ty::IntLit
                    } else if v <= u32::MAX as u128 {
                        Ty::Prim(Prim::U32)
                    } else if v <= i64::MAX as u128 {
                        Ty::Prim(Prim::I64)
                    } else {
                        self.emit("E-0042", span, format!("字面量超出可表示范围：{}", i.digits), "非十进制无后缀整型", Some("§2.8：i32 → u32 → 否则 E-0042".into()), None);
                        Ty::Invalid
                    }
                }
            }
            None => {
                self.emit("E-0042", span, "字面量超出 i128", i.digits.clone(), Some("§2.8".into()), None);
                Ty::Invalid
            }
        }
    }

    /// F40: the §10 package a receiver names — `fs` for `import "std/fs" as fs;`, or a package
    /// reached through the always-visible `std` root (`std.fs.exists(…)`). `None` for every other
    /// receiver shape, so an ordinary §4.14 receiver search is untouched.
    fn std_pkg_of_recv(&self, recv: &Expr) -> Option<String> {
        match &recv.kind {
            ExprKind::Ident(n) if n == "std" => Some("std".to_string()),
            ExprKind::Ident(n) => {
                if self.lookup(n).is_some() {
                    return None;
                }
                self.prog.std_ns.get(&(self.file, n.clone())).cloned()
            }
            ExprKind::Field { base, name: FieldName::Named(pkg) } => {
                if matches!(&base.kind, ExprKind::Ident(b) if b == "std") {
                    Some(pkg.clone())
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Type one use of a §10 item (F40). Four outcomes, none of them a silent yes:
    /// * the row is a `f(…) -> T` signature and names a runtime entry point → parameters checked,
    ///   its return type;
    /// * `std.<pkg>` is not one of §10's packages, or the row has no runtime entry point (§10.4's
    ///   `std.net` trio is `docs/spec-deviations.md` D-50(b)), or §10 writes the row as prose →
    ///   `E-0202`, §5.3 step 6's "declared but unobtainable";
    /// * the path names a package but no member of it → `E-0110`, because §10.1–§10.14 is the
    ///   closed member set and `E-0110` is this implementation's existing "no such member" code;
    /// * the root written as a value (`let x = std;`) → `E-0110`, a namespace is not a value.
    /// A refused `std` path still types its argument expressions, so a move or a borrow inside one
    /// of them still reaches stage [5].
    fn check_args_unbound(&mut self, args: Option<&[CallArg]>) {
        for a in args.unwrap_or(&[]) {
            self.check_expr(&a.expr);
        }
    }

    fn check_std_member(&mut self, pkg: &str, name: &str, args: Option<&[CallArg]>, span: Span) -> Ty {
        if pkg == "std" {
            self.emit(
                "E-0110",
                span,
                format!("`std.{name}` 是包名，不能当值或直接调用"),
                name,
                Some("§5.3 步骤 2：`std` 是编译器内置虚拟 module，§10 的项只在 `std.<包>.<成员>(…)` 里出现".into()),
                Some(format!("写成 `std.{name}.<成员>(…)`（§10）")),
            );
            self.check_args_unbound(args);
            return Ty::Invalid;
        }
        if !crate::stdlib::is_package(pkg) {
            self.emit(
                "E-0202",
                span,
                format!("§10 没有 `std.{pkg}` 这个包"),
                pkg,
                Some("§10.1–§10.14 的 std 面是封闭列表，列表之外的目标取不到物（§5.3 步骤 6）".into()),
                Some("改用 §10 列出的包".into()),
            );
            self.check_args_unbound(args);
            return Ty::Invalid;
        }
        let Some(item) = crate::stdlib::member(pkg, name) else {
            let clause = crate::stdlib::STD
                .iter()
                .find(|i| crate::stdlib::package_of(i.path) == Some(pkg))
                .map(|i| i.clause)
                .unwrap_or("§10");
            self.emit(
                "E-0110",
                span,
                format!("`std.{pkg}` 没有成员 `{name}`"),
                name,
                Some(format!("§10 的 `std.{pkg}`（{clause}）给出的成员集合是封闭的")),
                Some(format!("改用 `std.{pkg}` 在 §10 列出的成员")),
            );
            self.check_args_unbound(args);
            return Ty::Invalid;
        };
        let Some(sig) = crate::stdlib::fn_sig(item) else {
            self.emit(
                "E-0202",
                span,
                format!("`std.{pkg}.{name}` 在本构建没有可调用的实现"),
                name,
                Some(format!(
                    "{} 把这行写作 `{}`，不是 `f(…) -> T` 形态（{}）；本实现的 std 绑定不猜它的签名（docs/spec-deviations.md D-61）",
                    item.clause,
                    item.signature,
                    if item.native.is_none() { "且 §10 该行没有运行时入口" } else { "该行虽有运行时入口" }
                )),
                Some("改写该处，或等该行有实现".into()),
            );
            self.check_args_unbound(args);
            return Ty::Invalid;
        };
        if item.native.is_none() {
            self.emit(
                "E-0202",
                span,
                format!("`std.{pkg}.{name}` 未在本构建实现"),
                name,
                Some(format!(
                    "{} 声明了这一项，但本工具链只依赖 std/libc，§10 该行没有运行时入口（std.net 的三条见 docs/spec-deviations.md D-50(b)）",
                    item.clause
                )),
                Some("换用 §10 中有运行时入口的项，或在 A 轨自行链接（§7.6）".into()),
            );
            self.check_args_unbound(args);
            return Ty::Invalid;
        }
        let empty_generics = std::collections::BTreeSet::new();
        // §10 types only some of a row's parameters (`read_to_str(path)`) and writes numeric rows
        // with a single-letter type parameter (`-> T`) that only the argument can pin down; both
        // shapes are typed but never compared, and an untyped slot is matched by name alone.
        let param_tys: Vec<Option<Ty>> = sig
            .params
            .iter()
            .map(|p| p.ty.as_ref().filter(|t| !crate::stdlib::is_type_param(t)).map(|t| self.ty_from_ast(t, &empty_generics)))
            .collect();
        let args = args.unwrap_or(&[]);
        // §10.11 `fmt(fmt_str: &str, args)`: the trailing `args` is variadic (zero or more
        // format operands). The signature's prose name is the only marker; keep the rule narrow
        // to an untyped parameter literally named `args`.
        let variadic = sig
            .params
            .last()
            .map(|p| p.name == "args" && p.ty.is_none())
            .unwrap_or(false);
        for (idx, a) in args.iter().enumerate() {
            let at = self.check_expr(&a.expr);
            if variadic && idx >= sig.params.len() {
                // Extra fmt operands are validated as expressions, not against a fixed slot.
                continue;
            }
            let slot = match &a.name {
                Some(n) => sig.params.iter().position(|p| &p.name == n),
                None => Some(idx),
            };
            match slot {
                Some(i) => {
                    if let Some(pt) = param_tys.get(i).cloned().flatten() {
                        if !self.type_compatible(&pt, &at) && !matches!(at, Ty::Invalid) {
                            self.emit(
                                "E-0110",
                                a.expr.span,
                                format!("实参类型不匹配：期望 {}，实际 {}", pt.text(), at.text()),
                                format!("`std.{pkg}.{name}` 的第 {} 个实参", i + 1),
                                Some("§4.2：函数参数 100% 类型兼容".into()),
                                Some("显式 `as`（§4.4）".into()),
                            );
                        }
                        self.check_int_in_ctx(&a.expr, &at, &pt, "实参");
                    }
                }
                None => self.emit(
                    "E-0900",
                    a.expr.span,
                    format!("`std.{pkg}.{name}` 没有参数 `{}`", a.name.clone().unwrap_or_default()),
                    name,
                    Some(format!("§10 的这行写作 `{}`", item.signature)),
                    None,
                ),
            }
        }
        // A parameter counts as reached when an argument fills its slot: positional arguments take
        // slots in order, named ones match §10's parameter names.
        let mut filled = vec![false; sig.params.len()];
        for (j, a) in args.iter().enumerate() {
            match &a.name {
                Some(n) => {
                    for (i, p) in sig.params.iter().enumerate() {
                        if &p.name == n {
                            filled[i] = true;
                        }
                    }
                }
                None => {
                    if j < filled.len() {
                        filled[j] = true;
                    }
                }
            }
        }
        if args.len() > sig.params.len() && !variadic {
            self.emit(
                "E-0900",
                span,
                format!("`std.{pkg}.{name}` 实参过多：声明 {} 个，给了 {} 个", sig.params.len(), args.len()),
                name,
                Some(format!("§10 的这行写作 `{}`", item.signature)),
                None,
            );
        } else if let Some(i) = filled
            .iter()
            .enumerate()
            .position(|(i, f)| !*f && !(variadic && i + 1 == sig.params.len()))
        {
            self.emit(
                "E-0900",
                span,
                format!("`std.{pkg}.{name}` 缺少第 {} 个必填参数", i + 1),
                name,
                Some(format!("§10 的这行写作 `{}`；§3.3 的默认值只属于 INFY 侧声明", item.signature)),
                None,
            );
        }
        // F70 (§11.2): a call that passed the closed §10 checks above is the only place a resource
        // name can enter a build. Record the literal key; a non-literal argument is not guessable
        // and is refused later by stage [8] rather than silently left out of the declaration.
        if pkg == "chain" && name == "lock" {
            let key_arg = args
                .iter()
                .find(|a| a.name.as_deref() == Some("resource"))
                .or_else(|| args.first());
            if let Some(a) = key_arg {
                if let ExprKind::Lit(Lit::Str(s)) | ExprKind::Lit(Lit::Cord(s)) = &a.expr.kind {
                    self.prog.resource_keys.insert(s.clone());
                }
            }
        }
        match &sig.ret {
            Some(t) => self.ty_from_ast(t, &empty_generics),
            None => Ty::Unit,
        }
    }

    fn check_path(&mut self, e: &Expr, segs: &[String]) -> Ty {
        if segs.len() == 1 {
            return self.check_expr(&Expr::new(ExprKind::Ident(segs[0].clone()), e.span));
        }
        let last = segs.last().cloned().unwrap_or_default();
        let owner = segs[..segs.len() - 1].join("::");
        // `env.x` (§4.6): the only read-only host accessors, closed set.
        if owner == "env" {
            if let Some(t) = env_field_ty(&last) {
                return t;
            }
            self.emit("E-0110", e.span, format!("`env.{last}` 不存在"), &last, Some("§4.6/§1.3：env 字段集合封闭且领域中立，实现私自扩展 = UB-024".into()), Some("领域指标走 std.host.query(&str)".into()));
            return Ty::Invalid;
        }
        // enum variant path `Phase::Fetch`
        if let Some(ei) = self.prog.enum_by_name(&owner) {
            if self.prog.enums[ei].variants.iter().any(|(v, _, _)| *v == last) {
                return Ty::Named(owner.clone());
            }
        }
        // `pkg::item` via an import alias, or `Type::assoc`
        if let Some((_, alias)) = self.prog.import_map.iter().find(|(_, (p, _))| p.split('/').last().map(|s| s == owner).unwrap_or(false)) {
            let _ = alias;
        }
        if let Some(fi) = self.prog.fns.iter().position(|f| f.name == format!("{owner}::{last}") || (f.name == last && base_of(&f.self_ty.clone().unwrap_or(Ty::Invalid)) == owner)) {
            if self.prog.fns[fi].self_ty.is_none() && !self.prog.fns[fi].name.contains("::") {
                let (pkg, vis) = (self.prog.fns[fi].package.clone(), self.prog.fns[fi].vis.clone());
                let is_event = self.prog.fns[fi].is_event;
                self.require_visible(e.span, &last, &pkg, &vis, if is_event { "event" } else { "fn" });
            }
            let params = self.prog.fns[fi].params.iter().map(|(_, t)| t.clone()).collect();
            let ret = Some(Box::new(self.prog.fns[fi].ret.clone()));
            return Ty::Fn { params, ret };
        }
        if let Some(idx) = self.const_index(&last, Some(&owner)) {
            let (pkg, vis) = (self.prog.consts[idx].package.clone(), self.prog.consts[idx].vis.clone());
            self.require_visible(e.span, &last, &pkg, &vis, "const");
            return self.prog.consts[idx].ty.clone();
        }
        if let Some(si) = self.prog.struct_by_name(&owner) {
            let (pkg, vis) = (self.prog.structs[si].package.clone(), self.prog.structs[si].vis.clone());
            self.require_visible(e.span, &owner, &pkg, &vis, "struct");
            return Ty::Named(owner);
        }
        if let Some(ei) = self.prog.enum_by_name(&owner) {
            let (pkg, vis) = (self.prog.enums[ei].package.clone(), self.prog.enums[ei].vis.clone());
            self.require_visible(e.span, &owner, &pkg, &vis, "enum");
            return Ty::Named(owner);
        }
        // §5.3 step 5: an undeclared module prefix.
        self.emit("E-0201", e.span, format!("无法解析路径 `{}`", segs.join("::")), &last, Some("清单未声明该 module，或名称不在作用域内（§5.3）".into()), Some("运行 `infy mod tidy`".into()));
        Ty::Invalid
    }

    /// The type of a built-in constructor call, or None if `name` is not one.
    fn ctor_ty(&mut self, name: &str, args: &[CallArg]) -> Option<Ty> {
        let payload = match (&self.expected_ty, name) {
            (Some(Ty::Option { inner }), "Some") => Some((**inner).clone()),
            (Some(Ty::Result { ok, .. }), "Ok") => Some((**ok).clone()),
            (Some(Ty::Result { err, .. }), "Err") => Some((**err).clone()),
            _ => None,
        };
        let mut arg_ty = Ty::Invalid;
        if let Some(a) = args.first() {
            arg_ty = match &payload {
                Some(want) => self.check_expr_in_ctx(&a.expr, want),
                None => self.check_expr(&a.expr),
            };
            if matches!(arg_ty, Ty::IntLit) {
                if let Some(want) = &payload {
                    self.check_int_in_ctx(&a.expr, &arg_ty, want, "构造器实参");
                    if want.is_integer() {
                        arg_ty = want.clone();
                    }
                }
            }
        }
        for a in args.iter().skip(1) {
            self.check_expr(&a.expr);
        }
        Some(match name {
            "Ok" => Ty::Result { ok: Box::new(arg_ty), err: Box::new(Ty::Invalid) },
            "Err" => Ty::Result { ok: Box::new(Ty::Invalid), err: Box::new(arg_ty) },
            "Some" => Ty::Option { inner: Box::new(arg_ty) },
            "None" => Ty::Option { inner: Box::new(Ty::Invalid) },
            _ => return None,
        })
    }

    /// §10.11: the builtin `fmt`. The format string is parsed **here**, at compile time, because this
    /// is the only stage that knows both the placeholders and the argument names: a non-literal is
    /// `E-0181`, a placeholder/argument mismatch is `E-0180`, and the expression types as `String`.
    /// Stage [8] re-derives the same rows from the same two inputs through `crate::fmtstr::plan`, so
    /// what was validated and what is emitted cannot disagree.
    fn check_builtin_fmt(&mut self, call: &Expr, args: &[CallArg]) -> Ty {
        let Some(first) = args.first() else {
            self.emit(
                "E-0180",
                call.span,
                "fmt 缺少格式串实参",
                "fmt()",
                Some("§10.11：`fmt(fmt_str: &str, args: &[Args]) -> String`，第一个实参就是格式串".into()),
                Some("给出字面量格式串（§10.11）".into()),
            );
            // The arity error is already on record; calling the type invalid would make every
            // enclosing match/return report a second, unrelated diagnosis (F36's family).
            return Ty::String;
        };
        let lit = match &first.expr.kind {
            ExprKind::Lit(Lit::Str(s)) | ExprKind::Lit(Lit::Cord(s)) => Some(s.clone()),
            _ => {
                self.check_expr(&first.expr);
                self.emit(
                    "E-0181",
                    first.expr.span,
                    "格式串非常量",
                    "fmt 的第一个实参不是字符串字面量",
                    Some("§10.11：格式串在编译期解析；本实现仅支持字符串字面量格式串".into()),
                    Some("改用字符串字面量格式串（本实现未提供动态格式串入口）".into()),
                );
                None
            }
        };
        // The value arguments are typed even when the string was refused: a move or a borrow inside
        // one of them still has to reach stage [5].
        for a in args.iter().skip(1) {
            self.check_expr(&a.expr);
        }
        if let Some(lit) = lit {
            let names: Vec<Option<String>> = args.iter().skip(1).map(|a| a.name.clone()).collect();
            if let Err(bad) = crate::fmtstr::plan(&lit, &names) {
                self.emit(
                    "E-0180",
                    first.expr.span,
                    bad.message(),
                    format!("格式串 `{lit}`"),
                    Some("§10.11：位置索引越界 / 实参未用尽 / 具名占位符只接受具名实参".into()),
                    Some("对齐占位符与实参（§10.11）".into()),
                );
            }
        }
        Ty::String
    }

    fn check_enum_ctor(&mut self, call: &Expr, owner: &str, variant: &str, args: &[CallArg]) -> Option<Ty> {
        let ei = self.prog.enum_by_name(owner)?;
        let (pkg, vis) = (self.prog.enums[ei].package.clone(), self.prog.enums[ei].vis.clone());
        self.require_visible(call.span, owner, &pkg, &vis, "enum");
        let Some((_, payload, _)) = self.prog.enums[ei].variants.iter().find(|(name, _, _)| name == variant).cloned() else {
            self.emit(
                "E-0101",
                call.span,
                format!("枚举 `{owner}` 没有变体 `{variant}`"),
                variant,
                Some("§4.1：枚举构造器必须引用该枚举已声明的变体".into()),
                None,
            );
            for arg in args {
                self.check_expr(&arg.expr);
            }
            return Some(Ty::Invalid);
        };
        if args.len() != payload.len() {
            self.emit(
                "E-0900",
                call.span,
                format!("枚举构造器 `{owner}::{variant}` 实参数量不匹配：声明 {} 个，给了 {} 个", payload.len(), args.len()),
                format!("{owner}::{variant}"),
                Some("§4.1：每个载荷字段恰好对应一个位置实参".into()),
                None,
            );
        }
        for (index, arg) in args.iter().enumerate() {
            if arg.name.is_some() {
                self.emit(
                    "E-0900",
                    arg.expr.span,
                    "枚举构造器只接受位置实参",
                    format!("{owner}::{variant}"),
                    Some("§4.1：当前载荷按声明顺序绑定到 a0、a1、…；具名构造实参尚未实现".into()),
                    None,
                );
            }
            let at = match payload.get(index) {
                Some(want) => self.check_expr_in_ctx(&arg.expr, want),
                None => self.check_expr(&arg.expr),
            };
            if let Some(want) = payload.get(index) {
                if !self.type_compatible(want, &at) && !matches!(at, Ty::Invalid) {
                    self.emit(
                        "E-0110",
                        arg.expr.span,
                        format!("构造器载荷类型不匹配：期望 {}，实际 {}", want.text(), at.text()),
                        format!("第 {} 个载荷", index + 1),
                        Some("§4.2：枚举载荷与函数参数一样要求 100% 类型兼容".into()),
                        Some("显式 `as`（§4.4）".into()),
                    );
                }
                self.check_int_in_ctx(&arg.expr, &at, want, "构造器载荷");
            }
        }
        Some(Ty::Adt(owner.to_string()))
    }

    fn check_call(&mut self, call: &Expr, callee: &Expr, args: &[CallArg]) -> Ty {
        let name = match &callee.kind {
            ExprKind::Ident(n) => n.clone(),
            ExprKind::Path(p) => p.last().cloned().unwrap_or_default(),
            _ => {
                return self.check_expr(callee);
            }
        };
        let owner = match &callee.kind {
            ExprKind::Path(path) if path.len() >= 2 => Some(path[..path.len() - 1].join("::")),
            _ => None,
        };
        if let Some(owner) = &owner {
            if let Some(ty) = self.check_enum_ctor(call, owner, &name, args) {
                return ty;
            }
            let known_type = self.prog.struct_by_name(owner).is_some()
                || self.prog.traits.iter().any(|item| item.name == owner.as_str())
                || self.prog.aliases.contains_key(owner);
            let qualified_fn = self.prog.fns.iter().any(|item| {
                (item.name == name || item.name.ends_with(&format!("::{name}")))
                    && (item.package.rsplit('/').next() == Some(owner.as_str()) || item.package.ends_with(owner))
            });
            let imported = owner == "std"
                || self.prog.std_ns.contains_key(&(self.file, owner.clone()))
                || self.prog.import_map.iter().any(|((file, alias), _)| *file == self.file && alias == owner);
            if !known_type && !qualified_fn && !imported {
                self.emit(
                    "E-0101",
                    call.span,
                    format!("无法解析构造器或函数路径 `{owner}::{name}`"),
                    &name,
                    Some("§5.3：所有者前缀必须解析到枚举、类型或已导入命名空间；不能回退到同名裸函数".into()),
                    None,
                );
                for arg in args {
                    self.check_expr(&arg.expr);
                }
                return Ty::Invalid;
            }
        }
        // §4.1: bare Some/None/Ok/Err are built-in constructors resolved before user functions.
        if owner.is_none() {
            if let Some(t) = self.ctor_ty(&name, args) {
                return t;
            }
        }
        // §10.11: `fmt` is a compiler builtin — both the §2.5 call spelling and the §14.2 `fmt!` form
        // (stage [2] rewrites the macro spelling into this call). It resolves **after** the function
        // table, so a user `fn fmt` keeps its meaning.
        if name == "fmt"
            && matches!(&callee.kind, ExprKind::Ident(_))
            && self.prog.lookup_fn(&self.package, "fmt").is_none()
            && !self.prog.fns.iter().any(|f| f.name == "fmt")
        {
            return self.check_builtin_fmt(call, args);
        }
        // §4.6: assigning to env is E-0140; calling it is simply unresolvable.
        let Some(fi) = self.prog.lookup_fn(&self.package, &name).or_else(|| self.prog.fns.iter().position(|f| f.name == name)) else {
            // builtin-ish names handled by std at codegen; unknown here is E-0101
            self.emit("E-0101", call.span, format!("调用未声明的函数 `{name}`"), &name, Some("§5.3：导入路径解析顺序是规范唯一的".into()), None);
            for a in args {
                self.check_expr(&a.expr);
            }
            return Ty::Invalid;
        };
        if self.prog.fns[fi].self_ty.is_none() && !self.prog.fns[fi].name.contains("::") {
            let (pkg, vis) = (self.prog.fns[fi].package.clone(), self.prog.fns[fi].vis.clone());
            let is_event = self.prog.fns[fi].is_event;
            self.require_visible(call.span, &name, &pkg, &vis, if is_event { "event" } else { "fn" });
        }
        // §4.1 constructor calls: Ok(v) / Err(e) / Some(v) / None type themselves from the argument.
        {
            let arg_ty = if args.is_empty() { Ty::Invalid } else { self.check_expr(&args[0].expr) };
            let ctor = match name.as_str() {
                "Ok" => Some(Ty::Result { ok: Box::new(arg_ty.clone()), err: Box::new(Ty::Invalid) }),
                "Err" => Some(Ty::Result { ok: Box::new(Ty::Invalid), err: Box::new(arg_ty.clone()) }),
                "Some" => Some(Ty::Option { inner: Box::new(arg_ty.clone()) }),
                "None" => Some(Ty::Option { inner: Box::new(Ty::Invalid) }),
                _ => None,
            };
            if let Some(t) = ctor {
                for a in args.iter().skip(1) {
                    self.check_expr(&a.expr);
                }
                return t;
            }
        }
        let f = self.prog.fns[fi].clone();
        // §7.6.5 / §4.7.5: calling an A-track extern function requires unsafe. The judge is the
        // callee's own `;`-bodied externness — it used to be `self.link_names().iter().any(|_| true)`,
        // which is just `!link_names().is_empty()` and made *every* foreign call in a module that
        // happens to contain one `#[link]` anywhere look like an A-track call (placeholder, not a
        // judge: docs/BACKLOG.md D3 接手要点 (2)).
        if f.is_foreign && !self.in_unsafe {
            self.emit("E-0721", call.span, "A 轨调用缺少 unsafe", format!("{name}(…)"), Some(format!("§4.7.5 封闭列表第 2 项：调用 extern 函数必须在 unsafe 内（{}）", if f.link_unit.is_some() { "A 轨单元成员" } else { "`;` 体外由外部提供" })).into(), Some("包进 unsafe { } 并写 // infy-safety:".into()));
        }
        // argument typing, left to right (§4.10 rule 3)
        let mut named_used: Vec<String> = Vec::new();
        for (i, a) in args.iter().enumerate() {
            let slot = if a.name.is_some() {
                f.params.iter().position(|(n, _)| Some(n.as_str()) == a.name.as_deref())
            } else {
                Some(i)
            };
            let at = match slot.and_then(|idx| f.params.get(idx)).map(|(_, ty)| ty) {
                Some(pt) if !matches!(&a.expr.kind, ExprKind::Auto) => self.check_expr_in_ctx(&a.expr, pt),
                _ => self.check_expr(&a.expr),
            };
            if matches!(&a.expr.kind, ExprKind::Auto) {
                // §2.6: `auto` == omitting the argument; no behavioural difference.
                if a.name.is_none() {
                    self.emit("E-0030", a.expr.span, "auto 出现在非法位置", "auto 只能用于具名实参", Some("§2.6".into()), None);
                }
                named_used.push(a.name.clone().unwrap_or_default());
                continue;
            }
            match slot {
                Some(idx) => {
                    if let Some((_, pt)) = f.params.get(idx) {
                        if !self.type_compatible(pt, &at) && !matches!(at, Ty::Invalid) {
                            self.emit("E-0110", a.expr.span, format!("实参类型不匹配：期望 {}，实际 {}", pt.text(), at.text()), format!("第 {} 个实参", idx + 1), Some("§4.2：函数参数 100% 类型兼容".into()), Some("显式 `as`（§4.4）".into()));
                        }
                        self.check_int_in_ctx(&a.expr, &at, pt, "实参");
                    }
                }
                None => self.emit("E-0900", a.expr.span, "宿主事件参数不匹配", format!("`{name}` 无参数 `{}`", a.name.clone().unwrap_or_default()), Some("§10.8/§11：具名实参必须匹配声明".into()), None),
            }
        }
        let positional = args.iter().filter(|a| a.name.is_none()).count();
        let required = f.params.iter().filter(|(n, _)| n != "self").count();
        if positional < required && f.params.iter().all(|(_, t)| !matches!(t, Ty::Invalid)) {
            // defaults may fill the gap (§3.3 param `= expr`), otherwise E-0900
            if !f.params.iter().any(|(_, _)| true) {
                self.emit("E-0900", call.span, "调用缺少必填参数", &name, Some("§3.3：默认值可省略实参".into()), None);
            }
        }
        let _ = named_used;
        f.ret.clone()
    }

    /// §4.4/§4.2: operator typing with the implicit-conversion ban.
    fn binop_ty(&mut self, op: crate::token::Punct, l: &Ty, r: &Ty, span: Span) -> Ty {
        use crate::token::Punct::*;
        match op {
            AmpAmp | PipePipe => {
                if !matches!(l, Ty::Bool) && !matches!(l, Ty::Invalid) {
                    self.emit("E-0110", span, "逻辑运算的操作数必须是 bool", format!("{}", l.text()), Some("§4.4：&& / || 短路求值，操作数为 bool".into()), None);
                }
                if !matches!(r, Ty::Bool) && !matches!(r, Ty::Invalid) {
                    self.emit("E-0110", span, "逻辑运算的右操作数必须是 bool", format!("{}", r.text()), None, None);
                }
                Ty::Bool
            }
            EqEq | BangEq => {
                if !types_comparable_for_eq(l, r) {
                    self.emit("E-0110", span, format!("`==` 两侧类型不兼容：{} 与 {}", l.text(), r.text()), "比较", Some("§4.2：无隐式转换".into()), Some("显式 `as`，或对 str 用 a.bytes() == b.bytes()（§2.10）".into()));
                }
                Ty::Bool
            }
            Lt | LtEq | Gt | GtEq => {
                if !self.type_compatible(l, r) && !matches!(l, Ty::Invalid) {
                    self.emit("E-0110", span, format!("比较两侧类型不一致：{} 与 {}", l.text(), r.text()), "比较", Some("§4.2".into()), None);
                }
                Ty::Bool
            }
            Plus | Minus | Star | Slash | Percent | Amp | Hat | Pipe | Shl | Shr => {
                if l.is_numeric() && r.is_numeric() && !self.type_compatible(l, r) {
                    // UB-001 / UB-002: mixing integer widths or float/integer is an error.
                    let code = if (l.is_float() && !r.is_float()) || (r.is_float() && !l.is_float()) { "E-0111" } else { "E-0110" };
                    self.emit(code, span, format!("隐式数字转换：{} 与 {} 不可运算", l.text(), r.text()), "运算", Some("§4.2 UB-001/UB-002 禁令；必须显式 `x as T`".into()), Some(format!("改写为 (a as {}) {t} (b as {})", l.text(), r.text(), t = op_text(op))));
                    return l.clone();
                }
                if matches!(op, Shl | Shr) && !l.is_integer() {
                    self.emit("E-0110", span, "移位只允许整型", format!("{}", l.text()), Some("§4.12".into()), None);
                }
                if matches!(op, Slash | Percent) && !l.is_numeric() {
                    self.emit("E-0110", span, "除法/取模需要数值类型", format!("{}", l.text()), None, None);
                }
                if matches!(l, Ty::Str | Ty::String) && matches!(op, Plus) && matches!(r, Ty::Str | Ty::String) {
                    return Ty::String;
                }
                if !l.is_numeric() && !matches!(l, Ty::Invalid) {
                    self.emit("E-0110", span, format!("该类型不支持 `{}`", op_text(op)), format!("{}", l.text()), Some("§4.4 运算符语义表".into()), None);
                }
                l.clone()
            }
            _ => {
                let _ = (l, r, span);
                Ty::Invalid
            }
        }
    }

    fn resolvable_by_trait_path(&self, found: &[usize], name: &str) -> bool {
        // §4.14: ambiguity is only real when two traits at the same level both provide `name`.
        let mut owners: BTreeSet<String> = BTreeSet::new();
        for i in found {
            let f = &self.prog.fns[*i];
            if f.name == name {
                owners.insert(String::new());
            } else if let Some(t) = f.name.split("::").next() {
                owners.insert(t.to_string());
            }
        }
        owners.len() <= 1
    }

    fn check_embed_expr(&mut self, e: &EmbedBlock, span: Span) {
        let fake = Item {
            attrs: Vec::new(),
            docs: Docs::default(),
            vis: Visibility::Private,
            span,
            kind: ItemKind::Fn {
                sig: FnSig { name: String::new(), name_span: span, generics: Vec::new(), params: Vec::new(), ret: None, where_preds: Vec::new(), is_unsafe: false, span },
                body: Body::Block(Block { stmts: Vec::new(), tail: None, span }),
            },
        };
        self.check_embed(e, &fake);
    }

    fn b_track_declared(&self, lang: &str) -> bool {
        self.b_track_versions.iter().any(|(k, _)| k == lang)
    }

    fn link_names(&self) -> &[String] {
        &self.link_unit_names
    }
}

fn op_text(op: crate::token::Punct) -> &'static str {
    use crate::token::Punct::*;
    match op {
        Plus => "+", Minus => "-", Star => "*", Slash => "/", Percent => "%",
        Amp => "&", Hat => "^", Pipe => "|", Shl => "<<", Shr => ">>",
        EqEq => "==", BangEq => "!=", Lt => "<", LtEq => "<=", Gt => ">", GtEq => ">=",
        AmpAmp => "&&", PipePipe => "||", _ => "op",
    }
}

fn compound_to_bin(op: crate::token::Punct) -> crate::token::Punct {
    use crate::token::Punct::*;
    match op {
        PlusEq => Plus, MinusEq => Minus, StarEq => Star, SlashEq => Slash, PercentEq => Percent,
        AmpEq => Amp, HatEq => Hat, PipeEq => Pipe, ShlEq => Shl, ShrEq => Shr, Eq => Plus,
        other => other,
    }
}

fn base_of(t: &Ty) -> String {
    match t {
        Ty::Named(n) | Ty::Adt(n) | Ty::Generic(n) | Ty::Dyn(n) => n.clone(),
        Ty::Ref { inner, .. } | Ty::Ptr { inner, .. } | Ty::Boxed { inner } => base_of(inner),
        Ty::Vec { inner } | Ty::Slice { inner } | Ty::Array { inner, .. } | Ty::Rc { inner, .. } | Ty::Option { inner } => base_of(inner),
        Ty::String => "String".into(),
        Ty::Str => "str".into(),
        other => other.text(),
    }
}

/// §4.6 — the closed `env` field set. Adding a field is a MINOR; an implementation inventing one
/// is UB-024, so this table is exhaustive by construction.
fn env_field_ty(field: &str) -> Option<Ty> {
    Some(match field {
        "iter" | "runtime_s" | "ram_mb" | "chain_id" | "node_idx" | "focus_id" => Ty::Prim(Prim::U32),
        "realtime" => Ty::Prim(Prim::U64),
        "cpu_use" | "gpu_use" => Ty::Prim(Prim::F32),
        "platform" | "build_id" => Ty::Str,
        _ => return None,
    })
}

fn types_comparable_for_eq(l: &Ty, r: &Ty) -> bool {
    if l == r {
        return true;
    }
    match (l, r) {
        (Ty::Str, Ty::String) | (Ty::String, Ty::Str) => true,
        (a, b) => a.is_numeric() && b.is_numeric() && type_compatible(a, b),
    }
}


// ---------------------------------------------------------------- helpers

fn is_std_path(p: &str) -> bool {
    p == "std" || p.starts_with("std/")
}

fn returns_fallible(t: &Option<Type>) -> bool {
    t.as_ref().map(|t| match &t.kind {
        TypeKind::Named { path, .. } => path.last().map(|s| s == "Result" || s == "Option").unwrap_or(false),
        _ => false,
    }).unwrap_or(false)
}

pub(crate) fn block_always_returns(b: &Block) -> bool {
    b.stmts.iter().any(|s| stmt_always_returns(s)) || b.tail.as_ref().map(expr_always_returns).unwrap_or(false)
}

fn stmt_always_returns(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::Return { .. } => true,
        StmtKind::If { then, else_, .. } => {
            else_.as_ref().map(|e| else_always_returns(e)).unwrap_or(false) && block_always_returns(then)
        }
        StmtKind::Match { arms, .. } => {
            !arms.is_empty() && arms.iter().all(|a| a.guard.is_none() && match &a.body {
                ArmBody::Expr(e) => expr_always_returns(e),
                ArmBody::Block(b) => block_always_returns(b),
            })
        }
        _ => false,
    }
}

fn else_always_returns(e: &ElseBranch) -> bool {
    match e {
        ElseBranch::Block(b) => block_always_returns(b),
        ElseBranch::If(s) => stmt_always_returns(s),
    }
}

pub(crate) fn expr_always_returns(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::If { then, else_, .. } => {
            else_.as_ref().map(|e| else_always_returns(e)).unwrap_or(false) && block_always_returns(then)
        }
        ExprKind::Match { arms, .. } => {
            !arms.is_empty() && arms.iter().all(|a| a.guard.is_none() && match &a.body {
                ArmBody::Expr(e) => expr_always_returns(e),
                ArmBody::Block(b) => block_always_returns(b),
            })
        }
        ExprKind::Block(b) => block_always_returns(b),
        ExprKind::Unsafe(b) => block_always_returns(b),
        _ => false,
    }
}

fn m_span(items: &[Item]) -> Span {
    items.first().map(|i| i.span).unwrap_or(Span::empty_at(0, 0))
}

fn type_base_name(t: &Ty) -> String {
    match t {
        Ty::Named(n) | Ty::Adt(n) | Ty::Dyn(n) | Ty::Generic(n) => n.clone(),
        Ty::Ref { inner, .. } => type_base_name(inner),
        Ty::Vec { inner } => format!("Vec<{}>", type_base_name(inner)),
        Ty::Option { inner } => format!("Option<{}>", type_base_name(inner)),
        other => other.text(),
    }
}

fn type_has_inline_resolution_diagnostic(t: &Type) -> bool {
    match &t.kind {
        TypeKind::Array { .. } | TypeKind::Dyn { .. } => true,
        TypeKind::Ref { inner, .. } | TypeKind::Ptr { inner, .. } | TypeKind::Slice { inner } => type_has_inline_resolution_diagnostic(inner),
        TypeKind::FnPtr { params, ret } => params.iter().any(type_has_inline_resolution_diagnostic) || ret.as_ref().map(|r| type_has_inline_resolution_diagnostic(r)).unwrap_or(false),
        TypeKind::Tuple(v) => v.iter().any(type_has_inline_resolution_diagnostic),
        TypeKind::Named { args, .. } => args.iter().any(type_has_inline_resolution_diagnostic),
        _ => false,
    }
}

fn is_self_type(t: &Type) -> bool {
    matches!(&t.kind, TypeKind::Named { path, .. } if path.len() == 1 && path[0] == "Self")
}

fn type_mentions_self(t: &Type) -> bool {
    match &t.kind {
        TypeKind::Named { path, args } => path.first().map(String::as_str) == Some("Self") || args.iter().any(type_mentions_self),
        TypeKind::Ref { inner, .. } | TypeKind::Ptr { inner, .. } => type_mentions_self(inner),
        TypeKind::Array { inner, .. } | TypeKind::Slice { inner } => type_mentions_self(inner),
        TypeKind::Dyn { bounds, .. } => bounds.iter().any(|b| b.args.iter().any(type_mentions_self)),
        TypeKind::FnPtr { params, ret } => params.iter().any(type_mentions_self) || ret.as_ref().map(|t| type_mentions_self(t)).unwrap_or(false),
        TypeKind::Tuple(items) => items.iter().any(type_mentions_self),
        TypeKind::Prim(_) | TypeKind::Never | TypeKind::Invalid => false,
    }
}

fn type_needs_self_layout(t: &Type) -> bool {
    match &t.kind {
        TypeKind::Named { path, args } => path.first().map(String::as_str) == Some("Self") || args.iter().any(type_needs_self_layout),
        TypeKind::Ref { .. } | TypeKind::Ptr { .. } => false,
        TypeKind::Array { inner, .. } | TypeKind::Slice { inner } => type_needs_self_layout(inner),
        TypeKind::Dyn { bounds, .. } => bounds.iter().any(|b| b.args.iter().any(type_needs_self_layout)),
        TypeKind::FnPtr { params, ret } => params.iter().any(type_needs_self_layout) || ret.as_ref().map(|t| type_needs_self_layout(t)).unwrap_or(false),
        TypeKind::Tuple(items) => items.iter().any(type_needs_self_layout),
        TypeKind::Prim(_) | TypeKind::Never | TypeKind::Invalid => false,
    }
}

fn method_excluded_by_sized(sig: &FnSig) -> bool {
    sig.where_preds.iter().any(|p| is_self_type(&p.ty) && p.bounds.iter().any(|b| {
        !b.negated && b.path.last().map(String::as_str) == Some("Sized")
    }))
}

fn method_is_object_safe(sig: &FnSig) -> bool {
    if !sig.generics.is_empty() {
        return false;
    }
    if method_excluded_by_sized(sig) {
        return true;
    }
    let Some(receiver) = sig.params.first() else { return false };
    let dispatchable_receiver = receiver.name == "self" && match &receiver.ty.kind {
        TypeKind::Ref { inner, .. } => is_self_type(inner) || matches!(&inner.kind, TypeKind::Named { path, .. } if path.len() == 1 && path[0] == "self"),
        _ => false,
    };
    dispatchable_receiver
        && !sig.ret.as_ref().map(type_mentions_self).unwrap_or(false)
        && !sig.params.iter().skip(1).any(|p| type_needs_self_layout(&p.ty))
}

fn substitute_self(t: &Ty, self_ty: &Ty) -> Ty {
    match t {
        Ty::Named(n) if n == "Self" || n == "self" => self_ty.clone(),
        Ty::Ref { inner, mutable, lifetime } => Ty::Ref { inner: Box::new(substitute_self(inner, self_ty)), mutable: *mutable, lifetime: lifetime.clone() },
        Ty::Boxed { inner } => Ty::Boxed { inner: Box::new(substitute_self(inner, self_ty)) },
        Ty::Vec { inner } => Ty::Vec { inner: Box::new(substitute_self(inner, self_ty)) },
        Ty::Option { inner } => Ty::Option { inner: Box::new(substitute_self(inner, self_ty)) },
        Ty::Result { ok, err } => Ty::Result { ok: Box::new(substitute_self(ok, self_ty)), err: Box::new(substitute_self(err, self_ty)) },
        Ty::Slice { inner } => Ty::Slice { inner: Box::new(substitute_self(inner, self_ty)) },
        Ty::Rc { inner, atomic } => Ty::Rc { inner: Box::new(substitute_self(inner, self_ty)), atomic: *atomic },
        Ty::Tuple(v) => Ty::Tuple(v.iter().map(|x| substitute_self(x, self_ty)).collect()),
        other => other.clone(),
    }
}

fn contains_ref_needing_lifetime(t: &Ty) -> bool {
    match t {
        Ty::Ref { lifetime, .. } => lifetime.is_none(),
        Ty::Boxed { inner } | Ty::Vec { inner } | Ty::Slice { inner } | Ty::Option { inner } | Ty::Rc { inner, .. } => contains_ref_needing_lifetime(inner),
        Ty::Result { ok, err } => contains_ref_needing_lifetime(ok) || contains_ref_needing_lifetime(err),
        Ty::Tuple(v) => v.iter().any(|x| contains_ref_needing_lifetime(x)),
        _ => false,
    }
}

/// §2.8/§4.13: the value of an integer literal whose type is still the context's to choose — a bare
/// unsuffixed literal, or a unary minus over one (`128`, `-128`, `- -1`). `None` for a suffixed
/// literal (it already has a type, so §2.8 checks it in `int_lit_ty`) and for one too wide for
/// `i128` (whose `E-0042` `int_lit_ty` already reports).
pub fn adaptable_int_value(e: &Expr) -> Option<i128> {
    match &e.kind {
        ExprKind::Lit(Lit::Int(i)) => {
            if i.suffix.is_some() {
                return None;
            }
            i128::try_from(i.value?).ok()
        }
        ExprKind::Unary { op: crate::token::Punct::Minus, expr } => adaptable_int_value(expr)?.checked_neg(),
        _ => None,
    }
}

/// §2.8: is this compile-time value representable in `p`? `usize`/`isize` use the target width
/// `Prim::bits()` reports (64 here), which is the same width stage [8] emits.
pub fn int_value_fits(p: Prim, v: i128) -> bool {
    match p {
        Prim::U8 => v >= 0 && v <= u8::MAX as i128,
        Prim::U16 => v >= 0 && v <= u16::MAX as i128,
        Prim::U32 => v >= 0 && v <= u32::MAX as i128,
        Prim::U64 | Prim::Usize => v >= 0 && v <= u64::MAX as i128,
        Prim::U128 => v >= 0,
        Prim::I8 => v >= i8::MIN as i128 && v <= i8::MAX as i128,
        Prim::I16 => v >= i16::MIN as i128 && v <= i16::MAX as i128,
        Prim::I32 => v >= i32::MIN as i128 && v <= i32::MAX as i128,
        Prim::I64 | Prim::Isize => v >= i64::MIN as i128 && v <= i64::MAX as i128,
        Prim::I128 => true,
        _ => true,
    }
}

/// §4.2: assignment/argument compatibility, with no implicit numeric conversion anywhere.
pub fn type_compatible(want: &Ty, got: &Ty) -> bool {
    if want == got {
        return true;
    }
    match (want, got) {
        (Ty::Invalid, _) | (_, Ty::Invalid) => true,
        (Ty::Auto, _) | (_, Ty::Auto) => true,
        // §2.6/§4.13: `job: 0`, `f(retries: 3)`, `let n: u32 = 0`. The literal takes the
        // context type. This is not an implicit conversion — the literal has no type of its own.
        (Ty::IntLit, other) | (other, Ty::IntLit) => other.is_integer() || matches!(other, Ty::IntLit),
        // §4.1: the built-in generic types are compatible parameter by parameter, and an
        // unresolved parameter (a constructor whose other arm was not written) matches anything.
        (Ty::Option { inner: a }, Ty::Option { inner: b }) => type_compatible(a, b) || matches!(**a, Ty::Invalid) || matches!(**b, Ty::Invalid),
        (Ty::Result { ok: o1, err: e1 }, Ty::Result { ok: o2, err: e2 }) => (type_compatible(o1, o2) || matches!(**o1, Ty::Invalid) || matches!(**o2, Ty::Invalid)) && (type_compatible(e1, e2) || matches!(**e1, Ty::Invalid) || matches!(**e2, Ty::Invalid)),
        (Ty::Vec { inner: a }, Ty::Vec { inner: b }) | (Ty::Boxed { inner: a }, Ty::Boxed { inner: b }) => type_compatible(a, b) || matches!(**a, Ty::Invalid) || matches!(**b, Ty::Invalid),
        (Ty::Rc { inner: a, atomic: aa }, Ty::Rc { inner: b, atomic: bb }) => aa == bb && (type_compatible(a, b) || matches!(**a, Ty::Invalid) || matches!(**b, Ty::Invalid)),
        (Ty::Tuple(x), Ty::Tuple(y)) => x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| type_compatible(p, q)),
        (Ty::Str, Ty::String) | (Ty::String, Ty::Str) => true,
        (Ty::Ref { inner: w, .. }, g) => type_compatible(w, g),
        (w, Ty::Ref { inner: g, .. }) => type_compatible(w, g),
        (Ty::Slice { inner: w }, Ty::Vec { inner: g }) | (Ty::Vec { inner: w }, Ty::Slice { inner: g }) => type_compatible(w, g),
        (Ty::Array { inner: w, n: wn }, Ty::Vec { inner: g }) => wn == &0 && type_compatible(w, g),
        (Ty::Named(a), Ty::Adt(b)) | (Ty::Adt(a), Ty::Named(b)) => a == b,
        _ => false,
    }
}

/// §4.10: iterator item type for `for x in it`.
fn iterator_item(t: &Ty, _prog: &Program) -> Option<Ty> {
    match t {
        Ty::Array { inner, .. } | Ty::Slice { inner } | Ty::Vec { inner } => Some((**inner).clone()),
        Ty::Tuple(_) => Some(Ty::Unit),
        _ => Some(Ty::Invalid),
    }
}

fn scrut_is_enum(t: &Ty) -> bool {
    matches!(t, Ty::Adt(_) | Ty::Named(_))
}

/// §8.4 — the node table. Nodes are top-level `expr_stmt`s of a chain body; `let`/`var`/plain
/// assignment/`label` are the preamble of the node that follows them; `if`/`match` bodies never
/// open a node.
pub fn build_node_table(src: &Sources, stmts: &[Stmt]) -> (Vec<NodeDesc>, BTreeMap<String, usize>) {
    let mut nodes: Vec<NodeDesc> = Vec::new();
    let mut labels: BTreeMap<String, usize> = BTreeMap::new();
    let mut pending_preamble_has_node = false;
    for s in stmts {
        match &s.kind {
            StmtKind::Expr { expr, linkage } => {
                let p = src.line_col(expr.span).0;
                nodes.push(NodeDesc { idx: nodes.len() as u32, line: p.line, col: p.column, linkage_count: linkage.len(), host_event: host_event_name(expr) });
                pending_preamble_has_node = true;
            }
            StmtKind::Label { name, .. } => {
                // §8.2: `goto("anchor")` jumps to the label; the label anchors the node that follows
                let idx = nodes.len();
                labels.insert(name.clone(), idx);
                let _ = pending_preamble_has_node;
                pending_preamble_has_node = false;
            }
            _ => {}
        }
    }
    // `start_flag` is also an anchor (§8.2), registered as the node its host statement opens.
    (nodes, labels)
}

fn host_event_name(e: &Expr) -> Option<String> {
    match &e.kind {
        ExprKind::Call { callee, .. } => match &callee.kind {
            ExprKind::Ident(n) => Some(n.clone()),
            ExprKind::Path(p) => Some(p.join("::")),
            _ => None,
        },
        ExprKind::Method { name, .. } => Some(name.clone()),
        _ => None,
    }
}

fn pat_bindings(p: &Pat) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    collect_bindings(p, &mut out);
    out
}
fn collect_bindings(p: &Pat, out: &mut BTreeSet<String>) {
    match &p.kind {
        PatKind::Binding { name, sub, .. } => {
            out.insert(name.clone());
            if let Some(sub) = sub {
                collect_bindings(sub, out);
            }
        }
        PatKind::Tuple(v) | PatKind::Or(v) | PatKind::Exclude(v) | PatKind::Slice(v, _) => {
            for x in v {
                collect_bindings(x, out);
            }
        }
        PatKind::Constructor { args, fields, .. } => {
            for x in args {
                collect_bindings(x, out);
            }
            for (_, x) in fields {
                collect_bindings(x, out);
            }
        }
        PatKind::Range { lo, hi, .. } => {
            collect_bindings(lo, out);
            collect_bindings(hi, out);
        }
        _ => {}
    }
}

fn pat_depth(p: &Pat) -> usize {
    1 + match &p.kind {
        PatKind::Tuple(v) | PatKind::Or(v) | PatKind::Exclude(v) => v.iter().map(pat_depth).max().unwrap_or(0),
        PatKind::Slice(v, r) => v.iter().map(pat_depth).max().unwrap_or(0).max(r.as_ref().map(|x| pat_depth(x)).unwrap_or(0)),
        PatKind::Constructor { args, fields, .. } => args.iter().map(pat_depth).chain(fields.iter().map(|(_, x)| pat_depth(x))).max().unwrap_or(0),
        PatKind::Binding { sub, .. } => sub.as_ref().map(|sub| pat_depth(sub)).unwrap_or(0),
        PatKind::Range { lo, hi, .. } => pat_depth(lo).max(pat_depth(hi)),
        _ => 0,
    }
}

fn pat_covers_all(p: &Pat) -> bool {
    matches!(p.kind, PatKind::Wildcard)
}

fn pat_is_subsumed(p: &Pat, earlier: &[MatchArm]) -> bool {
    earlier.iter().any(|a| {
        if a.guard.is_some() {
            return false;
        }
        pat_covers_all(&a.pat) || pats_equal(p, &a.pat)
    })
}

fn pats_equal(a: &Pat, b: &Pat) -> bool {
    format!("{:?}", a.kind) == format!("{:?}", b.kind)
}

fn covers_bool(arms: &[MatchArm]) -> bool {
    let has = |want: bool| {
        arms.iter().any(|a| {
            if a.guard.is_some() {
                return false;
            }
            match &a.pat.kind {
                PatKind::Lit(Lit::Bool(b)) => *b == want,
                PatKind::Path(p) => p.last().map(|s| s == if want { "true" } else { "false" }).unwrap_or(false),
                _ => false,
            }
        })
    };
    has(true) && has(false)
}

/// §3.12: exhaustiveness for an enum means every variant is named by some guard-free arm.
fn covers_enum(arms: &[MatchArm], enum_name: &str, prog: &Program) -> bool {
    let Some(ei) = prog.enum_by_name(enum_name) else {
        return false;
    };
    let variants = prog.enums[ei].variants.clone();
    variants.iter().all(|(v, _, _)| {
        arms.iter().any(|a| {
            if a.guard.is_some() {
                return false;
            }
            arm_names_variant(&a.pat, v)
        })
    })
}

/// §4.1 + §3.12: `Option`/`Result` are closed built-in enums, so their variant set is fixed and
/// needs no `Program` lookup — the same "every variant named by a guard-free arm" rule applies.
fn covers_named_variants(arms: &[MatchArm], variants: &[&str]) -> bool {
    variants.iter().all(|v| arms.iter().any(|a| a.guard.is_none() && arm_names_variant(&a.pat, v)))
}

fn arm_names_variant(p: &Pat, variant: &str) -> bool {
    match &p.kind {
        PatKind::Path(path) => path.last().map(|x| x == variant).unwrap_or(false),
        PatKind::Constructor { path, .. } => path.last().map(|x| x == variant).unwrap_or(false),
        PatKind::Binding { sub: Some(sub), .. } => arm_names_variant(sub, variant),
        PatKind::Or(alts) => alts.iter().any(|s| arm_names_variant(s, variant)),
        _ => false,
    }
}

fn covers_int_range(arms: &[MatchArm], _p: Prim) -> bool {
    // A conservative check: any literal/range arm set plus a final wildcard is handled above;
    // full interval union is only attempted for the simple shapes the spec's example uses.
    arms.iter().any(|a| matches!(&a.pat.kind, PatKind::Range { .. }))
}

/// `infy check` driver for one resolved module: declarations, then bodies.
pub fn check_files(src: &Sources, h: &mut Handler, module: &str, files: &[(FileId, String, ParsedFile)], a_track_declared: bool, b_tracks: Vec<(String, String)>, link_units: Vec<String>) -> Program {
    let mut c = Checker::new(src, h, module);
    c.a_track_declared = a_track_declared;
    c.b_track_versions = b_tracks;
    c.link_unit_names = link_units;
    c.collect(files);
    c.check_bodies(files);
    c.prog
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{lexer, parser};

    /// Stages [1]–[4] over a one-file module: `(code, title)` in emission order.
    fn diags(src: &str) -> Vec<(String, String)> {
        let mut sources = Sources::default();
        let f = sources.add("p/mod.infy".to_string(), format!("package p\n\n{src}\n"));
        let mut h = Handler::default();
        let lexed = lexer::lex_file(&sources, f, &mut h);
        let pf = parser::parse(&sources, f, &lexed, &mut h);
        check_files(&sources, &mut h, "t/p", &[(f, "t/p".to_string(), pf)], false, vec![], vec![]);
        h.diags.iter().map(|d| (d.code.clone(), d.title.clone())).collect()
    }

    fn codes(src: &str) -> Vec<String> {
        diags(src).into_iter().map(|(c, _)| c).collect()
    }

    fn multi_diags(entries: &[(&str, &str)]) -> Vec<(String, String)> {
        let mut sources = Sources::default();
        let mut owned = Vec::new();
        for (path, src) in entries {
            let f = sources.add((*path).to_string(), format!("package {path}\n\n{src}\n"));
            let mut h = Handler::default();
            let lexed = lexer::lex_file(&sources, f, &mut h);
            let pf = parser::parse(&sources, f, &lexed, &mut h);
            owned.push((f, format!("t/{path}"), pf));
        }
        let mut h = Handler::default();
        check_files(&sources, &mut h, "t/a", &owned, false, vec![], vec![]);
        h.diags.iter().map(|d| (d.code.clone(), d.title.clone())).collect()
    }

    fn checked(src: &str) -> Program {
        let mut sources = Sources::default();
        let f = sources.add("p/mod.infy".to_string(), format!("package p\n\n{src}\n"));
        let mut h = Handler::default();
        let lexed = lexer::lex_file(&sources, f, &mut h);
        let pf = parser::parse(&sources, f, &lexed, &mut h);
        check_files(&sources, &mut h, "t/p", &[(f, "t/p".to_string(), pf)], false, vec![], vec![])
    }

    /// The "legal program" half of a pair: a source that must produce no *error*.
    fn clean(src: &str) {
        let c = errors(src);
        assert!(c.is_empty(), "expected no errors, got {c:?}\n--- source ---\n{src}");
    }

    fn errors(src: &str) -> Vec<String> {
        codes(src).into_iter().filter(|c| c.starts_with('E')).collect()
    }

    fn got(src: &str, code: &str) -> bool {
        codes(src).iter().any(|c| c == code)
    }

    const FNS: &str = "fn spawn() { }\nfn harvest() { }\nfn gate() { }\nfn retry() { }\nfn finalize() { }\nfn all_green() -> bool { true }\nfn take_u8(x: u8) { }\nfn take_i32(x: i32) { }\n";

    // ------------------------------------------------------------- §1.1 / §4.10 explicit return

    #[test]
    fn explicit_return_at_the_end_of_a_body_is_not_a_missing_value() {
        clean("fn g() -> i64 { return -128; }");
        clean("fn g() -> i64 { let v: i64 = -128; return v; }");
        clean("fn g() -> i64 { { return -128; } }");
    }

    #[test]
    fn both_if_branches_return_without_a_tail_expression() {
        clean("fn g(x: bool) -> i64 { if (x) { return 1; } else { return -128; } }");
        clean("fn g(x: bool) -> i64 { if (x) { { return 1; } } else { return -128; } }");
        clean("fn g(x: bool) -> i64 { if (x) { return 1; } else if (!x) { return 2; } else { return 3; } }");
    }

    #[test]
    fn an_if_without_else_still_has_a_fallthrough_path() {
        assert_eq!(errors("fn g(x: bool) -> i64 { if (x) { return 1; } }"), ["E-0110"]);
        assert_eq!(errors("fn g(x: bool) -> i64 { if (x) { return 1; } else { let v = 2; } }"), ["E-0110"]);
        assert_eq!(errors("fn g(x: bool) -> i64 { if (x) { return 1; }; }"), ["E-0053"]);
        assert_eq!(errors("fn g(x: bool) -> i64 { if (x) { return 1; } else { let v = 2; }; }"), ["E-0053"]);
    }

    #[test]
    fn every_unguarded_match_arm_can_return_from_the_function() {
        clean("fn g(x: Option<u32>) -> i64 { match (x) { Some(0) => { return 1; }, _ => { return -128; } } }");
        clean("fn g(x: Option<u32>, y: bool) -> i64 { match (x) { Some(0) => if (y) { return 1; } else { return 2; }, _ => { return 3; } } }");
    }

    #[test]
    fn a_guarded_or_fallthrough_match_arm_still_needs_a_return_path() {
        assert_eq!(errors("fn g(x: Option<u32>, y: bool) -> i64 { match (x) { Some(0) if (y) => { return 1; }, _ => { return 2; } } }"), ["E-0110"]);
        assert_eq!(errors("fn g(x: Option<u32>) -> i64 { match (x) { Some(0) => { return 1; }, _ => { } } }"), ["E-0110"]);
        assert_eq!(errors("fn g(x: Option<u32>, y: bool) -> i64 { match (x) { Some(0) if (y) => { return 1; }, _ => { return 2; } }; }"), ["E-0053"]);
        assert_eq!(errors("fn g(x: Option<u32>) -> i64 { match (x) { Some(0) => { return 1; }, _ => { } }; }"), ["E-0053"]);
    }

    #[test]
    fn an_empty_body_and_break_are_not_proofs_of_function_return() {
        assert_eq!(errors("fn g() -> i64 { }"), ["E-0053"]);
        assert!(errors("fn g() -> i64 { loop { break; } }").iter().any(|c| c == "E-0053"));
    }

    // ------------------------------------------------------------- §4.7.5 unsafe gates

    #[test]
    fn raw_pointer_dereference_outside_unsafe_is_e1030() {
        assert_eq!(errors("fn f(p: *mut u32) -> u32 { *p }"), vec!["E-1030"]);
    }

    #[test]
    fn statement_unsafe_sets_and_restores_in_unsafe() {
        clean("static mut P: *mut u32 = 0 as *mut u32;\nchain C { unsafe { let x: u32 = *P; }; }");
        let c = codes("static mut P: *mut u32 = 0 as *mut u32;\nchain C { unsafe { let x: u32 = *P; }; let y: u32 = *P; }");
        assert_eq!(c.iter().filter(|c| c.as_str() == "E-1030").count(), 1, "{c:?}");
    }

    // ------------------------------------------------------------- §4.1 built-in constructors

    /// §4.1: `Some`/`None`/`Ok`/`Err` are constructors of the built-in `Option`/`Result`, not
    /// ordinary identifiers — treating them as identifiers reported a false `E-0101` on `Ok(v)`.
    #[test]
    fn builtin_constructors_are_not_e0101() {
        let c = codes("struct E { pub c: u32 }\nfn a() -> Option<u32> { Some(1) }\nfn b() -> Option<u32> { None }\nfn c() -> Result<u32, E> { Ok(1) }\nfn d() -> Result<u32, E> { Err(E { c: 0 }) }");
        assert!(!c.contains(&"E-0101".to_string()), "{c:?}");
    }

    /// §4.1 + §4.2: the constructor's parameter type comes from its argument, so a wrong-width
    /// argument is still an implicit conversion and must be reported.
    #[test]
    fn constructor_inner_type_follows_the_argument() {
        assert!(got("fn f() -> Option<u32> { Some(1u64) }", "E-0110"), "Option<u32> <- Option<u64> must not pass");
        clean("fn f() -> Option<u64> { Some(1u64) }");
        clean("fn f() -> Option<u32> { Some(1) }");
    }

    #[test]
    fn user_enum_constructor_call_has_the_enum_type() {
        let mut sources = Sources::default();
        let f = sources.add(
            "p/mod.infy".to_string(),
            "package p\n\nenum Q { X, Y(u32) }\nfn make() -> Q { let q = Q::Y(7u32); return q; }\n".to_string(),
        );
        let mut h = Handler::default();
        let lexed = lexer::lex_file(&sources, f, &mut h);
        let pf = parser::parse(&sources, f, &lexed, &mut h);
        let prog = check_files(&sources, &mut h, "t/p", &[(f, "t/p".to_string(), pf.clone())], false, vec![], vec![]);
        assert!(h.diags.iter().all(|d| !d.code.starts_with('E')), "{:?}", h.diags);
        let ItemKind::Fn { body: Body::Block(block), .. } = &pf.items[1].kind else {
            panic!("make must be a function");
        };
        let StmtKind::Let { init: Some(init), .. } = &block.stmts[0].kind else {
            panic!("the constructor must initialize q");
        };
        assert!(matches!(init.kind, ExprKind::Call { .. }));
        assert_eq!(prog.ty(init.span), Some(&Ty::Adt("Q".to_string())));
    }

    #[test]
    fn user_enum_constructor_payload_types_are_checked() {
        let enum_q = "enum Q { X, Y(u32) }\n";
        clean(&format!("{enum_q}fn make() -> Q {{ Q::Y(7u32) }}"));
        clean(&format!("{enum_q}fn make() -> Q {{ Q::Y(7) }}"));
        assert_eq!(errors(&format!("{enum_q}fn make() -> Q {{ Q::Y(7u64) }}")), ["E-0110"]);
        assert_eq!(errors("enum Q { X, Y(u8) }\nfn make() -> Q { Q::Y(300) }"), ["E-0042"]);
    }

    #[test]
    fn user_enum_constructor_arity_and_argument_names_are_checked() {
        let enum_q = "enum Q { X, Y(u32) }\n";
        clean(&format!("{enum_q}fn make() -> Q {{ Q::X() }}"));
        for call in ["Q::Y()", "Q::Y(1u32, 2u32)", "Q::Y(n = 1u32)", "Q::X(1u32)"] {
            assert_eq!(errors(&format!("{enum_q}fn make() -> Q {{ {call} }}")), ["E-0900"], "{call}");
        }
    }

    #[test]
    fn user_enum_constructor_paths_do_not_confuse_qualified_functions() {
        clean("fn Y(_: u32) -> u32 { 1 } fn make() -> u32 { p::Y(2u32) }");
        for call in ["Q::Nope(1u32)", "Nope::Y(1u32)"] {
            let src = format!(
                "enum Q {{ X, Y(u32) }}\nfn Nope(_: u32) -> Q {{ Q::X }}\nfn Y(_: u32) -> Q {{ Q::X }}\nfn make() -> Q {{ {call} }}"
            );
            assert_eq!(errors(&src), ["E-0101"], "{call}");
        }
    }

    // ------------------------------------------------------------- §4.1 undeclared names

    /// §4.1 / UB-005: reading a name that was never bound is `E-0101`, not a runtime null.
    #[test]
    fn undeclared_identifier_read_is_e0101() {
        assert!(got("fn f() { let y = zzz; }", "E-0101"));
    }

    /// §5.3: an unresolvable callee is `E-0101`.
    #[test]
    fn undeclared_callee_is_e0101() {
        assert!(got("fn f() { nope(1u64); }", "E-0101"));
    }

    // ------------------------------------------------------------- §2.8 / §4.13 literal typing

    /// §4.13 rule 7: an unconstrained unsuffixed integer literal is `i32` — deliberately not `i64`.
    #[test]
    fn unsuffixed_literal_defaults_to_i32_not_i64() {
        assert!(got("fn f() { let x = 1; let y: u32 = x; }", "E-0110"), "default type is not i32");
        clean("fn f() { let x = 1; let y: i32 = x; }");
    }

    /// §2.6 / §4.13: the same literal adapts to the parameter type instead of being converted.
    #[test]
    fn unsuffixed_literal_adapts_to_the_parameter_type() {
        clean(&format!("{FNS}fn f() {{ take_u8(200); take_i32(1); }}"));
    }

    /// F49: generated nodes keep the host item's diagnostic coordinates, but a stable non-zero
    /// generation distinguishes their type-table entries. Both literals therefore survive stage [4]
    /// even though `Program::ty_of` is keyed by the complete `Span`.
    #[test]
    fn derived_literals_keep_distinct_types_on_the_same_source_range() {
        let mut sources = Sources::default();
        let f = sources.add(
            "p/mod.infy".to_string(),
            "package p\n\n#[derive(HasField)]\nstruct S { a: u32, b: bool }\n".to_string(),
        );
        let mut h = Handler::default();
        let lexed = lexer::lex_file(&sources, f, &mut h);
        let pf = parser::parse(&sources, f, &lexed, &mut h);
        let host_span = pf
            .items
            .iter()
            .find(|i| matches!(i.kind, ItemKind::Struct { .. }))
            .expect("struct S")
            .span;
        let mut files: BTreeMap<FileId, ParsedFile> = BTreeMap::new();
        files.insert(f, pf);
        assert_eq!(crate::derive::expand_derives(&mut files, &mut h), 1);
        let owned: Vec<(FileId, String, ParsedFile)> =
            files.into_iter().map(|(id, p)| (id, "t/p".to_string(), p)).collect();
        let prog = check_files(&sources, &mut h, "t/p", &owned, false, vec![], vec![]);

        let mut int_expr: Option<&Expr> = None;
        let mut str_expr: Option<&Expr> = None;
        for (_, _, p) in &owned {
            for it in &p.items {
                let ItemKind::Impl { items, .. } = &it.kind else { continue };
                for m in items {
                    let ItemKind::Fn { sig, body, .. } = &m.kind else { continue };
                    let Body::Block(b) = body else { continue };
                    let StmtKind::Return { value: Some(e) } = &b.stmts[0].kind else { continue };
                    if sig.name == "__hasfield_field_count" {
                        int_expr = Some(e);
                    } else if sig.name == "__hasfield_field_name" {
                        let ExprKind::Match { arms, .. } = &e.kind else { panic!("the name table is a match") };
                        let ArmBody::Expr(inner) = &arms[0].body else { panic!("arm expression") };
                        str_expr = Some(inner);
                    }
                }
            }
        }
        let int_e = int_expr.expect("the generated field count must reach stage [4]");
        let str_e = str_expr.expect("the generated name table must reach stage [4]");
        match &int_e.kind {
            ExprKind::Lit(Lit::Int(i)) => assert_eq!(i.value, Some(2), "two fields"),
            other => panic!("a derived literal must use the parser's shape, got {other:?}"),
        }
        assert!(matches!(&str_e.kind, ExprKind::Lit(Lit::Str(s)) if s == "a"));
        assert_ne!(int_e.span, str_e.span);
        assert_eq!(int_e.span.file, host_span.file);
        assert_eq!(int_e.span.start, host_span.start);
        assert_eq!(int_e.span.end, host_span.end);
        assert_eq!(str_e.span.file, host_span.file);
        assert_eq!(str_e.span.start, host_span.start);
        assert_eq!(str_e.span.end, host_span.end);
        assert_ne!(int_e.span.generation, 0);
        assert_ne!(str_e.span.generation, 0);
        assert_eq!(sources.line_col(int_e.span), sources.line_col(host_span));
        assert_eq!(sources.line_col(str_e.span), sources.line_col(host_span));
        assert!(matches!(prog.ty(int_e.span), Some(Ty::IntLit)));
        assert!(matches!(prog.ty(str_e.span), Some(Ty::Str)));
    }

    /// §2.8: the literal suffix set is closed. An unknown suffix must never be silently accepted;
    /// the lexer stops at the first character that is not a known suffix, so the rejection surfaces
    /// as `E-0053` at the stray token (`sema`'s `E-0043` arm covers suffixes the lexer does accept).
    #[test]
    fn unknown_literal_suffix_is_rejected() {
        assert!(got("fn f() { let x = 1u99; }", "E-0053"));
        assert!(got("fn f() { let x = 1xyz; }", "E-0053"));
        clean("fn f() { let x = 1u32; }");
    }

    /// §2.8: a suffixed literal that does not fit is an error — no wraparound, no saturation.
    #[test]
    fn suffixed_literal_overflow_is_e0043() {
        assert!(got("fn f() { let x = 300u8; }", "E-0043"));
        clean("fn f() { let x = 255u8; }");
    }

    /// §2.8: `-128i8` is the documented exception — the magnitude fits only after negation.
    #[test]
    fn signed_suffix_accepts_the_negated_extreme() {
        clean("fn f() { let x = -128i8; }");
        assert!(got("fn f() { let x = 129i8; }", "E-0043"));
    }

    /// §2.8: decimal without a suffix stops at `i64`.
    #[test]
    fn decimal_literal_beyond_i64_is_e0042() {
        assert!(got("fn f() { let x = 12345678901234567890123; }", "E-0042"));
        clean("fn f() { let x = 1234567890123u64; }");
    }

    /// §2.8: non-decimal without a suffix escalates `i32` → `u32` → `i64` → `E-0042`.
    #[test]
    fn unsuffixed_hex_literal_escalates_by_width() {
        clean("fn f() { let a: i32 = 0x7F; }");
        clean("fn f() { let b: u32 = 0xFFFFFFFF; }");
        assert!(got("fn f() { let b: i32 = 0xFFFFFFFF; }", "E-0110"), "0xFFFFFFFF is not an i32");
        clean("fn f() { let c: i64 = 0xFFFFFFFFFF; }");
        assert!(got("fn f() { let d = 0xFFFFFFFFFFFFFFFFF; }", "E-0042"));
    }

    /// §2.8 + D-25 (BACKLOG **F10**/**F51**): an explicit enum discriminant that does not fit is
    /// `E-0042`, never a wrap. The two widths broke in different layers: `2^64` *did* reach stage
    /// [4] and `v.disc … as u64` folded it back to `0`, while `2^128` never arrived at all because
    /// the parser stored only the value — and `None` already meant "no `= …` written".
    /// `2^32` stays a clean stage-[4] collect on purpose: the `uint32_t` tag width is stage [7]'s
    /// rule, locked by `hir::tests::a_discriminant_wider_than_the_tag_is_e0042`.
    #[test]
    fn over_wide_enum_discriminants_are_e0042_and_never_a_wrap() {
        let wide = "enum Wide { A = 340282366920938463463374607431768211456, B, C }";
        assert_eq!(errors(wide), vec!["E-0042"], "只该报 A 那一条，B/C 的续号不得级联：{:?}", codes(wide));
        let title = diags(wide).into_iter().find(|(c, _)| c == "E-0042").map(|(_, t)| t).expect("E-0042");
        assert!(title.contains("340282366920938463463374607431768211456"), "诊断要带上写下的数字本身：{title}");

        let wrap = "enum Fits { A = 18446744073709551616, B }";
        assert_eq!(errors(wrap), vec!["E-0042"], "2^64 从前在收集时就 as u64 回绕成 0，且全程 0 诊断");

        clean("enum E { A = 3, B, C = 10 }");
        clean("enum Tag { A = 4294967296, B }");
        // `u64::MAX` is collectible at stage [4] but used to overflow the `disc + 1` continuation in
        // debug builds; stage [7] is the one that rejects it as a `uint32_t` tag.
        clean("enum Max { A = 18446744073709551615, B }");
    }

    // ------------------------------------------------------------- §2.12 / §4.13 F56 initializers and contexts

    #[test]
    fn const_and_static_initializers_are_type_checked_after_declarations() {
        assert_eq!(errors("const K: u8 = 1i32;"), ["E-0110"]);
        assert_eq!(errors("static mut K: u8 = 1i32;"), ["E-0110"]);
        assert_eq!(errors("const K: bool = 1;"), ["E-0110"]);
        clean("const K: u8 = 1;\nstatic mut S: u8 = K;");
        clean("const A: u8 = B;\nconst B: u8 = 1;");
        clean("static mut A: u8 = B;\nstatic mut B: u8 = 1;");
        assert_eq!(errors("const A: u8 = B;\nconst B: i32 = 1;"), ["E-0110"]);
    }

    #[test]
    fn constructor_arguments_receive_the_expected_payload_type() {
        assert_eq!(errors("fn f() -> Option<u8> { Some(300) }"), ["E-0042"]);
        assert_eq!(errors("fn f() -> Result<u8, u16> { Ok(300) }"), ["E-0042"]);
        assert_eq!(errors("fn f() -> Result<u16, u8> { Err(300) }"), ["E-0042"]);
        assert_eq!(errors("fn f() -> Option<Option<u8>> { Some(Some(300)) }"), ["E-0042"]);
        assert_eq!(errors("fn f() -> Option<u8> { Some(300u8) }"), ["E-0043"]);
        assert_eq!(errors("fn f() -> Option<u8> { Some(1i32) }"), ["E-0110"]);
        clean("fn f() -> Option<u8> { Some(255) }\nfn g() -> Result<u8, u16> { Ok(1) }");
    }

    #[test]
    fn integer_match_patterns_are_checked_against_the_scrutinee() {
        assert_eq!(errors("fn f(x: u8) -> u8 { match (x) { 300 => 0, _ => 1 } }"), ["E-0042"]);
        assert_eq!(errors("fn f(x: Option<u8>) -> u8 { match (x) { Some(300) => 0, None => 1 } }"), ["E-0042"]);
        assert_eq!(errors("fn f(x: u8) -> u8 { match (x) { 1u16 => 0, _ => 1 } }"), ["E-0110"]);
        clean("fn f(x: u8) -> u8 { match (x) { 0 => 0, _ => 1 } }");
        clean("fn f(x: Option<u8>) -> u8 { match (x) { Some(255) => 0, None => 1 } }");
    }

    #[test]
    fn negated_i64_min_uses_the_context_widening_exception() {
        clean("fn f() -> i64 { -9223372036854775808 }");
        clean("fn f() -> i64 { return -9223372036854775808; }");
        clean("fn f() -> i64 { -9223372036854775808i64 }");
        clean("const K: i64 = -9223372036854775808;\nstatic mut S: i64 = -9223372036854775808i64;");
        clean("fn f() -> Option<i64> { Some(-9223372036854775808) }");
        assert_eq!(errors("fn f() -> i32 { -9223372036854775808 }"), ["E-0042"]);
        assert_eq!(errors("fn f() -> i64 { 9223372036854775808 }"), ["E-0042"]);
        assert_eq!(errors("fn f() -> i64 { 9223372036854775808i64 }"), ["E-0043"]);
        assert_eq!(errors("fn f() { let x = 128i8; }"), ["E-0043"]);
    }

    // ------------------------------------------------------------- §4.5 / §2.12 array lengths

    /// Stage [4] over a one-file module, keeping the `Program`: the array-length pairs below need the
    /// *resolved* field type, which `diags` throws away.
    fn program(src: &str) -> Program {
        let mut sources = Sources::default();
        let f = sources.add("p/mod.infy".to_string(), format!("package p\n\n{src}\n"));
        let mut h = Handler::default();
        let lexed = lexer::lex_file(&sources, f, &mut h);
        let pf = parser::parse(&sources, f, &lexed, &mut h);
        let owned: Vec<(FileId, String, ParsedFile)> = vec![(f, "t/p".to_string(), pf)];
        check_files(&sources, &mut h, "t/p", &owned, false, vec![], vec![])
    }

    /// The first field's resolved type, as stage [4] left it.
    fn field_ty(src: &str) -> String {
        program(src).structs[0].fields[0].1.text().to_string()
    }

    /// §4.5 + §2.12: `N` in `[T; N]` is a compile-time constant, so a `const` read must produce the
    /// real element count. This was BACKLOG F11's silent half: `unwrap_or(0)` made `[u32; N]` a
    /// zero-length array and the layout engine sized the record from it.
    /// F74 (§5.4): duplicate `const` in one package is rejected at stage [4] and never enters
    /// const-eval / downstream; the first declaration owns both bare-name and path lookup, and a
    /// same-named const in another package is never borrowed to fill the gap.
    #[test]
    fn duplicate_const_in_one_package_is_rejected_before_const_eval() {
        let dup = "const K: u32 = 1;\nconst K: u32 = 2;\nfn f() -> u32 { K }";
        let d = errors(dup);
        assert_eq!(d, vec!["E-0053".to_string()], "dup must be exactly one E-0053: {d:?}");
        let p = checked(dup);
        assert_eq!(p.consts.len(), 1, "the rejected duplicate must not be registered");
        assert_eq!(p.consts[0].span.start, 11, "the first declaration stays (offset of `const K` after package header)");
        assert_eq!(p.consts[0].ty.text(), "u32");
        assert_eq!(p.consts[0].value, Some(ConstValue::UInt(1)));
        // `p::K` and bare `K` still agree on the first const: no second index for paths to grab.
        match p.by_path.get(&("t/p".to_string(), "K".to_string())) {
            Some(ResolvedItem::Const(idx)) => assert_eq!(*idx, 0),
            other => panic!("by_path must point at the first const, got {other:?}"),
        }
        // Valid distinct consts are untouched.
        clean("const A: u32 = 1;\nconst B: u32 = 2;\nfn f() -> u32 { A + B }");
        // Cross-package same-name const: package `b`'s duplicate is rejected, and `f` must not
        // borrow `a::N` (a different package's const) to resolve `N`.
        let d = multi_diags(&[
            ("a", "pub const N: u32 = 4;"),
            ("b", "const N: u32 = 2;\nconst N: u32 = 3;\nfn f() -> u32 { N }"),
        ]);
        assert!(d.iter().filter(|(c, _)| c == "E-0053").count() == 1, "{d:?}");
        assert!(d.iter().all(|(c, _)| !c.starts_with('E') || c == "E-0053"), "no cross-package borrow error: {d:?}");
    }

    #[test]
    fn a_const_read_is_the_array_length() {
        clean("const N: u32 = 4;\nstruct S { pub a: [u32; N] }");
        assert_eq!(field_ty("const N: u32 = 4;\nstruct S { pub a: [u32; N] }"), "[u32; 4]");
        assert_eq!(field_ty("struct S { pub a: [u32; 2 + 3] }"), "[u32; 5]");
        assert_eq!(field_ty("struct S { pub a: [u32; 0] }"), "[u32; 0]", "a written `0` is a real length");
        clean("struct S { pub a: [u32; N] }\nconst N: u32 = 4;");
        assert_eq!(field_ty("struct S { pub a: [u32; N] }\nconst N: u32 = 4;"), "[u32; 4]");
        clean("struct S { pub a: [u32; B] }\nconst A: u32 = 4;\nconst B: u32 = A + 2;");
        assert_eq!(field_ty("struct S { pub a: [u32; B] }\nconst A: u32 = 4;\nconst B: u32 = A + 2;"), "[u32; 6]");
    }

    /// §4.5: a length that is not in §2.12's closed set must be said out loud, once, and must not
    /// leave an `[T; 0]` behind for stage [7].
    #[test]
    fn an_unevaluable_array_length_is_e0131() {
        assert_eq!(errors("struct S { pub a: [u32; NOPE] }"), vec!["E-0131".to_string()], "the field type is parsed once, so one report is the assertion");
        assert_eq!(field_ty("struct S { pub a: [u32; NOPE] }"), "<invalid>");
        assert_eq!(errors("struct S { pub a: [u32; 1 / 0] }"), vec!["E-0062".to_string()], "the field type is parsed once, so the root cause is reported once");
        assert_eq!(errors("const N: u32 = 1 / 0;"), vec!["E-0062".to_string()]);
        assert_eq!(errors("const A: u32 = B;\nconst B: u32 = A;"), vec!["E-0060".to_string(), "E-0060".to_string()]);
        assert_eq!(errors("const A: u32 = p::B;\nconst B: u32 = p::A;"), vec!["E-0060".to_string(), "E-0060".to_string()]);
        assert_eq!(errors("fn f() { let a: [u32; NOPE]; }"), vec!["E-0131".to_string()]);
        assert_eq!(diags("fn f() { let a: [u32; NOPE]; }")[0].1, "数组长度无法编译期求值", "the binding fallback names neither annotation nor initializer — that is not this shape");
    }

    #[test]
    fn declaration_signatures_reuse_their_resolved_array_types() {
        assert_eq!(errors("fn f(a: [u32; NOPE]) {}"), vec!["E-0131"]);
        assert_eq!(errors("struct S {}\nimpl S { fn f(&self, a: [u32; NOPE]) {} }"), vec!["E-0131"]);
        assert_eq!(errors("fn f(a: [u32; 1 / 0]) {}"), vec!["E-0062"]);
        assert_eq!(errors("struct S {}\nimpl S { fn f(&self, a: [u32; 1 / 0]) {} }"), vec!["E-0062"]);
        assert_eq!(errors("impl [u32; NOPE] {}"), vec!["E-0131"]);
        assert_eq!(errors("impl [u32; 1 / 0] {}"), vec!["E-0062"]);
    }

    #[test]
    fn impl_events_are_registered_before_their_bodies_are_checked() {
        clean("struct S {}\nimpl S { event E() {} }");
    }

    #[test]
    fn const_eval_does_not_borrow_a_same_named_const_from_another_package() {
        let d = multi_diags(&[("a", "const N: u32 = 4;"), ("b", "struct S { pub a: [u32; N] }")]);
        assert_eq!(d.iter().map(|(c, _)| c.as_str()).collect::<Vec<_>>(), vec!["E-0131"], "{d:?}");
        let d = multi_diags(&[
            ("a", "const N: u8 = 1;"),
            ("c", "pub const N: u32 = 4;"),
            ("b", "const N: u32 = 7; fn f() -> u32 { N } fn g() -> u32 { c::N }"),
        ]);
        assert!(d.iter().all(|(c, _)| !c.starts_with('E')), "{d:?}");
        let d = multi_diags(&[("a", "const N: u32 = 4; struct A { pub a: [u32; N] }"), ("b", "const N: u32 = 7; struct B { pub a: [u32; N] }")]);
        assert!(d.iter().all(|(c, _)| !c.starts_with('E')), "{d:?}");
        clean("const B: u32 = 4;\nstruct S { pub a: [u32; p::B] }");
        let d = multi_diags(&[
            ("a/b", "const N: u32 = 4;"),
            ("c", "struct S { pub a: [u32; a::b::N], pub b: [u32; t::a::b::N] }"),
        ]);
        assert!(d.iter().all(|(c, _)| !c.starts_with('E')), "{d:?}");
    }

    #[test]
    fn declaration_dyn_fields_are_validated_after_all_traits_are_registered() {
        assert_eq!(errors("struct S { pub x: dyn Nope }"), vec!["E-0131"]);
        assert_eq!(field_ty("struct S { pub x: dyn Nope }"), "<invalid>");
        assert_eq!(errors("trait Generic { fn make<T>(&self) -> u32; }\nstruct S { pub x: dyn Generic }"), vec!["E-0167"]);
        assert_eq!(field_ty("trait Generic { fn make<T>(&self) -> u32; }\nstruct S { pub x: dyn Generic }"), "<invalid>");
        clean("trait Shape { fn area(&self) -> f32; }\nstruct S { pub x: dyn Shape }");
    }

    /// F73 (§4.14): a `type` alias or `static` is a declared type just like a struct field.
    /// Before the fix both were registered with the collecting-time raw `Ty::Dyn(name)` and never
    /// revisited, so `dyn Nope` / `dyn Generic` produced no diagnostic and downstream layout saw
    /// an unpruned dyn. The positive half pins the legal `dyn Trait` after traits exist.
    /// F70 (§11.2): stage [4] is the only place a lock resource can enter a build, so only calls
    /// that survived the §10 checks contribute. A `BTreeSet` supplies bytewise order and dedup
    /// without depending on traversal order; a non-literal argument contributes nothing and is
    /// later refused explicitly by stage [8] (never silently omitted).
    #[test]
    fn std_chain_lock_literals_are_collected_sorted_and_deduplicated() {
        let p = checked(
            "fn f() { let a = std.chain.lock(\"zeta\"); let b = std.chain.lock(\"alpha\"); \
             let c = std.chain.lock(\"alpha\"); let d = std.chain.lock(\"beta\"); }",
        );
        assert_eq!(
            p.resource_keys.iter().cloned().collect::<Vec<_>>(),
            vec!["alpha".to_string(), "beta".to_string(), "zeta".to_string()]
        );
        let dynamic = checked("fn g() { let k = \"dynamic\"; let h = std.chain.lock(k); }");
        assert!(dynamic.resource_keys.is_empty(), "a bound method name is not a literal key: {:?}", dynamic.resource_keys);
        // Nothing else named `lock` (or a different std member) is a resource declaration.
        let unrelated = checked("fn h() { let a = std.chain.id(); let b = std.fs.exists(\"db\"); }");
        assert!(unrelated.resource_keys.is_empty(), "{:?}", unrelated.resource_keys);
    }

    #[test]
    fn type_alias_and_static_dyn_types_are_validated_after_trait_registration() {
        // TypeAlias — unknown trait and non-object-safe trait both rejected, alias pruned.
        assert_eq!(errors("type A = dyn Nope;"), vec!["E-0131"]);
        assert_eq!(checked("type A = dyn Nope;").aliases.get("A").map(|t| t.text().to_string()).as_deref(), Some("<invalid>"));
        assert_eq!(errors("trait Generic { fn make<T>(&self) -> u32; }\ntype A = dyn Generic;"), vec!["E-0167"]);
        assert_eq!(checked("trait Generic { fn make<T>(&self) -> u32; }\ntype A = dyn Generic;").aliases.get("A").map(|t| t.text().to_string()).as_deref(), Some("<invalid>"));
        // Nested inside a combinator is visited too (the AST walk descends into type arguments).
        assert_eq!(errors("type A = Option<dyn Nope>;"), vec!["E-0131"]);
        assert_eq!(errors("trait Generic { fn make<T>(&self) -> u32; }\ntype A = Option<dyn Generic>;"), vec!["E-0167"]);
        // Static — same two rejects; valid form keeps `dyn Shape`.
        let bad_static = errors("static S: dyn Nope;");
        assert!(bad_static.contains(&"E-0131".to_string()), "{bad_static:?}");
        let bad_obj = errors("trait Generic { fn make<T>(&self) -> u32; }\nstatic S: dyn Generic;");
        assert!(bad_obj.contains(&"E-0167".to_string()), "{bad_obj:?}");
        let p_bad = checked("static S: dyn Nope;");
        assert_eq!(p_bad.statics[0].ty.text(), "<invalid>");
        let p_obj = checked("trait Generic { fn make<T>(&self) -> u32; }\nstatic S: dyn Generic;");
        assert_eq!(p_obj.statics[0].ty.text(), "<invalid>");
        // Positive: a legal trait declared after the alias/static (declaration order is not
        // restrictive, §5.4) must stay `dyn Shape`, not be pruned to invalid.
        clean("type A = dyn Shape;\nstatic S: dyn Shape;\ntrait Shape { fn area(&self) -> f32; }");
        let ok = checked("type A = dyn Shape;\nstatic S: dyn Shape;\ntrait Shape { fn area(&self) -> f32; }");
        assert_eq!(ok.aliases.get("A").map(|t| t.text().to_string()).as_deref(), Some("dyn Shape"));
        assert_eq!(ok.statics[0].ty.text(), "dyn Shape");
    }

    /// The F10 family in the length slot: a value wider than a length was folded to its low half
    /// (`2^64` became `0`) and a literal wider than `u128` became "no value" — both silently.
    #[test]
    fn an_over_wide_array_length_does_not_wrap() {
        assert_eq!(errors("struct S { pub a: [u32; 18446744073709551616] }"), vec!["E-0131".to_string()], "u64::MAX+1 used to wrap to 0");
        assert_eq!(field_ty("struct S { pub a: [u32; 18446744073709551616] }"), "<invalid>");
        assert_eq!(errors("struct S { pub a: [u32; 340282366920938463463374607431768211457] }"), vec!["E-0131".to_string()], "wider than u128 has no value to wrap");
        assert_eq!(errors("struct S { pub a: [u32; -1] }"), vec!["E-0131".to_string()]);
    }

    /// §3.11: the repeat expression keeps its own code (`E-0060`), but a length whose evaluation
    /// already failed loudly must not be reported a second time — and must not keep an `[T; 0]`.
    #[test]
    fn a_repeat_expression_length_reports_once() {
        assert_eq!(errors("fn f() { let v = [0u32; NOPE]; }"), vec!["E-0060".to_string()]);
        assert_eq!(errors("fn f() { let v = [0u32; 1 / 0]; }"), vec!["E-0062".to_string()], "the division by zero is the reason, so `E-0060` is noise");
        clean("fn f() { let v = [0u32; 4]; }");
    }

    /// §4.1: the "neither annotation nor initializer" report is still there for the shape its own
    /// note names, and is no longer added under an annotation that already reported.
    #[test]
    fn an_untyped_binding_without_initializer_is_still_e0131() {
        assert_eq!(errors("fn f() { let x; }"), vec!["E-0131".to_string()]);
        assert_eq!(diags("fn f() { let x; }")[0].1, "绑定类型无法确定");
    }

    // ------------------------------------------------------------- §4.2 no implicit conversion

    /// §4.2 UB-001: integer widths never mix silently.
    #[test]
    fn mixed_integer_width_is_e0110() {
        assert!(got("fn f(a: u32, b: u8) -> u32 { a + b }", "E-0110"));
        clean("fn f(a: u32, b: u32) -> u32 { a + b }");
    }

    /// §4.2 UB-002: float/integer mixing has its own code.
    #[test]
    fn float_and_integer_mixing_is_e0111() {
        assert!(got("fn f(a: f64, b: i64) -> f64 { a + b }", "E-0111"));
    }

    /// §4.3 / P5: no implicit truthiness — a numeric `if` condition is `E-0110`.
    #[test]
    fn if_condition_must_be_bool() {
        assert!(got("fn f(x: u32) { if (x) { spawn(); } }", "E-0110"));
        clean(&format!("{FNS}fn f(x: u32) {{ if (x > 0) {{ spawn(); }} }}"));
    }

    /// §4.3: `let` is an immutable binding; assigning to it is `E-0120`.
    #[test]
    fn assigning_to_let_binding_is_e0120() {
        assert!(got("fn f() { let x: u32 = 1; x = 2; }", "E-0120"));
        clean("fn f() { var x: u32 = 1; x = 2; }");
    }

    /// §4.2: `type_compatible` is the single gate for assignment/argument/return. Locked directly
    /// so a change to any arm cannot slip through unnoticed via the front end.
    #[test]
    fn type_compatible_locks_the_closed_rules() {
        assert!(!type_compatible(&Ty::Prim(Prim::U32), &Ty::Prim(Prim::U8)), "UB-001");
        assert!(!type_compatible(&Ty::Prim(Prim::F64), &Ty::Prim(Prim::I64)), "UB-002");
        assert!(type_compatible(&Ty::Prim(Prim::U32), &Ty::IntLit), "§2.6: literal adapts");
        assert!(!type_compatible(&Ty::Bool, &Ty::IntLit), "a literal is not a bool");
        assert!(type_compatible(&Ty::Str, &Ty::String), "§2.10");
        assert!(type_compatible(&Ty::Option { inner: Box::new(Ty::Prim(Prim::U32)) }, &Ty::Option { inner: Box::new(Ty::IntLit) }), "§4.1 parameter by parameter");
        assert!(!type_compatible(&Ty::Option { inner: Box::new(Ty::Prim(Prim::U32)) }, &Ty::Option { inner: Box::new(Ty::Prim(Prim::U64)) }), "§4.1 must not widen the parameter");
    }

    #[test]
    fn dyn_upcast_accepts_a_concrete_impl_and_keeps_the_declared_type() {
        let src = "trait Shape { fn area(&self) -> f32; }\nstruct Sq { side: f32 }\nimpl Shape for Sq { fn area(&self) -> f32 { 1.0f32 } }\nfn f() { let s: dyn Shape = Sq { side: 1.0f32 }; let t: dyn Shape = s; }";
        clean(src);
        let d = diags(&format!("{src}\nfn g() {{ let s: dyn Shape = Sq {{ side: 1.0f32 }}; let n: u32 = s; }}"));
        let title = d.iter().find(|(c, _)| c == "E-0110").map(|(_, t)| t.as_str()).unwrap_or_default();
        assert!(title.contains("实际 dyn Shape"), "{d:?}");
    }

    #[test]
    fn dyn_upcast_requires_a_matching_impl_not_a_shared_name() {
        let no_impl = "trait Shape { fn area(&self) -> f32; }\nstruct Sq { side: f32 }\nfn f() { let s: dyn Shape = Sq { side: 1.0f32 }; }";
        assert_eq!(errors(no_impl), vec!["E-0110"]);
        let same_name = "struct Shape { side: f32 }\nfn f() { let s: dyn Shape = Shape { side: 1.0f32 }; }";
        assert_eq!(errors(same_name), vec!["E-0131"]);
    }

    #[test]
    fn dyn_upcast_reaches_assignment_arguments_returns_and_fields() {
        let src = "trait Shape { fn area(&self) -> f32; }\nstruct Sq { side: f32 }\nimpl Shape for Sq { fn area(&self) -> f32 { 1.0f32 } }\nstruct Holder { shape: dyn Shape }\nfn take(x: dyn Shape) { }\nfn make() -> dyn Shape { Sq { side: 1.0f32 } }\nfn f() { var s: dyn Shape = Sq { side: 1.0f32 }; s = Sq { side: 2.0f32 }; take(Sq { side: 3.0f32 }); let h = Holder { shape: Sq { side: 4.0f32 } }; let _ = make; }";
        let d = diags(&src);
        assert!(d.iter().all(|(c, _)| !c.starts_with('E')), "{d:?}");
    }

    #[test]
    fn dyn_upcast_still_rejects_an_object_unsafe_trait() {
        let src = "trait Generic { fn make<T>(&self) -> u32; }\nstruct S { }\nimpl Generic for S { fn make<T>(&self) -> u32 { 0 } }\nfn f() { let s: dyn Generic = S { }; }";
        assert!(got(src, "E-0167"), "{:?}", diags(src));
    }

    #[test]
    fn dyn_object_safety_rejects_non_dispatchable_methods() {
        let mut missed = Vec::new();
        for method in [
            "fn by_value(self) -> u32",
            "fn same(x: Self) -> u32",
            "fn make() -> Self",
            "fn create() -> u32",
        ] {
            let impl_method = method.replace("Self", "S");
            let body = if method.contains("-> Self") { "S { }" } else { "0" };
            let src = format!("trait T {{ {method}; }}\nstruct S {{ }}\nimpl T for S {{ {impl_method} {{ {body} }} }}\nfn f() {{ let s: dyn T = S {{ }}; }}");
            if errors(&src) != vec!["E-0167"] {
                missed.push((method, diags(&src)));
            }
        }
        assert!(missed.is_empty(), "non-dispatchable methods accepted: {missed:?}");
    }

    #[test]
    fn dyn_object_safety_accepts_reference_receivers_and_sized_exemption() {
        clean("trait T { fn a(&self) -> u32; fn b(&mut self) -> u32; fn make() -> Self where Self: Sized; }\nstruct S { }\nimpl T for S { fn a(&self) -> u32 { 0 } fn b(&mut self) -> u32 { 0 } fn make() -> S { S { } } }\nfn f() { let s: dyn T = S { }; }");
    }

    #[test]
    fn a_failed_dyn_binding_prints_the_dyn_qualifier() {
        let d = diags("trait Shape { fn area(&self) -> f32; }\nstruct Sq { side: f32 }\nfn f() { let s: dyn Shape = Sq { side: 1.0f32 }; }");
        let title = d.iter().find(|(c, _)| c == "E-0110").map(|(_, t)| t.as_str()).unwrap_or_default();
        assert!(title.contains("声明 dyn Shape，实际 Sq"), "{title}");
    }

    /// §4.14: all receiver forms must refer to the impl's concrete type inside the body.
    #[test]
    fn impl_receivers_resolve_fields_in_checked_bodies() {
        let src = "struct Pt { pub x: u32 }\nimpl Pt {\nfn get(&self) -> u32 { self.x }\nfn set(&mut self) { self.x = 2u32; }\nfn take(self) -> u32 { self.x }\nfn take_mut(mut self) -> u32 { self.x }\n}";
        assert_eq!(errors(src), Vec::<String>::new(), "{:?}", diags(src));
    }

    /// §4.14: a trait method has the same concrete `Self` as an inherent method.
    #[test]
    fn trait_impl_receiver_fields_resolve_in_checked_bodies() {
        clean("trait Shape { fn area(&self) -> f32; }\nstruct Sq { side: f32 }\nimpl Shape for Sq { fn area(&self) -> f32 { self.side * self.side } }");
    }

    /// §4.1/§4.2: body checking must use the same `Self` substitution as signature registration.
    #[test]
    fn impl_body_substitutes_self_in_parameters_and_return_types() {
        clean("struct Pt { pub x: u32 }\nimpl Pt { fn wrap(&self, other: Option<Self>) -> Option<Self> { Some(self) } }");
        let bad = "struct Pt { pub x: u32 }\nimpl Pt { fn wrap(&self, other: Option<Self>) -> Option<u32> { Some(self) } }";
        assert_eq!(errors(bad), vec!["E-0110"], "{:?}", diags(bad));
    }

    /// §4.14: fixing the receiver must not suppress genuine field/name errors.
    #[test]
    fn impl_receiver_repairs_do_not_hide_invalid_fields_or_free_self() {
        let bad = "struct Pt { pub x: u32 }\nimpl Pt { fn bad(&self) -> u32 { self.missing } }";
        let d = diags(bad);
        assert_eq!(errors(bad), vec!["E-0110"], "{d:?}");
        let title = d.iter().find(|(c, _)| c == "E-0110").map(|(_, t)| t.as_str()).unwrap_or_default();
        assert!(title.contains("无字段 `missing`"), "{d:?}");
        assert!(!title.contains("env"), "{d:?}");
        assert_eq!(errors("fn bad() -> u32 { self.x }"), vec!["E-0101"]);
    }

    // ------------------------------------------------------------- §8.2 goto / start

    /// §8.2: a named anchor must exist in the same chain — otherwise `E-0301`. The legal half is
    /// the §14 tour shape, so this is the clause-level lock behind "tour checks clean".
    #[test]
    fn goto_missing_named_anchor_is_e0301() {
        let bad = format!("{FNS}chain P {{ label begin: spawn(); harvest(); gate(); {{ if (all_green()) {{ goto(\"nope\"); }} goto(+1); }} retry(); {{ goto(\"begin\"); }} label done: finalize(); }}");
        assert!(got(&bad, "E-0301"), "{:?}", codes(&bad));
        let good = bad.replace("goto(\"nope\")", "goto(\"done\")");
        clean(&good);
    }

    /// §8.2: an absolute index outside the node table is `E-0301`, and §8.4 rule 6 adds `N-0800`.
    #[test]
    fn goto_absolute_index_out_of_range_is_e0301_with_notice() {
        let c = codes(&format!("{FNS}chain P {{ spawn(); harvest(); {{ goto(7); }} }}"));
        assert!(c.contains(&"E-0301".to_string()), "{c:?}");
        assert!(c.contains(&"N-0800".to_string()), "{c:?}");
        assert!(!codes(&format!("{FNS}chain P {{ spawn(); harvest(); {{ goto(1); }} }}")).contains(&"E-0301".to_string()));
    }

    /// §8.2: `goto(+N)` / `goto(-N)` is relative to the *current* node and decided at compile time.
    #[test]
    fn goto_relative_offset_out_of_range_is_e0301() {
        assert!(got(&format!("{FNS}chain P {{ spawn(); harvest(); {{ goto(+5); }} }}"), "E-0301"), "forward past the last node");
        assert!(got(&format!("{FNS}chain P {{ spawn(); {{ goto(-1); }} }}"), "E-0301"), "backward past node 0");
        clean(&format!("{FNS}chain P {{ spawn(); harvest(); {{ goto(+1); }} finalize(); }}"));
    }

    /// §8.4: only top-level `expr_stmt`s open a node — `label`/`let`/assignment are the preamble of
    /// the node that follows, so they must not shift the numbering `goto(+N)` is measured against.
    #[test]
    fn node_numbering_ignores_preamble_statements() {
        clean(&format!("{FNS}chain P {{ label top: spawn(); let k: u32 = 1; harvest(); {{ goto(+1); }} finalize(); }}"));
        assert!(got(&format!("{FNS}chain P {{ label top: spawn(); let k: u32 = 1; harvest(); {{ goto(+2); }} finalize(); }}"), "E-0301"), "node count moved by preamble statements");
    }

    /// §8.2: `start(chain = C)` must name an existing chain (`E-0800`), and `node = "a"` must name
    /// an anchor inside it (`E-0801`). `chain` is a reserved word (§2.4), so the parameter name in
    /// `start(chain = …)` must be read as a word, not an `ident` — the same trap as D-13/D-14.
    #[test]
    fn start_names_a_chain_and_an_anchor_or_fails() {
        assert!(got(&format!("{FNS}chain P {{ spawn(); {{ start(chain = Nope); }} }}"), "E-0800"));
        assert!(got(&format!("{FNS}chain P {{ spawn(); {{ start(chain = Q, node = \"missing\"); }} }} chain Q {{ label here: harvest(); }}"), "E-0801"));
        clean(&format!("{FNS}chain P {{ spawn(); {{ start(chain = Q, node = \"here\"); }} }} chain Q {{ label here: harvest(); }}"));
    }

    // ------------------------------------------------------------- §4.6 env

    /// §4.6 / UB-024: the `env` accessor set is closed and read-only. `env` is a namespace, not a
    /// binding, so reading a real accessor must not report `E-0101`; an unknown accessor is
    /// `E-0110`; writing one is `E-0140`.
    #[test]
    fn env_accessors_are_closed_and_read_only() {
        clean("fn f() { let y: u32 = env.iter; }");
        clean("fn f() { let s: str = env.platform; }");
        assert!(got("fn f() { let y = env.nope; }", "E-0110"), "§4.6 unknown accessor");
        assert!(!got("fn f() { let y = env.iter; }", "E-0101"), "env must not resolve as an identifier");
        assert!(got("fn f() { env.iter = 1; }", "E-0140"), "§4.6 writing env must be E-0140");
    }

    // ------------------------------------------------- §2.8/§4.13 literal ranges (BACKLOG F13)

    /// §4.13 rule 2: an unsuffixed integer literal has no type of its own, so unary minus over one
    /// is still an unsuffixed literal and the context supplies the type. Stage [4] used to reject
    /// every one of these shapes with `E-0110 · 一元负号作用于非数值类型` (docs/BACKLOG.md F13), so
    /// `fn g() -> i32 { -128 }` could not be written at all.
    #[test]
    fn a_negative_unsuffixed_literal_takes_the_context_type() {
        clean("fn g() -> i32 { -128 }");
        clean("fn g() -> i64 { -4294967296 }");
        clean("fn g() -> i32 { -0x10 }");
        clean("fn m() { let x: i8 = -128; }");
        clean("fn m() { let x = -1; }");
        clean("fn take(x: i32) { } fn m() { take(-128); }");
        // A `return -128;` form would belong here too, but stage [4] reports E-0053 on any body that
        // ends in `return v;` without a tail expression — docs/BACKLOG.md F55, not this rule.
    }

    /// The other half of the pair: the negated value must be representable in the context type —
    /// that is §2.8's own wording for `-128i8` ("加宽后可精确表示且整体落在目标类型范围"), applied to
    /// the type §4.13 chose instead of the suffix. `E-0042` is the code whose title says
    /// 字面量超出可表示范围; see docs/spec-deviations.md D-55 for why not `E-0043`/`E-0111`.
    #[test]
    fn a_negative_literal_outside_the_context_range_is_e0042() {
        assert!(got("fn g() -> u32 { -1 }", "E-0042"), "a negative value has no unsigned target");
        assert!(got("fn g() -> i8 { -129 }", "E-0042"));
        assert!(got("fn m() { let x: u8 = -1; }", "E-0042"));
        assert!(got("fn m() { let x = -3000000000; }", "E-0042"), "§4.13 default i32 is a context too");
        assert!(got("const K: u8 = -1;", "E-0042"), "a const initializer ships its value to the artifact");
        assert!(got("static mut S: u8 = -1;", "E-0042"));
    }

    /// §2.8's range rule is one rule, not a negative-literal rule: a positive literal that no
    /// context can represent is the same `E-0042`, at every context that names a type (the guard is
    /// not half-applied). Before F13 all of these were `check ok` and stage [8] refused four of them.
    #[test]
    fn an_integer_literal_outside_its_context_range_is_e0042_at_every_context() {
        assert!(got("fn g() -> u8 { 300 }", "E-0042"), "tail expression");
        assert!(got("fn g() -> u8 { return 300; }", "E-0042"), "return statement");
        assert!(got("fn m() { let x: u8 = 300; }", "E-0042"), "annotated binding");
        assert!(got("fn take(x: u8) { } fn m() { take(300); }", "E-0042"), "argument");
        assert!(got("struct P { a: u8 } fn m() { let p = P { a: 300 }; }", "E-0042"), "struct literal field");
        assert!(got("fn m() { let a = [1u8, 300]; }", "E-0042"), "array element");
        assert!(got("fn m() { var x: u8 = 0; x = 300; }", "E-0042"), "assignment");
        assert!(got("fn m(x: u8) -> u8 { x + 300 }", "E-0042"), "binary operand");
        assert!(got("fn m(x: u8) -> bool { x == 300 }", "E-0042"), "comparison operand");
        // …and the values that DO fit stay clean, so none of the above is a blanket rejection.
        clean("fn g() -> u8 { 255 }");
        clean("fn take(x: u8) { } fn m() { take(0); }");
        clean("struct P { a: u8 } fn m() { let p = P { a: 255 }; }");
        clean("fn m(x: u8) -> u8 { x + 255 }");
    }

    /// §4.13 rule 2: the annotation outranks the initializer's literal, so `var x: u8 = 0;` really
    /// binds `u8`. With the annotation dropped the assignment and second-use contexts had no type to
    /// fail against — `let y: u32 = x;` passed silently (UB-001).
    #[test]
    fn an_annotation_outranks_the_initializer_literal() {
        clean("fn m() { var x: u8 = 0; let y: u8 = x; }");
        clean("fn take(x: u8) { } fn m() { var y: u8 = 0; take(y); }");
        assert!(got("fn m() { var x: u8 = 0; let y: u32 = x; }", "E-0110"), "the u8 annotation must survive");
        assert!(got("fn take(x: u32) { } fn m() { var y: u8 = 0; take(y); }", "E-0110"));
    }

    /// §4.12 takes the shift count out of the range rule: a count of at least the type width is the
    /// runtime `R-0007`, not a literal that cannot be represented, so `x << 40` on a `u8` stays clean.
    #[test]
    fn a_shift_count_is_not_range_checked() {
        clean("fn m(x: u8) -> u8 { x << 40 }");
        clean("fn m(x: u8) -> u8 { x << 200 }");
    }

    /// §2.8: `-5` is minus over the literal `5`, and the negated value must still be representable
    /// **in the literal's own type** — which is what makes `-128i8` legal. The suffixed failures are
    /// `E-0043` (the code table binds that title to 带后缀字面量溢出); an unsuffixed non-decimal
    /// literal that §2.8 already gave a type of its own is `E-0042`.
    #[test]
    fn negating_a_literal_uses_the_range_of_the_literal_s_own_type() {
        clean("fn g() -> i8 { -128i8 }");
        clean("fn g() -> i64 { -9223372036854775807 }");
        clean("fn m() { let x = -128i8; }");
        assert!(got("fn g() -> u32 { -1u32 }", "E-0043"));
        assert!(got("fn g() -> u8 { -0xFFu8 }", "E-0043"));
        assert!(got("fn g() -> u32 { -0xFFFFFFFF }", "E-0042"), "§2.8 defaulted this literal to u32");
        assert!(got("fn g() -> i8 { -129i8 }", "E-0043"), "the exception reaches one value, not past it");
    }

    /// §3.12: a constructor pattern's bindings belong to its arm body's scope. `sema` resolved
    /// `path.last()` as an *enum* name, and for `Q::Y(n)` the last segment is the *variant* — so
    /// nothing was ever declared and every arm that used its own binding reported `E-0101` (F14).
    #[test]
    fn constructor_pattern_bindings_reach_the_arm_body() {
        clean("enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { Q::X => 0, Q::Y(n) => n } }");
        clean("enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { Q::Y(n) => n, Q::X => 0 } }");
        clean("enum T { A, B(u32, i32) }\nfn g(t: T) -> u32 { match (t) { T::A => 0, T::B(a, _b) => a } }");
        clean("enum Q { X, Y(Option<u32>) }\nfn g(q: Q) -> u32 { match (q) { Q::X => 0, Q::Y(Some(v)) => v, Q::Y(None) => 0 } }");
        clean("enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { Q::X => 0, Q::Y(n) => { let m = n; m } } }");
        // §4.1: the built-in constructors bind the same way, against the scrut's own payload.
        clean("fn g(o: Option<u32>) -> u32 { match (o) { Some(v) => v, None => 0 } }");
        clean("struct E { pub c: u32 }\nfn g(r: Result<u32, E>) -> u32 { match (r) { Ok(v) => v, Err(e) => e.c } }");
        // …and a binding stays inside the arm: the arm scope is what makes the pair below a pair.
        assert!(got("enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { let z = match (q) { Q::X => 0u32, Q::Y(n) => n }; n }", "E-0101"), "the arm binding must not leak");
        clean("enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { let z = match (q) { Q::X => 0u32, Q::Y(n) => n }; z }");
        // The owner has to be the scrut's own type: a foreign variant pattern is rejected at the
        // pattern, and its binding is invalid rather than an undeclared name in the arm body.
        assert_eq!(errors("enum Q { X, Y(u32) }\nenum R { Z(u32) }\nfn g(q: Q) -> u32 { match (q) { R::Z(n) => n, _ => 0 } }"), ["E-0075"]);
    }

    #[test]
    fn constructor_pattern_mismatches_are_e0075_without_e0101() {
        let bad = [
            ("foreign owner", "enum Q { X, Y(u32) }\nenum R { Z(u32) }\nfn g(q: Q) -> u32 { match (q) { R::Z(n) => n, _ => 0 } }"),
            ("unknown owner", "enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { Nope::Z(n) => n, _ => 0 } }"),
            ("unknown variant", "enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { Q::Nope(n) => n, _ => 0 } }"),
            ("Some on u32", "fn g(x: u32) -> u32 { match (x) { Some(n) => n, _ => 0 } }"),
            ("None on u32", "fn g(x: u32) -> u32 { match (x) { None => 0, _ => 1 } }"),
            ("Ok on Option", "fn g(x: Option<u32>) -> u32 { match (x) { Ok(n) => n, _ => 0 } }"),
            ("Err on Option", "fn g(x: Option<u32>) -> u32 { match (x) { Err(n) => n, _ => 0 } }"),
            ("struct on enum", "struct P { a: u32 }\nenum Q { X }\nfn g(q: Q) -> u32 { match (q) { P { a } => a, _ => 0 } }"),
            ("unknown struct", "enum Q { X }\nfn g(q: Q) -> u32 { match (q) { P { a } => a, _ => 0 } }"),
            ("unknown unit variant", "enum Q { X }\nfn g(q: Q) -> u32 { match (q) { Q::Nope => 0, _ => 1 } }"),
            ("foreign unit variant", "enum Q { X }\nenum R { Z }\nfn g(q: Q) -> u32 { match (q) { R::Z => 0, _ => 1 } }"),
        ];
        for (name, src) in bad {
            assert_eq!(errors(src), ["E-0075"], "{name}: {src}");
        }
        clean("enum Q { X, Y(u32) }\nenum R { Z(u32) }\nfn g(r: R) -> u32 { match (r) { R::Z(n) => n, _ => 0 } }");
        clean("enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { Q::Y(n) => n, _ => 0 } }");
        clean("fn g(x: Option<u32>) -> u32 { match (x) { Some(n) => n, None => 0 } }");
        clean("fn g(x: Result<u32, u32>) -> u32 { match (x) { Ok(n) => n, Err(e) => e } }");
        clean("struct P { a: u32 }\nfn g(p: P) -> u32 { match (p) { P { a } => a, _ => 0 } }");
        clean("enum Q { X }\nfn g(q: Q) -> u32 { match (q) { Q::X => 0, _ => 1 } }");
    }

    #[test]
    fn constructor_pattern_at_bindings_recurse() {
        assert_eq!(errors("enum Q { X, Y(u32) }\nenum R { Z(u32) }\nfn g(q: Q) -> u32 { match (q) { whole @ R::Z(n) => n, _ => 0 } }"), ["E-0075"]);
        clean("enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { whole @ Q::Y(n) => n, _ => 0 } }");
        clean("enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { whole @ Q::X => 0, whole @ Q::Y(n) => n } }");
        assert!(got("enum Q { X, Y(u32) }\nfn g(q: Q) -> u32 { match (q) { whole @ Q::X | whole @ Q::Y(n) => 0, _ => 1 } }", "E-0072"));
    }

    #[test]
    fn constructor_pattern_named_variant_fields_bind_by_name() {
        let src = "enum Q { X, Y { a: u32, b: u32 } }\nfn g(q: Q) -> u32 { match (q) { Q::X => 0, Q::Y { a, b } => a } }";
        clean(src);
        let prog = checked(src);
        assert_eq!(prog.enums[0].variant_field_names, vec![vec![], vec!["a".to_string(), "b".to_string()]]);
        assert!(!prog.ty_of.values().any(|ty| matches!(ty, Ty::Invalid)), "named variant fields must retain their declared types");
    }

    #[test]
    fn constructor_pattern_empty_arm_keeps_invalid_type() {
        assert_eq!(errors("enum Q { X, Y(u32) }\nenum R { Z(u32) }\nfn g(q: Q) -> u32 { match (q) { R::Z(n) => {}, _ => 0 } }"), ["E-0075"]);
    }

    /// §3.12 + §4.1: listing `Some`+`None` (or `Ok`+`Err`) is exhaustive without a `_` arm, and a
    /// bare `None` is the *unit constructor*, not a catch-all binding — codegen reads a binding arm
    /// as always-true, so `None => 0` first would have swallowed every later arm while `check` stayed green.
    #[test]
    fn builtin_option_and_result_arms_are_closed_sets() {
        clean("fn g(o: Option<u32>) -> u32 { match (o) { None => 0, Some(v) => v } }");
        clean("fn g(r: Result<u32, u32>) -> u32 { match (r) { Err(e) => e, Ok(v) => v } }");
        assert!(got("fn g(o: Option<u32>) -> u32 { match (o) { Some(v) => v } }", "E-0070"), "no `None` arm");
        assert!(got("fn g(r: Result<u32, u32>) -> u32 { match (r) { Ok(v) => v } }", "E-0070"), "no `Err` arm");
        // A `None` arm after `_` is unreachable — proof it is not read as a fresh binding.
        assert!(got("fn g(o: Option<u32>) -> u32 { match (o) { _ => 0, None => 1 } }", "E-0071"));
        // Or-patterns keep §3.12's binding-set rule: `None` binds nothing, so `Some(v)` may not share its arm.
        assert!(got("fn g(o: Option<u32>) -> u32 { match (o) { None | Some(v) => v, Some(0) => 0 } }", "E-0072"));
    }

    // ------------------------------------------------------------- §10.11 builtin `fmt`

    /// §10.11: `fmt` is a compiler builtin, so the format string is parsed at compile time and the
    /// only diagnostics it can produce are `E-0180` (holes and arguments do not agree) and `E-0181`
    /// (not a literal). This harness runs stages [1] and [4] only — no expansion — so it drives the
    /// §2.5 call spelling, which is exactly the node stage [2] turns `fmt!(…)` into (`cli` and
    /// `macro_expand` cover the macro spelling end to end).
    #[test]
    fn builtin_fmt_types_as_string_and_validates_at_compile_time() {
        clean("fn g(x: u32) -> String { fmt(\"fetch #{}\", x) }");
        clean("fn g() -> String { fmt(\"no holes at all\") }");
        clean("fn g(w: u32, h: u32) -> String { fmt(\"{w}x{h}\", w=w, h=h) }");
        clean("fn g(a: u32, b: u32) -> String { fmt(\"{}-{}\", a, b) }");
        assert!(got("fn g() -> String { fmt(\"{}\") }", "E-0180"), "a hole with no argument");
        assert!(got("fn g(x: u32) -> String { fmt(\"{1}\", x) }", "E-0180"), "index 1 with one argument");
        assert!(got("fn g(x: u32) -> String { fmt(\"plain\", x) }", "E-0180"), "argument left unused");
        assert!(got("fn g(x: u32) -> String { fmt(\"{w}\", x) }", "E-0180"), "named hole, positional argument");
        assert!(got("fn g() -> String { fmt() }", "E-0180"), "no format string at all");
        assert!(got("fn g(a: u32) -> String { fmt(\"{}-{}\", a) }", "E-0180"), "two holes, one argument");
        assert!(
            got("fn g(s: &str, x: u32) -> String { fmt(s, x) }", "E-0181"),
            "a non-literal format string must be E-0181, not a silent pass"
        );
    }

    #[test]
    fn nonliteral_fmt_diagnostic_explains_the_supported_alternative() {
        let mut sources = Sources::default();
        let f = sources.add("p/mod.infy".to_string(), "package p\n\nfn g(s: &str) -> String { fmt(s) }\n".to_string());
        let mut h = Handler::default();
        let lexed = lexer::lex_file(&sources, f, &mut h);
        let pf = parser::parse(&sources, f, &lexed, &mut h);
        check_files(&sources, &mut h, "t/p", &[(f, "t/p".to_string(), pf)], false, vec![], vec![]);
        let d = h.diags.iter().find(|d| d.code == "E-0181").expect("非字面量格式串必须报 E-0181");
        assert!(d.helps.iter().any(|h| h == "改用字符串字面量格式串（本实现未提供动态格式串入口）"), "{d:?}");
        assert!(!d.notes.iter().chain(d.helps.iter()).any(|s| s.contains("fmt_dynamic")), "{d:?}");
    }

    /// The builtin resolves **after** the function table: a program that declares `fn fmt` keeps its
    /// own meaning, and the builtin may not hijack the call.
    #[test]
    fn a_user_fn_named_fmt_is_not_shadowed_by_the_builtin() {
        clean("fn fmt(x: u32) -> String { fmt(x) }\nfn g(a: u32) -> String { fmt(a) }");
        // …so the builtin's compile-time parse does not apply to the user's function: a non-literal
        // first argument is a normal typing question here, never `E-0181`/`E-0180`.
        let c = codes("fn fmt(x: u32) -> String { fmt(x) }\nfn g(s: &str) -> String { fmt(s) }");
        assert!(!c.contains(&"E-0181".to_string()), "{c:?}");
        assert!(!c.contains(&"E-0180".to_string()), "{c:?}");
        assert!(!c.contains(&"E-0101".to_string()), "{c:?}");
    }

    // ------------------------------------------------------------- §5.5 field visibility

    /// §5.5: an unmarked field is package-private, i.e. visible to **every file in that directory**;
    /// only a cross-package reference is `E-0210`. The judge used to compare the type's *name*
    /// against a package path, so every private access inside the declaring package was refused —
    /// which is what made §14.2's `describe(j.id, j.phase)` uncheckable.
    #[test]
    fn private_fields_are_visible_to_the_declaring_package() {
        clean("struct Job { id: u32, phase: u32 }\nfn g(j: &Job) -> u32 { j.id + j.phase }");
        clean("struct Job { pub id: u32 }\nfn g(j: &Job) -> u32 { j.id }");
        // the other half of the rule: another package must still be refused, or the fix is a free pass
        let c = codes_across_packages(
            "struct Job { id: u32 }",
            "use t/p::Job\nfn g(j: &Job) -> u32 { j.id }",
        );
        assert!(c.contains(&"E-0210".to_string()), "{c:?}");
        // F67: the type itself is package-private too, so the clean half marks both the type and
        // the field `pub` — an unmarked `struct Job` is now refused across packages on its own.
        let c = codes_across_packages(
            "pub struct Job { pub id: u32 }",
            "use t/p::Job\nfn g(j: &Job) -> u32 { j.id }",
        );
        assert!(!c.contains(&"E-0210".to_string()), "{c:?}");
        let c = codes_across_packages(
            "struct Job { pub id: u32 }",
            "use t/p::Job\nfn g(j: &Job) -> u32 { j.id }",
        );
        assert!(c.contains(&"E-0210".to_string()), "unmarked type is package-private: {c:?}");
    }

    /// Two packages in one module: `a` declares, `b` references. Only what `b` says is asserted, so
    /// the helper deliberately ignores diagnostics emitted while checking `a`.
    fn codes_across_packages(a: &str, b: &str) -> Vec<String> {
        let mut sources = Sources::default();
        let fa = sources.add("p/mod.infy".to_string(), format!("package p\n\n{a}\n"));
        let fb = sources.add("q/mod.infy".to_string(), format!("package q\n\n{b}\n"));
        let mut h = Handler::default();
        let pa = {
            let lexed = lexer::lex_file(&sources, fa, &mut h);
            parser::parse(&sources, fa, &lexed, &mut h)
        };
        let pb = {
            let lexed = lexer::lex_file(&sources, fb, &mut h);
            parser::parse(&sources, fb, &lexed, &mut h)
        };
        check_files(
            &sources,
            &mut h,
            "t/p",
            &[(fa, "t/p".to_string(), pa), (fb, "t/q".to_string(), pb)],
            false,
            vec![],
            vec![],
        );
        h.diags.iter().map(|d| d.code.clone()).collect()
    }

    // ------------------------------------------------------------- §5.5 item visibility (F67)

    /// Build one package per entry and return only the diagnostics raised in the LAST package
    /// (the cross-package reference site); diagnostics from the declaring packages are ignored.
    fn diags_from_last_package(module: &str, entries: &[(&str, &str)]) -> Vec<(String, String)> {
        let mut sources = Sources::default();
        let mut files = Vec::new();
        for (i, (pkg, body)) in entries.iter().enumerate() {
            let f = sources.add(format!("f{i}/mod.infy"), format!("package pkg{i}\n\n{body}\n"));
            files.push((f, (*pkg).to_string()));
        }
        let mut h = Handler::default();
        let mut parsed = Vec::new();
        for (f, pkg) in &files {
            let lexed = lexer::lex_file(&sources, *f, &mut h);
            let pf = parser::parse(&sources, *f, &lexed, &mut h);
            parsed.push((*f, pkg.clone(), pf));
        }
        let last = files[files.len() - 1].0;
        check_files(&sources, &mut h, module, &parsed, false, vec![], vec![]);
        h.diags.iter().filter(|d| d.file == last).map(|d| (d.code.clone(), d.title.clone())).collect()
    }

    fn last_codes(module: &str, entries: &[(&str, &str)]) -> Vec<String> {
        diags_from_last_package(module, entries).into_iter().map(|(c, _)| c).collect()
    }

    fn e0210_count(codes: &[String]) -> usize {
        codes.iter().filter(|c| c.as_str() == "E-0210").count()
    }

    /// §5.5: an unmarked `fn` is package-private. Cross-package call ⇒ one `E-0210`; `pub` or
    /// same-package call ⇒ none. The pair is the regression net for the item-level rule (before
    /// F67 only struct *fields* were judged).
    #[test]
    fn private_fn_is_e0210_across_packages_only() {
        let hidden = ("t/p", "fn secret() -> u32 { 1 }");
        let open = ("t/p", "pub fn secret() -> u32 { 1 }");
        let caller = ("t/q", "fn g() -> u32 { secret() }");
        let c = last_codes("t/p", &[hidden, caller]);
        assert_eq!(e0210_count(&c), 1, "{c:?}");
        let c = last_codes("t/p", &[open, caller]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
        let c = last_codes("t/p", &[hidden, ("t/p", "fn g() -> u32 { secret() }")]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
    }

    /// §5.5 lists `event` beside `fn`; the registry stores it as a function, so it must be judged
    /// the same way and still report the `event` kind in the title.
    #[test]
    fn private_event_is_e0210_across_packages_only() {
        let hidden = ("t/p", "event tick() { }");
        let open = ("t/p", "pub event tick() { }");
        let caller = ("t/q", "fn g() { tick(); }");
        let c = last_codes("t/p", &[hidden, caller]);
        assert_eq!(e0210_count(&c), 1, "{c:?}");
        let d = diags_from_last_package("t/p", &[hidden, caller]);
        assert!(d.iter().any(|(code, title)| code == "E-0210" && title.contains("event")), "{d:?}");
        let c = last_codes("t/p", &[open, caller]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
        let c = last_codes("t/p", &[hidden, ("t/p", "fn g() { tick(); }")]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
    }

    /// §5.5 `struct`: the type name itself is package-private until marked `pub` (fields are a
    /// separate question already pinned above).
    #[test]
    fn private_struct_is_e0210_across_packages_only() {
        let hidden = ("t/p", "struct S { pub x: u32 }");
        let open = ("t/p", "pub struct S { pub x: u32 }");
        let caller = ("t/q", "use t/p::S\nfn g(s: &S) -> u32 { s.x }");
        let c = last_codes("t/p", &[hidden, caller]);
        assert!(e0210_count(&c) >= 1, "{c:?}");
        let c = last_codes("t/p", &[open, caller]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
        let c = last_codes("t/p", &[hidden, ("t/p", "fn g(s: &S) -> u32 { s.x }")]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
        // struct literal is a separate reference site
        let c = last_codes("t/p", &[hidden, ("t/q", "fn h() -> S { S { x: 1 } }")]);
        assert!(e0210_count(&c) >= 1, "{c:?}");
    }

    /// §5.5 `enum`: type position and constructor path both judge the enum's visibility.
    #[test]
    fn private_enum_is_e0210_across_packages_only() {
        let hidden = ("t/p", "enum E { A, B(u32) }");
        let open = ("t/p", "pub enum E { A, B(u32) }");
        let caller = ("t/q", "fn g(x: E) -> E { x }");
        let c = last_codes("t/p", &[hidden, caller]);
        assert!(e0210_count(&c) >= 1, "{c:?}");
        let c = last_codes("t/p", &[open, caller]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
        let c = last_codes("t/p", &[hidden, ("t/p", "fn g(x: E) -> E { x }")]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
        let c = last_codes("t/p", &[hidden, ("t/q", "fn h() -> E { E::A }")]);
        assert!(e0210_count(&c) >= 1, "{c:?}");
    }

    /// §5.5 `trait`: `dyn T` and `impl T for X` are the two reference sites that cross a package.
    #[test]
    fn private_trait_is_e0210_across_packages_only() {
        let hidden = ("t/p", "trait Speak { fn speak(&self) -> u32 { 1 } }");
        let open = ("t/p", "pub trait Speak { fn speak(&self) -> u32 { 1 } }");
        let caller = ("t/q", "fn g(x: &dyn Speak) {}");
        let c = last_codes("t/p", &[hidden, caller]);
        assert!(e0210_count(&c) >= 1, "{c:?}");
        let c = last_codes("t/p", &[open, caller]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
        let c = last_codes("t/p", &[hidden, ("t/p", "fn g(x: &dyn Speak) {}")]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
        let impler = ("t/q", "struct W { pub a: u32 }\nimpl Speak for W { }");
        let c = last_codes("t/p", &[hidden, impler]);
        assert!(e0210_count(&c) >= 1, "{c:?}");
        let c = last_codes("t/p", &[open, impler]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
    }

    /// §5.5 `const`: in a path `p::C` the owner selects the declaring package, and a private const
    /// there is refused; `pub` and same-package reads are not.
    #[test]
    fn private_const_is_e0210_across_packages_only() {
        let hidden = ("t/p", "const C: u32 = 1;");
        let open = ("t/p", "pub const C: u32 = 1;");
        let caller = ("t/q", "fn g() -> u32 { p::C }");
        let c = last_codes("t/p", &[hidden, caller]);
        assert_eq!(e0210_count(&c), 1, "{c:?}");
        let c = last_codes("t/p", &[open, caller]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
        let c = last_codes("t/p", &[hidden, ("t/p", "fn g() -> u32 { C }")]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
    }

    /// §5.5 `static`: a bare identifier resolves across packages today, so that is the site that has
    /// to judge visibility.
    #[test]
    fn private_static_is_e0210_across_packages_only() {
        let hidden = ("t/p", "static S: u32 = 1;");
        let open = ("t/p", "pub static S: u32 = 1;");
        let caller = ("t/q", "fn g() -> u32 { S }");
        let c = last_codes("t/p", &[hidden, caller]);
        assert_eq!(e0210_count(&c), 1, "{c:?}");
        let c = last_codes("t/p", &[open, caller]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
        let c = last_codes("t/p", &[hidden, ("t/p", "fn g() -> u32 { S }")]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
    }

    /// §5.5 `chain`: the other package reaches it through `start(chain = K)`.
    #[test]
    fn private_chain_is_e0210_across_packages_only() {
        let hidden = ("t/p", "fn step() {}\nchain K { step(); }");
        let open = ("t/p", "fn step() {}\npub chain K { step(); }");
        let caller = ("t/q", "fn step() {}\nchain M { step(); { start(chain = K); } }");
        let c = last_codes("t/p", &[hidden, caller]);
        assert_eq!(e0210_count(&c), 1, "{c:?}");
        let c = last_codes("t/p", &[open, caller]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
        let c = last_codes("t/p", &[hidden, ("t/p", "fn step() {}\nchain M { step(); { start(chain = K); } }")]);
        assert_eq!(e0210_count(&c), 0, "{c:?}");
    }

    /// §5.5 `pub(crate)`: visible inside the declaring module (manifest module and its sub-packages),
    /// refused from another module's package.
    #[test]
    fn pub_crate_is_limited_to_the_declaring_module() {
        let item = ("t/p", "pub(crate) fn inside() -> u32 { 1 }");
        let outside = last_codes("t/p", &[item, ("t/q", "fn g() -> u32 { inside() }")]);
        assert_eq!(e0210_count(&outside), 1, "{outside:?}");
        let inside = last_codes("t/p", &[item, ("t/p/sub", "fn g() -> u32 { inside() }")]);
        assert_eq!(e0210_count(&inside), 0, "{inside:?}");
        let same = last_codes("t/p", &[item, ("t/p", "fn g() -> u32 { inside() }")]);
        assert_eq!(e0210_count(&same), 0, "{same:?}");
    }

    /// §5.5 `pub(<path>)`: visible to that path and its subtree only.
    #[test]
    fn pub_path_is_limited_to_that_subtree() {
        let item = ("t/p", "pub(t::q) fn only_q() -> u32 { 1 }");
        let allowed = last_codes("t/p", &[item, ("t/q", "fn g() -> u32 { only_q() }")]);
        assert_eq!(e0210_count(&allowed), 0, "{allowed:?}");
        let subtree = last_codes("t/p", &[item, ("t/q/sub", "fn g() -> u32 { only_q() }")]);
        assert_eq!(e0210_count(&subtree), 0, "{subtree:?}");
        let other = last_codes("t/p", &[item, ("t/r", "fn g() -> u32 { only_q() }")]);
        assert_eq!(e0210_count(&other), 1, "{other:?}");
    }

}
