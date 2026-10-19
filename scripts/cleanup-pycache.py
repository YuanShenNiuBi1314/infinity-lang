#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""删掉本轮自己弄出来的 `scripts/__pycache__/`（§0.0：删除类操作走脚本，默认干跑）。

封闭白名单 = 只有 `scripts/__pycache__` 这一个目录，解析到仓库外一律拒绝。幂等：目录不在就报 NOOP、退 0。
动作与结果追加进 logs/cleanup-pycache.log。
"""
import sys, pathlib, shutil, datetime

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

REPO = pathlib.Path(__file__).resolve().parent.parent
LOG = REPO / "logs" / "cleanup-pycache.log"
ALLOWED = REPO / "scripts" / "__pycache__"


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    if ALLOWED.resolve().parent != (REPO / "scripts").resolve():
        msg = "REFUSED 目标不在白名单目录内：%s" % ALLOWED
        rc = 1
    elif not ALLOWED.exists():
        msg = "NOOP %s 不存在" % ALLOWED.relative_to(REPO)
        rc = 0
    else:
        files = sorted(p.relative_to(REPO).as_posix() for p in ALLOWED.rglob("*") if p.is_file())
        if apply:
            shutil.rmtree(ALLOWED)
            msg = "DELETED %s（%d 个文件：%s）存在=%s" % (
                ALLOWED.relative_to(REPO), len(files), ", ".join(files), ALLOWED.exists())
            rc = 1 if ALLOWED.exists() else 0
        else:
            msg = "DRYRUN 会删 %s（%d 个文件：%s）" % (
                ALLOWED.relative_to(REPO), len(files), ", ".join(files))
            rc = 0
    LOG.parent.mkdir(exist_ok=True)
    with open(LOG, "a", encoding="utf-8", newline="\n") as f:
        f.write("%s  %s\n" % (stamp, msg))
    print(msg)
    return rc


if __name__ == "__main__":
    sys.exit(main())
