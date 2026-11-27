#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""F40 release-binary acceptance. Dry-run by default; --apply writes only target/scratch fixtures."""
import datetime
import pathlib
import re
import subprocess
import sys

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = pathlib.Path(__file__).resolve().parent.parent
BASE = ROOT / "target" / "scratch" / "f40-e2e"
LOG = ROOT / "logs" / "f40-e2e.log"
BIN = ROOT / "target" / "release" / "infy.exe"
PREFIX = '#![infy_version = "2.0"]\n\npackage embed\n\n'
CASES = [
    ("ok_native", PREFIX + 'import "std/fs" as fs;\nimport "std/host";\n\nfn f() {\n let a = fs.read_to_str("x.txt");\n let b = fs.exists("x.txt");\n let c = host.query("k");\n let d = std.chain.id();\n let e = std.env.tick();\n let g = std.host.query_str("k");\n let h = fs.read_to_str(path = "x.txt");\n}\n\nfn main() {}\n', 0, []),
    ("net_refused", PREFIX + 'import "std/net" as net;\nimport "std/fs" as fs;\n\nfn f() {\n let a = net.http_get("https://example.com");\n let b = net.http_post("https://example.com", "");\n let c = net.websocket_connect("wss://example.com");\n let d = fs.read_to_str("x.txt");\n let e = fs.exists("x.txt");\n}\n\nfn main() {}\n', 2, ["E-0202", "E-0202", "E-0202"]),
    ("unknown_pkg", PREFIX + 'import "std/io" as io;\n\nfn f() { let a = io.stdout("hi"); }\n\nfn main() {}\n', 2, ["E-0202", "E-0101", "E-0110"]),
    ("unknown_root", PREFIX + 'fn f() { let a = std.io.stdout("hi"); }\n\nfn main() {}\n', 2, ["E-0202"]),
    ("unknown_member", PREFIX + 'import "std/fs" as fs;\n\nfn f() { let a = fs.read_all("x"); }\n\nfn main() {}\n', 2, ["E-0110"]),
    ("prose_row", PREFIX + 'fn f() { let a = std.coll.Vec(1u32); }\n\nfn main() {}\n', 2, ["E-0202"]),
    ("namespace_value", PREFIX + 'import "std/fs" as fs;\n\nfn f() { let a = fs; }\n\nfn main() {}\n', 2, ["E-0110"]),
    ("blank_import", PREFIX + 'import "std/fs" as _;\n\nfn f() { let a = fs.exists("x"); }\n\nfn main() {}\n', 2, ["E-0101", "E-0110"]),
    ("missing_arg", PREFIX + 'import "std/fs" as fs;\n\nfn f() { let a = fs.read_to_str(); }\n\nfn main() {}\n', 2, ["E-0900"]),
    ("extra_arg", PREFIX + 'import "std/fs" as fs;\n\nfn f() { let a = fs.read_to_str("x", 1u32); }\n\nfn main() {}\n', 2, ["E-0900"]),
    ("arg_type", PREFIX + 'fn f() { let a = std.host.query(5u32); }\n\nfn main() {}\n', 2, ["E-0110"]),
]


def main():
    apply = "--apply" in sys.argv[1:]
    stamp = datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S")
    lines = ["%s %s cases=%d" % (stamp, "APPLY" if apply else "DRYRUN", len(CASES))]
    fails = 0
    if not BIN.is_file():
        print("FAIL missing " + str(BIN))
        return 2
    for name, source, want_rc, want_codes in CASES:
        if not apply:
            lines.append("PLAN %s rc=%d codes=%s" % (name, want_rc, ",".join(want_codes) or "none"))
            continue
        d = BASE / name
        (d / "core" / "embed").mkdir(parents=True, exist_ok=True)
        stale = d / "main.infy"
        if stale.exists():
            stale.unlink()
        (d / "MODULE.infy.toml").write_text(
            '[module]\npath    = "example/embed"\nversion = "0.1.0"\ninfy    = "2.0"\n\n'
            '[dependencies]\n"std" = "1.0"\n\n[profile]\noverflow = "panic"\n',
            encoding="utf-8", newline="\n")
        (d / "core" / "embed" / "mod.infy").write_text(source, encoding="utf-8", newline="\n")
        rel = (pathlib.Path("target") / "scratch" / "f40-e2e" / name).as_posix()
        p = subprocess.run([str(BIN.relative_to(ROOT)).replace("\\", "/"), "check", rel], cwd=ROOT,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        out = p.stdout.decode("utf-8", "replace")
        codes = re.findall(r"error\[(E-\d{4})\]", out)
        ok = p.returncode == want_rc and codes == want_codes
        fails += 0 if ok else 1
        lines.append("%s %s rc=%d codes=%s" % ("PASS" if ok else "FAIL", name, p.returncode, ",".join(codes)))
        if not ok:
            lines.append(out.rstrip())
    with open(LOG, "a", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
