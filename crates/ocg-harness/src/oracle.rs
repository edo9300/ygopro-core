//! Safe wrapper over `oracle/build/libocgcore.so` (the C++ core's C API).

use libloading::{Library, Symbol};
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

/// Card data the oracle's reader returns for every code (placeholder: a
/// vanilla 1000/1000 normal monster) until a real card database is wired in.
extern "C" fn card_reader(_: *mut c_void, code: u32, out: *mut RawCardData) {
    // SAFETY: the core passes a valid, writable struct.
    unsafe {
        *out = RawCardData { code, typ: 0x11, level: 4, attribute: 1, race: 1, attack: 1000, defense: 1000, ..Default::default() };
    }
}
extern "C" fn card_reader_done(_: *mut c_void, _: *mut RawCardData) {}
extern "C" fn script_reader(_: *mut c_void, _: *mut c_void, _: *const c_char) -> c_int {
    0
}
extern "C" fn log_handler(payload: *mut c_void, msg: *const c_char, _ty: c_int) {
    // SAFETY: payload is the `Vec<String>` owned by the `Oracle`; msg is NUL-terminated.
    unsafe {
        let logs = &mut *(payload.cast::<Vec<String>>());
        logs.push(CStr::from_ptr(msg).to_string_lossy().into_owned());
    }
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
            let f: Symbol<unsafe extern "C" fn(*mut c_int, *mut c_int)> = self.0.get(b"OCG_GetVersion").unwrap();
            let (mut a, mut b) = (0, 0);
            f(&mut a, &mut b);
            (a, b)
        }
    }

    /// Creates a duel; returns the creation status code and the duel if any.
    #[must_use]
    pub fn create_duel(&self, seed: [u64; 4], flags: u64) -> (i32, Option<Duel<'_>>) {
        let mut logs = Box::new(Vec::<String>::new());
        let p = RawPlayer { starting_lp: 8000, starting_draw_count: 5, draw_count_per_turn: 1 };
        let opts = RawOptions {
            seed, flags, team1: p, team2: p,
            card_reader, payload1: std::ptr::null_mut(),
            script_reader, payload2: std::ptr::null_mut(),
            log_handler, payload3: std::ptr::addr_of_mut!(*logs).cast(),
            card_reader_done, payload4: std::ptr::null_mut(),
            enable_unsafe_libraries: 0,
        };
        let mut duel: *mut c_void = std::ptr::null_mut();
        // SAFETY: signatures match ocgapi.h; `opts` outlives the call.
        let status = unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut *mut c_void, *const RawOptions) -> c_int> = self.0.get(b"OCG_CreateDuel").unwrap();
            f(&mut duel, &opts)
        };
        if duel.is_null() { return (status, None); }
        (status, Some(Duel { lib: self, ptr: duel, logs }))
    }
}

/// A live oracle duel.
pub struct Duel<'a> {
    lib: &'a OracleLib,
    ptr: *mut c_void,
    /// Log lines the core emitted (boxed so its address is stable for the callback).
    pub logs: Box<Vec<String>>,
}

impl Duel<'_> {
    /// Runs `OCG_DuelProcess`.
    pub fn process(&mut self) -> Status {
        // SAFETY: valid duel pointer.
        let r = unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut c_void) -> c_int> = self.lib.0.get(b"OCG_DuelProcess").unwrap();
            f(self.ptr)
        };
        match r { 0 => Status::End, 1 => Status::Awaiting, _ => Status::Continue }
    }

    /// Drains the pending message buffer.
    pub fn messages(&mut self) -> Vec<u8> {
        // SAFETY: the core returns a pointer valid until the next call.
        unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut c_void, *mut u32) -> *mut u8> = self.lib.0.get(b"OCG_DuelGetMessage").unwrap();
            let mut len = 0u32;
            let p = f(self.ptr, &mut len);
            if p.is_null() || len == 0 { Vec::new() } else { std::slice::from_raw_parts(p, len as usize).to_vec() }
        }
    }
}

impl Drop for Duel<'_> {
    fn drop(&mut self) {
        // SAFETY: valid duel pointer, destroyed exactly once.
        unsafe {
            let f: Symbol<unsafe extern "C" fn(*mut c_void)> = self.lib.0.get(b"OCG_DestroyDuel").unwrap();
            f(self.ptr);
        }
    }
}
