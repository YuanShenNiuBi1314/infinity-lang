import argparse
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LOG = ROOT / "logs" / "f46-log-encoding-e2e.log"
PROBES = (
    ("cleanup", ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "scripts/cleanup.ps1"]),
    ("push-branch", ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "scripts/push-branch.ps1", "-DryRun"]),
    ("untrack-artifacts", ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "scripts/untrack-artifacts.ps1"]),
)


def log(message):
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write(message + "\n")
    print(message.encode("ascii", "backslashreplace").decode("ascii"))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    log("START F46 PowerShell 5.1 日志编码端到端验证")
    if not args.apply:
        for name, command in PROBES:
            log(f"DRYRUN {name}: {' '.join(command)}")
        log("DRYRUN 结束；加 --apply 才执行三份脚本的安全干跑入口")
        return 0

    failures = 0
    for name, command in PROBES:
        path = ROOT / "logs" / f"{name}.log"
        before = path.read_bytes() if path.exists() else b""
        try:
            result = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            after = path.read_bytes() if path.exists() else b""
            if not after.startswith(before):
                raise RuntimeError("旧日志前缀被改写或文件被替换")
            appended = after[len(before):]
            bom = not before and appended.startswith(b"\xef\xbb\xbf")
            payload = appended[3:] if bom else appended
            text = payload.decode("utf-8", errors="strict")
            if not text.strip():
                raise RuntimeError("脚本没有追加审计日志")
            if result.returncode != 0:
                raise RuntimeError(f"脚本退出码 {result.returncode}")
            log(f"PASS {name}: rc=0 appended_utf8={len(payload)}B bom={bom} 旧字节保持不变")
        except Exception as exc:
            failures += 1
            log(f"FAIL {name}: {exc}")
    log(f"VERIFY probes={len(PROBES)} failures={failures}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
