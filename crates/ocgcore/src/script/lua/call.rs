//! Calling Lua functions held in the registry from the core. Upstream:
//! `interpreter::call_function`, `get_function_value`.

use super::{ffi, ObjHandle, State};

/// An argument for [`State::call_value_function`]. Upstream: `LuaParam`.
#[derive(Debug, Clone, Copy)]
pub enum Param<'a> {
    /// An integer.
    Int(i64),
    /// A boolean.
    Bool(bool),
    /// A script object (nil if the handle holds no reference).
    Object(&'a ObjHandle),
}

const LUA_MULTRET: i32 = -1;

impl State {
    /// Calls the function stored under registry reference `function` with `params` and converts
    /// every result like `lua_get<lua_Integer, 0>`, except that a boolean gives 0 or 1. Actions
    /// are forbidden while it runs. Errors go to `log` and give `None`.
    ///
    /// Upstream: `interpreter::get_function_value(function, n, std::vector&)`.
    pub fn call_value_function(&mut self, function: i32, params: &[Param<'_>], log: &mut dyn FnMut(&str)) -> Option<Vec<i64>> {
        if function == 0 {
            log("\"CallFunction\": attempt to call a null function.");
            return None;
        }
        let needed = i32::try_from(params.len()).unwrap_or(i32::MAX).saturating_add(4);
        // SAFETY: valid state; stack space is checked once up front, every push below stays
        // within it, and the stack is restored to its entry height on every path.
        unsafe {
            if ffi::lua_checkstack(self.l, needed) == 0 {
                log("stack overflow");
                return None;
            }
            let top = ffi::lua_gettop(self.l);
            ffi::lua_rawgeti(self.l, ffi::LUA_REGISTRYINDEX, i64::from(function));
            if ffi::lua_type(self.l, -1) != ffi::LUA_TFUNCTION {
                ffi::lua_settop(self.l, top);
                log("\"CallFunction\": attempt to call an error function");
                return None;
            }
            for p in params {
                match *p {
                    Param::Int(v) => ffi::lua_pushinteger(self.l, v),
                    Param::Bool(b) => ffi::lua_pushboolean(self.l, i32::from(b)),
                    Param::Object(h) => self.push_object(h),
                }
            }
            let depth = &self.data.no_action;
            depth.set(depth.get() + 1);
            let ok = ffi::lua_pcallk(self.l, i32::try_from(params.len()).unwrap_or(0), LUA_MULTRET, 0, 0, None) == ffi::LUA_OK;
            let depth = &self.data.no_action;
            depth.set(depth.get() - 1);
            if !ok {
                let msg = self.top_string();
                log(&msg);
                ffi::lua_settop(self.l, top);
                return None;
            }
            let mut out = Vec::new();
            for idx in top + 1..=ffi::lua_gettop(self.l) {
                out.push(if ffi::lua_type(self.l, idx) == ffi::LUA_TBOOLEAN {
                    i64::from(ffi::lua_toboolean(self.l, idx) != 0)
                } else if ffi::lua_type(self.l, idx) == ffi::LUA_TNUMBER {
                    if ffi::lua_isinteger(self.l, idx) != 0 {
                        ffi::lua_tointegerx(self.l, idx, std::ptr::null_mut())
                    } else {
                        #[allow(clippy::cast_possible_truncation)]
                        {
                            ffi::lua_tonumberx(self.l, idx, std::ptr::null_mut()).round() as i64
                        }
                    }
                } else {
                    0
                });
            }
            ffi::lua_settop(self.l, top);
            Some(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_functions_are_called_with_params_and_all_results_are_converted() {
        let mut s = State::new();
        assert!(s.load_script(b"function f(a, b, c) return a + b, c, 2.5, 'x', nil end; function g() error('bad') end", "=t", &mut |_| {}));
        let mut refs = [0; 2];
        for (i, name) in ["f", "g"].iter().enumerate() {
            let mut r = 0;
            s.exec(format!("R{i} = {name}").as_bytes(), "=t").unwrap();
            let _ = &mut r;
            refs[i] = s.registry_ref_of_global(&format!("R{i}"));
        }
        let mut log = Vec::new();
        let got = s.call_value_function(refs[0], &[Param::Int(2), Param::Int(3), Param::Bool(true)], &mut |m| log.push(m.to_owned()));
        assert_eq!(got, Some(vec![5, 1, 3, 0, 0]));
        assert!(s.call_value_function(refs[1], &[], &mut |m| log.push(m.to_owned())).is_none());
        assert!(s.call_value_function(0, &[], &mut |m| log.push(m.to_owned())).is_none());
        assert!(log[0].contains("bad") && log[1].contains("null function"), "{log:?}");
        assert_eq!(s.stack_size(), 0);
    }
}
