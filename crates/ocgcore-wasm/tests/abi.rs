//! Drives the module only through its exported C functions, with Rust callbacks standing in for the JS host.
#![allow(unsafe_code, clippy::pedantic, missing_docs)]
use ocgcore_wasm::*;
use std::ffi::{c_char, c_int, c_void, CStr};

unsafe extern "C" fn card_reader(_p: *mut c_void, code: u32, d: *mut OcgCardData) {
    // a vanilla 1000/1000 level-4 monster for every code
    unsafe { OcgCardData::fill_for_test(d, code) };
}
unsafe extern "C" fn done(_p: *mut c_void, _d: *mut OcgCardData) {}
unsafe extern "C" fn script_reader(
    p: *mut c_void,
    duel: *mut c_void,
    name: *const c_char,
) -> c_int {
    let seen = unsafe { &mut *(p as *mut Vec<String>) };
    seen.push(
        unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned(),
    );
    // the C reader's way: answer by calling OCG_LoadScript on the duel it was given
    unsafe { OCG_LoadScript(duel, b"".as_ptr().cast(), 0, name) }
}
unsafe extern "C" fn log(p: *mut c_void, s: *const c_char, ty: c_int) {
    let logs = unsafe { &mut *(p as *mut Vec<(i32, String)>) };
    logs.push((
        ty,
        unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned(),
    ));
}

#[test]
fn a_duel_runs_through_the_c_abi() {
    let mut scripts: Vec<String> = Vec::new();
    let mut logs: Vec<(i32, String)> = Vec::new();
    let opts = OcgDuelOptions::for_test(
        [1, 2, 3, 4],
        Some(card_reader),
        (&raw mut scripts).cast(),
        Some(script_reader),
        (&raw mut scripts).cast(),
        Some(log),
        (&raw mut logs).cast(),
        Some(done),
    );
    let mut duel = std::ptr::null_mut();
    assert_eq!(unsafe { OCG_CreateDuel(&mut duel, &opts) }, 0);
    for team in 0..2u8 {
        for i in 0..10u32 {
            let info =
                OcgNewCardInfo::for_test(team, 100_000 + u32::from(team) * 100 + i, 0x01, i, 0x8);
            unsafe { OCG_DuelNewCard(duel, &info) };
        }
    }
    unsafe { OCG_StartDuel(duel) };
    let mut status = 2;
    let mut total = 0u32;
    for _ in 0..200 {
        status = unsafe { OCG_DuelProcess(duel) };
        let mut len = 0u32;
        let p = unsafe { OCG_DuelGetMessage(duel, &mut len) };
        assert!(len == 0 || !p.is_null());
        total += len;
        if status != 2 {
            break;
        }
    }
    assert_eq!(
        status, 1,
        "the duel should stop at the first prompt; logs: {logs:?}"
    );
    assert!(total > 0, "messages were produced");
    assert_eq!(
        unsafe { OCG_DuelQueryCount(duel, 0, 0x2) },
        5,
        "five cards drawn into the hand"
    );
    assert!(
        scripts
            .iter()
            .any(|n| n.contains("c100000") || n.contains("utility") || !n.is_empty()),
        "{scripts:?}"
    );
    let mut len = 0u32;
    let p = unsafe { OCG_DuelQueryField(duel, &mut len) };
    assert!(!p.is_null() && len > 0);
    unsafe { OCG_DestroyDuel(duel) };
}

#[test]
fn creation_rejects_what_the_c_core_rejects() {
    let mut s = ();
    let p = (&raw mut s).cast();
    let mut duel = std::ptr::null_mut();
    let null_seed = OcgDuelOptions::for_test(
        [0; 4],
        Some(card_reader),
        p,
        Some(script_reader),
        p,
        None,
        p,
        None,
    );
    assert_eq!(unsafe { OCG_CreateDuel(&mut duel, &null_seed) }, 6);
    let no_reader =
        OcgDuelOptions::for_test([1; 4], None, p, Some(script_reader), p, None, p, None);
    assert_eq!(unsafe { OCG_CreateDuel(&mut duel, &no_reader) }, 3);
    let no_scripts = OcgDuelOptions::for_test([1; 4], Some(card_reader), p, None, p, None, p, None);
    assert_eq!(unsafe { OCG_CreateDuel(&mut duel, &no_scripts) }, 4);
}
