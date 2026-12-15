//! `IsDeleted`, `GetLuaRef` and `FromLuaRef`, the three functions `Card`, `Effect` and `Group` share
//! (upstream: `is_deleted_object`, `get_lua_ref<T>`, `from_lua_ref<T>`).

use crate::script::lua::{Cx, DuelHandle, Flow, FromLua, ObjKind, ObjRef, ScriptError};

fn is_deleted(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let deleted = matches!(cx.object(1), Some(ObjRef::Deleted));
    cx.push_boolean(deleted);
    Ok(Flow::Return)
}

fn duel<'a>(cx: &'a mut Cx<'_>) -> Result<&'a mut crate::api::Duel, ScriptError> {
    cx.context::<DuelHandle>()
        .map(DuelHandle::duel)
        .ok_or_else(|| ScriptError::new("no duel"))
}

fn from_lua_ref(cx: &mut Cx<'_>, kind: ObjKind, what: &str) -> Result<Flow, ScriptError> {
    let reference = i32::from_lua(cx, 1)?;
    cx.push_ref(reference);
    let top = cx.arg_count() + 1;
    match cx.object(top) {
        Some(ObjRef::Live(k, _)) if k == kind => Ok(Flow::Return),
        _ => Err(ScriptError::new(&format!(
            "Parameter 1 should be a lua reference to {what}."
        ))),
    }
}

fn card_get_lua_ref(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = crate::ids::CardId::from_lua(cx, 1)?;
    let h = duel(cx)?.card_handle(id);
    cx.push_integer(i64::from(h.strong));
    Ok(Flow::Return)
}
fn group_get_lua_ref(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = crate::ids::GroupId::from_lua(cx, 1)?;
    let h = duel(cx)?.group_handle(id);
    cx.push_integer(i64::from(h.strong));
    Ok(Flow::Return)
}
fn effect_get_lua_ref(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = crate::ids::EffectId::from_lua(cx, 1)?;
    let h = super::card::effect_object(cx, id)?;
    cx.push_integer(i64::from(h.strong));
    Ok(Flow::Return)
}
fn card_from_lua_ref(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    from_lua_ref(cx, ObjKind::Card, "a Card")
}
fn group_from_lua_ref(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    from_lua_ref(cx, ObjKind::Group, "a Group")
}
fn effect_from_lua_ref(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    from_lua_ref(cx, ObjKind::Effect, "an Effect")
}

/// The three shared functions of `Card`.
pub(super) const CARD: [(&str, crate::script::lua::NativeFn); 3] = [
    ("IsDeleted", is_deleted),
    ("GetLuaRef", card_get_lua_ref),
    ("FromLuaRef", card_from_lua_ref),
];
/// The three shared functions of `Group`.
pub(super) const GROUP: [(&str, crate::script::lua::NativeFn); 3] = [
    ("IsDeleted", is_deleted),
    ("GetLuaRef", group_get_lua_ref),
    ("FromLuaRef", group_from_lua_ref),
];
/// The three shared functions of `Effect`.
pub(super) const EFFECT: [(&str, crate::script::lua::NativeFn); 3] = [
    ("IsDeleted", is_deleted),
    ("GetLuaRef", effect_get_lua_ref),
    ("FromLuaRef", effect_from_lua_ref),
];
