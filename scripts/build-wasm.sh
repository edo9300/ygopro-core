#!/usr/bin/env bash
# Build (or test) ocgcore for WebAssembly: wasm32-unknown-emscripten. Run inside `devenv shell` (provides emcc and node).
# Usage: scripts/build-wasm.sh [build|test] [extra cargo args]. `build` leaves target/wasm32-unknown-emscripten/release/ocgcore-wasm.{js,wasm}.
# Emscripten is required because the embedded Lua (C) needs a libc and setjmp/longjmp. The target has no prebuilt std in
# this toolchain, so std is built from source (`-Zbuild-std`); the library sources come from nixpkgs (same rustc version).
set -euo pipefail
cmd=${1:-build}; shift || true
src=${RUST_LIB_SRC:-$(nix build nixpkgs#rustPlatform.rustLibSrc --no-link --print-out-paths)}
export __CARGO_TESTS_ONLY_SRC_ROOT=$src RUSTC_BOOTSTRAP=1
exec cargo "$cmd" -p ocgcore -p ocgcore-wasm --release --target wasm32-unknown-emscripten -Zbuild-std=std,panic_abort "$@"
