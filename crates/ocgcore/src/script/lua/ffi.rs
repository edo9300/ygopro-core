//! Raw declarations for the handful of Lua 5.4 functions in use.
#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void};

pub enum lua_State {}

pub const LUA_OK: c_int = 0;
pub const LUA_ERRSYNTAX: c_int = 3;
pub const LUA_ERRMEM: c_int = 4;
pub const LUA_YIELD: c_int = 1;
pub const LUA_REGISTRYINDEX: c_int = -1_001_000;

/// Pseudo-index of upvalue `i` (`lua_upvalueindex`).
pub const fn upvalueindex(i: c_int) -> c_int {
    LUA_REGISTRYINDEX - i
}

pub const LUA_TNONE: c_int = -1;
pub const LUA_TNIL: c_int = 0;
pub const LUA_TBOOLEAN: c_int = 1;
pub const LUA_TNUMBER: c_int = 3;
pub const LUA_TSTRING: c_int = 4;
pub const LUA_TTABLE: c_int = 5;
pub const LUA_TFUNCTION: c_int = 6;
pub const LUA_TUSERDATA: c_int = 7;
pub const LUA_TLIGHTUSERDATA: c_int = 2;

pub const LUA_GCCOLLECT: c_int = 2;
pub const LUA_GCSTEP: c_int = 5;

/// `lua_getextraspace`: the per-thread scratch area just below the state.
///
/// # Safety
/// `l` must be a valid Lua state created by this Lua build (extra space is `sizeof(void*)`).
pub unsafe fn extraspace(l: *mut lua_State) -> *mut *mut c_void {
    l.cast::<u8>()
        .sub(std::mem::size_of::<*mut c_void>())
        .cast()
}

pub type lua_CFunction = unsafe extern "C-unwind" fn(*mut lua_State) -> c_int;

/// `lua_Writer`: receives the pieces of a dumped chunk.
pub type LuaWriter =
    unsafe extern "C-unwind" fn(*mut lua_State, *const c_void, usize, *mut c_void) -> c_int;

pub type lua_KFunction = unsafe extern "C-unwind" fn(*mut lua_State, c_int, isize) -> c_int;

extern "C-unwind" {
    fn lua_newstate(f: super::alloc::LuaAlloc, ud: *mut c_void) -> *mut lua_State;
    fn lua_atpanic(l: *mut lua_State, f: lua_CFunction) -> lua_CFunction;
    pub fn lua_absindex(l: *mut lua_State, idx: c_int) -> c_int;
    pub fn lua_rawseti(l: *mut lua_State, idx: c_int, n: i64);
    pub fn luaL_requiref(
        l: *mut lua_State,
        modname: *const c_char,
        openf: lua_CFunction,
        glb: c_int,
    );
    pub fn luaopen_base(l: *mut lua_State) -> c_int;
    pub fn luaopen_string(l: *mut lua_State) -> c_int;
    pub fn luaopen_table(l: *mut lua_State) -> c_int;
    pub fn luaopen_math(l: *mut lua_State) -> c_int;
    pub fn luaopen_io(l: *mut lua_State) -> c_int;
    #[link_name = "lua_close"]
    fn raw_lua_close(l: *mut lua_State);
    #[link_name = "luaL_loadbufferx"]
    fn raw_luaL_loadbufferx(
        l: *mut lua_State,
        buf: *const c_char,
        sz: usize,
        name: *const c_char,
        mode: *const c_char,
    ) -> c_int;
    pub fn lua_dump(l: *mut lua_State, writer: LuaWriter, data: *mut c_void, strip: c_int)
        -> c_int;
    #[link_name = "lua_pcallk"]
    fn raw_lua_pcallk(
        l: *mut lua_State,
        nargs: c_int,
        nresults: c_int,
        msgh: c_int,
        ctx: isize,
        k: Option<lua_KFunction>,
    ) -> c_int;
    pub fn lua_tolstring(l: *mut lua_State, idx: c_int, len: *mut usize) -> *const c_char;
    pub fn lua_tointegerx(l: *mut lua_State, idx: c_int, isnum: *mut c_int) -> i64;
    pub fn lua_getglobal(l: *mut lua_State, name: *const c_char) -> c_int;
    pub fn lua_settop(l: *mut lua_State, idx: c_int);
    pub fn lua_type(l: *mut lua_State, idx: c_int) -> c_int;
    pub fn lua_isinteger(l: *mut lua_State, idx: c_int) -> c_int;
    pub fn lua_tonumberx(l: *mut lua_State, idx: c_int, isnum: *mut c_int) -> f64;
    pub fn lua_toboolean(l: *mut lua_State, idx: c_int) -> c_int;
    pub fn luaL_traceback(l: *mut lua_State, l1: *mut lua_State, msg: *const c_char, level: c_int);
    pub fn luaL_where(l: *mut lua_State, lvl: c_int);
    pub fn lua_concat(l: *mut lua_State, n: c_int);
    pub fn lua_newuserdatauv(l: *mut lua_State, sz: usize, nuvalue: c_int) -> *mut c_void;
    pub fn lua_setmetatable(l: *mut lua_State, idx: c_int) -> c_int;
    pub fn lua_getmetatable(l: *mut lua_State, idx: c_int) -> c_int;
    pub fn lua_rawlen(l: *mut lua_State, idx: c_int) -> u64;
    pub fn lua_createtable(l: *mut lua_State, narr: c_int, nrec: c_int);
    pub fn lua_setfield(l: *mut lua_State, idx: c_int, k: *const c_char);
    pub fn lua_pushvalue(l: *mut lua_State, idx: c_int);
    pub fn lua_pushnil(l: *mut lua_State);
    pub fn lua_pushboolean(l: *mut lua_State, b: c_int);
    pub fn lua_rawgeti(l: *mut lua_State, idx: c_int, n: i64) -> c_int;
    pub fn lua_rotate(l: *mut lua_State, idx: c_int, n: c_int);
    pub fn lua_copy(l: *mut lua_State, fromidx: c_int, toidx: c_int);
    pub fn lua_gc(l: *mut lua_State, what: c_int, ...) -> c_int;
    pub fn lua_getfield(l: *mut lua_State, idx: c_int, k: *const c_char) -> c_int;
    pub fn lua_next(l: *mut lua_State, idx: c_int) -> c_int;
    pub fn lua_rawget(l: *mut lua_State, idx: c_int) -> c_int;
    pub fn lua_rawset(l: *mut lua_State, idx: c_int);
    pub fn lua_checkstack(l: *mut lua_State, n: c_int) -> c_int;
    pub fn lua_gettop(l: *mut lua_State) -> c_int;
    pub fn lua_setglobal(l: *mut lua_State, name: *const c_char);
    pub fn lua_pushcclosure(l: *mut lua_State, f: lua_CFunction, n: c_int);
    pub fn lua_pushinteger(l: *mut lua_State, v: i64);
    pub fn lua_pushlstring(l: *mut lua_State, s: *const c_char, len: usize) -> *const c_char;
    pub fn lua_pushlightuserdata(l: *mut lua_State, p: *mut c_void);
    pub fn lua_touserdata(l: *mut lua_State, idx: c_int) -> *mut c_void;
    pub fn lua_error(l: *mut lua_State) -> c_int;
    pub fn lua_isyieldable(l: *mut lua_State) -> c_int;
    pub fn lua_topointer(l: *mut lua_State, idx: c_int) -> *const c_void;
    pub fn lua_typename(l: *mut lua_State, tp: c_int) -> *const c_char;
    pub fn lua_yieldk(
        l: *mut lua_State,
        nresults: c_int,
        ctx: isize,
        k: Option<lua_KFunction>,
    ) -> c_int;
    pub fn lua_newthread(l: *mut lua_State) -> *mut lua_State;
    #[link_name = "lua_resume"]
    fn raw_lua_resume(
        l: *mut lua_State,
        from: *mut lua_State,
        nargs: c_int,
        nres: *mut c_int,
    ) -> c_int;
    pub fn luaL_ref(l: *mut lua_State, t: c_int) -> c_int;
    pub fn luaL_unref(l: *mut lua_State, t: c_int, r: c_int);
}

/// `lua_setmetatable(l, objindex)` for the value on top of the stack, which must be a table or nil: anything else is
/// replaced by nil first.
///
/// This Lua build has `api_check` compiled out, so `lua_setmetatable` would read a number, string or function as a
/// table pointer. A script can reach that by overwriting a global the core reads a metatable from (`Card = 5`).
///
/// # Safety
/// `l` must be a valid state with the metatable candidate on top of the stack and `objindex` a valid index of the
/// object (counted before the candidate is popped).
pub unsafe fn set_metatable_checked(l: *mut lua_State, objindex: c_int) {
    if lua_type(l, -1) != LUA_TTABLE && lua_type(l, -1) != LUA_TNIL {
        lua_settop(l, -2);
        lua_pushnil(l);
    }
    lua_setmetatable(l, objindex);
}

/// Index of the globals table in the registry (`LUA_RIDX_GLOBALS`).
const LUA_RIDX_GLOBALS: i64 = 2;

unsafe fn absolute(l: *mut lua_State, idx: c_int) -> c_int {
    if idx < 0 && idx > LUA_REGISTRYINDEX {
        lua_gettop(l) + idx + 1
    } else {
        idx
    }
}

unsafe extern "C-unwind" fn getfield_c(l: *mut lua_State) -> c_int {
    lua_getfield(l, 1, lua_touserdata(l, 2).cast());
    1
}

unsafe extern "C-unwind" fn setfield_c(l: *mut lua_State) -> c_int {
    lua_pushvalue(l, 3);
    lua_setfield(l, 1, lua_touserdata(l, 2).cast());
    0
}

/// `lua_getfield` that cannot raise: pushes the field and returns its type, or pushes nil (returning `LUA_TNIL`) when an
/// `__index` metamethod raised. Plain `lua_getfield` outside a protected call would abort the process on such an error,
/// and inside a native it would `longjmp` over Rust frames.
///
/// # Safety
/// `l` must be a valid state with room for 4 more slots and `idx` a valid index; `name` a NUL-terminated string.
pub unsafe fn getfield_p(l: *mut lua_State, idx: c_int, name: *const c_char) -> c_int {
    let idx = absolute(l, idx);
    if lua_type(l, idx) == LUA_TTABLE {
        if lua_getmetatable(l, idx) == 0 {
            return lua_getfield(l, idx, name); // a table without a metatable: no metamethod, cannot raise
        }
        lua_settop(l, -2);
    }
    // anything else may raise ("attempt to index a nil value", a metamethod)
    lua_pushcclosure(l, getfield_c, 0);
    lua_pushvalue(l, idx);
    lua_pushlightuserdata(l, name.cast_mut().cast());
    if lua_pcallk(l, 2, 1, 0, 0, None) == LUA_OK {
        lua_type(l, -1)
    } else {
        lua_settop(l, -2);
        lua_pushnil(l);
        LUA_TNIL
    }
}

/// `lua_getglobal` that cannot raise (see [`getfield_p`]); a failing `__index` on the globals gives nil.
///
/// # Safety
/// As [`getfield_p`].
pub unsafe fn getglobal_p(l: *mut lua_State, name: *const c_char) -> c_int {
    lua_rawgeti(l, LUA_REGISTRYINDEX, LUA_RIDX_GLOBALS);
    let t = getfield_p(l, -1, name);
    lua_rotate(l, -2, 1);
    lua_settop(l, -2);
    t
}

/// `lua_setfield` that cannot raise: pops the value; a raising `__newindex` metamethod is swallowed. Returns whether the
/// assignment completed.
///
/// # Safety
/// `l` must be a valid state with the value on top and room for 4 more slots, `idx` a valid index, `name` NUL-terminated.
pub unsafe fn setfield_p(l: *mut lua_State, idx: c_int, name: *const c_char) -> bool {
    let idx = absolute(l, idx);
    if lua_type(l, idx) == LUA_TTABLE {
        if lua_getmetatable(l, idx) == 0 {
            lua_setfield(l, idx, name);
            return true;
        }
        lua_settop(l, -2);
    }
    lua_pushcclosure(l, setfield_c, 0);
    lua_pushvalue(l, idx);
    lua_pushlightuserdata(l, name.cast_mut().cast());
    lua_rotate(l, -4, 3); // [f, obj, name, value]
    if lua_pcallk(l, 3, 0, 0, 0, None) == LUA_OK {
        true
    } else {
        lua_settop(l, -2);
        false
    }
}

/// `lua_setglobal` that cannot raise (see [`setfield_p`]).
///
/// # Safety
/// As [`setfield_p`].
pub unsafe fn setglobal_p(l: *mut lua_State, name: *const c_char) -> bool {
    lua_rawgeti(l, LUA_REGISTRYINDEX, LUA_RIDX_GLOBALS);
    lua_rotate(l, -2, 1); // [globals, value]
    let done = setfield_p(l, -2, name);
    lua_settop(l, -2); // the globals table
    done
}

// ---- Protected-call wrappers (see `alloc`): inside these Lua can recover from an allocation failure ----

/// Upstream's `panic` (`lauxlib.c`): the message of an error raised outside any protected call, then a return to Lua, which
/// aborts.
unsafe extern "C-unwind" fn panic(l: *mut lua_State) -> c_int {
    // SAFETY: called by Lua with the error object on top of the stack.
    let msg = unsafe {
        let p = lua_tolstring(l, -1, std::ptr::null_mut());
        if p.is_null() {
            "error object is not a string".into()
        } else {
            std::ffi::CStr::from_ptr(p).to_string_lossy()
        }
    };
    eprintln!("PANIC: unprotected error in call to Lua API ({msg})");
    0
}

/// `luaL_newstate` done with our allocator from the first block: every block the state ever holds comes from
/// [`super::alloc::alloc`] over `ud` (the heap must be one: a block made by the C library's `realloc` cannot be resized or
/// freed by mimalloc), and all of them are counted. The panic function is upstream's; upstream also installs a warning
/// handler that starts switched off, which here is no handler (`warn("@on")` prints nothing to stderr).
///
/// # Safety
/// `ud` must stay valid until the state is closed.
pub unsafe fn new_state(ud: *mut c_void) -> *mut lua_State {
    let l = lua_newstate(super::alloc::alloc, ud);
    if !l.is_null() {
        lua_atpanic(l, panic);
    }
    l
}

/// `lua_close`: finalizers run in protected calls.
///
/// # Safety
/// `l` must be a valid state, closed once.
pub unsafe fn lua_close(l: *mut lua_State) {
    let _p = super::alloc::Protected::enter();
    raw_lua_close(l);
}

#[allow(non_snake_case)]
/// `luaL_loadbufferx`: the parser runs protected (an allocation failure is `LUA_ERRMEM`).
///
/// # Safety
/// As the C function.
pub unsafe fn luaL_loadbufferx(
    l: *mut lua_State,
    buf: *const c_char,
    sz: usize,
    name: *const c_char,
    mode: *const c_char,
) -> c_int {
    let _p = super::alloc::Protected::enter();
    raw_luaL_loadbufferx(l, buf, sz, name, mode)
}

/// `lua_pcallk`.
///
/// # Safety
/// As the C function.
pub unsafe fn lua_pcallk(
    l: *mut lua_State,
    nargs: c_int,
    nresults: c_int,
    msgh: c_int,
    ctx: isize,
    k: Option<lua_KFunction>,
) -> c_int {
    let _p = super::alloc::Protected::enter();
    raw_lua_pcallk(l, nargs, nresults, msgh, ctx, k)
}

/// `lua_resume`: runs protected.
///
/// # Safety
/// As the C function.
pub unsafe fn lua_resume(
    l: *mut lua_State,
    from: *mut lua_State,
    nargs: c_int,
    nres: *mut c_int,
) -> c_int {
    let _p = super::alloc::Protected::enter();
    raw_lua_resume(l, from, nargs, nres)
}
