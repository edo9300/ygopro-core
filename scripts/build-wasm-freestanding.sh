#!/usr/bin/env bash
# Build ocgcore as one freestanding WebAssembly module (wasm32-unknown-unknown): no Emscripten JS glue, no WASI imports.
# Run inside `devenv shell` (its emscripten ships the clang / wasm-ld / llvm-ar used here).
# Usage: scripts/build-wasm-freestanding.sh [extra cargo args]. Leaves target/wasm32-unknown-unknown/release/ocgcore-wasm.wasm;
# scripts/test-wasm-freestanding.mjs loads and exercises it.
#
# How it fits together:
# - Lua (C) is compiled by crates/ocgcore/build.rs with emscripten's clang against wasi-libc (nixpkgs pkgsCross.wasi32.wasilibc,
#   headers + libc.a). wasi-libc's WASI system calls are defined inside the module (crates/ocgcore/wasm/wasi_stubs.c), so
#   the linked module imports nothing.
# - Lua's error handling (setjmp/longjmp) uses the WebAssembly exception-handling proposal (`-mllvm -wasm-enable-sjlj`,
#   legacy encoding as in the Emscripten build) with wasi-libc's libsetjmp.a; longjmp is a wasm `throw`.
# - The shim crate ocgcore-wasm is linked as a cdylib with wasm-ld; the host gets `memory`, the function table (growable, for
#   its callbacks), `malloc` / `free` and the `OCG_*` functions.
set -euo pipefail
cd "$(dirname "$0")/.."
llvm=${EMSCRIPTEN_LLVM_ROOT:-$(em-config LLVM_ROOT)}
wasi_lib=${WASI_LIBC:-$(nix build nixpkgs#pkgsCross.wasi32.wasilibc --no-link --print-out-paths)}
wasi_dev=${WASI_LIBC_DEV:-$(nix build nixpkgs#pkgsCross.wasi32.wasilibc.dev --no-link --print-out-paths)}
target=wasm32-unknown-unknown
export OCGCORE_WASI_LIBDIR=$wasi_lib/lib/wasm32-wasip1
export CC_wasm32_unknown_unknown=$llvm/clang AR_wasm32_unknown_unknown=$llvm/llvm-ar
# the last --target wins over the one the cc crate passes: wasi-libc's headers are for wasm32-wasip1 (same object format)
# (_WASI_EMULATED_SIGNAL: Lua only needs the `sig_atomic_t` type from <signal.h>, no signal function)
export CFLAGS_wasm32_unknown_unknown="--target=wasm32-wasip1 --sysroot=$wasi_dev -isystem $wasi_dev/include/wasm32-wasip1 \
-D_WASI_EMULATED_SIGNAL -mexception-handling -mllvm -wasm-enable-sjlj -mllvm -wasm-use-legacy-eh"
link_args=(
  --export=malloc --export=free --export-table --growable-table --strip-all
  -zstack-size=8388608
)
rustflags="-Clinker=$llvm/wasm-ld"
for a in "${link_args[@]}"; do rustflags+=" -Clink-arg=$a"; done
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="$rustflags"
cargo rustc -p ocgcore-wasm --lib --release --target $target --crate-type cdylib "$@"
out=target/$target/release
cp "$out/ocgcore_wasm.wasm" "$out/ocgcore-wasm.wasm"
echo "$out/ocgcore-wasm.wasm: $(stat -c %s "$out/ocgcore-wasm.wasm") bytes"
