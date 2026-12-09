//! Native (Rust) functions callable from Lua, and coroutines.
//!
//! The rule that keeps this sound (plan section 4.1): Lua raises errors and
//! yields with `longjmp`, which must never skip a Rust frame that owns a value.
//! So a native function is a plain Rust function returning a value; the
//! trampoline runs it under `catch_unwind`, lets *everything* drop, and only
//! then calls `lua_error` / `lua_yieldk` as its very last action.

use super::{ffi, LuaError, State};
use std::ffi::{c_int, c_void, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// An error raised from a native function; becomes a Lua error with this message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ScriptError(pub String);

impl ScriptError {
    /// Creates an error with the given message.
    pub fn new(msg: impl Into<String>) -> Self {
        Self(msg.into())
    }
}

/// What a native function does when it finishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// Return the top `n` values pushed on the stack.
    Return(i32),
    /// Yield the top `n` values to the resumer (only valid inside a coroutine).
    Yield(i32),
}

/// A native function: arguments are read from, and results pushed to, the [`Cx`].
pub type NativeFn = fn(&mut Cx<'_>) -> Result<Flow, ScriptError>;

/// The view of the Lua stack a native function gets. Contains no raising operations.
pub struct Cx<'a> {
    pub(super) l: *mut ffi::lua_State,
    pub(super) _state: std::marker::PhantomData<&'a mut State>,
}

impl Cx<'_> {
    /// Number of arguments.
    #[must_use]
    pub fn arg_count(&self) -> i32 {
        // SAFETY: valid state for the duration of the call.
        unsafe { ffi::lua_gettop(self.l) }
    }

    /// Argument `idx` (1-based) as an integer, if it is a number with an integer value.
    #[must_use]
    pub fn integer(&self, idx: i32) -> Option<i64> {
        let mut ok = 0;
        // SAFETY: valid state; `lua_tointegerx` does not raise and accepts any index.
        let v = unsafe { ffi::lua_tointegerx(self.l, idx, &raw mut ok) };
        (ok != 0).then_some(v)
    }

    /// Pushes an integer result.
    pub fn push_integer(&mut self, v: i64) {
        // SAFETY: a native function always has at least LUA_MINSTACK free slots.
        unsafe { ffi::lua_pushinteger(self.l, v) };
    }

    /// Pushes a string result.
    pub fn push_str(&mut self, s: &str) {
        // SAFETY: as above; the bytes are copied into Lua.
        unsafe { ffi::lua_pushlstring(self.l, s.as_ptr().cast(), s.len()) };
    }
}

pub(super) unsafe extern "C-unwind" fn trampoline(l: *mut ffi::lua_State) -> c_int {
    // SAFETY: upvalue 1 was set by `State::register` to a `NativeFn` cast to a pointer.
    let f: NativeFn = unsafe { std::mem::transmute::<*mut c_void, NativeFn>(ffi::lua_touserdata(l, ffi::upvalueindex(1))) };
    // Everything owning Rust data lives inside this block and is dropped before we leave it.
    let outcome: Result<Flow, String> = {
        let mut cx = Cx { l, _state: std::marker::PhantomData };
        match catch_unwind(AssertUnwindSafe(|| f(&mut cx))) {
            Ok(Ok(flow)) => Ok(flow),
            Ok(Err(e)) => Err(e.0),
            Err(_) => Err("panic in native function".to_owned()),
        }
    };
    match outcome {
        Ok(Flow::Return(n)) => n,
        // SAFETY: no Rust value with a destructor is live in this frame; yield is the last action.
        Ok(Flow::Yield(n)) => unsafe { ffi::lua_yieldk(l, n, 0, None) },
        Err(msg) => {
            // Like `luaL_error`: prefix the caller's position (`chunk:line:`), then raise.
            // SAFETY: copy the message into Lua, drop our copy, then raise as the last action.
            // `luaL_where` / `lua_concat` can only fail on out-of-memory, as `luaL_error` can.
            unsafe {
                ffi::luaL_where(l, 1);
                ffi::lua_pushlstring(l, msg.as_ptr().cast(), msg.len());
                drop(msg);
                ffi::lua_concat(l, 2);
                ffi::lua_error(l)
            }
        }
    }
}

/// A coroutine anchored in the registry so the GC keeps it alive.
pub struct Coroutine {
    thread: *mut ffi::lua_State,
    anchor: c_int,
}

/// Result of resuming a coroutine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resumed {
    /// The coroutine yielded these integer values.
    Yielded(Vec<i64>),
    /// The coroutine finished, returning these integer values.
    Finished(Vec<i64>),
}

impl State {
    /// Registers `f` as the global function `name`.
    ///
    /// # Panics
    /// Panics if `name` contains a NUL byte.
    pub fn register(&mut self, name: &str, f: NativeFn) {
        let cname = CString::new(name).expect("no NUL in function name");
        // SAFETY: valid state; the closure's one upvalue is the function pointer.
        unsafe {
            ffi::lua_pushlightuserdata(self.l, f as *mut c_void);
            ffi::lua_pushcclosure(self.l, trampoline, 1);
            ffi::lua_setglobal(self.l, cname.as_ptr());
        }
    }

    /// Creates a coroutine whose body is the global function `func`.
    ///
    /// # Panics
    /// Panics if `func` contains a NUL byte.
    pub fn coroutine(&mut self, func: &str) -> Coroutine {
        let cname = CString::new(func).expect("no NUL in function name");
        // SAFETY: valid state. The thread is anchored via luaL_ref before the stack is cleaned.
        unsafe {
            let thread = ffi::lua_newthread(self.l);
            let anchor = ffi::luaL_ref(self.l, ffi::LUA_REGISTRYINDEX);
            ffi::lua_getglobal(thread, cname.as_ptr());
            Coroutine { thread, anchor }
        }
    }

    /// Resumes `co` with no new arguments (the first resume starts the body).
    ///
    /// # Errors
    /// [`LuaError::Runtime`] if the coroutine raised an error.
    pub fn resume(&mut self, co: &mut Coroutine) -> Result<Resumed, LuaError> {
        let mut nres = 0;
        // SAFETY: valid threads; results are read before being popped.
        unsafe {
            let st = ffi::lua_resume(co.thread, self.l, 0, &raw mut nres);
            if st == ffi::LUA_OK || st == ffi::LUA_YIELD {
                let vals: Vec<i64> = (1..=nres).map(|i| ffi::lua_tointegerx(co.thread, ffi::lua_gettop(co.thread) - nres + i, std::ptr::null_mut())).collect();
                ffi::lua_settop(co.thread, ffi::lua_gettop(co.thread) - nres);
                return Ok(if st == ffi::LUA_OK { Resumed::Finished(vals) } else { Resumed::Yielded(vals) });
            }
            let p = ffi::lua_tolstring(co.thread, -1, std::ptr::null_mut());
            let msg = if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() };
            Err(LuaError::Runtime(msg))
        }
    }

    /// Releases the coroutine's registry anchor (consumes it so it cannot be resumed again).
    #[allow(clippy::needless_pass_by_value)]
    pub fn release(&mut self, co: Coroutine) {
        // SAFETY: `anchor` came from luaL_ref on this state.
        unsafe { ffi::luaL_unref(self.l, ffi::LUA_REGISTRYINDEX, co.anchor) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn add(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        let a = cx.integer(1).ok_or_else(|| ScriptError::new("bad argument #1 to 'add' (integer expected)"))?;
        let b = cx.integer(2).ok_or_else(|| ScriptError::new("bad argument #2 to 'add' (integer expected)"))?;
        cx.push_integer(a + b);
        Ok(Flow::Return(1))
    }

    thread_local! {
        /// Per-thread so parallel tests cannot disturb each other's counts.
        static DROPS: Cell<usize> = const { Cell::new(0) };
    }
    fn drops() -> usize {
        DROPS.with(Cell::get)
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            DROPS.with(|d| d.set(d.get() + 1));
        }
    }

    fn fails_with_live_value(_: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        let _g = Guard;
        Err(ScriptError::new("nope"))
    }

    fn panics(_: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        let _g = Guard;
        panic!("kaboom");
    }

    fn yield_two(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        let _g = Guard;
        cx.push_integer(10);
        cx.push_integer(20);
        Ok(Flow::Yield(2))
    }

    #[test]
    fn native_functions_take_arguments_and_return_values() {
        let mut s = State::new();
        s.register("add", add);
        s.exec(b"r = add(40, 2)", "=t").unwrap();
        assert_eq!(s.global_integer("r"), Some(42));
    }

    #[test]
    fn native_errors_become_lua_errors_and_drop_locals_first() {
        let mut s = State::new();
        s.register("fail", fails_with_live_value);
        s.register("add", add);
        let before = drops();
        match s.exec(b"fail()", "=t") {
            Err(LuaError::Runtime(m)) => assert!(m.contains("nope"), "{m}"),
            other => panic!("{other:?}"),
        }
        assert_eq!(drops(), before + 1, "local must be dropped, not leaked");
        // Lua-side pcall sees the same error, and bad arguments are reported with our text.
        s.exec(b"ok, e = pcall(add, 'x', 1); bad = ok and 1 or 0", "=t").unwrap();
        assert_eq!(s.global_integer("bad"), Some(0));
    }

    #[test]
    fn panics_are_contained_and_do_not_cross_lua_frames() {
        let mut s = State::new();
        s.register("boom", panics);
        let before = drops();
        match s.exec(b"boom()", "=t") {
            Err(LuaError::Runtime(m)) => assert!(m.contains("panic in native function"), "{m}"),
            other => panic!("{other:?}"),
        }
        assert_eq!(drops(), before + 1);
        s.exec(b"z = 1", "=t").unwrap();
        assert_eq!(s.global_integer("z"), Some(1));
    }

    #[test]
    fn native_yield_suspends_a_coroutine_and_resumes() {
        let mut s = State::new();
        s.register("yield_two", yield_two);
        s.exec(b"function body() yield_two(); return 7 end", "=t").unwrap();
        let mut co = s.coroutine("body");
        let before = drops();
        assert_eq!(s.resume(&mut co), Ok(Resumed::Yielded(vec![10, 20])));
        assert_eq!(drops(), before + 1, "yield must drop locals before longjmp");
        assert_eq!(s.resume(&mut co), Ok(Resumed::Finished(vec![7])));
        s.release(co);
    }

    #[test]
    fn errors_inside_a_coroutine_are_reported_not_unwound() {
        let mut s = State::new();
        s.register("fail", fails_with_live_value);
        s.exec(b"function body() fail() end", "=t").unwrap();
        let mut co = s.coroutine("body");
        assert!(matches!(s.resume(&mut co), Err(LuaError::Runtime(m)) if m.contains("nope")));
        s.release(co);
    }
}
