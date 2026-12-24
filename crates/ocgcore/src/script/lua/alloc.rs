//! The allocator the embedded Lua runs on, and the rule for an allocation failure.
//!
//! Upstream (`luaL_newstate`) uses `l_alloc` over `realloc` / `free`, which returns NULL on failure, and a panic function that prints
//! `PANIC: unprotected error in call to Lua API (...)` and returns, after which Lua calls `abort()`. So an out-of-memory error in
//! Lua code under a protected call (`pcall(string.rep, 'x', 1 << 40)`) is an ordinary error value, `not enough memory`, and in
//! unprotected core code it aborts the process.
//!
//! Rust adds one case that does not exist in upstream: a *native function* (a Rust frame owning values) runs under the script's
//! protected call, so a failing Lua API call it makes (`lua_pushlstring`, a table store, ...) would `longjmp` over that frame
//! (skipping its destructors). [`alloc`] therefore aborts, with a message, when an allocation fails while a native function is
//! running ([`NATIVE`]); every protected call the core makes itself ([`Protected`]) lifts the rule for its extent, because Lua
//! catches the error inside it, and Lua code anywhere else behaves exactly as upstream. Differences from upstream, all in the
//! failing path only: an allocation failure inside a native (and in a `__gc` finalizer's native) aborts instead of being a
//! catchable `not enough memory`, and it aborts without first running Lua's emergency full collection.
//!
//! The state also counts its bytes so that tests can give it a limit ([`super::State::with_memory_limit`]).

use std::cell::Cell;
use std::ffi::c_void;

/// The heap Lua's blocks come from: mimalloc with the `mimalloc` feature (not on wasm), the C library's otherwise. Both
/// follow `realloc` / `free` semantics (a NULL `ptr` allocates, `free(NULL)` is a no-op), which is all `l_alloc` needs.
#[cfg(all(feature = "mimalloc", not(target_arch = "wasm32")))]
use libmimalloc_sys::{mi_free as free, mi_malloc as malloc, mi_realloc as realloc};

#[cfg(not(all(feature = "mimalloc", not(target_arch = "wasm32"))))]
unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn realloc(ptr: *mut c_void, size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
}

/// The allocator signature of `lua_Alloc`.
pub type LuaAlloc = unsafe extern "C-unwind" fn(
    ud: *mut c_void,
    ptr: *mut c_void,
    osize: usize,
    nsize: usize,
) -> *mut c_void;

/// Per-state allocator data (the `ud` pointer). Owned by the `State`, which outlives `lua_close`.
pub struct AllocState {
    used: Cell<usize>,
    limit: usize,
    /// False while the state is being created: the blocks `lua_newstate` makes are not counted and not limited, as in
    /// upstream, whose limit-less `l_alloc` the oracle's memory-limit tests mirror.
    counting: Cell<bool>,
}

impl AllocState {
    /// An allocator that fails once `limit` bytes are live (`usize::MAX`: only the system limit).
    pub fn new(limit: usize) -> Box<Self> {
        Box::new(Self {
            used: Cell::new(0),
            limit,
            counting: Cell::new(false),
        })
    }

    /// Starts counting (and limiting) bytes; called once the state exists.
    pub fn start_counting(&self) {
        self.counting.set(true);
    }

    /// Bytes Lua currently holds.
    pub fn used(&self) -> usize {
        self.used.get()
    }
}

thread_local! {
    /// True while a native (Rust) function runs and no protected call opened inside it is active.
    static NATIVE: Cell<bool> = const { Cell::new(false) };
}

/// Marks the extent of a native function call; restores the previous mark on drop.
pub struct InNative(bool);

impl InNative {
    /// Enters a native function.
    pub fn enter() -> Self {
        Self(NATIVE.replace(true))
    }
}

impl Drop for InNative {
    fn drop(&mut self) {
        NATIVE.set(self.0);
    }
}

/// Marks the extent of a protected call made by the core (or a load / close): Lua recovers from an allocation failure inside it.
pub struct Protected(bool);

impl Protected {
    /// Enters a protected region.
    pub fn enter() -> Self {
        Self(NATIVE.replace(false))
    }
}

impl Drop for Protected {
    fn drop(&mut self) {
        NATIVE.set(self.0);
    }
}

/// The `lua_Alloc` function: `l_alloc` plus the byte counter and the native-frame rule.
///
/// # Safety
/// Called by Lua only, with `ud` the [`AllocState`] pointer given to `lua_newstate`.
pub unsafe extern "C-unwind" fn alloc(
    ud: *mut c_void,
    ptr: *mut c_void,
    osize: usize,
    nsize: usize,
) -> *mut c_void {
    // SAFETY: `ud` is the `AllocState` the `State` keeps alive until after `lua_close`.
    let st = unsafe { &*ud.cast::<AllocState>() };
    // for a NULL `ptr`, `osize` is a type tag, not a size
    let old = if ptr.is_null() { 0 } else { osize };
    if !st.counting.get() {
        // SAFETY: as below; the block is neither counted nor limited while the state is created.
        return if nsize == 0 {
            unsafe { free(ptr) };
            std::ptr::null_mut()
        } else {
            unsafe { realloc(ptr, nsize) }
        };
    }
    if nsize == 0 {
        // SAFETY: `ptr` is NULL or a block this allocator returned.
        unsafe { free(ptr) };
        st.used.set(st.used.get().saturating_sub(old));
        return std::ptr::null_mut();
    }
    let within = nsize <= old
        || st
            .used
            .get()
            .checked_add(nsize - old)
            .is_some_and(|total| total <= st.limit);
    // SAFETY: as above.
    let block = if within {
        if ptr.is_null() {
            unsafe { malloc(nsize) }
        } else {
            unsafe { realloc(ptr, nsize) }
        }
    } else {
        std::ptr::null_mut()
    };
    if block.is_null() {
        if NATIVE.get() {
            eprintln!("PANIC: out of memory in Lua while a native function was running (cannot raise across Rust frames)");
            std::process::abort();
        }
        return block;
    }
    st.used.set(st.used.get() - old + nsize);
    block
}
