//! Typed script arguments and results: `FromLua` / `IntoLua`, `Variadic`, and `lua_fn!`.
//!
//! Upstream: `scriptlib::lua_get<T>`, `check_param`, and the `LUA_FUNCTION` registration macros.
//! A script-facing function is an ordinary Rust function
//! `fn name(cx: &mut Cx, a: A, b: B) -> Result<R, ScriptError>`; [`lua_fn!`] wraps it into a
//! [`NativeFn`](super::NativeFn) that extracts the arguments and pushes the result.

use super::{Cx, ObjKind, ObjRef, ScriptError};
use crate::ids::{CardId, EffectId, GroupId};

/// A value read from a script argument.
pub trait FromLua: Sized {
    /// Reads argument `idx` (1-based).
    ///
    /// # Errors
    /// The parameter error text of the C++ core (`Parameter N should be "..." but is "...".`).
    fn from_lua(cx: &Cx<'_>, idx: i32) -> Result<Self, ScriptError>;

    /// Reads an optional argument: a missing or mismatching one is `None`. Only a deleted
    /// script object is still an error.
    ///
    /// # Errors
    /// `Attempting to access deleted object.` for object types.
    fn from_lua_optional(cx: &Cx<'_>, idx: i32) -> Result<Option<Self>, ScriptError> {
        Ok(Self::from_lua(cx, idx).ok())
    }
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

            fn from_lua_optional(cx: &Cx<'_>, idx: i32) -> Result<Option<Self>, ScriptError> {
                Ok(cx.int_opt::<$t>(idx))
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

    fn from_lua_optional(cx: &Cx<'_>, idx: i32) -> Result<Option<Self>, ScriptError> {
        Ok(cx.int_opt::<u64>(idx))
    }
}

impl FromLua for bool {
    fn from_lua(cx: &Cx<'_>, idx: i32) -> Result<Self, ScriptError> {
        cx.boolean(idx)
    }

    fn from_lua_optional(cx: &Cx<'_>, idx: i32) -> Result<Option<Self>, ScriptError> {
        Ok(cx.boolean_opt(idx))
    }
}

impl IntoLua for bool {
    fn push(self, cx: &mut Cx<'_>) {
        cx.push_boolean(self);
    }
}

/// An object result: its userdata, or nil if the handle holds no reference.
impl IntoLua for &super::ObjHandle {
    fn push(self, cx: &mut Cx<'_>) {
        cx.push_object(self);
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

/// Reads a script object argument of `kind`: `Ok(None)` for nil, absent or another kind.
/// Upstream: `lua_get<lua_obj*>` followed by the type check of `check_param`.
///
/// # Errors
/// `Attempting to access deleted object.` when the script holds a deleted object.
fn object_arg(cx: &Cx<'_>, idx: i32, kind: ObjKind) -> Result<Option<u32>, ScriptError> {
    match cx.object(idx) {
        Some(ObjRef::Deleted) => Err(ScriptError::new("Attempting to access deleted object.")),
        Some(ObjRef::Live(k, id)) if k == kind => Ok(Some(id)),
        _ => Ok(None),
    }
}

macro_rules! object_impls {
    ($($t:ident => $kind:expr),*) => {$(
        /// A required object argument; nil or another type is a parameter error.
        impl FromLua for $t {
            fn from_lua(cx: &Cx<'_>, idx: i32) -> Result<Self, ScriptError> {
                match object_arg(cx, idx, $kind)? {
                    Some(id) => Ok($t(id)),
                    None => Err(cx.param_error(idx, $kind.table_name())),
                }
            }

            fn from_lua_optional(cx: &Cx<'_>, idx: i32) -> Result<Option<Self>, ScriptError> {
                Ok(object_arg(cx, idx, $kind)?.map($t))
            }
        }
    )*};
}
object_impls!(CardId => ObjKind::Card, EffectId => ObjKind::Effect, GroupId => ObjKind::Group);

/// An optional argument: absent, `nil` or of the wrong type gives `None`, exactly like the
/// `lua_get<T>(L, idx, default)` overloads.
impl<T: FromLua> FromLua for Option<T> {
    fn from_lua(cx: &Cx<'_>, idx: i32) -> Result<Self, ScriptError> {
        T::from_lua_optional(cx, idx)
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
        (from..=cx.arg_count())
            .map(|i| T::from_lua(cx, i))
            .collect::<Result<_, _>>()
            .map(Self)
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
    use super::super::ObjKind;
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
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn typed_functions_extract_arguments_and_push_results() {
        let mut s = State::new();
        s.register("add", add_lua);
        s.register("pair", pair_lua);
        s.register("count", count_wrapper);
        s.exec(b"a = add(1, 2); b = add(5); c = add(5, 'x'); t, u = pair(true); v, w = pair(false); n = count(1, 2, 3)", "=t").unwrap();
        assert_eq!(
            (
                s.global_integer("a"),
                s.global_integer("b"),
                s.global_integer("c")
            ),
            (Some(3), Some(15), Some(15))
        );
        assert_eq!(
            (s.global_integer("t"), s.global_integer("u")),
            (None, Some(7))
        ); // false is not an integer
        assert_eq!(s.global_integer("n"), Some(1 + 200 + 5));
        s.exec(b"x = add(); ", "=t")
            .expect_err("a missing required argument is an error");
        s.exec(b"y = add('1')", "=t")
            .expect_err("strings are not coerced");
    }

    fn card_id(_: &mut Cx<'_>, c: CardId, maybe: Option<GroupId>) -> Result<i64, ScriptError> {
        Ok(i64::from(c.0) * 10 + maybe.map_or(0, |g| i64::from(g.0)))
    }
    lua_fn!(card_id_lua = card_id(c: CardId, maybe: Option<GroupId>));

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn object_arguments_check_kind_and_deletion() {
        let mut s = State::new();
        s.install_object_tables();
        s.register("card_id", card_id_lua);
        let card = s.register_object(ObjKind::Card, 4, false);
        let group = s.register_object(ObjKind::Group, 3, false);
        let mut effect = s.register_object(ObjKind::Effect, 9, false);
        s.set_global_object("c", &card);
        s.set_global_object("g", &group);
        s.set_global_object("e", &effect);
        s.exec(
            b"a = card_id(c); b = card_id(c, g); d = card_id(c, e); f = card_id(c, nil)",
            "=t",
        )
        .unwrap();
        assert_eq!(
            (s.global_integer("a"), s.global_integer("b")),
            (Some(40), Some(43))
        );
        // an object of another kind in an optional slot is ignored
        assert_eq!(
            (s.global_integer("d"), s.global_integer("f")),
            (Some(40), Some(40))
        );
        let err = |s: &mut State, code: &str| match s.exec(code.as_bytes(), "=t") {
            Err(crate::script::lua::LuaError::Runtime(m)) => m,
            other => panic!("expected an error, got {other:?}"),
        };
        assert_eq!(
            err(&mut s, "card_id(g)"),
            "t:1: Parameter 1 should be \"Card\" but is \"Group\"."
        );
        assert_eq!(
            err(&mut s, "card_id(nil)"),
            "t:1: Parameter 1 should be \"Card\" but is \"nil\"."
        );
        s.delete_object(&mut effect);
        assert_eq!(
            err(&mut s, "card_id(c, e)"),
            "t:1: Attempting to access deleted object."
        );
    }

    struct Cards(Vec<super::super::ObjHandle>);

    /// `get_card(i)`: pushes the i-th registered card from the lent context.
    fn get_card(cx: &mut Cx<'_>, i: i32) -> Result<(), ScriptError> {
        let handle = {
            let cards = cx
                .context::<Cards>()
                .ok_or_else(|| ScriptError::new("no context"))?;
            cards
                .0
                .get(usize::try_from(i).unwrap_or(usize::MAX))
                .cloned()
        };
        match handle {
            Some(h) => cx.push_object(&h),
            None => cx.push_nil(),
        }
        Ok(())
    }
    lua_fn!(get_card_lua = get_card(i: i32));

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn objects_are_pushed_back_as_results() {
        let mut s = State::new();
        s.install_object_tables();
        s.register("get_card", get_card_lua);
        s.register("card_id", card_id_lua);
        let mut cards = Cards(vec![
            s.register_object(ObjKind::Card, 11, false),
            s.register_object(ObjKind::Card, 12, true),
        ]);
        s.lend(&mut cards, |s| {
            s.exec(
                b"a = card_id(get_card(0)); b = card_id(get_card(1)); n = get_card(2)",
                "=t",
            )
            .unwrap();
            assert_eq!(
                (s.global_integer("a"), s.global_integer("b")),
                (Some(110), Some(120))
            );
            assert_eq!(s.global_integer("n"), None);
        });
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "creates a Lua state: Miri cannot execute the C Lua library"
    )]
    fn libraries_register_into_a_table() {
        let mut s = State::new();
        s.register_library("Debug", &[("add", add_lua), ("pair", pair_lua)]);
        s.register_library("Debug", &[("count", count_wrapper)]); // a second call extends the table
        s.exec(b"a = Debug.add(1, 2); n = Debug.count(1, 2)", "=t")
            .unwrap();
        assert_eq!(
            (s.global_integer("a"), s.global_integer("n")),
            (Some(3), Some(101 + 2))
        );
    }
}
