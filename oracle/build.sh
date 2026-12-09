#!/usr/bin/env bash
# Builds the C++ core as oracle/build/libocgcore.so (the reference implementation
# the Rust port is compared against). Lua is compiled as C++ with
# lua/luaconf-customize.h prepended, as lua/meson.build does.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
out=$root/oracle/build
mkdir -p "$out/lua"
cd "$out"
for src in "$root"/lua/src/*.c; do
  b=$(basename "$src" .c)
  case $b in lua|luac|onelua) continue;; esac
  cat "$root/lua/luaconf-customize.h" "$src" > "lua/$b.cpp"
done
CXXFLAGS="-std=c++17 -O1 -fPIC -fno-rtti -DOCGCORE_EXPORT_FUNCTIONS -fvisibility=hidden -I$root/lua/src -I$root"
{ find lua -name '*.cpp'; for f in card duel effect field interpreter libcard libdebug libduel libeffect libgroup ocgapi operations playerop processor processor_visit scriptlib; do echo "$root/$f.cpp"; done; } \
  | xargs -P"$(nproc)" -I{} sh -c 'g++ '"$CXXFLAGS"' -c {} -o "$(basename {} .cpp).o"'
g++ -shared -o libocgcore.so ./*.o
echo built "$out/libocgcore.so"
