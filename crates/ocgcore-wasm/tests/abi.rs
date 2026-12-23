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
    let mut words = [9u32; 4];
    assert_eq!(
        unsafe { OCG_DuelQueryPlayer(duel, 0, words.as_mut_ptr()) },
        1
    );
    assert_eq!(words, [1, 1, 1, 1], "no lock, one Normal Summon left");
    assert_eq!(
        unsafe { OCG_DuelQueryPlayer(duel, 2, words.as_mut_ptr()) },
        0
    );
    let mut ex = [9u32; 6];
    assert_eq!(
        unsafe { OCG_DuelQueryPlayerEx(duel, 0, ex.as_mut_ptr(), 6) },
        5
    );
    assert_eq!(
        ex,
        [1, 1, 1, 1, 0, 9],
        "no additional summon; the sixth word untouched"
    );
    assert_eq!(
        unsafe { OCG_DuelQueryPlayerEx(duel, 0, ex.as_mut_ptr(), 2) },
        2
    );
    assert_eq!(
        unsafe { OCG_DuelQueryPlayerEx(duel, 2, ex.as_mut_ptr(), 6) },
        0
    );
    // the first prompt is player 0's idle prompt: Normal Summoning the first hand card offers the five Main Monster Zones
    let mut place = [9u32; 3];
    assert_eq!(
        unsafe { OCG_DuelQueryHandPlace(duel, 0, 0, place.as_mut_ptr()) },
        1
    );
    assert_eq!(
        place,
        [0xffff_ffe0, 0, 9],
        "the five Main Monster Zones, exact; the third word untouched"
    );
    assert_eq!(
        unsafe { OCG_DuelQueryHandPlace(duel, 1, 0, place.as_mut_ptr()) },
        0,
        "player 1 is not asked"
    );
    assert_eq!(
        unsafe { OCG_DuelQueryHandPlace(duel, 0, 9 << 16, place.as_mut_ptr()) },
        0,
        "no tenth summonable card"
    );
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

/// A duel with ten vanilla cards a side, started.
fn started_duel(
    scripts: &mut Vec<String>,
    logs: &mut Vec<(i32, String)>,
) -> (OcgDuelOptions, *mut c_void) {
    let opts = OcgDuelOptions::for_test(
        [1, 2, 3, 4],
        Some(card_reader),
        (scripts as *mut Vec<String>).cast(),
        Some(script_reader),
        (scripts as *mut Vec<String>).cast(),
        Some(log),
        (logs as *mut Vec<(i32, String)>).cast(),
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
    (opts, duel)
}

fn next(duel: *mut c_void) -> Vec<u8> {
    let mut len = 0u32;
    let p = unsafe { OCGX_Next(duel, &mut len) };
    assert!(!p.is_null());
    unsafe { std::slice::from_raw_parts(p.cast::<u8>(), len as usize) }.to_vec()
}

#[test]
fn a_duel_runs_through_the_typed_exports_and_can_be_saved_and_restored() {
    use ocgcore::protocol::{Progress, Response};
    let (mut scripts, mut logs) = (Vec::new(), Vec::new());
    let (opts, duel) = started_duel(&mut scripts, &mut logs);

    let first = next(duel);
    assert_eq!(first[0], 0, "a progress, not an error: {logs:?}");
    let Progress::Prompt { events, request } =
        Progress::from_wire(&first[1..]).expect("a progress")
    else {
        panic!("the duel should stop at a prompt");
    };
    assert!(!events.is_empty());

    // an answer that is not a response, one of the wrong kind and one out of range are refused and leave the prompt pending
    assert_eq!(unsafe { OCGX_Answer(duel, [250u8].as_ptr().cast(), 1) }, 4);
    let bad = Response::Bool(true).to_wire();
    assert_eq!(
        unsafe { OCGX_Answer(duel, bad.as_ptr().cast(), bad.len() as u32) },
        2
    );
    let out_of_range = Response::Summon(999).to_wire();
    assert_eq!(
        unsafe {
            OCGX_Answer(
                duel,
                out_of_range.as_ptr().cast(),
                out_of_range.len() as u32,
            )
        },
        3
    );
    let mut len = 0u32;
    let why = unsafe { OCGX_LastError(duel, &mut len) };
    assert!(!why.is_null() && len > 0);

    // a legal one is accepted
    let legal = match request.shape {
        ocgcore::protocol::Shape::Idle { counts, .. } if counts[0] > 0 => Response::Summon(0),
        _ => Response::ToEnd,
    };
    let bytes = legal.to_wire();
    assert_eq!(
        unsafe { OCGX_Answer(duel, bytes.as_ptr().cast(), bytes.len() as u32) },
        0,
        "{logs:?}"
    );
    assert_eq!(
        unsafe { OCGX_Answer(duel, bytes.as_ptr().cast(), bytes.len() as u32) },
        1,
        "no prompt is pending any more"
    );

    // save, keep playing, and a restored duel reaches the same next prompt
    let mut len = 0u32;
    let rec = unsafe { OCGX_Record(duel, &mut len) };
    assert!(!rec.is_null() && len > 0);
    let record = unsafe { std::slice::from_raw_parts(rec.cast::<u8>(), len as usize) }.to_vec();
    let second = next(duel);

    let mut restored = std::ptr::null_mut();
    assert_eq!(
        unsafe {
            OCGX_Restore(
                &mut restored,
                &opts,
                record.as_ptr().cast(),
                record.len() as u32,
            )
        },
        0
    );
    assert_eq!(
        next(restored),
        second,
        "the restored duel is in the same state"
    );
    assert_eq!(
        unsafe { OCGX_Restore(&mut restored, &opts, [1u8, 2, 3].as_ptr().cast(), 3) },
        7,
        "not a record"
    );

    unsafe { OCG_DestroyDuel(restored) };
    unsafe { OCG_DestroyDuel(duel) };
}
