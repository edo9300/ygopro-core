//! Link settings for the Emscripten module: the exported C API and the runtime helpers the JS host needs.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("emscripten") {
        return;
    }
    let exports = [
        "_malloc",
        "_free",
        "_OCG_GetVersion",
        "_OCG_CreateDuel",
        "_OCG_DestroyDuel",
        "_OCG_DuelNewCard",
        "_OCG_StartDuel",
        "_OCG_DuelSetStatChangeHandler",
        "_OCG_DuelProcess",
        "_OCG_DuelGetMessage",
        "_OCG_DuelSetResponse",
        "_OCG_LoadScript",
        "_OCG_DuelQueryCount",
        "_OCG_DuelQuery",
        "_OCG_DuelQueryLocation",
        "_OCG_DuelQueryField",
        "_OCG_DuelQueryPlayer",
        "_OCG_DuelQueryPlayerEx",
        "_OCG_DuelQueryHandPlace",
        "_OCGX_Next",
        "_OCGX_Answer",
        "_OCGX_LastError",
        "_OCGX_Record",
        "_OCGX_Restore",
        "_main",
    ];
    for arg in [
        format!("-sEXPORTED_FUNCTIONS={}", exports.join(",")),
        "-sEXPORTED_RUNTIME_METHODS=HEAPU8,HEAP32,HEAPU32,addFunction,UTF8ToString,stringToUTF8,lengthBytesUTF8".into(),
        "-sALLOW_TABLE_GROWTH=1".into(),
        "-sMODULARIZE=1".into(),
        "-sEXPORT_NAME=OcgCore".into(),
        "-sENVIRONMENT=web,worker,node".into(),
    ] {
        println!("cargo:rustc-link-arg-bins={arg}");
    }
}
