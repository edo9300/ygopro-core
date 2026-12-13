//! Loading scripts and card class tables.
//!
//! Upstream: `interpreter::load_script`, `interpreter::load_card_script`.

use super::{ffi, State};
use std::ffi::{CStr, CString};

impl State {
    pub(super) fn top_string(&mut self) -> String {
        // SAFETY: valid state; the value on top is read and not retained.
        unsafe {
            let p = ffi::lua_tolstring(self.l, -1, std::ptr::null_mut());
            if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
        }
    }

    pub(super) fn pop(&mut self, n: i32) {
        // SAFETY: valid state; callers only pop what they pushed.
        unsafe { ffi::lua_settop(self.l, -n - 1) };
    }

    /// Compiles and runs a script with `no_action` raised. On failure the error text goes to
    /// `log` and `false` is returned.
    ///
    /// Upstream: `interpreter::load_script`.
    pub fn load_script(&mut self, source: &[u8], name: &str, log: &mut dyn FnMut(&str)) -> bool {
        let cname = CString::new(name).unwrap_or_default();
        let depth = &self.data.no_action;
        depth.set(depth.get() + 1);
        // SAFETY: valid state; buffers outlive the calls; errors are caught by the protected call.
        let _balanced = unsafe { super::balance::Balanced::new(self.l, "State::load_script") };
        let ok = unsafe {
            ffi::luaL_loadbufferx(self.l, source.as_ptr().cast(), source.len(), cname.as_ptr(), std::ptr::null()) == ffi::LUA_OK
                && ffi::lua_pcallk(self.l, 0, 0, 0, 0, None) == ffi::LUA_OK
        };
        if !ok {
            let msg = self.top_string();
            log(&msg);
            self.pop(1);
        }
        let depth = &self.data.no_action;
        depth.set(depth.get() - 1);
        ok
    }

    /// Ensures the class table `c<code>` exists and leaves it on the stack (+1), loading
    /// `c<code>.lua` through `read` the first time. Returns whether the script is available.
    ///
    /// While `read` runs, `self_code` and `self_table` are set for the script to use, and
    /// both are cleared afterwards. The table gets `__tostring = Debug.CardToStringWrapper`,
    /// metatable `Card`, and `__index` pointing at itself.
    ///
    /// Upstream: `interpreter::load_card_script`.
    ///
    /// # Panics
    /// Never in practice: the generated global names contain no NUL bytes.
    pub fn load_card_script(&mut self, code: u32, read: &mut dyn FnMut(&mut State, &str) -> bool) -> bool {
        let class = CString::new(format!("c{code}")).unwrap();
        // SAFETY: valid state throughout; every push below is matched as annotated.
        unsafe {
            ffi::getglobal_p(self.l, class.as_ptr());
            if ffi::lua_type(self.l, -1) != ffi::LUA_TNIL {
                return true;
            }
            self.pop(1);
            ffi::lua_pushinteger(self.l, i64::from(code));
            ffi::setglobal_p(self.l, c"self_code".as_ptr());
            // cXXXX = { __tostring = Debug.CardToStringWrapper }
            ffi::lua_createtable(self.l, 0, 0);
            ffi::lua_pushlstring(self.l, c"__tostring".as_ptr(), 10);
            ffi::getglobal_p(self.l, c"Debug".as_ptr());
            if ffi::lua_type(self.l, -1) == ffi::LUA_TTABLE {
                ffi::lua_pushlstring(self.l, c"CardToStringWrapper".as_ptr(), 19);
                ffi::lua_rawget(self.l, -2);
                ffi::lua_rotate(self.l, -2, 1);
                self.pop(1);
            } else {
                // The Debug library is not installed (yet): behave as if the field were nil.
                self.pop(1);
                ffi::lua_pushnil(self.l);
            }
            ffi::lua_rawset(self.l, -3);
            // The table stays on the stack (instead of being read back from the global, as upstream does) so that a
            // global that cannot be assigned (a raising `__newindex` on `_G`) cannot leave `rawset` below a nil.
            ffi::lua_pushvalue(self.l, -1);
            if !ffi::setglobal_p(self.l, class.as_ptr()) {
                self.pop(1);
                ffi::lua_pushnil(self.l);
                ffi::lua_pushnil(self.l);
                ffi::setglobal_p(self.l, c"self_code".as_ptr());
                return false;
            }
            // setmetatable(cXXXX, Card); rawset(cXXXX, "__index", cXXXX)
            ffi::getglobal_p(self.l, c"Card".as_ptr());
            ffi::set_metatable_checked(self.l, -2);
            ffi::lua_pushlstring(self.l, c"__index".as_ptr(), 7);
            ffi::lua_pushvalue(self.l, -2);
            ffi::lua_rawset(self.l, -3);
            // self_table = cXXXX
            ffi::lua_pushvalue(self.l, -1);
            ffi::setglobal_p(self.l, c"self_table".as_ptr());
        }
        let res = read(self, &format!("c{code}.lua"));
        // SAFETY: valid state; clears the two globals set above.
        unsafe {
            ffi::lua_pushnil(self.l);
            ffi::setglobal_p(self.l, c"self_table".as_ptr());
            ffi::lua_pushnil(self.l);
            ffi::setglobal_p(self.l, c"self_code".as_ptr());
        }
        res
    }

    /// Gives a card's userdata the class table `c<code>` as its metatable, loading the class
    /// first (see [`State::load_card_script`]). Upstream: the first half of
    /// `interpreter::register_card`.
    pub fn attach_card_class(&mut self, card: &super::ObjHandle, code: u32, read: &mut dyn FnMut(&mut State, &str) -> bool) -> bool {
        self.push_object(card);
        let ok = self.load_card_script(code, read);
        // SAFETY: valid state; the stack is [.., userdata, class]; `setmetatable` pops the class.
        unsafe {
            ffi::set_metatable_checked(self.l, -2);
        }
        self.pop(1);
        ok
    }

    /// Calls `<card>.<name>(card)` as the card's own function, with actions forbidden while it
    /// runs. A missing function is reported only when `forced`; a failing call logs the error.
    /// Upstream: `interpreter::call_card_function` with the card as its only parameter.
    pub fn call_card_function(&mut self, card: &super::ObjHandle, code: u32, name: &str, forced: bool, log: &mut dyn FnMut(&str)) -> bool {
        let cname = CString::new(name).unwrap_or_default();
        // SAFETY: valid state; every path leaves the stack as it found it (see each branch).
        unsafe {
            let _balanced = super::balance::Balanced::new(self.l, "State::call_card_function");
            if ffi::lua_checkstack(self.l, 8) == 0 {
                return false;
            }
            self.push_object(card); // [card]
            ffi::getfield_p(self.l, -1, cname.as_ptr()); // [card, f]
            if ffi::lua_type(self.l, -1) != ffi::LUA_TFUNCTION {
                self.pop(2);
                if forced {
                    // `ret_fail` prints the stack trace first (empty outside a running native)
                    if let Some(trace) = super::handle::traceback(self.data.current.get().map_or(self.l, std::ptr::NonNull::as_ptr)) {
                        log(&trace);
                    }
                    log(&format!("\"CallCardFunction\"(c{code}.{name}): attempt to call an error function"));
                }
                return false;
            }
            ffi::lua_rotate(self.l, -2, 1); // [f, card]
            let depth = &self.data.no_action;
            depth.set(depth.get() + 1);
            let ok = super::handle::pcall_traced(self.l, 1, 0);
            let depth = &self.data.no_action;
            depth.set(depth.get() - 1);
            if !ok {
                for trace in self.data.traces.take() {
                    log(&trace);
                }
                let msg = self.top_string();
                log(&msg);
                self.pop(1);
            }
            ok
        }
    }

    /// Calls `c<code>.<name>(card)`, loading the class first. Upstream: `interpreter::call_code_function`
    /// with the card as its only parameter (the call runs with actions forbidden).
    pub fn call_code_function(&mut self, card: &super::ObjHandle, code: u32, name: &str, read: &mut dyn FnMut(&mut State, &str) -> bool, log: &mut dyn FnMut(&str)) -> bool {
        let cname = CString::new(name).unwrap_or_default();
        self.load_card_script(code, read);
        // SAFETY: valid state; `load_card_script` left the class on the stack, and every path below removes what it pushed.
        unsafe {
            ffi::getfield_p(self.l, -1, cname.as_ptr());
            if ffi::lua_type(self.l, -1) != ffi::LUA_TFUNCTION {
                self.pop(2);
                log("\"CallCodeFunction\": attempt to call an error function");
                return false;
            }
            ffi::lua_rotate(self.l, -2, 1);
            self.pop(1);
            self.push_object(card);
            let depth = &self.data.no_action;
            depth.set(depth.get() + 1);
            let ok = super::handle::pcall_traced(self.l, 1, 0);
            let depth = &self.data.no_action;
            depth.set(depth.get() - 1);
            if !ok {
                for trace in self.data.traces.take() {
                    log(&trace);
                }
                let msg = self.top_string();
                log(&msg);
                self.pop(1);
            }
            ok
        }
    }

    /// Stores the value of a global in the registry and returns the reference (test helper).
    #[cfg(test)]
    pub(super) fn registry_ref_of_global(&mut self, name: &str) -> i32 {
        let cname = CString::new(name).unwrap();
        // SAFETY: valid state; `luaL_ref` pops the pushed value.
        unsafe {
            ffi::getglobal_p(self.l, cname.as_ptr());
            ffi::luaL_ref(self.l, ffi::LUA_REGISTRYINDEX)
        }
    }

    /// Pops the value `load_card_script` left on the stack.
    pub fn pop_card_table(&mut self) {
        self.pop(1);
    }

    /// Number of values on the Lua stack (for balance checks).
    #[must_use]
    pub fn stack_size(&mut self) -> i32 {
        // SAFETY: valid state.
        unsafe { ffi::lua_gettop(self.l) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> State {
        let mut s = State::new();
        s.install_object_tables();
        s
    }

    #[test]
    #[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]
    fn load_script_logs_errors_and_restores_no_action() {
        let mut s = fresh();
        let mut log = Vec::new();
        assert!(s.load_script(b"x = 1", "=ok", &mut |m| log.push(m.to_owned())));
        assert!(!s.load_script(b"error('bad')", "=probe", &mut |m| log.push(m.to_owned())));
        assert!(!s.load_script(b"x =", "=syn", &mut |m| log.push(m.to_owned())));
        assert_eq!(s.stack_size(), 0, "error values must be popped");
        assert_eq!(log.len(), 2);
        assert!(log[0].starts_with("probe:1:") && log[0].contains("bad"), "{}", log[0]);
        assert!(log[1].starts_with("syn:1:"), "{}", log[1]);
    }

    fn guarded(cx: &mut super::super::Cx<'_>) -> Result<super::super::Flow, super::super::ScriptError> {
        cx.check_action_permission()?;
        cx.push_integer(1);
        Ok(super::super::Flow::Return)
    }

    #[test]
    #[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]
    fn actions_are_forbidden_only_while_a_script_is_loading() {
        let mut s = fresh();
        s.register("guarded", guarded);
        let mut log = Vec::new();
        // during load_script the guard fires, with the C++ message and position prefix
        assert!(!s.load_script(b"guarded()", "=probe", &mut |m| log.push(m.to_owned())));
        assert_eq!(log, vec!["probe:1: Action is not allowed here.".to_owned()]);
        // the counter was restored even though the load failed, so normal execution works
        s.exec(b"v = guarded()", "=t").unwrap();
        assert_eq!(s.global_integer("v"), Some(1));
        // and a successful load restores it too
        assert!(s.load_script(b"w = 1", "=t", &mut |_| {}));
        s.exec(b"v = guarded()", "=t").unwrap();
    }

    #[test]
    #[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]
    fn card_class_table_is_built_and_cached() {
        let mut s = fresh();
        let mut reads = Vec::new();
        let mut read = |st: &mut State, name: &str| -> bool {
            reads.push(name.to_owned());
            // the script sees self_code / self_table and defines a method on its class
            st.load_script(b"function self_table.hello() return self_code end; seen = self_code", "=c123", &mut |_| {})
        };
        assert!(s.load_card_script(123, &mut read));
        s.pop_card_table();
        s.exec(b"r = c123.hello; v = (self_code == nil and self_table == nil) and 1 or 0", "=t").unwrap();
        assert_eq!(s.global_integer("seen"), Some(123));
        assert_eq!(s.global_integer("v"), Some(1), "self_code/self_table must be cleared afterwards");
        // __index points at itself and the metatable is Card
        s.exec(b"i = (c123.__index == c123) and 1 or 0; m = (getmetatable(c123) == Card) and 1 or 0", "=t").unwrap();
        assert_eq!((s.global_integer("i"), s.global_integer("m")), (Some(1), Some(1)));
        // second load does not read again and leaves one value on the stack
        let before = s.stack_size();
        assert!(s.load_card_script(123, &mut read));
        assert_eq!(s.stack_size(), before + 1);
        s.pop_card_table();
        assert_eq!(reads, vec!["c123.lua".to_owned()]);
    }

    #[test]
    #[cfg_attr(miri, ignore = "creates a Lua state: Miri cannot execute the C Lua library")]
    fn failed_card_script_still_creates_the_class_and_reports_failure() {
        let mut s = fresh();
        let mut read = |_: &mut State, _: &str| false;
        assert!(!s.load_card_script(77, &mut read));
        s.pop_card_table();
        s.exec(b"t = (type(c77) == 'table') and 1 or 0", "=t").unwrap();
        assert_eq!(s.global_integer("t"), Some(1));
    }
}
