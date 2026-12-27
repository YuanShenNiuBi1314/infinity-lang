#!/usr/bin/env bash
# 把当前 HEAD 推到一个受控分支，带重试与远端回查（Linux / 云主机版，语义与 push-branch.ps1 一致）。
#   - main / master 硬拒（合并主干由人决定）；绝不 --force；绝不删远端分支；
#   - 最多两次尝试，不在失败时循环轰炸；
#   - 日志写 logs/push-branch.log，任何 URL 凭据一律脱敏为 ***@。
#
# 用法：
#   bash scripts/push-branch.sh [branch]        # 缺省 toolchain
#   bash scripts/push-branch.sh toolchain --dry-run
set -u

Branch="toolchain"
DryRun=0
while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run|-DryRun|--dryrun) DryRun=1; shift ;;
    -*) echo "unknown flag: $1" >&2; exit 2 ;;
    *) Branch="$1"; shift ;;
  esac
done

Remote="origin"
ScriptDir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
Repo="$(cd "$ScriptDir/.." && pwd)"
LogDir="$Repo/logs"
mkdir -p "$LogDir"
LogFile="$LogDir/push-branch.log"

log() { printf '%s  %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$1" >> "$LogFile"; }
scrub() { sed -E 's#://[^@/[:space:]]+@#://***@#g'; }

if [ "$Branch" = "main" ] || [ "$Branch" = "master" ]; then
  log "REFUSED: $Branch 受保护，合并主干由项目所有者决定"
  echo "refusing to push to protected branch '$Branch'" >&2
  exit 2
fi
if ! [[ "$Branch" =~ ^[A-Za-z0-9._/-]{1,100}$ ]]; then
  log "REFUSED: 非法分支名 $Branch"
  echo "invalid branch name" >&2
  exit 2
fi

cd "$Repo" || exit 2
Head="$(git rev-parse --short HEAD 2>/dev/null)" || { log "REFUSED: 不在 git 仓库"; exit 2; }
Sha="$(git rev-parse HEAD)"
if [ "$DryRun" = "1" ]; then
  log "DRYRUN HEAD=$Head -> $Remote/$Branch"
  echo "[dry-run] push HEAD:$Branch ($Head)"
  exit 0
fi

Url="$(git config --get "remote.$Remote.url" 2>/dev/null)" || Url=""
if [ -z "$Url" ]; then log "REFUSED: 没有可用远端"; echo "no remote $Remote" >&2; exit 2; fi
Via="url-creds"
case "$Url" in
  git@*) Via="ssh" ;;
  *://*@*) Via="url-creds" ;;
  *)
    if [ -n "${GITHUB_TOKEN:-}" ]; then
      Url="$(printf '%s' "$Url" | sed -E "s#^(https?://)#\1x-access-token:${GITHUB_TOKEN}@#")"
      Via="env-token"
    else
      log "REFUSED: https 远端无凭据且 GITHUB_TOKEN 未设置"
      echo "no credentials available" >&2
      exit 2
    fi ;;
esac

log "START branch=$Branch via=$Via head=$Head"

# 幂等：远端已经等于我们就直接成功
read_remote_sha() {
  git ls-remote "$Remote" "refs/heads/$Branch" 2>/dev/null | awk '{print $1}' | head -1
}
Before="$(read_remote_sha)"
if [ "$Before" = "$Sha" ]; then
  log "NOOP  远端 $Branch 已 = $Head"
  echo "already up to date ($Head)"
  exit 0
fi

Rc=1
Attempts=0
for Extra in "" "-c http.version=HTTP/1.1"; do
  Attempts=$((Attempts + 1))
  log "TRY   #$Attempts HEAD=$Head -> $Remote/$Branch"
  # shellcheck disable=SC2086
  Out="$(git -c credential.helper= $Extra push --quiet "$Url" "HEAD:$Branch" 2>&1)"
  Rc=$?
  if [ -n "$Out" ]; then
    while IFS= read -r line; do
      [ -n "$line" ] && log "  out: $(printf '%s' "$line" | scrub)"
    done <<< "$Out"
  fi
  [ "$Rc" -eq 0 ] && break
  sleep 8
  [ "$Attempts" -ge 2 ] && break
done

# 成功也要回查远端：欠账只认现算
After="$(read_remote_sha)"
Behind=-1
if [ -n "$After" ]; then
  Behind="$(git rev-list --count "$After..HEAD" 2>/dev/null || echo -1)"
fi
log "VERIFY push_rc=$Rc 远端=${After:-<none>} 本地=$Sha 欠账=$Behind"
if [ "$Rc" -eq 0 ] && [ "$After" = "$Sha" ]; then
  echo "pushed; remote verified at $Head (debt 0)"
  exit 0
fi
echo "推送未确认：rc=$Rc 远端=${After:-<none>} 本地=$Sha 欠账=$Behind —— 记进 docs/RUNLOG.md，下一轮再推" >&2
exit 1