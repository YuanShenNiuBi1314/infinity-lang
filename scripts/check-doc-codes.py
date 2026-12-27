#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F68: cross-check every diagnostic code quoted in the project's own truth sources.

Why: BACKLOG F16 once accepted a task against `E-0580`/`E-0583`, codes that never existed in
§9.7 or `src/codes.rs` (05xx stopped at `E-0570`).  A plan written against a phantom code is
unreviewable, so this script turns the one-off human check into a mechanical gate.

Sources checked:
  1. `src/codes.rs`        -- the implementation table (ground truth for this toolchain).
  2. `spec/infinity_lang_spec.md` -- every `| X-nnnn |` table row in the spec must exist in
     `codes.rs` (the spec writes W-/R- rows in other table shapes, so the reverse direction is
     not claimed here; `codes.rs` itself is the ground truth for the implementation list).
  3. `docs/BACKLOG.md` §1  -- the task list quoted codes must exist.
  4. `docs/RUNLOG.md`      -- the append-only ledger quoted codes must exist.

The only accepted non-codes are `E-0580` and `E-0583`: they are named in exactly one context,
"this citation was a false account and does not exist", and they must stay visible as history
rather than be silently rewritten.  Any other unknown code is a failure.

Read-only. Writes a summary line to `logs/check-doc-codes.log`; exit 0 = all resolved, 1 = gap.
"""
from __future__ import annotations

import io
import os
import re
import sys
from typing import Dict, List, Set, Tuple

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOG = os.path.join(ROOT, "logs", "check-doc-codes.log")
CODES_RS = os.path.join(ROOT, "src", "codes.rs")
SPEC = os.path.join(ROOT, "spec", "infinity_lang_spec.md")
BACKLOG = os.path.join(ROOT, "docs", "BACKLOG.md")
RUNLOG = os.path.join(ROOT, "docs", "RUNLOG.md")

CODE_RE = re.compile(r"\b[EWRN]-\d{4}\b")
RS_CODE_RE = re.compile(r'code:\s*"([EWRN]-\d{4})"')
SPEC_ROW_RE = re.compile(r"^\|\s*([EWRN]-\d{4})\s*\|", re.M)

# Codes that are deliberately absent from `src/codes.rs`: (reason).
KNOWN_NON_CODES: Dict[str, str] = {
    "E-0580": "BACKLOG F16 historical false account: never existed, must stay visible as history",
    "E-0583": "BACKLOG F16 historical false account: never existed, must stay visible as history",
}

def read(path: str) -> str:
    with io.open(path, encoding="utf-8") as f:
        return f.read()


def rs_codes() -> Set[str]:
    return set(RS_CODE_RE.findall(read(CODES_RS)))


def spec_codes() -> Set[str]:
    # Rows look like `| E-0110 | 标题 | 例子 | 出路 |`. Limit to the diagnostic-code section by
    # accepting only 4-digit X-nnnn rows anywhere in the spec; other tables do not use that shape.
    return set(SPEC_ROW_RE.findall(read(SPEC)))


def backlog_section_1() -> Tuple[str, int]:
    text = read(BACKLOG)
    m = re.search(r"^## 1\..*$", text, re.M)
    if not m:
        raise SystemExit("BACKLOG: `## 1.` heading not found")
    start = m.start()
    end_m = re.search(r"^## 2\..*$", text[m.end():], re.M)
    if not end_m:
        raise SystemExit("BACKLOG: `## 2.` heading not found")
    return text[start:m.end() + end_m.start()], text[:start].count("\n")


def scan(text: str, base_line: int, codes: Set[str], label: str):
    unknown: List[str] = []
    resolved = 0
    historical = 0
    for offset, line in enumerate(text.splitlines()):
        for code in CODE_RE.findall(line):
            if code in codes:
                resolved += 1
            elif code in KNOWN_NON_CODES:
                historical += 1
            else:
                unknown.append("%s:%d: `%s` 不在 src/codes.rs（%s）" % (label, base_line + offset + 1, code, line.strip()[:120]))
    return resolved, historical, unknown


def main() -> int:
    codes = rs_codes()
    problems: List[str] = []
    if len(codes) < 200:
        problems.append("src/codes.rs 只解析出 %d 条码（应 >=200）" % len(codes))

    spec = spec_codes()
    for c in sorted(spec - codes):
        problems.append("spec/infinity_lang_spec.md 的表行 `%s` 不在 src/codes.rs" % c)

    sec1, sec1_line = backlog_section_1()
    r1, h1, u1 = scan(sec1, sec1_line, codes, "docs/BACKLOG.md §1")
    problems.extend(u1)

    run = read(RUNLOG)
    r2, h2, u2 = scan(run, 0, codes, "docs/RUNLOG.md")
    problems.extend(u2)

    summary = ("%s codes=%d spec=%d backlog_s1 resolved=%d historical_non_codes=%d "
               "runlog resolved=%d historical_non_codes=%d problems=%d"
               % ("PASS" if not problems else "FAIL", len(codes), len(spec), r1, h1, r2, h2, len(problems)))
    log_dir = os.path.dirname(LOG)
    if not os.path.isdir(log_dir):
        os.makedirs(log_dir)
    with io.open(LOG, "a", encoding="utf-8", newline="\n") as f:
        f.write(summary + "\n")
    print(summary)
    for p in problems:
        print("  - " + p)
    return 0 if not problems else 1


if __name__ == "__main__":
    sys.exit(main())
