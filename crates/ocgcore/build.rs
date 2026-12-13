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
    build.include(&src).flag("-include").flag(custom.to_str().unwrap()).warnings(false).opt_level(2);
    if std::env::var_os("CARGO_FEATURE_LUA_APICHECK").is_some() {
        // `luaconf.h` maps `luai_apicheck` to `assert`; keep asserts enabled even in release builds
        build.define("LUA_USE_APICHECK", None).flag("-UNDEBUG");
    }
    for entry in std::fs::read_dir(&src).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.extension().is_some_and(|e| e == "c") && !matches!(name.as_str(), "lua.c" | "luac.c" | "onelua.c" | "ltests.c") {
            build.file(&path);
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    println!("cargo:rerun-if-changed={}", custom.display());
    build.compile("lua");
}
