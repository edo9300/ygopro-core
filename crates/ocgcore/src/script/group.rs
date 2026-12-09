//! The `Group` script library. Upstream: `libgroup.cpp`. Only the functions ported so far.

use crate::ids::{CardId, GroupId};
use crate::lua_fn;
use crate::script::lua::{Cx, DuelHandle, Flow, FromLua, ObjKind, ScriptError, State};

fn duel<'a>(cx: &'a mut Cx<'_>) -> Result<&'a mut dyn crate::script::lua::DuelAccess, ScriptError> {
    cx.context::<DuelHandle>().map(DuelHandle::duel).ok_or_else(|| ScriptError::new("no duel"))
}

/// Pushes a group (a weak reference, so Lua may collect it) as a result.
fn push_group(cx: &mut Cx<'_>, id: GroupId) -> Result<(), ScriptError> {
    let handle = cx.register_object(ObjKind::Group, id.0, true);
    duel(cx)?.set_group_handle(id, handle.clone());
    cx.push_object(&handle);
    Ok(())
}

/// `Group.CreateGroup(...)` / `Group.FromCards(...)`: nil arguments are skipped, anything else
/// must be a card.
fn create_group_lua(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let mut cards = Vec::new();
    for i in 1..=cx.arg_count() {
        if !cx.is_nil(i) {
            cards.push(CardId::from_lua(cx, i)?);
        }
    }
    let id = duel(cx)?.new_group(cards);
    push_group(cx, id)?;
    Ok(Flow::Return)
}

/// `Group:GetCount()`.
fn get_count(cx: &mut Cx<'_>, g: GroupId) -> Result<u32, ScriptError> {
    Ok(u32::try_from(duel(cx)?.group_cards(g).len()).unwrap_or(u32::MAX))
}
lua_fn!(get_count_lua = get_count(g: GroupId));

/// `Group:Clone()`: a new group with the same cards.
fn clone(cx: &mut Cx<'_>, g: GroupId) -> Result<(), ScriptError> {
    let cards = duel(cx)?.group_cards(g);
    let id = duel(cx)?.new_group(cards);
    push_group(cx, id)
}
lua_fn!(clone_lua = clone(g: GroupId));

/// `Group:KeepAlive()` returns the group itself.
fn keep_alive(cx: &mut Cx<'_>, g: GroupId) -> Result<(), ScriptError> {
    let handle = duel(cx)?.group_handle(g);
    cx.push_object(&handle);
    Ok(())
}
lua_fn!(keep_alive_lua = keep_alive(g: GroupId));

/// `Group:DeleteGroup()` does nothing.
fn delete_group(_: &mut Cx<'_>, _: GroupId) -> Result<(), ScriptError> {
    Ok(())
}
lua_fn!(delete_group_lua = delete_group(g: GroupId));

/// Registers the `Group` table (the functions ported so far).
pub fn register(state: &mut State) {
    state.register_library(
        "Group",
        &[
            ("CreateGroup", create_group_lua),
            ("FromCards", create_group_lua),
            ("GetCount", get_count_lua),
            ("Clone", clone_lua),
            ("KeepAlive", keep_alive_lua),
            ("DeleteGroup", delete_group_lua),
        ],
    );
}
