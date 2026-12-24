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
#[derive(Debug, Clone)]
pub struct LuaRef {
    data: std::rc::Rc<StateData>,
}

const LUA_MULTRET: i32 = -1;

impl State {
    /// A reference for core-initiated calls. See [`LuaRef`].
    #[must_use]
    pub fn handle(&self) -> LuaRef {
        LuaRef {
            data: self.data.clone(),
        }
    }
}

impl LuaRef {
    fn data(&self) -> &StateData {
        &self.data
    }

    /// The running thread. A reference that outlived its state finds none (the owner clears it when it closes the
    /// state), so using it panics instead of touching freed memory.
    fn l(&self) -> *mut ffi::lua_State {
        self.data()
            .current
            .get()
            .expect("the Lua state this reference belongs to is closed or has no running thread")
            .as_ptr()
    }

    /// A non-owning [`State`] over the running thread: lets the core use the loader and object registration from inside a
    /// native function, when the duel's own `State` is moved out (`Duel::run_script`). It never closes the Lua state.
    ///
    /// Crate-private because the view's thread pointer is only valid while the owner is alive (suspended inside a native):
    /// it must not be kept.
    #[must_use]
    pub(crate) fn state_view(&self) -> State {
        State {
            l: self.l(),
            data: self.data.clone(),
            owner: false,
            alloc: None,
        }
    }

    /// Releases a registry reference to a function. Upstream: `interpreter::release_function_handle`.
    pub fn release_function(&self, function: i32) {
        // SAFETY: valid state; `luaL_unref` ignores `LUA_NOREF` and does not raise.
        unsafe { ffi::luaL_unref(self.l(), ffi::LUA_REGISTRYINDEX, function) };
    }

    /// The script object stored under a registry reference (`None` when it holds something else).
    /// Upstream: `interpreter::get_ref_object`.
    #[must_use]
    pub fn ref_object(&self, reference: i32) -> Option<super::ObjRef> {
        if reference == 0 {
            return None;
        }
        let l = self.l();
        // SAFETY: valid thread; one slot is checked, the push is popped again before returning.
        unsafe {
            let _balanced = super::balance::Balanced::new(l, "LuaRef::ref_object");
            if ffi::lua_checkstack(l, 2) == 0 {
                return None;
            }
            ffi::lua_rawgeti(l, ffi::LUA_REGISTRYINDEX, i64::from(reference));
            let r = super::objects::object_at(l, -1);
            ffi::lua_settop(l, -2);
            r
        }
    }

    /// A new registry reference to the same value; 0 stays 0. Upstream: `interpreter::clone_lua_ref`.
    pub fn clone_ref(&self, reference: i32) -> i32 {
        if reference == 0 {
            return 0;
        }
        let l = self.l();
        // SAFETY: valid thread; one slot is checked and `luaL_ref` pops the pushed value.
        unsafe {
            let _balanced = super::balance::Balanced::new(l, "LuaRef::clone_ref");
            if ffi::lua_checkstack(l, 2) == 0 {
                return 0;
            }
            ffi::lua_rawgeti(l, ffi::LUA_REGISTRYINDEX, i64::from(reference));
            ffi::luaL_ref(l, ffi::LUA_REGISTRYINDEX)
        }
    }

    /// Takes the ids of groups Lua's GC has collected since the last call. Drain at safe points.
    #[must_use]
    pub fn take_collected_groups(&self) -> Vec<u32> {
        std::mem::take(&mut *self.data().collected_groups.borrow_mut())
    }

    /// Upstream: `interpreter::call_depth` (open coroutines).
    #[must_use]
    pub fn call_depth(&self) -> u32 {
        self.data().call_depth.get()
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
        cell.set(Some(Lent::new(
            std::ptr::from_mut(ctx).cast(),
            TypeId::of::<T>(),
        )));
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

    /// Pushes the message handler, then the call's function and arguments (`interpreter::push_param`). Returns false (stack restored, logged) if the
    /// function is missing.
    ///
    /// # Safety
    /// `l` must be this reference's current thread with `params.len() + 4` free slots.
    unsafe fn push_call(
        &self,
        l: *mut ffi::lua_State,
        function: i32,
        params: &[Param<'_>],
        log: &mut dyn FnMut(&str),
    ) -> bool {
        let top = ffi::lua_gettop(l);
        push_traceback_handler(l);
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

    fn room(
        &self,
        l: *mut ffi::lua_State,
        params: &[Param<'_>],
        log: &mut dyn FnMut(&str),
    ) -> bool {
        // SAFETY: valid thread; `lua_checkstack` reports failure instead of raising.
        let ok = unsafe {
            ffi::lua_checkstack(
                l,
                i32::try_from(params.len())
                    .unwrap_or(i32::MAX)
                    .saturating_add(4),
            )
        } != 0;
        if !ok {
            log("stack overflow");
        }
        ok
    }

    /// Calls the registry function `function`; every result becomes an integer (booleans 0/1,
    /// floats rounded, anything else 0). Upstream: `interpreter::get_function_value` (the vector overload) over
    /// `interpreter::call_function`; every failure message goes to `log` like `interpreter::ret_fail` (the Lua
    /// stack trace it prints first is not reproduced).
    pub fn call_value_function(
        &self,
        function: i32,
        params: &[Param<'_>],
        log: &mut dyn FnMut(&str),
    ) -> Option<Vec<i64>> {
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
            let _balanced = super::balance::Balanced::new(l, "LuaRef::call_value_function");
            let top = ffi::lua_gettop(l);
            if !self.push_call(l, function, params, log) {
                return None;
            }
            self.enter();
            let nargs = i32::try_from(params.len()).unwrap_or(0);
            let ok = ffi::lua_pcallk(l, nargs, LUA_MULTRET, top + 1, 0, None) == ffi::LUA_OK;
            self.leave();
            if !ok {
                for t in data_traces(l) {
                    log(&t);
                }
                log(&top_string(l));
                ffi::lua_settop(l, top);
                return None;
            }
            let mut out = Vec::new();
            for idx in top + 2..=ffi::lua_gettop(l) {
                out.push(match ffi::lua_type(l, idx) {
                    ffi::LUA_TBOOLEAN => i64::from(ffi::lua_toboolean(l, idx) != 0),
                    ffi::LUA_TNUMBER if ffi::lua_isinteger(l, idx) != 0 => {
                        ffi::lua_tointegerx(l, idx, std::ptr::null_mut())
                    }
                    #[allow(clippy::cast_possible_truncation)]
                    ffi::LUA_TNUMBER => {
                        ffi::lua_tonumberx(l, idx, std::ptr::null_mut()).round() as i64
                    }
                    _ => 0,
                });
            }
            ffi::lua_settop(l, top);
            Some(out)
        }
    }

    /// Calls `c<code>.<name>(params)` when the class `c<code>` is already loaded (`None` when it
    /// is not); a missing function is logged and counts as a failed call.
    /// Upstream: `interpreter::call_code_function`.
    pub fn call_code_function(
        &self,
        code: u32,
        name: &str,
        params: &[Param<'_>],
        log: &mut dyn FnMut(&str),
    ) -> Option<bool> {
        let l = self.l();
        let class = std::ffi::CString::new(format!("c{code}")).ok()?;
        let field = std::ffi::CString::new(name).ok()?;
        // SAFETY: valid running thread; the stack returns to its entry height on every path, and
        // `luaL_ref` pops the function it references.
        let function = unsafe {
            let _balanced = super::balance::Balanced::new(l, "LuaRef::call_code_function");
            if ffi::lua_checkstack(l, 8) == 0 {
                return None;
            }
            ffi::getglobal_p(l, class.as_ptr());
            if ffi::lua_type(l, -1) != ffi::LUA_TTABLE {
                ffi::lua_settop(l, ffi::lua_gettop(l) - 1);
                return None;
            }
            ffi::getfield_p(l, -1, field.as_ptr());
            if ffi::lua_type(l, -1) != ffi::LUA_TFUNCTION {
                ffi::lua_settop(l, ffi::lua_gettop(l) - 2);
                if let Some(trace) = traceback(l) {
                    log(&trace);
                }
                log("\"CallCodeFunction\": attempt to call an error function");
                return Some(false);
            }
            ffi::lua_rotate(l, -2, 1);
            ffi::lua_settop(l, ffi::lua_gettop(l) - 1);
            ffi::luaL_ref(l, ffi::LUA_REGISTRYINDEX)
        };
        let ok = self.call_value_function(function, params, log).is_some();
        self.release_function(function);
        Some(ok)
    }

    /// Calls the registry function and returns the truthiness of its first result; errors are
    /// logged and count as false. Upstream: `interpreter::check_condition(function, n)`.
    pub fn call_condition(
        &self,
        function: i32,
        params: &[Param<'_>],
        log: &mut dyn FnMut(&str),
    ) -> bool {
        if function == 0 {
            return true;
        }
        let l = self.l();
        if !self.room(l, params, log) {
            return false;
        }
        // SAFETY: as in `call_value_function`.
        unsafe {
            let _balanced = super::balance::Balanced::new(l, "LuaRef::call_condition");
            let top = ffi::lua_gettop(l);
            if !self.push_call(l, function, params, log) {
                return false;
            }
            self.enter();
            let nargs = i32::try_from(params.len()).unwrap_or(0);
            let ok = ffi::lua_pcallk(l, nargs, 1, top + 1, 0, None) == ffi::LUA_OK;
            self.leave();
            let result = if ok {
                ffi::lua_toboolean(l, -1) != 0
            } else {
                for t in data_traces(l) {
                    log(&t);
                }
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

/// How a coroutine step ended. Upstream: `COROUTINE_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoroutineStep {
    /// The function yielded: the processor must come back (`COROUTINE_YIELD`).
    Yield,
    /// The function returned (`COROUTINE_FINISH`) with this value (a boolean as 0/1, else its
    /// integer value, 0 when it returned nothing).
    Finish(i64),
    /// An error was logged (`COROUTINE_ERROR`).
    Error,
}

impl LuaRef {
    /// Runs the registry function `function` as a coroutine, or resumes it when it yielded
    /// earlier: the first call (`step == 0` or no coroutine yet) starts it with `params`, later
    /// calls resume it. Errors (and a recursive start at `step == 0`) are logged.
    ///
    /// Upstream: `interpreter::call_coroutine`.
    pub fn call_coroutine(
        &self,
        function: i32,
        params: &[Param<'_>],
        step: u16,
        log: &mut dyn FnMut(&str),
    ) -> CoroutineStep {
        let data = self.data();
        let l = self.l();
        let existing = data.coroutines.borrow().get(&function).copied();
        // SAFETY: `l` is the running thread; the new thread is anchored in the registry before the
        // stack is touched again; every error path unwinds what it pushed.
        unsafe {
            let (thread, anchor) = match existing {
                None => {
                    if function == 0 {
                        log("\"CallCoroutine\": attempt to call a null function");
                        return CoroutineStep::Error;
                    }
                    let pooled = data.thread_pool.borrow_mut().pop();
                    let (thread, anchor) = match pooled {
                        Some((t, a)) => (t.as_ptr(), a),
                        None => {
                            let thread = ffi::lua_newthread(l);
                            (thread, ffi::luaL_ref(l, ffi::LUA_REGISTRYINDEX))
                        }
                    };
                    ffi::lua_rawgeti(thread, ffi::LUA_REGISTRYINDEX, i64::from(function));
                    if ffi::lua_type(thread, -1) != ffi::LUA_TFUNCTION {
                        ffi::luaL_unref(l, ffi::LUA_REGISTRYINDEX, anchor);
                        log("\"CallCoroutine\": attempt to call an error function");
                        return CoroutineStep::Error;
                    }
                    data.call_depth.set(data.call_depth.get() + 1);
                    let thread =
                        std::ptr::NonNull::new(thread).expect("lua_newthread returns a thread");
                    data.coroutines
                        .borrow_mut()
                        .insert(function, (thread, anchor));
                    (thread, anchor)
                }
                Some((thread, anchor)) => {
                    if step == 0 {
                        data.coroutines.borrow_mut().remove(&function);
                        ffi::luaL_unref(l, ffi::LUA_REGISTRYINDEX, anchor);
                        data.call_depth.set(data.call_depth.get().saturating_sub(1));
                        log("recursive event trigger detected.");
                        return CoroutineStep::Error;
                    }
                    (thread, anchor)
                }
            };
            let t = thread.as_ptr();
            let weak = data.weak_table;
            let fresh = existing.is_none();
            let nargs = if fresh {
                ffi::lua_checkstack(
                    t,
                    i32::try_from(params.len())
                        .unwrap_or(i32::MAX)
                        .saturating_add(4),
                );
                for p in params {
                    match *p {
                        Param::Int(v) => ffi::lua_pushinteger(t, v),
                        Param::Bool(b) => ffi::lua_pushboolean(t, i32::from(b)),
                        Param::Object(h) => push_object_raw(t, weak, h),
                    }
                }
                i32::try_from(params.len()).unwrap_or(0)
            } else {
                0
            };
            let previous = data.current.replace(Some(thread));
            let mut nres = 0;
            let status = ffi::lua_resume(t, l, nargs, &raw mut nres);
            data.current.set(previous);
            if status == ffi::LUA_YIELD {
                return CoroutineStep::Yield;
            }
            let step = if status == ffi::LUA_OK {
                let value = if nres == 0 {
                    0
                } else if ffi::lua_type(t, -1) == ffi::LUA_TBOOLEAN {
                    i64::from(ffi::lua_toboolean(t, -1) != 0)
                } else {
                    ffi::lua_tointegerx(t, -1, std::ptr::null_mut())
                };
                CoroutineStep::Finish(value)
            } else {
                if let Some(trace) = traceback(t) {
                    log(&trace);
                }
                log(&top_string(t));
                CoroutineStep::Error
            };
            data.coroutines.borrow_mut().remove(&function);
            data.call_depth.set(data.call_depth.get().saturating_sub(1));
            // A thread that returned normally is a clean `LUA_OK` thread once its stack is
            // emptied: keep it for the next call. Errored threads are released as before.
            let mut pool = data.thread_pool.borrow_mut();
            if matches!(step, CoroutineStep::Finish(_)) && pool.len() < 32 {
                ffi::lua_settop(t, 0);
                pool.push((thread, anchor));
            } else {
                ffi::luaL_unref(l, ffi::LUA_REGISTRYINDEX, anchor);
            }
            step
        }
    }
}

/// The string on top of the stack (an error message), or empty.
///
/// # Safety
/// `l` must be a valid Lua thread of a state created by this module, with at least one value on its stack.
pub(super) unsafe fn top_string(l: *mut ffi::lua_State) -> String {
    let mut len = 0usize;
    let p = ffi::lua_tolstring(l, -1, &raw mut len);
    if p.is_null() {
        return String::new();
    }
    String::from_utf8_lossy(std::slice::from_raw_parts(p.cast::<u8>(), len)).into_owned()
}

/// The shared state data of any thread of the state.
///
/// # Safety
/// `l` must be a valid Lua thread of a state created by this module (its extra space points at the live `StateData`), and the result must not outlive the state.
unsafe fn state_data<'a>(l: *mut ffi::lua_State) -> &'a super::objects::StateData {
    &**ffi::extraspace(l).cast::<*const super::objects::StateData>()
}

/// Takes the tracebacks the message handler recorded during the last failed call.
///
/// # Safety
/// `l` must be a valid Lua thread of a state created by this module.
unsafe fn data_traces(l: *mut ffi::lua_State) -> Vec<String> {
    state_data(l).traces.take()
}

/// The traceback of `l` from level 1, unless the stack is empty. Upstream:
/// `interpreter::print_stacktrace` (which logs it as a debug message).
///
/// # Safety
/// `l` must be a valid Lua thread of a state created by this module.
pub(super) unsafe fn traceback(l: *mut ffi::lua_State) -> Option<String> {
    ffi::lua_checkstack(l, 10);
    ffi::luaL_traceback(l, l, std::ptr::null(), 1);
    let text = (ffi::lua_rawlen(l, -1) > "stack traceback:".len() as u64).then(|| top_string(l));
    ffi::lua_settop(l, -2);
    text
}

/// The message handler `pcall_traced` installs.
///
/// # Safety
/// Only Lua may call this, as a message handler with the error object on the stack of `l`.
unsafe extern "C-unwind" fn traceback_handler(l: *mut ffi::lua_State) -> std::ffi::c_int {
    if let Some(trace) = traceback(l) {
        state_data(l).traces.borrow_mut().push(trace);
    }
    1
}

/// Pushes the message handler for a protected call. Pushing it below the function saves [`pcall_traced`]'s two rotations.
///
/// # Safety
/// `l` must be a valid Lua thread of a state created by this module with one free slot.
#[inline]
pub(super) unsafe fn push_traceback_handler(l: *mut ffi::lua_State) {
    ffi::lua_pushcclosure(l, traceback_handler, 0);
}

/// `lua_pcall` with upstream's message handler (`interpreter::call_lua`): the traceback of a
/// failing call is recorded in the state data, for the caller to log before the error itself.
/// Returns whether the call succeeded; the function and its arguments must be on the stack.
///
/// # Safety
/// `l` must be a valid Lua thread of a state created by this module and have the function and `nargs` arguments on top of its stack.
pub(super) unsafe fn pcall_traced(l: *mut ffi::lua_State, nargs: i32, nresults: i32) -> bool {
    ffi::lua_pushcclosure(l, traceback_handler, 0);
    ffi::lua_rotate(l, -(nargs + 2), 1);
    let handler = ffi::lua_gettop(l) - nargs - 1;
    let ok = ffi::lua_pcallk(l, nargs, nresults, handler, 0, None) == ffi::LUA_OK;
    ffi::lua_rotate(l, handler, -1);
    ffi::lua_settop(l, -2);
    ok
}
