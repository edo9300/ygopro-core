//! The Rust port of ocgcore behind the C `OCG_*` API (`oracle/ocgapi.h`), so a JS host written for the C core (the
//! browser's `ocg-bridge.js`) can load this module unchanged. Struct layouts, callback signatures and return codes are the
//! C ones; the host's card reader, script reader and log handler are called through function pointers (on WebAssembly,
//! table slots made with `addFunction`).
//!
//! One difference by construction: the C script reader answers a request by calling back `OCG_LoadScript` on the duel it was
//! given. The port's [`Host::load_script`] returns the source instead, so while the reader runs, `OCG_LoadScript` stores the
//! bytes it is given for the host to return.
//!
//! Panics (the port's gate on unported rules, or a bug) never cross the FFI boundary: the duel is marked dead, the message is
//! logged as an error, and every later call answers as for a finished duel.

use ocgcore::api::{CardData, Duel, Host, LogKind, NewCard, PlayerConfig, StatKind};
use ocgcore::types::{Location, Player, Position};
use ocgcore::Status;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

const OCG_VERSION_MAJOR: c_int = 11;
const OCG_VERSION_MINOR: c_int = 0;

/// `OCG_CardData`.
#[repr(C)]
pub struct OcgCardData {
    code: u32,
    alias: u32,
    setcodes: *mut u16,
    card_type: u32,
    level: u32,
    attribute: u32,
    race: u64,
    attack: i32,
    defense: i32,
    lscale: u32,
    rscale: u32,
    link_marker: u32,
}

/// `OCG_Player`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OcgPlayer {
    starting_lp: u32,
    starting_draw_count: u32,
    draw_count_per_turn: u32,
}

/// `OCG_DataReader`.
pub type DataReader = Option<unsafe extern "C" fn(*mut c_void, u32, *mut OcgCardData)>;
/// `OCG_DataReaderDone`.
pub type DataReaderDone = Option<unsafe extern "C" fn(*mut c_void, *mut OcgCardData)>;
/// `OCG_ScriptReader`.
pub type ScriptReader =
    Option<unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_char) -> c_int>;
/// `OCG_LogHandler`.
pub type LogHandler = Option<unsafe extern "C" fn(*mut c_void, *const c_char, c_int)>;
/// `OCG_StatChangeHandler`.
pub type StatChangeHandler =
    Option<unsafe extern "C" fn(*mut c_void, u32, u8, u32, u32, u32, u8, i32, i32)>;

/// `OCG_DuelOptions`.
#[repr(C)]
pub struct OcgDuelOptions {
    seed: [u64; 4],
    flags: u64,
    team1: OcgPlayer,
    team2: OcgPlayer,
    card_reader: DataReader,
    payload1: *mut c_void,
    script_reader: ScriptReader,
    payload2: *mut c_void,
    log_handler: LogHandler,
    payload3: *mut c_void,
    card_reader_done: DataReaderDone,
    payload4: *mut c_void,
    enable_unsafe_libraries: u8,
}

/// `OCG_NewCardInfo`.
#[repr(C)]
pub struct OcgNewCardInfo {
    team: u8,
    duelist: u8,
    code: u32,
    con: u8,
    loc: u32,
    seq: u32,
    pos: u32,
}

/// `OCG_QueryInfo`.
#[repr(C)]
pub struct OcgQueryInfo {
    flags: u32,
    con: u8,
    loc: u32,
    seq: u32,
    overlay_seq: u32,
}

thread_local! {
    /// Set while the host's script reader runs: `OCG_LoadScript` then hands the source to the host instead of the duel.
    static CAPTURING: Cell<bool> = const { Cell::new(false) };
    static CAPTURED: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
}

/// The services the JS host provides, through the C callbacks.
struct WasmHost {
    card_reader: unsafe extern "C" fn(*mut c_void, u32, *mut OcgCardData),
    card_reader_done: DataReaderDone,
    script_reader: unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_char) -> c_int,
    log_handler: LogHandler,
    payload: [*mut c_void; 4],
    /// The `OCG_Duel` handle the script reader is told about.
    handle: *mut c_void,
}

impl Host for WasmHost {
    fn card_data(&mut self, code: u32) -> Option<CardData> {
        let mut raw = OcgCardData {
            code: 0,
            alias: 0,
            setcodes: std::ptr::null_mut(),
            card_type: 0,
            level: 0,
            attribute: 0,
            race: 0,
            attack: 0,
            defense: 0,
            lscale: 0,
            rscale: 0,
            link_marker: 0,
        };
        // SAFETY: `raw` is a valid `OCG_CardData` for the reader to fill, as the C core passes it.
        unsafe { (self.card_reader)(self.payload[0], code, &raw mut raw) };
        let mut setcodes = Vec::new();
        if !raw.setcodes.is_null() {
            let mut p = raw.setcodes;
            // SAFETY: the reader's contract is a zero-terminated `uint16_t` list that stays valid until `card_reader_done`.
            unsafe {
                while *p != 0 {
                    setcodes.push(*p);
                    p = p.add(1);
                }
            }
        }
        let data = CardData {
            code: raw.code,
            alias: raw.alias,
            setcodes,
            card_type: raw.card_type,
            level: raw.level,
            attribute: raw.attribute,
            race: raw.race,
            attack: raw.attack,
            defense: raw.defense,
            left_scale: raw.lscale,
            right_scale: raw.rscale,
            link_marker: raw.link_marker,
        };
        if let Some(done) = self.card_reader_done {
            // SAFETY: gives back the same data the reader filled.
            unsafe { done(self.payload[3], &raw mut raw) };
        }
        // the C core treats a card the reader did not fill (code 0) as missing
        (data.code != 0).then_some(data)
    }

    fn load_script(&mut self, name: &str) -> Option<Cow<'_, [u8]>> {
        let name = CString::new(name.replace('\0', "")).ok()?;
        CAPTURED.with(|c| *c.borrow_mut() = None);
        CAPTURING.with(|c| c.set(true));
        // SAFETY: the reader gets the payload and handle it was configured with and a valid C string.
        unsafe { (self.script_reader)(self.payload[1], self.handle, name.as_ptr()) };
        CAPTURING.with(|c| c.set(false));
        CAPTURED.with(|c| c.borrow_mut().take()).map(Cow::Owned)
    }

    fn log(&mut self, kind: LogKind, message: &str) {
        let Some(handler) = self.log_handler else {
            return;
        };
        let ty = match kind {
            LogKind::Error => 0,
            LogKind::FromScript => 1,
            LogKind::Debug => 2,
        };
        if let Ok(s) = CString::new(message.replace('\0', " ")) {
            // SAFETY: valid C string, the payload the host gave.
            unsafe { handler(self.payload[2], s.as_ptr(), ty) };
        }
    }
}

/// What an `OCG_Duel` handle points to.
struct State {
    /// `None` only while the duel is being built.
    duel: Option<Duel>,
    /// The buffers the last `OCG_DuelGetMessage` / query call returned (valid until the next call).
    out: Vec<u8>,
    /// A panic or an unsupported rule killed the duel.
    dead: bool,
    /// Why the last `OCGX_Answer` was refused (valid until the next call).
    last_error: String,
}

impl State {
    fn guarded<R>(&mut self, what: &str, f: impl FnOnce(&mut Duel) -> R) -> Option<R> {
        if self.dead {
            return None;
        }
        let duel = self.duel.as_mut()?;
        match catch_unwind(AssertUnwindSafe(|| f(duel))) {
            Ok(r) => Some(r),
            Err(p) => {
                self.dead = true;
                let text = p
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_owned())
                    .or_else(|| p.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "panic".into());
                if let Some(d) = self.duel.as_mut() {
                    d.host_mut().log(
                        LogKind::Error,
                        &format!("panic in ocgcore ({what}): {text}"),
                    );
                }
                None
            }
        }
    }
}

unsafe fn state<'a>(duel: *mut c_void) -> Option<&'a mut State> {
    // SAFETY: a non-null handle is the `Box<State>` leaked by `OCG_CreateDuel`, per the C API's contract.
    unsafe { duel.cast::<State>().as_mut() }
}

/// Hands out `bytes` as the call's result: stored in the duel (valid until the next call) and `*length` set.
unsafe fn give(s: &mut State, bytes: Vec<u8>, length: *mut u32) -> *mut c_void {
    s.out = bytes;
    if !length.is_null() {
        // SAFETY: the caller's out parameter.
        unsafe { *length = u32::try_from(s.out.len()).unwrap_or(u32::MAX) };
    }
    s.out.as_mut_ptr().cast()
}

/// `OCG_GetVersion`.
#[no_mangle]
pub unsafe extern "C" fn OCG_GetVersion(major: *mut c_int, minor: *mut c_int) {
    // SAFETY: optional out parameters.
    unsafe {
        if !major.is_null() {
            *major = OCG_VERSION_MAJOR;
        }
        if !minor.is_null() {
            *minor = OCG_VERSION_MINOR;
        }
    }
}

/// The host a duel built from `o` talks to.
fn host_for(o: &OcgDuelOptions, handle: *mut c_void) -> WasmHost {
    WasmHost {
        card_reader: o.card_reader.expect("checked by the caller"),
        card_reader_done: o.card_reader_done,
        script_reader: o.script_reader.expect("checked by the caller"),
        log_handler: o.log_handler,
        payload: [o.payload1, o.payload2, o.payload3, o.payload4],
        handle,
    }
}

/// `OCG_CreateDuel`: 0 on success, else an `OCG_DuelCreationStatus`.
#[no_mangle]
pub unsafe extern "C" fn OCG_CreateDuel(
    out: *mut *mut c_void,
    options: *const OcgDuelOptions,
) -> c_int {
    // SAFETY: the C API's contract for both pointers.
    let (Some(out), Some(o)) = (unsafe { out.as_mut() }, unsafe { options.as_ref() }) else {
        return 1;
    };
    if o.card_reader.is_none() {
        return 3;
    }
    if o.script_reader.is_none() {
        return 4;
    }
    if o.seed == [0; 4] {
        return 6;
    }
    let state = Box::into_raw(Box::new(State {
        duel: None,
        out: Vec::new(),
        dead: false,
        last_error: String::new(),
    }));
    let host = host_for(o, state.cast());
    let player = |p: OcgPlayer| PlayerConfig {
        life_points: p.starting_lp,
        starting_draw: p.starting_draw_count,
        draw_per_turn: p.draw_count_per_turn,
    };
    let built = catch_unwind(AssertUnwindSafe(|| {
        Duel::builder(host)
            .seed(o.seed)
            .flags(o.flags)
            .player(Player::One, player(o.team1))
            .player(Player::Two, player(o.team2))
            .build()
    }));
    match built {
        Ok(Ok(duel)) => {
            // SAFETY: `state` came from `Box::into_raw` above and nothing else holds it.
            unsafe { (*state).duel = Some(duel) };
            *out = state.cast();
            0
        }
        _ => {
            // SAFETY: as above; the duel was not handed out.
            drop(unsafe { Box::from_raw(state) });
            2
        }
    }
}

/// `OCG_DestroyDuel`.
#[no_mangle]
pub unsafe extern "C" fn OCG_DestroyDuel(duel: *mut c_void) {
    if !duel.is_null() {
        // SAFETY: the handle came from `OCG_CreateDuel` and is not used again.
        let boxed = unsafe { Box::from_raw(duel.cast::<State>()) };
        // dropping Lua may run `__gc` natives; a panic there must not unwind into JS
        let _ = catch_unwind(AssertUnwindSafe(move || drop(boxed)));
    }
}

/// `OCG_DuelNewCard`.
#[no_mangle]
pub unsafe extern "C" fn OCG_DuelNewCard(duel: *mut c_void, info: *const OcgNewCardInfo) {
    // SAFETY: the C API's contract.
    let (Some(s), Some(i)) = (unsafe { state(duel) }, unsafe { info.as_ref() }) else {
        return;
    };
    let (Some(team), Some(con)) = (Player::from_id(i.team), Player::from_id(i.con)) else {
        if let Some(d) = s.duel.as_mut() {
            d.host_mut().log(
                LogKind::Error,
                &format!(
                    "OCG_DuelNewCard: team {} / controller {} is not a player",
                    i.team, i.con
                ),
            );
        }
        return;
    };
    let card = NewCard {
        team,
        duelist: i.duelist,
        controller: con,
        code: i.code,
        location: Location::from_bits_truncate(i.loc as u8),
        sequence: i.seq,
        position: Position::from_bits_truncate(i.pos as u8),
    };
    if let Some(Err(e)) = s.guarded("new_card", |d| d.new_card(card)) {
        if let Some(d) = s.duel.as_mut() {
            d.host_mut()
                .log(LogKind::Error, &format!("OCG_DuelNewCard({}): {e}", i.code));
        }
    }
}

/// `OCG_StartDuel`.
#[no_mangle]
pub unsafe extern "C" fn OCG_StartDuel(duel: *mut c_void) {
    // SAFETY: the C API's contract.
    if let Some(s) = unsafe { state(duel) } {
        s.guarded("start", Duel::start);
    }
}

/// `OCG_DuelSetStatChangeHandler` (fork extension); a null handler turns it off.
#[no_mangle]
pub unsafe extern "C" fn OCG_DuelSetStatChangeHandler(
    duel: *mut c_void,
    handler: StatChangeHandler,
    payload: *mut c_void,
) {
    // SAFETY: the C API's contract.
    let Some(s) = (unsafe { state(duel) }) else {
        return;
    };
    let Some(d) = s.duel.as_mut() else { return };
    d.set_stat_change_handler(handler.map(|h| {
        Box::new(move |c: &ocgcore::api::StatChange| {
            let kind = u8::from(c.kind == StatKind::Defense);
            // SAFETY: the host's handler with the payload it gave.
            unsafe {
                h(
                    payload,
                    c.msg_serial,
                    c.controller,
                    c.location,
                    c.sequence,
                    c.code,
                    kind,
                    c.old_value,
                    c.new_value,
                )
            };
        }) as ocgcore::api::StatChangeHandler
    }));
}

/// `OCG_DuelProcess`: 0 end, 1 awaiting a response, 2 continue.
#[no_mangle]
pub unsafe extern "C" fn OCG_DuelProcess(duel: *mut c_void) -> c_int {
    // SAFETY: the C API's contract.
    let Some(s) = (unsafe { state(duel) }) else {
        return 0;
    };
    // An unsupported rule is an error value, not a panic: it works with `panic = "abort"` too, and the host sees the reason in its log.
    match s.guarded("process", Duel::try_process) {
        Some(Ok(Status::Awaiting)) => 1,
        Some(Ok(Status::Continue)) => 2,
        Some(Ok(Status::End)) | None => 0,
        Some(Err(e)) => {
            s.dead = true;
            if let Some(d) = s.duel.as_mut() {
                d.host_mut()
                    .log(LogKind::Error, &format!("ocgcore stopped the duel: {e}"));
            }
            0
        }
    }
}

/// `OCG_DuelGetMessage`: the framed messages produced since the last call; valid until the next call on this duel.
#[no_mangle]
pub unsafe extern "C" fn OCG_DuelGetMessage(duel: *mut c_void, length: *mut u32) -> *mut c_void {
    // SAFETY: the C API's contract.
    let Some(s) = (unsafe { state(duel) }) else {
        return std::ptr::null_mut();
    };
    let bytes = s
        .guarded("take_messages", Duel::take_messages)
        .unwrap_or_default();
    // SAFETY: `length` is the caller's out parameter.
    unsafe { give(s, bytes, length) }
}

/// `OCG_DuelSetResponse`.
#[no_mangle]
pub unsafe extern "C" fn OCG_DuelSetResponse(
    duel: *mut c_void,
    buffer: *const c_void,
    length: u32,
) {
    // SAFETY: the C API's contract: `length` readable bytes at `buffer`.
    let Some(s) = (unsafe { state(duel) }) else {
        return;
    };
    let bytes = if buffer.is_null() || length == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(buffer.cast::<u8>(), length as usize) }
    };
    s.guarded("respond", |d| d.respond(bytes));
}

/// `OCG_LoadScript`: 1 if the script ran, else 0. Called from inside the script reader, it hands the source to the host
/// (see the module docs) and answers 1.
#[no_mangle]
pub unsafe extern "C" fn OCG_LoadScript(
    duel: *mut c_void,
    buffer: *const c_char,
    length: u32,
    name: *const c_char,
) -> c_int {
    // SAFETY: `length` readable bytes at `buffer`.
    let bytes = if buffer.is_null() {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(buffer.cast::<u8>(), length as usize) }
    };
    if CAPTURING.with(Cell::get) {
        CAPTURED.with(|c| *c.borrow_mut() = Some(bytes.to_vec()));
        return 1;
    }
    // SAFETY: the C API's contract.
    let Some(s) = (unsafe { state(duel) }) else {
        return 0;
    };
    // SAFETY: a C string.
    let name = if name.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned()
    };
    s.guarded("load_script", |d| d.load_script(&name, bytes))
        .map_or(0, c_int::from)
}

/// `OCG_DuelQueryCount`.
#[no_mangle]
pub unsafe extern "C" fn OCG_DuelQueryCount(duel: *mut c_void, team: u8, loc: u32) -> u32 {
    // SAFETY: the C API's contract.
    let Some(s) = (unsafe { state(duel) }) else {
        return 0;
    };
    s.guarded("query_count", |d| d.query_count(team, loc))
        .unwrap_or(0)
}

/// `OCG_DuelQueryPlayer` (fork extension, the player query): writes can summon, can set, can special summon (0 / 1)
/// and the Normal Summons / Sets left this turn to `out[0..4]`; returns 1, or 0 (nothing written) for a team that is not
/// a player.
#[no_mangle]
pub unsafe extern "C" fn OCG_DuelQueryPlayer(duel: *mut c_void, team: u8, out: *mut u32) -> c_int {
    // SAFETY: the C API's contract.
    let Some(s) = (unsafe { state(duel) }) else {
        return 0;
    };
    if out.is_null() {
        return 0;
    }
    let Some(q) = s
        .guarded("query_player", |d| d.query_player(team))
        .flatten()
    else {
        return 0;
    };
    let words = [
        u32::from(q.can_summon),
        u32::from(q.can_set),
        u32::from(q.can_special_summon),
        q.summons_left,
    ];
    // SAFETY: `out` points to four `u32`s (the caller's contract).
    unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), out, 4) };
    1
}

/// `OCG_DuelQueryPlayerEx` (fork extension, the player query): the words of `OCG_DuelQueryPlayer` followed by the
/// additional Normal Summons an `EFFECT_EXTRA_SUMMON_COUNT` grants (0 / 1), the first `n` of these five written to
/// `out`; returns the number written, or 0 (nothing written) for a team that is not a player.
#[no_mangle]
pub unsafe extern "C" fn OCG_DuelQueryPlayerEx(
    duel: *mut c_void,
    team: u8,
    out: *mut u32,
    n: u32,
) -> c_int {
    // SAFETY: the C API's contract.
    let Some(s) = (unsafe { state(duel) }) else {
        return 0;
    };
    if out.is_null() {
        return 0;
    }
    let Some(q) = s
        .guarded("query_player", |d| d.query_player(team))
        .flatten()
    else {
        return 0;
    };
    let words = [
        u32::from(q.can_summon),
        u32::from(q.can_set),
        u32::from(q.can_special_summon),
        q.summons_left,
        q.extra_summons,
    ];
    let k = words.len().min(n as usize);
    // SAFETY: `out` points to `n` `u32`s (the caller's contract).
    unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), out, k) };
    c_int::try_from(k).unwrap_or(0)
}

/// `OCG_DuelQueryHandPlace` (fork extension, md A17, `Duel::query_hand_place`): the place mask of a hand card's idle
/// command `response` (the `MSG_SELECT_IDLECMD` answer value, `kind | index << 16`) while `team` answers that prompt, or
/// of a `MSG_SELECT_BATTLECMD` activation (kind 0).
/// Writes two words to `out`: the `MSG_SELECT_PLACE`-encoded flag (set bits cannot be chosen) and the kind
/// (0 exact, 1 fixed zone without a prompt, 2 superset, 3 from the current field); returns 1, or 0 (nothing written)
/// when there is no answer.
#[no_mangle]
pub unsafe extern "C" fn OCG_DuelQueryHandPlace(
    duel: *mut c_void,
    team: u8,
    response: i32,
    out: *mut u32,
) -> c_int {
    // SAFETY: the C API's contract.
    let Some(s) = (unsafe { state(duel) }) else {
        return 0;
    };
    if out.is_null() {
        return 0;
    }
    let Some(q) = s
        .guarded("query_hand_place", |d| d.query_hand_place(team, response))
        .flatten()
    else {
        return 0;
    };
    let words = [q.flag, q.kind as u32];
    // SAFETY: `out` points to two `u32`s (the caller's contract).
    unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), out, 2) };
    1
}

/// `OCG_DuelQuery`: one card; null when there is none.
#[no_mangle]
pub unsafe extern "C" fn OCG_DuelQuery(
    duel: *mut c_void,
    length: *mut u32,
    info: *const OcgQueryInfo,
) -> *mut c_void {
    // SAFETY: the C API's contract.
    let (Some(s), Some(i)) = (unsafe { state(duel) }, unsafe { info.as_ref() }) else {
        return std::ptr::null_mut();
    };
    match s
        .guarded("query", |d| d.query_card(i.con, i.loc, i.seq, i.flags))
        .flatten()
    {
        // SAFETY: `length` is the caller's out parameter.
        Some(b) => unsafe { give(s, b, length) },
        None => {
            if !length.is_null() {
                // SAFETY: as above.
                unsafe { *length = 0 };
            }
            std::ptr::null_mut()
        }
    }
}

/// `OCG_DuelQueryLocation`.
#[no_mangle]
pub unsafe extern "C" fn OCG_DuelQueryLocation(
    duel: *mut c_void,
    length: *mut u32,
    info: *const OcgQueryInfo,
) -> *mut c_void {
    // SAFETY: the C API's contract.
    let (Some(s), Some(i)) = (unsafe { state(duel) }, unsafe { info.as_ref() }) else {
        return std::ptr::null_mut();
    };
    let b = s
        .guarded("query_location", |d| {
            d.query_location(i.con, i.loc, i.flags)
        })
        .unwrap_or_default();
    // SAFETY: `length` is the caller's out parameter.
    unsafe { give(s, b, length) }
}

/// `OCG_DuelQueryField`.
#[no_mangle]
pub unsafe extern "C" fn OCG_DuelQueryField(duel: *mut c_void, length: *mut u32) -> *mut c_void {
    // SAFETY: the C API's contract.
    let Some(s) = (unsafe { state(duel) }) else {
        return std::ptr::null_mut();
    };
    let b = s
        .guarded("query_field", |d| d.query_field())
        .unwrap_or_default();
    // SAFETY: `length` is the caller's out parameter.
    unsafe { give(s, b, length) }
}

/// Constructors for the integration tests (the C structs have private fields).
#[doc(hidden)]
impl OcgCardData {
    /// Fills a vanilla level-4 1000/1000 monster.
    ///
    /// # Safety
    /// `d` must point to a valid `OCG_CardData`.
    pub unsafe fn fill_for_test(d: *mut Self, code: u32) {
        // SAFETY: the caller's contract.
        let d = unsafe { &mut *d };
        d.code = code;
        d.card_type = 0x11; // monster | normal
        d.level = 4;
        d.attribute = 1;
        d.race = 1;
        d.attack = 1000;
        d.defense = 1000;
    }
}

#[doc(hidden)]
impl OcgDuelOptions {
    /// Options for tests: 8000 LP, draw 5, then 1 per turn.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn for_test(
        seed: [u64; 4],
        card_reader: DataReader,
        p1: *mut c_void,
        script_reader: ScriptReader,
        p2: *mut c_void,
        log_handler: LogHandler,
        p3: *mut c_void,
        done: DataReaderDone,
    ) -> Self {
        let player = OcgPlayer {
            starting_lp: 8000,
            starting_draw_count: 5,
            draw_count_per_turn: 1,
        };
        Self {
            seed,
            flags: 0,
            team1: player,
            team2: player,
            card_reader,
            payload1: p1,
            script_reader,
            payload2: p2,
            log_handler,
            payload3: p3,
            card_reader_done: done,
            payload4: std::ptr::null_mut(),
            enable_unsafe_libraries: 0,
        }
    }
}

#[doc(hidden)]
impl OcgNewCardInfo {
    /// A card for `team`, controlled by it.
    #[must_use]
    pub fn for_test(team: u8, code: u32, loc: u32, seq: u32, pos: u32) -> Self {
        Self {
            team,
            duelist: 0,
            code,
            con: team,
            loc,
            seq,
            pos,
        }
    }
}

// ---- The typed interface: compact binary, see `ocgcore::protocol_wire` ---------------------------------------------------
//
// `OCG_DuelProcess` / `OCG_DuelGetMessage` / `OCG_DuelSetResponse` above are upstream's byte API. The `OCGX_*` functions
// drive the same duel through `Duel::next` / `Duel::answer`: the engine reports every prompt as one buffer and checks every
// answer, so the host never builds response bytes. Use one API or the other on a duel, not both. Create the duel,
// add its cards and call `OCG_StartDuel` as usual.

/// `OCGX_Next`: runs the duel to the next prompt or its end. The buffer is `0` + a `Progress` (`protocol_wire`), or `2` + a
/// UTF-8 reason when the duel stopped on a rule the engine does not model (the duel is then dead). Valid until the next
/// call on this duel; null if the handle is dead.
#[no_mangle]
pub unsafe extern "C" fn OCGX_Next(duel: *mut c_void, length: *mut u32) -> *mut c_void {
    // SAFETY: the C API's contract.
    let Some(s) = (unsafe { state(duel) }) else {
        return std::ptr::null_mut();
    };
    let Some(result) = s.guarded("next", Duel::next) else {
        return std::ptr::null_mut();
    };
    let bytes = match result {
        Ok(progress) => {
            let mut b = vec![0];
            b.extend(progress.to_wire());
            b
        }
        Err(e) => {
            s.dead = true;
            let text = e.to_string();
            if let Some(d) = s.duel.as_mut() {
                d.host_mut()
                    .log(LogKind::Error, &format!("ocgcore stopped the duel: {text}"));
            }
            let mut b = vec![2];
            b.extend(text.into_bytes());
            b
        }
    };
    // SAFETY: `length` is the caller's out parameter.
    unsafe { give(s, bytes, length) }
}

/// `OCGX_Answer`: answers the pending prompt with a `Response` (`protocol_wire`). 0 if accepted; 1 no prompt is pending, 2 the
/// answer is of the wrong kind, 3 it breaks a rule of the prompt, 4 the buffer is not a response, 5 the duel is dead. After
/// 1..=4 the prompt stays pending, so the host can answer again; `OCGX_LastError` says why.
#[no_mangle]
pub unsafe extern "C" fn OCGX_Answer(
    duel: *mut c_void,
    buffer: *const c_void,
    length: u32,
) -> c_int {
    use ocgcore::protocol::{InvalidResponse, Response};
    // SAFETY: the C API's contract.
    let Some(s) = (unsafe { state(duel) }) else {
        return 5;
    };
    let bytes = if buffer.is_null() || length == 0 {
        &[][..]
    } else {
        // SAFETY: `length` readable bytes at `buffer`.
        unsafe { std::slice::from_raw_parts(buffer.cast::<u8>(), length as usize) }
    };
    let response = match Response::from_wire(bytes) {
        Ok(r) => r,
        Err(e) => {
            s.last_error = e.to_string();
            return 4;
        }
    };
    match s.guarded("answer", |d| d.answer(&response)) {
        None => 5,
        Some(Ok(())) => 0,
        Some(Err(e)) => {
            s.last_error = e.to_string();
            match e {
                InvalidResponse::NoRequest => 1,
                InvalidResponse::WrongKind { .. } => 2,
                InvalidResponse::Illegal(_) => 3,
            }
        }
    }
}

/// `OCGX_LastError`: the reason the last `OCGX_Answer` was refused, as UTF-8; valid until the next call on this duel.
#[no_mangle]
pub unsafe extern "C" fn OCGX_LastError(duel: *mut c_void, length: *mut u32) -> *mut c_void {
    // SAFETY: the C API's contract.
    let Some(s) = (unsafe { state(duel) }) else {
        return std::ptr::null_mut();
    };
    let text = s.last_error.clone().into_bytes();
    // SAFETY: `length` is the caller's out parameter.
    unsafe { give(s, text, length) }
}

/// `OCGX_Record`: the duel so far as a `DuelRecord` (seed, rules, players and every input). Keep it to save the game; valid
/// until the next call on this duel.
#[no_mangle]
pub unsafe extern "C" fn OCGX_Record(duel: *mut c_void, length: *mut u32) -> *mut c_void {
    // SAFETY: the C API's contract.
    let Some(s) = (unsafe { state(duel) }) else {
        return std::ptr::null_mut();
    };
    let Some(bytes) = s.guarded("record", |d| d.record().encode()) else {
        return std::ptr::null_mut();
    };
    // SAFETY: `length` is the caller's out parameter.
    unsafe { give(s, bytes, length) }
}

/// `OCGX_Restore`: rebuilds a duel from an `OCGX_Record` buffer by replaying it, then hands it out like `OCG_CreateDuel`.
/// `options` supplies only the callbacks (readers and log handler): the seed, rules and players come from the record, and
/// the host must give the same card data and scripts as the original. Go on with `OCGX_Next`: the duel may already be at its
/// prompt, which `OCG_DuelProcess` would run past. 0 on success, else an `OCG_DuelCreationStatus`
/// (1 bad argument, 2 the record cannot be replayed, 3 no card reader, 4 no script reader, 7 not a record).
#[no_mangle]
pub unsafe extern "C" fn OCGX_Restore(
    out: *mut *mut c_void,
    options: *const OcgDuelOptions,
    record: *const c_void,
    length: u32,
) -> c_int {
    use ocgcore::record::DuelRecord;
    // SAFETY: the C API's contract for the pointers.
    let (Some(out), Some(o)) = (unsafe { out.as_mut() }, unsafe { options.as_ref() }) else {
        return 1;
    };
    if record.is_null() {
        return 1;
    }
    if o.card_reader.is_none() {
        return 3;
    }
    if o.script_reader.is_none() {
        return 4;
    }
    // SAFETY: `length` readable bytes at `record`.
    let bytes = unsafe { std::slice::from_raw_parts(record.cast::<u8>(), length as usize) };
    let Ok(record) = DuelRecord::decode(bytes) else {
        return 7;
    };
    let state = Box::into_raw(Box::new(State {
        duel: None,
        out: Vec::new(),
        dead: false,
        last_error: String::new(),
    }));
    let host = host_for(o, state.cast());
    match catch_unwind(AssertUnwindSafe(|| Duel::restore(&record, host))) {
        Ok(Ok(duel)) => {
            // SAFETY: `state` came from `Box::into_raw` above and nothing else holds it.
            unsafe { (*state).duel = Some(duel) };
            *out = state.cast();
            0
        }
        _ => {
            // SAFETY: as above; the duel was not handed out.
            drop(unsafe { Box::from_raw(state) });
            2
        }
    }
}
