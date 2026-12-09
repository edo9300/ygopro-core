//! Typed script arguments and results: `FromLua` / `IntoLua`, `Variadic`, and `lua_fn!`.
//!
//! Upstream: `scriptlib::lua_get<T>`, `check_param`, and the `LUA_FUNCTION` registration macros.
//! A script-facing function is an ordinary Rust function
//! `fn name(cx: &mut Cx, a: A, b: B) -> Result<R, ScriptError>`; [`lua_fn!`] wraps it into a
//! [`NativeFn`](super::NativeFn) that extracts the arguments and pushes the result.

use super::{Cx, ScriptError};

/// A value read from a script argument.
pub trait FromLua: Sized {
    /// Reads argument `idx` (1-based).
    ///
    /// # Errors
    /// The parameter error text of the C++ core (`Parameter N should be "..." but is "...".`).
    fn from_lua(cx: &Cx<'_>, idx: i32) -> Result<Self, ScriptError>;
}

/// A value pushed as script results.
pub trait IntoLua {
    /// Pushes the value (zero or more results).
    fn push(self, cx: &mut Cx<'_>);
}

macro_rules! int_impls {
    ($($t:ty),*) => {$(
        impl FromLua for $t {
            fn from_lua(cx: &Cx<'_>, idx: i32) -> Result<Self, ScriptError> {
                cx.int::<$t>(idx)
            }
        }
        impl IntoLua for $t {
            fn push(self, cx: &mut Cx<'_>) {
                cx.push_integer(i64::from(self));
            }
        }
    )*};
}
int_impls!(i8, i16, i32, i64, u8, u16, u32);

impl FromLua for u64 {
    fn from_lua(cx: &Cx<'_>, idx: i32) -> Result<Self, ScriptError> {
        cx.int::<u64>(idx)
    }
}

impl FromLua for bool {
    fn from_lua(cx: &Cx<'_>, idx: i32) -> Result<Self, ScriptError> {
        cx.boolean(idx)
    }
}

impl IntoLua for bool {
    fn push(self, cx: &mut Cx<'_>) {
        cx.push_boolean(self);
    }
}

impl IntoLua for () {
    fn push(self, _: &mut Cx<'_>) {}
}

impl IntoLua for &str {
    fn push(self, cx: &mut Cx<'_>) {
        cx.push_str(self);
    }
}

impl IntoLua for String {
    fn push(self, cx: &mut Cx<'_>) {
        cx.push_str(&self);
    }
}

/// An optional argument: absent, `nil` or of the wrong type gives `None`, exactly like the
/// `lua_get<T>(L, idx, default)` overloads.
impl<T: FromLua> FromLua for Option<T> {
    fn from_lua(cx: &Cx<'_>, idx: i32) -> Result<Self, ScriptError> {
        Ok(T::from_lua(cx, idx).ok())
    }
}

/// `None` is `nil`.
impl<T: IntoLua> IntoLua for Option<T> {
    fn push(self, cx: &mut Cx<'_>) {
        match self {
            Some(v) => v.push(cx),
            None => cx.push_nil(),
        }
    }
}

impl<A: IntoLua, B: IntoLua> IntoLua for (A, B) {
    fn push(self, cx: &mut Cx<'_>) {
        self.0.push(cx);
        self.1.push(cx);
    }
}

impl<A: IntoLua, B: IntoLua, C: IntoLua> IntoLua for (A, B, C) {
    fn push(self, cx: &mut Cx<'_>) {
        self.0.push(cx);
        self.1.push(cx);
        self.2.push(cx);
    }
}

/// All remaining arguments from the position it is declared at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variadic<T>(pub Vec<T>);

impl<T: FromLua> Variadic<T> {
    /// Reads arguments `from..=arg_count`.
    ///
    /// # Errors
    /// The first conversion error.
    pub fn read_from(cx: &Cx<'_>, from: i32) -> Result<Self, ScriptError> {
        (from..=cx.arg_count()).map(|i| T::from_lua(cx, i)).collect::<Result<_, _>>().map(Self)
    }
}

impl<T: IntoLua> IntoLua for Variadic<T> {
    fn push(self, cx: &mut Cx<'_>) {
        for v in self.0 {
            v.push(cx);
        }
    }
}

/// Wraps `fn f(cx: &mut Cx, a: A, b: B, ..) -> Result<R, ScriptError>` into a native function
/// named `$wrapper`: `lua_fn!(wrapper = f(a: A, b: B))`. A trailing `rest: Variadic<T>` takes the
/// remaining arguments.
#[macro_export]
macro_rules! lua_fn {
    ($wrapper:ident = $f:ident ( $($arg:ident : $ty:ty),* $(,)? )) => {
        fn $wrapper(cx: &mut $crate::script::lua::Cx<'_>) -> Result<$crate::script::lua::Flow, $crate::script::lua::ScriptError> {
            #[allow(unused_mut, unused_assignments)]
            let mut index = 0i32;
            $(
                index += 1;
                let $arg: $ty = <$ty as $crate::script::lua::FromLua>::from_lua(cx, index)?;
            )*
            let result = $f(cx, $($arg),*)?;
            $crate::script::lua::IntoLua::push(result, cx);
            Ok($crate::script::lua::Flow::Return)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::super::{Cx, State};
    use super::*;

    fn add(_: &mut Cx<'_>, a: i32, b: Option<i32>) -> Result<i32, ScriptError> {
        Ok(a + b.unwrap_or(10))
    }
    lua_fn!(add_lua = add(a: i32, b: Option<i32>));

    fn pair(_: &mut Cx<'_>, flag: bool) -> Result<(bool, Option<u8>), ScriptError> {
        Ok((!flag, if flag { Some(7) } else { None }))
    }
    lua_fn!(pair_lua = pair(flag: bool));

    fn count(_: &mut Cx<'_>, first: i32, rest: Variadic<i32>) -> Result<i32, ScriptError> {
        Ok(first + i32::try_from(rest.0.len()).unwrap() * 100 + rest.0.iter().sum::<i32>())
    }
    fn count_wrapper(cx: &mut Cx<'_>) -> Result<super::super::Flow, ScriptError> {
        let first = i32::from_lua(cx, 1)?;
        let rest = Variadic::<i32>::read_from(cx, 2)?;
        count(cx, first, rest)?.push(cx);
        Ok(super::super::Flow::Return)
    }

    #[test]
    fn typed_functions_extract_arguments_and_push_results() {
        let mut s = State::new();
        s.register("add", add_lua);
        s.register("pair", pair_lua);
        s.register("count", count_wrapper);
        s.exec(b"a = add(1, 2); b = add(5); c = add(5, 'x'); t, u = pair(true); v, w = pair(false); n = count(1, 2, 3)", "=t").unwrap();
        assert_eq!((s.global_integer("a"), s.global_integer("b"), s.global_integer("c")), (Some(3), Some(15), Some(15)));
        assert_eq!((s.global_integer("t"), s.global_integer("u")), (None, Some(7))); // false is not an integer
        assert_eq!(s.global_integer("n"), Some(1 + 200 + 5));
        s.exec(b"x = add(); ", "=t").expect_err("a missing required argument is an error");
        s.exec(b"y = add('1')", "=t").expect_err("strings are not coerced");
    }
}
