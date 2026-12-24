//! Compiles the pinned Lua (submodule `lua/src`) as C and links it in.

use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    let src = root.join("lua/src");
    let custom = root.join("lua/luaconf-customize.h");
    assert!(
        src.join("lua.h").exists(),
        "lua/src is empty: run `git submodule update --init lua/src`"
    );
    let wasm = std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32");
    let mut build = cc::Build::new();
    build
        .include(&src)
        .flag("-include")
        .flag(custom.to_str().unwrap())
        .warnings(false)
        .opt_level(if wasm { 2 } else { 3 }); // a wasm module is downloaded: keep it small
    let freestanding_wasm =
        wasm && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("unknown");
    if std::env::var_os("CARGO_FEATURE_LUA_APICHECK").is_some() {
        // `luaconf.h` maps `luai_apicheck` to `assert`; keep asserts enabled even in release builds
        build.define("LUA_USE_APICHECK", None).flag("-UNDEBUG");
    }
    // one translation unit (see the file): the interpreter loop inlines the table and call helpers
    let unity = root.join("crates/ocgcore/lua_unity.c");
    build.file(&unity);
    println!("cargo:rerun-if-changed={}", unity.display());
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-changed={}", custom.display());
    if freestanding_wasm {
        // wasm32-unknown-unknown (scripts/build-wasm-freestanding.sh): Lua is compiled against wasi-libc, whose WASI
        // system calls are answered inside the module (wasm/wasi_stubs.c) so the module imports nothing.
        let stubs = root.join("crates/ocgcore/wasm/wasi_stubs.c");
        build.file(&stubs);
        println!("cargo:rerun-if-changed={}", stubs.display());
    }
    build.compile("lua");
    if freestanding_wasm {
        println!("cargo:rerun-if-env-changed=OCGCORE_WASI_LIBDIR");
        let libdir = std::env::var("OCGCORE_WASI_LIBDIR")
            .expect("wasm32-unknown-unknown needs OCGCORE_WASI_LIBDIR (wasi-libc's lib dir): use scripts/build-wasm-freestanding.sh");
        println!("cargo:rustc-link-search=native={libdir}");
        // `setjmp` (Lua's error handling) is the wasm exception-handling one: libsetjmp's `__wasm_longjmp` throws
        println!("cargo:rustc-link-lib=static=setjmp");
        println!("cargo:rustc-link-lib=static=c");
    }
}
