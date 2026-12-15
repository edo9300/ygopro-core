//! Lending the host's mutable state (later: the `Duel`) to native functions.
//!
//! Plan section 4.3: a Rust->Lua call lends `&mut T` to the script layer for its
//! duration, and script functions get it back through their [`Cx`]. Soundness argument:
//!
//! * [`State::lend`] takes `&mut T`, so for the whole call nothing else can touch `T`.
//! * [`Cx::context`] hands out `&mut T` tied to `&mut Cx`, so only one such reference exists
//!   at a time, and [`Cx::exec`] (re-entering Lua) needs `&mut Cx` too: the borrow checker forces
//!   any context reference to be dead before a native calls back into Lua.
//! * `lend` saves and restores the previous context (also on panic), so lends nest.

use super::{ffi, Cx, LuaError, State};
use std::any::TypeId;
use std::ffi::{c_void, CString};

/// A type-erased lent context.
#[derive(Debug, Clone, Copy)]
pub(super) struct Lent {
    ptr: *mut c_void,
    type_id: TypeId,
}

impl Lent {
    pub(super) fn new(ptr: *mut c_void, type_id: TypeId) -> Self {
        Self { ptr, type_id }
    }
}

impl State {
    /// Runs `f` with `ctx` lent to every native function called during it.
    ///
    /// The previous context, if any, is restored afterwards, even if `f` panics.
    pub fn lend<T: 'static, R>(&mut self, ctx: &mut T, f: impl FnOnce(&mut State) -> R) -> R {
        struct Restore<'a>(&'a std::cell::Cell<Option<Lent>>, Option<Lent>);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.set(self.1);
            }
        }
        let cell: *const std::cell::Cell<Option<Lent>> = &raw const self.data.context;
        // SAFETY: `cell` points into the boxed `StateData`, which `f`'s `&mut State` cannot move
        // or free; the guard only runs `Cell::set` before this function returns or unwinds.
        let guard = Restore(unsafe { &*cell }, self.data.context.get());
        self.data.context.set(Some(Lent {
            ptr: std::ptr::from_mut(ctx).cast(),
            type_id: TypeId::of::<T>(),
        }));
        let r = f(self);
        drop(guard);
        r
    }
}

impl Cx<'_> {
    /// The lent context, if one of type `T` is lent. Upstream: `lua_get<duel*>(L)`.
    pub fn context<T: 'static>(&mut self) -> Option<&mut T> {
        let lent = self.data().context.get()?;
        if lent.type_id != TypeId::of::<T>() {
            return None;
        }
        // SAFETY: `lend` stored a pointer derived from an exclusive `&mut T` that stays borrowed
        // until `lend` returns, and `&mut self` guarantees this is the only live reference to it
        // (see the module docs for why re-entry cannot alias).
        Some(unsafe { &mut *lent.ptr.cast::<T>() })
    }

    /// Compiles and runs `source` from inside a native function (a protected call), so the
    /// script can call back into native functions. Errors are returned, never raised.
    ///
    /// # Errors
    /// [`LuaError`] on a syntax or runtime error.
    pub fn exec(&mut self, source: &[u8], name: &str) -> Result<(), LuaError> {
        let cname = CString::new(name).unwrap_or_default();
        // SAFETY: valid state; the protected call catches Lua errors, and the stack is restored to
        // its height on entry (a failed load/call leaves one error value, popped below).
        unsafe {
            let _balanced = super::balance::Balanced::new(self.l, "Cx::exec");
            let top = ffi::lua_gettop(self.l);
            let mut st = super::loader::load_buffer(self.l, source, name, &cname);
            if st == ffi::LUA_OK {
                st = ffi::lua_pcallk(self.l, 0, 0, 0, 0, None);
            }
            if st == ffi::LUA_OK {
                return Ok(());
            }
            let p = ffi::lua_tolstring(self.l, -1, std::ptr::null_mut());
            let msg = if p.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned()
            };
            ffi::lua_settop(self.l, top);
            Err(match st {
                ffi::LUA_ERRSYNTAX => LuaError::Syntax(msg),
                ffi::LUA_ERRMEM => LuaError::Memory,
                _ => LuaError::Runtime(msg),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Flow, ScriptError};
    use super::*;

    #[derive(Default)]
    struct Log(Vec<String>);

    fn log(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        let n = cx.integer(1).ok_or_else(|| ScriptError::new("need int"))?;
        let log = cx
            .context::<Log>()
            .ok_or_else(|| ScriptError::new("no context"))?;
        log.0.push(format!("log {n}"));
        Ok(Flow::Return)
    }

    /// A native that mutates the context, re-enters Lua (which calls `log` again), then mutates again.
    fn nest(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        cx.context::<Log>()
            .ok_or_else(|| ScriptError::new("no context"))?
            .0
            .push("enter".into());
        cx.exec(b"log(2); log(3)", "=inner")
            .map_err(|e| ScriptError::new(e.to_string()))?;
        cx.context::<Log>()
            .ok_or_else(|| ScriptError::new("no context"))?
            .0
            .push("leave".into());
        Ok(Flow::Return)
    }

    fn state() -> State {
        let mut s = State::new();
        s.register("log", log);
        s.register("nest", nest);
        s
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn natives_mutate_the_lent_context_and_the_caller_sees_it_after() {
        let mut s = state();
        let mut l = Log::default();
        s.lend(&mut l, |s| s.exec(b"log(1); log(4)", "=t")).unwrap();
        assert_eq!(l.0, ["log 1", "log 4"]);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn nested_reentry_native_to_lua_to_native() {
        let mut s = state();
        let mut l = Log::default();
        s.lend(&mut l, |s| s.exec(b"log(1); nest(); log(9)", "=t"))
            .unwrap();
        assert_eq!(l.0, ["log 1", "enter", "log 2", "log 3", "leave", "log 9"]);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn no_context_or_wrong_type_is_reported_not_ub() {
        let mut s = state();
        match s.exec(b"log(1)", "=t") {
            Err(LuaError::Runtime(m)) => assert!(m.contains("no context"), "{m}"),
            other => panic!("{other:?}"),
        }
        let mut wrong = 5u32;
        match s.lend(&mut wrong, |s| s.exec(b"log(1)", "=t")) {
            Err(LuaError::Runtime(m)) => assert!(m.contains("no context"), "{m}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn lends_nest_and_restore_the_previous_context() {
        let mut s = state();
        let (mut outer, mut inner) = (Log::default(), Log::default());
        s.lend(&mut outer, |s| {
            s.exec(b"log(1)", "=t").unwrap();
            s.lend(&mut inner, |s| s.exec(b"log(2)", "=t")).unwrap();
            s.exec(b"log(3)", "=t").unwrap();
        });
        assert_eq!(outer.0, ["log 1", "log 3"]);
        assert_eq!(inner.0, ["log 2"]);
        // and outside any lend there is no context again
        assert!(s.exec(b"log(1)", "=t").is_err());
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn context_is_restored_when_the_closure_panics() {
        let mut s = state();
        let mut l = Log::default();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            s.lend(&mut l, |_| panic!("boom"));
        }));
        assert!(caught.is_err());
        assert!(
            s.exec(b"log(1)", "=t").is_err(),
            "context must not outlive the failed lend"
        );
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn script_errors_inside_nested_calls_propagate_to_the_outer_script() {
        let mut s = state();
        let mut l = Log::default();
        s.register("nest_bad", |cx: &mut Cx<'_>| {
            cx.exec(b"error('inner failure')", "=inner")
                .map_err(|e| ScriptError::new(e.to_string()))?;
            Ok(Flow::Return)
        });
        let r = s.lend(&mut l, |s| s.exec(b"nest_bad()", "=t"));
        assert!(matches!(r, Err(LuaError::Runtime(m)) if m.contains("inner failure")));
        // the state is still usable and balanced
        s.lend(&mut l, |s| s.exec(b"log(7)", "=t")).unwrap();
        assert_eq!(l.0, ["log 7"]);
    }
}

/// Which attack or defense value to compute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stat {
    /// `card::get_attack`.
    Attack,
    /// `card::get_defense`.
    Defense,
    /// `card::get_base_attack`.
    BaseAttack,
    /// `card::get_base_defense`.
    BaseDefense,
}

/// One value `Duel.GetChainInfo` reports.
#[derive(Debug, Clone)]
pub enum ChainInfo {
    /// An integer.
    Int(i64),
    /// An effect, or nil.
    Effect(Option<crate::ids::EffectId>),
    /// A group, or nil.
    Group(Option<crate::ids::GroupId>),
    /// A boolean.
    Bool(bool),
    /// A table of setcodes.
    Setcodes(Vec<u16>),
    /// A flag whose value is not tracked yet (the call is recorded as unported).
    Unsupported,
    /// A flag that is not a `CHAININFO_*` value.
    Invalid,
}

/// What native functions may do to the duel that is running them. Implemented by `Duel`; the
/// trait object keeps native functions non-generic over the host type.
/// The destination asked by `Card.IsAbleTo*`.
#[derive(Debug, Clone, Copy)]
pub enum SendTo {
    /// `Card.IsAbleToHand`.
    Hand,
    /// `Card.IsAbleToGrave`.
    Grave,
    /// `Card.IsAbleToRemove`.
    Remove,
}

/// The optional printed-data overrides of `Card.Recreate`.
#[derive(Debug, Default, Clone)]
pub struct CardDataPatch {
    /// New alias code.
    pub alias: Option<u32>,
    /// New archetype setcodes (empty keeps the old ones).
    pub setcodes: Vec<u16>,
    /// New type bits.
    pub card_type: Option<u32>,
    /// New level, rank or link rating.
    pub level: Option<u32>,
    /// New attribute.
    pub attribute: Option<u32>,
    /// New race.
    pub race: Option<u64>,
    /// New ATK.
    pub attack: Option<i32>,
    /// New DEF.
    pub defense: Option<i32>,
    /// New left pendulum scale.
    pub left_scale: Option<u32>,
    /// New right pendulum scale.
    pub right_scale: Option<u32>,
    /// New link markers.
    pub link_marker: Option<u32>,
}

/// The duel lent to native functions while a script runs ([`crate::api::Duel::run_script`]).
pub struct DuelHandle(*mut crate::api::Duel);

impl DuelHandle {
    /// Wraps an exclusive borrow of the duel. The handle must not outlive the lend it is made
    /// for; `run_script` creates it, lends it, and drops it before returning.
    pub(crate) fn new(duel: &mut crate::api::Duel) -> Self {
        Self(std::ptr::from_mut(duel))
    }

    /// The duel. Taking `&mut self` keeps at most one reference alive at a time.
    pub(crate) fn duel(&mut self) -> &mut crate::api::Duel {
        // SAFETY: `new` was given an exclusive borrow that `run_script` keeps unused for as long
        // as the handle is lent, and `&mut self` (reached only through `Cx::context`, itself
        // `&mut`) rules out a second live reference.
        unsafe { &mut *self.0 }
    }
}

/// The attack bookkeeping of one card (`attack_announce_count`, `attacked_count`,
/// `attacked_cards`, `battled_cards`).
#[derive(Debug, Clone, Default)]
pub struct AttackInfo {
    /// Attack declarations this turn.
    pub announce: u32,
    /// Cards attacked this turn (count).
    pub attacked_count: u32,
    /// Cards attacked.
    pub attacked: Vec<crate::ids::CardId>,
    /// Number of entries in `attacked`, as the script sees it.
    pub attacked_len: usize,
    /// Cards battled.
    pub battled: Vec<crate::ids::CardId>,
    /// Number of entries in `battled`, as the script sees it.
    pub battled_len: usize,
    /// Whether the card attacked directly.
    pub direct: bool,
}
