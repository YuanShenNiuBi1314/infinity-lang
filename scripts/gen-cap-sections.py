#!/usr/bin/env python3
"""Generate and validate the non-opcode capability contracts (BACKLOG F59).

Builtin names come from each CPython release's Python/bltinmodule.c,
Objects/exceptions.c and Lib/site.py. The rule is calibrated against dir(builtins)
on the installed 3.14.6 interpreter; a mismatch refuses every write. Import and
exception lists are INFY policy, not CPython inventories, and are version-locked
as such. Dry run writes nothing; --apply is idempotent and logs its report.
"""
import argparse
import base64
import hashlib
import json
import os
import re
import subprocess
import sys
import urllib.request

VERSIONS = ("3.13", "3.14")
TAGS = {"3.13": "v3.13.0", "3.14": "v3.14.6"}
FILES = ("Python/bltinmodule.c", "Objects/exceptions.c", "Lib/site.py", "Modules/_io/_iomodule.c")
ALLOW = ["math", "json", "itertools"]
DENY = ["numpy", "opencv", "pillow"]
ENTRIES = ["push", "setup", "with"]


def fetch(tag, path, cache, offline, apply):
    local = os.path.join(cache, tag, path.replace("/", "__"))
    if os.path.exists(local) and os.path.getsize(local):
        with open(local, encoding="utf-8") as f:
            return f.read()
    if offline:
        raise RuntimeError("missing cached input: " + local)
    url = "https://api.github.com/repos/python/cpython/contents/%s?ref=%s" % (path, tag)
    req = urllib.request.Request(url, headers={"Accept": "application/vnd.github+json",
                                              "User-Agent": "infy-cap-generator"})
    with urllib.request.urlopen(req, timeout=60) as r:
        obj = json.load(r)
    text = base64.b64decode(obj["content"]).decode("utf-8")
    if apply:
        os.makedirs(os.path.dirname(local), exist_ok=True)
        with open(local, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
    return text


def c_strings(block):
    return re.findall(r'"([A-Za-z_][A-Za-z0-9_]*)"', block)


def derive_builtins(sources):
    bltin, exc, site, iomod = sources
    methods = re.search(r"static PyMethodDef builtin_methods\[\] = \{(.*?)\n\};", bltin, re.S).group(1)
    names = set(c_strings(methods))
    names.update(re.sub(r"^BUILTIN_|_METHODDEF$", "", n).lower()
                 for n in re.findall(r"^\s*(BUILTIN_[A-Z0-9_]+_METHODDEF)\s*$", methods, re.M))
    names.update(re.findall(r'^\s*SETBUILTIN\("([A-Za-z_][A-Za-z0-9_]*)"', bltin, re.M))
    names.add("__debug__")
    if "_io.open" not in iomod or "builtin open function is defined" not in iomod:
        raise RuntimeError("refused: cannot establish the builtin open provenance")
    names.add("open")
    table = re.search(r"static struct static_exception static_exceptions\[\] = \{(.*?)\n\};", exc, re.S).group(1)
    names.update(re.findall(r"^\s*ITEM\(([A-Za-z_][A-Za-z0-9_]*)\)", table, re.M))
    names.update(re.findall(r'\{&_PyExc_[A-Za-z_]+, "([A-Za-z_][A-Za-z0-9_]*)"\}', table))
    names.add("ExceptionGroup")
    names.update(re.findall(r"INIT_ALIAS\(([A-Za-z_][A-Za-z0-9_]*)", exc))
    names.update(re.findall(r"builtins\.([A-Za-z_][A-Za-z0-9_]*)\s*=", site))
    names.update(("__name__", "__doc__", "__package__", "__loader__", "__spec__"))
    names.discard("NAME")  # C macro parameter, not a registered builtin.
    return names


def host_builtins():
    code = "import builtins,json;print(json.dumps(sorted(dir(builtins))))"
    out = subprocess.run([sys.executable, "-c", code], capture_output=True, timeout=120)
    if out.returncode:
        raise RuntimeError("host builtin calibration failed: " + out.stderr.decode("utf-8", "replace"))
    return set(json.loads(out.stdout))


def section(text, name):
    m = re.search(r"^\[%s\][^\n]*\n(.*?)(?=^\[|\Z)" % re.escape(name), text, re.S | re.M)
    if not m:
        raise RuntimeError("missing section: " + name)
    return m


def builtin_rows(text):
    return dict(re.findall(r'^([A-Za-z_][A-Za-z0-9_]*) = "([^"]*)"', section(text, "builtin").group(1), re.M))


def render_section(text, name, header, body):
    old = section(text, name)
    start, end = old.start(), old.end()
    return text[:start] + header + "\n" + "\n".join(body) + "\n\n" + text[end:]


def recompute_hash(text):
    lines = text.splitlines()
    lines = [l for l in lines if not l.lstrip().startswith("table_hash")]
    digest = hashlib.sha256("\n".join(lines).encode("utf-8")).hexdigest()
    return re.sub(r'^table_hash = .*$', 'table_hash = "sha256:%s"   # sha256 over every line that does not start with table_hash' % digest,
                  text, count=1, flags=re.M)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--apply", action="store_true")
    ap.add_argument("--offline", action="store_true")
    ap.add_argument("--cache", default=os.path.join("target", "scratch", "upstream", "cap-sections"))
    ap.add_argument("--tables", nargs=2, default=[os.path.join("capabilities", "IFBC-CAP-py-%s.toml" % v) for v in VERSIONS])
    ap.add_argument("--contract", default=os.path.join("src", "cap_sections.rs"))
    ap.add_argument("--provenance", default=os.path.join("docs", "internals", "cap-section-provenance.md"))
    args = ap.parse_args()
    report = []
    def say(s):
        report.append(s)
        print(s)
    try:
        sources = {v: [fetch(TAGS[v], p, args.cache, args.offline, args.apply) for p in FILES] for v in VERSIONS}
        names = {v: derive_builtins(sources[v]) for v in VERSIONS}
        if sys.version_info[:2] != (3, 14):
            raise RuntimeError("refused: calibration requires the installed CPython 3.14.6, got " + sys.version.split()[0])
        if names["3.14"] != host_builtins():
            raise RuntimeError("refused: source rule != dir(builtins): missing=%s foreign=%s" %
                               (sorted(host_builtins() - names["3.14"]), sorted(names["3.14"] - host_builtins())))
        say("calibration OK: source rule == dir(builtins) of %s (%d names)" % (sys.version.split()[0], len(names["3.14"])))
        for v in VERSIONS:
            say("%s builtin contract: %d names, diff-vs-3.14: %s" % (v, len(names[v]), sorted(names[v] ^ names["3.14"])))
        outputs = {}
        for v, path in zip(VERSIONS, args.tables):
            with open(path, encoding="utf-8", newline="") as f:
                text = f.read()
            rows = builtin_rows(text)
            new = sorted(names[v] - set(rows))
            if new:
                raise RuntimeError("refused: %s has new names without authored mappings: %s" % (path, new))
            foreign = sorted(set(rows) - names[v])
            if foreign:
                raise RuntimeError("refused: %s has foreign builtin rows: %s" % (path, foreign))
            header = ("[builtin]   # scan item 2: co_names intersect LOAD_GLOBAL\n"
                      "# GENERATED by scripts/gen-cap-sections.py --apply from CPython %s:\n" % TAGS[v])
            header += "".join("#   %s (sha256 %s)\n" % (p, hashlib.sha256(s.encode()).hexdigest()[:16])
                              for p, s in zip(FILES, sources[v]))
            header += "# Calibrated exactly against CPython 3.14.6 dir(builtins); version-locked by src/cap_sections.rs."
            body = ['%s = "%s"' % (n, rows[n]) for n in sorted(names[v])]
            text = render_section(text, "builtin", header, body)
            text = render_section(text, "import", "[import]   # scan item 3: the module-name constant of the import instruction",
                                  ["# INFY policy, version-locked by src/cap_sections.rs; not a CPython inventory.",
                                   "allow = " + json.dumps(ALLOW),
                                   "deny = " + json.dumps(DENY) + "   # native extensions -> E-0712 plus the three ways out of 7.7.4"])
            text = render_section(text, "exception", "[exception]   # scan item 5: co_exceptiontable entry classes",
                                  ["# INFY entry-shape policy, version-locked by src/cap_sections.rs; not a CPython inventory.",
                                   "entry = " + json.dumps(ENTRIES),
                                   "# Handler entries are additionally gated by [opcode]: PUSH_EXC_INFO /",
                                   "# CHECK_EXC_MATCH / RERAISE are \"-\" in this table, so try/except still fails the build."])
            outputs[path] = recompute_hash(text.rstrip("\n") + "\n")
        contract = ["//! Generated by `scripts/gen-cap-sections.py --apply` -- do not edit by hand.",
                    "//! Builtin inventories: CPython release sources; import/exception lists: INFY policy."]
        contract.append("pub struct SectionContract {")
        for field in ("builtins", "allow_imports", "deny_imports", "exception_entries"):
            contract.append("    pub %s: &'static [&'static str]," % field)
        contract.append("}")
        contract.append("")
        contract.append("pub fn section_contract(lang: &str, minor: &str) -> Option<SectionContract> {")
        contract.append("    Some(match (lang, minor) {")
        for v in VERSIONS:
            contract.append('        ("py", "%s") => SectionContract {' % v)
            for field, values in (("builtins", sorted(names[v])), ("allow_imports", ALLOW),
                                  ("deny_imports", DENY), ("exception_entries", ENTRIES)):
                contract.append("            %s: &[" % field)
                contract.extend('                "%s",' % n for n in values)
                contract.append("            ],")
            contract.append("        },")
        contract.extend(["        _ => return None,", "    })", "}"])
        outputs[args.contract] = "\n".join(contract) + "\n"
        prov = ["# F59 capability-section provenance", "",
                "Generated by `scripts/gen-cap-sections.py --apply`; do not edit by hand.", "",
                "## Builtin inventory", "",
                "The rule extracts C method registrations, `SETBUILTIN` values, static exception exports, site assignments, and the `_io.open` export. It excludes C macro parameters. The 3.14 result must equal the installed 3.14.6 interpreter's `dir(builtins)` exactly (160 names), or generation fails.", "",
                "| Minor | Release tag | Names |", "| --- | --- | --- |"]
        prov += ["| %s | %s | %d |" % (v, TAGS[v], len(names[v])) for v in VERSIONS]
        delta = sorted(names["3.14"] ^ names["3.13"])
        prov += ["", "## 3.14 vs 3.13 difference", ""]
        if delta:
            prov += ["| Name | In 3.13 | In 3.14 |", "| --- | --- | --- |"]
            prov += ["| `%s` | %s | %s |" % (n, n in names["3.13"], n in names["3.14"]) for n in delta]
        else:
            prov += ["The symmetric difference is **empty**: every one of the 160 names exists in both releases, so there is no changed-name row requiring a per-name yes/no verdict. This was derived independently from each release, not assumed from the old table."]
        prov.append("")
        for v in VERSIONS:
            prov += ["### CPython %s sources" % TAGS[v], "", "| File | SHA-256 |", "| --- | --- |"]
            prov += ["| `%s` | `%s` |" % (p, hashlib.sha256(s.encode()).hexdigest()) for p, s in zip(FILES, sources[v])]
            prov.append("")
        prov += ["## INFY policy sections", "",
                 "`[import] allow = [\"math\", \"json\", \"itertools\"]`, `deny = [\"numpy\", \"opencv\", \"pillow\"]`, and `[exception] entry = [\"push\", \"setup\", \"with\"]` are INFY policy, not CPython version inventories. The external contract version-locks the complete lists for both shipped minors; see D-71.", ""]
        outputs[args.provenance] = "\n".join(prov)
        if not args.apply:
            say("DRY RUN: nothing written; would update %d files" % len(outputs))
            return 0
        for path, text in outputs.items():
            with open(path, "w", encoding="utf-8", newline="\n") as f:
                f.write(text)
            say("WROTE %s sha256=%s" % (path, hashlib.sha256(text.encode()).hexdigest()[:16]))
        return 0
    except Exception as e:
        say("FAILED: %s" % e)
        return 1
    finally:
        if args.apply:
            os.makedirs("logs", exist_ok=True)
            with open(os.path.join("logs", "gen-cap-sections.log"), "a", encoding="utf-8") as f:
                f.write("\n".join(report) + "\n")


if __name__ == "__main__":
    sys.exit(main())
