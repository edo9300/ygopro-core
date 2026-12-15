//! Script argument conversion, matching `scriptlib.h` (`lua_get`, `check_param`).
//!
//! Upstream: `scriptlib::lua_get<T>`, `scriptlib::check_param`,
//! `scriptlib::get_lua_type_name`, `scriptlib::check_param_count`.

use super::{ffi, Cx, ScriptError};

/// Integer types a script argument can be converted to. Conversion truncates
/// exactly like the C++ `static_cast` from `lua_Integer`.
pub trait FromLuaInt: Sized + Copy {
    /// Truncating conversion from Lua's 64-bit integer.
    fn from_lua_int(v: i64) -> Self;
}

macro_rules! impl_from_lua_int {
    ($($t:ty),*) => {$(
        impl FromLuaInt for $t {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            fn from_lua_int(v: i64) -> Self {
                v as $t
            }
        }
    )*};
}
impl_from_lua_int!(i8, i16, i32, i64, u8, u16, u32, u64);

impl Cx<'_> {
    fn raw_type(&self, idx: i32) -> i32 {
        // SAFETY: valid state; `lua_type` accepts any acceptable or non-valid index.
        unsafe { ffi::lua_type(self.l, idx) }
    }

    /// The type name used in parameter errors. Upstream: `get_lua_type_name`.
    ///
    /// Userdata that is not a script object is `"unknown"`.
    #[must_use]
    pub fn type_name(&self, idx: i32) -> &'static str {
        match self.raw_type(idx) {
            ffi::LUA_TFUNCTION => "Function",
            ffi::LUA_TSTRING => "String",
            ffi::LUA_TNUMBER => "Int",
            ffi::LUA_TBOOLEAN => "boolean",
            ffi::LUA_TTABLE => "table",
            ffi::LUA_TNIL | ffi::LUA_TNONE => "nil",
            ffi::LUA_TUSERDATA => match self.object(idx) {
                Some(super::ObjRef::Live(kind, _)) => kind.table_name(),
                Some(super::ObjRef::Deleted) => "Deleted",
                None => "unknown",
            },
            _ => "unknown",
        }
    }

    /// Fails unless at least `count` arguments were passed. Upstream: `check_param_count`.
    ///
    /// # Errors
    /// `"{count} Parameters are needed."`
    pub fn check_count(&self, count: i32) -> Result<(), ScriptError> {
        if self.arg_count() < count {
            return Err(ScriptError::new(format!("{count} Parameters are needed.")));
        }
        Ok(())
    }

    /// A "Parameter N should be T" error for callers outside the script layer.
    #[must_use]
    pub fn param_error_for(&self, idx: i32, expected: &str) -> ScriptError {
        self.param_error(idx, expected)
    }

    pub(super) fn param_error(&self, idx: i32, expected: &str) -> ScriptError {
        ScriptError::new(format!(
            "Parameter {idx} should be \"{expected}\" but is \"{}\".",
            self.type_name(idx)
        ))
    }

    /// Reads a number argument if it is one: integers as-is, floats rounded half away from zero.
    fn number(&self, idx: i32) -> Option<i64> {
        if self.raw_type(idx) != ffi::LUA_TNUMBER {
            return None; // strings are NOT coerced
        }
        // SAFETY: valid state; the index holds a number.
        unsafe {
            if ffi::lua_isinteger(self.l, idx) != 0 {
                return Some(ffi::lua_tointegerx(self.l, idx, std::ptr::null_mut()));
            }
            // `as` saturates and maps NaN to 0; the C++ is undefined there.
            #[allow(clippy::cast_possible_truncation)]
            Some(ffi::lua_tonumberx(self.l, idx, std::ptr::null_mut()).round() as i64)
        }
    }

    /// Required integer argument. Upstream: `lua_get<T>(L, idx)` for integral `T`.
    ///
    /// # Errors
    /// `Parameter N should be "Int" but is "...".`
    pub fn int<T: FromLuaInt>(&self, idx: i32) -> Result<T, ScriptError> {
        self.number(idx)
            .map(T::from_lua_int)
            .ok_or_else(|| self.param_error(idx, "Int"))
    }

    /// Optional integer argument that has no default: `None` for a missing or non-number value. Builds no error text.
    #[must_use]
    pub fn int_opt<T: FromLuaInt>(&self, idx: i32) -> Option<T> {
        self.number(idx).map(T::from_lua_int)
    }

    /// Optional integer argument: a missing or non-number value gives `default`.
    /// Upstream: `lua_get<T>(L, idx, def)`.
    #[must_use]
    pub fn int_or<T: FromLuaInt>(&self, idx: i32, default: T) -> T {
        self.number(idx).map_or(default, T::from_lua_int)
    }

    /// Required boolean argument: anything but "no value" is accepted, by truthiness.
    ///
    /// # Errors
    /// `Parameter N should be "boolean" but is "nil".` when the argument is absent.
    pub fn boolean(&self, idx: i32) -> Result<bool, ScriptError> {
        if self.raw_type(idx) == ffi::LUA_TNONE {
            return Err(self.param_error(idx, "boolean"));
        }
        // SAFETY: valid state.
        Ok(unsafe { ffi::lua_toboolean(self.l, idx) } != 0)
    }

    /// Optional boolean argument: absent gives `default`.
    #[must_use]
    pub fn boolean_or(&self, idx: i32, default: bool) -> bool {
        self.boolean_opt(idx).unwrap_or(default)
    }

    /// Optional boolean argument: `None` when absent. Builds no error text.
    #[must_use]
    pub fn boolean_opt(&self, idx: i32) -> Option<bool> {
        if self.raw_type(idx) == ffi::LUA_TNONE {
            return None;
        }
        // SAFETY: valid state.
        Some(unsafe { ffi::lua_toboolean(self.l, idx) } != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Flow, State};
    use super::*;

    /// Echoes `int::<i8>(1)`, `int::<u8>(1)`, `int::<i32>(1)` so truncation can be inspected.
    fn narrow(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        let a: i8 = cx.int(1)?;
        let b: u8 = cx.int(1)?;
        let c: i32 = cx.int(1)?;
        cx.push_integer(i64::from(a));
        cx.push_integer(i64::from(b));
        cx.push_integer(i64::from(c));
        Ok(Flow::Return)
    }

    fn describe(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        cx.check_count(2)?;
        let n: i32 = cx.int_or(2, -1);
        let b = cx.boolean_or(3, true);
        cx.push_integer(i64::from(n));
        cx.push_integer(i64::from(b));
        Ok(Flow::Return)
    }

    fn need_bool(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
        let b = cx.boolean(1)?;
        cx.push_integer(i64::from(b));
        Ok(Flow::Return)
    }

    fn run(s: &mut State, code: &str) -> Result<(), super::super::LuaError> {
        s.exec(code.as_bytes(), "=t")
    }

    fn err(s: &mut State, code: &str) -> String {
        match run(s, code) {
            Err(super::super::LuaError::Runtime(m)) => m,
            other => panic!("expected runtime error, got {other:?}"),
        }
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn integers_truncate_and_floats_round_half_away_from_zero() {
        let mut s = State::new();
        s.register("narrow", narrow);
        run(&mut s, "a,b,c = narrow(0x1ff)").unwrap();
        assert_eq!(
            (
                s.global_integer("a"),
                s.global_integer("b"),
                s.global_integer("c")
            ),
            (Some(-1), Some(255), Some(511))
        );
        run(&mut s, "a = narrow(2.5)").unwrap();
        assert_eq!(s.global_integer("a"), Some(3));
        run(&mut s, "a = narrow(-2.5)").unwrap();
        assert_eq!(s.global_integer("a"), Some(-3));
        run(&mut s, "a = narrow(2.4)").unwrap();
        assert_eq!(s.global_integer("a"), Some(2));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn strings_are_not_coerced_to_integers() {
        let mut s = State::new();
        s.register("narrow", narrow);
        assert_eq!(
            err(&mut s, "narrow('5')"),
            "t:1: Parameter 1 should be \"Int\" but is \"String\"."
        );
        assert_eq!(
            err(&mut s, "narrow(nil)"),
            "t:1: Parameter 1 should be \"Int\" but is \"nil\"."
        );
        assert_eq!(
            err(&mut s, "narrow({})"),
            "t:1: Parameter 1 should be \"Int\" but is \"table\"."
        );
        assert_eq!(
            err(&mut s, "narrow(print)"),
            "t:1: Parameter 1 should be \"Int\" but is \"Function\"."
        );
        assert_eq!(
            err(&mut s, "narrow()"),
            "t:1: Parameter 1 should be \"Int\" but is \"nil\"."
        );
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn defaults_and_parameter_count() {
        let mut s = State::new();
        s.register("describe", describe);
        assert_eq!(err(&mut s, "describe(1)"), "t:1: 2 Parameters are needed.");
        run(&mut s, "a, b = describe(1, nil)").unwrap();
        assert_eq!(
            (s.global_integer("a"), s.global_integer("b")),
            (Some(-1), Some(1))
        );
        run(&mut s, "a, b = describe(1, 7, false)").unwrap();
        assert_eq!(
            (s.global_integer("a"), s.global_integer("b")),
            (Some(7), Some(0))
        );
        // a non-number where an optional int is expected falls back to the default
        run(&mut s, "a = describe(1, 'x')").unwrap();
        assert_eq!(s.global_integer("a"), Some(-1));
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn booleans_accept_anything_but_missing() {
        let mut s = State::new();
        s.register("need_bool", need_bool);
        run(
            &mut s,
            "a = need_bool(nil); b = need_bool(0); c = need_bool(false)",
        )
        .unwrap();
        assert_eq!(
            (
                s.global_integer("a"),
                s.global_integer("b"),
                s.global_integer("c")
            ),
            (Some(0), Some(1), Some(0))
        );
        assert_eq!(
            err(&mut s, "need_bool()"),
            "t:1: Parameter 1 should be \"boolean\" but is \"nil\"."
        );
    }
}
