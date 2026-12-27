#!/usr/bin/env bash
# F71 命令级拒绝探针：同一份「meta 里 events / rodata 越界」的坏容器，两份工具都必须拒绝。
#
# 背景：F71 之前 `infy_art_read_file`（C）只检查 6 个区段，漏了 events 与 rodata；Rust 的
# `artifact::read` 检查 8 个。`test_rt.c` 的 rt 断言已覆盖 C 读取器，本脚本把**命令级**路径也钉住：
#   - C：runtime/art_dump_main.c 链接生产读取器 `infy_art_read_file`；
#   - Rust：`infy artifact sections` 走 `artifact_cmd` → `artifact::read`。
# 先拿未改动的真产物做正例（两侧都成功），再把 meta 的 EVENTS/RODATA 长度改成 blob_len+1 并重算
# trailer CRC（CRC-32/IEEE，与 `btrack::crc32` / `infy_art_crc32` 同一约定），两侧都必须非 0。
#
# 用法：bash scripts/f71-refuse-probe.sh            # 干跑
#       bash scripts/f71-refuse-probe.sh --apply    # 真跑（只写 target/scratch/f71 与 logs/）
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO" || exit 1
INFY="${INFY:-$REPO/target/release/infy}"
[ -x "$INFY" ] || INFY="$REPO/target/debug/infy"
S="target/scratch/f71"
LOG="logs/f71-refuse-probe.log"
mkdir -p "$(dirname "$LOG")"
log() { printf '%s  %s\n' "$(date '+%F %T')" "$1" >> "$LOG"; }

if [ "${1:-}" != "--apply" ]; then
  echo "DRY RUN — 将执行的步骤（加 --apply 才真跑）："
  echo "  1 rm -rf $S && mkdir -p $S"
  echo "  2 $INFY build examples/tour -> 找最新真产物（trailer 末尾含 INFYART）"
  echo "  3 gcc -std=c11 -O1 -Wall -Wextra runtime/infy_rt.c runtime/art_dump_main.c -> $S/art_dump"
  echo "  4 正例：原产物与 $S/bad-events.inf / $S/bad-rodata.inf 的差异只改 meta len + 重算 CRC"
  echo "  5 负例：events→blob_len+1、rodata→blob_len+1 两份，C art_dump 与 Rust artifact sections 都必须非 0"
  log "DRYRUN no writes"
  exit 0
fi

FAILS=0
note() { printf '  %s  %s — %s\n' "$1" "$2" "$3"; log "$1 $2 $3"; [ "$1" = PASS ] || FAILS=$((FAILS + 1)); }

rm -rf "$S"; mkdir -p "$S"
if [ ! -x "$INFY" ]; then
  echo "no infy binary at $INFY (build it first: cargo build --offline -j 1 --bin infy)" >&2
  exit 1
fi
"$INFY" build examples/tour >"$S/build.log" 2>&1
if [ $? -ne 0 ]; then
  note FAIL build-tour "$(tail -2 "$S/build.log" | tr '\n' ' ')"
  exit 1
fi
gcc -std=c11 -O1 -Wall -Wextra runtime/infy_rt.c runtime/art_dump_main.c -o "$S/art_dump" -lm 2>"$S/gcc.log"
if [ $? -ne 0 ] || [ -s "$S/gcc.log" ]; then
  note FAIL compile-art_dump "stderr $(wc -c < "$S/gcc.log") 字节"
  cat "$S/gcc.log"
  exit 1
fi
note PASS compile-art_dump "0 告警"

# 用生产 Rust 写入器刚打出来的 tour 产物做基材；Python 只做字节手术，不解析真伪。
python3 - "$S" <<'PY' || { note FAIL splice "python splice 失败"; exit 1; }
import glob, os, struct, sys, zlib
out = sys.argv[1]
cands = []
for p in glob.glob("examples/tour/.infy-build/**/*", recursive=True):
    if os.path.isfile(p) and os.path.getsize(p) > 64:
        with open(p, "rb") as f:
            f.seek(-64, os.SEEK_END)
            if b"INFYART" in f.read(64):
                cands.append(p)
if not cands:
    raise SystemExit("no artifact with INFYART trailer under examples/tour/.infy-build")
src = max(cands, key=os.path.getmtime)
data = bytearray(open(src, "rb").read())
def u32(b, o): return struct.unpack_from("<I", b, o)[0]
tr = len(data) - 64
blob_off, blob_len, meta_off, meta_len = u32(data, tr + 16), u32(data, tr + 20), u32(data, tr + 24), u32(data, tr + 28)
assert blob_len > 0 and meta_len >= 208, (blob_len, meta_len)
meta_at = blob_off + meta_off
assert data[meta_at:meta_at + 8] == b"INFYMETA", bytes(data[meta_at:meta_at + 8])
print(src, blob_len, meta_at)
with open(os.path.join(out, "good.inf"), "wb") as f:
    f.write(data)
for tag, foff in (("events", 80), ("rodata", 120)):
    bad = bytearray(data)
    struct.pack_into("<I", bad, meta_at + foff + 4, blob_len + 1)
    crc = zlib.crc32(bytes(bad[tr:tr + 56])) & 0xFFFFFFFF
    struct.pack_into("<I", bad, tr + 56, crc)
    with open(os.path.join(out, "bad-%s.inf" % tag), "wb") as f:
        f.write(bad)
PY
note PASS splice "good.inf + bad-events.inf + bad-rodata.inf"

probe_pair() { # probe_pair <label> <file> <want: 0|nonzero>
  local label="$1" file="$2" want="$3"
  "$S/art_dump" "$file" >"$S/c-$label.out" 2>"$S/c-$label.err"; local c_rc=$?
  "$INFY" artifact sections "$file" >"$S/rs-$label.out" 2>"$S/rs-$label.err"; local rs_rc=$?
  if [ "$want" = 0 ]; then
    [ "$c_rc" -eq 0 ] && [ "$rs_rc" -eq 0 ] && note PASS "$label" "C rc=0, Rust rc=0" \
      || note FAIL "$label" "正例应双双成功：C rc=$c_rc Rust rc=$rs_rc"
  else
    [ "$c_rc" -ne 0 ] && [ "$rs_rc" -ne 0 ] && note PASS "$label" "C rc=$c_rc, Rust rc=$rs_rc" \
      || note FAIL "$label" "坏容器应双双拒绝：C rc=$c_rc Rust rc=$rs_rc"
  fi
}
probe_pair good "$S/good.inf" 0
probe_pair bad-events "$S/bad-events.inf" nonzero
probe_pair bad-rodata "$S/bad-rodata.inf" nonzero
log "SUMMARY fails=$FAILS"
echo "SUMMARY fails=$FAILS"
exit $(( FAILS == 0 ? 0 : 1 ))
