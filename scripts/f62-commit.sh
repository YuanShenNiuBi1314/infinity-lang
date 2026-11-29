#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
LOG="$ROOT/logs/f62-commit.sh.log"
SUBJECT='fix(sema): route user enum constructor calls'
FILES=(
  README.md
  docs/BACKLOG.md
  docs/RUNLOG.md
  docs/coverage.md
  docs/spec-deviations.md
  docs/status.md
  scripts/f62-commit.sh
  scripts/f62-docs.py
  scripts/f62-e2e.py
  scripts/f62-mutation-probe.py
  src/codegen.rs
  src/sema.rs
)
EXPECTED="$(printf '%s\n' "${FILES[@]}" | LC_ALL=C sort)"

log() {
  mkdir -p "$(dirname "$LOG")"
  printf '%s %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$*" >> "$LOG"
}

apply=0
if [[ "${1:-}" == "--apply" ]]; then
  apply=1
elif [[ $# -ne 0 ]]; then
  log "FAIL unknown argument: $1"
  exit 2
fi

branch="$(git -C "$ROOT" branch --show-current)"
if [[ "$branch" != "toolchain" ]]; then
  log "FAIL expected toolchain, found $branch"
  exit 2
fi

if [[ "$apply" -eq 0 ]]; then
  log "DRYRUN planned_files=${#FILES[@]} subject=$SUBJECT"
  printf 'DRYRUN files=%s subject=%s\n' "${#FILES[@]}" "$SUBJECT"
  exit 0
fi

head_subject="$(git -C "$ROOT" log -1 --format=%s)"
if [[ "$head_subject" == "$SUBJECT" ]] && git -C "$ROOT" diff --cached --quiet && git -C "$ROOT" diff --quiet -- "${FILES[@]}"; then
  log "NOOP commit already present: $(git -C "$ROOT" rev-parse HEAD)"
  printf 'NOOP commit already present: %s\n' "$(git -C "$ROOT" rev-parse HEAD)"
  exit 0
fi

staged_before="$(git -C "$ROOT" diff --cached --name-only)"
if [[ -n "$staged_before" ]]; then
  log "FAIL refusing pre-existing staged files"
  exit 2
fi

log "APPLY stage_files=${#FILES[@]}"
git -C "$ROOT" add -- "${FILES[@]}"
staged_after="$(git -C "$ROOT" diff --cached --name-only | LC_ALL=C sort)"
if [[ "$staged_after" != "$EXPECTED" ]]; then
  log "FAIL staged file set differs from plan"
  git -C "$ROOT" status --short
  exit 2
fi
git -C "$ROOT" diff --cached --check

git -C "$ROOT" commit -m "$(cat <<'EOF'
fix(sema): route user enum constructor calls

Resolve enum owners before bare functions so payload variants reach ADT typing and C union initialization, with explicit payload and path diagnostics.
EOF
)"

hash="$(git -C "$ROOT" rev-parse HEAD)"
log "COMMIT $hash"
git -C "$ROOT" status --short
