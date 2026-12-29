#!/usr/bin/env bash
# F70 + F72 命令级探针：真 INFY 源码里的 std native 调用 → 产物 ResourceKeys → 运行时锁键校验。
#
# 模块 cmd/demo/main.infy 同时覆盖：
#   * std.fs.read_to_str("seed.txt")（Ok/Err 都走 match：Err 臂除以 0，运行变红即为没读到）
#   * std.chain.id / std.chain.node_idx / std.fs.exists / std.fs.mkdir_p
#   * std.chain.lock("zeta"/"beta")（执行）与两个未调用函数里的 "alpha" 两次（只编译，验去重）
#   * import "std/fs" as fs 的别名路径调用
# 检查项：
#   check/build      exit 0
#   生成 C            含 infy_fs_read_all / infy_current_chain / infy_current_node /
#                     infy_lock_acquire / infy_fs_exists / infy_fs_mkdir_p
#   artifact info     n_resource_keys 3，resource_keys[0..2] = alpha,beta,zeta（字节序 + 去重）
#   run               exit 0 且创建 made-dir
#   run-missing       seed.txt 不存在 → Err 臂触发 R-0002 除 0，exit 3（正例不是空跑）
#   bad-reskey        把产物池里的 beta 改一个字节 → 运行时按 §11.2 拒绝未声明键，exit 3
# 只写 target/scratch/f70f72 与 logs/；默认干跑，--apply 才真跑。
#
# 用法：bash scripts/f70-f72-std-native-probe.sh            # 干跑
#       bash scripts/f70-f72-std-native-probe.sh --apply    # 真跑
set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO" || exit 1
INFY="${INFY:-$REPO/target/release/infy}"
[ -x "$INFY" ] || INFY="$REPO/target/debug/infy"
S="target/scratch/f70f72"
LOG="logs/f70-f72-std-native-probe.log"
mkdir -p "$(dirname "$LOG")"
log() { printf '%s  %s\n' "$(date '+%F %T')" "$1" >> "$LOG"; }

if [ "${1:-}" != "--apply" ]; then
  echo "DRY RUN — 将执行的步骤（加 --apply 才真跑）："
  echo "  1 rm -rf $S；写最小 module（MODULE.infy.toml + cmd/demo/main.infy + seed.txt）"
  echo "  2 $INFY check $S/mod → exit 0"
  echo "  3 $INFY build $S/mod → 产物 $S/mod/.infy-build/<triple>/f70f72"
  echo "  4 grep 生成 C 的 6 个 native 符号；artifact info 验 ResourceKeys 排序去重"
  echo "  5 在 $S/mod 运行产物 => exit 0 且 made-dir 存在"
  echo "  6 在无 seed.txt 的 $S/empty 运行同一产物 => exit 3 + R-0002 除 0"
  echo "  7 Python 只改产物池里的 beta => 运行时拒绝未在 ResourceKeys 的锁键，exit 3"
  log "DRYRUN no writes"
  exit 0
fi

FAILS=0
note() { printf '  %s  %s — %s\n' "$1" "$2" "$3"; log "$1 $2 $3"; [ "$1" = PASS ] || FAILS=$((FAILS + 1)); }

if [ ! -x "$INFY" ]; then
  echo "no infy binary at $INFY (build it first: cargo build --offline -j 1 --bin infy)" >&2
  exit 1
fi
rm -rf "$S"; mkdir -p "$S/mod/cmd/demo" "$S/empty"
printf 'hello' > "$S/mod/seed.txt"
cat > "$S/mod/MODULE.infy.toml" <<'TOML'
[module]
path    = "example/f70f72"
version = "0.1.0"
infy    = "2.0"

[profile]
overflow  = "panic"
opt_level = 0

[[bin]]
name = "f70f72"
path = "cmd/demo"
TOML
cat > "$S/mod/cmd/demo/main.infy" <<'INFY'
#![entry_chain = "Main"]

package demo

import "std/fs" as fs;

chain Main {
    run();
}

fn dormant_a() -> u32 {
    let g1 = std.chain.lock("alpha");
    0u32
}

fn dormant_b() -> u32 {
    let g2 = std.chain.lock("alpha");
    0u32
}

fn run() -> u32 {
    let r = std.fs.read_to_str("seed.txt");
    let id = std.chain.id();
    let n = std.chain.node_idx();
    let e = fs.exists("seed.txt");
    if ((!e)) {
        let z: u32 = 0u32;
        return 1u32 / z;
    }
    let g = std.chain.lock("zeta");
    let g2 = std.chain.lock("beta");
    let d = fs.mkdir_p("made-dir");
    let w = fs.write_file("written.txt", [104u8, 105u8, 106u8]);
    let now = std.time.now();
    let zt = std.chain.yield_now();
    let tick = std.env.tick();
    let hq = std.host.query("probe-missing");
    let hqs = std.host.query_str("probe-missing");
    let hs = std.host.set("probe-key", "probe-val");
    let fh = std.fs.open("seed.txt", "r");
    let m = std.rt.mem_stats();
    let pr = std.process.exec("echo", ["hi"], 1000u32);
    match (r) {
        Ok(_) => id + n,
        Err(_) => {
            let z: u32 = 0u32;
            1u32 / z
        }
    }
}
INFY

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
CFILE="$(find "$S/mod/.infy-build" -type f -name 'f70f72.c' | head -1)"
[ -z "$CFILE" ] && CFILE="$(find "$S/mod/.infy-build" -type f -name '*.c' | head -1)"
EXE="$(find "$S/mod/.infy-build" -type f -name f70f72 | head -1)"
if [ -z "$CFILE" ] || [ -z "$EXE" ] || [ ! -x "$EXE" ]; then
  note FAIL locate "找不到生成 C ($CFILE) 或产物 ($EXE)"
  exit 1
fi
note PASS build "产物 $(wc -c < "$EXE") 字节；生成 C $(wc -l < "$CFILE") 行"

missing=""
for sym in infy_fs_read_all infy_current_chain infy_current_node infy_lock_acquire infy_fs_exists infy_fs_mkdir_p infy_fs_write_all infy_unix_seconds infy_host_query infy_host_query_str infy_host_set infy_yield_now infy_monotonic_ms infy_fs_open infy_process_exec infy_mem_stats; do
  grep -q "$sym" "$CFILE" || missing="$missing $sym"
done
if [ -z "$missing" ]; then
  note PASS native-symbols "17 个运行时入口都在生成 C 里"
else
  note FAIL native-symbols "生成 C 缺:$missing"
fi

"$INFY" artifact info "$EXE" >"$S/info.txt" 2>&1
if grep -q "n_resource_keys    3" "$S/info.txt" \
   && grep -q "resource_keys\[0\]   alpha" "$S/info.txt" \
   && grep -q "resource_keys\[1\]   beta" "$S/info.txt" \
   && grep -q "resource_keys\[2\]   zeta" "$S/info.txt"; then
  note PASS artifact-keys "alpha,beta,zeta 字节序且去重"
else
  note FAIL artifact-keys "$(grep -E 'resource_keys' "$S/info.txt" | tr '\n' ' ')"
fi

(cd "$S/mod" && timeout 10 "$REPO/$EXE") >"$S/good.out" 2>"$S/good.err"; rc=$?
if [ "$rc" = 0 ] && [ -d "$S/mod/made-dir" ] && [ -f "$S/mod/written.txt" ] \
   && [ "$(cat "$S/mod/written.txt")" = "hij" ] && ! grep -q "R-" "$S/good.err"; then
  note PASS run-good "exit 0，read_to_str 走 Ok，mkdir_p 建出 made-dir，write_file 写出 hij"
else
  note FAIL run-good "rc=$rc stderr=$(head -3 "$S/good.err" | tr '\n' ' ')"
fi

cp "$EXE" "$S/badpath.bin"; chmod +x "$S/badpath.bin"
(cd "$S/empty" && timeout 10 "$REPO/$S/badpath.bin") >"$S/missing.out" 2>"$S/missing.err"; rc=$?
if [ "$rc" = 3 ] && grep -q "runtime\[R-0002\]" "$S/missing.err" && grep -q "除 0" "$S/missing.err"; then
  note PASS run-missing "缺 seed.txt 时 read_to_str 返回 Err → R-0002 exit 3"
else
  note FAIL run-missing "rc=$rc stderr=$(head -4 "$S/missing.err" | tr '\n' ' ')"
fi

python3 - "$EXE" "$S/badreskey.bin" <<'PY' || { note FAIL bad-reskey "python 改字节失败"; exit 1; }
import struct, sys
src, dst = sys.argv[1], sys.argv[2]
data = bytearray(open(src, "rb").read())
tr = len(data) - 64
if data[tr:tr + 8] != b"INFYART2":
    raise SystemExit("no INFYART2 trailer")
blob_off = struct.unpack_from("<I", data, tr + 16)[0]
needle = b"beta"
hits = [i for i in range(blob_off, len(data)) if data.startswith(needle, i)]
if len(hits) != 1:
    raise SystemExit("want exactly one 'beta' in artifact blob pool, got %d" % len(hits))
at = hits[0] + 3
data[at] = ord('x')
open(dst, "wb").write(data)
print("patched blob beta at %d -> betx" % hits[0])
PY
chmod +x "$S/badreskey.bin"
(cd "$S/mod" && timeout 10 "$REPO/$S/badreskey.bin") >"$S/badreskey.out" 2>"$S/badreskey.err"; rc=$?
if [ "$rc" = 3 ] && grep -q "is not in the artifact's ResourceKeys table" "$S/badreskey.err"; then
  note PASS bad-reskey "产物键表不含调用键 → 运行时 panic exit 3"
else
  note FAIL bad-reskey "rc=$rc stderr=$(head -4 "$S/badreskey.err" | tr '\n' ' ')"
fi

log "SUMMARY fails=$FAILS"
echo "SUMMARY fails=$FAILS"
exit $(( FAILS == 0 ? 0 : 1 ))
