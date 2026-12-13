#!/usr/bin/env bash
# Verifies crates/ocgcore/src/types/constants.rs against values computed by the C++ compiler.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# names the Rust generator emitted
grep -oE '^pub const [A-Za-z_0-9]+' "$root/crates/ocgcore/src/types/constants.rs" | awk '{print "P(" $3 ")"}' > "$tmp/dump_list.inc"
g++ -std=c++17 -I"$root/oracle" -I"$tmp" -I"$root/tools" -o "$tmp/dump" "$root/tools/dump_constants.cpp"
"$tmp/dump" | sort > "$tmp/cpp.txt"
grep -oE '^pub const [A-Za-z_0-9]+' "$root/crates/ocgcore/src/types/constants.rs" | awk '{print $3}' | sort > "$tmp/names.txt"
wc -l < "$tmp/cpp.txt"
# print the Rust-side values via a tiny Rust test binary
(cd "$root" && cargo run -q -p ocg-harness --bin dump_rust_constants) | sort > "$tmp/rust.txt"
diff "$tmp/cpp.txt" "$tmp/rust.txt" && echo "all $(wc -l < "$tmp/cpp.txt") constants match"
