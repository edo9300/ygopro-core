//! The `Duel` script library. Upstream: `libduel.cpp`. Only the functions ported so far.

use crate::script::lua::{Cx, FromLua, DuelHandle, Flow, ScriptError, State};

fn duel<'a>(cx: &'a mut Cx<'_>) -> Result<&'a mut dyn crate::script::lua::DuelAccess, ScriptError> {
    cx.context::<DuelHandle>().map(DuelHandle::duel).ok_or_else(|| ScriptError::new("no duel"))
}

/// `Duel.GetLP(player)`: nothing for a player other than 0 or 1.
fn get_lp(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = i8::from_lua(cx, 1)?;
    let lp = u8::try_from(p).ok().and_then(|p| duel(cx).ok().and_then(|d| d.life_points(p)));
    if let Some(lp) = lp {
        cx.push_integer(i64::from(lp));
    }
    Ok(Flow::Return)
}

/// `Duel.SetLP(player, lp)`: negative values clamp to 0; players other than 0 or 1 are ignored.
fn set_lp(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let p = i8::from_lua(cx, 1)?;
    let lp = i32::from_lua(cx, 2)?.max(0);
    if let Ok(p @ 0..=1) = u8::try_from(p) {
        duel(cx)?.set_life_points(p, lp);
    }
    Ok(Flow::Return)
}

/// `Duel.GetTurnPlayer()`.
fn get_turn_player(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let (tp, _, _) = duel(cx)?.turn_state();
    cx.push_integer(i64::from(tp));
    Ok(Flow::Return)
}

/// `Duel.IsTurnPlayer(player)`.
fn is_turn_player(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    let (tp, _, _) = duel(cx)?.turn_state();
    cx.push_boolean(tp == p);
    Ok(Flow::Return)
}

/// `Duel.GetTurnCount()`. The per-player form needs `turn_id_by_player`, which is not tracked.
fn get_turn_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    if cx.arg_count() > 0 {
        return Err(ScriptError::new("Duel.GetTurnCount(player) is not supported yet"));
    }
    let (_, id, _) = duel(cx)?.turn_state();
    cx.push_integer(i64::from(id));
    Ok(Flow::Return)
}

/// `Duel.GetCurrentPhase()`.
fn get_current_phase(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let (_, _, phase) = duel(cx)?.turn_state();
    cx.push_integer(i64::from(phase));
    Ok(Flow::Return)
}

/// `Duel.IsMainPhase()`.
fn is_main_phase(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use crate::types::constants as c;
    let (_, _, phase) = duel(cx)?.turn_state();
    cx.push_boolean(u64::from(phase) == c::PHASE_MAIN1 || u64::from(phase) == c::PHASE_MAIN2);
    Ok(Flow::Return)
}

/// `Duel.GetFieldGroup(player, location1, location2)`.
fn get_field_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(3)?;
    let (p, l1, l2) = (u8::from_lua(cx, 1)?, u16::from_lua(cx, 2)?, u16::from_lua(cx, 3)?);
    let cards = duel(cx)?.field_cards(p, l1, l2);
    let id = duel(cx)?.new_group(cards);
    let handle = cx.register_object(crate::script::lua::ObjKind::Group, id.0, true);
    duel(cx)?.set_group_handle(id, handle.clone());
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// `Duel.GetFieldGroupCount(player, location1, location2)`.
fn get_field_group_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(3)?;
    let (p, l1, l2) = (u8::from_lua(cx, 1)?, u16::from_lua(cx, 2)?, u16::from_lua(cx, 3)?);
    let n = duel(cx)?.field_cards(p, l1, l2).len();
    cx.push_integer(i64::try_from(n).unwrap_or(i64::MAX));
    Ok(Flow::Return)
}

/// Registers the `Duel` table (the functions ported so far).
pub fn register(state: &mut State) {
    state.register_library(
        "Duel",
        &[
            ("GetLP", get_lp),
            ("SetLP", set_lp),
            ("GetTurnPlayer", get_turn_player),
            ("IsTurnPlayer", is_turn_player),
            ("GetTurnCount", get_turn_count),
            ("GetCurrentPhase", get_current_phase),
            ("IsMainPhase", is_main_phase),
            ("GetFieldGroup", get_field_group),
            ("GetFieldGroupCount", get_field_group_count),
        ],
    );
}
