#!/usr/bin/env bash
# F19 (§10.15 / D-80) 命令级探针：INFY 源码里的 std.io.write / write_line 真的写出 stdout。
#
# 覆盖：
#   * 显式 `std.io.write("...")` 与 `import "std/io" as io` 别名 `io.write_line(fmt!(...))`
#   * 返回 `Result<(), IoErr>`：正常写走 Ok；stdout 重定向到 /dev/full 时走 Err → R-0002 exit 3
#   * 生成 C 含 infy_io_write / infy_io_write_line；stdout 逐字节等于 UTF-8 期望（无 CRLF 改写）
# 只写 target/scratch/f19stdout 与 logs/；默认干跑，--apply 才真跑。
#
# 用法：bash scripts/f19-stdout-probe.sh            # 干跑
#       bash scripts/f19-stdout-probe.sh --apply    # 真跑
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO" || exit 1
INFY="${INFY:-$REPO/target/release/infy}"
[ -x "$INFY" ] || INFY="$REPO/target/debug/infy"
S="target/scratch/f19stdout"
LOG="logs/f19-stdout-probe.log"
mkdir -p "$(dirname "$LOG")"
log() { printf '%s  %s\n' "$(date '+%F %T')" "$1" >> "$LOG"; }

if [ "${1:-}" != "--apply" ]; then
  echo "DRY RUN — 将执行的步骤（加 --apply 才真跑）："
  echo "  1 rm -rf $S；写最小 module（MODULE.infy.toml + cmd/demo/main.infy）"
  echo "  2 $INFY check $S/mod → exit 0"
  echo "  3 $INFY build $S/mod → 生成 C 含 infy_io_write / infy_io_write_line"
  echo "  4 运行产物，stdout 逐字节等于 UTF-8 期望：第一行 值=42\\n"
  echo "  5 stdout 重定向 /dev/full，写失败走 Err → R-0002 exit 3"
  log "DRYRUN no writes"
  exit 0
fi

FAILS=0
note() { printf '  %s  %s — %s\n' "$1" "$2" "$3"; log "$1 $2 $3"; [ "$1" = PASS ] || FAILS=$((FAILS + 1)); }

if [ ! -x "$INFY" ]; then
  echo "no infy binary at $INFY (build it first: cargo build --offline -j 1 --bin infy)" >&2
  exit 1
fi
rm -rf "$S"; mkdir -p "$S/mod/cmd/demo"
cat > "$S/mod/MODULE.infy.toml" <<'TOML'
[module]
path    = "example/f19stdout"
version = "0.1.0"
infy    = "2.0"

[profile]
overflow  = "panic"
opt_level = 0

[[bin]]
name = "f19stdout"
path = "cmd/demo"
TOML
cat > "$S/mod/cmd/demo/main.infy" <<'INFY'
#![entry_chain = "Main"]

package demo

import "std/io" as io;

chain Main {
    emit();
}

fn emit() -> u32 {
    let a = std.io.write("第一行 ");
    let tag = match (a) {
        Ok(_) => 1u32,
        Err(_) => {
            let z: u32 = 0u32;
            1u32 / z
        }
    };
    let b = io.write_line(fmt!("值={}", 42u32));
    match (b) {
        Ok(_) => tag,
        Err(_) => {
            let z: u32 = 0u32;
            1u32 / z
        }
    }
}
INFY
python3 - "$S/expected.bin" <<'PY'
import sys
open(sys.argv[1], "wb").write("第一行 值=42\n".encode("utf-8"))
PY

"$INFY" check "$S/mod" >"$S/check.log" 2>&1
if [ $? -eq 0 ] && grep -q "check ok" "$S/check.log"; then
  note PASS check "check ok"
else
  note FAIL check "$(tail -5 "$S/check.log" | tr '\n' ' ')"
  exit 1
fi

"$INFY" build "$S/mod" >"$S/build.log" 2>&1
if [ $? -ne 0 ] || ! grep -q "artifact ok" "$S/build.log"; then
  note FAIL build "$(tail -8 "$S/build.log" | tr '\n' ' ')"
  exit 1
fi
CFILE="$(find "$S/mod/.infy-build" -type f -name 'f19stdout.c' | head -1)"
[ -z "$CFILE" ] && CFILE="$(find "$S/mod/.infy-build" -type f -name '*.c' | head -1)"
EXE="$(find "$S/mod/.infy-build" -type f -name f19stdout | head -1)"
if [ -z "$CFILE" ] || [ -z "$EXE" ] || [ ! -x "$EXE" ]; then
  note FAIL locate "找不到生成 C ($CFILE) 或产物 ($EXE)"
  exit 1
fi
note PASS build "产物 $(wc -c < "$EXE") 字节；生成 C $(wc -l < "$CFILE") 行"

missing=""
for sym in infy_io_write infy_io_write_line; do
  grep -q "$sym" "$CFILE" || missing="$missing $sym"
done
if [ -z "$missing" ]; then
  note PASS native-symbols "生成 C 含 infy_io_write / infy_io_write_line"
else
  note FAIL native-symbols "生成 C 缺:$missing"
fi

(cd "$S/mod" && timeout 10 "$REPO/$EXE") >"$S/out.bin" 2>"$S/err.bin"; rc=$?
if [ "$rc" = 0 ] && cmp -s "$S/expected.bin" "$S/out.bin" && [ ! -s "$S/err.bin" ]; then
  note PASS run-stdout "exit 0，stdout 逐字节等于期望（$(wc -c < "$S/out.bin") 字节），stderr 空"
else
  note FAIL run-stdout "rc=$rc stdout=$(od -An -tx1 "$S/out.bin" | tr '\n' ' ' | cut -c1-120) stderr=$(head -2 "$S/err.bin" | tr '\n' ' ')"
fi

if [ -w /dev/full ]; then
  (cd "$S/mod" && timeout 10 "$REPO/$EXE") >/dev/full 2>"$S/full.err"; rc=$?
  if [ "$rc" = 3 ] && grep -q "runtime\[R-0002\]" "$S/full.err"; then
    note PASS run-enospc "stdout=/dev/full → write 返回 Err → R-0002 exit 3（错误未吞）"
  else
    note FAIL run-enospc "rc=$rc stderr=$(head -4 "$S/full.err" | tr '\n' ' ')"
  fi
else
  note FAIL run-enospc "本机没有可写 /dev/full，无法验证写失败路径"
fi

log "SUMMARY fails=$FAILS"
echo "SUMMARY fails=$FAILS"
exit $(( FAILS == 0 ? 0 : 1 ))
