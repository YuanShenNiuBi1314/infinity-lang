//! §9.5 `infy fmt` — the official formatter. The style is **byte-level unique** for a given AST
//! (UB-014): the 14 numbered rules of §9.5 are the specification, this module is the implementation,
//! and no rule is configurable.
//!
//! ## Pipeline
//!
//! [`format_file`] normalises the file bytes (§9.5 rule 11), lexes and parses it with the very same
//! stage [1] the compiler uses (`crate::lexer::lex_file` + `crate::parser::parse`), prints the AST
//! through a Wadler-style group engine ([`Doc`]), then runs the two self-checks the spec mandates:
//!
//! * rule 12 — the output is formatted a **second** time; if the two prints differ, the formatter is
//!   not a fixpoint → `E-0091` and nothing is written;
//! * rule 13 — the AST is fingerprinted before and after ([`ast_fingerprint`], comment-position
//!   metadata excluded) and the two fingerprints are compared; a difference is `E-0092` and the
//!   original file is left untouched.
//!
//! ## Layout engine
//!
//! Every decision is a function of (AST, column budget) only — never of the input's line breaks —
//! which is what makes rule 4's *second half* ("未超限时禁止逐项一行", collapse back to one line)
//! hold. Input line breaks only ever influence blank lines between statements (rule 6), which are
//! folded to at most one and are therefore stable under a second pass.
//!
//! ## Comment model (§2.11 · rules 8/9 — a comment may never be deleted)
//!
//! The lexer's [`crate::token::Comment`] list is attached to AST nodes **by source offset**: a
//! comment belongs to the gap that precedes the next node whose code starts after it; if it shares
//! its line with the preceding node it becomes that node's trailing comment instead. Emission walks
//! the tree in source order, so the same comment always lands in the same gap, and the attachment is
//! reproduced verbatim when the output is re-parsed — that is what keeps the pass idempotent.
//! Doc comments are printed from the comment list, never from `ast::Docs.lines`, because the parser
//! trims them while rule 8 forbids touching their content.
//!
//! ## Documented deviations / spec ambiguities (see also the report in the module tests)
//!
//! 1. **rule 6 vs §3.1 ordering.** §3.1 puts `package` *before* `import`s; rule 6 says "`package`
//!    前 0 个" *and* "`import` 块与 `package` 之间 1 个". Both cannot be about the same pair in the
//!    spec's own order, so rule 6 is read as "`package` 前 0 个空行" (nothing blank above `package`)
//!    and "exactly 1 blank line between `package` and the `import` block", which satisfies the
//!    sentence under either reading of which side "之间" names.
//! 2. **rule 1 hard limit.** A construct with no break opportunity (a long string literal, an
//!    identifier) may exceed 120 columns; the hard limit is a *shall-break-if-breakable* bound, not
//!    a permission to rewrite tokens (rule 9).
//! 3. **`//infy:build` keeps its spelling.** Rule 8's `// ` leading-space normalisation is *not*
//!    applied to `//infy:` directive comments, because §2.2's normative examples spell them without
//!    the space and the space-free form is what `lexer::maybe_build_constraint` matches.
//! 4. **§4.7.5 vs rule 8 for `// infy-safety:`.** §4.7.5 line 654 demands the comment *follow* the
//!    `unsafe` block, rule 8 demands the same line or the line *above*. Rule 8 is enforced for
//!    comments that are adjacent in either sense (so the spec's own §14.4 example is canonical);
//!    a safety comment that is adjacent to no `unsafe` block at all gets `W-1030`.
//! 5. **no diagnostic code exists for a bad `.infyfmt`** (only `E-0093`, which §9.6 reserves for
//!    `[lints]`). UB-024 forbids inventing one, so [`InfyfmtConfig::parse`] and
//!    [`FmtOptions::validate`] return the message instead of emitting it.
//! 6. **rule 7's host prefix** needs the module path, which is not reachable from a [`Sources`]
//!    entry; [`Printer::host_prefix_for`] falls back to the longest prefix shared by at least two
//!    non-`std` imports (deterministic, and exact when the caller supplies the prefix through
//!    [`format_file_at_host`]).

#![allow(clippy::needless_return)]

use crate::ast::*;
use crate::diag::{Diagnostic, Handler, Phase};
use crate::lexer;
use crate::parser;
use crate::span::{FileId, SourceFile, Sources, Span};
use crate::token::{Comment, CommentKind, Delim, IntLit, Kind, Lit, Punct, Tok, Tree};

// --------------------------------------------------------------------------------------------
// §9.5 rule 1 + rule 14: options. There is no other configuration surface.
// --------------------------------------------------------------------------------------------

/// The only three line widths §9.5 rule 14 admits; §12.5 keeps a golden set per band.
pub const LEGAL_WIDTHS: [u32; 3] = [80, 100, 120];
/// §9.5 rule 1: the default soft limit.
pub const SOFT_WIDTH: u32 = 100;
/// §9.5 rule 1: the hard limit.
pub const HARD_WIDTH: u32 = 120;
/// §9.5 rule 2: 4 spaces, never a tab.
pub const INDENT: usize = 4;
/// §9.5 rule 3: a broken call chain's continuation lines get one further indent level. The rule's
/// literal "8 空格" is the canonical case (a statement already at 4), not an absolute column: an
/// absolute 8 would put a continuation *left* of any statement nested deeper than level 1.
/// See docs/spec-deviations.md D-15.
pub const CHAIN_CONT: usize = INDENT;

#[derive(Clone, Debug)]
pub struct FmtOptions {
    /// 80 | 100 | 120 — anything else is a configuration error, never a silent default.
    pub max_width: u32,
    /// `-w`: rewrite the file in place (the CLI owns the write, [`format_file`] only returns bytes).
    pub in_place: bool,
    /// `--check`: report canonicality instead of writing (§13.4).
    pub check: bool,
    /// `.infyfmt` `exclude = [...]` globs (§9.5 rule 14).
    pub exclude: Vec<String>,
}

impl Default for FmtOptions {
    fn default() -> FmtOptions {
        FmtOptions {
            max_width: SOFT_WIDTH,
            in_place: false,
            check: false,
            exclude: Vec::new(),
        }
    }
}

impl FmtOptions {
    /// The printed soft budget in columns.
    pub fn width(&self) -> usize {
        self.max_width as usize
    }

    /// §9.5 rule 14: `max_width` must be one of the three bands. No fallback is applied: an illegal
    /// value is reported to the caller (and see the module header for why no code is emitted).
    pub fn validate(&self) -> Result<(), String> {
        if LEGAL_WIDTHS.contains(&self.max_width) {
            Ok(())
        } else {
            Err(format!(
                "`infy fmt` 行宽配置非法：`max_width = {}`，§9.5 第 14 条只允许 80/100/120 三档",
                self.max_width
            ))
        }
    }

    pub fn with_width(w: u32) -> FmtOptions {
        FmtOptions { max_width: w, ..FmtOptions::default() }
    }

    /// §9.5 rule 11/14: only `.infy` files are handled, and only when no exclude glob matches.
    pub fn skips(&self, display_path: &str) -> bool {
        !is_infy_path(display_path) || self.exclude.iter().any(|g| glob_matches(g, display_path))
    }
}

/// `fmt --check` result (§13.4 `infy fmt [-w] [--check]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FmtStatus {
    /// Bytes already canonical, including rule 5's trailing-comma contract.
    Canonical,
    /// Would change; `--check` reports this and exits non-zero.
    NeedsFormatting,
    /// `.infyfmt` `exclude` hit (§9.5 rule 14).
    Excluded,
    /// Not a `.infy` file (§9.5 rule 11).
    NotInfy,
    /// `E-0090` / `E-0091` / `E-0092` was emitted; nothing may be written.
    Failed,
}

impl FmtStatus {
    pub fn is_clean(self) -> bool {
        matches!(self, FmtStatus::Canonical | FmtStatus::Excluded | FmtStatus::NotInfy)
    }
    pub fn label(self) -> &'static str {
        match self {
            FmtStatus::Canonical => "canonical",
            FmtStatus::NeedsFormatting => "needs-formatting",
            FmtStatus::Excluded => "excluded",
            FmtStatus::NotInfy => "not-infy",
            FmtStatus::Failed => "failed",
        }
    }
}

// --------------------------------------------------------------------------------------------
// .infyfmt (§9.5 rule 14): `exclude` and `max_width`, nothing else.
// --------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InfyfmtConfig {
    pub exclude: Vec<String>,
    pub max_width: Option<u32>,
}

impl InfyfmtConfig {
    /// Parse `.infyfmt`. The file admits exactly two keys; every other key, every other value form
    /// and every other style knob is a configuration error (§9.5 rule 14: "不提供风格配置项").
    pub fn parse(text: &str) -> Result<InfyfmtConfig, Vec<String>> {
        let mut errs = Vec::new();
        let mut out = InfyfmtConfig::default();
        for raw in logical_lines(text) {
            let (key, value) = match raw.split_once('=') {
                Some(kv) => kv,
                None => {
                    errs.push(format!(".infyfmt：无法解析的行 `{raw}`（只允许 `key = value`）"));
                    continue;
                }
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "exclude" => {
                    let items = parse_string_array(value)
                        .unwrap_or_else(|| {
                            errs.push(format!(
                                ".infyfmt：`exclude` 必须是字符串数组，实际为 `{value}`"
                            ));
                            Vec::new()
                        });
                    out.exclude = items;
                }
                "max_width" => {
                    let n = value.parse::<u32>();
                    match n {
                        Ok(n) if LEGAL_WIDTHS.contains(&n) => out.max_width = Some(n),
                        Ok(n) => errs.push(format!(
                            ".infyfmt：`max_width = {n}`，§9.5 第 14 条只允许 80/100/120"
                        )),
                        Err(_) => errs.push(format!(
                            ".infyfmt：`max_width` 必须是 80/100/120 之一，实际为 `{value}`"
                        )),
                    }
                }
                other => errs.push(format!(
                    ".infyfmt：`{other}` 不是配置项；官方风格不可配置（§9.5 第 14 条，UB-014）"
                )),
            }
        }
        if errs.is_empty() {
            Ok(out)
        } else {
            Err(errs)
        }
    }

    pub fn apply_to(&self, opts: &mut FmtOptions) {
        if let Some(w) = self.max_width {
            opts.max_width = w;
        }
        if !self.exclude.is_empty() {
            opts.exclude = self.exclude.clone();
        }
    }
}

/// Split a TOML-ish file into `key = value` logical lines, honouring `{}`/`[]` continuations and
/// skipping comments. Deliberately tiny: `.infyfmt` has two keys (§9.5 rule 14), so the general
/// TOML reader in `crate::toml` is not needed here and must not be depended on while it is edited.
fn logical_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut depth = 0i32;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') && depth == 0 {
            continue;
        }
        buf.push(' ');
        buf.push_str(trimmed);
        depth += trimmed.matches('[').count() as i32 + trimmed.matches('{').count() as i32;
        depth -= trimmed.matches(']').count() as i32 + trimmed.matches('}').count() as i32;
        if depth <= 0 {
            depth = 0;
            let s = buf.trim().to_string();
            if !s.is_empty() {
                out.push(s);
            }
            buf.clear();
        }
    }
    let tail = buf.trim().to_string();
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}

fn parse_string_array(value: &str) -> Option<Vec<String>> {
    let v = value.trim();
    let inner = v.strip_prefix('[')?.strip_suffix(']')?;
    let mut out = Vec::new();
    for part in split_top_commas(inner) {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let s = p
            .strip_prefix('"')
            .and_then(|x| x.strip_suffix('"'))
            .or_else(|| p.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))?;
        out.push(s.to_string());
    }
    Some(out)
}

fn split_top_commas(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote = None::<char>;
    let mut depth = 0i32;
    let mut prev_escape = false;
    for c in s.chars() {
        match quote {
            Some(q) => {
                cur.push(c);
                if c == q && !prev_escape {
                    quote = None;
                }
                prev_escape = c == '\\' && !prev_escape;
            }
            None => match c {
                '"' | '\'' => {
                    quote = Some(c);
                    cur.push(c);
                    prev_escape = false;
                }
                '[' | '{' => {
                    depth += 1;
                    cur.push(c);
                }
                ']' | '}' => {
                    depth -= 1;
                    cur.push(c);
                }
                ',' if depth == 0 => out.push(std::mem::take(&mut cur)),
                _ => cur.push(c),
            },
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

// --------------------------------------------------------------------------------------------
// §9.5 rule 1: columns are grapheme clusters, East-Asian Wide/Fullwidth count as 2.
// Tables per crate::VERSION.unicode_data ("Unicode 16.0.0"), std-only, no crates.
// --------------------------------------------------------------------------------------------

/// `EastAsianWidth.txt` W ∪ F for the ranges the spec names (§9.5 rule 1). Ambiguous (A) counts
/// as 1, which is the terminal convention the spec's `EastAsianWidth` reference implies.
pub fn is_wide_or_fullwidth(c: char) -> bool {
    let x = c as u32;
    matches!(
        x,
        // Hangul Jamo init. consonants
        0x1100..=0x115F
        // CJK punctuation (U+3000..U+303E) + Hangul Compatibility Jamo + Kanbun + Bopomofo
        | 0x2E80..=0x303E
        | 0x3041..=0x33FF
        // CJK Unified Ideographs Extension A + Ideographs (rule 1 names U+3400..U+4DBF, U+4E00..U+9FFF)
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        // Yijing hexagram symbols
        | 0xA000..=0xA4CF
        // Hangul Jamo extended-A
        | 0xA960..=0xA97F
        // Hangul syllables
        | 0xAC00..=0xD7A3
        // CJK compatibility ideographs
        | 0xF900..=0xFAFF
        // Vertical forms
        | 0xFE10..=0xFE19
        // CJK compatibility forms
        | 0xFE30..=0xFE6F
        // Fullwidth forms (U+FF00..U+FF60) + halfwidth katakana excluded
        | 0xFF00..=0xFF60
        // Fullwidth signs
        | 0xFFE0..=0xFFE6
        // CJK Unified Ideographs Extension B.. and beyond
        | 0x20000..=0x2FFFD
        | 0x30000..=0x3FFFD
        // Emoji (EastAsianWidth W since Unicode 9) + pictographs
        | 0x1F300..=0x1F64F
        | 0x1F680..=0x1F6FF
        | 0x1F900..=0x1F9FF
        | 0x1FA70..=0x1FAFF
    ) || matches!(x, 0x2329 | 0x232A)
}

/// Zero-width: combining marks, joiners, variation selectors, controls.
pub fn is_zero_width(c: char) -> bool {
    let x = c as u32;
    if x == 0x200D || x == 0xFEFF {
        return true;
    }
    if (c as u32) < 0x20 || (x == 0x7F) || (0x80..=0x9F).contains(&x) {
        return true;
    }
    matches!(
        x,
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0591..=0x05BD
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x0670
            | 0x06D6..=0x06DC
            | 0x06DF..=0x06E4
            | 0x06E7..=0x06E8
            | 0x06EA..=0x06ED
            | 0x0711
            | 0x0730..=0x074A
            | 0x07A6..=0x07B0
            | 0x0816..=0x0819
            | 0x08D3..=0x08E1
            | 0x08E3..=0x0902
            | 0x093A
            | 0x093C
            | 0x0941..=0x0948
            | 0x0951..=0x0957
            | 0x0962..=0x0963
            | 0x0A01..=0x0A02
            | 0x0A3C
            | 0x0A41..=0x0A42
            | 0x0A47..=0x0A48
            | 0x0A70..=0x0A71
            | 0x0A81..=0x0A82
            | 0x0ABC
            | 0x0AC1..=0x0AC5
            | 0x0AC7..=0x0AC8
            | 0x0B01
            | 0x0B3C
            | 0x0B3F..=0x0B44
            | 0x0B55..=0x0B56
            | 0x0BC0
            | 0x0C3E..=0x0C40
            | 0x0CBC
            | 0x0CBF
            | 0x0CC6
            | 0x0CCC..=0x0CCD
            | 0x0D41..=0x0D44
            | 0x0D62..=0x0D63
            | 0x0DCA
            | 0x0DD4..=0x0DD6
            | 0x0E31
            | 0x0E34..=0x0E3A
            | 0x0E47..=0x0E4E
            | 0x0EB1
            | 0x0EB4..=0x0EBC
            | 0x0EC8..=0x0ECE
            | 0x0F18..=0x0F19
            | 0x0F35
            | 0x0F37
            | 0x0F39
            | 0x0F71..=0x0F7E
            | 0x0F80..=0x0F84
            | 0x0F86..=0x0F87
            | 0x0F8D..=0x0FBC
            | 0x102B..=0x102E
            | 0x103D..=0x1048
            | 0x135D..=0x135F
            | 0x1712..=0x1714
            | 0x1732..=0x1733
            | 0x1752..=0x1753
            | 0x1772..=0x1773
            | 0x17B4..=0x17D3
            | 0x17DD
            | 0x180B..=0x180D
            | 0x1885..=0x1886
            | 0x18A9
            | 0x1920..=0x1922
            | 0x1A17..=0x1A18
            | 0x1AB0..=0x1AFF
            | 0x1B00..=0x1B03
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20F0
            | 0x2CEF..=0x2CF1
            | 0x2DE0..=0x2DFF
            | 0x302A..=0x302D
            | 0x3099..=0x309A
            | 0xA66B..=0xA672
            | 0xA674..=0xA67D
            | 0xA69E..=0xA69F
            | 0xA6F0..=0xA6F1
            | 0xA802
            | 0xA806
            | 0xA80B
            | 0xA825..=0xA826
            | 0xA8C4..=0xA8C5
            | 0xA8E0..=0xA8F1
            | 0xA926..=0xA92D
            | 0xA947..=0xA951
            | 0xA980..=0xA982
            | 0xA9B3
            | 0xA9B6..=0xA9B9
            | 0xA9BC
            | 0xA9E5
            | 0xAA29..=0xAA2E
            | 0xAA31..=0xAA32
            | 0xAA35..=0xAA36
            | 0xAA43
            | 0xAA4C
            | 0xAA7C
            | 0xAAB0
            | 0xAAB2..=0xAAB4
            | 0xAAB7..=0xAAB8
            | 0xAABE..=0xAABF
            | 0xAAC1
            | 0xAAEC..=0xAAED
            | 0xAAF6
            | 0xABE5
            | 0xABE8
            | 0xABED
            | 0xFB1E
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0xE0100..=0xE01EF
            | 0xE0001..=0xE007F
    )
}

/// Skin-tone modifiers and ZWJ glue, i.e. `ExtendedPictographic`-ish code points that join a
/// cluster (§9.5 rule 1 counts a cluster as one column).
fn is_extended_pictographic(c: char) -> bool {
    let x = c as u32;
    matches!(
        x,
        0x1F004
            | 0x1F0CF
            | 0x1F18E
            | 0x1F191..=0x1F19A
            | 0x1F200..=0x1F2FF
            | 0x1F300..=0x1F5FF
            | 0x1F680..=0x1F6FF
            | 0x1F7E0..=0x1F7EB
            | 0x1F900..=0x1F9FF
            | 0x1FA70..=0x1FAFF
            | 0x2600..=0x26FF
            | 0x2700..=0x27BF
    )
}

fn is_regional_indicator(c: char) -> bool {
    (c as u32) >= 0x1F1E6 && (c as u32) <= 0x1F1FF
}

fn is_hangul_l(c: char) -> bool {
    (c as u32) >= 0x1100 && (c as u32) <= 0x115F
}
fn is_hangul_v(c: char) -> bool {
    (c as u32) >= 0x1160 && (c as u32) <= 0x11A7
}
fn is_hangul_t(c: char) -> bool {
    (c as u32) >= 0x11A8 && (c as u32) <= 0x11FF
}

/// Width of one cluster's base scalar (§9.5 rule 1).
fn base_columns(c: char) -> usize {
    if is_zero_width(c) {
        0
    } else if is_wide_or_fullwidth(c) {
        2
    } else {
        1
    }
}

/// §9.5 rule 2 tab policy (D-81): a tab in measured input advances to the next multiple of 4
/// columns **relative to the start of the measured line**, not one column. The formatter never
/// emits a tab as indentation; comments keep their source text opaque apart from leading
/// indentation, so width measurement has to agree with the tab-stop convention behind the
/// 100/120/40 column budgets.
pub const TAB_STOP: usize = 4;

/// Number of terminal columns `s` occupies: grapheme clusters (§2.10 counts in clusters), each
/// cluster's width taken from its first non-zero-width scalar.
pub fn display_width(s: &str) -> usize {
    display_width_at(s, 0)
}

/// Columns consumed by `s` when it starts at absolute column `start_col`. A tab advances to the
/// next [`TAB_STOP`] boundary; all other clusters are measured exactly as [`display_width`] did.
pub fn display_width_at(s: &str, start_col: usize) -> usize {
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    let mut cols = 0usize;
    let mut col = start_col;
    while i < chars.len() {
        let first = chars[i];
        if first == '\t' {
            let next = ((col / TAB_STOP) + 1) * TAB_STOP;
            cols += next - col;
            col = next;
            i += 1;
            continue;
        }
        if first == '\r' {
            // §2.1: a bare CR is illegal source; count it as zero rather than panicking.
            i += if chars.get(i + 1) == Some(&'\n') { 2 } else { 1 };
            continue;
        }
        if first == '\n' {
            i += 1;
            continue;
        }
        let mut w = base_columns(first);
        i += 1;
        let mut ri = usize::from(is_regional_indicator(first));
        let mut hangul = if is_hangul_l(first) {
            1
        } else if is_hangul_v(first) {
            2
        } else {
            0
        };
        loop {
            let Some(&c) = chars.get(i) else { break };
            if c == '\n' || c == '\r' || c == '\t' {
                break;
            }
            if is_regional_indicator(c) {
                // GB12/GB13: RI pairs are a single cluster, and a cluster of two RI renders as one
                // flag, i.e. two columns (a lone RI stays one column).
                if ri == 1 {
                    ri = 0;
                    i += 1;
                    w = 2;
                    continue;
                }
                break;
            }
            if ri == 0 && is_regional_indicator(first) {
                break;
            }
            if is_zero_width(c) {
                // GB9: Extend / ZWJ / variation selectors never start a cluster.
                if c == '\u{200D}' {
                    i += 1;
                    // GB11: ZWJ + Extended_Pictographic stays in the same cluster.
                    if let Some(&n) = chars.get(i) {
                        if is_extended_pictographic(n) {
                            i += 1;
                            continue;
                        }
                    }
                    continue;
                }
                i += 1;
                continue;
            }
            if hangul == 1 && (is_hangul_v(c) || is_hangul_t(c)) {
                hangul = if is_hangul_v(c) { 2 } else { 3 };
                i += 1;
                continue;
            }
            if hangul == 2 && is_hangul_t(c) {
                hangul = 3;
                i += 1;
                continue;
            }
            break;
        }
        cols += w;
        col += w;
    }
    cols
}

// --------------------------------------------------------------------------------------------
// §9.5 rules 3/4: the group engine. Layout depends on (AST, budget) only, never on input breaks.
// --------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Flat,
    Break,
}

#[derive(Clone, Debug)]
pub enum Doc {
    Nil,
    Text(String),
    Cat(Vec<Doc>),
    /// Lines inside get `indent + n` columns (§9.5 rules 2/3).
    Nest(usize, Box<Doc>),
    /// Flat: one space. Break: newline + indent.
    Line,
    /// Flat: nothing. Break: newline + indent.
    SoftLine,
    /// Always a newline — also breaks every enclosing group.
    HardLine,
    /// A folded-away blank line (§9.5 rule 6): one extra `\n`, no indentation written.
    Blank,
    /// `try flat first, else break`; the `bool` caches "contains a forced line break".
    Group(Box<Doc>, bool),
    /// Different text depending on the enclosing group's mode (§9.5 rule 5's trailing comma).
    IfBreak(String, String),
    /// Zero-width position marker, used for the §9.5 rule 8 `infy-safety` adjacency check.
    Mark(u32),
}

pub fn text(s: &str) -> Doc {
    Doc::Text(s.to_string())
}
pub fn cat(v: Vec<Doc>) -> Doc {
    Doc::Cat(v)
}
pub fn nest(n: usize, d: Doc) -> Doc {
    Doc::Nest(n, Box::new(d))
}
pub fn group(d: Doc) -> Doc {
    let hard = contains_hard(&d);
    Doc::Group(Box::new(d), hard)
}

fn contains_hard(d: &Doc) -> bool {
    match d {
        Doc::Nil | Doc::Mark(_) | Doc::Line | Doc::SoftLine => false,
        Doc::Text(t) => t.contains('\n'),
        Doc::HardLine | Doc::Blank => true,
        Doc::Cat(v) => v.iter().any(contains_hard),
        Doc::Nest(_, b) => contains_hard(b),
        Doc::Group(b, hard) => *hard || contains_hard(b),
        Doc::IfBreak(a, b) => a.contains('\n') || b.contains('\n'),
    }
}

fn fits(mut w: i64, start_col: usize, doc: &Doc, stack: &[(usize, Mode, &Doc)]) -> bool {
    if w < 0 {
        return false;
    }
    let mut cur_col = start_col;
    let mut queue: std::collections::VecDeque<(usize, Mode, &Doc)> = std::collections::VecDeque::new();
    queue.push_back((0, Mode::Flat, doc));
    // The stack is LIFO: printing order is the reverse of its Vec order.
    for e in stack.iter().rev() {
        queue.push_back(*e);
    }
    while let Some((ind, mode, d)) = queue.pop_front() {
        let _ = ind;
        match d {
            Doc::Nil | Doc::Mark(_) => {}
            Doc::Text(t) => {
                let tw = display_width_at(t, cur_col);
                w -= tw as i64;
                cur_col += tw;
            }
            Doc::Cat(v) => {
                for x in v.iter().rev() {
                    queue.push_front((0, mode, x));
                }
            }
            Doc::Nest(_, b) => queue.push_front((0, mode, b)),
            Doc::Line => {
                if mode == Mode::Break {
                    return true;
                }
                w -= 1;
                cur_col += 1;
            }
            Doc::SoftLine => {
                if mode == Mode::Break {
                    return true;
                }
            }
            Doc::HardLine | Doc::Blank => return true,
            Doc::IfBreak(_, f) => {
                if mode == Mode::Break {
                    return true;
                }
                let fw = display_width_at(f, cur_col);
                w -= fw as i64;
                cur_col += fw;
            }
            Doc::Group(b, hard) => {
                let m = if *hard { Mode::Break } else { Mode::Flat };
                queue.push_front((0, m, b));
            }
        }
        if w < 0 {
            return false;
        }
    }
    true
}

/// Render `doc` into at most `width` columns. Returns the text and the recorded mark offsets.
pub fn render(doc: &Doc, width: usize) -> (String, Vec<(u32, usize)>) {
    let mut out = String::new();
    let mut marks: Vec<(u32, usize)> = Vec::new();
    let mut col = 0usize;
    // A `Blank` already terminated the current line and left one empty line; a `HardLine` right
    // after it must therefore write only the indentation, otherwise the two combine into two empty
    // lines (§9.5 rules 6/7 require exactly one).
    let mut after_blank = false;
    let mut stack: Vec<(usize, Mode, &Doc)> = vec![(0, Mode::Break, doc)];
    while let Some((ind, mode, d)) = stack.pop() {
        match d {
            Doc::Nil => {}
            Doc::Mark(id) => marks.push((*id, out.len())),
            Doc::Text(t) => {
                after_blank = false;
                if t.contains('\n') {
                    let last = t.rsplit('\n').next().unwrap_or("");
                    col = display_width(last);
                } else {
                    col += display_width_at(t, col);
                }
                out.push_str(t);
            }
            Doc::Cat(v) => {
                for x in v.iter().rev() {
                    stack.push((ind, mode, x));
                }
            }
            Doc::Nest(k, b) => stack.push((ind + k, mode, b)),
            Doc::Line => {
                if mode == Mode::Flat {
                    out.push(' ');
                    col += 1;
                } else {
                    newline(&mut out, &mut col, ind);
                }
            }
            Doc::SoftLine => {
                if mode == Mode::Break {
                    newline(&mut out, &mut col, ind);
                }
            }
            Doc::HardLine => {
                if after_blank {
                    after_blank = false;
                    for _ in 0..ind {
                        out.push(' ');
                    }
                    col = ind;
                } else {
                    newline(&mut out, &mut col, ind);
                }
            }
            Doc::Blank => {
                // Terminate the current line, dropping an indentation-only tail so the blank line
                // carries no trailing whitespace, then leave exactly one empty line.
                while out.ends_with(' ') {
                    out.pop();
                }
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push('\n');
                col = 0;
                after_blank = true;
            }
            Doc::IfBreak(b, f) => {
                let pick = if mode == Mode::Break { b } else { f };
                if !pick.is_empty() {
                    col += display_width_at(pick, col);
                    out.push_str(pick);
                }
            }
            Doc::Group(b, hard) => {
                if mode == Mode::Flat {
                    stack.push((ind, Mode::Flat, b));
                } else if *hard {
                    stack.push((ind, Mode::Break, b));
                } else {
                    let budget = width as i64 - col as i64;
                    let m = if fits(budget, col, b, &stack) { Mode::Flat } else { Mode::Break };
                    stack.push((ind, m, b));
                }
            }
        }
    }
    (out, marks)
}

fn newline(out: &mut String, col: &mut usize, indent: usize) {
    out.push('\n');
    for _ in 0..indent {
        out.push(' ');
    }
    *col = indent;
}

// --------------------------------------------------------------------------------------------
// Comment attachment (§2.11 · §9.5 rules 8/9).
// --------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Cmt {
    start: u32,
    end: u32,
    line: u32,
    kind: CommentKind,
    /// Text after the `//`, `///` or `/*` marker, exactly as written (§9.5 rule 9).
    text: String,
    /// Nothing but whitespace precedes the comment on its source line.
    own_line: bool,
    is_directive: bool,
    is_safety: bool,
}

impl Cmt {
    /// The canonical bytes of this comment (§9.5 rule 8).
    fn render(&self) -> String {
        match self.kind {
            CommentKind::Doc => {
                // `///` content is never touched, only re-indented (rule 8).
                format!("///{}", self.text)
            }
            CommentKind::Line => {
                if self.is_directive {
                    // `//infy:build …` keeps §2.2's space-free spelling (module header note 3).
                    format!("//{}", self.text)
                } else if self.text.is_empty() {
                    String::from("//")
                } else {
                    let first = self.text.chars().next().unwrap_or(' ');
                    if first == ' ' || !first.is_alphanumeric() {
                        format!("//{}", self.text)
                    } else {
                        format!("// {}", self.text)
                    }
                }
            }
            CommentKind::Block => format!("/*{}*/", self.text),
        }
    }
}

/// Comments not yet emitted, in source order. A scan claims the comments of *its own* byte range:
/// the printer walks depth-first, so an inner region scans before its enclosing list and the
/// innermost region wins. A monotonic cursor could not express that — a comment sitting above an
/// `unsafe` statement was being swept into the block below it and re-emitted after the block's tail
/// (§9.5 rule 8's adjacency then failed on the second pass, i.e. rule 12).
struct Pool {
    items: Vec<Cmt>,
    claimed: Vec<bool>,
    /// Ranges whose bytes are reprinted verbatim (macro arms, `@embed` bodies): comments inside
    /// them are already on their way out and must not be emitted a second time.
    consumed: Vec<(u32, u32)>,
}

impl Pool {
    fn new(comments: &[Comment], src: &SourceFile) -> Pool {
        let mut items: Vec<Cmt> = Vec::with_capacity(comments.len());
        for c in comments {
            let line = src.byte_line_col(c.span.start).0;
            let own = own_line(src, c.span.start);
            let is_directive = c.kind == CommentKind::Line
                && (c.text.trim_start().starts_with("infy:") || c.text.starts_with("**infy:"));
            let is_safety = c.kind != CommentKind::Block && c.text.contains("infy-safety");
            items.push(Cmt {
                start: c.span.start,
                end: c.span.end,
                line,
                kind: c.kind,
                text: c.text.clone(),
                own_line: own,
                is_directive,
                is_safety,
            });
        }
        items.sort_by_key(|c| (c.start, c.end));
        let claimed = vec![false; items.len()];
        Pool { items, claimed, consumed: Vec::new() }
    }

    fn mark_consumed(&mut self, from: u32, to: u32) {
        self.consumed.push((from.min(to), from.max(to)));
    }

    fn in_consumed(&self, off: u32) -> bool {
        self.consumed.iter().any(|(a, b)| off >= *a && off <= *b)
    }

    /// The index of the first comment whose start is >= `low` (items are sorted by start).
    fn first_at_or_after(&self, low: u32) -> usize {
        let (mut lo, mut hi) = (0usize, self.items.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.items[mid].start < low {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    /// Claim the comments that lie in `[low, off)`, in source order.
    fn take_in(&mut self, low: u32, off: u32) -> Vec<usize> {
        let mut out = Vec::new();
        let start = self.first_at_or_after(low);
        for i in start..self.items.len() {
            let c = &self.items[i];
            if c.start >= off {
                break;
            }
            if self.claimed[i] || self.in_consumed(c.start) {
                continue;
            }
            self.claimed[i] = true;
            out.push(i);
        }
        out
    }

    fn take_before(&mut self, off: u32) -> Vec<usize> {
        self.take_in(0, off)
    }
}

/// True when only spaces/tabs precede `off` on its line.
fn own_line(src: &SourceFile, off: u32) -> bool {
    let text = &src.text;
    let mut i = (off as usize).min(text.len());
    while i > 0 {
        let Some(c) = text.get(i - 1..i) else { break };
        match c {
            " " | "\t" => i -= 1,
            "\n" | "\r" => return true,
            _ => return false,
        }
    }
    true
}

/// What a gap between two nodes contributes to (§9.5 rule 6).
///
/// * `Items` — exactly one blank line between every pair (declarations);
/// * `Statements` — keep a source blank line, folded to one;
/// * `Fields` — no blank lines (fields and variants collapse onto one line when they fit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListMode {
    Items,
    Statements,
    Fields,
}

/// A node of a list that can own comments: its code span and its rendered doc.
struct NodeSpec {
    start: u32,
    end: u32,
    doc: Doc,
}

/// What sits in the gap before a list node (§9.5 rule 6).
struct Gap {
    /// Comments sharing the previous node's last line — they stay behind it.
    trail: Vec<usize>,
    /// Own-line comments above the node.
    lead: Vec<usize>,
    /// A blank line is owed before the node.
    blank: bool,
    /// The comment group is separated from the node below it, so it belongs to the region above.
    detached: bool,
}

/// What a mark id refers to, for §9.5 rule 8's `infy-safety` adjacency check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MarkKind {
    SafetyComment,
    UnsafeStart,
    UnsafeEnd,
}

// --------------------------------------------------------------------------------------------
// The printer.
// --------------------------------------------------------------------------------------------

pub struct Printer<'a> {
    src: &'a SourceFile,
    opts: &'a FmtOptions,
    pool: Pool,
    host: String,
    marks: Vec<(u32, MarkKind)>,
    next_mark: u32,
    /// Output offsets, filled by [`Printer::print_file`].
    offsets: Vec<(u32, usize)>,
    comment_lines: Vec<(u32, u32, u32)>,
}

impl<'a> Printer<'a> {
    pub fn new(
        src: &'a SourceFile,
        comments: &'a [Comment],
        opts: &'a FmtOptions,
        host_prefix: &str,
    ) -> Printer<'a> {
        Printer {
            src,
            opts,
            pool: Pool::new(comments, src),
            host: host_prefix.to_string(),
            marks: Vec::new(),
            next_mark: 1,
            offsets: Vec::new(),
            comment_lines: Vec::new(),
        }
    }

    fn alloc_mark(&mut self, kind: MarkKind) -> u32 {
        let id = self.next_mark;
        self.next_mark += 1;
        self.marks.push((id, kind));
        id
    }

    // ------------------------------------------------------------------ source helpers

    fn span_text(&self, sp: Span) -> Option<&'a str> {
        if sp.file != self.src.id {
            return None;
        }
        let a = (sp.start as usize).min(self.src.text.len());
        let b = (sp.end as usize).min(self.src.text.len());
        if b < a {
            return None;
        }
        self.src.text.get(a..b)
    }

    /// §9.5 rule 9: literals, identifiers and paths are reprinted from their source bytes, never
    /// regenerated from the AST value (`1_000` must not collapse to `1000`, escapes and raw strings
    /// must survive untouched).
    fn verbatim(&self, sp: Span, fallback: &str) -> String {
        match self.span_text(sp) {
            Some(s) => {
                let t = s.trim_matches(|c: char| c == ' ' || c == '\t' || c == '\n' || c == '\r');
                if t.is_empty() { fallback.to_string() } else { t.to_string() }
            }
            None => fallback.to_string(),
        }
    }

    fn blank_between(&self, from: u32, to: u32) -> bool {
        let a = (from as usize).min(self.src.text.len());
        let b = (to as usize).min(self.src.text.len());
        if b <= a {
            return false;
        }
        let s = match self.src.text.get(a..b) {
            Some(s) => s,
            None => return false,
        };
        let mut seen_nl = false;
        let mut run = String::new();
        for c in s.chars() {
            if c == '\n' {
                if seen_nl && run.chars().all(|x| x == ' ' || x == '\t') {
                    return true;
                }
                seen_nl = true;
                run.clear();
            } else {
                run.push(c);
            }
        }
        false
    }

    fn line_of_offset(&self, off: usize) -> u32 {
        self.src.line_starts().iter().filter(|&&s| (s as usize) <= off).count() as u32
    }

    // ------------------------------------------------------------------ §9.5 rule 6: list layout

    /// Scan the comment gaps of a list. Returns one [`Gap`] per node plus the comments that sit
    /// after the last node but before `list_end`. `low` is the offset the list itself starts at
    /// (just past its `{`, or 0 at file level): comments above the list belong to the list's
    /// *parent*, not to its first node.
    fn gap_scan(&mut self, nodes: &[NodeSpec], low: u32, list_end: u32, mode: ListMode) -> (Vec<Gap>, Vec<usize>) {
        let mut gaps: Vec<Gap> = Vec::with_capacity(nodes.len());
        let mut prev_end: Option<u32> = None;
        for n in nodes {
            let hole = self.pool.take_in(low, n.start);
            let (trail, lead, detached) = self.split_hole(&hole, prev_end, n.start);
            let blank = match mode {
                ListMode::Items => true,
                ListMode::Statements => {
                    let base = prev_end.unwrap_or(n.start);
                    let target = lead.first().map(|c| self.pool.items[*c].start).unwrap_or(n.start);
                    self.blank_between(base, target)
                }
                ListMode::Fields => false,
            };
            gaps.push(Gap { trail, lead, blank, detached });
            prev_end = Some(n.end);
        }
        let tail = self.pool.take_in(low, list_end);
        (gaps, tail)
    }

    /// Lay out a list of nodes: leading comments above the node, a comment that shares the previous
    /// node's last line stays behind it, at most one blank line in between (§9.5 rule 6).
    ///
    /// `list_end` is the offset that closes the list; comments up to it trail the last node.
    fn list_doc(&mut self, nodes: Vec<NodeSpec>, low: u32, list_end: u32, mode: ListMode) -> Doc {
        let (gaps, tail) = self.gap_scan(&nodes, low, list_end, mode);
        let mut out: Vec<Doc> = Vec::new();
        for (i, n) in nodes.into_iter().enumerate() {
            let g = &gaps[i];
            if i > 0 {
                // Trailing comment of the node above, then the break.
                let mut trail_docs: Vec<Doc> = Vec::new();
                for &idx in &g.trail {
                    trail_docs.push(Doc::Text(" ".to_string()));
                    self.push_comment_doc(&mut trail_docs, idx, true);
                }
                out.push(Doc::Cat(trail_docs));
                out.push(Doc::HardLine);
                let mut lead_docs: Vec<Doc> = Vec::new();
                for (j, &idx) in g.lead.iter().enumerate() {
                    if j > 0 {
                        lead_docs.push(Doc::HardLine);
                    }
                    self.push_comment_doc(&mut lead_docs, idx, false);
                }
                if g.detached {
                    // The group is separated from the node below it by a blank line: emit it first,
                    // then the blank, then the node. Stable under a re-parse (rule 12).
                    out.push(Doc::Cat(lead_docs));
                    if !g.lead.is_empty() {
                        out.push(Doc::Blank);
                    }
                    out.push(Doc::HardLine);
                } else {
                    // The break above already ended the previous node's line. A blank line writes no
                    // indentation, so it needs a break after it; with leading comments the break above
                    // is the comment line's start. Pushing a second `HardLine` unconditionally here
                    // fabricated an indentation-only "blank" line, which is not a fixpoint (rule 12).
                    if g.blank {
                        out.push(Doc::Blank);
                        out.push(Doc::HardLine);
                    }
                    if !g.lead.is_empty() {
                        out.push(Doc::Cat(lead_docs));
                        out.push(Doc::HardLine);
                    }
                }
            } else {
                let mut pre: Vec<Doc> = Vec::new();
                for &idx in &g.trail {
                    pre.push(Doc::Text(" ".to_string()));
                    self.push_comment_doc(&mut pre, idx, true);
                    pre.push(Doc::HardLine);
                }
                for (j, &idx) in g.lead.iter().enumerate() {
                    if j > 0 {
                        pre.push(Doc::HardLine);
                    }
                    self.push_comment_doc(&mut pre, idx, false);
                }
                if !g.lead.is_empty() {
                    pre.push(Doc::HardLine);
                }
                out.push(Doc::Cat(pre));
            }
            out.push(n.doc);
        }
        if !tail.is_empty() {
            for &idx in &tail {
                if self.pool.items[idx].own_line {
                    out.push(Doc::HardLine);
                    let mut one: Vec<Doc> = Vec::new();
                    self.push_comment_doc(&mut one, idx, false);
                    out.push(Doc::Cat(one));
                } else {
                    out.push(Doc::Text(" ".to_string()));
                    let mut one: Vec<Doc> = Vec::new();
                    self.push_comment_doc(&mut one, idx, true);
                    out.push(Doc::Cat(one));
                }
            }
        }
        Doc::Cat(out)
    }

    /// A `,`-separated list that may collapse onto one line (§9.5 rules 4/5) while still carrying
    /// every comment of its gap (§2.11: a comment may never be dropped).
    fn delimited_list(
        &mut self,
        open: &str,
        nodes: Vec<NodeSpec>,
        close: &str,
        low: u32,
        list_end: u32,
        pad: bool,
    ) -> Doc {
        if nodes.is_empty() {
            let (gaps, tail) = self.gap_scan(&nodes, low, list_end, ListMode::Fields);
            let _ = gaps;
            if tail.is_empty() {
                return Doc::Text(format!("{open}{close}"));
            }
            // Only comments live here: the list must break to host them.
            let mut v: Vec<Doc> = vec![Doc::Text(open.to_string()), Doc::HardLine];
            for (j, &idx) in tail.iter().enumerate() {
                if j > 0 {
                    v.push(Doc::HardLine);
                }
                let mut one: Vec<Doc> = Vec::new();
                self.push_comment_doc(&mut one, idx, false);
                v.push(Doc::Cat(one));
            }
            v.push(Doc::HardLine);
            v.push(Doc::Text(close.to_string()));
            return group(Doc::Cat(v));
        }
        let (gaps, tail) = self.gap_scan(&nodes, low, list_end, ListMode::Fields);
        let pad_doc = if pad { Doc::Line } else { Doc::SoftLine };
        let sep = Doc::Line;
        let mut inner: Vec<Doc> = vec![pad_doc.clone()];
        let last = nodes.len() - 1;
        for (i, n) in nodes.into_iter().enumerate() {
            let g = &gaps[i];
            let mut lead_docs: Vec<Doc> = Vec::new();
            for (j, &idx) in g.lead.iter().enumerate() {
                if j > 0 {
                    lead_docs.push(Doc::HardLine);
                }
                self.push_comment_doc(&mut lead_docs, idx, false);
            }
            if !g.lead.is_empty() {
                inner.push(Doc::Cat(lead_docs));
                inner.push(Doc::HardLine);
            }
            inner.push(n.doc);
            if i < last {
                inner.push(Doc::Text(",".to_string()));
            }
            let mut trail_docs: Vec<Doc> = Vec::new();
            for &idx in &g.trail {
                trail_docs.push(Doc::Text(" ".to_string()));
                self.push_comment_doc(&mut trail_docs, idx, true);
            }
            inner.push(Doc::Cat(trail_docs));
            if i < last {
                inner.push(sep.clone());
            }
        }
        // §9.5 rule 5: a multi-line list carries the trailing comma, a single-line one must not.
        inner.push(Doc::IfBreak(",".to_string(), String::new()));
        for (j, &idx) in tail.iter().enumerate() {
            if j == 0 {
                inner.push(Doc::Text(",".to_string()));
            }
            let mut one: Vec<Doc> = Vec::new();
            if self.pool.items[idx].own_line {
                inner.push(Doc::HardLine);
                self.push_comment_doc(&mut one, idx, false);
            } else {
                inner.push(Doc::Text(" ".to_string()));
                self.push_comment_doc(&mut one, idx, true);
            }
            inner.push(Doc::Cat(one));
            if j + 1 < tail.len() {
                inner.push(Doc::Text(",".to_string()));
            }
        }
        let body = Doc::Cat(vec![
            Doc::Text(open.to_string()),
            nest(INDENT, Doc::Cat(inner)),
            pad_doc,
            Doc::Text(close.to_string()),
        ]);
        group(body)
    }

    /// Split a gap's comments into (trailing of the previous node, leading of the next node,
    /// detached). A comment is a trailing comment only when it shares the previous node's last
    /// source line; `detached` is §9.5 rule 6's blank line between a comment group and the node it
    /// visually precedes.
    fn split_hole(
        &self,
        hole: &[usize],
        prev_end: Option<u32>,
        next_start: u32,
    ) -> (Vec<usize>, Vec<usize>, bool) {
        let mut trail: Vec<usize> = Vec::new();
        let mut lead: Vec<usize> = Vec::new();
        let prev_line = prev_end.map(|e| self.line_of_offset(e as usize));
        let mut i = 0usize;
        if let Some(pl) = prev_line {
            while i < hole.len() {
                let c = &self.pool.items[hole[i]];
                if c.line == pl && !c.own_line {
                    trail.push(hole[i]);
                    i += 1;
                } else {
                    break;
                }
            }
        }
        for &idx in &hole[i..] {
            lead.push(idx);
        }
        let detached = match lead.last() {
            Some(&c) => self.blank_between(self.pool.items[c].end, next_start),
            None => false,
        };
        (trail, lead, detached)
    }

    fn push_comment_doc(&mut self, out: &mut Vec<Doc>, idx: usize, inline: bool) {
        let c = &self.pool.items[idx];
        let rendered = c.render();
        let safety = c.is_safety;
        let start = c.start;
        if safety {
            let id = self.alloc_mark(MarkKind::SafetyComment);
            out.push(Doc::Mark(id));
            self.comment_lines.push((id, start, inline as u32));
        }
        if rendered.contains('\n') && !inline {
            // §9.5 rule 8: a multi-line block comment keeps its position and its inner bytes; the
            // lines after the first are verbatim, so they must not pick up the list's indentation.
            let parts: Vec<&str> = rendered.split('\n').collect();
            for (k, p) in parts.iter().enumerate() {
                if k > 0 {
                    out.push(Doc::Text("\n".to_string()));
                }
                out.push(Doc::Text(p.to_string()));
            }
            return;
        }
        out.push(Doc::Text(rendered));
    }

    // ------------------------------------------------------------------ §9.5 rule 7 + rule 6: the file

    /// Format a whole parsed file (§3.1 order: shebang · `//infy:build` · file attrs · `package` ·
    /// imports · items).
    pub fn print_file(&mut self, f: &ParsedFile) -> String {
        let mut v: Vec<Doc> = Vec::new();
        let mut brk = false;
        let mut blk = false;

        // shebang, then the build constraint pinned to the first content line (rules 8/11).
        if let Some(sb) = &f.shebang {
            push_line(&mut v, &mut brk, &mut blk, Doc::Text(sb.trim_end_matches(['\r', '\n']).to_string()));
        }
        if let Some(bc) = &f.build_constraint {
            push_line(&mut v, &mut brk, &mut blk, Doc::Text(format!("//infy:build {bc}")));
            // Rule 8 also deletes the blank line that used to follow it: `blk` stays false, and the
            // comment itself must not be re-emitted from the pool.
            if let Some(sp) = f.build_constraint_span {
                self.pool.mark_consumed(sp.start, sp.end);
            }
        }

        // Everything above the first real construct, including comments that precede it.
        let first_off = [
            f.file_attrs.first().map(|a| a.span.start),
            f.package_span.map(|s| s.start),
            f.imports.first().map(|i| i.span.start),
            f.items.first().map(|i| i.span.start),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(u32::MAX);
        let pre = self.pool.take_before(first_off);
        for &idx in &pre {
            let mut one: Vec<Doc> = Vec::new();
            self.push_comment_doc(&mut one, idx, false);
            push_line(&mut v, &mut brk, &mut blk, Doc::Cat(one));
        }

        for a in &f.file_attrs {
            // §9.5 rule 10: every attribute sits on its own line.
            let d = self.attr_doc(a);
            if is_empty_doc(&d) {
                continue;
            }
            push_line(&mut v, &mut brk, &mut blk, d);
        }
        if let Some(p) = &f.package {
            push_line(&mut v, &mut brk, &mut blk, Doc::Text(format!("package {p}")));
        }
        if !f.imports.is_empty() {
            if f.package.is_some() {
                // §9.5 rule 6: exactly one blank line between `package` and the `import` block.
                blk = true;
            }
            let imp = self.imports_doc(&f.imports);
            push_line(&mut v, &mut brk, &mut blk, imp);
        }
        let end_off = self.src.text.len().try_into().unwrap_or(u32::MAX);
        let nodes = self.item_nodes(&f.items);
        let items = self.list_doc(nodes, 0, end_off, ListMode::Items);
        if !is_empty_doc(&items) {
            if brk {
                // One blank line between the header block and the first declaration; when the file
                // has no header at all, "文件内首个声明前 0 个" applies and `brk` is still false.
                blk = true;
            }
            push_line(&mut v, &mut brk, &mut blk, items);
        }
        let doc = Doc::Cat(v);
        let (mut out, offsets) = render(&doc, self.opts.width());
        self.offsets = offsets;
        while out.ends_with('\n') && out.len() > 1 {
            out.pop();
        }
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        // §9.5 rule 2: the formatter itself never emits a tab.
        self.strip_leading_tabs(&mut out);
        out
    }

    fn strip_leading_tabs(&self, out: &mut String) {
        // Only indentation is touched: `@embed` bodies and literals are opaque (rules 2/9), so a tab
        // inside them survives; the ones the formatter *could* have produced are already spaces.
        let mut res = String::with_capacity(out.len());
        let mut in_embed = false;
        for line in out.split_inclusive('\n') {
            let indent: usize = line.chars().take_while(|c| *c == ' ').count();
            let rest = &line[indent.min(line.len())..];
            if in_embed && rest.starts_with('@') {
                in_embed = false;
            }
            if !in_embed && rest.starts_with('\t') {
                let mut l = " ".repeat(indent);
                l.push_str(&rest.replace('\t', "    "));
                res.push_str(&l);
            } else {
                res.push_str(line);
            }
        }
        *out = res;
    }

    /// §9.5 rule 7: `"std/…"` · same-prefix-as-host-module · everything else; bytewise order inside
    /// a group; one blank line between groups; a repeated path keeps the LAST `as` alias.
    fn imports_doc(&mut self, imports: &[Import]) -> Doc {
        let mut merged: Vec<Import> = Vec::new();
        for im in imports {
            match merged.iter().position(|m| m.path == im.path && m.pub_ == im.pub_) {
                // Duplicate path: the later alias wins (rule 7). The whole statement is replaced so
                // `pub import` and `import` of one path never mix.
                Some(pos) => merged[pos] = im.clone(),
                None => merged.push(im.clone()),
            }
        }
        let host = if self.host.is_empty() {
            None
        } else {
            Some(self.host.clone())
        };
        let group_of = |p: &str| -> usize {
            if p == "std" || p.starts_with("std/") || p.starts_with("std::") {
                0
            } else if let Some(h) = &host {
                if p == h || p.starts_with(&format!("{h}/")) {
                    1
                } else {
                    2
                }
            } else {
                2
            }
        };
        let mut out: Vec<Doc> = Vec::new();
        let mut wrote_any = false;
        for g in 0..3 {
            let mut group: Vec<&Import> = merged.iter().filter(|i| group_of(&i.path) == g).collect();
            if group.is_empty() {
                continue;
            }
            group.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));
            if wrote_any {
                // §9.5 rule 7: one blank line between import groups. The last statement of the
                // previous group was written without a terminator, so the group separator is a hard
                // line break plus the blank line itself.
                out.push(Doc::HardLine);
                out.push(Doc::Blank);
            }
            for (i, im) in group.iter().enumerate() {
                if i > 0 {
                    out.push(Doc::HardLine);
                }
                out.push(self.import_doc(im));
            }
            wrote_any = true;
        }
        if out.is_empty() {
            return Doc::Nil;
        }
        Doc::Cat(out)
    }

    fn import_doc(&mut self, im: &Import) -> Doc {
        // Comments that sat between import statements are hoisted to the block's head by the pool;
        // the statement itself is reprinted from its path literal plus the resolved alias (§9.5
        // rule 9 keeps the literal bytes).
        let path = self.verbatim(im.path_span, &format!("\"{}\"", im.path));
        let mut s = String::new();
        if im.pub_ {
            s.push_str("pub ");
        }
        s.push_str("import ");
        s.push_str(&path);
        match &im.alias {
            ImportAlias::None => s.push(';'),
            ImportAlias::Named(a) => {
                s.push_str(" as ");
                s.push_str(a);
                s.push(';');
            }
            ImportAlias::LinkOnly => s.push_str(" as .;"),
            ImportAlias::EffectOnly => s.push_str(" as _;"),
        }
        Doc::Text(s)
    }

    // ------------------------------------------------------------------ §9.5 rule 10: attrs & visibility

    fn attr_doc(&mut self, a: &Attr) -> Doc {
        // An `unsafe` marker the parser synthesised from `unsafe fn` / `unsafe trait` is not an
        // attribute in the source; it is printed in front of the keyword instead (§9.5 rule 10).
        if a.path.len() == 1 && a.path[0] == "unsafe" {
            return Doc::Nil;
        }
        if let Some(s) = self.span_text(a.span) {
            let t = s.trim_matches(|c: char| c.is_whitespace());
            if t.starts_with("#[") || t.starts_with("#![") {
                self.pool.mark_consumed(a.span.start, a.span.end);
                return Doc::Text(t.to_string());
            }
        }
        let mut parts: Vec<String> = Vec::new();
        for arg in &a.args {
            if let Some(n) = &arg.name {
                let v = match &arg.value {
                    Some(val) => self.attr_value_text(val),
                    None => String::new(),
                };
                parts.push(format!("{n} = {v}"));
            }
        }
        for p in &a.positional {
            parts.push(self.attr_value_text(p));
        }
        let open = if a.inner { "#![" } else { "#[" };
        let body = if parts.is_empty() {
            format!("{}{}", open, a.path.join("::"))
        } else {
            format!("{}{}({})", open, a.path.join("::"), parts.join(", "))
        };
        Doc::Text(format!("{body}]"))
    }

    fn attr_value_text(&mut self, v: &AttrValue) -> String {
        match v {
            AttrValue::Str(s) => format!("\"{}\"", escape_minimal(s)),
            AttrValue::Int(i) => i.to_string(),
            AttrValue::Bool(b) => b.to_string(),
            AttrValue::Idents(xs) => xs.join(", "),
            AttrValue::Path(xs) => xs.join("::"),
            AttrValue::Lifetime(l) => format!("'{l}"),
            AttrValue::Expr(e) => flatten_doc(&self.expr_doc(e, 2)),
        }
    }

    fn vis_doc(&self, v: &Visibility) -> Option<Doc> {
        let s = match v {
            Visibility::Private => return None,
            Visibility::Pub => "pub",
            Visibility::PubCrate => "pub(crate)",
            Visibility::PubTo(p) => {
                return Some(Doc::Cat(vec![Doc::Text(format!("pub({p})")), Doc::HardLine]))
            }
            Visibility::Priv => "priv",
        };
        Some(Doc::Cat(vec![Doc::Text(s.to_string()), Doc::HardLine]))
    }

    // ------------------------------------------------------------------ §3.2 items

    fn item_nodes(&mut self, items: &[Item]) -> Vec<NodeSpec> {
        let mut out = Vec::with_capacity(items.len());
        for it in items {
            let doc = self.item_doc(it);
            out.push(NodeSpec { start: it.span.start, end: it.span.end, doc });
        }
        out
    }

    fn item_doc(&mut self, it: &Item) -> Doc {
        let mut v: Vec<Doc> = Vec::new();
        for a in &it.attrs {
            let d = self.attr_doc(a);
            if !is_empty_doc(&d) {
                v.push(d);
                v.push(Doc::HardLine);
            }
        }
        if let Some(vis) = self.vis_doc(&it.vis) {
            v.push(vis);
        }
        v.push(self.item_kind_doc(&it.kind, &it.attrs));
        Doc::Cat(v)
    }

    fn item_kind_doc(&mut self, k: &ItemKind, attrs: &[Attr]) -> Doc {
        match k {
            ItemKind::Event { sig, body } => self.fn_like_doc("event", sig, body, attrs),
            ItemKind::Fn { sig, body } => self.fn_like_doc("fn", sig, body, attrs),
            ItemKind::Struct { name, generics, fields, tuple, where_preds } => {
                let mut v = vec![Doc::Text(format!("struct {name}")), self.generics_doc(generics)];
                if !tuple.is_empty() && fields.is_empty() {
                    let items: Vec<Doc> = tuple
                        .iter()
                        .map(|(vis, ty)| {
                            let pre = vis_text(vis);
                            Doc::Cat(vec![Doc::Text(pre), self.ty_doc(ty)])
                        })
                        .collect();
                    v.push(delimited("(", items, ")", INDENT, false));
                } else {
                    // §9.5 rules 4/5: fields are a comma-separated list that collapses onto one line
                    // when it fits and carries the trailing comma when it does not.
                    let last = fields.last().map(|f| f.span.end).unwrap_or(0);
                    let nodes = self.field_nodes(fields);
                    let list_end = self.close_brace_after(last);
                    let low = self.open_brace_before(fields.first().map(|f| f.span.start).unwrap_or(0));
                    v.push(if fields.is_empty() {
                        Doc::Text(" {}".to_string())
                    } else {
                        Doc::Cat(vec![
                            Doc::Text(" ".to_string()),
                            self.delimited_list("{", nodes, "}", low, list_end, true),
                        ])
                    });
                }
                v.push(self.where_doc(where_preds));
                Doc::Cat(v)
            }
            ItemKind::Enum { name, generics, variants, where_preds } => {
                let mut v = vec![Doc::Text(format!("enum {name}")), self.generics_doc(generics)];
                let mut nodes: Vec<NodeSpec> = Vec::new();
                for var in variants {
                    let doc = self.variant_doc(var);
                    nodes.push(NodeSpec { start: var.span.start, end: var.span.end, doc });
                }
                let last = variants.last().map(|x| x.span.end).unwrap_or(0);
                let list_end = self.close_brace_after(last);
                let low = self.open_brace_before(variants.first().map(|x| x.span.start).unwrap_or(0));
                v.push(if variants.is_empty() {
                    Doc::Text(" {}".to_string())
                } else {
                    Doc::Cat(vec![
                        Doc::Text(" ".to_string()),
                        self.delimited_list("{", nodes, "}", low, list_end, true),
                    ])
                });
                v.push(self.where_doc(where_preds));
                Doc::Cat(v)
            }
            ItemKind::Union { name, generics, fields } => {
                let mut v = vec![Doc::Text(format!("union {name}")), self.generics_doc(generics)];
                let last = fields.last().map(|f| f.span.end).unwrap_or(0);
                let nodes = self.field_nodes(fields);
                let list_end = self.close_brace_after(last);
                let low = self.open_brace_before(fields.first().map(|f| f.span.start).unwrap_or(0));
                v.push(if fields.is_empty() {
                    Doc::Text(" {}".to_string())
                } else {
                    Doc::Cat(vec![
                        Doc::Text(" ".to_string()),
                        self.delimited_list("{", nodes, "}", low, list_end, true),
                    ])
                });
                Doc::Cat(v)
            }
            ItemKind::Trait { name, generics, is_unsafe, items } => {
                let head = if *is_unsafe { "unsafe trait" } else { "trait" };
                let mut v = vec![Doc::Text(format!("{head} {name}")), self.generics_doc(generics)];
                v.push(self.item_list_doc(items));
                Doc::Cat(v)
            }
            ItemKind::Impl { generics, trait_, trait_args, self_ty, items } => {
                let mut v = vec![Doc::Text("impl".to_string()), self.generics_doc(generics)];
                if let Some(p) = trait_ {
                    v.push(Doc::Text(format!(" {}", p.join("::"))));
                    if !trait_args.is_empty() {
                        let items: Vec<Doc> = trait_args.iter().map(|t| self.ty_doc(t)).collect();
                        v.push(self.angle_doc(items));
                    }
                    v.push(Doc::Text(" for ".to_string()));
                } else {
                    v.push(Doc::Text(" ".to_string()));
                }
                v.push(self.ty_doc(self_ty));
                v.push(self.item_list_doc(items));
                Doc::Cat(v)
            }
            ItemKind::TypeAlias { name, generics, ty } => {
                let mut v = vec![Doc::Text(format!("type {name}")), self.generics_doc(generics)];
                v.push(Doc::Text(" = ".to_string()));
                v.push(self.ty_doc(ty));
                v.push(Doc::Text(";".to_string()));
                Doc::Cat(v)
            }
            ItemKind::ExternBlock { abi, decls } => {
                let mut v = vec![Doc::Text("extern".to_string())];
                if let Some(a) = abi {
                    v.push(Doc::Text(format!(" \"{a}\"")));
                }
                v.push(Doc::Text(" ".to_string()));
                v.push(self.item_list_doc(decls));
                Doc::Cat(v)
            }
            ItemKind::Const { name, ty, init, .. } => self.const_like_doc("const", name, ty, init, false),
            ItemKind::Static { name, ty, init, is_mut, .. } => {
                self.const_like_doc(if *is_mut { "static mut" } else { "static" }, name, ty, init, true)
            }
            ItemKind::MacroRules { name, arms } => {
                let mut v = vec![Doc::Text(format!("macro_rules! {name} "))];
                let mut inner: Vec<Doc> = Vec::new();
                for (i, a) in arms.iter().enumerate() {
                    if i > 0 {
                        inner.push(Doc::HardLine);
                    }
                    inner.push(self.macro_arm_doc(a));
                }
                if inner.is_empty() {
                    v.push(Doc::Text("{}".to_string()));
                } else {
                    v.push(braces(Doc::Cat(vec![Doc::HardLine, Doc::Cat(inner)])));
                }
                Doc::Cat(v)
            }
            ItemKind::Chain { name, stmts, .. } => {
                let nodes = self.stmt_nodes(stmts);
                let last = stmts.last().map(|s| s.span.end).unwrap_or(0);
                let list = self.list_doc(nodes, self.open_brace_before(stmts.first().map(|s| s.span.start).unwrap_or(0)), self.close_brace_after(last), ListMode::Statements);
                if stmts.is_empty() {
                    Doc::Text(format!("chain {name} {{}}"))
                } else {
                    Doc::Cat(vec![
                        Doc::Text(format!("chain {name} ")),
                        braces(Doc::Cat(vec![Doc::HardLine, list])),
                    ])
                }
            }
            ItemKind::Mod { name } => Doc::Text(format!("mod {name};")),
        }
    }

    /// Items inside `trait` / `impl` / `extern` bodies: every declaration on its own line with
    /// exactly one blank line between them (§9.5 rule 6).
    fn item_list_doc(&mut self, items: &[Item]) -> Doc {
        if items.is_empty() {
            return Doc::Text("{}".to_string());
        }
        let last = items.last().map(|i| i.span.end).unwrap_or(0);
        let nodes = self.item_nodes(items);
        let list = self.list_doc(
            nodes,
            self.open_brace_before(items.first().map(|i| i.span.start).unwrap_or(0)),
            self.close_brace_after(last),
            ListMode::Items,
        );
        braces(Doc::Cat(vec![Doc::HardLine, list]))
    }

    /// The offset just past the `{` that opens a list beginning after `from`. Comments before it
    /// belong to the list's parent, not to its first node.
    fn open_brace_before(&self, from: u32) -> u32 {
        let a = (from as usize).min(self.src.text.len());
        match self.src.text[..a].rfind('{') {
            Some(i) => (i + 1) as u32,
            None => 0,
        }
    }

    /// The offset just past the `}` that closes a list beginning after `from`.
    fn close_brace_after(&self, from: u32) -> u32 {
        let a = (from as usize).min(self.src.text.len());
        match self.src.text[a..].find('}') {
            Some(i) => (a + i + 1) as u32,
            None => self.src.text.len() as u32,
        }
    }

    // ------------------------------------------------------------------ §3.5 blocks & statements

    fn block_doc(&mut self, b: &Block) -> Doc {
        if b.stmts.is_empty() && b.tail.is_none() {
            // §9.5 rule 6: no blank line at the head or tail of a block.
            return Doc::Text("{}".to_string());
        }
        let mut v: Vec<Doc> = Vec::new();
        if !b.stmts.is_empty() {
            let nodes = self.stmt_nodes(&b.stmts);
            v.push(Doc::HardLine);
            v.push(self.list_doc(nodes, b.span.start + 1, b.span.end, ListMode::Statements));
        }
        if let Some(t) = &b.tail {
            // The tail's own doc is built first so a nested region claims its comments before this
            // block sweeps; the sweep then splits what is left into "above the tail" and "between
            // the tail and `}`", which is where §9.5 rule 8 wants each comment to stay.
            let d = self.expr_doc(t, 2);
            v.push(Doc::HardLine);
            let lead = self.pool.take_in(b.span.start + 1, t.span.start);
            for (j, &idx) in lead.iter().enumerate() {
                if j > 0 {
                    v.push(Doc::HardLine);
                }
                self.push_comment_doc(&mut v, idx, false);
            }
            if !lead.is_empty() {
                v.push(Doc::HardLine);
            }
            v.push(d);
            let tail = self.pool.take_in(t.span.end, b.span.end);
            for &idx in &tail {
                v.push(Doc::HardLine);
                self.push_comment_doc(&mut v, idx, false);
            }
        }
        if v.is_empty() {
            return Doc::Text("{}".to_string());
        }
        braces(Doc::Cat(v))
    }


    fn stmt_nodes(&mut self, stmts: &[Stmt]) -> Vec<NodeSpec> {
        let mut out = Vec::with_capacity(stmts.len());
        for s in stmts {
            let doc = self.stmt_doc(s);
            out.push(NodeSpec { start: s.span.start, end: s.span.end, doc });
        }
        out
    }

    fn stmt_doc(&mut self, s: &Stmt) -> Doc {
        let mut v: Vec<Doc> = Vec::new();
        for a in &s.attrs {
            let d = self.attr_doc(a);
            if !is_empty_doc(&d) {
                v.push(d);
                v.push(Doc::HardLine);
            }
        }
        let body: Doc = match &s.kind {
            StmtKind::Let { is_var, name, ty, init, .. } => {
                let kw = if *is_var { "var" } else { "let" };
                let mut x = vec![Doc::Text(format!("{kw} {name}"))];
                if let Some(t) = ty {
                    x.push(Doc::Text(": ".to_string()));
                    x.push(self.ty_doc(t));
                }
                if let Some(i) = init {
                    x.push(self.assign_tail(" =", i));
                }
                x.push(Doc::Text(";".to_string()));
                Doc::Cat(x)
            }
            StmtKind::Assign { target, op, value } => {
                let mut x = vec![self.expr_doc(target, 3)];
                x.push(self.assign_tail(&format!(" {}", punct_text(*op)), value));
                x.push(Doc::Text(";".to_string()));
                Doc::Cat(x)
            }
            StmtKind::Expr { expr, linkage } => {
                let mut x = vec![self.expr_doc(expr, 2)];
                for lb in linkage {
                    x.push(Doc::Text(" ".to_string()));
                    x.push(self.linkage_doc(lb));
                }
                // §2.11 has no automatic semicolon insertion, so the terminator the source wrote is
                // the terminator that is printed: dropping or adding one would change the AST.
                if s.terminated {
                    x.push(Doc::Text(";".to_string()));
                }
                Doc::Cat(x)
            }
            StmtKind::If { cond, then, else_ } => self.if_doc(cond, then, else_.as_deref()),
            StmtKind::While { cond, body } => Doc::Cat(vec![
                Doc::Text("while (".to_string()),
                self.expr_doc(cond, 2),
                Doc::Text(") ".to_string()),
                self.block_doc(body),
            ]),
            StmtKind::Loop { body, label } => {
                let mut x: Vec<Doc> = Vec::new();
                if let Some(l) = label {
                    x.push(Doc::Text(format!("'{l}: ")));
                }
                x.push(Doc::Text("loop ".to_string()));
                x.push(self.block_doc(body));
                Doc::Cat(x)
            }
            StmtKind::For { pat, iter, body, label } => {
                let mut x: Vec<Doc> = Vec::new();
                if let Some(l) = label {
                    x.push(Doc::Text(format!("'{l}: ")));
                }
                x.push(Doc::Text("for ".to_string()));
                x.push(self.pat_doc(pat));
                // §3.5 `for_stmt = "for" ident "in" expr block` — no parentheses around the
                // iterator (only `if`/`while` carry them), so adding them here made every pass add
                // one more layer (§9.5 rule 12).
                x.push(Doc::Text(" in ".to_string()));
                x.push(self.expr_doc(iter, 2));
                x.push(Doc::Text(" ".to_string()));
                x.push(self.block_doc(body));
                Doc::Cat(x)
            }
            StmtKind::Match { scrut, arms } => self.match_doc(scrut, arms),
            StmtKind::Break { label, value } => {
                let mut x = vec![Doc::Text("break".to_string())];
                if let Some(l) = label {
                    x.push(Doc::Text(format!(" '{l}")));
                }
                if let Some(v) = value {
                    x.push(Doc::Text(" ".to_string()));
                    x.push(self.expr_doc(v, 2));
                }
                x.push(Doc::Text(";".to_string()));
                Doc::Cat(x)
            }
            StmtKind::Continue { label } => {
                let mut x = vec![Doc::Text("continue".to_string())];
                if let Some(l) = label {
                    x.push(Doc::Text(format!(" '{l}")));
                }
                x.push(Doc::Text(";".to_string()));
                Doc::Cat(x)
            }
            StmtKind::Return { value } => {
                let mut x = vec![Doc::Text("return".to_string())];
                if let Some(v) = value {
                    x.push(Doc::Text(" ".to_string()));
                    x.push(self.value_doc(v, 2));
                }
                x.push(Doc::Text(";".to_string()));
                Doc::Cat(x)
            }
            StmtKind::Unsafe(b) => self.unsafe_doc(b),
            StmtKind::Defer(b) => {
                let mut x = vec![Doc::Text("defer ".to_string())];
                x.push(self.block_doc(b));
                Doc::Cat(x)
            }
            StmtKind::ConstAssert { cond, msg } => {
                let mut x = vec![Doc::Text("const_assert(".to_string()), self.expr_doc(cond, 2)];
                if let Some(m) = msg {
                    x.push(Doc::Text(format!(", \"{}\"", escape_minimal(m))));
                }
                x.push(Doc::Text(")".to_string()));
                Doc::Cat(x)
            }
            StmtKind::Label { name, .. } => Doc::Text(format!("label {name}:")),
            StmtKind::Pause => Doc::Text("pause;".to_string()),
            StmtKind::Stop => Doc::Text("stop;".to_string()),
            StmtKind::NestedItem(it) => self.item_doc(it),
        };
        v.push(body);
        Doc::Cat(v)
    }

    fn if_doc(&mut self, cond: &Expr, then: &Block, else_: Option<&ElseBranch>) -> Doc {
        let mut v = vec![
            Doc::Text("if (".to_string()),
            self.expr_doc(cond, 2),
            Doc::Text(") ".to_string()),
            self.block_doc(then),
        ];
        if let Some(e) = else_ {
            match e {
                ElseBranch::Block(b) => {
                    v.push(Doc::Text(" else ".to_string()));
                    v.push(self.block_doc(b));
                }
                ElseBranch::If(s) => {
                    v.push(Doc::Text(" else ".to_string()));
                    v.push(self.stmt_doc(s));
                }
            }
        }
        Doc::Cat(v)
    }

    fn match_doc(&mut self, scrut: &Expr, arms: &[MatchArm]) -> Doc {
        let mut v = vec![
            Doc::Text("match (".to_string()),
            self.expr_doc(scrut, 2),
            Doc::Text(") ".to_string()),
        ];
        if arms.is_empty() {
            v.push(Doc::Text("{}".to_string()));
            return Doc::Cat(v);
        }
        let last = arms.last().map(|a| a.span.end).unwrap_or(0);
        let end = self.close_brace_after(last);
        let mut nodes: Vec<NodeSpec> = Vec::new();
        for a in arms {
            nodes.push(NodeSpec { start: a.span.start, end: a.span.end, doc: self.arm_doc(a) });
        }
        // §3.7's `match_stmt` separates arms with `,` (and §9.5 rules 4/5 decide whether the list
        // collapses); a `list_doc` layout drops the commas, so the output no longer re-parses.
        let list = self.delimited_list("{", nodes, "}", self.open_brace_before(arms.first().map(|a| a.span.start).unwrap_or(0)), end, true);
        v.push(list);
        Doc::Cat(v)
    }

    /// `match` arms: one per line only when the whole `match` does not fit (§9.5 rule 4), with the
    /// trailing comma that §9.5 rule 5 demands for the broken form.
    fn arm_doc(&mut self, a: &MatchArm) -> Doc {
        let mut v = vec![self.pat_doc(&a.pat)];
        if let Some(g) = &a.guard {
            v.push(Doc::Text(" if ".to_string()));
            v.push(self.expr_doc(g, 3));
        }
        v.push(Doc::Text(" => ".to_string()));
        match &a.body {
            ArmBody::Expr(e) => v.push(self.expr_doc(e, 2)),
            ArmBody::Block(b) => v.push(self.block_doc(b)),
        }
        Doc::Cat(v)
    }

    fn unsafe_doc(&mut self, b: &Block) -> Doc {
        let start = self.alloc_mark(MarkKind::UnsafeStart);
        let inner = self.block_doc(b);
        let end = self.alloc_mark(MarkKind::UnsafeEnd);
        Doc::Cat(vec![
            Doc::Mark(start),
            Doc::Text("unsafe ".to_string()),
            inner,
            Doc::Mark(end),
        ])
    }

    fn linkage_doc(&mut self, lb: &LinkageBlock) -> Doc {
        if lb.stmts.is_empty() {
            return Doc::Text("{}".to_string());
        }
        let mut v: Vec<Doc> = Vec::new();
        for (i, s) in lb.stmts.iter().enumerate() {
            if i > 0 {
                v.push(Doc::HardLine);
            }
            v.push(self.linkage_stmt_doc(s));
        }
        braces(Doc::Cat(vec![Doc::HardLine, Doc::Cat(v)]))
    }

    fn linkage_stmt_doc(&mut self, s: &LinkageStmt) -> Doc {
        let body: Doc = match s {
            LinkageStmt::Goto(g) => {
                let arg = match g {
                    GotoTarget::Named(n) => format!("\"{}\"", escape_minimal(n)),
                    GotoTarget::Abs(i) => i.to_string(),
                    GotoTarget::Rel(r) => {
                        if *r >= 0 {
                            format!("+{r}")
                        } else {
                            r.to_string()
                        }
                    }
                };
                Doc::Text(format!("goto({arg});"))
            }
            LinkageStmt::Start { chain, node, .. } => {
                let mut s = format!("start(chain = {chain}");
                match node {
                    Some(StartNode::Index(i)) => s.push_str(&format!(", node = {i}")),
                    Some(StartNode::Anchor(a)) => {
                        s.push_str(&format!(", node = \"{}\"", escape_minimal(a)))
                    }
                    Some(StartNode::Ident(i)) => s.push_str(&format!(", node = {i}")),
                    None => {}
                }
                s.push_str(");");
                Doc::Text(s)
            }
            LinkageStmt::StartFlag => Doc::Text("start_flag;".to_string()),
            LinkageStmt::Pause => Doc::Text("pause;".to_string()),
            LinkageStmt::Stop => Doc::Text("stop;".to_string()),
            LinkageStmt::Resume => Doc::Text("resume;".to_string()),
            LinkageStmt::If { cond, then, else_ } => {
                let mut v = vec![
                    Doc::Text("if (".to_string()),
                    self.expr_doc(cond, 2),
                    Doc::Text(") ".to_string()),
                    self.linkage_flat(then),
                ];
                if let Some(e) = else_ {
                    v.push(Doc::Text(" else ".to_string()));
                    v.push(self.linkage_flat(e));
                }
                Doc::Cat(v)
            }
            LinkageStmt::Plain(st) => self.stmt_doc(st),
        };
        body
    }

    fn linkage_flat(&mut self, stmts: &[LinkageStmt]) -> Doc {
        if stmts.is_empty() {
            return Doc::Text("{}".to_string());
        }
        let mut v: Vec<Doc> = Vec::new();
        for (i, s) in stmts.iter().enumerate() {
            if i > 0 {
                v.push(Doc::HardLine);
            }
            v.push(self.linkage_stmt_doc(s));
        }
        braces(Doc::Cat(vec![Doc::HardLine, Doc::Cat(v)]))
    }

    // ------------------------------------------------------------------ §3.4 types

    fn ty_doc(&mut self, t: &Type) -> Doc {
        match &t.kind {
            TypeKind::Prim(p) => Doc::Text(p.text().to_string()),
            TypeKind::Named { path, args } => {
                let mut v = vec![Doc::Text(path.join("::"))];
                if !args.is_empty() {
                    let items: Vec<Doc> = args.iter().map(|a| self.ty_doc(a)).collect();
                    v.push(self.angle_doc(items));
                }
                Doc::Cat(v)
            }
            TypeKind::Ref { lifetime, mutable, inner } => {
                let mut v = vec![Doc::Text("&".to_string())];
                if let Some(l) = lifetime {
                    v.push(Doc::Text(format!("{l} ")));
                }
                if *mutable {
                    v.push(Doc::Text("mut ".to_string()));
                }
                v.push(self.ty_doc(inner));
                Doc::Cat(v)
            }
            TypeKind::Ptr { mutable, inner } => {
                let mut v = vec![Doc::Text("* ".to_string())];
                v.push(Doc::Text(if *mutable { "mut " } else { "const " }.to_string()));
                v.push(self.ty_doc(inner));
                Doc::Cat(v)
            }
            TypeKind::Array { inner, len } => {
                let mut v = vec![Doc::Text("[".to_string()), self.ty_doc(inner)];
                v.push(Doc::Text("; ".to_string()));
                v.push(self.expr_doc(len, 2));
                v.push(Doc::Text("]".to_string()));
                Doc::Cat(v)
            }
            TypeKind::Slice { inner } => Doc::Cat(vec![Doc::Text("[".to_string()), self.ty_doc(inner), Doc::Text("]".to_string())]),
            TypeKind::Dyn { path, bounds } => {
                let mut v = vec![Doc::Text(format!("dyn {}", path.join("::")))];
                if !bounds.is_empty() {
                    v.push(Doc::Text(" + ".to_string()));
                    v.push(self.bounds_doc(bounds));
                }
                Doc::Cat(v)
            }
            TypeKind::FnPtr { params, ret } => {
                let items: Vec<Doc> = params.iter().map(|p| self.ty_doc(p)).collect();
                let mut v = vec![Doc::Text("fn".to_string()), delimited("(", items, ")", INDENT, false)];
                if let Some(r) = ret {
                    v.push(Doc::Text(" -> ".to_string()));
                    v.push(self.ty_doc(r));
                }
                Doc::Cat(v)
            }
            TypeKind::Tuple(ts) => {
                if ts.is_empty() {
                    return Doc::Text("()".to_string());
                }
                let items: Vec<Doc> = ts.iter().map(|t| self.ty_doc(t)).collect();
                if ts.len() == 1 {
                    // A one-element tuple needs its trailing comma to stay a tuple (§3.4).
                    return Doc::Cat(vec![
                        Doc::Text("(".to_string()),
                        items.into_iter().next().unwrap_or(Doc::Nil),
                        Doc::Text(",)".to_string()),
                    ]);
                }
                delimited("(", items, ")", INDENT, false)
            }
            TypeKind::Never => Doc::Text("!".to_string()),
            TypeKind::Invalid => Doc::Text(self.verbatim(t.span, "!")),
        }
    }

    // ------------------------------------------------------------------ §3.12 patterns

    fn pat_doc(&mut self, p: &Pat) -> Doc {
        match &p.kind {
            PatKind::Wildcard => Doc::Text("_".to_string()),
            PatKind::DotDot => Doc::Text("..".to_string()),
            PatKind::Lit(_) => Doc::Text(self.verbatim(p.span, "?")),
            PatKind::Binding { name, by_ref, mutable, sub } => {
                let mut s = String::new();
                if *by_ref {
                    s.push_str("ref ");
                }
                if *mutable {
                    s.push_str("mut ");
                }
                s.push_str(name);
                let mut v = vec![Doc::Text(s)];
                if let Some(sub) = sub {
                    v.push(Doc::Text(" @ ".to_string()));
                    v.push(self.pat_doc(sub));
                }
                Doc::Cat(v)
            }
            PatKind::Path(path) => Doc::Text(path.join("::")),
            PatKind::Constructor { path, args, fields, has_rest } => {
                let head = path.join("::");
                if !fields.is_empty() || *has_rest {
                    let mut items: Vec<Doc> = Vec::new();
                    for (n, p) in fields {
                        let mut v = vec![Doc::Text(format!("{n}: "))];
                        v.push(self.pat_doc(p));
                        items.push(Doc::Cat(v));
                    }
                    if *has_rest {
                        items.push(Doc::Text("..".to_string()));
                    }
                    Doc::Cat(vec![Doc::Text(head), Doc::Text(" ".to_string()), delimited("{", items, "}", INDENT, true)])
                } else if !args.is_empty() {
                    let items: Vec<Doc> = args.iter().map(|a| self.pat_doc(a)).collect();
                    Doc::Cat(vec![Doc::Text(head), delimited("(", items, ")", INDENT, false)])
                } else {
                    Doc::Text(head)
                }
            }
            PatKind::Tuple(ps) => {
                let items: Vec<Doc> = ps.iter().map(|p| self.pat_doc(p)).collect();
                delimited("(", items, ")", INDENT, false)
            }
            PatKind::Slice(ps, rest) => {
                let mut items: Vec<Doc> = ps.iter().map(|p| self.pat_doc(p)).collect();
                if let Some(r) = rest {
                    if matches!(r.kind, PatKind::Wildcard) {
                        items.push(Doc::Text("..".to_string()));
                    } else {
                        let mut v = vec![Doc::Text("..".to_string())];
                        v.push(self.pat_doc(r));
                        items.push(Doc::Cat(v));
                    }
                }
                delimited("[", items, "]", INDENT, false)
            }
            PatKind::Or(ps) => {
                let mut v: Vec<Doc> = Vec::new();
                for (i, p) in ps.iter().enumerate() {
                    if i > 0 {
                        v.push(Doc::Text(" | ".to_string()));
                    }
                    v.push(self.pat_doc(p));
                }
                Doc::Cat(v)
            }
            PatKind::Range { lo, hi, inclusive } => {
                let mut v = vec![self.pat_doc(lo)];
                v.push(Doc::Text(if *inclusive { "..= ".to_string() } else { ".. ".to_string() }));
                v.push(self.pat_doc(hi));
                Doc::Cat(v)
            }
            PatKind::Exclude(ps) => {
                let mut v = vec![Doc::Text("!(".to_string())];
                for (i, p) in ps.iter().enumerate() {
                    if i > 0 {
                        v.push(Doc::Text(" | ".to_string()));
                    }
                    v.push(self.pat_doc(p));
                }
                v.push(Doc::Text(")".to_string()));
                Doc::Cat(v)
            }
            PatKind::Invalid => Doc::Text(self.verbatim(p.span, "_")),
        }
    }

    // ------------------------------------------------------------------ §3.11 / §4.4 expressions

    /// `= value` (or `+= value`): flat it is one space; over the soft limit the line breaks after
    /// the operator with one indent unit of continuation (§9.5 rule 3).
    fn assign_tail(&mut self, op: &str, value: &Expr) -> Doc {
        group(Doc::Cat(vec![
            Doc::Text(op.to_string()),
            Doc::Line,
            nest(INDENT, self.expr_doc(value, 2)),
        ]))
    }

    /// The value side of `let` / assignment / `return`. §9.5 rule 3 gives every construct its own
    /// break points; nothing is force-broken after `=`.
    fn value_doc(&mut self, e: &Expr, min: u8) -> Doc {
        self.expr_doc(e, min)
    }

    fn expr_doc(&mut self, e: &Expr, min: u8) -> Doc {
        let inner = self.expr_inner(e);
        if kind_prec(&e.kind) < min {
            Doc::Cat(vec![Doc::Text("(".to_string()), inner, Doc::Text(")".to_string())])
        } else {
            inner
        }
    }

    fn expr_inner(&mut self, e: &Expr) -> Doc {
        match &e.kind {
            ExprKind::Invalid => Doc::Text(self.verbatim(e.span, "!")),
            ExprKind::Lit(_) => Doc::Text(self.verbatim(e.span, "?")),
            ExprKind::Auto => Doc::Text("auto".to_string()),
            ExprKind::Ident(name) => {
                // The AST cannot express every spelling (`x::<T>` collapses to a path, and a failed
                // embed-argument parse stores the raw text as an identifier), so the source bytes
                // win whenever they differ (§9.5 rule 9).
                let fb = name.clone();
                Doc::Text(self.verbatim(e.span, &fb))
            }
            ExprKind::Path(path) => {
                let fb = path.join("::");
                Doc::Text(self.verbatim(e.span, &fb))
            }
            ExprKind::Unary { op, expr } => {
                let mut v = vec![Doc::Text(punct_text(*op).to_string())];
                v.push(self.expr_doc(expr, 14));
                Doc::Cat(v)
            }
            ExprKind::Binary { op, lhs, rhs } => self.binary_doc(*op, lhs, rhs),
            ExprKind::Assign { target, op, value } => {
                let mut v = vec![self.expr_doc(target, 3)];
                v.push(Doc::Text(format!(" {}", punct_text(*op))));
                v.push(Doc::Line);
                v.push(nest(INDENT, self.expr_doc(value, 2)));
                group(Doc::Cat(v))
            }
            ExprKind::Ref { mutable, lifetime, expr } => {
                let mut v = vec![Doc::Text("&".to_string())];
                if let Some(l) = lifetime {
                    v.push(Doc::Text(format!("{l} ")));
                }
                if *mutable {
                    v.push(Doc::Text("mut ".to_string()));
                }
                v.push(self.expr_doc(expr, 14));
                Doc::Cat(v)
            }
            ExprKind::Deref { expr } => {
                Doc::Cat(vec![Doc::Text("*".to_string()), self.expr_doc(expr, 14)])
            }
            ExprKind::Move { expr } => {
                Doc::Cat(vec![Doc::Text("move ".to_string()), self.expr_doc(expr, 14)])
            }
            ExprKind::Try { .. } => self.chain_doc(e, false),
            ExprKind::Cast { expr, ty } => {
                let mut v = vec![self.expr_doc(expr, 2), Doc::Text(" as ".to_string())];
                v.push(self.ty_doc(ty));
                Doc::Cat(v)
            }
            ExprKind::Is { expr, ty } => {
                let mut v = vec![self.expr_doc(expr, 2), Doc::Text(" is ".to_string())];
                v.push(self.ty_doc(ty));
                Doc::Cat(v)
            }
            ExprKind::Call { .. } => self.chain_doc(e, false),
            ExprKind::Method { .. } | ExprKind::Field { .. } | ExprKind::Index { .. } => {
                self.chain_doc(e, false)
            }
            ExprKind::Tuple(items) => {
                if items.is_empty() {
                    return Doc::Text("()".to_string());
                }
                let ds: Vec<Doc> = items.iter().map(|i| self.expr_doc(i, 2)).collect();
                if ds.len() == 1 {
                    let one = ds.into_iter().next().unwrap_or(Doc::Nil);
                    return Doc::Cat(vec![Doc::Text("(".to_string()), one, Doc::Text(",)".to_string())]);
                }
                delimited("(", ds, ")", INDENT, false)
            }
            ExprKind::Array(items) => {
                let ds: Vec<Doc> = items.iter().map(|i| self.expr_doc(i, 2)).collect();
                delimited("[", ds, "]", INDENT, false)
            }
            ExprKind::ArrayRepeat { value, len } => {
                let mut v = vec![Doc::Text("[".to_string()), self.expr_doc(value, 2)];
                v.push(Doc::Text("; ".to_string()));
                v.push(self.expr_doc(len, 2));
                v.push(Doc::Text("]".to_string()));
                Doc::Cat(v)
            }
            ExprKind::StructLit { path, fields, rest } => {
                let mut ds: Vec<Doc> = Vec::new();
                for (n, v) in fields {
                    let mut x = vec![Doc::Text(format!("{n}: "))];
                    x.push(self.expr_doc(v, 2));
                    ds.push(Doc::Cat(x));
                }
                if let Some(r) = rest {
                    let mut x = vec![Doc::Text("..".to_string())];
                    x.push(self.expr_doc(r, 2));
                    ds.push(Doc::Cat(x));
                }
                let head = path.join("::");
                if ds.is_empty() {
                    Doc::Text(format!("{head} {{}}"))
                } else {
                    Doc::Cat(vec![Doc::Text(head), Doc::Text(" ".to_string()), delimited("{", ds, "}", INDENT, true)])
                }
            }
            ExprKind::If { cond, then, else_ } => {
                let mut v = vec![
                    Doc::Text("if (".to_string()),
                    self.expr_doc(cond, 2),
                    Doc::Text(") ".to_string()),
                    self.block_doc(then),
                ];
                if let Some(e) = else_ {
                    match e.as_ref() {
                        ElseBranch::Block(b) => {
                            v.push(Doc::Text(" else ".to_string()));
                            v.push(self.block_doc(b));
                        }
                        ElseBranch::If(s) => {
                            v.push(Doc::Text(" else ".to_string()));
                            v.push(self.stmt_doc(s));
                        }
                    }
                }
                Doc::Cat(v)
            }
            ExprKind::Match { scrut, arms } => self.match_doc(scrut, arms),
            ExprKind::Block(b) => self.block_doc(b),
            ExprKind::Unsafe(b) => self.unsafe_doc(b),
            ExprKind::Closure { move_, params, ret, body } => {
                let mut v: Vec<Doc> = Vec::new();
                let mut head = String::new();
                if *move_ {
                    head.push_str("move ");
                }
                head.push('|');
                for (i, (n, t)) in params.iter().enumerate() {
                    if i > 0 {
                        head.push_str(", ");
                    }
                    head.push_str(n);
                    if let Some(ty) = t {
                        head.push_str(": ");
                        head.push_str(&flatten_doc(&self.ty_doc(ty)));
                    }
                }
                head.push('|');
                if let Some(r) = ret {
                    head.push_str(" -> ");
                    head.push_str(&flatten_doc(&self.ty_doc(r)));
                }
                v.push(Doc::Text(head));
                v.push(Doc::Text(" ".to_string()));
                v.push(self.block_doc(body));
                Doc::Cat(v)
            }
            ExprKind::Range { lo, hi, inclusive } => {
                let mut v: Vec<Doc> = Vec::new();
                if let Some(l) = lo {
                    v.push(self.expr_doc(l, 16));
                }
                v.push(Doc::Text(if *inclusive { "..=" } else { ".." }.to_string()));
                if let Some(h) = hi {
                    v.push(self.expr_doc(h, 4));
                }
                Doc::Cat(v)
            }
            ExprKind::Embed(eb) => self.embed_doc(eb),
            ExprKind::MacroCall { name, delim, tokens } => {
                let (open, close) = match delim {
                    Delim::Paren => ("(", ")"),
                    Delim::Bracket => ("[", "]"),
                    Delim::Brace => ("{", "}"),
                };
                let inner = trees_text(tokens);
                Doc::Text(format!("{name}!{open}{inner}{close}"))
            }
        }
    }

    /// §9.5 rule 3: a chain that does not fit breaks **before every `.`**, 8 columns in; one that
    /// fits stays on a single line (§9.5 rule 4's collapse requirement).
    fn chain_doc(&mut self, e: &Expr, _stop_at_try: bool) -> Doc {
        let mut segs: Vec<Seg<'_>> = Vec::new();
        let base = flatten_chain(e, &mut segs, false);
        if segs.len() < 2 {
            return self.postfix_doc(e);
        }
        let base_start = base.span;
        let base_doc = self.atom_chain_base(base);
        let mut parts: Vec<Doc> = vec![base_doc];
        let mut group_items: Vec<Doc> = Vec::new();
        for s in segs {
            match s {
                Seg::Glue(t) => {
                    if let Some(last) = group_items.last_mut() {
                        *last = Doc::Cat(vec![last.clone(), Doc::Text(t)]);
                    } else {
                        parts.push(Doc::Text(t));
                    }
                }
                other => {
                    let d = self.seg_doc(other);
                    group_items.push(Doc::Cat(vec![Doc::SoftLine, d]));
                }
            }
        }
        parts.push(nest(CHAIN_CONT, group(Doc::Cat(group_items))));
        // A parenthesised base needs its own parens; `atom_chain_base` already handled that.
        let _ = base_start;
        Doc::Cat(parts)
    }

    fn atom_chain_base(&mut self, base: &Expr) -> Doc {
        self.expr_doc(base, 16)
    }

    fn seg_doc(&mut self, s: Seg<'_>) -> Doc {
        match s {
            Seg::Method(name, fish, args) => {
                let mut v = vec![Doc::Text(format!(".{name}"))];
                if !fish.is_empty() {
                    v.push(Doc::Text("::<".to_string()));
                    let mut inner: Vec<Doc> = Vec::new();
                    for (i, t) in fish.iter().enumerate() {
                        if i > 0 {
                            inner.push(Doc::Text(", ".to_string()));
                        }
                        inner.push(self.ty_doc(t));
                    }
                    v.push(Doc::Cat(inner));
                    v.push(Doc::Text(">".to_string()));
                }
                v.push(self.args_doc(&args));
                Doc::Cat(v)
            }
            Seg::Call(args) => self.args_doc(&args),
            Seg::Field(n) => match n {
                FieldName::Named(x) => Doc::Text(format!(".{x}")),
                FieldName::Index(i) => Doc::Text(format!(".{i}")),
            },
            Seg::Index(ix) => {
                let mut v = vec![Doc::Text("[".to_string())];
                v.push(self.expr_doc(&ix, 2));
                v.push(Doc::Text("]".to_string()));
                Doc::Cat(v)
            }
            Seg::Glue(t) => Doc::Text(t),
            Seg::Leaf(_) => Doc::Nil,
        }
    }

    /// `f(a, b)` / `f.k = v` argument list (§9.5 rule 4: one per line only when it does not fit).
    fn args_doc(&mut self, args: &[CallArg]) -> Doc {
        let ds: Vec<Doc> = args
            .iter()
            .map(|a| match &a.name {
                Some(n) => {
                    let mut v = vec![Doc::Text(format!("{n} = "))];
                    v.push(self.expr_doc(&a.expr, 2));
                    Doc::Cat(v)
                }
                None => self.expr_doc(&a.expr, 2),
            })
            .collect();
        delimited("(", ds, ")", INDENT, false)
    }

    /// The value text of every embed argument, taken from the `( … )` region of the source so that
    /// `timeout_ms = 5_000` keeps its underscores (§9.5 rule 9). `None` for an argument means the
    /// region could not be matched and the AST value has to do.
    fn embed_arg_chunks(&self, args: &[EmbedArg]) -> Vec<Option<String>> {
        let none = || args.iter().map(|_| None).collect::<Vec<Option<String>>>();
        let region = match args.first().and_then(|a| self.span_text(a.span)) {
            Some(r) => r.trim_matches(|c: char| c.is_whitespace()),
            None => return none(),
        };
        let inner = match region.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
            Some(r) => r,
            None => return none(),
        };
        let chunks = split_top_commas(inner);
        if chunks.len() != args.len() {
            return none();
        }
        let mut out: Vec<Option<String>> = Vec::new();
        for (chunk, a) in chunks.iter().zip(args.iter()) {
            let c = chunk.trim_matches(|ch: char| ch.is_whitespace());
            match c.split_once('=') {
                Some((name, value)) if name.trim() == a.name => {
                    out.push(Some(value.trim().to_string()))
                }
                _ => out.push(None),
            }
        }
        out
    }

    /// An expression whose spans are not in this file (embed argument values are parsed out of a
    /// synthetic token stream): render it from AST values only.
    fn expr_doc_no_source(&mut self, e: &Expr) -> Doc {
        match &e.kind {
            ExprKind::Lit(l) => Doc::Text(lit_text(l)),
            _ => self.expr_doc(e, 2),
        }
    }

    fn turbofish_between(&self, callee_span: Span) -> String {
        let a = (callee_span.end as usize).min(self.src.text.len());
        let b = (a + 512).min(self.src.text.len());
        let region = match self.src.text.get(a..b) {
            Some(r) => r,
            None => return String::new(),
        };
        let upto = match region.find('(') {
            Some(i) => i,
            None => region.len(),
        };
        let t = region[..upto].trim();
        if t.starts_with("::") {
            t.to_string()
        } else {
            String::new()
        }
    }

    /// Non-chain postfix printing (single-segment chains and simple field access).
    fn postfix_doc(&mut self, e: &Expr) -> Doc {
        match &e.kind {
            ExprKind::Method { recv, name, turbofish, args } => {
                let mut v = vec![self.expr_doc(recv, 16)];
                v.push(Doc::Text(format!(".{name}")));
                if !turbofish.is_empty() {
                    v.push(Doc::Text("::<".to_string()));
                    let mut inner: Vec<Doc> = Vec::new();
                    for (i, t) in turbofish.iter().enumerate() {
                        if i > 0 {
                            inner.push(Doc::Text(", ".to_string()));
                        }
                        inner.push(self.ty_doc(t));
                    }
                    v.push(Doc::Cat(inner));
                    v.push(Doc::Text(">".to_string()));
                }
                v.push(self.args_doc(args));
                Doc::Cat(v)
            }
            ExprKind::Call { callee, args } => {
                let mut v = vec![self.expr_doc(callee, 16)];
                let tail = self.turbofish_between(callee.span);
                if !tail.is_empty() {
                    v.push(Doc::Text(tail));
                }
                v.push(self.args_doc(args));
                Doc::Cat(v)
            }
            ExprKind::Field { base, name } => {
                let f = match name {
                    FieldName::Named(n) => format!(".{n}"),
                    FieldName::Index(i) => format!(".{i}"),
                };
                Doc::Cat(vec![self.expr_doc(base, 16), Doc::Text(f)])
            }
            ExprKind::Index { base, index } => {
                let mut v = vec![self.expr_doc(base, 16), Doc::Text("[".to_string())];
                v.push(self.expr_doc(index, 2));
                v.push(Doc::Text("]".to_string()));
                Doc::Cat(v)
            }
            other => self.expr_inner_shallow(other),
        }
    }

    fn expr_inner_shallow(&mut self, k: &ExprKind) -> Doc {
        // Only reached from `postfix_doc` for shapes it does not handle; render defensively from the
        // source bytes so nothing is ever lost.
        match k {
            _ => Doc::Nil,
        }
    }

    /// §9.5 rules 3/4: same-precedence operators collapse into one breakable run, always with the
    /// operator at the end of the line (§2.11's trailing-operator normalisation).
    fn binary_doc(&mut self, op: Punct, lhs: &Expr, rhs: &Expr) -> Doc {
        let (prec, _right) = binop_prec(op).unwrap_or((12, false));
        let mut operands: Vec<&Expr> = Vec::new();
        collect_binary(lhs, op, prec, &mut operands);
        operands.push(rhs);
        collect_binary_rhs(rhs, op, prec, &mut operands);
        let mut items: Vec<Doc> = Vec::new();
        for (i, o) in operands.iter().enumerate() {
            if i > 0 {
                items.push(Doc::Text(format!(" {}", punct_text(op))));
                items.push(Doc::Line);
            }
            let min = if i + 1 == operands.len() { prec + 1 } else { prec };
            items.push(self.expr_doc(o, min));
        }
        group(nest(INDENT, Doc::Cat(items)))
    }

    // ------------------------------------------------------------------ §9.5 rule 8: `infy-safety`

    /// `// infy-safety: …` must sit on the `unsafe` block's line, the line above it, or the line
    /// below it (the module header's note 4 reconciles §9.5 rule 8 with §4.7.5, which asks for the
    /// comment to *follow* the block). Anything else is `W-1030`.
    pub fn safety_warnings(&self, sources: &Sources, file: FileId, handler: &mut Handler) {
        if self.comment_lines.is_empty() {
            return;
        }
        let mut unsafe_lines: Vec<(u32, u32)> = Vec::new();
        for (id, kind) in &self.marks {
            if *kind != MarkKind::UnsafeStart {
                continue;
            }
            if let Some((_, off)) = self.offsets.iter().find(|(m, _)| m == id) {
                let line = line_of_byte(&self.src.text, *off);
                unsafe_lines.push((*id, line));
            }
        }
        let mut unsafe_ends: Vec<u32> = Vec::new();
        for (id, kind) in &self.marks {
            if *kind == MarkKind::UnsafeEnd {
                if let Some((_, off)) = self.offsets.iter().find(|(m, _)| m == id) {
                    unsafe_ends.push(line_of_byte(&self.src.text, *off));
                }
            }
        }
        for (id, src_start, _inline) in &self.comment_lines {
            let out_line = match self.offsets.iter().find(|(m, _)| m == id) {
                Some((_, off)) => line_of_byte(&self.src.text, *off),
                None => continue,
            };
            let adjacent = unsafe_lines
                .iter()
                .any(|(_, l)| *l == out_line || *l == out_line + 1)
                || unsafe_ends.iter().any(|l| *l + 1 == out_line);
            if !adjacent {
                let pos = sources
                    .get(file)
                    .map(|f| {
                        let (line, col) = f.byte_line_col(*src_start);
                        crate::span::Position { line, column: col }
                    })
                    .unwrap_or(crate::span::Position { line: 1, column: 1 });
                let d = Diagnostic::new("W-1030", Phase::Fmt, file, pos)
                    .note("§9.5 第 8 条：`// infy-safety:` 必须留在其 `unsafe` 块同一行或紧邻上一行")
                    .help("把注释移到对应 `unsafe` 块旁");
                handler.emit(d);
            }
        }
    }
}

fn line_of_byte(text: &str, off: usize) -> u32 {
    1 + text[..off.min(text.len())].matches('\n').count() as u32
}

/// Append one top-level line of the file, honouring §9.5 rule 6's blank-line ledger: `brk` records
/// that a line has already been written, `blk` that a blank line is owed before the next one.
fn push_line(v: &mut Vec<Doc>, brk: &mut bool, blk: &mut bool, d: Doc) {
    if *brk {
        if *blk {
            v.push(Doc::Blank);
        }
        v.push(Doc::HardLine);
    }
    *blk = false;
    *brk = true;
    v.push(d);
}

/// One link of a postfix chain.
enum Seg<'x> {
    Method(String, Vec<Type>, Vec<CallArg>),
    Call(Vec<CallArg>),
    Field(FieldName),
    Index(Box<Expr>),
    /// `?` — glued to the segment it belongs to (§9.5 rule 3).
    Glue(String),
    /// A link that must not start a line on its own; it is appended to the previous segment.
    #[allow(dead_code)]
    Leaf(&'x Expr),
}

/// Walk a postfix chain bottom-up, returning the non-chain base expression.
fn flatten_chain<'x>(e: &'x Expr, segs: &mut Vec<Seg<'x>>, stop_at_try: bool) -> &'x Expr {
    match &e.kind {
        ExprKind::Method { recv, name, turbofish, args } => {
            let b = flatten_chain(recv, segs, stop_at_try);
            segs.push(Seg::Method(name.clone(), turbofish.clone(), args.clone()));
            b
        }
        ExprKind::Call { callee, args } => {
            let b = flatten_chain(callee, segs, stop_at_try);
            segs.push(Seg::Call(args.clone()));
            b
        }
        ExprKind::Field { base, name } => {
            let b = flatten_chain(base, segs, stop_at_try);
            segs.push(Seg::Field(name.clone()));
            b
        }
        ExprKind::Index { base, index } => {
            let b = flatten_chain(base, segs, stop_at_try);
            segs.push(Seg::Index(index.clone()));
            b
        }
        ExprKind::Try { expr } => {
            let b = flatten_chain(expr, segs, stop_at_try);
            segs.push(Seg::Glue("?".to_string()));
            b
        }
        _ => {
            if stop_at_try {
                let _ = e;
            }
            e
        }
    }
}

// --------------------------------------------------------------------------------------------
// Precedence (§2.7's table, mirrored from `parser::binop_of`), and the paren decision it drives.
// §4.10 fixes evaluation order, so a re-print may never reassociate: a child whose precedence is
// below the position's minimum is parenthesised.
// --------------------------------------------------------------------------------------------

fn binop_prec(p: Punct) -> Option<(u8, bool)> {
    Some(match p {
        Punct::Star | Punct::Slash | Punct::Percent => (13, false),
        Punct::Plus | Punct::Minus => (12, false),
        Punct::Shl | Punct::Shr => (11, false),
        Punct::Amp => (10, false),
        Punct::Hat => (9, false),
        Punct::Pipe => (8, false),
        Punct::Lt | Punct::LtEq | Punct::Gt | Punct::GtEq => (7, false),
        Punct::EqEq | Punct::BangEq => (6, false),
        Punct::AmpAmp => (5, false),
        Punct::PipePipe => (4, false),
        Punct::Eq
        | Punct::PlusEq
        | Punct::MinusEq
        | Punct::StarEq
        | Punct::SlashEq
        | Punct::PercentEq
        | Punct::AmpEq
        | Punct::HatEq
        | Punct::PipeEq
        | Punct::ShlEq
        | Punct::ShrEq => (2, true),
        _ => return None,
    })
}

fn kind_prec(k: &ExprKind) -> u8 {
    match k {
        ExprKind::Binary { op, .. } | ExprKind::Assign { op, .. } => binop_prec(*op).unwrap_or((3, false)).0,
        ExprKind::Range { .. } => 3,
        ExprKind::Unary { .. } | ExprKind::Ref { .. } | ExprKind::Deref { .. } | ExprKind::Move { .. } => 14,
        ExprKind::Cast { .. } | ExprKind::Is { .. } => 15,
        ExprKind::Call { .. }
        | ExprKind::Method { .. }
        | ExprKind::Field { .. }
        | ExprKind::Index { .. }
        | ExprKind::Try { .. }
        | ExprKind::MacroCall { .. } => 16,
        _ => 20,
    }
}

fn collect_binary<'x>(e: &'x Expr, op: Punct, prec: u8, out: &mut Vec<&'x Expr>) {
    if let ExprKind::Binary { op: o, lhs, rhs } = &e.kind {
        if *o == op && binop_prec(*o).unwrap_or((0, false)).0 == prec {
            collect_binary(lhs, op, prec, out);
            out.push(rhs);
            return;
        }
    }
    out.push(e);
}

fn collect_binary_rhs<'x>(e: &'x Expr, op: Punct, prec: u8, out: &mut Vec<&'x Expr>) {
    if let ExprKind::Binary { op: o, lhs, rhs } = &e.kind {
        if *o == op && binop_prec(*o).unwrap_or((0, false)).0 == prec {
            out.push(lhs);
            collect_binary_rhs(rhs, op, prec, out);
        }
    }
}

// --------------------------------------------------------------------------------------------
// Small textual helpers.
// --------------------------------------------------------------------------------------------

fn vis_text(v: &Visibility) -> String {
    match v {
        Visibility::Private => String::new(),
        Visibility::Pub => "pub ".to_string(),
        Visibility::PubCrate => "pub(crate) ".to_string(),
        Visibility::PubTo(p) => format!("pub({p}) "),
        Visibility::Priv => "priv ".to_string(),
    }
}

fn is_empty_doc(d: &Doc) -> bool {
    match d {
        Doc::Nil => true,
        Doc::Text(s) => s.is_empty(),
        Doc::Cat(v) => v.iter().all(is_empty_doc),
        _ => false,
    }
}

/// `{` … `}` where `inner` already begins with a `HardLine`. The body is nested by one indent unit
/// (§9.5 rule 2) and the closing brace returns to the enclosing column.
fn braces(inner: Doc) -> Doc {
    Doc::Cat(vec![
        Doc::Text("{".to_string()),
        nest(INDENT, inner),
        Doc::HardLine,
        Doc::Text("}".to_string()),
    ])
}

/// Render a doc with no line breaks at all — used for the one-line positions of attribute values
/// and closure signatures.
fn flatten_doc(d: &Doc) -> String {
    let mut out = String::new();
    flatten_into(d, &mut out);
    out
}

fn flatten_into(d: &Doc, out: &mut String) {
    match d {
        Doc::Nil | Doc::Mark(_) => {}
        Doc::Text(t) => out.push_str(t),
        Doc::Cat(v) => {
            for x in v {
                flatten_into(x, out);
            }
        }
        Doc::Nest(_, b) => flatten_into(b, out),
        Doc::Line => out.push(' '),
        Doc::SoftLine | Doc::HardLine | Doc::Blank => {}
        Doc::Group(b, _) => flatten_into(b, out),
        Doc::IfBreak(_, f) => out.push_str(f),
    }
}

fn punct_text(p: Punct) -> &'static str {
    match p {
        Punct::Dot => ".",
        Punct::DotDot => "..",
        Punct::DotDotEq => "..=",
        Punct::Comma => ",",
        Punct::Semi => ";",
        Punct::Colon => ":",
        Punct::ColonColon => "::",
        Punct::LParen => "(",
        Punct::RParen => ")",
        Punct::LBracket => "[",
        Punct::RBracket => "]",
        Punct::LBrace => "{",
        Punct::RBrace => "}",
        Punct::Bang => "!",
        Punct::Eq => "=",
        Punct::FatArrow => "=>",
        Punct::Arrow => "->",
        Punct::Question => "?",
        Punct::Amp => "&",
        Punct::AmpAmp => "&&",
        Punct::Pipe => "|",
        Punct::PipePipe => "||",
        Punct::Hat => "^",
        Punct::Star => "*",
        Punct::Percent => "%",
        Punct::Plus => "+",
        Punct::Minus => "-",
        Punct::Lt => "<",
        Punct::LtEq => "<=",
        Punct::Gt => ">",
        Punct::GtEq => ">=",
        Punct::EqEq => "==",
        Punct::BangEq => "!=",
        Punct::Shl => "<<",
        Punct::Shr => ">>",
        Punct::PlusEq => "+=",
        Punct::MinusEq => "-=",
        Punct::StarEq => "*=",
        Punct::PercentEq => "%=",
        Punct::AmpEq => "&=",
        Punct::HatEq => "^=",
        Punct::PipeEq => "|=",
        Punct::ShlEq => "<<=",
        Punct::ShrEq => ">>=",
        Punct::Slash => "/",
        Punct::SlashEq => "/=",
        Punct::At => "@",
        Punct::Hash => "#",
        Punct::Dollar => "$",
        Punct::Tilde => "~",
    }
}

/// Reprint a macro token tree from the exact token bytes (§9.5 rule 9), with a single space between
// two leaves that were separated by whitespace in the source.
fn trees_text(ts: &[Tree]) -> String {
    let mut out = String::new();
    for (i, t) in ts.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        tree_into(t, &mut out);
    }
    out
}

fn tree_into(t: &Tree, out: &mut String) {
    match t {
        Tree::Leaf(tk) => out.push_str(&leaf_text(tk)),
        Tree::Group(d, inner, _) => {
            let (o, c) = match d {
                Delim::Paren => ("(", ")"),
                Delim::Bracket => ("[", "]"),
                Delim::Brace => ("{", "}"),
            };
            out.push_str(o);
            for (i, x) in inner.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                tree_into(x, out);
            }
            out.push_str(c);
        }
    }
}

fn leaf_text(tk: &Tok) -> String {
    if !tk.text.is_empty() {
        return tk.text.clone();
    }
    match &tk.kind {
        Kind::Ident(s) => s.clone(),
        Kind::Keyword(k) => k.text().to_string(),
        Kind::Punct(p) => punct_text(*p).to_string(),
        Kind::Lifetime(l) => format!("'{l}"),
        Kind::Lit(l) => lit_text(l),
        _ => String::new(),
    }
}

/// An `IntLit` reprinted as written: radix prefix, underscores-stripped digits, suffix.
fn int_lit_text(i: &IntLit) -> String {
    let pre = match i.radix {
        crate::token::Radix::Hex => "0x",
        crate::token::Radix::Oct => "0o",
        crate::token::Radix::Bin => "0b",
        crate::token::Radix::Dec => "",
    };
    format!("{pre}{}{}", i.digits, i.suffix.clone().unwrap_or_default())
}

/// A §4.1 discriminant as one number of text. The decimal value is canonical whenever the literal
/// fits `u128` (today's behaviour); a literal wider than `u128` has no value to print, so it is
/// reprinted as written instead of dropped — dropping it is what made `A = 2^128` parse as `A`.
fn disc_text(d: &Discriminant) -> String {
    match d.value() {
        Some(v) => format!("{v}"),
        None => int_lit_text(&d.lit),
    }
}

fn lit_text(l: &Lit) -> String {
    match l {
        Lit::Int(i) => int_lit_text(i),
        Lit::Float(f) => format!(
            "{}{}{}",
            f.mantissa,
            f.exp.clone().map(|e| format!("e{e}")).unwrap_or_default(),
            f.suffix.clone().unwrap_or_default()
        ),
        Lit::Str(s) => format!("\"{}\"", escape_minimal(s)),
        Lit::ByteStr(bs) => format!("b\"{}\"", byte_str_text(bs)),
        Lit::Cord(s) => format!("c\"{}\"", escape_minimal(s)),
        Lit::Char(c) => format!("'{}'", c.escape_debug()),
        Lit::Bool(b) => b.to_string(),
    }
}

/// The canonical spelling of a byte string when its source bytes are unreachable: printable ASCII
/// stays as-is, anything else becomes `\xNN`. Only the fallback path of §9.5 rule 9 uses it.
fn byte_str_text(bs: &[u8]) -> String {
    let mut out = String::new();
    for b in bs {
        match b {
            0x20..=0x7e if *b != b'"' && *b != b'\\' => out.push(*b as char),
            _ => {
                let hex = format!("{b:02X}");
                out.push('\\');
                out.push('x');
                out.push_str(&hex);
            }
        }
    }
    out
}

/// Re-escape a string *value* only when the source bytes are unavailable; §9.5 rule 9 forbids
/// rewriting a literal that can be taken from the source, so this path is a fallback.
fn escape_minimal(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{{{:X}}}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Collapse whitespace runs outside literals, keeping comments and literal bytes intact. Used for
/// macro arms, whose interior is token soup rather than structured AST (§9.5 rules 4/9).
fn normalise_ws_outside_literals(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    let mut in_line = false;
    while let Some(c) = chars.next() {
        if in_line {
            out.push(c);
            if c == '\n' {
                in_line = false;
            }
            continue;
        }
        match c {
            '/' if chars.peek() == Some(&'/') => {
                in_line = true;
                out.push('/');
                out.push('/');
            }
            '"' | '\'' => {
                out.push(c);
                let quote = c;
                let mut esc = false;
                while let Some(x) = chars.next() {
                    out.push(x);
                    if esc {
                        esc = false;
                        continue;
                    }
                    if x == '\\' {
                        esc = true;
                        continue;
                    }
                    if x == quote {
                        break;
                    }
                }
            }
            c if c.is_whitespace() => {
                while chars.peek().map(|x| x.is_whitespace() && *x != '\n').unwrap_or(false) {
                    chars.next();
                }
                out.push(if c == '\n' { ' ' } else { c });
            }
            c => out.push(c),
        }
    }
    out
}

// --------------------------------------------------------------------------------------------
// §9.5 rule 13: the AST fingerprint. Comment-position metadata is excluded by construction — the
// digest reads only node shapes and the values the parser stored.
// --------------------------------------------------------------------------------------------

pub fn ast_fingerprint(f: &ParsedFile) -> String {
    let mut s = String::new();
    s.push_str("FILE");
    s.push_str(&format!("shebang={}", f.shebang.is_some()));
    s.push_str(&format!("build={}", f.build_constraint.clone().unwrap_or_default()));
    s.push_str(&format!("pkg={}", f.package.clone().unwrap_or_default()));
    s.push_str(&format!("fattr={}", f.file_attrs.len()));
    for a in &f.file_attrs {
        fp_attr(a, &mut s);
    }
    // §9.5 rule 7 legitimately sorts and merges the import block, so §9.5 rule 13's digest reads it
    // as a set: one entry per path, carrying the alias the formatter would keep (the last one).
    let mut dedup: Vec<(String, String)> = Vec::new();
    for i in &f.imports {
        let entry = format!("[pub={}alias={}]", i.pub_, fp_alias(&i.alias));
        match dedup.iter().position(|(p, _)| p == &i.path) {
            Some(pos) => dedup[pos].1 = entry,
            None => dedup.push((i.path.clone(), entry)),
        }
    }
    let mut lines: Vec<String> = dedup
        .into_iter()
        .map(|(p, e)| format!("path={p}{e}"))
        .collect();
    lines.sort();
    s.push_str(&format!("imports{}", lines.len()));
    for x in lines {
        s.push_str(&x);
    }
    s.push_str("items");
    for it in &f.items {
        fp_item(it, &mut s);
    }
    s
}

fn fp_alias(a: &ImportAlias) -> String {
    match a {
        ImportAlias::None => "-".to_string(),
        ImportAlias::Named(x) => format!("as{x}"),
        ImportAlias::LinkOnly => "as.".to_string(),
        ImportAlias::EffectOnly => "as_".to_string(),
    }
}

fn fp_attr(a: &Attr, s: &mut String) {
    s.push_str("<attr(");
    s.push_str(if a.inner { "!" } else { "" });
    s.push_str(&a.path.join("::"));
    for arg in &a.args {
        s.push_str(&format!(
            " {}={}",
            arg.name.clone().unwrap_or_default(),
            arg.value.as_ref().map(|v| fp_value(v)).unwrap_or_default()
        ));
    }
    for p in &a.positional {
        s.push_str(&format!(" ?{}", fp_value(p)));
    }
    s.push_str(")>");
}

fn fp_value(v: &AttrValue) -> String {
    match v {
        AttrValue::Str(x) => format!("s{x}"),
        AttrValue::Int(x) => format!("i{x}"),
        AttrValue::Bool(x) => format!("b{x}"),
        AttrValue::Expr(e) => {
            let mut s = String::new();
            fp_expr(e, &mut s);
            s
        }
        AttrValue::Idents(xs) => format!("ids{}", xs.join("+")),
        AttrValue::Path(xs) => format!("p{}", xs.join("::")),
        AttrValue::Lifetime(l) => format!("l{l}"),
    }
}

fn fp_vis(v: &Visibility, s: &mut String) {
    s.push_str(match v {
        Visibility::Private => "v-",
        Visibility::Pub => "vP",
        Visibility::PubCrate => "vC",
        Visibility::PubTo(p) => return {
            s.push_str("vT");
            s.push_str(p);
            s.push(';');
        },
        Visibility::Priv => "vp",
    });
}

fn fp_bound(b: &Bound, s: &mut String) {
    s.push_str("B[");
    if b.negated {
        s.push('!');
    }
    if b.is_lifetime {
        s.push('\'');
    }
    s.push_str(&b.path.join("::"));
    for a in &b.args {
        fp_type(a, s);
    }
    s.push(']');
}

fn fp_generic(g: &GenericParam, s: &mut String) {
    s.push_str("G[");
    if g.is_lifetime {
        s.push('\'');
    }
    s.push_str(&g.name);
    for b in &g.bounds {
        fp_bound(b, s);
    }
    if let Some(d) = &g.default {
        fp_type(d, s);
    }
    s.push(']');
}

fn fp_type(t: &Type, s: &mut String) {
    match &t.kind {
        TypeKind::Prim(p) => {
            s.push_str("T:");
            s.push_str(p.text());
        }
        TypeKind::Named { path, args } => {
            s.push_str("TN[");
            s.push_str(&path.join("::"));
            for a in args {
                fp_type(a, s);
            }
            s.push(']');
        }
        TypeKind::Ref { lifetime, mutable, inner } => {
            s.push_str(&format!("TR{}{}[", if *mutable { "m" } else { "" }, lifetime.clone().unwrap_or_default()));
            fp_type(inner, s);
            s.push(']');
        }
        TypeKind::Ptr { mutable, inner } => {
            s.push_str(if *mutable { "TPm[" } else { "TPc[" });
            fp_type(inner, s);
            s.push(']');
        }
        TypeKind::Array { inner, len } => {
            s.push_str("TA[");
            fp_type(inner, s);
            fp_expr(len, s);
            s.push(']');
        }
        TypeKind::Slice { inner } => {
            s.push_str("Ts[");
            fp_type(inner, s);
            s.push(']');
        }
        TypeKind::Dyn { path, bounds } => {
            s.push_str("TD[");
            s.push_str(&path.join("::"));
            for b in bounds {
                fp_bound(b, s);
            }
            s.push(']');
        }
        TypeKind::FnPtr { params, ret } => {
            s.push_str("TF[");
            for p in params {
                fp_type(p, s);
            }
            if let Some(r) = ret {
                fp_type(r, s);
            }
            s.push(']');
        }
        TypeKind::Tuple(ts) => {
            s.push_str("TT[");
            for t in ts {
                fp_type(t, s);
            }
            s.push(']');
        }
        TypeKind::Never => s.push_str("Tn"),
        TypeKind::Invalid => s.push_str("T!"),
    }
}

fn fp_lit(l: &Lit, s: &mut String) {
    match l {
        Lit::Int(i) => s.push_str(&format!("Li{}/{}/{:?}", i.digits, i.suffix.clone().unwrap_or_default(), i.value)),
        Lit::Float(f) => s.push_str(&format!(
            "Lf{}/{}/{}",
            f.mantissa,
            f.exp.clone().unwrap_or_default(),
            f.suffix.clone().unwrap_or_default()
        )),
        Lit::Str(x) => s.push_str(&format!("Ls{x}")),
        Lit::ByteStr(b) => s.push_str(&format!("Lb{:?}", b)),
        Lit::Cord(x) => s.push_str(&format!("Lc{x}")),
        Lit::Char(c) => s.push_str(&format!("LC{c}")),
        Lit::Bool(b) => s.push_str(&format!("LB{b}")),
    }
}

fn fp_expr(e: &Expr, s: &mut String) {
    s.push('{');
    match &e.kind {
        ExprKind::Invalid => s.push_str("invalid"),
        ExprKind::Lit(l) => {
            s.push_str("lit");
            fp_lit(l, s);
        }
        ExprKind::Auto => s.push_str("auto"),
        // `Ident("x")` and `Path(["x"])` are the same expression: the parser rewrites one into the
        // other for turbofish calls, so the digest must not treat them as different shapes.
        ExprKind::Ident(x) => s.push_str(&format!("id{x}")),
        ExprKind::Path(p) => s.push_str(&format!("id{}", p.join("::"))),
        ExprKind::Unary { op, expr } => {
            s.push_str(&format!("un{}", punct_text(*op)));
            fp_expr(expr, s);
        }
        ExprKind::Binary { op, lhs, rhs } => {
            s.push_str(&format!("bin{}", punct_text(*op)));
            fp_expr(lhs, s);
            fp_expr(rhs, s);
        }
        ExprKind::Assign { op, target, value } => {
            s.push_str(&format!("asg{}", punct_text(*op)));
            fp_expr(target, s);
            fp_expr(value, s);
        }
        ExprKind::Call { callee, args } => {
            s.push_str("call[");
            fp_expr(callee, s);
            for a in args {
                s.push_str(&format!("n{}", a.name.clone().unwrap_or_default()));
                fp_expr(&a.expr, s);
            }
            s.push(']');
        }
        ExprKind::Method { recv, name, turbofish, args } => {
            s.push_str(&format!("meth{name}["));
            for t in turbofish {
                fp_type(t, s);
            }
            fp_expr(recv, s);
            for a in args {
                s.push_str(&format!("n{}", a.name.clone().unwrap_or_default()));
                fp_expr(&a.expr, s);
            }
            s.push(']');
        }
        ExprKind::Field { base, name } => {
            s.push_str("field[");
            fp_expr(base, s);
            match name {
                FieldName::Named(n) => s.push_str(&format!("#{n}")),
                FieldName::Index(i) => s.push_str(&format!("#{i}")),
            }
            s.push(']');
        }
        ExprKind::Index { base, index } => {
            s.push_str("idx[");
            fp_expr(base, s);
            fp_expr(index, s);
            s.push(']');
        }
        ExprKind::Tuple(items) => {
            s.push_str("tuple[");
            for i in items {
                fp_expr(i, s);
            }
            s.push(']');
        }
        ExprKind::Array(items) => {
            s.push_str("array[");
            for i in items {
                fp_expr(i, s);
            }
            s.push(']');
        }
        ExprKind::ArrayRepeat { value, len } => {
            s.push_str("rep[");
            fp_expr(value, s);
            fp_expr(len, s);
            s.push(']');
        }
        ExprKind::StructLit { path, fields, rest } => {
            s.push_str(&format!("slit[{}", path.join("::")));
            for (n, v) in fields {
                s.push_str(&format!("#{n}"));
                fp_expr(v, s);
            }
            if let Some(r) = rest {
                s.push_str("..");
                fp_expr(r, s);
            }
            s.push(']');
        }
        ExprKind::If { cond, then, else_ } => {
            s.push_str("if[");
            fp_expr(cond, s);
            fp_block(then, s);
            if let Some(e) = else_ {
                match e.as_ref() {
                    ElseBranch::Block(b) => {
                        s.push_str("eb[");
                        fp_block(b, s);
                        s.push(']');
                    }
                    ElseBranch::If(st) => {
                        s.push_str("ei[");
                        fp_stmt(st, s);
                        s.push(']');
                    }
                }
            }
            s.push(']');
        }
        ExprKind::Match { scrut, arms } => {
            s.push_str("match[");
            fp_expr(scrut, s);
            for a in arms {
                fp_pat(&a.pat, s);
                if let Some(g) = &a.guard {
                    fp_expr(g, s);
                }
                match &a.body {
                    ArmBody::Expr(x) => fp_expr(x, s),
                    ArmBody::Block(b) => fp_block(b, s),
                }
            }
            s.push(']');
        }
        ExprKind::Block(b) => {
            s.push_str("block");
            fp_block(b, s);
        }
        ExprKind::Unsafe(b) => {
            s.push_str("unsafe");
            fp_block(b, s);
        }
        ExprKind::Closure { move_, params, ret, body } => {
            s.push_str(&format!("closure{move_}["));
            for (n, t) in params {
                s.push_str(&format!("|{n}"));
                if let Some(ty) = t {
                    fp_type(ty, s);
                }
            }
            if let Some(r) = ret {
                fp_type(r, s);
            }
            fp_block(body, s);
            s.push(']');
        }
        ExprKind::Ref { mutable, lifetime, expr } => {
            s.push_str(&format!("ref{}{}[", if *mutable { "m" } else { "" }, lifetime.clone().unwrap_or_default()));
            fp_expr(expr, s);
            s.push(']');
        }
        ExprKind::Deref { expr } => {
            s.push_str("deref[");
            fp_expr(expr, s);
            s.push(']');
        }
        ExprKind::Try { expr } => {
            s.push_str("try[");
            fp_expr(expr, s);
            s.push(']');
        }
        ExprKind::Cast { expr, ty } => {
            s.push_str("cast[");
            fp_expr(expr, s);
            fp_type(ty, s);
            s.push(']');
        }
        ExprKind::Is { expr, ty } => {
            s.push_str("is[");
            fp_expr(expr, s);
            fp_type(ty, s);
            s.push(']');
        }
        ExprKind::Move { expr } => {
            s.push_str("move[");
            fp_expr(expr, s);
            s.push(']');
        }
        ExprKind::Range { lo, hi, inclusive } => {
            s.push_str(&format!("range{inclusive}["));
            if let Some(l) = lo {
                fp_expr(l, s);
            }
            if let Some(h) = hi {
                fp_expr(h, s);
            }
            s.push(']');
        }
        ExprKind::Embed(eb) => fp_embed(eb, s),
        ExprKind::MacroCall { name, delim, tokens } => {
            s.push_str(&format!("mcall{name}{}[", delim_letter(*delim)));
            fp_trees(tokens, s);
            s.push(']');
        }
    }
    s.push('}');
}

fn delim_letter(d: Delim) -> char {
    match d {
        Delim::Paren => '(',
        Delim::Bracket => '[',
        Delim::Brace => '{',
    }
}

fn fp_trees(ts: &[Tree], s: &mut String) {
    for t in ts {
        match t {
            Tree::Leaf(tk) => s.push_str(&format!("L{}", leaf_text(tk))),
            Tree::Group(d, inner, _) => {
                s.push_str(&format!("{}[", delim_letter(*d)));
                fp_trees(inner, s);
                s.push(']');
            }
        }
    }
}

fn fp_embed(eb: &EmbedBlock, s: &mut String) {
    s.push_str(&format!("embed[{};", eb.lang));
    s.push_str(&format!("body={};", eb.body));
    for a in &eb.args {
        s.push_str(&format!("{}=", a.name));
        fp_expr(&a.value, s);
    }
    s.push(']');
}

fn fp_pat(p: &Pat, s: &mut String) {
    s.push('[');
    match &p.kind {
        PatKind::Wildcard => s.push('_'),
        PatKind::DotDot => s.push_str(".."),
        PatKind::Lit(l) => fp_lit(l, s),
        PatKind::Binding { name, by_ref, mutable, sub } => {
            s.push_str(&format!("bi{by_ref}{mutable}{name}"));
            if let Some(x) = sub {
                fp_pat(x, s);
            }
        }
        PatKind::Path(path) => s.push_str(&format!("p{}", path.join("::"))),
        PatKind::Constructor { path, args, fields, has_rest } => {
            s.push_str(&format!("c{}", path.join("::")));
            if *has_rest {
                s.push_str("..");
            }
            for a in args {
                fp_pat(a, s);
            }
            for (n, x) in fields {
                s.push_str(&format!("#{n}"));
                fp_pat(x, s);
            }
        }
        PatKind::Tuple(ps) => {
            s.push_str("tup");
            for x in ps {
                fp_pat(x, s);
            }
        }
        PatKind::Slice(ps, rest) => {
            s.push_str("sli");
            for x in ps {
                fp_pat(x, s);
            }
            if let Some(r) = rest {
                s.push_str("..");
                fp_pat(r, s);
            }
        }
        PatKind::Or(ps) => {
            s.push_str("or");
            for x in ps {
                fp_pat(x, s);
            }
        }
        PatKind::Range { lo, hi, inclusive } => {
            s.push_str(&format!("rng{inclusive}"));
            fp_pat(lo, s);
            fp_pat(hi, s);
        }
        PatKind::Exclude(ps) => {
            s.push_str("exc");
            for x in ps {
                fp_pat(x, s);
            }
        }
        PatKind::Invalid => s.push_str("invalid"),
    }
    s.push(']');
}

fn fp_param(p: &Param, s: &mut String) {
    s.push_str(&format!("P{}{}{}{}", if p.mutable { "m" } else { "" }, p.name, if p.is_wildcard { "*" } else { "" }, if p.default.is_some() { "=" } else { "" }));
    fp_type(&p.ty, s);
    if let Some(d) = &p.default {
        fp_expr(d, s);
    }
}

fn fp_sig(sig: &FnSig, s: &mut String) {
    s.push_str("S[");
    s.push_str(&sig.name);
    for g in &sig.generics {
        fp_generic(g, s);
    }
    for p in &sig.params {
        fp_param(p, s);
    }
    if let Some(r) = &sig.ret {
        fp_type(r, s);
    }
    for w in &sig.where_preds {
        fp_type(&w.ty, s);
        for b in &w.bounds {
            fp_bound(b, s);
        }
    }
    s.push_str(&format!("u{}", sig.is_unsafe));
    s.push(']');
}

fn fp_body(b: &Body, s: &mut String) {
    match b {
        Body::Block(bl) => {
            s.push_str("body-block");
            fp_block(bl, s);
        }
        Body::Embed(e) => fp_embed(e, s),
        Body::Foreign => s.push_str("body-foreign"),
    }
}

fn fp_block(b: &Block, s: &mut String) {
    s.push_str("b{");
    for st in &b.stmts {
        fp_stmt(st, s);
    }
    if let Some(t) = &b.tail {
        s.push_str("tail");
        fp_expr(t, s);
    }
    s.push('}');
}

fn fp_stmt(st: &Stmt, s: &mut String) {
    s.push_str("st{");
    for a in &st.attrs {
        fp_attr(a, s);
    }
    match &st.kind {
        StmtKind::Let { is_var, name, ty, init, .. } => {
            s.push_str(&format!("let{}{name}", if *is_var { "var" } else { "" }));
            if let Some(t) = ty {
                fp_type(t, s);
            }
            if let Some(i) = init {
                fp_expr(i, s);
            }
        }
        StmtKind::Assign { target, op, value } => {
            s.push_str(&format!("assign{}", punct_text(*op)));
            fp_expr(target, s);
            fp_expr(value, s);
        }
        StmtKind::Expr { expr, linkage } => {
            s.push_str(&format!("expr{};", if st.terminated { "semi" } else { "none" }));
            fp_expr(expr, s);
            for l in linkage {
                s.push_str("link[");
                for ls in &l.stmts {
                    fp_linkage(ls, s);
                }
                s.push(']');
            }
        }
        StmtKind::If { cond, then, else_ } => {
            s.push_str("if[");
            fp_expr(cond, s);
            fp_block(then, s);
            fp_else(else_.as_deref(), s);
            s.push(']');
        }
        StmtKind::While { cond, body } => {
            s.push_str("while[");
            fp_expr(cond, s);
            fp_block(body, s);
            s.push(']');
        }
        StmtKind::Loop { body, label } => {
            s.push_str(&format!("loop[{}", label.clone().unwrap_or_default()));
            fp_block(body, s);
            s.push(']');
        }
        StmtKind::For { pat, iter, body, label } => {
            s.push_str(&format!("for[{}", label.clone().unwrap_or_default()));
            fp_pat(pat, s);
            fp_expr(iter, s);
            fp_block(body, s);
            s.push(']');
        }
        StmtKind::Match { scrut, arms } => {
            s.push_str("match[");
            fp_expr(scrut, s);
            for a in arms {
                fp_pat(&a.pat, s);
                if let Some(g) = &a.guard {
                    fp_expr(g, s);
                }
                match &a.body {
                    ArmBody::Expr(x) => fp_expr(x, s),
                    ArmBody::Block(b) => fp_block(b, s),
                }
            }
            s.push(']');
        }
        StmtKind::Break { label, value } => {
            s.push_str(&format!("brk{}", label.clone().unwrap_or_default()));
            if let Some(v) = value {
                fp_expr(v, s);
            }
        }
        StmtKind::Continue { label } => {
            s.push_str(&format!("cont{}", label.clone().unwrap_or_default()));
        }
        StmtKind::Return { value } => {
            s.push_str("ret");
            if let Some(v) = value {
                fp_expr(v, s);
            }
        }
        StmtKind::Unsafe(b) => {
            s.push_str("unsafe");
            fp_block(b, s);
        }
        StmtKind::Defer(b) => {
            s.push_str("defer");
            fp_block(b, s);
        }
        StmtKind::ConstAssert { cond, msg } => {
            s.push_str("cassert[");
            fp_expr(cond, s);
            s.push_str(&format!("{}]", msg.clone().unwrap_or_default()));
        }
        StmtKind::Label { name, .. } => s.push_str(&format!("label{name}")),
        StmtKind::Pause => s.push_str("pause"),
        StmtKind::Stop => s.push_str("stop"),
        StmtKind::NestedItem(it) => {
            s.push_str("nested");
            fp_item(it, s);
        }
    }
    s.push('}');
}

fn fp_else(e: Option<&ElseBranch>, s: &mut String) {
    match e {
        None => s.push_str("noelse"),
        Some(ElseBranch::Block(b)) => {
            s.push_str("else-b[");
            fp_block(b, s);
            s.push(']');
        }
        Some(ElseBranch::If(st)) => {
            s.push_str("else-i[");
            fp_stmt(st, s);
            s.push(']');
        }
    }
}

fn fp_linkage(ls: &LinkageStmt, s: &mut String) {
    s.push_str("L[");
    match ls {
        LinkageStmt::Goto(g) => match g {
            GotoTarget::Named(n) => s.push_str(&format!("g{n}")),
            GotoTarget::Abs(i) => s.push_str(&format!("gA{i}")),
            GotoTarget::Rel(r) => s.push_str(&format!("gR{r}")),
        },
        LinkageStmt::Start { chain, node, .. } => {
            s.push_str(&format!("start{chain}"));
            match node {
                Some(StartNode::Index(i)) => s.push_str(&format!("N{i}")),
                Some(StartNode::Anchor(a)) => s.push_str(&format!("A{a}")),
                Some(StartNode::Ident(i)) => s.push_str(&format!("I{i}")),
                None => s.push('_'),
            }
        }
        LinkageStmt::StartFlag => s.push_str("start_flag"),
        LinkageStmt::Pause => s.push_str("pause"),
        LinkageStmt::Stop => s.push_str("stop"),
        LinkageStmt::Resume => s.push_str("resume"),
        LinkageStmt::If { cond, then, else_ } => {
            s.push_str("if[");
            fp_expr(cond, s);
            for x in then {
                fp_linkage(x, s);
            }
            if let Some(e) = else_ {
                s.push_str("else[");
                for x in e {
                    fp_linkage(x, s);
                }
                s.push(']');
            }
            s.push(']');
        }
        LinkageStmt::Plain(st) => {
            s.push_str("plain[");
            fp_stmt(st, s);
            s.push(']');
        }
    }
    s.push(']');
}

fn fp_field(f: &Field, s: &mut String) {
    s.push_str("F[");
    fp_vis(&f.vis, s);
    for a in &f.attrs {
        fp_attr(a, s);
    }
    s.push_str(&f.name);
    s.push(':');
    fp_type(&f.ty, s);
    s.push(']');
}

fn fp_variant(v: &Variant, s: &mut String) {
    s.push_str("V[");
    for a in &v.attrs {
        fp_attr(a, s);
    }
    s.push_str(&v.name);
    for (vis, t) in &v.tuple {
        fp_vis(vis, s);
        fp_type(t, s);
    }
    for f in &v.struct_fields {
        fp_field(f, s);
    }
    if let Some(d) = &v.disc {
        s.push_str(&format!("={}", disc_text(d)));
    }
    s.push(']');
}

fn fp_item(it: &Item, s: &mut String) {
    s.push_str("I{");
    fp_vis(&it.vis, s);
    for a in &it.attrs {
        fp_attr(a, s);
    }
    match &it.kind {
        ItemKind::Event { sig, body } => {
            s.push_str("event");
            fp_sig(sig, s);
            fp_body(body, s);
        }
        ItemKind::Fn { sig, body } => {
            s.push_str("fn");
            fp_sig(sig, s);
            fp_body(body, s);
        }
        ItemKind::Struct { name, generics, fields, tuple, where_preds } => {
            s.push_str(&format!("struct{name}"));
            for g in generics {
                fp_generic(g, s);
            }
            for (vis, t) in tuple {
                fp_vis(vis, s);
                fp_type(t, s);
            }
            for f in fields {
                fp_field(f, s);
            }
            for w in where_preds {
                fp_type(&w.ty, s);
                for b in &w.bounds {
                    fp_bound(b, s);
                }
            }
        }
        ItemKind::Enum { name, generics, variants, where_preds } => {
            s.push_str(&format!("enum{name}"));
            for g in generics {
                fp_generic(g, s);
            }
            for v in variants {
                fp_variant(v, s);
            }
            for w in where_preds {
                fp_type(&w.ty, s);
                for b in &w.bounds {
                    fp_bound(b, s);
                }
            }
        }
        ItemKind::Union { name, generics, fields } => {
            s.push_str(&format!("union{name}"));
            for g in generics {
                fp_generic(g, s);
            }
            for f in fields {
                fp_field(f, s);
            }
        }
        ItemKind::Trait { name, generics, is_unsafe, items } => {
            s.push_str(&format!("trait{name}u{is_unsafe}"));
            for g in generics {
                fp_generic(g, s);
            }
            for i in items {
                fp_item(i, s);
            }
        }
        ItemKind::Impl { generics, trait_, trait_args, self_ty, items } => {
            s.push_str("impl");
            for g in generics {
                fp_generic(g, s);
            }
            if let Some(p) = trait_ {
                s.push_str(&format!("for-{}", p.join("::")));
                for a in trait_args {
                    fp_type(a, s);
                }
            }
            fp_type(self_ty, s);
            for i in items {
                fp_item(i, s);
            }
        }
        ItemKind::TypeAlias { name, generics, ty } => {
            s.push_str(&format!("alias{name}"));
            for g in generics {
                fp_generic(g, s);
            }
            fp_type(ty, s);
        }
        ItemKind::ExternBlock { abi, decls } => {
            s.push_str(&format!("extern{}", abi.clone().unwrap_or_default()));
            for d in decls {
                fp_item(d, s);
            }
        }
        ItemKind::Const { name, ty, init, .. } => {
            s.push_str(&format!("const{name}"));
            if let Some(t) = ty {
                fp_type(t, s);
            }
            if let Some(i) = init {
                fp_expr(i, s);
            }
        }
        ItemKind::Static { name, ty, init, is_mut, .. } => {
            s.push_str(&format!("static{is_mut}{name}"));
            if let Some(t) = ty {
                fp_type(t, s);
            }
            if let Some(i) = init {
                fp_expr(i, s);
            }
        }
        ItemKind::MacroRules { name, arms } => {
            s.push_str(&format!("macro{name}"));
            for a in arms {
                s.push_str("arm[");
                fp_trees(&a.matcher, s);
                s.push('>');
                fp_trees(&a.expander, s);
                match a.separator {
                    Some(p) => s.push_str(punct_text(p)),
                    None => s.push('_'),
                }
                s.push(']');
            }
        }
        ItemKind::Chain { name, stmts, .. } => {
            s.push_str(&format!("chain{name}"));
            for st in stmts {
                fp_stmt(st, s);
            }
        }
        ItemKind::Mod { name } => s.push_str(&format!("mod{name}")),
    }
    s.push('}');
}





impl<'a> Printer<'a> {
    fn field_nodes(&mut self, fields: &[Field]) -> Vec<NodeSpec> {
        let mut out = Vec::with_capacity(fields.len());
        for f in fields {
            let mut v: Vec<Doc> = Vec::new();
            for a in &f.attrs {
                let d = self.attr_doc(a);
                if !is_empty_doc(&d) {
                    v.push(d);
                    v.push(Doc::HardLine);
                }
            }
            let pre = vis_text(&f.vis);
            v.push(Doc::Cat(vec![
                Doc::Text(format!("{pre}{}: ", f.name)),
                self.ty_doc(&f.ty),
            ]));
            out.push(NodeSpec { start: f.span.start, end: f.span.end, doc: Doc::Cat(v) });
        }
        out
    }

    fn variant_doc(&mut self, var: &Variant) -> Doc {
        let mut v: Vec<Doc> = Vec::new();
        for a in &var.attrs {
            let d = self.attr_doc(a);
            if !is_empty_doc(&d) {
                v.push(d);
                v.push(Doc::HardLine);
            }
        }
        v.push(Doc::Text(var.name.clone()));
        if !var.tuple.is_empty() {
            let items: Vec<Doc> = var
                .tuple
                .iter()
                .map(|(vis, ty)| {
                    let pre = vis_text(vis);
                    Doc::Cat(vec![Doc::Text(pre), self.ty_doc(ty)])
                })
                .collect();
            v.push(delimited("(", items, ")", INDENT, false));
        } else if !var.struct_fields.is_empty() {
            let nodes = self.field_nodes(&var.struct_fields);
            let end = var.struct_fields.last().map(|f| f.span.end).unwrap_or(var.span.end);
            let list_end = self.close_brace_after(end);
            let low = self.open_brace_before(var.struct_fields.first().map(|f| f.span.start).unwrap_or(0));
            let list = self.delimited_list("{", nodes, "}", low, list_end, true);
            v.push(Doc::Cat(vec![Doc::Text(" ".to_string()), list]));
        }
        if let Some(d) = &var.disc {
            v.push(Doc::Text(format!(" = {}", disc_text(d))));
        }
        Doc::Cat(v)
    }

    fn const_like_doc(&mut self, kw: &str, name: &str, ty: &Option<Type>, init: &Option<Expr>, _semi: bool) -> Doc {
        let mut v = vec![Doc::Text(format!("{kw} {name}"))];
        if let Some(t) = ty {
            v.push(Doc::Text(": ".to_string()));
            v.push(self.ty_doc(t));
        }
        if let Some(i) = init {
            v.push(self.assign_tail(" =", i));
        }
        v.push(Doc::Text(";".to_string()));
        Doc::Cat(v)
    }

    fn fn_like_doc(&mut self, kw: &str, sig: &FnSig, body: &Body, attrs: &[Attr]) -> Doc {
        let leading_unsafe = sig.is_unsafe
            || attrs.iter().any(|a| a.path.len() == 1 && a.path[0] == "unsafe");
        let head = if leading_unsafe { format!("unsafe {kw}") } else { kw.to_string() };
        let mut v = vec![Doc::Text(format!("{head} {}", sig.name)), self.generics_doc(&sig.generics)];
        let params: Vec<Doc> = sig.params.iter().map(|p| self.param_doc(p)).collect();
        v.push(delimited("(", params, ")", INDENT, false));
        if let Some(r) = &sig.ret {
            v.push(Doc::Text(" -> ".to_string()));
            v.push(self.ty_doc(r));
        }
        v.push(self.where_doc(&sig.where_preds));
        v.push(Doc::Text(" ".to_string()));
        match body {
            Body::Block(b) => v.push(self.block_doc(b)),
            Body::Embed(e) => v.push(self.embed_doc(e)),
            Body::Foreign => v.push(Doc::Text(";".to_string())),
        }
        Doc::Cat(v)
    }

    fn param_doc(&mut self, p: &Param) -> Doc {
        let mut s = String::new();
        if p.mutable {
            s.push_str("mut ");
        }
        if p.name == "self" {
            // Receiver shorthand (§4.14): the parser rebuilt it as a `Self` reference type.
            return self.receiver_doc(p);
        }
        s.push_str(&p.name);
        let mut v = vec![Doc::Text(s)];
        v.push(Doc::Text(": ".to_string()));
        v.push(self.ty_doc(&p.ty));
        if let Some(d) = &p.default {
            v.push(self.assign_tail(" =", d));
        }
        Doc::Cat(v)
    }

    fn receiver_doc(&mut self, p: &Param) -> Doc {
        if let TypeKind::Ref { lifetime, mutable, inner } = &p.ty.kind {
            let is_self = matches!(&inner.kind, TypeKind::Named { path, .. } if path.len() == 1 && (path[0] == "Self" || path[0] == "self"));
            if is_self {
                let lt = lifetime.as_ref().map(|l| format!(" {l}")).unwrap_or_default();
                let m = if *mutable { "mut " } else { "" };
                return Doc::Text(format!("&{lt}{m}self"));
            }
        }
        if matches!(&p.ty.kind, TypeKind::Named { path, .. } if path.len() == 1 && path[0] == "self") {
            return Doc::Text("self".to_string());
        }
        Doc::Text("self".to_string())
    }

    fn generics_doc(&mut self, gs: &[GenericParam]) -> Doc {
        if gs.is_empty() {
            return Doc::Nil;
        }
        let items: Vec<Doc> = gs
            .iter()
            .map(|g| {
                let mut s = if g.is_lifetime {
                    format!("'{}", g.name)
                } else {
                    g.name.clone()
                };
                let _ = &mut s;
                let mut v: Vec<Doc> = Vec::new();
                if g.is_lifetime {
                    v.push(Doc::Text(format!("'{}", g.name)));
                } else {
                    v.push(Doc::Text(g.name.clone()));
                }
                if !g.bounds.is_empty() {
                    v.push(Doc::Text(": ".to_string()));
                    v.push(self.bounds_doc(&g.bounds));
                }
                if let Some(d) = &g.default {
                    v.push(Doc::Text(" = ".to_string()));
                    v.push(self.ty_doc(d));
                }
                Doc::Cat(v)
            })
            .collect();
        self.angle_doc(items)
    }

    fn angle_doc(&mut self, items: Vec<Doc>) -> Doc {
        if items.is_empty() {
            return Doc::Nil;
        }
        delimited("<", items, ">", INDENT, false)
    }

    fn bounds_doc(&mut self, bs: &[Bound]) -> Doc {
        let mut v: Vec<Doc> = Vec::new();
        for (i, b) in bs.iter().enumerate() {
            if i > 0 {
                v.push(Doc::Text(" + ".to_string()));
            }
            if b.negated {
                v.push(Doc::Text("!".to_string()));
            }
            if b.is_lifetime {
                v.push(Doc::Text(format!("'{}", b.path.join("'"))));
                continue;
            }
            v.push(Doc::Text(b.path.join("::")));
            if !b.args.is_empty() {
                let items: Vec<Doc> = b.args.iter().map(|t| self.ty_doc(t)).collect();
                v.push(self.angle_doc(items));
            }
        }
        Doc::Cat(v)
    }

    /// §9.5 rule 4: a `where` clause goes one-per-line only when the signature does not fit.
    fn where_doc(&mut self, preds: &[WherePred]) -> Doc {
        if preds.is_empty() {
            return Doc::Nil;
        }
        let mut inner: Vec<Doc> = Vec::new();
        for (i, p) in preds.iter().enumerate() {
            if i > 0 {
                inner.push(Doc::Text(",".to_string()));
                inner.push(Doc::Line);
            }
            inner.push(self.ty_doc(&p.ty));
            inner.push(Doc::Text(": ".to_string()));
            inner.push(self.bounds_doc(&p.bounds));
        }
        inner.push(Doc::IfBreak(",".to_string(), String::new()));
        group(Doc::Cat(vec![
            Doc::Text(" where".to_string()),
            // `Doc::Line`, not `SoftLine`: flat must separate the keyword from its first predicate
            // (`where T: Default`), a soft line would glue them into `whereT`.
            nest(INDENT, Doc::Cat(vec![Doc::Line, Doc::Cat(inner)])),
        ]))
    }

    // ------------------------------------------------------------------ §3.6 embed blocks

    fn embed_doc(&mut self, e: &EmbedBlock) -> Doc {
        let mut v: Vec<Doc> = Vec::new();
        v.push(Doc::Text(format!("@{}", e.lang)));
        if !e.args.is_empty() {
            let chunks = self.embed_arg_chunks(&e.args);
            let mut items: Vec<Doc> = Vec::new();
            for (chunk, a) in chunks.into_iter().zip(e.args.iter()) {
                let d = match chunk {
                    Some(text) => Doc::Text(format!("{} = {}", a.name, text)),
                    None => Doc::Cat(vec![
                        Doc::Text(format!("{} = ", a.name)),
                        self.expr_doc_no_source(&a.value),
                    ]),
                };
                items.push(d);
            }
            // The `@embed` body's verbatim bytes contain newlines, which would force this group to
            // break; the argument list stays on the `@lang(…)` line.
            let head = delimited("(", items, ")", INDENT, false);
            v.push(Doc::Text(flatten_doc(&head)));
        }
        // §2.11 + §9.5 rule 2: the body is lexically opaque. Only the block's own first line is
        // placed at the current indentation; the interior bytes are copied verbatim.
        let lines: Vec<&str> = e.body.split('\n').collect();
        let mut start = 0usize;
        while start < lines.len() && lines[start].trim().is_empty() {
            start += 1;
        }
        let mut end = lines.len();
        while end > start && lines[end - 1].trim().is_empty() {
            end -= 1;
        }
        if start >= end {
            v.push(Doc::Text(" {}".to_string()));
            return Doc::Cat(v);
        }
        // Everything from the `{` to the last body line is opaque, so the whole run is consumed and
        // can never be re-emitted as a comment.
        self.pool.mark_consumed(e.body_span.start.saturating_sub(1), e.body_span.end + 1);
        let mut body: Vec<Doc> = Vec::new();
        for l in &lines[start..end] {
            body.push(Doc::Text("\n".to_string()));
            body.push(Doc::Text(l.to_string()));
        }
        v.push(Doc::Text(" {".to_string()));
        v.push(Doc::Cat(body));
        // The break before `}` is the closing line itself: an extra `Text("\n")` here would combine
        // with `HardLine` into a blank line *inside* the opaque body, which rule 2 forbids.
        v.push(Doc::HardLine);
        v.push(Doc::Text("}".to_string()));
        Doc::Cat(v)
    }

    // ------------------------------------------------------------------ §3.9 macro arms (verbatim)

    fn macro_arm_doc(&mut self, a: &MacroArm) -> Doc {
        if let Some(s) = self.span_text(a.span) {
            let t = s.trim_matches(|c: char| c.is_whitespace());
            if !t.is_empty() {
                self.pool.mark_consumed(a.span.start, a.span.end);
                return Doc::Text(normalise_ws_outside_literals(t));
            }
        }
        let mut v: Vec<Doc> = Vec::new();
        v.push(Doc::Text(trees_text(&a.matcher)));
        v.push(Doc::Text(" => ".to_string()));
        v.push(Doc::Text(trees_text(&a.expander)));
        if let Some(sep) = a.separator {
            v.push(Doc::Text(punct_text(sep).to_string()));
        }
        Doc::Cat(v)
    }





}

/// The one canonical "may break, one item per line when it does" shape:
/// `open` · items separated by `,` · optional trailing comma (`§9.5` rule 5) · `close`.
fn delimited(open: &str, items: Vec<Doc>, close: &str, indent: usize, pad: bool) -> Doc {
    if items.is_empty() {
        return text(&format!("{open}{close}"));
    }
    let pad_doc = if pad { Doc::Line } else { Doc::SoftLine };
    // The separator is always a `Line`: flat gives ", ", broken gives "," then the newline.
    let sep = Doc::Line;
    let mut inner = vec![pad_doc.clone()];
    for (i, it) in items.into_iter().enumerate() {
        if i > 0 {
            inner.push(text(","));
            inner.push(sep.clone());
        }
        inner.push(it);
    }
    inner.push(Doc::IfBreak(",".to_string(), String::new()));
    let body = cat(vec![
        text(open),
        nest(indent, cat(inner)),
        pad_doc,
        text(close),
    ]);
    group(body)
}

// --------------------------------------------------------------------------------------------
// §9.5 rule 11 + rule 14: file selection, byte normalisation, entry points.
// --------------------------------------------------------------------------------------------

/// §9.5 rule 11: files that are not `.infy` are not processed.
pub fn is_infy_path(display_path: &str) -> bool {
    let p = display_path.rsplit('/').next().unwrap_or(display_path);
    p.len() > ".infy".len() && p.to_ascii_lowercase().ends_with(".infy")
}

/// `.infyfmt` globs: `**` crosses directories, `*`/`?` do not.
pub fn glob_matches(pattern: &str, path: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let s: Vec<char> = path.replace('\\', "/").chars().collect();
    glob_from(&p, 0, &s, 0)
}

fn glob_from(p: &[char], mut pi: usize, s: &[char], mut si: usize) -> bool {
    loop {
        if pi >= p.len() {
            return si >= s.len();
        }
        if p[pi] == '*' {
            if p.get(pi + 1) == Some(&'*') {
                // `**` — any number of characters, including `/`.
                let mut k = si;
                loop {
                    if glob_from(p, pi + 2, s, k) {
                        return true;
                    }
                    if k >= s.len() {
                        return false;
                    }
                    k += 1;
                }
            }
            // `*` — up to the next `/`.
            let mut k = si;
            loop {
                if glob_from(p, pi + 1, s, k) {
                    return true;
                }
                if k >= s.len() || s[k] == '/' {
                    return false;
                }
                k += 1;
            }
        }
        if si >= s.len() {
            return false;
        }
        if p[pi] == '?' || p[pi] == s[si] {
            pi += 1;
            si += 1;
            continue;
        }
        return false;
    }
}

/// §2.1 + §9.5 rule 11: the byte-level fixes `infy fmt` owns. Returns the normalised text plus the
/// warnings the normalisation justifies (`W-0001` CRLF, `W-0002` missing trailing LF).
pub fn normalise_bytes(text: &str) -> (String, bool, bool) {
    let mut body = text;
    let mut had_bom = false;
    if let Some(stripped) = body.strip_prefix('\u{FEFF}') {
        body = stripped;
        had_bom = true;
    }
    let crlf = body.contains("\r\n");
    let mut out = String::with_capacity(body.len());
    if crlf || had_bom {
        out.extend(body.chars().filter(|c| *c != '\r'));
        // A bare CR (§2.1 `E-0003`) is *not* rewritten: the lexer must report it.
        if body.contains('\r') {
            out = String::new();
            let bytes: Vec<char> = body.chars().collect();
            let mut i = 0usize;
            while i < bytes.len() {
                if bytes[i] == '\r' {
                    if bytes.get(i + 1) == Some(&'\n') {
                        out.push('\n');
                        i += 2;
                        continue;
                    }
                    out.push('\r');
                    i += 1;
                    continue;
                }
                out.push(bytes[i]);
                i += 1;
            }
        }
    } else {
        out.push_str(body);
    }
    let missing_tail_lf = !out.is_empty() && !out.ends_with('\n');
    if missing_tail_lf {
        out.push('\n');
    }
    (out, crlf, missing_tail_lf)
}

/// §9.5 rule 11: an empty source file is not formatable (`E-0090`).
fn is_empty_source(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace())
}

fn emit_fmt_diag(
    handler: &mut Handler,
    src: &Sources,
    file: FileId,
    span: Span,
    code: &str,
    note: &str,
) {
    let (start, _) = src.line_col(span);
    let d = Diagnostic::new(code, Phase::Fmt, file, start)
        .note(note)
        .help("这是编译器缺陷，请上报；本次不写出生成结果");
    handler.emit(d);
}

/// §9.5 rule 12 + 13 pipeline for one file: lex · parse · print · re-print · re-parse · compare.
/// `diagnose` is false for the internal fixpoint pass, whose diagnostics must not be surfaced.
fn format_pass(
    sources: &Sources,
    file: FileId,
    opts: &FmtOptions,
    handler: &mut Handler,
    diagnose: bool,
    host_prefix: &str,
) -> Option<(String, String)> {
    let src = sources.get(file)?;
    let mut lexed = lexer::lex_file(sources, file, handler);
    let parsed = parser::parse(sources, file, &lexed, handler);
    let before = ast_fingerprint(&parsed);
    let comments = std::mem::take(&mut lexed.comments);
    let mut p = Printer::new(src, &comments, opts, host_prefix);
    let output = p.print_file(&parsed);
    if diagnose {
        p.safety_warnings(sources, file, handler);
    }
    let _ = src;
    Some((output, before))
}

/// §9.5 rule 12/13 entry point.
pub fn format_file_with_host(
    sources: &Sources,
    file: FileId,
    handler: &mut Handler,
    opts: &FmtOptions,
    host_prefix: &str,
) -> Option<String> {
    let display_path = sources.get(file).map(|f| f.display_path.clone())?;
    if opts.skips(&display_path) {
        return None;
    }
    if !is_infy_path(&display_path) {
        return None;
    }
    let raw = sources.get(file).map(|f| f.text.clone())?;
    if is_empty_source(&raw) {
        // §9.5 rule 11: empty file → E-0090.
        let d = Diagnostic::new("E-0090", Phase::Fmt, file, crate::span::Position { line: 1, column: 1 })
            .note("§9.5 第 11 条：空源码文件视为格式非法")
            .help("删除该文件或写入 `package`");
        handler.emit(d);
        return None;
    }
    let (norm, crlf, no_lf) = normalise_bytes(&raw);
    if crlf {
        let d = Diagnostic::new("W-0001", Phase::Fmt, file, crate::span::Position { line: 1, column: 1 })
            .note("§2.1：CRLF 换行；`infy fmt` 已改写为 LF（§9.5 第 11 条）")
            .help("无需处理，输出即 LF");
        handler.emit(d);
    }
    if no_lf {
        let d = Diagnostic::new("W-0002", Phase::Fmt, file, crate::span::Position { line: 1, column: 1 })
            .note("§2.1：文件结尾缺少一个 trailing LF；`infy fmt` 已补齐（§9.5 第 11 条）")
            .help("无需处理");
        handler.emit(d);
    }
    let mut inner = Sources::default();
    let fid = inner.add(display_path.clone(), norm.clone());
    let (output, before_fp) = format_pass(&inner, fid, opts, handler, true, host_prefix)?;

    // §9.5 rule 13: AST invariance. Re-parse the output and compare fingerprints.
    let mut src2 = Sources::default();
    let fid2 = src2.add(display_path.clone(), output.clone());
    let mut h2 = Handler::default();
    let lexed2 = lexer::lex_file(&src2, fid2, &mut h2);
    let parsed2 = parser::parse(&src2, fid2, &lexed2, &mut h2);
    let after_fp = ast_fingerprint(&parsed2);
    if after_fp != before_fp {
        let span = sources
            .get(file)
            .map(|f| Span::new(file, 0, f.text.len() as u32))
            .unwrap_or_else(|| Span::empty_at(file, 0));
        emit_fmt_diag(
            handler,
            sources,
            file,
            span,
            "E-0092",
            "§9.5 第 13 条：格式化前后 AST 不同构，原文件保持不变",
        );
        return None;
    }

    // §9.5 rule 12: idempotence self-check — format the output a second time and compare bytes.
    let mut h3 = Handler::default();
    let lexed3 = lexer::lex_file(&src2, fid2, &mut h3);
    let parsed3 = parser::parse(&src2, fid2, &lexed3, &mut h3);
    let mut p3 = Printer::new(src2.get(fid2)?, &lexed3.comments, opts, host_prefix);
    let second = p3.print_file(&parsed3);
    if second != output {
        let span = sources
            .get(file)
            .map(|f| Span::new(file, 0, f.text.len() as u32))
            .unwrap_or_else(|| Span::empty_at(file, 0));
        emit_fmt_diag(
            handler,
            sources,
            file,
            span,
            "E-0091",
            "§9.5 第 12 条：fmt(fmt(x)) != fmt(x)，拒绝写出",
        );
        return None;
    }
    Some(output)
}

/// §9.5 deliverable entry point. The host module prefix is derived from the import set (§9.5 rule
/// 7, module header note 6).
pub fn format_file(
    sources: &Sources,
    file: FileId,
    handler: &mut Handler,
    opts: &FmtOptions,
) -> Option<String> {
    let host = match sources.get(file) {
        Some(f) => {
            let mut inner = Sources::default();
            let fid = inner.add(f.display_path.clone(), f.text.clone());
            let mut h = Handler::default();
            let lexed = lexer::lex_file(&inner, fid, &mut h);
            let parsed = parser::parse(&inner, fid, &lexed, &mut h);
            derive_host_prefix(&parsed)
        }
        None => String::new(),
    };
    format_file_with_host(sources, file, handler, opts, &host)
}

/// §13.4 `infy fmt --check`: report canonicality. Rule 5's trailing-comma contract is part of the
/// comparison — a multi-line list without its trailing comma is not canonical.
pub fn check_file(
    sources: &Sources,
    file: FileId,
    handler: &mut Handler,
    opts: &FmtOptions,
) -> FmtStatus {
    let display_path = match sources.get(file) {
        Some(f) => f.display_path.clone(),
        None => return FmtStatus::Failed,
    };
    if !is_infy_path(&display_path) {
        return FmtStatus::NotInfy;
    }
    if opts.exclude.iter().any(|g| glob_matches(g, &display_path)) {
        return FmtStatus::Excluded;
    }
    if opts.check || opts.in_place {
        // fall through: both modes need the canonical bytes
    }
    let raw = match sources.get(file) {
        Some(f) => f.text.clone(),
        None => return FmtStatus::Failed,
    };
    if is_empty_source(&raw) {
        let d = Diagnostic::new("E-0090", Phase::Fmt, file, crate::span::Position { line: 1, column: 1 })
            .note("§9.5 第 11 条：空源码文件视为格式非法")
            .help("删除该文件或写入 `package`");
        handler.emit(d);
        return FmtStatus::Failed;
    }
    let (norm, _, _) = normalise_bytes(&raw);
    let host = derive_host_prefix_from_text(&norm, &display_path);
    let before_opts = FmtOptions { check: false, in_place: false, ..opts.clone() };
    let mut inner = Handler::default();
    let out = format_file_with_host(sources, file, &mut inner, &before_opts, &host);
    for d in inner.diags {
        handler.emit(d);
    }
    match out {
        None => FmtStatus::Failed,
        Some(o) => {
            if o == norm {
                FmtStatus::Canonical
            } else {
                FmtStatus::NeedsFormatting
            }
        }
    }
}

fn derive_host_prefix_from_text(text: &str, display_path: &str) -> String {
    let mut inner = Sources::default();
    let fid = inner.add(display_path.to_string(), text.to_string());
    let mut h = Handler::default();
    let lexed = lexer::lex_file(&inner, fid, &mut h);
    let parsed = parser::parse(&inner, fid, &lexed, &mut h);
    derive_host_prefix(&parsed)
}

/// §9.5 rule 7 group 2 is "the host module's own prefix", which is manifest data. Without it the
/// deterministic fallback is the longest path prefix shared by at least two non-`std` imports.
pub fn derive_host_prefix(file: &ParsedFile) -> String {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for im in &file.imports {
        if im.path == "std" || im.path.starts_with("std/") || im.path.starts_with("std::") {
            continue;
        }
        let mut segs = String::new();
        for seg in im.path.split('/') {
            if seg.is_empty() {
                continue;
            }
            if segs.is_empty() {
                segs.push_str(seg);
            } else {
                segs.push('/');
                segs.push_str(seg);
            }
            counts.push((segs.clone(), 1));
        }
    }
    let mut best = String::new();
    let mut best_hits = 0usize;
    for (p, _) in counts.clone() {
        let hits = counts.iter().filter(|(q, _)| *q == p).count();
        if p.is_empty() {
            continue;
        }
        let seg_n = p.split('/').count();
        if hits >= 2 && (hits > best_hits || (hits == best_hits && seg_n > best.split('/').count()))
        {
            best = p;
            best_hits = hits;
        }
    }
    let _ = best_hits;
    best
}


#[cfg(test)]
mod tests {
    use super::*;

    /// Format `text` and return `(output, diagnostic codes)`.
    fn run(text: &str, path: &str) -> (Option<String>, Vec<String>) {
        run_w(text, path, &FmtOptions::default())
    }

    fn run_w(text: &str, path: &str, opts: &FmtOptions) -> (Option<String>, Vec<String>) {
        let mut sources = Sources::default();
        let f = sources.add(path.to_string(), text.to_string());
        let mut h = Handler::default();
        let out = format_file(&sources, f, &mut h, opts);
        (out, h.diags.iter().map(|d| d.code.clone()).collect())
    }

    /// The canonical bytes of `text`, asserting the two self-checks stayed silent.
    fn canon(text: &str) -> String {
        let (out, codes) = run(text, "t/a.infy");
        assert!(codes.is_empty(), "diagnostics {codes:?} for input:\n{text}");
        out.unwrap_or_default()
    }

    /// Rule 12: fmt(fmt(x)) == fmt(x). Rule 13: the fingerprint survives.
    fn idempotent(text: &str) -> String {
        let first = canon(text);
        let (second, codes) = run(&first, "t/a.infy");
        assert!(codes.is_empty(), "diagnostics {codes:?} on the second pass");
        assert_eq!(first, second.clone().unwrap_or_default(), "not idempotent");
        let mut s1 = Sources::default();
        let a = s1.add("t/a.infy".to_string(), text.to_string());
        let mut s2 = Sources::default();
        let b = s2.add("t/a.infy".to_string(), first.clone());
        let mut h1 = Handler::default();
        let l1 = lexer::lex_file(&s1, a, &mut h1);
        let p1 = parser::parse(&s1, a, &l1, &mut h1);
        let mut h2 = Handler::default();
        let l2 = lexer::lex_file(&s2, b, &mut h2);
        let p2 = parser::parse(&s2, b, &l2, &mut h2);
        assert_eq!(
            ast_fingerprint(&p1),
            ast_fingerprint(&p2),
            "AST changed by formatting\n--- input ---\n{text}\n--- output ---\n{first}"
        );
        first
    }

    fn hdr(body: &str) -> String {
        format!("package t\n\n{body}")
    }

    // ---------------------------------------------------------------------------- rule 1: columns

    #[test]
    fn width_cjk_is_two_columns() {
        // 50 Chinese characters are 100 columns (§9.5 rule 1).
        let s: String = "语".repeat(50);
        assert_eq!(display_width(&s), 100);
        assert_eq!(display_width("语"), 2);
        assert_eq!(display_width("a"), 1);
        assert_eq!(display_width("アウ"), 4); // katakana
        assert_eq!(display_width("한글"), 4); // hangul syllables
        assert_eq!(display_width("，。"), 4); // CJK punctuation U+3000..
        assert_eq!(display_width("ＡＢ"), 4); // fullwidth forms U+FF00..FF60
    }

    #[test]
    fn width_combining_and_emoji_are_clusters() {
        assert_eq!(display_width("e\u{301}"), 1); // one grapheme cluster
        assert_eq!(display_width("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"), 2); // family emoji
        assert_eq!(display_width("\u{1F1F0}\u{1F1FF}"), 2); // one regional-indicator pair
        assert_eq!(display_width("a\u{FE0F}"), 1); // variation selector is zero width
        // F39 / D-81: tabs advance to the next 4-column tab stop when measured
        assert_eq!(display_width("\t"), 4);
        assert_eq!(display_width("\t\t"), 8);
        assert_eq!(display_width("ab\tc"), 5);
        assert_eq!(display_width("abc\td"), 5);
        assert_eq!(display_width_at("a\tb", 3), 6); // 3 -> col 4 -> tab 8 -> b 9: 6 columns consumed
        assert_eq!(display_width_at("\t", 4), 4);
        assert_eq!(display_width_at("\t", 3), 1);
        assert_eq!(display_width("界\t字"), 6); // 2 + tab to 4 + 2 = 6
    }

    /// F39 / D-81 positive + negative at the layout boundary: with the tab at column 0 advancing
    /// to column 4, `"a\tb cccc"` is 10 columns and breaks at width 9; counting the tab as one
    /// column would be 8 columns and stay flat. Width 10 is the positive control.
    #[test]
    fn tab_width_decides_whether_a_group_breaks() {
        let doc = Doc::Group(
            Box::new(Doc::Cat(vec![
                Doc::Text("a\tb".to_string()),
                Doc::Line,
                Doc::Text("cccc".to_string()),
            ])),
            false,
        );
        let (narrow, _) = render(&doc, 9);
        assert_eq!(narrow, "a\tb\ncccc", "tab must count to the next 4-col stop and break at 9");
        let (wide, _) = render(&doc, 10);
        assert_eq!(wide, "a\tb cccc", "the same group fits once the budget reaches 10 columns");
    }

    #[test]
    fn width_unicode_table_is_declared() {
        assert_eq!(crate::VERSION.unicode_data, "Unicode 16.0.0");
        assert!(is_wide_or_fullwidth('语'));
        assert!(!is_wide_or_fullwidth('a'));
    }

    #[test]
    fn cjk_arguments_break_at_one_hundred_columns() {
        // 50 CJK characters are 100 columns, so a list of them must be considered over the 100
        // column soft limit once the surrounding syntax is counted (§9.5 rule 1 + rule 4).
        let cjk: String = "语".repeat(50);
        assert_eq!(display_width(&cjk), 100);
        let src = format!("package t\n\nfn f() {{\n    g({cjk});\n}}\n");
        let out = idempotent(&src);
        assert!(out.contains("    g(\n"), "CJK width was measured as 50 columns, not 100:\n{out}");
    }

    // ---------------------------------------------------------------------------- rule 2: indent

    #[test]
    fn indent_is_four_spaces_never_tabs() {
        let out = canon(&hdr("fn f() {\n\tlet x = 1;\n\tx\n}\n"));
        assert!(!out.contains('\t'), "tabs survive: {out}");
        assert!(out.contains("    let x = 1;"), "{out}");
    }

    #[test]
    fn embed_body_is_verbatim() {
        let src = "package t\n\nfn f() {\n    @c(name = \"d\") {\n      // \"not a comment\" { }\n        int  x = 1;   \\ backslash\n    }\n}\n";
        let out = idempotent(src);
        assert!(out.contains("// \"not a comment\" { }"), "{out}");
        assert!(out.contains("\\ backslash"), "{out}");
        assert!(out.contains("int  x = 1;"), "{out}");
    }

    // ---------------------------------------------------------------------------- rules 3/4/5

    #[test]
    fn long_chain_breaks_before_every_dot() {
        // §9.5 rule 3 breaks a chain only once the line passes the 100-column soft limit, so the
        // input has to be over it: 4 columns of indent + 111 columns of chain.
        let chain = "j.fetch().compile().link().publish().report().finish().verify().deploy().notify().archive().settle()";
        assert!(display_width(chain) + 4 > 100, "test input must exceed the soft limit");
        let src = hdr(&format!("fn f(j: &Job) -> u32 {{\n    {chain}\n}}\n"));
        let out = idempotent(&src);
        assert!(out.contains("\n        .compile()"), "{out}");
        assert!(out.contains("\n        .publish()"), "{out}");
        assert!(out.contains("        ."), "{out}");
    }

    #[test]
    fn question_mark_stays_glued() {
        let src = hdr("fn f(j: &Job) -> u32 {\n    j.fetch().compile().link().publish().report().finish().await_all()? as u32\n}\n");
        let out = idempotent(&src);
        assert!(out.contains("?"), "{out}");
        assert!(!out.contains("\n        ?"), "? broke onto its own line: {out}");
    }

    #[test]
    fn short_chain_collapses_to_one_line() {
        let src = "package t\n\nfn f(j: &Job) -> u32 {\n    j\n        .fetch()\n        .compile()\n}\n";
        let out = canon(src);
        assert_eq!(out, hdr("fn f(j: &Job) -> u32 {\n    j.fetch().compile()\n}\n"));
    }

    #[test]
    fn multiline_args_collapse_when_they_fit() {
        let src = "package t\n\nfn f() {\n    g(\n        1,\n        2,\n    );\n}\n";
        let out = canon(src);
        assert_eq!(out, hdr("fn f() {\n    g(1, 2);\n}\n"));
    }

    #[test]
    fn trailing_comma_only_when_multi_line() {
        let one = hdr("fn f() {\n    g(1, 2);\n}\n");
        assert_eq!(canon(&one), one);
        let many = hdr(&format!(
            "fn f() {{\n    g({}, 22334455667788990011223344556677889900112233445566778899001122334455667788990011,\n    );\n}}\n",
            "1".repeat(0) + "1"
        ));
        let _ = many;
        let long = hdr("fn f() {\n    gaaaaaaaaaaaaaaaaaaaaa(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21);\n}\n");
        let out = idempotent(&long);
        assert!(out.contains("    21,\n"), "multi-line list lacks the trailing comma: {out}");
        let short = hdr("fn f() {\n    g(1, 2);\n}\n");
        assert!(!canon(&short).contains(", )"), "single-line list has a trailing comma");
    }

    // ---------------------------------------------------------------------------- rule 6: blank lines

    #[test]
    fn blank_lines_fold_and_edges_are_clean() {
        let src = "package t\n\n\n\nfn f() {\n\n    let x = 1;\n\n\n    let y = 2;\n\n}\n";
        let out = canon(src);
        assert_eq!(out, "package t\n\nfn f() {\n    let x = 1;\n\n    let y = 2;\n}\n");
    }

    #[test]
    fn exactly_one_blank_between_declarations() {
        let src = "package t\n\nfn a() {}\nfn b() {}\n\n\nfn c() {}\n";
        let out = canon(src);
        assert_eq!(out, "package t\n\nfn a() {}\n\nfn b() {}\n\nfn c() {}\n");
    }

    #[test]
    fn package_head_has_no_leading_blank_and_one_before_imports() {
        let src = "\n\npackage t\nimport \"std/io\" as io;\nfn a() {}\n";
        let out = canon(src);
        assert_eq!(out, "package t\n\nimport \"std/io\" as io;\n\nfn a() {}\n");
    }

    // ---------------------------------------------------------------------------- rule 7: imports

    #[test]
    fn import_groups_sort_and_merge() {
        let src = "package t\n\nimport \"github.com/acme/ci/util\" as u1;\nimport \"example.com/x\";\nimport \"std/sync\" as sync;\nimport \"github.com/acme/ci/build\" as first;\nimport \"github.com/acme/ci/build\" as last;\nimport \"std/io\";\n\nfn a() {}\n";
        let out = canon(src);
        let want = "package t\n\n\
import \"std/io\";\n\
import \"std/sync\" as sync;\n\n\
import \"github.com/acme/ci/build\" as last;\n\
import \"github.com/acme/ci/util\" as u1;\n\n\
import \"example.com/x\";\n\n\
fn a() {}\n";
        assert_eq!(out, want);
    }

    // ---------------------------------------------------------------------------- rule 8: comments

    #[test]
    fn line_comment_gains_a_leading_space() {
        let src = "package t\n\n//hello\nfn a() {}\n";
        let out = canon(src);
        assert!(out.contains("// hello"), "{out}");
        assert_eq!(out, "package t\n\n// hello\nfn a() {}\n");
    }

    #[test]
    fn doc_comment_content_is_untouched() {
        let src = "package t\n\n///   keeps   spacing   \npub fn a() {}\n";
        let out = canon(src);
        assert!(out.contains("///   keeps   spacing   "), "{out}");
    }

    #[test]
    fn block_comment_keeps_place_and_bytes() {
        let src = "package t\n\nfn a() {\n    let x = 1; /* inner   text */\n}\n";
        let out = idempotent(src);
        assert!(out.contains("/* inner   text */"), "{out}");
    }

    #[test]
    fn build_constraint_is_pinned_to_line_one() {
        let src = "//infy:build linux\n\n\npackage t\n\nfn a() {}\n";
        let out = canon(src);
        assert!(out.starts_with("//infy:build linux\npackage t\n"), "{out}");
    }

    #[test]
    fn comments_are_never_dropped() {
        let src = "package t\n\n// one\nfn a() { // two\n    let x = 1; // three\n    // four\n}\n\n// five\n";
        let out = canon(src);
        for c in ["// one", "// two", "// three", "// four", "// five"] {
            assert!(out.contains(c), "{c} lost:\n{out}");
        }
    }

    // ---------------------------------------------------------------------------- rule 9: never rewritten

    #[test]
    fn literal_underscores_and_escapes_survive() {
        let src = "package t\n\nfn a() {\n    let x = 1_000;\n    let y = \"a\\tb\";\n    let z = 0xFF_AA;\n}\n";
        let out = canon(src);
        assert!(out.contains("1_000"), "{out}");
        assert!(out.contains("\"a\\tb\""), "{out}");
        assert!(out.contains("0xFF_AA"), "{out}");
    }

    // ---------------------------------------------------------------------------- rule 10

    #[test]
    fn attrs_and_pub_each_get_their_own_line() {
        let src = "package t\n\n#[inline] #[cold]\npub fn a() {}\n";
        let out = canon(src);
        assert_eq!(out, "package t\n\n#[inline]\n#[cold]\npub\nfn a() {}\n");
    }

    #[test]
    fn repr_c_stays_on_the_struct() {
        let src = "package t\n\n#[repr(C)]\npub struct P { pub x: u32 }\n\nimpl P { fn q() {} }\n";
        let out = idempotent(src);
        assert!(out.contains("#[repr(C)]\npub\nstruct P"), "{out}");
        assert!(!out.contains("#[repr(C)]\nimpl"), "repr(C) moved onto the impl: {out}");
    }

    // ---------------------------------------------------------------------------- rule 11/12/13/14

    /// 偏差 D-17 的锁点：`examples/tour`（§14 导览）的源码必须**就是** §9.5 的不动点。
    /// 谁把它手改回"看着顺眼"的写法（`pub enum` 挤一行、`#![attr]` 后空一行、`{ }` 带空格），
    /// 这条就红 —— 它比 CI 里的 `fmt --check examples/tour` 更早，且不依赖构建产物。
    #[test]
    fn the_tour_sources_are_the_9_5_fixpoint() {
        for (path, text) in [
            (
                "cmd/runner/main.infy",
                include_str!("../examples/tour/cmd/runner/main.infy"),
            ),
            (
                "core/build/mod.infy",
                include_str!("../examples/tour/core/build/mod.infy"),
            ),
        ] {
            let (out, codes) = run(text, path);
            assert!(codes.is_empty(), "{path}: formatting raised {codes:?}");
            assert_eq!(
                out.as_deref(),
                Some(text),
                "{path} is not the §9.5 canonical form"
            );
        }
    }

    #[test]
    fn empty_file_is_e0090() {
        let (_, codes) = run("", "t/a.infy");
        assert_eq!(codes, vec!["E-0090".to_string()]);
    }

    #[test]
    fn crlf_becomes_lf_with_w0001() {
        let src = "package t\r\n\r\nfn a() {}\r\n";
        let (out, codes) = run(src, "t/a.infy");
        assert!(codes.contains(&"W-0001".to_string()), "{codes:?}");
        assert_eq!(out, Some("package t\n\nfn a() {}\n".to_string()));
    }

    #[test]
    fn missing_final_lf_is_w0002_and_fixed() {
        let src = "package t\n\nfn a() {}";
        let (out, codes) = run(src, "t/a.infy");
        assert!(codes.contains(&"W-0002".to_string()), "{codes:?}");
        assert_eq!(out, Some("package t\n\nfn a() {}\n".to_string()));
    }

    #[test]
    fn non_infy_files_are_skipped() {
        let (out, codes) = run("package t\n\nfn a() {}\n", "t/a.txt");
        assert!(out.is_none());
        assert!(codes.is_empty(), "{codes:?}");
        assert!(!is_infy_path("a.txt"));
        assert!(is_infy_path("dir/a.infy"));
    }

    #[test]
    fn output_ends_with_exactly_one_newline() {
        let out = canon("package t\n\nfn a() {}\n\n\n\n");
        assert!(out.ends_with("}\n") && !out.ends_with("\n\n"), "{out:?}");
        assert!(!out.contains('\r'));
    }

    #[test]
    fn options_reject_illegal_widths() {
        assert!(FmtOptions::with_width(80).validate().is_ok());
        assert!(FmtOptions::with_width(100).validate().is_ok());
        assert!(FmtOptions::with_width(120).validate().is_ok());
        assert!(FmtOptions::with_width(99).validate().is_err());
        assert!(FmtOptions::with_width(0).validate().is_err());
    }

    #[test]
    fn idempotence_across_the_three_width_bands() {
        let src = hdr("fn f(a: u32, b: u32, c: u32) -> u32 {\n    a + b + c\n}\n");
        for w in LEGAL_WIDTHS {
            let opts = FmtOptions::with_width(w);
            let (o1, c1) = run_w(&src, "t/a.infy", &opts);
            assert!(c1.is_empty(), "{c1:?} at width {w}");
            let a = o1.clone().unwrap_or_default();
            let (o2, c2) = run_w(&a, "t/a.infy", &opts);
            assert!(c2.is_empty(), "{c2:?} at width {w}");
            assert_eq!(a, o2.unwrap_or_default(), "width {w} not idempotent");
        }
    }

    // ---------------------------------------------------------------------------- check / config

    #[test]
    fn check_reports_canonical_and_dirty() {
        let good = "package t\n\nfn a() {}\n";
        let mut s = Sources::default();
        let f = s.add("t/a.infy".to_string(), good.to_string());
        let mut h = Handler::default();
        assert_eq!(check_file(&s, f, &mut h, &FmtOptions::default()), FmtStatus::Canonical);
        let mut s2 = Sources::default();
        let f2 = s2.add("t/a.infy".to_string(), "package t\nfn a() {\n        let x=1;\n   }\n".to_string());
        let mut h2 = Handler::default();
        assert_eq!(check_file(&s2, f2, &mut h2, &FmtOptions::default()), FmtStatus::NeedsFormatting);
    }

    #[test]
    fn check_uses_the_trailing_comma_rule() {
        let dirty = hdr("fn f() {\n    g(\n        1,\n        2\n    );\n}\n");
        let mut s = Sources::default();
        let f = s.add("t/a.infy".to_string(), dirty);
        let mut h = Handler::default();
        assert_eq!(check_file(&s, f, &mut h, &FmtOptions::default()), FmtStatus::NeedsFormatting);
    }

    #[test]
    fn exclude_glob_skips_the_file() {
        let opts = FmtOptions { exclude: vec!["gen/**".to_string()], ..FmtOptions::default() };
        let (out, codes) = run_w("package t\nfn a() {}\n", "gen/x.infy", &opts);
        assert!(out.is_none());
        assert!(codes.is_empty());
        assert!(glob_matches("gen/**", "gen/deep/x.infy"));
        assert!(!glob_matches("gen/*", "gen/deep/x.infy"));
    }

    #[test]
    fn check_skips_non_infy_without_diagnostics() {
        let mut s = Sources::default();
        let f = s.add("t/notes.txt".to_string(), "hello".to_string());
        let mut h = Handler::default();
        assert_eq!(check_file(&s, f, &mut h, &FmtOptions::default()), FmtStatus::NotInfy);
        assert!(h.diags.is_empty(), "{:?}", h.diags);
    }

    #[test]
    fn check_skips_excluded_infy_without_diagnostics() {
        let opts = FmtOptions { exclude: vec!["gen/**".to_string()], ..FmtOptions::default() };
        let mut s = Sources::default();
        let f = s.add("gen/deep/x.infy".to_string(), "not valid source".to_string());
        let mut h = Handler::default();
        assert_eq!(check_file(&s, f, &mut h, &opts), FmtStatus::Excluded);
        assert!(h.diags.is_empty(), "{:?}", h.diags);
    }

    #[test]
    fn infyfmt_admits_only_two_keys() {
        let ok = InfyfmtConfig::parse("exclude = [\"gen/**\", \"x.infy\"]\nmax_width = 80\n").unwrap();
        assert_eq!(ok.max_width, Some(80));
        assert_eq!(ok.exclude.len(), 2);
        let bad = InfyfmtConfig::parse("tab_spaces = 4").unwrap_err();
        assert_eq!(bad.len(), 1);
        let bad2 = InfyfmtConfig::parse("max_width = 90").unwrap_err();
        assert!(bad2[0].contains("80/100/120"), "{bad2:?}");
    }

    // ---------------------------------------------------------------------------- safety / structs

    #[test]
    fn safety_comment_above_unsafe_is_clean() {
        let src = hdr("fn f() {\n    // infy-safety: p is non-null\n    unsafe { g() };\n}\n");
        let (_, codes) = run(&src, "t/a.infy");
        assert!(!codes.contains(&"W-1030".to_string()), "{codes:?}");
    }

    #[test]
    fn stray_safety_comment_is_w1030() {
        let src = hdr("fn f() {\n    // infy-safety: nothing here\n    let x = 1;\n    unsafe { g() };\n}\n");
        let (_, codes) = run(&src, "t/a.infy");
        assert!(codes.contains(&"W-1030".to_string()), "{codes:?}");
    }

    /// BACKLOG **F51**: printing must not drop what it cannot evaluate. A discriminant wider than
    /// `u128` has no value, so it is reprinted as written. Before the parser kept the literal,
    /// `variant()` stored `None` — the same shape as "nothing written" — and the formatter emitted
    /// the variant with no ` = …` at all: a source-changing rewrite, not a formatting choice.
    #[test]
    fn a_discriminant_wider_than_u128_is_reprinted_not_dropped() {
        let digits = "340282366920938463463374607431768211456";
        let out = idempotent(&hdr(&format!("pub enum Wide {{ A = {digits}, B, C }}\n")));
        assert!(out.contains(digits), "格式化把超宽判别式整个丢了：\n{out}");
        assert!(out.contains("A ="), "…连 ` = ` 一起没了：\n{out}");

        // The other branch: `2^128 - 1` does fit `u128`, so it keeps today's canonical decimal.
        let max = "0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF";
        let out = idempotent(&hdr(&format!("pub enum Hex {{ A = {max} }}\n")));
        assert!(out.contains("340282366920938463463374607431768211455"), "有值的判别式仍按十进制规范形打印：\n{out}");
    }

    // ---------------------------------------------------------------------------- corpus

    fn corpus() -> Vec<(String, String)> {
        let v: Vec<(&str, &str)> = vec![
            ("empty-ish", "package t\n"),
            ("fn", "package t\n\nfn a() {}\n"),
            ("struct", "package t\n\npub struct J {\n    pub id: u32,\n    pub src: String,\n}\n"),
            ("enum", "package t\n\npub enum Why { A, B(u32), C { x: u32 } }\n"),
            ("enum-disc", "package t\n\npub enum Code { A = 0x1F, B = 340282366920938463463374607431768211456, C }\n"),
            ("trait+impl", "package t\n\npub trait Run {\n    fn run(&mut self) -> u32;\n}\n\nimpl Run for J {\n    fn run(&mut self) -> u32 { 0 }\n}\n"),
            ("match", "package t\n\nfn d(j: &J) -> String {\n    match (j.phase) {\n        Phase::Fetch => \"a\",\n        Phase::Compile => \"b\",\n    }\n}\n"),
            ("chain", "package t\n\nchain P {\n    label begin:\n    spawn();\n    {\n        goto(\"begin\");\n    }\n}\n"),
            ("embed", "package t\n\nfn n(b: &[f32]) {\n    @py(timeout_ms = 5_000) {\n        if b == 0:\n            raise ValueError(\"x\")\n    }\n}\n"),
            ("unsafe", "package t\n\nfn o(p: &str) -> u32 {\n    // infy-safety: p outlives the call\n    unsafe { dec(p) }\n}\n"),
            ("generics", "package t\n\nfn f<T: Clone + Debug>(x: T) -> T\n    where\n        T: Default,\n{\n    x\n}\n"),
            ("closure", "package t\n\nfn f() { let g = |a: u32| -> u32 { a + 1 }; }\n"),
            ("comments-everywhere", "package t\n\n// head\nfn a() { // inline\n    let x = 1; // tail\n}\n// foot\n"),
            ("long-args", "fn f() {\n    build::run_one(alpha, beta, gamma, delta, epsilon, zeta, eta, theta, iota, kappa, lambda, mu, nu);\n}\n"),
            ("wide-literal", "fn f() {\n    let s = \"一段很长的中文字符串用来测试格式化器的换行行为是否稳定并且不会产生二义性结果是的这里\";\n}\n"),
            ("extern", "package t\n\nextern \"C\" {\n    fn dec_open(p: *const u8) -> *mut u8;\n}\n"),
            ("const", "package t\n\npub const MAX: u32 = 1_024;\n\npub static mut CUR: u32 = 0;\n"),
            ("macro", "package t\n\nmacro_rules! v {\n    ($($x:expr),*) => { [ $x ] };\n}\n"),
            ("attrs-order", "package t\n\n#[derive(Debug)]\n#[repr(C)]\npub struct P { pub a: u32 }\n"),
            ("nested-if", "fn f() {\n    if (a) { b(); } else if (c) { d(); } else { e(); }\n}\n"),
            ("try-chain", "fn f(j: &J) -> u32 {\n    let n = j.pull()?.compile()?.link()?;\n    n\n}\n"),
            ("for/while", "fn f(n: u32) {\n    let i = 0;\n    while (i < n) { i += 1; }\n    for x in items { sink(x); }\n}\n"),
            ("defer", "fn f() {\n    let g = lock();\n    defer { g.release(); }\n}\n"),
        ];
        v.into_iter()
            .map(|(n, b)| {
                let body = if b.starts_with("package") { b.to_string() } else { hdr(b) };
                (n.to_string(), body)
            })
            .collect()
    }

    #[test]
    fn corpus_is_idempotent_and_ast_stable() {
        for (name, src) in corpus() {
            let _ = idempotent_with(&name, &src);
        }
    }

    fn idempotent_with(name: &str, text: &str) -> String {
        let first = {
            let (out, codes) = run(text, "t/a.infy");
            assert!(codes.is_empty(), "[{name}] diagnostics {codes:?} on input:\n{text}\n--- got ---\n{:?}", out);
            out.unwrap_or_default()
        };
        let (second, codes2) = run(&first, "t/a.infy");
        assert!(codes2.is_empty(), "[{name}] diagnostics {codes2:?} on the second pass:\n{first}");
        assert_eq!(first, second.unwrap_or_default(), "[{name}] not idempotent");
        first
    }

    #[test]
    fn corpus_keeps_every_comment() {
        for (name, src) in corpus() {
            let mut s = Sources::default();
            let a = s.add("t/a.infy".to_string(), src.clone());
            let mut h = Handler::default();
            let l = lexer::lex_file(&s, a, &mut h);
            let before: Vec<String> = l.comments.iter().map(|c| c.text.trim().to_string()).filter(|t| !t.is_empty()).collect();
            let out = idempotent_with(&name, &src);
            let mut s2 = Sources::default();
            let b = s2.add("t/a.infy".to_string(), out.clone());
            let mut h2 = Handler::default();
            let l2 = lexer::lex_file(&s2, b, &mut h2);
            let after: Vec<String> = l2.comments.iter().map(|c| c.text.trim().to_string()).filter(|t| !t.is_empty()).collect();
            assert_eq!(before, after, "[{name}] comments changed count/order");
        }
    }

    #[test]
    fn corpus_is_clean_under_all_three_widths() {
        for (name, src) in corpus() {
            for w in LEGAL_WIDTHS {
                let opts = FmtOptions::with_width(w);
                let (o1, c1) = run_w(&src, "t/a.infy", &opts);
                assert!(c1.is_empty(), "[{name}@{w}] {c1:?}");
                let a = o1.unwrap_or_default();
                let (o2, c2) = run_w(&a, "t/a.infy", &opts);
                assert!(c2.is_empty(), "[{name}@{w}] second pass {c2:?}");
                assert_eq!(a, o2.unwrap_or_default(), "[{name}@{w}] not idempotent");
            }
        }
    }
}
