//! Safe wrapper over `oracle/build/libocgcore.so` (the C++ core's C API).

use crate::corpus::Corpus;
use libloading::{Library, Symbol};
use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::path::Path;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct RawCardData {
    code: u32,
    alias: u32,
    setcodes: usize,
    typ: u32,
    level: u32,
    attribute: u32,
    race: u64,
    attack: i32,
    defense: i32,
    lscale: u32,
    rscale: u32,
    link_marker: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RawPlayer {
    starting_lp: u32,
    starting_draw_count: u32,
    draw_count_per_turn: u32,
}

#[repr(C)]
struct RawOptions {
    seed: [u64; 4],
    flags: u64,
    team1: RawPlayer,
    team2: RawPlayer,
    card_reader: extern "C" fn(*mut c_void, u32, *mut RawCardData),
    payload1: *mut c_void,
    script_reader: extern "C" fn(*mut c_void, *mut c_void, *const c_char) -> c_int,
    payload2: *mut c_void,
    log_handler: extern "C" fn(*mut c_void, *const c_char, c_int),
    payload3: *mut c_void,
    card_reader_done: extern "C" fn(*mut c_void, *mut RawCardData),
    payload4: *mut c_void,
    enable_unsafe_libraries: u8,
}

type LoadScriptFn = unsafe extern "C" fn(*mut c_void, *const c_char, u32, *const c_char) -> c_int;

/// State the C callbacks reach through their payload pointers.
struct Ctx<'c> {
    corpus: &'c Corpus,
    load_script: LoadScriptFn,
    /// Setcode arrays must stay alive while the core reads them.
    setcodes: RefCell<Vec<Box<[u16]>>>,
    logs: RefCell<Vec<String>>,
    /// Script names requested that the corpus could not supply.
    missing: RefCell<Vec<String>>,
    /// Stat changes the fork's handler reported (see [`Duel::enable_stat_changes`]).
    stats: RefCell<Vec<StatEvent>>,
}

/// One call of the fork's `OCG_StatChangeHandler`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatEvent {
    /// Ordinal of the message created next.
    pub serial: u32,
    /// Controller.
    pub controller: u8,
    /// Location (always the Monster Zone).
    pub location: u32,
    /// Zone index.
    pub sequence: u32,
    /// Card code.
    pub code: u32,
    /// 0 ATK, 1 DEF.
    pub kind: u8,
    /// Previously reported value.
    pub old: i32,
    /// New value.
    pub new: i32,
}

type RawStatHandler = extern "C" fn(*mut c_void, u32, u8, u32, u32, u32, u8, i32, i32);

#[allow(clippy::too_many_arguments)]
extern "C" fn stat_handler(
    payload: *mut c_void,
    serial: u32,
    controller: u8,
    location: u32,
    sequence: u32,
    code: u32,
    kind: u8,
    old: i32,
    new: i32,
) {
    // SAFETY: payload is the `Ctx` owned by the `Duel`.
    unsafe {
        let ctx = &*(payload.cast::<Ctx<'_>>());
        ctx.stats.borrow_mut().push(StatEvent {
            serial,
            controller,
            location,
            sequence,
            code,
            kind,
            old,
            new,
        });
    }
}

extern "C" fn card_reader(payload: *mut c_void, code: u32, out: *mut RawCardData) {
    // SAFETY: payload is the `Ctx` owned by the `Duel`; `out` is a valid writable struct.
    unsafe {
        let ctx = &*(payload.cast::<Ctx<'_>>());
        let Some(row) = ctx.corpus.card(code) else {
            // an unknown card: all zero (the code too), as the Rust host's `None`
            *out = RawCardData::default();
            return;
        };
        let mut sc: Vec<u16> = row.setcodes.clone();
        sc.push(0);
        let sc = sc.into_boxed_slice();
        let ptr = sc.as_ptr() as usize;
        ctx.setcodes.borrow_mut().push(sc);
        *out = RawCardData {
            code,
            alias: row.alias,
            setcodes: ptr,
            typ: row.typ,
            level: row.level,
            attribute: row.attribute,
            race: row.race,
            attack: row.attack,
            defense: row.defense,
            lscale: row.lscale,
            rscale: row.rscale,
            link_marker: row.link_marker,
        };
    }
}
extern "C" fn card_reader_done(_: *mut c_void, _: *mut RawCardData) {}
extern "C" fn script_reader(payload: *mut c_void, duel: *mut c_void, name: *const c_char) -> c_int {
    // SAFETY: payload is the `Ctx` owned by the `Duel`; `name` is NUL-terminated.
    unsafe {
        let ctx = &*(payload.cast::<Ctx<'_>>());
        let name_str = CStr::from_ptr(name).to_string_lossy().into_owned();
        match ctx.corpus.script(&name_str) {
            Some(src) => {
                let len = u32::try_from(src.len()).unwrap_or(u32::MAX);
                (ctx.load_script)(duel, src.as_ptr().cast(), len, name)
            }
            None => {
                ctx.missing.borrow_mut().push(name_str);
                0
            }
        }
    }
}
extern "C" fn log_handler(payload: *mut c_void, msg: *const c_char, _ty: c_int) {
    // SAFETY: payload is the `Ctx` owned by the `Duel`; msg is NUL-terminated.
    unsafe {
        let ctx = &*(payload.cast::<Ctx<'_>>());
        ctx.logs
            .borrow_mut()
            .push(CStr::from_ptr(msg).to_string_lossy().into_owned());
    }
}

#[repr(C)]
struct RawNewCard {
    team: u8,
    duelist: u8,
    code: u32,
    con: u8,
    loc: u32,
    seq: u32,
    pos: u32,
}

#[repr(C)]
struct RawQueryInfo {
    flags: u32,
    con: u8,
    loc: u32,
    seq: u32,
    overlay_seq: u32,
}

/// Outcome of `OCG_DuelProcess`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The duel ended.
    End,
    /// Waiting for a response.
    Awaiting,
    /// More processing possible.
    Continue,
}

/// A loaded oracle library.
pub struct OracleLib(Library);

impl OracleLib {
    /// Loads the shared library at `path`.
    ///
    /// # Errors
    /// Returns the loader error.
    pub fn load(path: &Path) -> Result<Self, libloading::Error> {
        // SAFETY: loading our own freshly built library.
        unsafe { Library::new(path).map(Self) }
    }

    /// `(major, minor)` API version.
    #[must_use]
    pub fn version(&self) -> (i32, i32) {
        // SAFETY: symbol signature matches ocgapi.h.
        unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut c_int, *mut c_int)> =
                self.0.get(b"OCG_GetVersion").unwrap();
            let (mut a, mut b) = (0, 0);
            f(&mut a, &mut b);
            (a, b)
        }
    }

    /// Creates a duel backed by `corpus`; returns the creation status code and the duel if any.
    #[must_use]
    pub fn create_duel<'a>(
        &'a self,
        corpus: &'a Corpus,
        seed: [u64; 4],
        flags: u64,
    ) -> (i32, Option<Duel<'a>>) {
        self.create_duel_with(corpus, seed, flags, [(8000, 5, 1); 2])
    }

    /// Like [`Self::create_duel`] with `(life points, starting draw, draw per turn)` per team.
    #[must_use]
    pub fn create_duel_with<'a>(
        &'a self,
        corpus: &'a Corpus,
        seed: [u64; 4],
        flags: u64,
        teams: [(u32, u32, u32); 2],
    ) -> (i32, Option<Duel<'a>>) {
        // SAFETY: symbol signature matches ocgapi.h; the pointer is copied out of the Symbol
        // and stays valid while `self` (the loaded library) lives.
        let load_script: LoadScriptFn =
            unsafe { *self.0.get::<LoadScriptFn>(b"OCG_LoadScript").unwrap() };
        let ctx = Box::new(Ctx {
            corpus,
            load_script,
            setcodes: RefCell::new(Vec::new()),
            logs: RefCell::new(Vec::new()),
            missing: RefCell::new(Vec::new()),
            stats: RefCell::new(Vec::new()),
        });
        let cp: *mut c_void = std::ptr::addr_of!(*ctx).cast_mut().cast();
        let raw = |(lp, start, per_turn): (u32, u32, u32)| RawPlayer {
            starting_lp: lp,
            starting_draw_count: start,
            draw_count_per_turn: per_turn,
        };
        let (p1, p2) = (raw(teams[0]), raw(teams[1]));
        let opts = RawOptions {
            seed,
            flags,
            team1: p1,
            team2: p2,
            card_reader,
            payload1: cp,
            script_reader,
            payload2: cp,
            log_handler,
            payload3: cp,
            card_reader_done,
            payload4: cp,
            enable_unsafe_libraries: 0,
        };
        let mut duel: *mut c_void = std::ptr::null_mut();
        // SAFETY: signatures match ocgapi.h; `opts` outlives the call.
        let status = unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut *mut c_void, *const RawOptions) -> c_int> =
                self.0.get(b"OCG_CreateDuel").unwrap();
            f(&mut duel, &opts)
        };
        if duel.is_null() {
            return (status, None);
        }
        (
            status,
            Some(Duel {
                lib: self,
                ptr: duel,
                ctx,
            }),
        )
    }
}

/// A live oracle duel.
pub struct Duel<'a> {
    lib: &'a OracleLib,
    ptr: *mut c_void,
    ctx: Box<Ctx<'a>>,
}

impl Duel<'_> {
    /// Log lines the core has emitted so far.
    #[must_use]
    pub fn logs(&self) -> Vec<String> {
        self.ctx.logs.borrow().clone()
    }

    /// Installs the fork's stat-change handler (`OCG_DuelSetStatChangeHandler`); `false` when the library is a stock build.
    pub fn enable_stat_changes(&mut self) -> bool {
        // SAFETY: signature matches the fork's ocgapi.h; the payload (the boxed `Ctx`) outlives the duel.
        unsafe {
            let Ok(f) =
                self.lib
                    .0
                    .get::<unsafe extern "C" fn(*mut c_void, Option<RawStatHandler>, *mut c_void)>(
                        b"OCG_DuelSetStatChangeHandler",
                    )
            else {
                return false;
            };
            f(
                self.ptr,
                Some(stat_handler),
                std::ptr::addr_of!(*self.ctx).cast_mut().cast(),
            );
        }
        true
    }

    /// The stat changes reported since the last call.
    pub fn take_stat_changes(&mut self) -> Vec<StatEvent> {
        std::mem::take(&mut *self.ctx.stats.borrow_mut())
    }

    /// Script names the core requested that the corpus did not have.
    #[must_use]
    pub fn missing_scripts(&self) -> Vec<String> {
        self.ctx.missing.borrow().clone()
    }

    /// Runs a raw chunk of Lua in the oracle (`OCG_LoadScript`); returns the core's result.
    pub fn exec(&mut self, source: &str, name: &str) -> bool {
        let cname = std::ffi::CString::new(name).expect("no NUL in chunk name");
        // SAFETY: valid duel pointer; buffers outlive the call.
        unsafe {
            (self.ctx.load_script)(
                self.ptr,
                source.as_ptr().cast(),
                u32::try_from(source.len()).unwrap_or(u32::MAX),
                cname.as_ptr(),
            ) != 0
        }
    }

    /// Loads a script the way the host does at duel start; returns the core's result.
    pub fn load_script(&mut self, name: &str) -> bool {
        let Some(src) = self.ctx.corpus.script(name) else {
            self.ctx.missing.borrow_mut().push(name.to_owned());
            return false;
        };
        let cname = std::ffi::CString::new(name).expect("no NUL in script name");
        // SAFETY: valid duel pointer; buffers outlive the call.
        unsafe {
            (self.ctx.load_script)(
                self.ptr,
                src.as_ptr().cast(),
                u32::try_from(src.len()).unwrap_or(u32::MAX),
                cname.as_ptr(),
            ) != 0
        }
    }
    /// Adds a card (`OCG_DuelNewCard`).
    pub fn new_card(
        &mut self,
        team: u8,
        code: u32,
        controller: u8,
        location: u32,
        sequence: u32,
        position: u32,
    ) {
        self.new_card_duelist(team, 0, code, controller, location, sequence, position);
    }

    /// Adds a card of the given duelist of a tag team (`OCG_DuelNewCard` with `duelist` set).
    #[allow(clippy::too_many_arguments)]
    pub fn new_card_duelist(
        &mut self,
        team: u8,
        duelist: u8,
        code: u32,
        controller: u8,
        location: u32,
        sequence: u32,
        position: u32,
    ) {
        let info = RawNewCard {
            team,
            duelist,
            code,
            con: controller,
            loc: location,
            seq: sequence,
            pos: position,
        };
        // SAFETY: valid duel pointer; `info` outlives the call.
        unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut c_void, *const RawNewCard)> =
                self.lib.0.get(b"OCG_DuelNewCard").unwrap();
            f(self.ptr, &info);
        }
    }

    /// Starts the duel (`OCG_StartDuel`).
    pub fn start(&mut self) {
        // SAFETY: valid duel pointer.
        unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut c_void)> =
                self.lib.0.get(b"OCG_StartDuel").unwrap();
            f(self.ptr);
        }
    }

    /// Runs `OCG_DuelProcess`.
    pub fn process(&mut self) -> Status {
        // SAFETY: valid duel pointer.
        let r = unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut c_void) -> c_int> =
                self.lib.0.get(b"OCG_DuelProcess").unwrap();
            f(self.ptr)
        };
        match r {
            0 => Status::End,
            1 => Status::Awaiting,
            _ => Status::Continue,
        }
    }

    /// Sets the response to the pending prompt (`OCG_DuelSetResponse`).
    pub fn set_response(&mut self, bytes: &[u8]) {
        // SAFETY: valid duel pointer; the core copies the buffer.
        unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut c_void, *const c_void, u32)> =
                self.lib.0.get(b"OCG_DuelSetResponse").unwrap();
            f(
                self.ptr,
                bytes.as_ptr().cast(),
                u32::try_from(bytes.len()).expect("response too large"),
            );
        }
    }

    /// Queries the whole field (`OCG_DuelQueryField`).
    pub fn query_field(&mut self) -> Vec<u8> {
        // SAFETY: the core returns a pointer valid until the next query call.
        unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut c_void, *mut u32) -> *mut u8> =
                self.lib.0.get(b"OCG_DuelQueryField").unwrap();
            let mut len = 0u32;
            let p = f(self.ptr, &raw mut len);
            if p.is_null() || len == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(p, len as usize).to_vec()
            }
        }
    }

    /// `OCG_DuelQueryCount`.
    pub fn query_count(&mut self, team: u8, location: u32) -> u32 {
        // SAFETY: valid duel pointer.
        unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut c_void, u8, u32) -> u32> =
                self.lib.0.get(b"OCG_DuelQueryCount").unwrap();
            f(self.ptr, team, location)
        }
    }

    fn query_with(&mut self, symbol: &[u8], info: &RawQueryInfo) -> Option<Vec<u8>> {
        // SAFETY: the core returns a pointer valid until the next query call (or null).
        unsafe {
            let f: Symbol<
                unsafe extern "C" fn(*mut c_void, *mut u32, *const RawQueryInfo) -> *mut u8,
            > = self.lib.0.get(symbol).unwrap();
            let mut len = 0u32;
            let p = f(self.ptr, &raw mut len, info);
            if p.is_null() {
                None
            } else {
                Some(std::slice::from_raw_parts(p, len as usize).to_vec())
            }
        }
    }

    /// `OCG_DuelQuery`: one card, or `None` if there is none.
    pub fn query_card(
        &mut self,
        team: u8,
        location: u32,
        sequence: u32,
        flags: u32,
    ) -> Option<Vec<u8>> {
        self.query_with(
            b"OCG_DuelQuery",
            &RawQueryInfo {
                flags,
                con: team,
                loc: location,
                seq: sequence,
                overlay_seq: 0,
            },
        )
    }

    /// `OCG_DuelQuery` with an overlay sequence (`info.overlay_seq`).
    pub fn query_card_overlay(
        &mut self,
        team: u8,
        location: u32,
        sequence: u32,
        overlay_seq: u32,
        flags: u32,
    ) -> Option<Vec<u8>> {
        self.query_with(
            b"OCG_DuelQuery",
            &RawQueryInfo {
                flags,
                con: team,
                loc: location,
                seq: sequence,
                overlay_seq,
            },
        )
    }

    /// `OCG_DuelQueryLocation`: a whole location (empty if the arguments are invalid).
    pub fn query_location(&mut self, team: u8, location: u32, flags: u32) -> Vec<u8> {
        self.query_with(
            b"OCG_DuelQueryLocation",
            &RawQueryInfo {
                flags,
                con: team,
                loc: location,
                seq: 0,
                overlay_seq: 0,
            },
        )
        .unwrap_or_default()
    }

    /// Drains the pending message buffer.
    pub fn messages(&mut self) -> Vec<u8> {
        // SAFETY: the core returns a pointer valid until the next call.
        unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut c_void, *mut u32) -> *mut u8> =
                self.lib.0.get(b"OCG_DuelGetMessage").unwrap();
            let mut len = 0u32;
            let p = f(self.ptr, &mut len);
            if p.is_null() || len == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(p, len as usize).to_vec()
            }
        }
    }
}

impl Drop for Duel<'_> {
    fn drop(&mut self) {
        // SAFETY: valid duel pointer, destroyed exactly once.
        unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut c_void)> =
                self.lib.0.get(b"OCG_DestroyDuel").unwrap();
            f(self.ptr);
        }
    }
}
