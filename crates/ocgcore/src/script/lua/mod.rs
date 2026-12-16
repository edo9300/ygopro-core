//! Safe wrapper over the Lua C API. The only module in the crate allowed to use `unsafe`.
//!
//! Only non-raising operations are exposed: every call that can raise a Lua
//! error runs under `lua_pcall`, so no `longjmp` ever crosses a Rust frame.
#![allow(unsafe_code)]

mod alloc;
mod balance;
mod call;
mod context;
mod convert;
mod ffi;
mod handle;
mod loader;
mod native;
mod objects;
mod typed;

pub use call::Param;
pub use context::{AttackInfo, CardDataPatch, ChainInfo, DuelHandle, SendTo, Stat};
pub use convert::FromLuaInt;
pub use handle::{CoroutineStep, LuaRef};
pub use native::{Cx, Flow, NativeFn, ScriptError};
pub use objects::{LoadStatus, ObjHandle, ObjKind, ObjRef};
pub use typed::{FromLua, IntoLua, Variadic};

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
    /// Shared so that a [`LuaRef`] (or a view) can never outlive the data it reads, and so its address is stable;
    /// a raw pointer to it is stored in the Lua extra space (valid while the owning `State` lives, which covers every
    /// native call, including `__gc` finalizers run by `lua_close`).
    pub(super) data: std::rc::Rc<objects::StateData>,
    /// Whether this value owns the Lua state (and closes it on drop). False for the views
    /// [`LuaRef::state_view`] makes.
    pub(super) owner: bool,
    /// The allocator's data; declared last so it is freed after `lua_close` (fields drop after `Drop::drop`).
    alloc: Option<Box<alloc::AllocState>>,
}

// `State` is deliberately not `Send`: `LuaRef`s and views share its data through non-atomic reference counts and
// cells, so moving the owner to another thread while one of them is in use elsewhere would be a data race.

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
        Self::with_options_and_limit(unsafe_libraries, usize::MAX)
    }

    /// Like [`State::new`] with an allocation limit in bytes: once Lua holds that much, allocations fail like an exhausted
    /// system (`not enough memory`). A test hook for the out-of-memory paths; production states use `usize::MAX`.
    ///
    /// # Panics
    /// Panics if Lua cannot allocate the state.
    #[doc(hidden)]
    #[must_use]
    pub fn with_memory_limit(limit: usize) -> Self {
        Self::with_options_and_limit(false, limit)
    }

    /// Bytes Lua currently holds (an approximation: blocks made while the state was created are not counted).
    #[doc(hidden)]
    #[must_use]
    pub fn memory_used(&self) -> usize {
        self.alloc.as_ref().map_or(0, |a| a.used())
    }

    fn with_options_and_limit(unsafe_libraries: bool, limit: usize) -> Self {
        let alloc = alloc::AllocState::new(limit);
        // SAFETY: the allocator data is heap allocated, moved into the `State` below and freed after `lua_close`.
        let l = unsafe {
            ffi::new_state(
                std::ptr::from_ref::<alloc::AllocState>(&alloc)
                    .cast_mut()
                    .cast(),
            )
        };
        assert!(!l.is_null(), "lua: out of memory creating state");
        alloc.start_counting();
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
        let mut state = Self {
            l,
            data: std::rc::Rc::default(),
            owner: true,
            alloc: Some(alloc),
        };
        // SAFETY: the extra space is pointer-sized and owned by us; the data outlives the Lua state
        // (fields drop after `Drop::drop`, which closes Lua first).
        unsafe {
            *ffi::extraspace(l).cast::<*const objects::StateData>() =
                std::rc::Rc::as_ptr(&state.data)
        };
        let weak_table = state.create_weak_table();
        std::rc::Rc::get_mut(&mut state.data)
            .expect("the data is not shared yet")
            .weak_table = weak_table;
        state.data.current.set(std::ptr::NonNull::new(l));
        state
    }

    fn pop_error(&mut self, status: c_int) -> LuaError {
        // SAFETY: after a failed load/pcall the error value is on top of the stack.
        let msg = unsafe {
            let p = ffi::lua_tolstring(self.l, -1, std::ptr::null_mut());
            let s = if p.is_null() {
                String::from("<non-string error>")
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            };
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
            let _balanced = balance::Balanced::new(self.l, "State::exec");
            let st = loader::load_buffer(self.l, source, name, &cname);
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
            let _balanced = balance::Balanced::new(self.l, "State::global_integer");
            ffi::getglobal_p(self.l, cname.as_ptr());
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
        if !self.owner {
            return;
        }
        // SAFETY: `l` is valid and closed exactly once.
        unsafe { ffi::lua_close(self.l) };
        // a `LuaRef` that outlives the state finds no running thread (and panics) instead of reading freed memory
        self.data.current.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn runs_chunks_and_reads_globals() {
        let mut s = State::new();
        s.exec(b"x = 1 + 2", "=test").unwrap();
        assert_eq!(s.global_integer("x"), Some(3));
        assert_eq!(s.global_integer("missing"), None);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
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
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn is_lua_5_4() {
        let mut s = State::new();
        s.exec(b"v = (_VERSION == 'Lua 5.4') and 1 or 0", "=t")
            .unwrap();
        assert_eq!(s.global_integer("v"), Some(1));
    }

    // ---- FFI safety regressions -------------------------------------------------------------------------------------

    /// This Lua build has `api_check` compiled out: handing `lua_setmetatable` a non-table reads it as a table pointer. A
    /// script can overwrite the globals the core reads metatables from, so the core must cope.
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn scripts_that_overwrite_the_metatable_globals_cannot_corrupt_object_creation() {
        for bad in ["5", "'text'", "print", "true", "nil"] {
            let mut s = State::new();
            s.install_object_tables();
            s.exec(
                format!("Card = {bad}; Group = {bad}; Effect = {bad}").as_bytes(),
                "=t",
            )
            .unwrap();
            for kind in [ObjKind::Card, ObjKind::Effect, ObjKind::Group] {
                let h = s.register_object(kind, 3, kind == ObjKind::Group);
                s.set_global_object("o", &h);
                s.exec(b"assert(getmetatable(o) == nil)", "=t").unwrap();
                s.collect(true);
            }
            // a card class: `Card` is not a table either
            let h = s.register_object(ObjKind::Card, 1, false);
            assert!(s.attach_card_class(&h, 55, &mut |_, _| true));
            s.exec(b"c55 = 7", "=t").unwrap();
            assert!(
                s.attach_card_class(&h, 55, &mut |_, _| true),
                "an existing non-table class global is tolerated"
            );
            assert_eq!(s.stack_size(), 0);
        }
    }

    /// A script may give `_G` (or a class table) a metatable whose `__index` / `__newindex` raise (strict mode). The core
    /// reads and writes globals outside any protected call, where a raise would abort the process.
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn raising_metamethods_on_globals_do_not_abort_the_core() {
        let mut s = State::new();
        s.install_object_tables();
        s.exec(b"strict_hits = 0; setmetatable(_G, { __index = function(_, k) strict_hits = rawget(_G, 'strict_hits') + 1; error('undeclared ' .. k) end, __newindex = function(_, k) error('no new globals: ' .. k) end })", "=t").unwrap();
        assert_eq!(s.global_integer("missing"), None);
        let mut reads = 0;
        // `c9` is undefined and no global can be assigned: the class cannot be created, which is reported (it used to
        // abort the process, and then to write through a nil)
        assert!(!s.load_card_script(9, &mut |_, _| {
            reads += 1;
            true
        }));
        s.pop_card_table();
        assert_eq!(reads, 0);
        assert_eq!(s.stack_size(), 0);
        let h = s.register_object(ObjKind::Card, 1, false);
        s.set_global_object("o", &h);
        let mut log = Vec::new();
        assert!(
            !s.call_card_function(&h, 9, "initial_effect", true, &mut |m| log
                .push(m.to_owned()))
        );
        assert!(!s.attach_card_class(&h, 9, &mut |_, _| true));
        assert_eq!(s.stack_size(), 0);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_raising_index_metamethod_on_a_card_object_is_not_fatal() {
        let mut s = State::new();
        s.install_object_tables();
        s.exec(
            b"Card.__index = function(_, k) error('index ' .. k) end",
            "=t",
        )
        .unwrap();
        let h = s.register_object(ObjKind::Card, 1, false);
        let mut log = Vec::new();
        assert!(
            !s.call_card_function(&h, 9, "initial_effect", true, &mut |m| log
                .push(m.to_owned()))
        );
        assert!(
            log.iter()
                .any(|m| m.contains("attempt to call an error function")),
            "{log:?}"
        );
        assert_eq!(s.stack_size(), 0);
    }

    /// A reference that outlives its state must fail loudly, never read freed memory.
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn a_handle_that_outlives_its_state_panics_instead_of_dangling() {
        let mut s = State::new();
        let h = s.handle();
        assert_eq!(h.call_depth(), 0);
        s.exec(b"f = function() return 1 end", "=t").unwrap();
        drop(s);
        // the shared data is still alive, so these are plain reads
        assert_eq!(h.call_depth(), 0);
        assert!(!h.is_lent());
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            h.call_condition(1, &[], &mut |_| {})
        }));
        assert!(caught.is_err(), "calling into a closed state must panic");
        let caught =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| h.state_view().stack_size()));
        assert!(caught.is_err());
    }

    /// Finalizers run by `lua_close` still reach the shared data while a handle keeps it alive.
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn dropping_the_owner_before_a_view_is_safe_for_the_data() {
        let mut s = State::new();
        s.install_object_tables();
        let h = s.handle();
        let view = h.state_view();
        let s_data = s.data.clone();
        drop(s);
        assert!(s_data.current.get().is_none());
        drop(view); // a non-owning view never closes the state a second time
    }

    #[cfg(debug_assertions)]
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn debug_builds_report_a_native_that_leaves_the_stack_unbalanced() {
        fn leaks(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            // SAFETY: test-only; pushes one value the function does not count as a result.
            unsafe { ffi::lua_pushnil(cx.l) };
            Ok(Flow::Return)
        }
        fn pops(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            // SAFETY: test-only; removes an argument.
            unsafe { ffi::lua_settop(cx.l, 0) };
            Ok(Flow::Return)
        }
        fn fine(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            cx.push_integer(1);
            Ok(Flow::Return)
        }
        let mut s = State::new();
        s.register("leaks", leaks);
        s.register("pops", pops);
        s.register("fine", fine);
        for name in ["leaks()", "pops(1, 2)"] {
            match s.exec(name.as_bytes(), "=t") {
                Err(LuaError::Runtime(m)) => assert!(m.contains("unbalanced"), "{m}"),
                other => panic!("{other:?}"),
            }
        }
        s.exec(b"fine(1, 2, 3)", "=t").unwrap();
        assert_eq!(s.stack_size(), 0);
    }

    /// Every entry point that can fail leaves the stack where it found it, on success and on every error path.
    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn entry_points_leave_the_stack_balanced_on_every_path() {
        fn fails(_: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            Err(ScriptError::new("nope"))
        }
        fn pushes_much(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            for i in 0..8 {
                cx.push_integer(i);
            }
            Ok(Flow::Return)
        }
        let mut s = State::new();
        s.install_object_tables();
        s.register("fails", fails);
        s.register("pushes_much", pushes_much);
        let mut log = Vec::new();
        assert!(s.load_script(b"function ok() return 1 end function bad() error('x') end function nested() return pcall(fails) end", "=t", &mut |m| log.push(m.to_owned())));
        assert!(!s.load_script(b"pushes_much(", "=syntax", &mut |m| log.push(m.to_owned())));
        assert!(!s.load_script(b"fails()", "=err", &mut |m| log.push(m.to_owned())));
        for chunk in [
            "ok()",
            "pushes_much()",
            "nested()",
            "local a, b, c = pushes_much()",
            "return",
        ] {
            s.exec(chunk.as_bytes(), "=t").unwrap();
            assert_eq!(s.stack_size(), 0, "{chunk}");
        }
        assert!(s.exec(b"bad()", "=t").is_err());
        assert!(s.exec(b"fails()", "=t").is_err());
        assert_eq!(s.stack_size(), 0);
        let refs: Vec<i32> = ["ok", "bad", "nested"]
            .iter()
            .map(|n| s.registry_ref_of_global(n))
            .collect();
        for r in refs {
            let h = s.handle();
            let _ = h.call_value_function(r, &[Param::Int(1)], &mut |_| {});
            let _ = h.call_condition(r, &[], &mut |_| {});
            assert_eq!(s.stack_size(), 0);
        }
        let obj = s.register_object(ObjKind::Group, 5, true);
        for _ in 0..3 {
            s.pin(&mut obj.clone());
        }
        assert_eq!(s.stack_size(), 0);
        assert!(!log.is_empty());
    }
}
