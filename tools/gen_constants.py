#!/usr/bin/env python3
"""Generate crates/ocgcore/src/types/constants.rs from the C++ headers.

Usage: tools/gen_constants.py > crates/ocgcore/src/types/constants.rs
Only plain integer / bit-expression #defines are emitted; anything else is
reported on stderr so it can be handled by hand.
"""
import re, sys

HEADERS = ["ocgapi_constants.h", "effect_constants.h", "common.h"]
DEF = re.compile(r"^#define\s+([A-Za-z_]\w*)\s+(.+?)\s*(?:/\*.*\*/|//.*)?$")
SECTION = re.compile(r"^/\*\s*(.+?)\s*\*/\s*$")
SUFFIX = re.compile(r"\b(0[xX][0-9a-fA-F]+|\d+)(?:[uU]?[lL]{0,2}|[uU])\b")

def convert(expr):
    expr = re.sub(r"\(u?int\d+_t\)", "", expr)
    e = SUFFIX.sub(lambda m: m.group(1), expr)
    # C octal literals (leading zero) must become Rust 0o literals.
    e = re.sub(r"\b0([0-7]+)\b", r"0o\1", e)
    if re.search(r"[^\w\s|&~<>()+\-]", e):
        return None
    e = e.replace("~", "!")  # bitwise not in Rust is `!`
    return e

print("//! Constants generated from the C++ headers by `tools/gen_constants.py`.")
print("//! Do not edit by hand.\n")
print("#![allow(missing_docs, unused_parens, clippy::unreadable_literal)]\n")
seen = set()
for h in HEADERS:
    print(f"// ---- {h} ----\n")
    for line in open(h, encoding="utf-8"):
        line = line.rstrip("\n")
        m = SECTION.match(line)
        if m:
            print(f"\n// {m.group(1)}")
            continue
        m = DEF.match(line)
        if not m:
            continue
        name, val = m.groups()
        if name in ("NoInline", "ForceInline") or name.endswith("_H") or name.endswith("_H_") or name in seen:
            continue
        conv = convert(val)
        if conv is None or conv.strip() == "":
            print(f"skipped {name} = {val}", file=sys.stderr)
            continue
        seen.add(name)
        print(f"pub const {name}: u64 = {conv};")
