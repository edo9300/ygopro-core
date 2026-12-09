//! Raw declarations for the handful of Lua 5.4 functions in use.
#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int};

pub enum lua_State {}

pub const LUA_OK: c_int = 0;
pub const LUA_ERRSYNTAX: c_int = 3;
pub const LUA_ERRMEM: c_int = 4;

pub type lua_KFunction = unsafe extern "C-unwind" fn(*mut lua_State, c_int, isize) -> c_int;

extern "C-unwind" {
    pub fn luaL_newstate() -> *mut lua_State;
    pub fn luaL_openlibs(l: *mut lua_State);
    pub fn lua_close(l: *mut lua_State);
    pub fn luaL_loadbufferx(l: *mut lua_State, buf: *const c_char, sz: usize, name: *const c_char, mode: *const c_char) -> c_int;
    pub fn lua_pcallk(l: *mut lua_State, nargs: c_int, nresults: c_int, msgh: c_int, ctx: isize, k: Option<lua_KFunction>) -> c_int;
    pub fn lua_tolstring(l: *mut lua_State, idx: c_int, len: *mut usize) -> *const c_char;
    pub fn lua_tointegerx(l: *mut lua_State, idx: c_int, isnum: *mut c_int) -> i64;
    pub fn lua_getglobal(l: *mut lua_State, name: *const c_char) -> c_int;
    pub fn lua_settop(l: *mut lua_State, idx: c_int);
}
