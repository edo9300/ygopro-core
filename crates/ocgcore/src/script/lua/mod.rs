//! Safe wrapper over the Lua C API. The only module in the crate allowed to use `unsafe`.
//!
//! Only non-raising operations are exposed: every call that can raise a Lua
//! error runs under `lua_pcall`, so no `longjmp` ever crosses a Rust frame.
#![allow(unsafe_code)]

mod ffi;
mod context;
mod call;
mod handle;
mod convert;
mod loader;
mod native;
mod objects;
mod typed;

pub use convert::FromLuaInt;
pub use objects::{LoadStatus, ObjHandle, ObjKind, ObjRef};
pub use typed::{FromLua, IntoLua, Variadic};
pub use call::Param;
pub use handle::{CoroutineStep, LuaRef};
pub use context::{AttackInfo, CardDataPatch, ChainInfo, DuelHandle, SendTo, Stat};
pub(crate) use context::DuelAccess;
pub use native::{Cx, Flow, NativeFn, ScriptError};

use std::ffi::{c_int, CStr, CString};

/// An error reported by Lua.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LuaError {
    /// The chunk failed to compile.
    #[error("syntax error: {0}")]
    Syntax(String),
    /// The chunk raised an error while running.
    #[error("runtime error: {0}")]
    Runtime(String),
    /// Lua could not allocate memory.
    #[error("out of memory")]
    Memory,
}

/// An owned Lua state, closed on drop.
pub struct State {
    pub(super) l: *mut ffi::lua_State,
    /// Boxed so its address is stable; a pointer is stored in the Lua extra space.
    pub(super) data: Box<objects::StateData>,
}

// SAFETY: a Lua state has no thread affinity as long as it is used from one thread at a time,
// which `&mut self` on every method guarantees.
unsafe impl Send for State {}

impl State {
    /// Creates a sandboxed state: only `base`, `string`, `table` and `math` are opened, and
    /// `collectgarbage`, `dofile` and `loadfile` are removed. Upstream: the `interpreter`
    /// constructor with `enableUnsafeLibraries == 0`.
    ///
    /// # Panics
    /// Panics if Lua cannot allocate the state.
    #[must_use]
    pub fn new() -> Self {
        Self::with_options(false)
    }

    /// Like [`State::new`]; with `unsafe_libraries` the `io` library is also opened and
    /// `dofile` / `loadfile` are kept. Upstream: `OCG_DuelOptions::enableUnsafeLibraries`.
    ///
    /// # Panics
    /// Panics if Lua cannot allocate the state.
    #[must_use]
    pub fn with_options(unsafe_libraries: bool) -> Self {
        // SAFETY: luaL_newstate has no preconditions; the result is checked.
        let l = unsafe { ffi::luaL_newstate() };
        assert!(!l.is_null(), "lua: out of memory creating state");
        let open = |name: &CStr, f: ffi::lua_CFunction| {
            // SAFETY: `l` is a valid state; library openers only allocate. The module table
            // left by `luaL_requiref` is popped.
            unsafe {
                ffi::luaL_requiref(l, name.as_ptr(), f, 1);
                ffi::lua_settop(l, -2);
            }
        };
        open(c"_G", ffi::luaopen_base);
        open(c"string", ffi::luaopen_string);
        open(c"table", ffi::luaopen_table);
        open(c"math", ffi::luaopen_math);
        if unsafe_libraries {
            open(c"io", ffi::luaopen_io);
        }
        let nil_out = |name: &CStr| {
            // SAFETY: valid state; pushes nil and pops it into the global.
            unsafe {
                ffi::lua_pushnil(l);
                ffi::lua_setglobal(l, name.as_ptr());
            }
        };
        nil_out(c"collectgarbage");
        if !unsafe_libraries {
            nil_out(c"dofile");
            nil_out(c"loadfile");
        }
        let mut state = Self { l, data: Box::default() };
        // SAFETY: the extra space is pointer-sized and owned by us; the box outlives the state
        // (fields drop after `Drop::drop`, which closes Lua first).
        unsafe { *ffi::extraspace(l).cast::<*const objects::StateData>() = &raw const *state.data };
        state.data.weak_table = state.create_weak_table();
        state.data.current.set(std::ptr::NonNull::new(l));
        state
    }

    fn pop_error(&mut self, status: c_int) -> LuaError {
        // SAFETY: after a failed load/pcall the error value is on top of the stack.
        let msg = unsafe {
            let p = ffi::lua_tolstring(self.l, -1, std::ptr::null_mut());
            let s = if p.is_null() { String::from("<non-string error>") } else { CStr::from_ptr(p).to_string_lossy().into_owned() };
            ffi::lua_settop(self.l, -2);
            s
        };
        match status {
            ffi::LUA_ERRSYNTAX => LuaError::Syntax(msg),
            ffi::LUA_ERRMEM => LuaError::Memory,
            _ => LuaError::Runtime(msg),
        }
    }

    /// Compiles and runs `source` under the given chunk name; leaves the stack unchanged.
    ///
    /// # Errors
    /// Returns [`LuaError`] on a syntax or runtime error.
    pub fn exec(&mut self, source: &[u8], name: &str) -> Result<(), LuaError> {
        let cname = CString::new(name).unwrap_or_default();
        // SAFETY: valid state; buffer and name outlive the calls; errors are caught by the
        // protected call, and a load error leaves the message on the stack for `pop_error`.
        unsafe {
            let st = ffi::luaL_loadbufferx(self.l, source.as_ptr().cast(), source.len(), cname.as_ptr(), std::ptr::null());
            if st != ffi::LUA_OK {
                return Err(self.pop_error(st));
            }
            let st = ffi::lua_pcallk(self.l, 0, 0, 0, 0, None);
            if st != ffi::LUA_OK {
                return Err(self.pop_error(st));
            }
        }
        Ok(())
    }

    /// Reads a global as an integer, if it is one (or a number with an exact integer value).
    #[must_use]
    pub fn global_integer(&mut self, name: &str) -> Option<i64> {
        let cname = CString::new(name).ok()?;
        // SAFETY: valid state; the pushed value is popped before returning.
        unsafe {
            ffi::lua_getglobal(self.l, cname.as_ptr());
            let mut ok = 0;
            let v = ffi::lua_tointegerx(self.l, -1, &raw mut ok);
            ffi::lua_settop(self.l, -2);
            (ok != 0).then_some(v)
        }
    }
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for State {
    fn drop(&mut self) {
        // SAFETY: `l` is valid and closed exactly once.
        unsafe { ffi::lua_close(self.l) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]
    fn runs_chunks_and_reads_globals() {
        let mut s = State::new();
        s.exec(b"x = 1 + 2", "=test").unwrap();
        assert_eq!(s.global_integer("x"), Some(3));
        assert_eq!(s.global_integer("missing"), None);
    }

    #[test]
    #[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]
    fn reports_syntax_and_runtime_errors_without_unwinding() {
        let mut s = State::new();
        assert!(matches!(s.exec(b"x =", "=t"), Err(LuaError::Syntax(_))));
        match s.exec(b"error('boom')", "=t") {
            Err(LuaError::Runtime(m)) => assert!(m.contains("boom"), "{m}"),
            other => panic!("{other:?}"),
        }
        // The state is still usable afterwards.
        s.exec(b"y = 5", "=t").unwrap();
        assert_eq!(s.global_integer("y"), Some(5));
    }

    #[test]
    #[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]
    fn is_lua_5_4() {
        let mut s = State::new();
        s.exec(b"v = (_VERSION == 'Lua 5.4') and 1 or 0", "=t").unwrap();
        assert_eq!(s.global_integer("v"), Some(1));
    }
}
