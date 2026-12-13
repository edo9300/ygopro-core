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
    l.cast::<u8>().sub(std::mem::size_of::<*mut c_void>()).cast()
}

pub type lua_CFunction = unsafe extern "C-unwind" fn(*mut lua_State) -> c_int;

pub type lua_KFunction = unsafe extern "C-unwind" fn(*mut lua_State, c_int, isize) -> c_int;

extern "C-unwind" {
    pub fn luaL_newstate() -> *mut lua_State;
    pub fn luaL_requiref(l: *mut lua_State, modname: *const c_char, openf: lua_CFunction, glb: c_int);
    pub fn luaopen_base(l: *mut lua_State) -> c_int;
    pub fn luaopen_string(l: *mut lua_State) -> c_int;
    pub fn luaopen_table(l: *mut lua_State) -> c_int;
    pub fn luaopen_math(l: *mut lua_State) -> c_int;
    pub fn luaopen_io(l: *mut lua_State) -> c_int;
    pub fn lua_close(l: *mut lua_State);
    pub fn luaL_loadbufferx(l: *mut lua_State, buf: *const c_char, sz: usize, name: *const c_char, mode: *const c_char) -> c_int;
    pub fn lua_pcallk(l: *mut lua_State, nargs: c_int, nresults: c_int, msgh: c_int, ctx: isize, k: Option<lua_KFunction>) -> c_int;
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
    pub fn lua_rawlen(l: *mut lua_State, idx: c_int) -> u64;
    pub fn lua_createtable(l: *mut lua_State, narr: c_int, nrec: c_int);
    pub fn lua_setfield(l: *mut lua_State, idx: c_int, k: *const c_char);
    pub fn lua_pushvalue(l: *mut lua_State, idx: c_int);
    pub fn lua_pushnil(l: *mut lua_State);
    pub fn lua_pushboolean(l: *mut lua_State, b: c_int);
    pub fn lua_rawgeti(l: *mut lua_State, idx: c_int, n: i64) -> c_int;
    pub fn lua_rotate(l: *mut lua_State, idx: c_int, n: c_int);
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
    pub fn lua_yieldk(l: *mut lua_State, nresults: c_int, ctx: isize, k: Option<lua_KFunction>) -> c_int;
    pub fn lua_newthread(l: *mut lua_State) -> *mut lua_State;
    pub fn lua_resume(l: *mut lua_State, from: *mut lua_State, nargs: c_int, nres: *mut c_int) -> c_int;
    pub fn luaL_ref(l: *mut lua_State, t: c_int) -> c_int;
    pub fn luaL_unref(l: *mut lua_State, t: c_int, r: c_int);
}
