#!/usr/bin/env bash
# 跨定时任务的全局锁（Linux / 云主机版，语义与 cron-lock.ps1 一致）。
#
# 谁持锁谁干活，别人静默让路：项目根放一个 cron.lock，任何班次开工第一件事是 acquire，
# 被别的班次持有且未过 TTL ⇒ 退出码 10 ⇒ 本轮零写入直接让路（不写 RUNLOG、不 commit、不跑 cargo）。
# 锁自带 TTL（默认 45 分钟），超时视为死锁可抢占并记 STEAL；不按 pid 判活。
# 班次名一轮一个（cloud-daily-YYYYMMDD / prod-loop-N），release 只认同名。
#
# 用法：
#   bash scripts/cron-lock.sh acquire --job cloud-daily-20261228 [--ttl-minutes 45]
#   bash scripts/cron-lock.sh status
#   bash scripts/cron-lock.sh release --job cloud-daily-20261228
# 也兼容 -Action/-Job/-TtlMinutes 风格（大小写不敏感）。
set -u

Action="check"
Job="unnamed"
TtlMinutes=45

while [ $# -gt 0 ]; do
  case "${1,,}" in
    acquire|check|release|status)
      Action="${1,,}"; shift ;;
    --action|-action|--action=*|-action=*)
      if [[ "$1" == *=* ]]; then Action="${1#*=}"; Action="${Action,,}"; shift; else Action="${2,,}"; shift 2; fi ;;
    --job|-job|--job=*|-job=*)
      if [[ "$1" == *=* ]]; then Job="${1#*=}"; shift; else Job="$2"; shift 2; fi ;;
    --ttl-minutes|-ttlminutes|--ttl-minutes=*|-ttlminutes=*)
      if [[ "$1" == *=* ]]; then TtlMinutes="${1#*=}"; shift; else TtlMinutes="$2"; shift 2; fi ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

ScriptDir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
Repo="$(cd "$ScriptDir/.." && pwd)"
Lock="$Repo/cron.lock"
LogDir="$Repo/logs"
mkdir -p "$LogDir"
LogFile="$LogDir/cron-lock.log"

log() { printf '%s  [%s] %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$Job" "$1" >> "$LogFile"; }

# 把锁文件读进关联数组；缺字段/不存在的行忽略。
declare -A H=()
read_lock() {
  H=()
  [ -f "$Lock" ] || return 1
  while IFS='=' read -r k v; do
    k="${k//$'\r'/}"; v="${v//$'\r'/}"
    k="$(echo "$k" | sed 's/^ *//; s/ *$//')"
    v="$(echo "$v" | sed 's/^ *//; s/ *$//')"
    [ -n "$k" ] && H["$k"]="$v"
  done < "$Lock"
  return 0
}

# 锁的年龄（分钟）。读不懂 taken 就当作已过期（返回空，调用方按 -1 处理）。
lock_age_minutes() {
  local taken="${H[taken]:-}" now epoch
  now="$(date +%s)"
  if [ -n "${H[taken_epoch]:-}" ] && [[ "${H[taken_epoch]}" =~ ^[0-9]+$ ]]; then
    epoch="${H[taken_epoch]}"
  else
    epoch="$(date -d "$taken" +%s 2>/dev/null)" || return 1
  fi
  echo $(( (now - epoch) / 60 ))
}

# 返回 0 = 被别人持有（未过期且不是自己），1 = 空闲/已过期/就是自己
held_by_someone_else() {
  [ "${#H[@]}" -gt 0 ] || return 1
  local age ttl
  age="$(lock_age_minutes)" || return 1   # 读不懂 => 过期可抢
  ttl="$TtlMinutes"
  if [[ "${H[ttl]:-}" =~ ^[0-9]+$ ]]; then ttl="${H[ttl]}"; fi
  if [ "$age" -gt "$ttl" ]; then return 1; fi
  [ "${H[job]:-}" != "$Job" ]
}

case "$Action" in
  check)
    if read_lock && held_by_someone_else; then
      echo "held by ${H[job]} since ${H[taken]}"
      log "YIELD  锁被他人持有，本轮静默放弃"
      exit 10
    fi
    echo "free"; exit 0 ;;
  status)
    if ! read_lock; then echo "lock: none"; exit 0; fi
    age="$(lock_age_minutes)" || age="unreadable"
    echo "lock: job=${H[job]:-} pid=${H[pid]:-} taken=${H[taken]:-} age=${age}min ttl=${H[ttl]:-}min"
    exit 0 ;;
  acquire)
    if read_lock && held_by_someone_else; then
      echo "busy: held by ${H[job]} since ${H[taken]}"
      age="$(lock_age_minutes)" || age="unreadable"
      log "BUSY   让路给 ${H[job]}（其锁 taken=${H[taken]} ageMin=$age）"
      exit 10
    fi
    if [ "${#H[@]}" -gt 0 ] && [ "${H[job]:-}" != "$Job" ]; then
      log "STEAL  旧锁已过期（${H[job]:-?} @ ${H[taken]:-?}），抢占"
    fi
    if [ "${#H[@]}" -gt 0 ] && [ "${H[job]:-}" = "$Job" ]; then
      log "RENEW  同一班次重入刷新（taken=${H[taken]:-?}）"
    fi
    {
      echo "job=$Job"
      echo "pid=$$"
      echo "taken=$(date '+%Y-%m-%d %H:%M:%S')"
      echo "taken_epoch=$(date +%s)"
      echo "ttl=$TtlMinutes"
    } > "$Lock"
    log "TAKE   锁已获取 ttl=${TtlMinutes}min"
    exit 0 ;;
  release)
    if ! read_lock; then log "RELEASE 无锁可放"; exit 0; fi
    if [ "${H[job]:-}" != "$Job" ]; then
      echo "refused: lock belongs to ${H[job]:-?}, not $Job" >&2
      log "REFUSED release 越界"
      exit 0
    fi
    rm -f -- "$Lock"
    log "GIVE   锁已释放"
    exit 0 ;;
  *)
    echo "unknown action: $Action" >&2; exit 2 ;;
esac