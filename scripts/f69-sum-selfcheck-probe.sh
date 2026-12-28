#!/usr/bin/env bash
# F69 命令级探针：真产物启动时的 `.inf sum` 运行时自校验。
#
# 链路：scratch module + 一条 `dirh` 的 MODULE.infy.lock → `infy build`（阶段 [8] 把期望集编进
# 宿主镜像、阶段 [9] 把同一行写进 .inf sum）→ 直接运行产物：
#   good             → exit 0，stderr 不含 E-0560
#   bad-swap         → 把 blob 里该行 dirhash 字符串改一个 base64 字符，运行时逐行取三个池串比对失败
#                      ⇒ §9.2 形态 `error[E-0560]: 校验和不匹配` + exit 3（不是静默运行）
#   bad-ragged       → meta 的 sum.len 改成 13（非 12 整数倍）⇒ exit 3 + 「12 的整数倍」
#   bad-count        → meta 的 sum.len 改成 24（2 行 vs 锁 1 行）⇒ exit 3 + 「条数不符」
# 只写 target/scratch/f69 与 logs/；默认干跑，--apply 才真跑。
#
# 用法：bash scripts/f69-sum-selfcheck-probe.sh            # 干跑
#       bash scripts/f69-sum-selfcheck-probe.sh --apply    # 真跑
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO" || exit 1
INFY="${INFY:-$REPO/target/release/infy}"
[ -x "$INFY" ] || INFY="$REPO/target/debug/infy"
S="target/scratch/f69"
LOG="logs/f69-sum-selfcheck-probe.log"
mkdir -p "$(dirname "$LOG")"
log() { printf '%s  %s\n' "$(date '+%F %T')" "$1" >> "$LOG"; }

if [ "${1:-}" != "--apply" ]; then
  echo "DRY RUN — 将执行的步骤（加 --apply 才真跑）："
  echo "  1 rm -rf $S；写最小 module（cmd/demo/main.infy + MODULE.infy.lock 一条 dirh）"
  echo "  2 $INFY build $S/mod → 产物 $S/mod/.infy-build/<triple>/f69demo"
  echo "  3 直接运行 good 产物 => 期望 exit 0 且 stderr 无 E-0560"
  echo "  4 Python 只做字节手术：改 blob 里 dirhash 串 / meta sum.len=13 / meta sum.len=24"
  echo "  5 三个坏产物分别运行 => 期望 exit 3 + error[E-0560]: 校验和不匹配（各自关键字）"
  log "DRYRUN no writes"
  exit 0
fi

FAILS=0
note() { printf '  %s  %s — %s\n' "$1" "$2" "$3"; log "$1 $2 $3"; [ "$1" = PASS ] || FAILS=$((FAILS + 1)); }

rm -rf "$S"; mkdir -p "$S/mod/cmd/demo"
if [ ! -x "$INFY" ]; then
  echo "no infy binary at $INFY (build it first: cargo build --offline -j 1 --bin infy)" >&2
  exit 1
fi
cat > "$S/mod/MODULE.infy.toml" <<'TOML'
[module]
path    = "example/f69demo"
version = "0.1.0"
infy    = "2.0"

[profile]
overflow  = "panic"
opt_level = 0

[[bin]]
name = "demo"
path = "cmd/demo"
TOML
cat > "$S/mod/cmd/demo/main.infy" <<'INFY'
#![entry_chain = "Demo"]

package demo

chain Demo {
    tick();
}

fn tick() -> u32 {
    let a: u32 = 1u32;
    a + 1u32
}
INFY
H_OK="h1:ERERERERERERERERERERERERERERERERERERERERERE="
printf 'req dep/core 1.2.3\ndirh dep/core 1.2.3 %s\n' "$H_OK" > "$S/mod/MODULE.infy.lock"

"$INFY" build "$S/mod" >"$S/build.log" 2>&1
if [ $? -ne 0 ]; then
  note FAIL build "$(tail -3 "$S/build.log" | tr '\n' ' ')"
  exit 1
fi
EXE="$(find "$S/mod/.infy-build" -type f -name f69demo | head -1)"
if [ -z "$EXE" ] || [ ! -x "$EXE" ]; then
  note FAIL locate "找不到产物 $S/mod/.infy-build/*/f69demo"
  exit 1
fi
note PASS build "产物 $(wc -c < "$EXE") 字节"

python3 - "$S" "$EXE" <<'PY' || { note FAIL splice "python splice 失败"; exit 1; }
import os, struct, sys
sdir, exe = sys.argv[1], sys.argv[2]
data = bytearray(open(exe, "rb").read())
def u32(b, o): return struct.unpack_from("<I", b, o)[0]
tr = len(data) - 64
if data[tr:tr + 8] != b"INFYART2":
    raise SystemExit("no INFYART2 trailer")
blob_off, blob_len = u32(data, tr + 16), u32(data, tr + 20)
meta_off, meta_len = u32(data, tr + 24), u32(data, tr + 28)
blob_at = blob_off
meta_at = blob_off + meta_off
if data[meta_at:meta_at + 8] != b"INFYMETA":
    raise SystemExit("no INFYMETA at meta_at")
strings_off, strings_len = u32(data, meta_at + 96), u32(data, meta_at + 100)
sum_off, sum_len = u32(data, meta_at + 112), u32(data, meta_at + 116)
if sum_len != 12:
    raise SystemExit("want exactly one sum row (12 bytes), got %d" % sum_len)
row_at = meta_at + sum_off
hash_idx = u32(data, row_at + 8)
pool_at = meta_at + strings_off
str_off, str_len = u32(data, pool_at + hash_idx * 8), u32(data, pool_at + hash_idx * 8 + 4)
hash_at = blob_at + str_off
hash_bytes = bytes(data[hash_at:hash_at + str_len])
if not hash_bytes.startswith(b"h1:"):
    raise SystemExit("sum row dirhash is not h1:...: %r" % hash_bytes[:12])
with open(os.path.join(sdir, "good.inf"), "wb") as f:
    f.write(data)

swap = bytearray(data)
i = hash_at + str_len - 2
swap[i] = ord('B') if swap[i] == ord('A') else ord('A')
with open(os.path.join(sdir, "bad-swap.inf"), "wb") as f:
    f.write(swap)

ragged = bytearray(data)
struct.pack_into("<I", ragged, meta_at + 116, 13)
with open(os.path.join(sdir, "bad-ragged.inf"), "wb") as f:
    f.write(ragged)

count = bytearray(data)
struct.pack_into("<I", count, meta_at + 116, 24)
with open(os.path.join(sdir, "bad-count.inf"), "wb") as f:
    f.write(count)
print("sum_off=%d sum_len=%d hash_at=%d len=%d" % (sum_off, sum_len, hash_at, str_len))
PY
note PASS splice "good.inf + bad-swap.inf + bad-ragged.inf + bad-count.inf"

probe_run() { # probe_run <label> <inf> <want_rc> <needle> [forbidden]
  local label="$1" inf="$2" want="$3" needle="$4" banned="${5:-}"
  cp "$inf" "$S/run.bin"; chmod +x "$S/run.bin"
  "$S/run.bin" >"$S/$label.out" 2>"$S/$label.err"; local rc=$?
  local err; err="$(cat "$S/$label.err")"
  if [ "$rc" != "$want" ]; then
    note FAIL "$label" "rc=$rc want=$want stderr=$(printf '%s' "$err" | head -2 | tr '\n' ' ')"
    return
  fi
  if [ -n "$needle" ] && ! printf '%s' "$err" | grep -qF -- "$needle"; then
    note FAIL "$label" "rc=$rc 但 stderr 缺 [$needle]"
    return
  fi
  if [ -n "$banned" ] && printf '%s' "$err" | grep -qF -- "$banned"; then
    note FAIL "$label" "stderr 不应含 [$banned]"
    return
  fi
  note PASS "$label" "rc=$rc${needle:+ + [$needle]}"
}

probe_run good "$S/good.inf" 0 "" "E-0560"
probe_run bad-swap "$S/bad-swap.inf" 3 "error[E-0560]: 校验和不匹配" ""
grep -qF "构建期记录的期望依赖集不符" "$S/bad-swap.err" \
  && note PASS bad-swap-detail "note 点名构建期期望依赖集" \
  || note FAIL bad-swap-detail "note 未点名期望依赖集"
probe_run bad-ragged "$S/bad-ragged.inf" 3 "12 的整数倍" ""
probe_run bad-count "$S/bad-count.inf" 3 "条数不符" ""

log "SUMMARY fails=$FAILS"
echo "SUMMARY fails=$FAILS"
exit $(( FAILS == 0 ? 0 : 1 ))
