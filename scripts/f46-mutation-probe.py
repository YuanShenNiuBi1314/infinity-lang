import argparse
import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LOG = ROOT / "logs" / "f46-mutation-probe.log"
TEST = "conformance::tests::the_gitignore_lists_the_one_off_families_and_never_a_truth_source"
SCRIPTS = ("scripts/cleanup.ps1", "scripts/push-branch.ps1", "scripts/untrack-artifacts.ps1")
NEEDLE = b"| Add-Content -Path $log -Encoding utf8"
REPLACEMENT = b"| Add-Content -Path $log"


def log(message):
    LOG.parent.mkdir(parents=True, exist_ok=True)
    with LOG.open("a", encoding="utf-8", newline="\n") as stream:
        stream.write(message + "\n")
    print(message.encode("ascii", "backslashreplace").decode("ascii"))


def run_test(repo, env):
    command = ["cargo", "test", "--offline", "--lib", "-j", "1", TEST, "--", "--exact"]
    result = subprocess.run(command, cwd=repo, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    return result, (result.stdout + result.stderr).decode("utf-8", errors="replace")


def expect_control(repo, env, label):
    result, output = run_test(repo, env)
    if result.returncode != 0 or "1 passed; 0 failed" not in output:
        log(f"FAIL {label}: rc={result.returncode}\n{output}")
        raise RuntimeError(f"{label} 未通过")
    log(f"PASS {label}: rc=0 1 passed; 0 failed")


def expect_red(repo, env, script):
    result, output = run_test(repo, env)
    if result.returncode == 0 or "test result: FAILED" not in output or "1 failed" not in output:
        log(f"FAIL {script} 负对照: rc={result.returncode}\n{output}")
        raise RuntimeError(f"{script} 移除编码参数后测试未按预期变红")
    if "Add-Content" not in output or "-Encoding utf8" not in output:
        log(f"FAIL {script} 负对照断言信息不匹配:\n{output}")
        raise RuntimeError("失败原因不是 F46 编码断言")
    log(f"PASS {script} 负对照: rc={result.returncode} 1 failed")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    log("START F46 Add-Content 编码断言负对照")
    if not args.apply:
        for script in SCRIPTS:
            digest = hashlib.sha256((ROOT / script).read_bytes()).hexdigest()
            log(f"DRYRUN {script}: sha256={digest}；将在隔离副本移除一处 -Encoding utf8")
        log("DRYRUN 结束；加 --apply 才在 target/scratch 的临时副本执行")
        return 0

    scratch_parent = ROOT / "target" / "scratch"
    scratch_parent.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="f46-mutation-", dir=scratch_parent))
    repo = work / "repo"
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(work / "target")
    try:
        shutil.copytree(
            ROOT,
            repo,
            ignore=shutil.ignore_patterns("target", ".git", "logs", ".infy-build", "cron.lock", "__pycache__"),
        )
        expect_control(repo, env, "control-before")
        for script in SCRIPTS:
            path = repo / script
            original = path.read_bytes()
            if original.count(NEEDLE) != 1:
                raise RuntimeError(f"{script} 的变异锚点不是恰好一处")
            try:
                path.write_bytes(original.replace(NEEDLE, REPLACEMENT, 1))
                expect_red(repo, env, script)
            finally:
                path.write_bytes(original)
                if path.read_bytes() != original:
                    raise RuntimeError(f"{script} 未逐字节恢复")
            log(f"RESTORED {script}: sha256={hashlib.sha256(original).hexdigest()}")
        expect_control(repo, env, "control-after")
        log("VERIFY controls=2 mutations=3 all_expected=true 主工作树源码零写入")
        return 0
    except Exception as exc:
        log(f"FAIL {exc}")
        return 1
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
