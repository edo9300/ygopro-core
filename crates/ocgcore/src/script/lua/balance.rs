//! Debug-only checks that Rust code around the Lua C API leaves the stack as documented.
//!
//! A leaked or over-popped slot is a silent bug in the plain API (the next call just sees a different stack), so in debug
//! builds the entry points assert that the height on exit equals the height on entry. Release builds compile this to
//! nothing.

use super::ffi;

/// Asserts, when dropped, that the stack height of the thread is what it was when the guard was made.
///
/// Only for frames in which nothing raises (every raising call in this module runs under `lua_pcall`), so a `longjmp` never
/// skips the check.
pub(super) struct Balanced {
    #[cfg(debug_assertions)]
    l: *mut ffi::lua_State,
    #[cfg(debug_assertions)]
    top: std::ffi::c_int,
    #[cfg(debug_assertions)]
    what: &'static str,
}

impl Balanced {
    /// Records the height of `l`.
    ///
    /// # Safety
    /// `l` must be a valid Lua thread that stays valid until the guard drops.
    #[inline]
    pub(super) unsafe fn new(l: *mut ffi::lua_State, what: &'static str) -> Self {
        #[cfg(debug_assertions)]
        {
            Self {
                l,
                top: ffi::lua_gettop(l),
                what,
            }
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = (l, what);
            Self {}
        }
    }
}

#[cfg(debug_assertions)]
impl Drop for Balanced {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        // SAFETY: `new` required the thread to outlive the guard.
        let now = unsafe { ffi::lua_gettop(self.l) };
        assert_eq!(
            now, self.top,
            "{}: the Lua stack is unbalanced (entry height {}, exit height {})",
            self.what, self.top, now
        );
    }
}

/// The check `native::run` makes: a native's results are exactly what it pushed, on top of the arguments it was given.
/// Returns the message of a violation.
#[cfg(debug_assertions)]
pub(super) fn native_violation(
    entry: std::ffi::c_int,
    pushed: i32,
    now: std::ffi::c_int,
) -> Option<String> {
    (now != entry + pushed).then(|| format!("internal error: a native function left the Lua stack unbalanced (entry height {entry}, {pushed} results pushed, exit height {now})"))
}
