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
    let mut build = cc::Build::new();
    build
        .include(&src)
        .flag("-include")
        .flag(custom.to_str().unwrap())
        .warnings(false)
        .opt_level(2);
    let freestanding_wasm = std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32")
        && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("unknown");
    if std::env::var_os("CARGO_FEATURE_LUA_APICHECK").is_some() {
        // `luaconf.h` maps `luai_apicheck` to `assert`; keep asserts enabled even in release builds
        build.define("LUA_USE_APICHECK", None).flag("-UNDEBUG");
    }
    for entry in std::fs::read_dir(&src).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        // the `os` library (and `luaL_openlibs`, which opens it) is never used, and wasi-libc lacks what `loslib.c` needs
        let unused_on_wasm = freestanding_wasm && matches!(name.as_str(), "loslib.c" | "linit.c");
        if path.extension().is_some_and(|e| e == "c")
            && !matches!(name.as_str(), "lua.c" | "luac.c" | "onelua.c" | "ltests.c")
            && !unused_on_wasm
        {
            build.file(&path);
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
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
