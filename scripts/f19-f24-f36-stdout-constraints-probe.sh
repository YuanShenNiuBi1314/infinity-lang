#!/usr/bin/env bash
# 2026-12-30 命令级探针：F19 stdout 通道 + F72 fmt.fmt/focus_count + F24 W-0003 + F36 单条诊断。
#
# 覆盖：
#   1. check/build/run：std.fmt.fmt("fc={} v={}", fc, 42u32) + std.io.write/write_line，
#      stdout 逐字节等于 `out: fc=1 v=42\n`，生成 C 含 infy_focus_count_named/infy_fmt_run/
#      infy_io_write/infy_io_write_line
#   2. F24：//infy:build linux && windows 在 strict 下 = 1 条 W-0003 且 exit 2；
#      [lints] W-0003="allow" 后 exit 0；linux || windows = 0 条 W-0003
#   3. F36：let union 只报 1 条 E-0020（无 E-0053 级联）；#[derive(Nope)] 只报 1 条 E-0410
# 只写 target/scratch/f19f24f36 与 logs/；默认干跑，--apply 才执行。
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO" || exit 1
INFY="${INFY:-$REPO/target/release/infy}"
[ -x "$INFY" ] || INFY="$REPO/target/debug/infy"
S="target/scratch/f19f24f36"
LOG="logs/f19-f24-f36-stdout-constraints-probe.log"
mkdir -p "$(dirname "$LOG")"
log() { printf '%s  %s\n' "$(date '+%F %T')" "$1" >> "$LOG"; }

if [ "${1:-}" != "--apply" ]; then
  echo "DRY RUN — 将执行的步骤（加 --apply 才真跑）："
  echo "  1 组合模块：std.fmt.fmt + std.chain.focus_count + std.io.write/write_line -> stdout 逐字节比对"
  echo "  2 F24：恒假约束 strict W-0003 exit 2；allow 后 exit 0；可满足约束零 W-0003"
  echo "  3 F36：let union 单条 E-0020；#[derive(Nope)] 单条 E-0410"
  log "DRYRUN no writes"
  exit 0
fi

FAILS=0
note() { printf '  %s  %-22s — %s\n' "$1" "$2" "$3"; log "$1 $2 $3"; [ "$1" = PASS ] || FAILS=$((FAILS + 1)); }
mkmod() { # mkmod <dir> <name> <manifest_tail>
  local d="$1" name="$2" tail="${3:-}"
  rm -rf "$d"; mkdir -p "$d/cmd/demo"
  printf '[module]\npath = "example/%s"\nversion = "0.1.0"\ninfy = "2.0"\n\n[profile]\noverflow = "panic"\nopt_level = 0\n%s\n[[bin]]\nname = "%s"\npath = "cmd/demo"\n' \
    "$name" "$tail" "$name" > "$d/MODULE.infy.toml"
}
count_code() { grep -o "$1" "$2" 2>/dev/null | wc -l | tr -d ' '; }

[ -x "$INFY" ] || { echo "no infy binary at $INFY" >&2; exit 1; }
rm -rf "$S"; mkdir -p "$S"

# ---- 1. combined F19 + F72 ----
A="$S/combined"
mkmod "$A" combined
cat > "$A/cmd/demo/main.infy" <<'INFY'
#![entry_chain = "Main"]

package demo

chain Main {
    emit();
}

fn emit() -> u32 {
    let fc = std.chain.focus_count("Main");
    let line = std.fmt.fmt("fc={} v={}", fc, 42u32);
    let w1 = std.io.write("out: ");
    let w2 = std.io.write_line(line);
    match (w2) {
        Ok(_) => 0u32,
        Err(_) => 1u32,
    }
}
INFY
python3 - "$S/expected.bin" <<'PY'
import sys
open(sys.argv[1], "wb").write("out: fc=1 v=42\n".encode("utf-8"))
PY
"$INFY" check "$A" >"$S/check.log" 2>&1
if [ $? -eq 0 ] && grep -q "check ok" "$S/check.log"; then
  note PASS check "check ok"
else
  note FAIL check "$(tail -5 "$S/check.log" | tr '\n' ' ')"
fi
"$INFY" build "$A" >"$S/build.log" 2>&1
if [ $? -eq 0 ] && grep -q "artifact ok" "$S/build.log"; then
  CFILE="$(find "$A/.infy-build" -type f -name 'combined.c' | head -1)"
  EXE="$(find "$A/.infy-build" -type f -name combined | head -1)"
  missing=""
  for sym in infy_focus_count_named infy_fmt_run infy_io_write infy_io_write_line; do
    grep -q "$sym" "$CFILE" || missing="$missing $sym"
  done
  if [ -z "$missing" ] && [ -x "$EXE" ]; then
    note PASS build-native "生成 C 含 4 个运行入口；产物 $(wc -c < "$EXE") 字节"
  else
    note FAIL build-native "缺符号:$missing，EXE=$EXE"
  fi
else
  note FAIL build "$(tail -8 "$S/build.log" | tr '\n' ' ')"
fi
if [ -n "${EXE:-}" ] && [ -x "$EXE" ]; then
  (cd "$A" && timeout 10 "$REPO/$EXE") >"$S/out.bin" 2>"$S/err.bin"; rc=$?
  if [ "$rc" = 0 ] && cmp -s "$S/expected.bin" "$S/out.bin" && [ ! -s "$S/err.bin" ]; then
    note PASS run-stdout "exit 0，stdout 逐字节相等（$(wc -c < "$S/out.bin") 字节）"
  else
    note FAIL run-stdout "rc=$rc stdout=[$(cat "$S/out.bin")] stderr=$(head -3 "$S/err.bin" | tr '\n' ' ')"
  fi
fi

# ---- 2. F24 W-0003 ----
B="$S/w3bad"
mkmod "$B" w3bad
printf '#![infy_version = "2.0"]\n\npackage demo\n\nfn main() { }\n' > "$B/cmd/demo/main.infy"
printf '//infy:build linux && windows\n\npackage demo\n\npub fn dead() { }\n' > "$B/cmd/demo/dead.infy"
"$INFY" check "$B" >"$S/w3bad.out" 2>&1; rc=$?
n=$(count_code 'W-0003' "$S/w3bad.out")
if [ "$rc" = 2 ] && [ "$n" = 1 ] && grep -q '构建约束恒 false' "$S/w3bad.out"; then
  note PASS w3-strict "恒假约束 strict：1 条 W-0003，exit 2"
else
  note FAIL w3-strict "rc=$rc W-0003×$n $(tail -3 "$S/w3bad.out" | tr '\n' ' ')"
fi

C="$S/w3allow"
mkmod "$C" w3allow $'[lints]\nW-0003 = "allow"'
printf '#![infy_version = "2.0"]\n\npackage demo\n\nfn main() { }\n' > "$C/cmd/demo/main.infy"
printf '//infy:build linux && windows\n\npackage demo\n\npub fn dead() { }\n' > "$C/cmd/demo/dead.infy"
"$INFY" check "$C" >"$S/w3allow.out" 2>&1; rc=$?
n=$(count_code 'W-0003' "$S/w3allow.out")
if [ "$rc" = 0 ] && [ "$n" = 0 ]; then
  note PASS w3-allow "W-0003=allow 后 exit 0，零命中"
else
  note FAIL w3-allow "rc=$rc W-0003×$n $(tail -3 "$S/w3allow.out" | tr '\n' ' ')"
fi

D="$S/w3good"
mkmod "$D" w3good
printf '#![infy_version = "2.0"]\n\npackage demo\n\nfn main() { }\n' > "$D/cmd/demo/main.infy"
printf '//infy:build linux || windows\n\npackage demo\n\npub fn live() { }\n' > "$D/cmd/demo/live.infy"
"$INFY" check "$D" >"$S/w3good.out" 2>&1; rc=$?
n=$(count_code 'W-0003' "$S/w3good.out")
if [ "$rc" = 0 ] && [ "$n" = 0 ]; then
  note PASS w3-sat "linux || windows：exit 0，零误报 W-0003"
else
  note FAIL w3-sat "rc=$rc W-0003×$n $(tail -3 "$S/w3good.out" | tr '\n' ' ')"
fi

# ---- 3. F36 single diagnostic ----
E="$S/f36reserved"
mkmod "$E" f36reserved
printf '#![infy_version = "2.0"]\n\npackage demo\n\nfn main() { let union = 1u32; }\n' > "$E/cmd/demo/main.infy"
"$INFY" check "$E" >"$S/reserved.out" 2>&1; rc=$?
n=$(count_code 'E-0020' "$S/reserved.out"); cas=$(count_code 'E-0053' "$S/reserved.out")
if [ "$rc" = 2 ] && [ "$n" = 1 ] && [ "$cas" = 0 ]; then
  note PASS f36-reserved "let union：1 条 E-0020，0 条 E-0053，exit 2"
else
  note FAIL f36-reserved "rc=$rc E-0020×$n E-0053×$cas"
fi

F="$S/f36derive"
mkmod "$F" f36derive
printf '#![infy_version = "2.0"]\n\npackage derive_demo\n\n#[derive(Nope)]\npub enum Phase { Fetch }\n\nfn main() { }\n' > "$F/cmd/demo/main.infy"
"$INFY" check "$F" >"$S/derive.out" 2>&1; rc=$?
n=$(count_code 'E-0410' "$S/derive.out")
if [ "$rc" = 2 ] && [ "$n" = 1 ]; then
  note PASS f36-derive "未知 derive：1 条 E-0410，exit 2"
else
  note FAIL f36-derive "rc=$rc E-0410×$n $(tail -3 "$S/derive.out" | tr '\n' ' ')"
fi

log "SUMMARY fails=$FAILS"
echo "SUMMARY fails=$FAILS"
exit $(( FAILS == 0 ? 0 : 1 ))
