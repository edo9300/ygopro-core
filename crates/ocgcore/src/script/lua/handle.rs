//! A copyable reference to a Lua state for calls the core makes. Unlike `&mut State`, it can be
//! used while a native function is running (the core calling back into Lua from inside a
//! script call), because it only holds pointers and always calls on the thread that is running.
//!
//! Soundness: the reference is only valid while the `State` it came from lives, and the duel
//! owns that state for its whole life. Every operation is a protected call or a balanced stack
//! operation on the current thread, so nesting inside a native is the standard Lua re-entry.

use super::objects::{push_object_raw, StateData};
use super::{context::Lent, ffi, ObjHandle, Param, State};
use std::any::TypeId;

/// See the module docs. Obtained from [`State::handle`].
#[derive(Debug, Clone, Copy)]
pub struct LuaRef {
    data: *const StateData,
}

const LUA_MULTRET: i32 = -1;

impl State {
    /// A reference for core-initiated calls. See [`LuaRef`].
    #[must_use]
    pub fn handle(&self) -> LuaRef {
        LuaRef { data: &raw const *self.data }
    }
}

impl LuaRef {
    fn data(&self) -> &StateData {
        // SAFETY: the boxed `StateData` lives as long as the state this was taken from.
        unsafe { &*self.data }
    }

    fn l(&self) -> *mut ffi::lua_State {
        self.data().current.get().expect("the state has a running thread").as_ptr()
    }

    /// Whether a context is lent right now (so natives can reach the duel already).
    #[must_use]
    pub fn is_lent(&self) -> bool {
        self.data().context.get().is_some()
    }

    /// Lends `ctx` to natives for the duration of `f`; the previous context is restored after.
    pub fn lend<T: 'static, R>(&self, ctx: &mut T, f: impl FnOnce() -> R) -> R {
        struct Restore<'a>(&'a std::cell::Cell<Option<Lent>>, Option<Lent>);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.set(self.1);
            }
        }
        let cell = &self.data().context;
        let guard = Restore(cell, cell.get());
        cell.set(Some(Lent::new(std::ptr::from_mut(ctx).cast(), TypeId::of::<T>())));
        let r = f();
        drop(guard);
        r
    }

    fn enter(&self) {
        let depth = &self.data().no_action;
        depth.set(depth.get() + 1);
    }

    fn leave(&self) {
        let depth = &self.data().no_action;
        depth.set(depth.get() - 1);
    }

    /// Pushes the call's function and arguments. Returns false (stack restored, logged) if the
    /// function is missing.
    ///
    /// # Safety
    /// `l` must be this reference's current thread with `params.len() + 4` free slots.
    unsafe fn push_call(&self, l: *mut ffi::lua_State, function: i32, params: &[Param<'_>], log: &mut dyn FnMut(&str)) -> bool {
        let top = ffi::lua_gettop(l);
        ffi::lua_rawgeti(l, ffi::LUA_REGISTRYINDEX, i64::from(function));
        if ffi::lua_type(l, -1) != ffi::LUA_TFUNCTION {
            ffi::lua_settop(l, top);
            log("\"CallFunction\": attempt to call an error function");
            return false;
        }
        let weak = self.data().weak_table;
        for p in params {
            match *p {
                Param::Int(v) => ffi::lua_pushinteger(l, v),
                Param::Bool(b) => ffi::lua_pushboolean(l, i32::from(b)),
                Param::Object(h) => push_object_raw(l, weak, h),
            }
        }
        true
    }

    fn room(&self, l: *mut ffi::lua_State, params: &[Param<'_>], log: &mut dyn FnMut(&str)) -> bool {
        // SAFETY: valid thread; `lua_checkstack` reports failure instead of raising.
        let ok = unsafe { ffi::lua_checkstack(l, i32::try_from(params.len()).unwrap_or(i32::MAX).saturating_add(4)) } != 0;
        if !ok {
            log("stack overflow");
        }
        ok
    }

    /// Calls the registry function `function`; every result becomes an integer (booleans 0/1,
    /// floats rounded, anything else 0). Upstream: `get_function_value(.., std::vector&)`.
    pub fn call_value_function(&self, function: i32, params: &[Param<'_>], log: &mut dyn FnMut(&str)) -> Option<Vec<i64>> {
        if function == 0 {
            log("\"CallFunction\": attempt to call a null function.");
            return None;
        }
        let l = self.l();
        if !self.room(l, params, log) {
            return None;
        }
        // SAFETY: `l` is the running thread with room; the stack returns to its entry height.
        unsafe {
            let top = ffi::lua_gettop(l);
            if !self.push_call(l, function, params, log) {
                return None;
            }
            self.enter();
            let ok = ffi::lua_pcallk(l, i32::try_from(params.len()).unwrap_or(0), LUA_MULTRET, 0, 0, None) == ffi::LUA_OK;
            self.leave();
            if !ok {
                log(&top_string(l));
                ffi::lua_settop(l, top);
                return None;
            }
            let mut out = Vec::new();
            for idx in top + 1..=ffi::lua_gettop(l) {
                out.push(match ffi::lua_type(l, idx) {
                    ffi::LUA_TBOOLEAN => i64::from(ffi::lua_toboolean(l, idx) != 0),
                    ffi::LUA_TNUMBER if ffi::lua_isinteger(l, idx) != 0 => ffi::lua_tointegerx(l, idx, std::ptr::null_mut()),
                    #[allow(clippy::cast_possible_truncation)]
                    ffi::LUA_TNUMBER => ffi::lua_tonumberx(l, idx, std::ptr::null_mut()).round() as i64,
                    _ => 0,
                });
            }
            ffi::lua_settop(l, top);
            Some(out)
        }
    }

    /// Calls the registry function and returns the truthiness of its first result; errors are
    /// logged and count as false. Upstream: `interpreter::check_condition(function, n)`.
    pub fn call_condition(&self, function: i32, params: &[Param<'_>], log: &mut dyn FnMut(&str)) -> bool {
        if function == 0 {
            return true;
        }
        let l = self.l();
        if !self.room(l, params, log) {
            return false;
        }
        // SAFETY: as in `call_value_function`.
        unsafe {
            let top = ffi::lua_gettop(l);
            if !self.push_call(l, function, params, log) {
                return false;
            }
            self.enter();
            let ok = ffi::lua_pcallk(l, i32::try_from(params.len()).unwrap_or(0), 1, 0, 0, None) == ffi::LUA_OK;
            self.leave();
            let result = if ok {
                ffi::lua_toboolean(l, -1) != 0
            } else {
                log(&top_string(l));
                false
            };
            ffi::lua_settop(l, top);
            result
        }
    }

    /// Pushes nothing; reads the error string on top of the stack (helper for logging).
    #[must_use]
    pub fn card_object_is_nil(&self, h: &ObjHandle) -> bool {
        h.strong == 0 && h.weak == 0
    }
}

/// The string on top of the stack (an error message), or empty.
unsafe fn top_string(l: *mut ffi::lua_State) -> String {
    let mut len = 0usize;
    let p = ffi::lua_tolstring(l, -1, &raw mut len);
    if p.is_null() {
        return String::new();
    }
    String::from_utf8_lossy(std::slice::from_raw_parts(p.cast::<u8>(), len)).into_owned()
}
