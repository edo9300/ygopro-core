//! The Rust-owned Lua state can run the real `constant.lua`, and its values agree
//! with the constants generated from the C++ headers.
use ocgcore::script::lua::State;
use ocgcore::types::constants as c;
use std::path::PathBuf;

#[test]
fn constant_lua_agrees_with_generated_constants() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/CardScripts/constant.lua");
    let Ok(src) = std::fs::read(&path) else {
        assert!(
            std::env::var_os("OCG_SKIP_ORACLE_TESTS").is_some(),
            "corpus missing: run tools/fetch_corpus.sh (or set OCG_SKIP_ORACLE_TESTS=1)"
        );
        return;
    };
    let mut lua = State::new();
    // constant.lua ends with Duel.LoadScript calls; the Duel library is not ported yet.
    lua.exec(b"Duel = { LoadScript = function() end }", "=stub")
        .unwrap();
    lua.exec(&src, "=constant.lua").unwrap();
    let checks: &[(&str, u64)] = &[
        ("LOCATION_DECK", c::LOCATION_DECK),
        ("LOCATION_ONFIELD", c::LOCATION_ONFIELD),
        ("POS_FACEUP", c::POS_FACEUP),
        ("TYPE_LINK", c::TYPE_LINK),
        ("LINK_MARKER_TOP", c::LINK_MARKER_TOP),
        ("EFFECT_COUNT_CODE_OATH", c::EFFECT_COUNT_CODE_OATH),
        ("RESET_SELF_TURN", c::RESET_SELF_TURN),
    ];
    let mut compared = 0;
    for (name, want) in checks {
        if let Some(got) = lua.global_integer(name) {
            assert_eq!(got as u64, *want, "{name}");
            compared += 1;
        }
    }
    assert!(
        compared >= 5,
        "only {compared} constants were defined by constant.lua"
    );
}
