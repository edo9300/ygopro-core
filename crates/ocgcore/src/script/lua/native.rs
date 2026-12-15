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

/// What a native function does when it finishes. Results are whatever it pushed with
/// the `Cx::push_*` methods, so the count can never disagree with the stack.
/// (No `PartialEq`: comparing function pointers is not meaningful.)
#[derive(Debug, Clone, Copy)]
pub enum Flow {
    /// Return every pushed value to the caller.
    Return,
    /// Yield every pushed value. When the coroutine is resumed, the function returns the
    /// resume arguments to its caller (`lua_yield` with no continuation).
    Yield,
    /// Yield every pushed value; on resume, run the continuation with the resume arguments on
    /// the stack. Upstream: the `yieldk(...)` macro in `scriptlib.h`.
    YieldThen(NativeFn),
}

/// A native function: arguments are read from, and results pushed to, the [`Cx`].
pub type NativeFn = fn(&mut Cx<'_>) -> Result<Flow, ScriptError>;

/// The view of the Lua stack a native function gets. Contains no raising operations.
pub struct Cx<'a> {
    pub(super) l: *mut ffi::lua_State,
    pub(super) _state: std::marker::PhantomData<&'a mut State>,
    /// Values pushed by the function so far; they become its results.
    pub(super) pushed: i32,
    /// Set when a push could not get stack space; turns into a Lua error on return.
    overflowed: bool,
}

impl Cx<'_> {
    /// Number of arguments.
    #[must_use]
    pub fn arg_count(&self) -> i32 {
        // SAFETY: valid state for the duration of the call.
        unsafe { ffi::lua_gettop(self.l) }
    }

    /// Upstream: `interpreter::print_stacktrace`: the current traceback (when it is not empty).
    #[must_use]
    pub fn traceback(&mut self) -> Option<String> {
        // SAFETY: valid state; `traceback` leaves the stack as it found it.
        unsafe { super::handle::traceback(self.l) }
    }

    /// The integers of the table at `from`, or of the arguments from `from` up. Upstream:
    /// `lua_iterate_table_or_stack` over integers. Call it before pushing results.
    #[must_use]
    pub fn integer_list(&mut self, from: i32) -> Vec<i64> {
        let mut out = Vec::new();
        // SAFETY: valid state; the table read pushes one value at a time and pops it again.
        unsafe {
            if ffi::lua_type(self.l, from) == ffi::LUA_TTABLE {
                for i in 1..=ffi::lua_rawlen(self.l, from) {
                    ffi::lua_rawgeti(self.l, from, i64::try_from(i).unwrap_or(i64::MAX));
                    out.push(ffi::lua_tointegerx(self.l, -1, std::ptr::null_mut()));
                    ffi::lua_settop(self.l, -2);
                }
            } else {
                for i in from..=ffi::lua_gettop(self.l) {
                    out.push(ffi::lua_tointegerx(self.l, i, std::ptr::null_mut()));
                }
            }
        }
        out
    }

    /// Argument `idx` (1-based) as an integer, if it is a number with an integer value.
    #[must_use]
    pub fn integer(&self, idx: i32) -> Option<i64> {
        let mut ok = 0;
        // SAFETY: valid state; `lua_tointegerx` does not raise and accepts any index.
        let v = unsafe { ffi::lua_tointegerx(self.l, idx, &raw mut ok) };
        (ok != 0).then_some(v)
    }

    /// Argument `idx` rendered like `tostring` for nil, booleans, numbers and strings. Other
    /// types give `None`: a `__tostring` metamethod could raise, and raising across the Rust
    /// frame is not allowed yet.
    #[must_use]
    pub fn display_string(&mut self, idx: i32) -> Option<String> {
        // SAFETY: valid state; `lua_tolstring` converts a number in place, so a copy is
        // converted; the copy is popped before returning; the string bytes are copied out.
        unsafe {
            match ffi::lua_type(self.l, idx) {
                ffi::LUA_TNIL | ffi::LUA_TNONE => Some("nil".to_owned()),
                ffi::LUA_TBOOLEAN => Some((ffi::lua_toboolean(self.l, idx) != 0).to_string()),
                ffi::LUA_TNUMBER | ffi::LUA_TSTRING => {
                    if ffi::lua_checkstack(self.l, 1) == 0 {
                        return None;
                    }
                    ffi::lua_pushvalue(self.l, idx);
                    let mut len = 0usize;
                    let p = ffi::lua_tolstring(self.l, -1, &raw mut len);
                    let out = (!p.is_null()).then(|| {
                        String::from_utf8_lossy(std::slice::from_raw_parts(p.cast::<u8>(), len))
                            .into_owned()
                    });
                    ffi::lua_settop(self.l, -2);
                    out
                }
                _ => None,
            }
        }
    }

    /// Calls `f` once per value: for every value of the table at `from` if that argument is a
    /// table, else for every argument from `from` to the last. The value is at index `-1` during
    /// the call. Upstream: `lua_iterate_table_or_stack`.
    ///
    /// # Errors
    /// The first error `f` returns.
    pub fn for_each_table_or_stack(
        &mut self,
        from: i32,
        f: impl FnMut(&mut Self) -> Result<(), ScriptError>,
    ) -> Result<(), ScriptError> {
        let max = self.arg_count();
        self.for_each_table_or_stack_to(from, max, f)
    }

    /// [`Self::for_each_table_or_stack`] over the stack arguments `from..=max` only
    /// (`lua_find_in_table_or_in_stack(L, from, max, ..)`).
    ///
    /// # Errors
    /// The first error `f` returns.
    pub fn for_each_table_or_stack_to(
        &mut self,
        from: i32,
        max: i32,
        mut f: impl FnMut(&mut Self) -> Result<(), ScriptError>,
    ) -> Result<(), ScriptError> {
        // SAFETY (all blocks): valid state; each step keeps the stack balanced. The keys are first copied (in `lua_next` order) into
        // a scratch table: `f` may run arbitrary code that stores into the traversed table, and `lua_next` raises "invalid key to
        // next" (a longjmp over this Rust frame) when its key was removed or the table rehashed. Each key's *current* value is then
        // read raw, and a key whose value became nil is skipped, which is what `lua_next` does with a field cleared during a
        // traversal; keys added by `f` are not visited (upstream leaves that undefined).
        if unsafe { ffi::lua_type(self.l, from) } == ffi::LUA_TTABLE {
            if unsafe { ffi::lua_checkstack(self.l, 5) } == 0 {
                return Err(ScriptError::new("stack overflow"));
            }
            let table = unsafe { ffi::lua_absindex(self.l, from) };
            let base = unsafe { ffi::lua_gettop(self.l) };
            unsafe { ffi::lua_createtable(self.l, 0, 0) };
            let mut count = 0i64;
            unsafe { ffi::lua_pushnil(self.l) };
            while unsafe { ffi::lua_next(self.l, table) } != 0 {
                unsafe {
                    ffi::lua_settop(self.l, -2);
                    ffi::lua_pushvalue(self.l, -1);
                    count += 1;
                    ffi::lua_rawseti(self.l, -3, count);
                }
            }
            for i in 1..=count {
                unsafe {
                    ffi::lua_rawgeti(self.l, base + 1, i);
                    ffi::lua_pushvalue(self.l, -1);
                    if ffi::lua_rawget(self.l, table) == ffi::LUA_TNIL {
                        ffi::lua_settop(self.l, base + 1);
                        continue;
                    }
                }
                f(self)?;
                unsafe { ffi::lua_settop(self.l, base + 1) };
            }
            unsafe { ffi::lua_settop(self.l, base) };
            return Ok(());
        }
        for idx in from..=max {
            if unsafe { ffi::lua_checkstack(self.l, 1) } == 0 {
                return Err(ScriptError::new("stack overflow"));
            }
            unsafe { ffi::lua_pushvalue(self.l, idx) };
            f(self)?;
            unsafe { ffi::lua_settop(self.l, -2) };
        }
        Ok(())
    }

    /// Whether argument `idx` is a string.
    #[must_use]
    pub fn is_string(&self, idx: i32) -> bool {
        // SAFETY: valid state; `lua_type` accepts any index.
        unsafe { ffi::lua_type(self.l, idx) == ffi::LUA_TSTRING }
    }

    /// Pushes the value of a global as a result and sets the global to nil.
    pub fn push_global_and_clear(&mut self, name: &str) {
        let cname = std::ffi::CString::new(name).unwrap_or_default();
        if !self.reserve_slots(6) {
            return;
        }
        // SAFETY: valid state; slots reserved for the protected accessors; exactly one value is left as the result.
        unsafe {
            ffi::getglobal_p(self.l, cname.as_ptr());
            ffi::lua_pushnil(self.l);
            ffi::setglobal_p(self.l, cname.as_ptr());
        }
        self.pushed += 1;
    }

    /// Whether argument `idx` is a table.
    #[must_use]
    pub fn is_table(&self, idx: i32) -> bool {
        // SAFETY: valid state; `lua_type` accepts any index.
        unsafe { ffi::lua_type(self.l, idx) == ffi::LUA_TTABLE }
    }

    /// Stores argument `idx` (any value) in the registry and returns its reference.
    pub fn value_ref(&mut self, idx: i32) -> Option<i32> {
        if !self.reserve_slots(1) {
            return None;
        }
        // SAFETY: valid state; a slot was reserved for the copy, which `luaL_ref` pops.
        Some(unsafe {
            ffi::lua_pushvalue(self.l, idx);
            ffi::luaL_ref(self.l, ffi::LUA_REGISTRYINDEX)
        })
    }

    /// Element `n` of the table at argument `idx` as an integer (raw access); `None` for nil or a
    /// non-number.
    pub fn table_integer(&mut self, idx: i32, n: i64) -> Option<i64> {
        if !self.reserve_slots(1) {
            return None;
        }
        // SAFETY: valid state; one slot reserved for the element, which is popped again.
        unsafe {
            ffi::lua_rawgeti(self.l, idx, n);
            let mut ok = 0;
            let v = ffi::lua_tointegerx(self.l, -1, &raw mut ok);
            ffi::lua_settop(self.l, -2);
            (ok != 0).then_some(v)
        }
    }

    /// A registry reference to a function that returns `value` (upstream's `SetValue` stores a 64-bit
    /// number this way). 0 when the stack cannot grow.
    pub fn constant_function_ref(&mut self, value: i64) -> i32 {
        if !self.reserve_slots(2) {
            return 0;
        }
        // SAFETY: valid state; two slots reserved; `luaL_ref` pops the closure.
        unsafe {
            ffi::lua_pushinteger(self.l, value);
            ffi::lua_pushcclosure(self.l, constant_closure, 1);
            ffi::luaL_ref(self.l, ffi::LUA_REGISTRYINDEX)
        }
    }

    /// A new registry reference to the same value; 0 stays 0. Upstream: `clone_lua_ref`.
    pub fn clone_ref(&mut self, reference: i32) -> i32 {
        if reference == 0 || !self.reserve_slots(1) {
            return 0;
        }
        // SAFETY: valid state; a slot was reserved, and `luaL_ref` pops the pushed value.
        unsafe {
            ffi::lua_rawgeti(self.l, ffi::LUA_REGISTRYINDEX, i64::from(reference));
            ffi::luaL_ref(self.l, ffi::LUA_REGISTRYINDEX)
        }
    }

    /// Pushes the value stored under a registry reference, or nil for reference 0.
    /// Upstream: `interpreter::pushobject(L, int32_t)`.
    pub fn push_ref(&mut self, reference: i32) {
        if reference == 0 || !self.reserve() {
            if reference == 0 {
                self.push_nil();
            }
            return;
        }
        // SAFETY: valid state; one slot reserved.
        unsafe { ffi::lua_rawgeti(self.l, ffi::LUA_REGISTRYINDEX, i64::from(reference)) };
    }

    /// Pushes the value stored under a registry reference as a result, or nil if it is not an
    /// object or a table (the reference may hold a value that was overwritten).
    pub fn push_ref_object_or_table(&mut self, reference: i32) {
        if !self.reserve() {
            return;
        }
        // SAFETY: valid state; one slot reserved; a pushed non-matching value is replaced by nil.
        unsafe {
            ffi::lua_rawgeti(self.l, ffi::LUA_REGISTRYINDEX, i64::from(reference));
            let t = ffi::lua_type(self.l, -1);
            if t != ffi::LUA_TTABLE && t != ffi::LUA_TUSERDATA && t != ffi::LUA_TLIGHTUSERDATA {
                ffi::lua_settop(self.l, -2);
                ffi::lua_pushnil(self.l);
            }
        }
    }

    /// Whether argument `idx` is a function.
    #[must_use]
    pub fn is_function(&self, idx: i32) -> bool {
        // SAFETY: valid state; `lua_type` accepts any index.
        unsafe { ffi::lua_type(self.l, idx) == ffi::LUA_TFUNCTION }
    }

    /// Stores argument `idx` in the registry and returns its reference, or `None` if it is not a
    /// function. Upstream: `interpreter::get_function_handle`.
    pub fn function_ref(&mut self, idx: i32) -> Option<i32> {
        if !self.is_function(idx) || !self.reserve_slots(1) {
            return None;
        }
        // SAFETY: valid state; a slot was reserved for the copy, which `luaL_ref` pops.
        Some(unsafe {
            ffi::lua_pushvalue(self.l, idx);
            ffi::luaL_ref(self.l, ffi::LUA_REGISTRYINDEX)
        })
    }

    /// Releases a reference made by [`Cx::function_ref`]. Upstream: `interpreter::release_function_handle`.
    pub fn release_ref(&mut self, handle: i32) {
        // SAFETY: valid state; `luaL_unref` ignores `LUA_NOREF` and does not raise.
        unsafe { ffi::luaL_unref(self.l, ffi::LUA_REGISTRYINDEX, handle) };
    }

    /// Runs a garbage collection (`full`) or one step. Upstream: `interpreter::collect`.
    pub fn collect(&mut self, full: bool) {
        // SAFETY: valid state.
        unsafe {
            ffi::lua_gc(
                self.l,
                if full {
                    ffi::LUA_GCCOLLECT
                } else {
                    ffi::LUA_GCSTEP
                },
                0 as c_int,
            )
        };
    }

    /// Whether the running thread can yield (`lua_isyieldable`: a coroutine, not the main chunk).
    #[must_use]
    pub fn is_yieldable(&self) -> bool {
        // SAFETY: valid state.
        unsafe { ffi::lua_isyieldable(self.l) != 0 }
    }

    /// The first branch of `Debug.CardToStringWrapper`: when `Debug.CardToString` is defined, calls it with argument 1
    /// and leaves its result as the one value to return (`true`); otherwise leaves the stack alone (`false`).
    ///
    /// # Errors
    /// The error of the call, as a script error.
    pub fn call_debug_card_to_string(&mut self) -> Result<bool, ScriptError> {
        if !self.reserve_slots(8) {
            return Ok(false);
        }
        // SAFETY: valid state; four slots were reserved; every path restores the stack, or leaves the result on top
        // of the entry height plus the `Debug` table, which the returned count excludes.
        unsafe {
            let top = ffi::lua_gettop(self.l);
            ffi::getglobal_p(self.l, c"Debug".as_ptr());
            if ffi::lua_type(self.l, -1) != ffi::LUA_TTABLE {
                ffi::lua_settop(self.l, top);
                return Ok(false);
            }
            ffi::lua_pushlstring(self.l, c"CardToString".as_ptr(), 12);
            ffi::lua_rawget(self.l, -2);
            if ffi::lua_type(self.l, -1) == ffi::LUA_TNIL {
                ffi::lua_settop(self.l, top);
                return Ok(false);
            }
            ffi::lua_pushvalue(self.l, 1);
            if super::handle::pcall_traced(self.l, 1, 1) {
                // [.., Debug, result] -> [.., result]
                ffi::lua_rotate(self.l, -2, 1);
                ffi::lua_settop(self.l, -2);
                self.pushed += 1;
                return Ok(true);
            }
            let mut len = 0usize;
            let p = ffi::lua_tolstring(self.l, -1, &raw mut len);
            let text = if p.is_null() {
                String::new()
            } else {
                String::from_utf8_lossy(std::slice::from_raw_parts(p.cast::<u8>(), len))
                    .into_owned()
            };
            ffi::lua_settop(self.l, top);
            Err(ScriptError::new(text))
        }
    }

    /// Pushes `"<typename>: <pointer>"` for argument `idx` (`lua_pushfstring(L, "%s: %p", luaL_typename, lua_topointer)`).
    pub fn push_type_and_pointer(&mut self, idx: i32) {
        // SAFETY: valid state; `lua_typename` returns a static string.
        let text = unsafe {
            let kind =
                std::ffi::CStr::from_ptr(ffi::lua_typename(self.l, ffi::lua_type(self.l, idx)))
                    .to_string_lossy()
                    .into_owned();
            let ptr = ffi::lua_topointer(self.l, idx);
            // glibc prints a null `%p` as "(nil)"
            if ptr.is_null() {
                format!("{kind}: (nil)")
            } else {
                format!("{kind}: {ptr:p}")
            }
        };
        self.push_str(&text);
    }

    /// Whether argument `idx` is a boolean.
    #[must_use]
    pub fn is_boolean(&self, idx: i32) -> bool {
        // SAFETY: valid state; `lua_type` accepts any index.
        unsafe { ffi::lua_type(self.l, idx) == ffi::LUA_TBOOLEAN }
    }

    /// Whether argument `idx` is nil (an absent argument is not nil).
    #[must_use]
    pub fn is_nil(&self, idx: i32) -> bool {
        // SAFETY: valid state; `lua_type` accepts any index.
        unsafe { ffi::lua_type(self.l, idx) == ffi::LUA_TNIL }
    }

    /// Reserves room for one more result; records an overflow instead of corrupting the stack.
    fn reserve(&mut self) -> bool {
        // SAFETY: valid state; `lua_checkstack` reports failure instead of raising.
        let ok = !self.overflowed && unsafe { ffi::lua_checkstack(self.l, 1) } != 0;
        if ok {
            self.pushed += 1;
        } else {
            self.overflowed = true;
        }
        ok
    }

    /// Reserves `n` stack slots for a push that nets one result; false on overflow.
    pub(super) fn reserve_slots(&mut self, n: i32) -> bool {
        // SAFETY: valid state; `lua_checkstack` reports failure instead of raising.
        let ok = !self.overflowed && unsafe { ffi::lua_checkstack(self.l, n) } != 0;
        if !ok {
            self.overflowed = true;
        }
        ok
    }

    /// Pushes an integer result.
    pub fn push_integer(&mut self, v: i64) {
        if self.reserve() {
            // SAFETY: stack space was reserved above.
            unsafe { ffi::lua_pushinteger(self.l, v) };
        }
    }

    /// Pushes a table mapping each integer key to its integer value as a result.
    pub fn push_integer_map(&mut self, pairs: &[(i64, i64)]) {
        if self.reserve_slots(4) {
            // SAFETY: four slots reserved; every `settable` pops its key and value, and the table is the one result.
            unsafe {
                ffi::lua_createtable(self.l, pairs.len() as i32, 0);
                for &(k, v) in pairs {
                    ffi::lua_pushinteger(self.l, k);
                    ffi::lua_pushinteger(self.l, v);
                    ffi::lua_rawset(self.l, -3);
                }
            }
            self.pushed += 1;
        }
    }

    /// Pushes a string result.
    pub fn push_str(&mut self, s: &str) {
        if self.reserve() {
            // SAFETY: stack space was reserved; the bytes are copied into Lua.
            unsafe { ffi::lua_pushlstring(self.l, s.as_ptr().cast(), s.len()) };
        }
    }

    /// Pushes a boolean result.
    pub fn push_boolean(&mut self, v: bool) {
        if self.reserve() {
            // SAFETY: stack space was reserved above.
            unsafe { ffi::lua_pushboolean(self.l, c_int::from(v)) };
        }
    }

    /// Pushes `nil` as a result.
    pub fn push_nil(&mut self) {
        if self.reserve() {
            // SAFETY: stack space was reserved above.
            unsafe { ffi::lua_pushnil(self.l) };
        }
    }
}

/// Runs a native function and finishes the call. Shared by the trampoline and by continuations.
///
/// # Safety
/// `l` must be the state of a running C function call.
unsafe fn run(l: *mut ffi::lua_State, f: NativeFn) -> c_int {
    // Everything owning Rust data lives inside this block and is dropped before we leave it.
    // SAFETY: `l` is the state of the running call.
    let entry = unsafe { ffi::lua_gettop(l) };
    let outcome: Result<(Flow, i32), String> = {
        let mut cx = Cx {
            l,
            _state: std::marker::PhantomData,
            pushed: 0,
            overflowed: false,
        };
        // core-initiated calls made while this native runs use this thread
        let previous = cx.data().current.replace(std::ptr::NonNull::new(l));
        // an allocation failure while this frame is live aborts instead of raising over it (see `alloc`)
        let in_native = super::alloc::InNative::enter();
        let outcome = match catch_unwind(AssertUnwindSafe(|| f(&mut cx))) {
            Ok(Ok(_)) if cx.overflowed => Err("stack overflow".to_owned()),
            // debug builds: a native's results are what it pushed, on top of its arguments
            #[cfg(debug_assertions)]
            Ok(Ok(_))
                if super::balance::native_violation(entry, cx.pushed, unsafe {
                    ffi::lua_gettop(l)
                })
                .is_some() =>
            {
                Err(super::balance::native_violation(entry, cx.pushed, unsafe {
                    ffi::lua_gettop(l)
                })
                .unwrap_or_default())
            }
            Ok(Ok(flow)) => Ok((flow, cx.pushed)),
            Ok(Err(e)) => Err(e.0),
            Err(_) => Err("panic in native function".to_owned()),
        };
        drop(in_native);
        cx.data().current.set(previous);
        outcome
    };
    match outcome {
        Ok((Flow::Return, n)) => n,
        // SAFETY (all arms below): no Rust value with a destructor is live in this frame, and
        // yielding / raising is the last action, as the module docs require.
        Ok((Flow::Yield, n)) => unsafe { ffi::lua_yieldk(l, n, 0, None) },
        Ok((Flow::YieldThen(k), n)) => unsafe {
            ffi::lua_yieldk(l, n, (k as usize).cast_signed(), Some(continuation))
        },
        Err(msg) => {
            // Like `luaL_error`: prefix the caller's position (`chunk:line:`), then raise.
            // `luaL_where` / `lua_concat` can only fail on out-of-memory, as `luaL_error` can.
            // The error discards whatever the function pushed. That also gives the message room: after a stack overflow
            // the stack is full, and pushing there would write past the allocation.
            unsafe {
                ffi::lua_settop(l, entry);
                ffi::lua_checkstack(l, 4);
                ffi::luaL_where(l, 1);
                ffi::lua_pushlstring(l, msg.as_ptr().cast(), msg.len());
                drop(msg);
                ffi::lua_concat(l, 2);
                ffi::lua_error(l)
            }
        }
    }
}

unsafe extern "C-unwind" fn continuation(
    l: *mut ffi::lua_State,
    _status: c_int,
    ctx: isize,
) -> c_int {
    // SAFETY: `ctx` was produced from a `NativeFn` by `run`.
    let f = unsafe { std::mem::transmute::<usize, NativeFn>(ctx.cast_unsigned()) };
    // SAFETY: Lua calls continuations as part of a running C function call.
    unsafe { run(l, f) }
}

unsafe extern "C-unwind" fn constant_closure(l: *mut ffi::lua_State) -> c_int {
    // SAFETY: upvalue 1 is the integer `constant_function_ref` stored.
    unsafe { ffi::lua_pushvalue(l, ffi::upvalueindex(1)) };
    1
}

pub(super) unsafe extern "C-unwind" fn trampoline(l: *mut ffi::lua_State) -> c_int {
    // SAFETY: upvalue 1 was set by `State::register` to a `NativeFn` cast to a pointer.
    let f: NativeFn = unsafe {
        std::mem::transmute::<*mut c_void, NativeFn>(ffi::lua_touserdata(l, ffi::upvalueindex(1)))
    };
    // SAFETY: Lua calls this as a C function.
    unsafe { run(l, f) }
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

    /// Registers every function of a library into the global table `table` (created when
    /// missing), like the C++ `scriptlib` registration arrays.
    ///
    /// # Panics
    /// Panics if a name contains a NUL byte.
    pub fn register_library(&mut self, table: &str, functions: &[(&str, NativeFn)]) {
        let ctable = CString::new(table).expect("no NUL in table name");
        // SAFETY: valid state; the table is on top of the stack while it is filled and popped
        // afterwards; each closure's one upvalue is the function pointer.
        unsafe {
            if ffi::lua_getglobal(self.l, ctable.as_ptr()) != ffi::LUA_TTABLE {
                ffi::lua_settop(self.l, -2);
                ffi::lua_createtable(self.l, 0, 0);
                ffi::lua_pushvalue(self.l, -1);
                ffi::lua_setglobal(self.l, ctable.as_ptr());
            }
            for (name, f) in functions {
                let cname = CString::new(*name).expect("no NUL in function name");
                ffi::lua_pushlightuserdata(self.l, *f as *mut c_void);
                ffi::lua_pushcclosure(self.l, trampoline, 1);
                ffi::lua_setfield(self.l, -2, cname.as_ptr());
            }
            ffi::lua_settop(self.l, -2);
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
        self.resume_with(co, &[])
    }

    /// Resumes `co`, passing integer `args` (the first resume passes them to the body; later
    /// ones become the results of the yield, or the stack the continuation sees).
    ///
    /// # Errors
    /// [`LuaError::Runtime`] if the coroutine raised an error.
    pub fn resume_with(&mut self, co: &mut Coroutine, args: &[i64]) -> Result<Resumed, LuaError> {
        let mut nres = 0;
        // SAFETY: valid threads; results are read before being popped.
        unsafe {
            for &a in args {
                ffi::lua_pushinteger(co.thread, a);
            }
            let st = ffi::lua_resume(
                co.thread,
                self.l,
                i32::try_from(args.len()).unwrap_or(0),
                &raw mut nres,
            );
            if st == ffi::LUA_OK || st == ffi::LUA_YIELD {
                let vals: Vec<i64> = (1..=nres)
                    .map(|i| {
                        ffi::lua_tointegerx(
                            co.thread,
                            ffi::lua_gettop(co.thread) - nres + i,
                            std::ptr::null_mut(),
                        )
                    })
                    .collect();
                ffi::lua_settop(co.thread, ffi::lua_gettop(co.thread) - nres);
                return Ok(if st == ffi::LUA_OK {
                    Resumed::Finished(vals)
                } else {
                    Resumed::Yielded(vals)
                });
            }
            let p = ffi::lua_tolstring(co.thread, -1, std::ptr::null_mut());
            let msg = if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            };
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
        let a = cx
            .integer(1)
            .ok_or_else(|| ScriptError::new("bad argument #1 to 'add' (integer expected)"))?;
        let b = cx
            .integer(2)
            .ok_or_else(|| ScriptError::new("bad argument #2 to 'add' (integer expected)"))?;
        cx.push_integer(a + b);
        Ok(Flow::Return)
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
        Ok(Flow::Yield)
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn native_functions_take_arguments_and_return_values() {
        let mut s = State::new();
        s.register("add", add);
        s.exec(b"r = add(40, 2)", "=t").unwrap();
        assert_eq!(s.global_integer("r"), Some(42));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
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
        s.exec(b"ok, e = pcall(add, 'x', 1); bad = ok and 1 or 0", "=t")
            .unwrap();
        assert_eq!(s.global_integer("bad"), Some(0));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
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
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn native_yield_suspends_a_coroutine_and_resumes() {
        let mut s = State::new();
        s.register("yield_two", yield_two);
        s.exec(b"function body() yield_two(); return 7 end", "=t")
            .unwrap();
        let mut co = s.coroutine("body");
        let before = drops();
        assert_eq!(s.resume(&mut co), Ok(Resumed::Yielded(vec![10, 20])));
        assert_eq!(drops(), before + 1, "yield must drop locals before longjmp");
        assert_eq!(s.resume(&mut co), Ok(Resumed::Finished(vec![7])));
        s.release(co);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn errors_inside_a_coroutine_are_reported_not_unwound() {
        let mut s = State::new();
        s.register("fail", fails_with_live_value);
        s.exec(b"function body() fail() end", "=t").unwrap();
        let mut co = s.coroutine("body");
        assert!(matches!(s.resume(&mut co), Err(LuaError::Runtime(m)) if m.contains("nope")));
        s.release(co);
    }

    // ---- continuations, resume values, overflow ----

    fn double_resume_arg(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        let v = cx
            .integer(cx.arg_count())
            .ok_or_else(|| ScriptError::new("no resume value"))?;
        cx.push_integer(v * 2);
        Ok(Flow::Return)
    }

    fn ask(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        let _g = Guard;
        cx.push_integer(1);
        Ok(Flow::YieldThen(double_resume_arg))
    }

    fn ask_again(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        let v = cx.integer(cx.arg_count()).unwrap_or(0);
        cx.push_integer(v + 1);
        Ok(Flow::YieldThen(double_resume_arg)) // yields again from inside a continuation
    }

    fn ask_chain(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        cx.push_integer(100);
        Ok(Flow::YieldThen(ask_again))
    }

    fn continuation_fails(_: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        Err(ScriptError::new("continuation failed"))
    }

    fn ask_then_fail(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        cx.push_integer(1);
        Ok(Flow::YieldThen(continuation_fails))
    }

    fn plain_yield(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        cx.push_integer(9);
        Ok(Flow::Yield)
    }

    fn overflow(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        for i in 0..1_100_000 {
            cx.push_integer(i);
        }
        Ok(Flow::Return)
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn continuation_runs_on_resume_with_the_resume_arguments() {
        let mut s = State::new();
        s.register("ask", ask);
        s.exec(b"function body() local r = ask(); return r end", "=t")
            .unwrap();
        let mut co = s.coroutine("body");
        let before = drops();
        assert_eq!(s.resume(&mut co), Ok(Resumed::Yielded(vec![1])));
        assert_eq!(drops(), before + 1, "locals dropped before the yield");
        assert_eq!(
            s.resume_with(&mut co, &[21]),
            Ok(Resumed::Finished(vec![42]))
        );
        s.release(co);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_continuation_may_yield_again() {
        let mut s = State::new();
        s.register("ask_chain", ask_chain);
        s.exec(b"function body() return ask_chain() end", "=t")
            .unwrap();
        let mut co = s.coroutine("body");
        assert_eq!(s.resume(&mut co), Ok(Resumed::Yielded(vec![100])));
        assert_eq!(s.resume_with(&mut co, &[5]), Ok(Resumed::Yielded(vec![6])));
        assert_eq!(
            s.resume_with(&mut co, &[10]),
            Ok(Resumed::Finished(vec![20]))
        );
        s.release(co);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn errors_in_a_continuation_are_reported() {
        let mut s = State::new();
        s.register("ask_then_fail", ask_then_fail);
        s.exec(b"function body() ask_then_fail() end", "=t")
            .unwrap();
        let mut co = s.coroutine("body");
        assert_eq!(s.resume(&mut co), Ok(Resumed::Yielded(vec![1])));
        assert!(
            matches!(s.resume(&mut co), Err(LuaError::Runtime(m)) if m.contains("continuation failed"))
        );
        s.release(co);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn plain_yield_returns_the_resume_arguments_to_the_caller() {
        let mut s = State::new();
        s.register("plain_yield", plain_yield);
        s.exec(
            b"function body() local r = plain_yield(); return r end",
            "=t",
        )
        .unwrap();
        let mut co = s.coroutine("body");
        assert_eq!(s.resume(&mut co), Ok(Resumed::Yielded(vec![9])));
        assert_eq!(s.resume_with(&mut co, &[5]), Ok(Resumed::Finished(vec![5])));
        s.release(co);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn yielding_outside_a_coroutine_is_a_lua_error_not_ub() {
        let mut s = State::new();
        s.register("plain_yield", plain_yield);
        match s.exec(b"plain_yield()", "=t") {
            Err(LuaError::Runtime(m)) => assert!(m.contains("outside a coroutine"), "{m}"),
            other => panic!("{other:?}"),
        }
        s.exec(b"z = 1", "=t").unwrap();
        assert_eq!(s.global_integer("z"), Some(1));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn pushing_past_the_stack_limit_is_an_error_not_corruption() {
        let mut s = State::new();
        s.register("overflow", overflow);
        match s.exec(b"overflow()", "=t") {
            Err(LuaError::Runtime(m)) => assert!(m.contains("stack overflow"), "{m}"),
            other => panic!("{other:?}"),
        }
        s.exec(b"z = 2", "=t").unwrap();
        assert_eq!(s.global_integer("z"), Some(2));
    }

    /// Sums the values of the table argument; for each visited value it also removes the current key and inserts many new keys
    /// into the traversed table, which makes `lua_next` fail with "invalid key to next" on the next step.
    fn sum_mutating(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        let mut sum = 0i64;
        let mut visited = 0i64;
        let l = cx.l;
        cx.for_each_table_or_stack(1, |cx| {
            sum += cx.integer(-1).unwrap_or(0);
            visited += 1;
            // SAFETY: test code on a valid state with room on the stack; the table is argument 1.
            unsafe {
                ffi::lua_pushvalue(l, -2);
                ffi::lua_pushnil(l);
                ffi::lua_rawset(l, 1);
                for k in 0..64 {
                    ffi::lua_pushinteger(l, 1000 + visited * 100 + k);
                    ffi::lua_pushinteger(l, 7);
                    ffi::lua_rawset(l, 1);
                }
            }
            Ok(())
        })?;
        cx.push_integer(sum);
        cx.push_integer(visited);
        Ok(Flow::Return)
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_traversal_survives_the_closure_rewriting_the_table() {
        let mut s = State::new();
        s.register("sum_mutating", sum_mutating);
        s.exec(
            b"t = {a = 1, b = 2, c = 3, 10, 20, 30}; sum, n = sum_mutating(t)",
            "=t",
        )
        .unwrap();
        assert_eq!(s.global_integer("sum"), Some(66));
        assert_eq!(s.global_integer("n"), Some(6));
        assert_eq!(s.stack_size(), 0);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_traversal_sees_values_changed_and_skips_fields_cleared_by_the_closure() {
        fn clear_next(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let l = cx.l;
            let mut seen = Vec::new();
            cx.for_each_table_or_stack(1, |cx| {
                seen.push(cx.integer(-1).unwrap_or(-1));
                // SAFETY: test code; clears t[3] and rewrites t[2] while the traversal runs.
                unsafe {
                    ffi::lua_pushnil(l);
                    ffi::lua_rawseti(l, 1, 3);
                    ffi::lua_pushinteger(l, 99);
                    ffi::lua_rawseti(l, 1, 2);
                }
                Ok(())
            })?;
            cx.push_integer(seen.len().try_into().unwrap_or(0));
            cx.push_integer(seen.iter().sum());
            Ok(Flow::Return)
        }
        let mut s = State::new();
        s.register("clear_next", clear_next);
        // array order 1, 2, 3: the first visit clears 3 and sets 2 to 99; the traversal sees 99 for key 2 and never visits key 3
        s.exec(b"n, sum = clear_next({1, 2, 3})", "=t").unwrap();
        assert_eq!(s.global_integer("n"), Some(2));
        assert_eq!(s.global_integer("sum"), Some(100));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn allocation_failure_under_a_script_pcall_is_an_ordinary_error() {
        // `string.rep` refuses sizes above INT_MAX before allocating ("resulting string too large"), so the failure is made with a limit
        let check = |s: &mut State, code: &[u8]| {
            let shown = s.exec(code, "=t");
            assert!(
                matches!(&shown, Err(LuaError::Runtime(m)) if m.ends_with("false:not enough memory")),
                "{shown:?}"
            );
        };
        let mut s = State::with_memory_limit(1 << 20);
        s.register("add", add);
        check(
            &mut s,
            b"ok, e = pcall(string.rep, 'x', 1 << 22); error(tostring(ok) .. ':' .. tostring(e))",
        );
        // the state is usable afterwards, and the failed allocation was not counted
        s.exec(b"x = ('y'):rep(1000)", "=t").unwrap();
        assert!(s.memory_used() < 1 << 20);
        // after a native ran (and returned), the rule is lifted again for Lua code
        check(&mut s, b"add(1, 2); ok, e = pcall(string.rep, 'x', 1 << 22); error(tostring(ok) .. ':' .. tostring(e))");
        // an unprotected failure in a load or a chunk is an error value (`LuaError::Memory` for the parser), not a crash
        assert!(matches!(
            s.exec(format!("x = '{}'", "z".repeat(2 << 20)).as_bytes(), "=t"),
            Err(LuaError::Memory)
        ));
        let e = s.exec(b"local s = string.rep('x', 1 << 22)", "=t");
        assert!(matches!(e, Err(LuaError::Memory)), "{e:?}");
        s.exec(b"x = 1", "=t").unwrap();
    }

    fn big_push(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        cx.push_str(&"x".repeat(4 << 20));
        Ok(Flow::Return)
    }

    /// A failing allocation inside a native function aborts with a message instead of raising over the native's frame.
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    #[cfg_attr(
        target_os = "emscripten",
        ignore = "spawns a child process: not available on WebAssembly"
    )]
    fn allocation_failure_inside_a_native_aborts_cleanly() {
        if std::env::var_os("OCG_Z2_ABORT_CHILD").is_some() {
            let mut s = State::with_memory_limit(1 << 20);
            s.register("big_push", big_push);
            // under a script pcall: upstream-style recovery is impossible inside the native, so the process aborts
            let _ = s.exec(b"pcall(big_push)", "=t");
            std::process::exit(0); // not reached
        }
        let exe = std::env::current_exe().unwrap();
        let out = std::process::Command::new(exe)
            .args([
                "--exact",
                "script::lua::native::tests::allocation_failure_inside_a_native_aborts_cleanly",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("OCG_Z2_ABORT_CHILD", "1")
            .output()
            .unwrap();
        assert!(!out.status.success(), "the child must not survive");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains("PANIC: out of memory in Lua while a native function was running"),
            "{err}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            assert_eq!(
                out.status.signal(),
                Some(6),
                "SIGABRT expected: {:?}",
                out.status
            );
        }
    }
}
