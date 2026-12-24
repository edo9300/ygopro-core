//! Script objects (cards, effects, groups) as Lua userdata.
//!
//! Upstream: `interpreter::register_obj`, `register_card`, `unregister_effect`,
//! `remove_object`, `push_weak_ref`, `pushobject`, `lua_obj::incr_ref/decr_ref`,
//! `libgroup.cpp: __gc`.
//!
//! Instead of a `lua_obj*` the userdata holds an [`ObjRef`]: a kind and an id.
//! "Deleted" is a value of the same type, so a script that kept an object the core
//! has since destroyed sees [`ObjRef::Deleted`] rather than a dangling pointer.

use super::{ffi, Cx, State};
use std::ffi::{c_int, c_void, CString};

/// What kind of object a userdata stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjKind {
    /// A card.
    Card,
    /// An effect.
    Effect,
    /// A group.
    Group,
}

impl ObjKind {
    /// [`Self::table_name`] as a C string.
    const fn table_cname(self) -> &'static std::ffi::CStr {
        match self {
            Self::Card => c"Card",
            Self::Effect => c"Effect",
            Self::Group => c"Group",
        }
    }

    /// Name of the global table used as the object's metatable (as in the C++).
    #[must_use]
    pub const fn table_name(self) -> &'static str {
        match self {
            Self::Card => "Card",
            Self::Effect => "Effect",
            Self::Group => "Group",
        }
    }
}

/// The value stored inside an object userdata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjRef {
    /// A live object.
    Live(ObjKind, u32),
    /// The object was deleted by the core. Upstream: `LuaParam::DELETED`.
    Deleted,
}

const MAGIC: u32 = 0x4F43_4743; // "OCGC"
const PAYLOAD: usize = 12;

fn encode(r: ObjRef) -> [u8; PAYLOAD] {
    let (tag, id) = match r {
        ObjRef::Live(ObjKind::Card, id) => (1u32, id),
        ObjRef::Live(ObjKind::Effect, id) => (2, id),
        ObjRef::Live(ObjKind::Group, id) => (3, id),
        ObjRef::Deleted => (4, 0),
    };
    let mut b = [0u8; PAYLOAD];
    b[0..4].copy_from_slice(&MAGIC.to_le_bytes());
    b[4..8].copy_from_slice(&tag.to_le_bytes());
    b[8..12].copy_from_slice(&id.to_le_bytes());
    b
}

fn decode(b: [u8; PAYLOAD]) -> Option<ObjRef> {
    let word = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    if word(0) != MAGIC {
        return None;
    }
    let id = word(8);
    match word(4) {
        1 => Some(ObjRef::Live(ObjKind::Card, id)),
        2 => Some(ObjRef::Live(ObjKind::Effect, id)),
        3 => Some(ObjRef::Live(ObjKind::Group, id)),
        4 => Some(ObjRef::Deleted),
        _ => None,
    }
}

/// Registry handles for one object. Zero means "no reference", like the C++ `ref_handle`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ObjHandle {
    /// Strong reference in the Lua registry (keeps the userdata alive); 0 if none.
    pub strong: i32,
    /// Reference in the weak-valued table (groups only); 0 if none.
    pub weak: i32,
    /// How many core-side owners pin the object. Upstream: `lua_obj::num_ref`.
    pub pins: u32,
}

/// State shared between the Lua state and the Rust side, reachable from native functions
/// through the extra space (the C++ stores the `duel*` there).
/// Progress of a cached script load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadStatus {
    /// Loaded without error.
    Succeeded,
    /// Failed to load.
    Failed,
    /// Being loaded right now.
    Loading,
}

#[derive(Debug, Default)]
pub struct StateData {
    /// Groups Lua's GC collected, waiting for the core to free them.
    pub(super) collected_groups: std::cell::RefCell<Vec<u32>>,
    /// Registry index of the weak-valued table holding unpinned groups.
    pub(super) weak_table: i32,
    /// Non-zero while a script is being loaded; actions are forbidden then.
    /// Upstream: `interpreter::no_action`.
    pub(super) no_action: std::cell::Cell<u32>,
    /// The Lua thread that is running now (a native's thread while one runs, else the main
    /// state). Core-initiated calls use it, so they nest inside native calls.
    pub(super) current: std::cell::Cell<Option<std::ptr::NonNull<ffi::lua_State>>>,
    /// Load status of scripts loaded through `Duel.LoadScript` with caching. Upstream:
    /// `loaded_scripts_table`.
    pub(super) loaded_scripts: std::cell::RefCell<std::collections::HashMap<String, LoadStatus>>,
    /// Coroutines that yielded and wait to be resumed, by the registry function they run, with
    /// their registry anchor. Upstream: `interpreter::coroutines`.
    pub(super) coroutines: std::cell::RefCell<
        std::collections::HashMap<i32, (std::ptr::NonNull<ffi::lua_State>, i32)>,
    >,
    /// Finished coroutine threads (with their registry anchor) kept for reuse, so a call does
    /// not pay for `lua_newthread` and the garbage it creates. Not in upstream; unobservable.
    pub(super) thread_pool: std::cell::RefCell<Vec<(std::ptr::NonNull<ffi::lua_State>, i32)>>,
    /// Upstream: `interpreter::call_depth`.
    pub(super) call_depth: std::cell::Cell<u32>,
    /// Stack tracebacks the message handler captured, waiting to be logged ahead of the error.
    pub(super) traces: std::cell::RefCell<Vec<String>>,
    /// The context currently lent to natives. See `context.rs`.
    pub(super) context: std::cell::Cell<Option<super::context::Lent>>,
}

/// Decodes the script object at stack index `idx`, if it is one of ours.
///
/// # Safety
/// `l` must be a valid state and `idx` a valid index.
#[inline]
pub(super) unsafe fn object_at(l: *mut ffi::lua_State, idx: i32) -> Option<ObjRef> {
    // null for anything but userdata; a light userdata has length 0
    let p = ffi::lua_touserdata(l, idx);
    if p.is_null() || ffi::lua_rawlen(l, idx) != PAYLOAD as u64 {
        return None;
    }
    let mut b = [0u8; PAYLOAD];
    std::ptr::copy_nonoverlapping(p.cast::<u8>(), b.as_mut_ptr(), PAYLOAD);
    decode(b)
}

impl Cx<'_> {
    /// The shared state data. Upstream: `lua_get<duel*>(L)`.
    pub(super) fn data(&self) -> &StateData {
        // SAFETY: `State::new` stored a pointer to its boxed `StateData` in the extra space of the
        // main thread, and threads copy it at creation; the box outlives the Lua state.
        unsafe { &**ffi::extraspace(self.l).cast::<*const StateData>() }
    }

    /// Fails with the C++ message while a script is loading. Upstream: `check_action_permission`.
    ///
    /// # Errors
    /// `Action is not allowed here.`
    pub fn check_action_permission(&self) -> Result<(), super::ScriptError> {
        if self.data().no_action.get() > 0 {
            return Err(super::ScriptError::new("Action is not allowed here."));
        }
        Ok(())
    }

    /// Reads argument `idx` as a script object, if it is one created by [`State::register_object`].
    #[must_use]
    pub fn object(&self, idx: i32) -> Option<ObjRef> {
        // SAFETY: valid state. We only read the payload if the userdata is exactly our size and
        // carries our magic, so foreign userdata is never misinterpreted.
        unsafe { object_at(self.l, idx) }
    }
}

/// Pushes an object's userdata (strong if available, else via the weak table), or nil. Upstream:
/// `interpreter::push_weak_ref` for the weak branch.
///
/// # Safety
/// `l` must be a valid state with room for 2 more stack slots, whose weak table is `weak_table`.
pub(super) unsafe fn push_object_raw(l: *mut ffi::lua_State, weak_table: i32, h: &ObjHandle) {
    if h.strong != 0 {
        ffi::lua_rawgeti(l, ffi::LUA_REGISTRYINDEX, i64::from(h.strong));
    } else if h.weak != 0 {
        ffi::lua_rawgeti(l, ffi::LUA_REGISTRYINDEX, i64::from(weak_table));
        ffi::lua_rawgeti(l, -1, i64::from(h.weak));
        ffi::lua_rotate(l, -2, 1);
        ffi::lua_settop(l, -2);
    } else {
        ffi::lua_pushnil(l);
    }
}

/// Creates an object's userdata and stores it in the registry (or the weak table).
///
/// # Safety
/// `l` must be a valid state whose weak table is `weak_table`, with the object tables installed.
unsafe fn register_raw(
    l: *mut ffi::lua_State,
    weak_table: i32,
    kind: ObjKind,
    id: u32,
    weak: bool,
) -> ObjHandle {
    let ud = ffi::lua_newuserdatauv(l, PAYLOAD, 0);
    std::ptr::copy_nonoverlapping(
        encode(ObjRef::Live(kind, id)).as_ptr(),
        ud.cast::<u8>(),
        PAYLOAD,
    );
    ffi::getglobal_p(l, kind.table_cname().as_ptr());
    ffi::set_metatable_checked(l, -2);
    if weak {
        ffi::lua_rawgeti(l, ffi::LUA_REGISTRYINDEX, i64::from(weak_table));
        ffi::lua_rotate(l, -2, 1); // table below the userdata
        let weak_ref = ffi::luaL_ref(l, -2);
        ffi::lua_settop(l, -2);
        ObjHandle {
            strong: 0,
            weak: weak_ref,
            pins: 0,
        }
    } else {
        let strong = ffi::luaL_ref(l, ffi::LUA_REGISTRYINDEX);
        ObjHandle {
            strong,
            weak: 0,
            pins: 0,
        }
    }
}

impl Cx<'_> {
    /// Creates a script object from inside a native function (needs 3 free stack slots, which
    /// a native always has). Upstream: `interpreter::register_obj`.
    pub fn register_object(&mut self, kind: ObjKind, id: u32, weak: bool) -> ObjHandle {
        let weak_table = self.data().weak_table;
        // SAFETY: valid state; the transient pushes are balanced and fit in the slots Lua
        // guarantees a native function (LUA_MINSTACK).
        unsafe { register_raw(self.l, weak_table, kind, id, weak) }
    }

    /// Marks the object deleted in its userdata (scripts still holding it see `Deleted`) and drops the strong
    /// reference; the in-native twin of [`State::delete_object`]. Upstream: `interpreter::unregister_effect` (as
    /// reached by `duel::delete_effect`).
    pub fn delete_object(&mut self, h: &mut ObjHandle) {
        if h.strong == 0 || !self.reserve_slots(1) {
            return;
        }
        // SAFETY: valid state; the registry slot holds one of our userdata; one slot was reserved and popped again.
        unsafe {
            ffi::lua_rawgeti(self.l, ffi::LUA_REGISTRYINDEX, i64::from(h.strong));
            let p = ffi::lua_touserdata(self.l, -1);
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(
                    encode(ObjRef::Deleted).as_ptr(),
                    p.cast::<u8>(),
                    PAYLOAD,
                );
            }
            ffi::lua_settop(self.l, -2);
            ffi::luaL_unref(self.l, ffi::LUA_REGISTRYINDEX, h.strong);
        }
        h.strong = 0;
    }

    /// Compiles and runs a chunk with actions forbidden. Upstream: `interpreter::load_script`; the
    /// error text is returned for the caller to log.
    pub fn load_chunk(&mut self, source: &[u8], name: &str) -> Result<(), String> {
        let cname = std::ffi::CString::new(name).unwrap_or_default();
        let depth = &self.data().no_action;
        depth.set(depth.get() + 1);
        // SAFETY: valid state; buffers outlive the calls; a failure leaves its message on top of
        // the stack, which is copied and popped.
        let result = unsafe {
            let _balanced = super::balance::Balanced::new(self.l, "Cx::load_chunk");
            let ok = super::loader::load_buffer(self.l, source, name, &cname) == ffi::LUA_OK
                && ffi::lua_pcallk(self.l, 0, 0, 0, 0, None) == ffi::LUA_OK;
            if ok {
                Ok(())
            } else {
                let mut len = 0usize;
                let p = ffi::lua_tolstring(self.l, -1, &raw mut len);
                let text = if p.is_null() {
                    String::new()
                } else {
                    String::from_utf8_lossy(std::slice::from_raw_parts(p.cast::<u8>(), len))
                        .into_owned()
                };
                ffi::lua_settop(self.l, -2);
                Err(text)
            }
        };
        let depth = &self.data().no_action;
        depth.set(depth.get() - 1);
        result
    }

    /// The load status of a cached script, if any.
    #[must_use]
    pub fn script_status(&self, name: &str) -> Option<LoadStatus> {
        self.data().loaded_scripts.borrow().get(name).copied()
    }

    /// Records the load status of a cached script.
    pub fn set_script_status(&self, name: &str, status: LoadStatus) {
        self.data()
            .loaded_scripts
            .borrow_mut()
            .insert(name.to_owned(), status);
    }

    /// Calls the function at argument `findex` with `card` followed by copies of the `extra`
    /// arguments starting at `extra_from`, with actions forbidden, and returns the truthiness of
    /// its result. A failing call returns the error text instead. Upstream:
    /// `interpreter::check_matching`.
    pub fn check_matching(
        &mut self,
        findex: i32,
        card: &ObjHandle,
        extra_from: i32,
        extra: i32,
    ) -> Result<bool, Vec<String>> {
        // SAFETY: the reader only inspects the result on top of the stack.
        self.call_matching(findex, card, extra_from, extra, false, |l| unsafe {
            ffi::lua_toboolean(l, -1) != 0
        })
    }

    /// Like [`Cx::check_matching`] but returns the result as an integer (0 when it is not a
    /// number), and 0 when the argument is nil. Upstream: `interpreter::get_operation_value`.
    pub fn operation_value(
        &mut self,
        findex: i32,
        card: &ObjHandle,
        extra_from: i32,
        extra: i32,
    ) -> Result<i64, Vec<String>> {
        if self.is_nil(findex) {
            return Ok(0);
        }
        self.call_matching(findex, card, extra_from, extra, 0, |l| {
            let mut ok = 0;
            // SAFETY: the reader only inspects the result on top of the stack.
            let v = unsafe { ffi::lua_tointegerx(l, -1, &raw mut ok) };
            if ok != 0 {
                v
            } else {
                0
            }
        })
    }

    fn call_matching<T>(
        &mut self,
        findex: i32,
        card: &ObjHandle,
        extra_from: i32,
        extra: i32,
        default: T,
        read: impl FnOnce(*mut ffi::lua_State) -> T,
    ) -> Result<T, Vec<String>> {
        if !self.reserve_slots(extra + 3) {
            return Ok(default);
        }
        // SAFETY: valid state; the guard only reads the height.
        let _balanced = unsafe { super::balance::Balanced::new(self.l, "Cx::call_matching") };
        // SAFETY: valid state; slots reserved for the message handler, the function, the card and the extras; the
        // protected call leaves the handler and one result or one error value, which are popped before returning.
        // (`findex` and `extra_from` are argument positions, so pushing does not move them.)
        let top = unsafe {
            let top = ffi::lua_gettop(self.l);
            super::handle::push_traceback_handler(self.l);
            ffi::lua_pushvalue(self.l, findex);
            top
        };
        self.push_object(card);
        // the pcall below consumes the card again, so it does not count as a result
        self.pushed -= 1;
        let depth = &self.data().no_action;
        depth.set(depth.get() + 1);
        // SAFETY: as above.
        let outcome = unsafe {
            for i in 0..extra {
                ffi::lua_pushvalue(self.l, extra_from + i);
            }
            let ok = ffi::lua_pcallk(self.l, 1 + extra, 1, top + 1, 0, None) == ffi::LUA_OK;
            let result = if ok { Some(read(self.l)) } else { None };
            let mut text = self.data().traces.take();
            if !ok {
                text.push(super::handle::top_string(self.l));
            }
            ffi::lua_settop(self.l, top);
            match result {
                Some(v) => Ok(v),
                None => Err(text),
            }
        };
        let depth = &self.data().no_action;
        depth.set(depth.get() - 1);
        outcome
    }

    /// Replaces argument `idx` with an object, which keeps it from being collected while the native runs, also across a
    /// `Flow::YieldThen`. Call it before pushing results.
    pub fn replace_argument(&mut self, idx: i32, h: &ObjHandle) {
        if !self.reserve_slots(2) {
            return;
        }
        // SAFETY: valid state; two slots were reserved, and the one value pushed is popped into the argument's slot.
        unsafe {
            push_object_raw(self.l, self.data().weak_table, h);
            ffi::lua_copy(self.l, -1, idx);
            ffi::lua_settop(self.l, -2);
        }
    }

    /// Pushes an object's userdata (or nil if it has no reference) as a result.
    /// Upstream: `interpreter::pushobject` from a native function.
    pub fn push_object(&mut self, h: &ObjHandle) {
        if !self.reserve_slots(2) {
            return;
        }
        let weak_table = self.data().weak_table;
        // SAFETY: valid state; two stack slots were reserved and exactly one value is left.
        unsafe {
            if h.strong != 0 {
                ffi::lua_rawgeti(self.l, ffi::LUA_REGISTRYINDEX, i64::from(h.strong));
            } else if h.weak != 0 {
                ffi::lua_rawgeti(self.l, ffi::LUA_REGISTRYINDEX, i64::from(weak_table));
                ffi::lua_rawgeti(self.l, -1, i64::from(h.weak));
                ffi::lua_rotate(self.l, -2, 1);
                ffi::lua_settop(self.l, -2);
            } else {
                ffi::lua_pushnil(self.l);
            }
        }
        self.pushed += 1;
    }
}

/// `__gc` for groups: queue the id so the core can free the group.
/// Upstream: `Group.__gc` (`libgroup.cpp`).
// The signature is fixed by `NativeFn`.
#[allow(clippy::unnecessary_wraps)]
fn group_gc(cx: &mut Cx<'_>) -> Result<super::Flow, super::ScriptError> {
    if let Some(ObjRef::Live(ObjKind::Group, id)) = cx.object(1) {
        cx.data().collected_groups.borrow_mut().push(id);
    }
    Ok(super::Flow::Return)
}

impl State {
    /// Creates the `Card`, `Effect` and `Group` tables (metatables for objects), each with
    /// `__index` pointing at itself, and `Group.__gc`. Script libraries add their functions later.
    ///
    /// # Panics
    /// Never in practice: the table names contain no NUL bytes.
    pub fn install_object_tables(&mut self) {
        for kind in [ObjKind::Card, ObjKind::Effect, ObjKind::Group] {
            let name = CString::new(kind.table_name()).unwrap();
            // SAFETY: valid state; the stack is balanced.
            unsafe {
                ffi::lua_createtable(self.l, 0, 4);
                ffi::lua_pushvalue(self.l, -1);
                ffi::lua_setfield(self.l, -2, c"__index".as_ptr());
                ffi::lua_setglobal(self.l, name.as_ptr());
            }
        }
        self.add_native_to_table("Group", "__gc", group_gc);
    }

    /// Creates the userdata for an object. Strong objects are anchored in the registry; weak ones
    /// (groups) in the weak-valued table, so Lua may collect them once unpinned.
    ///
    /// Upstream: `interpreter::register_obj`, which `interpreter::register_effect` (strong) and
    /// `interpreter::register_group` (weak) call.
    ///
    /// # Panics
    /// Never in practice: the table names contain no NUL bytes.
    pub fn register_object(&mut self, kind: ObjKind, id: u32, weak: bool) -> ObjHandle {
        let weak_table = self.data.weak_table;
        // SAFETY: valid state owned by `self`.
        unsafe { register_raw(self.l, weak_table, kind, id, weak) }
    }

    /// Stores an object's userdata in a global variable.
    ///
    /// # Panics
    /// Panics if `name` contains a NUL byte.
    pub fn set_global_object(&mut self, name: &str, h: &ObjHandle) {
        let cname = CString::new(name).expect("no NUL in global name");
        self.push_object(h);
        // SAFETY: valid state; the object (or nil) is on top and `lua_setglobal` pops it.
        unsafe { ffi::setglobal_p(self.l, cname.as_ptr()) };
    }

    /// Pushes an object's userdata (strong if available, else via the weak table), or nil.
    /// Upstream: `interpreter::pushobject`.
    pub fn push_object(&mut self, h: &ObjHandle) {
        let weak_table = self.data.weak_table;
        // SAFETY: valid state owned by `self`; exactly one value is pushed.
        unsafe { push_object_raw(self.l, weak_table, h) }
    }

    /// Adds a core-side owner; pins a weak object with a strong reference on the first one (upstream
    /// `interpreter::strong_from_weak_ref`, which pushes the weak entry with `interpreter::push_weak_ref`).
    /// Upstream: `lua_obj::incr_ref`.
    pub fn pin(&mut self, h: &mut ObjHandle) {
        if h.strong == 0 {
            self.push_object(h);
            // SAFETY: the object is on top of the stack; luaL_ref pops it.
            h.strong = unsafe { ffi::luaL_ref(self.l, ffi::LUA_REGISTRYINDEX) };
        }
        h.pins += 1;
    }

    /// Removes a core-side owner; releases the strong reference after the last one.
    /// Upstream: `lua_obj::decr_ref`.
    pub fn unpin(&mut self, h: &mut ObjHandle) {
        h.pins = h.pins.saturating_sub(1);
        if h.pins == 0 && h.strong != 0 {
            // SAFETY: `strong` came from luaL_ref on the registry.
            unsafe { ffi::luaL_unref(self.l, ffi::LUA_REGISTRYINDEX, h.strong) };
            h.strong = 0;
        }
    }

    /// Marks the object deleted in its userdata (scripts still holding it see `Deleted`) and
    /// drops the strong reference. Upstream: `remove_object` / `unregister_effect`.
    pub fn delete_object(&mut self, h: &mut ObjHandle) {
        if h.strong == 0 {
            return;
        }
        // SAFETY: valid state; the registry slot holds one of our userdata.
        unsafe {
            ffi::lua_rawgeti(self.l, ffi::LUA_REGISTRYINDEX, i64::from(h.strong));
            let p = ffi::lua_touserdata(self.l, -1);
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(
                    encode(ObjRef::Deleted).as_ptr(),
                    p.cast::<u8>(),
                    PAYLOAD,
                );
            }
            ffi::lua_settop(self.l, -2);
            ffi::luaL_unref(self.l, ffi::LUA_REGISTRYINDEX, h.strong);
        }
        h.strong = 0;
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

    fn add_native_to_table(&mut self, table: &str, field: &str, f: super::NativeFn) {
        let (t, k) = (CString::new(table).unwrap(), CString::new(field).unwrap());
        // SAFETY: valid state; balanced stack.
        unsafe {
            ffi::lua_getglobal(self.l, t.as_ptr());
            ffi::lua_pushlightuserdata(self.l, f as *mut c_void);
            ffi::lua_pushcclosure(self.l, super::native::trampoline, 1);
            ffi::lua_setfield(self.l, -2, k.as_ptr());
            ffi::lua_settop(self.l, -2);
        }
    }

    pub(super) fn create_weak_table(&mut self) -> i32 {
        // SAFETY: valid state; builds `{}` with metatable `{__mode = "v"}` and anchors it.
        unsafe {
            ffi::lua_createtable(self.l, 0, 0);
            ffi::lua_createtable(self.l, 0, 1);
            ffi::lua_pushlstring(self.l, c"v".as_ptr(), 1);
            ffi::lua_setfield(self.l, -2, c"__mode".as_ptr());
            ffi::lua_setmetatable(self.l, -2);
            ffi::luaL_ref(self.l, ffi::LUA_REGISTRYINDEX)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Flow, ScriptError, State};
    use super::*;

    /// `probe(obj)` returns (kind code, id): 0 = not an object, 1..3 = card/effect/group, 4 = deleted.
    fn probe(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        let (code, id) = match cx.object(1) {
            None => (0, 0),
            Some(ObjRef::Live(ObjKind::Card, id)) => (1, id),
            Some(ObjRef::Live(ObjKind::Effect, id)) => (2, id),
            Some(ObjRef::Live(ObjKind::Group, id)) => (3, id),
            Some(ObjRef::Deleted) => (4, 0),
        };
        cx.push_integer(code);
        cx.push_integer(i64::from(id));
        Ok(Flow::Return)
    }

    fn set_global_object(s: &mut State, name: &str, h: &ObjHandle) {
        s.push_object(h);
        // SAFETY: test-only; the object is on top of the stack and `setglobal` pops it.
        unsafe { ffi::lua_setglobal(s.l, CString::new(name).unwrap().as_ptr()) };
    }

    fn fresh() -> State {
        let mut s = State::new();
        s.install_object_tables();
        s.register("probe", probe);
        s
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn objects_round_trip_through_lua() {
        let mut s = fresh();
        let card = s.register_object(ObjKind::Card, 42, false);
        let eff = s.register_object(ObjKind::Effect, 7, false);
        set_global_object(&mut s, "c", &card);
        set_global_object(&mut s, "e", &eff);
        // foreign userdata: one of a different size, one of our size but without our magic
        // SAFETY: test-only; creates two userdata and stores them as globals.
        unsafe {
            for (name, size) in [(c"foreign_small", 4usize), (c"foreign_same_size", PAYLOAD)] {
                let p = ffi::lua_newuserdatauv(s.l, size, 0);
                std::ptr::write_bytes(p.cast::<u8>(), 0xAB, size);
                ffi::lua_setglobal(s.l, name.as_ptr());
            }
        }
        s.exec(b"k1, i1 = probe(c); k2, i2 = probe(e); k3 = probe(5); k4 = probe(foreign_small); k5 = probe(foreign_same_size)", "=t").unwrap();
        let g = |s: &mut State, n| s.global_integer(n);
        assert_eq!((g(&mut s, "k1"), g(&mut s, "i1")), (Some(1), Some(42)));
        assert_eq!((g(&mut s, "k2"), g(&mut s, "i2")), (Some(2), Some(7)));
        // numbers and foreign userdata (a file handle) are never mistaken for objects
        assert_eq!(
            (g(&mut s, "k3"), g(&mut s, "k4"), g(&mut s, "k5")),
            (Some(0), Some(0), Some(0))
        );
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn deleted_objects_are_visible_to_scripts_that_kept_them() {
        let mut s = fresh();
        let mut eff = s.register_object(ObjKind::Effect, 7, false);
        set_global_object(&mut s, "e", &eff);
        s.delete_object(&mut eff);
        assert_eq!(eff.strong, 0);
        s.exec(b"k = probe(e)", "=t").unwrap();
        assert_eq!(s.global_integer("k"), Some(4));
        // and the core can no longer push it
        s.push_object(&eff);
        // SAFETY: test-only stack inspection.
        let is_nil = unsafe { ffi::lua_type(s.l, -1) == ffi::LUA_TNIL };
        assert!(is_nil);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn unpinned_groups_are_collected_and_reported() {
        let mut s = fresh();
        let g = s.register_object(ObjKind::Group, 99, true);
        assert_eq!((g.strong, g.pins), (0, 0));
        s.collect(true);
        assert_eq!(
            s.handle().take_collected_groups(),
            vec![99],
            "weak group with no owner must be collected"
        );
        // after collection the weak slot is empty
        s.push_object(&g);
        // SAFETY: test-only stack inspection.
        assert!(unsafe { ffi::lua_type(s.l, -1) == ffi::LUA_TNIL });
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn pinned_groups_survive_collection_until_unpinned() {
        let mut s = fresh();
        let mut g = s.register_object(ObjKind::Group, 5, true);
        s.pin(&mut g);
        s.pin(&mut g);
        assert_eq!(g.pins, 2);
        s.collect(true);
        assert!(s.handle().take_collected_groups().is_empty());
        s.unpin(&mut g);
        s.collect(true);
        assert!(
            s.handle().take_collected_groups().is_empty(),
            "still pinned once"
        );
        s.unpin(&mut g);
        assert_eq!(g.strong, 0);
        s.collect(true);
        assert_eq!(s.handle().take_collected_groups(), vec![5]);
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn script_held_groups_survive_without_pins() {
        let mut s = fresh();
        let g = s.register_object(ObjKind::Group, 3, true);
        set_global_object(&mut s, "held", &g);
        s.collect(true);
        assert!(
            s.handle().take_collected_groups().is_empty(),
            "a global keeps the group alive"
        );
        s.exec(b"held = nil", "=t").unwrap();
        s.collect(true);
        assert_eq!(s.handle().take_collected_groups(), vec![3]);
    }

    thread_local! {
        static CLOSE_GC_TOUCHES: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    fn touch(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        // reads and writes the shared data: would be a use-after-free if it were already freed
        cx.data().collected_groups.borrow_mut().push(1);
        CLOSE_GC_TOUCHES.with(|c| c.set(c.get() + 1));
        Ok(Flow::Return)
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn natives_called_from_gc_during_close_see_live_shared_data() {
        {
            let mut s = fresh();
            s.register("touch", touch);
            let g = s.register_object(ObjKind::Group, 11, true);
            set_global_object(&mut s, "held", &g);
            s.exec(
                b"holder = setmetatable({}, { __gc = function() touch() end })",
                "=t",
            )
            .unwrap();
        } // lua_close runs both `Group.__gc` and the Lua finalizer here
        assert_eq!(CLOSE_GC_TOUCHES.with(std::cell::Cell::get), 1);
    }
}
