//! Calling Lua functions held in the registry from the core. Upstream:
//! `interpreter::call_function`, `get_function_value`.

use super::{ObjHandle, State};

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

impl State {
    /// See [`super::LuaRef::call_value_function`].
    pub fn call_value_function(
        &mut self,
        function: i32,
        params: &[Param<'_>],
        log: &mut dyn FnMut(&str),
    ) -> Option<Vec<i64>> {
        self.handle().call_value_function(function, params, log)
    }

    /// See [`super::LuaRef::call_condition`].
    pub fn call_condition(
        &mut self,
        function: i32,
        params: &[Param<'_>],
        log: &mut dyn FnMut(&str),
    ) -> bool {
        self.handle().call_condition(function, params, log)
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
        let got = s.call_value_function(
            refs[0],
            &[Param::Int(2), Param::Int(3), Param::Bool(true)],
            &mut |m| log.push(m.to_owned()),
        );
        assert_eq!(got, Some(vec![5, 1, 3, 0, 0]));
        assert!(s
            .call_value_function(refs[1], &[], &mut |m| log.push(m.to_owned()))
            .is_none());
        assert!(s
            .call_value_function(0, &[], &mut |m| log.push(m.to_owned()))
            .is_none());
        assert!(
            log[0].starts_with("stack traceback:")
                && log[1].contains("bad")
                && log[2].contains("null function"),
            "{log:?}"
        );
        assert_eq!(s.stack_size(), 0);
    }
}
