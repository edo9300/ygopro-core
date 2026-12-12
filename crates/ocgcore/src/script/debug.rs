//! The `Debug` script library. Upstream: `libdebug.cpp`.

use crate::ids::CardId;
use crate::script::lua::{Cx, DuelHandle, Flow, FromLua, ScriptError, State};

/// `Debug.Message(...)`: each argument is logged as a line from the script.
fn message(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    for i in 1..=cx.arg_count() {
        let text = cx.display_string(i).unwrap_or_else(|| "userdata".to_owned());
        if let Some(h) = cx.context::<DuelHandle>() {
            h.duel().log_from_script(&text);
        }
    }
    Ok(Flow::Return)
}

/// `Debug.PrintStacktrace()`: logs the current Lua traceback as a debug message.
fn print_stacktrace(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    if let Some(trace) = cx.traceback() {
        if let Some(h) = cx.context::<DuelHandle>() {
            h.duel().log_debug(&trace);
        }
    }
    Ok(Flow::Return)
}

/// `Debug.SetPlayerInfo(player, lp, start_count, draw_count)`.
fn set_player_info(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(4)?;
    let player = u8::from_lua(cx, 1)?;
    let (lp, start, draw) = (u32::from_lua(cx, 2)?, u32::from_lua(cx, 3)?, u32::from_lua(cx, 4)?);
    if player > 1 {
        return Ok(Flow::Return);
    }
    if let Some(h) = cx.context::<DuelHandle>() {
        h.duel().debug_set_player_info(player, lp, start, draw);
    }
    Ok(Flow::Return)
}

/// `Debug.AddCard(code, owner, player, location, sequence, position[, proc])`.
fn add_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(6)?;
    let code = u32::from_lua(cx, 1)?;
    let owner = u8::from_lua(cx, 2)?;
    let player = u8::from_lua(cx, 3)?;
    let location = u16::from_lua(cx, 4)?;
    let sequence = u16::from_lua(cx, 5)?;
    let position = u8::from_lua(cx, 6)?;
    let proc = Option::<bool>::from_lua(cx, 7)?.unwrap_or(false);
    let added = match cx.context::<DuelHandle>() {
        Some(h) => h.duel().debug_add_card(code, owner, player, location, sequence, position, proc).map_err(ScriptError::new)?,
        None => None,
    };
    let Some(id) = added else { return Ok(Flow::Return) };
    let handle = cx.context::<DuelHandle>().expect("checked above").duel().card_handle(id);
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// `Debug.PreEquip(equip_card, target)`.
fn pre_equip(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let equip = CardId::from_lua(cx, 1)?;
    let target = CardId::from_lua(cx, 2)?;
    let ok = cx.context::<DuelHandle>().is_some_and(|h| h.duel().debug_pre_equip(equip, target));
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Debug.PreSetTarget(card, target)`.
fn pre_set_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let card = CardId::from_lua(cx, 1)?;
    let target = CardId::from_lua(cx, 2)?;
    if let Some(h) = cx.context::<DuelHandle>() {
        h.duel().debug_pre_set_target(card, target);
    }
    Ok(Flow::Return)
}

/// `Debug.PreSummon(card, summon_type[, location[, sequence[, pzone]]])`.
fn pre_summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let card = CardId::from_lua(cx, 1)?;
    let summon_type = u32::from_lua(cx, 2)?;
    let location = Option::<u8>::from_lua(cx, 3)?.unwrap_or(0);
    let sequence = Option::<u8>::from_lua(cx, 4)?.unwrap_or(0);
    if let Some(h) = cx.context::<DuelHandle>() {
        h.duel().debug_pre_summon(card, summon_type, location, u32::from(sequence));
    }
    Ok(Flow::Return)
}

/// `Debug.PreAddCounter(card, countertype, count)`.
fn pre_add_counter(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let card = CardId::from_lua(cx, 1)?;
    let countertype = u16::from_lua(cx, 2)?;
    let count = Option::<u16>::from_lua(cx, 3)?.unwrap_or(0);
    if let Some(h) = cx.context::<DuelHandle>() {
        h.duel().debug_pre_add_counter(card, countertype, count);
    }
    Ok(Flow::Return)
}

fn string_message(cx: &mut Cx<'_>, message: u64) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let text = cx.display_string(1).ok_or_else(|| cx.param_error_for(1, "string"))?;
    if let Some(h) = cx.context::<DuelHandle>() {
        h.duel().debug_string_message(u8::try_from(message).expect("a message id"), text.as_bytes());
    }
    Ok(Flow::Return)
}

/// `Debug.SetAIName(name)`.
fn set_ai_name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    string_message(cx, crate::types::constants::MSG_AI_NAME)
}

/// `Debug.ShowHint(text)`.
fn show_hint(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    string_message(cx, crate::types::constants::MSG_SHOW_HINT)
}

/// Registers the `Debug` table (the functions ported so far).
pub fn register(state: &mut State) {
    state.register_library(
        "Debug",
        &[("Message", message), ("PrintStacktrace", print_stacktrace), ("AddCard", add_card), ("PreEquip", pre_equip), ("PreSetTarget", pre_set_target), ("SetPlayerInfo", set_player_info), ("PreSummon", pre_summon), ("PreAddCounter", pre_add_counter), ("SetAIName", set_ai_name), ("ShowHint", show_hint)],
    );
}
