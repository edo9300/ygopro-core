//! The `Duel` script library. Upstream: `libduel.cpp`. Only the functions ported so far.

use crate::script::lua::{Cx, DuelHandle, Flow, FromLua, LoadStatus, ScriptError, State};

fn duel<'a>(cx: &'a mut Cx<'_>) -> Result<&'a mut crate::api::Duel, ScriptError> {
    cx.context::<DuelHandle>()
        .map(DuelHandle::duel)
        .ok_or_else(|| ScriptError::new("no duel"))
}

/// `Duel.GetLP(player)`: nothing for a player other than 0 or 1.
fn get_lp(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = i8::from_lua(cx, 1)?;
    let lp = u8::try_from(p)
        .ok()
        .and_then(|p| duel(cx).ok().and_then(|d| d.life_points(p)));
    if let Some(lp) = lp {
        cx.push_integer(i64::from(lp));
    }
    Ok(Flow::Return)
}

/// The four chain-index natives: `Duel.NegateActivation`, `Duel.NegateEffect`, `Duel.IsChainNegatable`,
/// `Duel.IsChainDisablable`. The argument is a chain count (out of range means the last link).
fn chain_native(
    cx: &mut Cx<'_>,
    op: fn(&mut crate::api::Duel, u8) -> bool,
) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let n = u8::from_lua(cx, 1)?;
    let ok = op(duel(cx)?, n);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Duel.ChangeChainOperation(chaincount, function)`.
fn change_chain_operation(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let n = u8::from_lua(cx, 1)?;
    if !cx.is_function(2) {
        return Err(cx.param_error_for(2, "Function"));
    }
    let f = cx.function_ref(2).unwrap_or(0);
    duel(cx)?.script_change_chain_effect(n, f);
    Ok(Flow::Return)
}

/// `Duel.IsChainSolving()`.
fn is_chain_solving(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let v = duel(cx)?.chain_solving();
    cx.push_boolean(v);
    Ok(Flow::Return)
}

/// `Duel.CheckPhaseActivity()`.
fn check_phase_activity(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let v = duel(cx)?.phase_action();
    cx.push_boolean(v);
    Ok(Flow::Return)
}

/// `Duel.GetReasonPlayer()`.
fn get_reason_player(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let v = duel(cx)?.reason_player();
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}

/// `Duel.IsBattlePhase()`.
fn is_battle_phase(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use crate::types::constants as c;
    let (_, _, phase) = duel(cx)?.turn_state();
    cx.push_boolean(
        u64::from(phase) >= c::PHASE_BATTLE_START && u64::from(phase) <= c::PHASE_BATTLE,
    );
    Ok(Flow::Return)
}

fn push_card_or_nil(cx: &mut Cx<'_>, card: Option<crate::ids::CardId>) -> Result<(), ScriptError> {
    match card {
        Some(c) => {
            let h = duel(cx)?.card_handle(c);
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    Ok(())
}

/// `Duel.GetAttacker()`.
fn get_attacker(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let (attacker, _) = duel(cx)?.battle_cards();
    push_card_or_nil(cx, attacker)?;
    Ok(Flow::Return)
}

/// `Duel.AttackCostPaid([paid])`.
fn attack_cost_paid(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let paid = Option::<u8>::from_lua(cx, 1)?.unwrap_or(1);
    duel(cx)?.set_attack_cost_paid(paid);
    Ok(Flow::Return)
}

/// `Duel.IsAttackCostPaid()`.
fn is_attack_cost_paid(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let (paid, _, _) = duel(cx)?.battle_flags();
    cx.push_integer(i64::from(paid));
    Ok(Flow::Return)
}

/// `Duel.IsDamageCalculated()`.
fn is_damage_calculated(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let (_, calculated, _) = duel(cx)?.battle_flags();
    cx.push_boolean(calculated);
    Ok(Flow::Return)
}

/// `Duel.GetBattleDamage(player)`.
fn get_battle_damage(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let (_, _, dmg) = duel(cx)?.battle_flags();
    cx.push_integer(i64::from(dmg[usize::from(player)]));
    Ok(Flow::Return)
}

/// `Duel.ChangeBattleDamage(player, amount[, check])`.
fn change_battle_damage(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let amount = u32::from_lua(cx, 2)?;
    let check = Option::<bool>::from_lua(cx, 3)?.unwrap_or(true);
    let (_, _, dmg) = duel(cx)?.battle_flags();
    if check && dmg[usize::from(player)] == 0 {
        return Ok(Flow::Return);
    }
    duel(cx)?.set_battle_damage(player, amount);
    Ok(Flow::Return)
}

/// `Duel.GetAttackTarget()`.
fn get_attack_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let (_, target) = duel(cx)?.battle_cards();
    push_card_or_nil(cx, target)?;
    Ok(Flow::Return)
}

/// `Duel.GetBattleMonster(player)`: the battle monsters of `player` and then of the opponent.
fn get_battle_monster(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let mut player = u8::from_lua(cx, 1)?;
    let (attacker, defender) = duel(cx)?.battle_cards();
    for _ in 0..2 {
        let pick = [attacker, defender]
            .into_iter()
            .flatten()
            .find(|&c| duel(cx).is_ok_and(|d| d.card_controller(c) == player));
        push_card_or_nil(cx, pick)?;
        player = 1u8.wrapping_sub(player);
    }
    Ok(Flow::Return)
}

/// `Duel.AddCustomActivityCounter(id, activity, filter)`.
fn add_custom_activity_counter(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(3)?;
    if !cx.is_function(3) {
        return Err(cx.param_error_for(3, "Function"));
    }
    let id = u32::from_lua(cx, 1)?;
    let activity = u8::from_lua(cx, 2)?;
    if activity == 6 || activity > 7 {
        return Err(ScriptError::new("Passed invalid ACTIVITY counter."));
    }
    let f = cx.function_ref(3).unwrap_or(0);
    if !duel(cx)?.add_custom_counter(id, activity, f) {
        cx.release_ref(f);
    }
    Ok(Flow::Return)
}

/// `Duel.GetCustomActivityCount(id, player, activity)`.
fn get_custom_activity_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(3)?;
    let id = u32::from_lua(cx, 1)?;
    let player = u8::from_lua(cx, 2)?;
    let activity = u8::from_lua(cx, 3)?;
    if activity == 6 || activity > 7 || activity == 0 {
        return Err(ScriptError::new("Passed invalid ACTIVITY counter."));
    }
    let v = duel(cx)?.custom_counter_value(id, player, activity);
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}

/// `Duel.SetChainLimit(function)` and `Duel.SetChainLimitTillChainEnd(function)`.
fn chain_limit_native(cx: &mut Cx<'_>, till_chain_end: bool) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    if !cx.is_function(1) {
        return Err(cx.param_error_for(1, "Function"));
    }
    let f = cx.function_ref(1).unwrap_or(0);
    duel(cx)?.add_chain_limit(f, till_chain_end);
    Ok(Flow::Return)
}

/// `Duel.ForceAttack(attacker, target)`: the next point-event or idle window runs the attack as its own Battle Phase.
fn force_attack(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let attacker = crate::ids::CardId::from_lua(cx, 1)?;
    let target = crate::ids::CardId::from_lua(cx, 2)?;
    duel(cx)?.force_attack(attacker, target);
    Ok(Flow::Yield)
}

/// `Duel.CalculateDamage(attacker, target[, new_attack])`: runs a damage step started by an effect.
fn calculate_damage(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let attacker = crate::ids::CardId::from_lua(cx, 1)?;
    let target = Option::<crate::ids::CardId>::from_lua(cx, 2)?;
    let new_attack = Option::<bool>::from_lua(cx, 3)?.unwrap_or(false);
    if Some(attacker) == target {
        return Ok(Flow::Return);
    }
    duel(cx)?.calculate_damage(attacker, target, new_attack);
    Ok(Flow::Yield)
}

/// `Duel.Activate(effect)`.
fn activate(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let effect = crate::ids::EffectId::from_lua(cx, 1)?;
    duel(cx)?.activate_effect(effect);
    Ok(Flow::Return)
}

fn set_chain_limit(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    chain_limit_native(cx, false)
}

fn set_chain_limit_till_chain_end(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    chain_limit_native(cx, true)
}

/// `Duel.NegateRelatedChain(card, reset)`.
fn negate_related_chain(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let card = crate::ids::CardId::from_lua(cx, 1)?;
    let reset = u32::from_lua(cx, 2)?;
    duel(cx)?
        .script_negate_related_chain(card, reset)
        .map_err(|m| ScriptError::new(&m))?;
    Ok(Flow::Return)
}

fn negate_activation(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    chain_native(cx, |d, n| d.script_negate_chain(n))
}

fn negate_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    chain_native(cx, |d, n| d.script_disable_chain(n))
}

/// `Duel.IsChainNegatable(chaincount)`: upstream only checks that there is a parameter, never reads it (scripts
/// pass a nil `ev` global here) and always answers true.
fn is_chain_negatable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    cx.push_boolean(true);
    Ok(Flow::Return)
}

fn is_chain_disablable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    chain_native(cx, |d, n| d.script_is_chain_disablable(n))
}

/// `Duel.DiscardHand(player, f, min, max, reason[, exception, ...])`.
fn discard_hand(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    cx.check_action_permission()?;
    cx.check_count(5)?;
    if !cx.is_nil(2) && !cx.is_function(2) {
        return Err(cx.param_error_for(2, "Function"));
    }
    let has_filter = !cx.is_nil(2);
    let (ex_card, ex_group, extra) = if cx.arg_count() >= 6 {
        let (c, g) = match cx.object(6) {
            Some(ObjRef::Deleted) => {
                return Err(ScriptError::new("Attempting to access deleted object."))
            }
            Some(ObjRef::Live(ObjKind::Card, id)) => (Some(crate::ids::CardId(id)), Vec::new()),
            Some(ObjRef::Live(ObjKind::Group, id)) => {
                (None, duel(cx)?.group_cards(crate::ids::GroupId(id)))
            }
            _ if cx.is_nil(6) => (None, Vec::new()),
            _ => return Err(cx.param_error_for(6, "Card")),
        };
        (c, g, cx.arg_count() - 6)
    } else {
        (None, Vec::new(), 0)
    };
    let player = u8::from_lua(cx, 1)?;
    let (min, max) = (u16::from_lua(cx, 3)?, u16::from_lua(cx, 4)?);
    let reason = u32::from_lua(cx, 5)?;
    let mut found = Vec::new();
    for c in duel(cx)?.script_matching_candidates(
        player,
        crate::types::constants::LOCATION_HAND as u16,
        0,
    ) {
        if Some(c) == ex_card || ex_group.contains(&c) {
            continue;
        }
        if has_filter {
            let h = duel(cx)?.card_handle(c);
            match cx.check_matching(2, &h, 7, extra) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(lines) => {
                    for m in lines {
                        duel(cx)?.log_from_script(&m);
                    }
                    continue;
                }
            }
        }
        found.push(c);
    }
    if found.is_empty() {
        cx.push_integer(0);
        return Ok(Flow::Return);
    }
    duel(cx)?.script_discard_hand(player, found, min, max, reason);
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.SSet(player, cards[, toplayer[, confirm]])`.
fn sset(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let mut toplayer: u8 = cx.int_or(3, player);
    if toplayer > 1 {
        toplayer = player;
    }
    let confirm = if cx.arg_count() >= 4 && !cx.is_nil(4) {
        bool::from_lua(cx, 4)?
    } else {
        true
    };
    let cards = card_or_group(cx, 2)?;
    if cards.is_empty() {
        let n = duel(cx)?.script_returns_i32();
        cx.push_integer(i64::from(n));
        return Ok(Flow::Return);
    }
    duel(cx)?.script_spell_set_group(player, toplayer, cards, confirm);
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.CreateToken(player, code)`.
fn create_token(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    if u64::from(player) >= crate::types::constants::PLAYER_NONE {
        cx.push_boolean(false);
        return Ok(Flow::Return);
    }
    let code = u32::from_lua(cx, 2)?;
    let id = duel(cx)?.create_token_card(player, code);
    let handle = duel(cx)?.card_handle(id);
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// `Duel.IsPlayerCanSpecialSummonMonster(player, code[, setcodes[, type[, atk[, def[, level[, race[, attribute[, pos[, toplayer[, sumtype]]]]]]]]]])`.
fn is_player_can_special_summon_monster(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        cx.push_boolean(false);
        return Ok(Flow::Return);
    }
    let code = u32::from_lua(cx, 2)?;
    let mut data = duel(cx)?.card_data_of_code(code);
    data.code = code;
    data.alias = 0;
    if !cx.is_nil(3) && cx.arg_count() >= 3 {
        let mut setcodes: Vec<u16> = Vec::new();
        if cx.is_table(3) {
            cx.for_each_table_or_stack(3, |cx| {
                setcodes.push(u16::from_lua(cx, -1)?);
                Ok(())
            })?;
        } else {
            // `lua_iterate_table_or_stack(L, 3, 3)`: only argument 3
            setcodes.push(u16::from_lua(cx, 3)?);
        }
        data.setcodes = setcodes;
    }
    if !cx.is_nil(4) && cx.arg_count() >= 4 {
        data.card_type = u32::from_lua(cx, 4)?;
    }
    if !cx.is_nil(5) && cx.arg_count() >= 5 {
        data.attack = i32::from_lua(cx, 5)?;
    }
    if !cx.is_nil(6) && cx.arg_count() >= 6 {
        data.defense = i32::from_lua(cx, 6)?;
    }
    if !cx.is_nil(7) && cx.arg_count() >= 7 {
        data.level = u32::from_lua(cx, 7)?;
    }
    if !cx.is_nil(8) && cx.arg_count() >= 8 {
        data.race = u64::from_lua(cx, 8)?;
    }
    if !cx.is_nil(9) && cx.arg_count() >= 9 {
        data.attribute = u32::from_lua(cx, 9)?;
    }
    let pos: u8 = cx.int_or(10, crate::types::constants::POS_FACEUP as u8);
    let toplayer: u8 = cx.int_or(11, player);
    let sumtype: u32 = cx.int_or(12, 0);
    let ok = duel(cx)?.player_can_spsummon_monster(player, toplayer, pos, sumtype, data);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Duel.PayLPCost(player, cost)`.
fn pay_lp_cost(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let cost = u32::from_lua(cx, 2)?;
    duel(cx)?.script_pay_lp_cost(p, cost);
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.CheckLPCost(player, cost)`: nothing for a player other than 0 or 1.
fn check_lp_cost(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let cost = u32::from_lua(cx, 2)?;
    let ok = duel(cx)?.check_lp_cost(p, cost);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Duel.IsPhase(phase)`.
fn is_phase(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let phase = u16::from_lua(cx, 1)?;
    let (_, _, cur) = duel(cx)?.turn_state();
    cx.push_boolean(cur == u32::from(phase));
    Ok(Flow::Return)
}

fn player_flag_code(cx: &Cx<'_>) -> Result<u32, ScriptError> {
    Ok((u32::from_lua(cx, 2)? & 0xfff_ffff) | 0x1000_0000)
}

/// `Duel.RegisterFlagEffect(player, code, reset, flag, count[, label])`.
fn register_flag_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use crate::script::lua::ObjKind;
    use crate::types::constants as c;
    cx.check_count(5)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let code = player_flag_code(cx)?;
    let mut reset = u32::from_lua(cx, 3)?;
    let flag = u32::from_lua(cx, 4)?;
    let mut count = u16::from_lua(cx, 5)?;
    let label = Option::<i64>::from_lua(cx, 6)?.unwrap_or(0);
    if count == 0 {
        count = 1;
    }
    let (rp, sot) = (
        u32::try_from(c::RESET_PHASE).unwrap(),
        u32::try_from(c::RESET_SELF_TURN | c::RESET_OPPO_TURN).unwrap(),
    );
    if reset & rp != 0 && reset & sot == 0 {
        reset |= sot;
    }
    let temp = match duel(cx)?.temp_card() {
        Some(id) => id,
        None => {
            let next = duel(cx)?.next_card_id();
            let h = cx.register_object(ObjKind::Card, next.0, false);
            duel(cx)?.add_temp_card(h)
        }
    };
    let id = duel(cx)?.new_effect(temp);
    let handle = cx.register_object(ObjKind::Effect, id.0, false);
    let d = duel(cx)?;
    let e = d
        .effect_mut(id)
        .ok_or_else(|| ScriptError::new("Attempting to access deleted object."))?;
    e.lua = handle.clone();
    e.effect_owner = player;
    e.kind = u16::try_from(c::EFFECT_TYPE_FIELD).unwrap();
    e.code = code;
    e.reset_flag = reset;
    // CANNOT_DISABLE | PLAYER_TARGET | FIELD_ONLY
    e.flag[0] = flag | 0x0400 | 0x0800 | 0x0008;
    e.s_range = 1;
    e.o_range = 0;
    e.reset_count = count;
    e.label = vec![label];
    d.register_global_effect(id, player)
        .map_err(ScriptError::new)?;
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// `Duel.SkipPhase(player, phase, reset, count[, value])`: every phase that has a skip effect.
fn skip_phase(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use crate::script::lua::ObjKind;
    use crate::types::constants as c;
    cx.check_count(4)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let phase = u16::from_lua(cx, 2)?;
    let reset = u32::from_lua(cx, 3)?;
    let mut count = u16::from_lua(cx, 4)?;
    let value = Option::<i32>::from_lua(cx, 5)?.unwrap_or(0);
    if count == 0 {
        count = 1;
    }
    let code = match u64::from(phase) {
        c::PHASE_DRAW => c::EFFECT_SKIP_DP,
        c::PHASE_STANDBY => c::EFFECT_SKIP_SP,
        c::PHASE_BATTLE => c::EFFECT_SKIP_BP,
        c::PHASE_END => c::EFFECT_SKIP_EP,
        c::PHASE_MAIN1 => c::EFFECT_SKIP_M1,
        c::PHASE_MAIN2 => c::EFFECT_SKIP_M2,
        _ => return Ok(Flow::Return),
    };
    let temp = match duel(cx)?.temp_card() {
        Some(id) => id,
        None => {
            let next = duel(cx)?.next_card_id();
            let h = cx.register_object(ObjKind::Card, next.0, false);
            duel(cx)?.add_temp_card(h)
        }
    };
    let id = duel(cx)?.new_effect(temp);
    let handle = cx.register_object(ObjKind::Effect, id.0, false);
    let d = duel(cx)?;
    let e = d
        .effect_mut(id)
        .ok_or_else(|| ScriptError::new("Attempting to access deleted object."))?;
    e.lua = handle;
    e.effect_owner = player;
    e.kind = u16::try_from(c::EFFECT_TYPE_FIELD).unwrap();
    e.code = u32::try_from(code).unwrap();
    e.reset_flag = (reset & 0x3ff) | u32::try_from(c::RESET_PHASE | c::RESET_SELF_TURN).unwrap();
    // CANNOT_DISABLE | PLAYER_TARGET | FIELD_ONLY
    e.flag[0] = 0x0400 | 0x0800 | 0x0008;
    e.s_range = 1;
    e.o_range = 0;
    e.reset_count = count;
    e.value = value;
    d.register_global_effect(id, player)
        .map_err(ScriptError::new)?;
    Ok(Flow::Return)
}

/// `Duel.GetFlagEffect(player, code)`.
fn get_flag_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let code = player_flag_code(cx)?;
    let n = duel(cx)?.player_effects_with_code(player, code).len();
    cx.push_integer(i64::try_from(n).unwrap_or(i64::MAX));
    Ok(Flow::Return)
}

/// `Duel.ResetFlagEffect(player, code)`.
fn reset_flag_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let code = player_flag_code(cx)?;
    let d = duel(cx)?;
    for e in d.player_effects_with_code(player, code) {
        d.remove_global_effect(e);
    }
    Ok(Flow::Return)
}

/// `Duel.SetFlagEffectLabel(player, code, label)`.
fn set_flag_effect_label(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(3)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let code = player_flag_code(cx)?;
    let label = i32::from_lua(cx, 3)?;
    let d = duel(cx)?;
    let first = d.player_effects_with_code(player, code).first().copied();
    if let Some(e) = first {
        if let Some(data) = d.effect_mut(e) {
            data.label = vec![i64::from(label)];
        }
    }
    cx.push_boolean(first.is_some());
    Ok(Flow::Return)
}

/// `Duel.GetFlagEffectLabel(player, code)`: one label per effect, or nil.
fn get_flag_effect_label(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let code = player_flag_code(cx)?;
    let d = duel(cx)?;
    let effects = d.player_effects_with_code(player, code);
    if effects.is_empty() {
        cx.push_nil();
        return Ok(Flow::Return);
    }
    let labels: Vec<i64> = effects
        .into_iter()
        .map(|e| {
            duel(cx)
                .ok()
                .and_then(|d| d.effect_mut(e))
                .and_then(|d| d.label.first().copied())
                .unwrap_or(0)
        })
        .collect();
    for &l in &labels {
        cx.push_integer(l);
    }
    Ok(Flow::Return)
}

/// `Duel.GetActivityCount(player, activity...)`: one count per activity type.
fn get_activity_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let mut kinds = Vec::new();
    cx.for_each_table_or_stack(2, |cx| {
        kinds.push(u8::from_lua(cx, -1)?);
        Ok(())
    })?;
    for k in kinds {
        let n = duel(cx)?
            .activity_count(p, k)
            .ok_or_else(|| ScriptError::new("Passed invalid ACTIVITY flag."))?;
        cx.push_integer(i64::from(n));
    }
    Ok(Flow::Return)
}

/// `Duel.GetStartingHand(player)`.
fn get_starting_hand(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let n = duel(cx)?.starting_hand(p);
    cx.push_integer(i64::from(n));
    Ok(Flow::Return)
}

fn optional_card_arg(cx: &mut Cx<'_>) -> Result<Option<crate::ids::CardId>, ScriptError> {
    if cx.arg_count() > 0 {
        Ok(Some(crate::ids::CardId::from_lua(cx, 1)?))
    } else {
        Ok(None)
    }
}

/// `Duel.CheckSummonedCount([card])`.
fn check_summoned_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = optional_card_arg(cx)?;
    let ok = duel(cx)?.check_summoned_count(card);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Duel.IncreaseSummonedCount([card])`.
fn increase_summoned_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = optional_card_arg(cx)?;
    duel(cx)?
        .increase_summoned_count(card)
        .map_err(|m| ScriptError::new(&m))?;
    Ok(Flow::Return)
}

/// `Duel.Win(player, reason)`.
fn win(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    let reason = u32::from_lua(cx, 2)?;
    if player <= 2 {
        duel(cx)?.duel_win(player, reason);
    }
    Ok(Flow::Return)
}

/// `Duel.IsPlayerCanSummon(player[, sumtype, card])` and `Duel.CanPlayerSetMonster(...)`.
fn player_can_summon_native(cx: &mut Cx<'_>, set: bool) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        cx.push_boolean(false);
        return Ok(Flow::Return);
    }
    let ok = if cx.arg_count() == 1 {
        let code = if set {
            crate::types::constants::EFFECT_CANNOT_MSET
        } else {
            crate::types::constants::EFFECT_CANNOT_SUMMON
        };
        duel(cx)?.player_can_action(player, code)
    } else {
        cx.check_count(3)?;
        let card = crate::ids::CardId::from_lua(cx, 3)?;
        let sumtype = u32::from_lua(cx, 2)?;
        duel(cx)?.player_can_summon_card(sumtype, player, card, player, set)
    };
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

fn is_player_can_summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    player_can_summon_native(cx, false)
}

fn can_player_set_monster(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    player_can_summon_native(cx, true)
}

/// `Duel.IsPlayerCanFlipSummon(player[, card])`.
fn is_player_can_flip_summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        cx.push_boolean(false);
        return Ok(Flow::Return);
    }
    let ok = if cx.arg_count() == 1 {
        duel(cx)?.player_can_action(player, crate::types::constants::EFFECT_CANNOT_FLIP_SUMMON)
    } else {
        cx.check_count(2)?;
        let card = crate::ids::CardId::from_lua(cx, 2)?;
        duel(cx)?.player_can_flip_summon_card(player, card)
    };
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Duel.IsPlayerCanSpecialSummon(player[, sumtype, sumpos, toplayer, card])`.
fn is_player_can_special_summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        cx.push_boolean(false);
        return Ok(Flow::Return);
    }
    let ok = if cx.arg_count() == 1 {
        duel(cx)?.player_can_spsummon_any(player)
    } else {
        cx.check_count(5)?;
        let card = crate::ids::CardId::from_lua(cx, 5)?;
        let sumtype = u32::from_lua(cx, 2)?;
        let sumpos = u8::from_lua(cx, 3)?;
        let toplayer = u8::from_lua(cx, 4)?;
        duel(cx)?.player_can_spsummon_card(player, sumtype, u32::from(sumpos), toplayer, card)
    };
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Duel.IsPlayerCanSpecialSummonCount(player, count)`.
fn is_player_can_special_summon_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    let count = u32::from_lua(cx, 2)?;
    let ok = player <= 1 && duel(cx)?.player_can_spsummon_count(player, count);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Duel.IsPlayerCanAdditionalSummon(player)`.
fn is_player_can_additional_summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    let ok = player <= 1 && duel(cx)?.extra_summon_available(player);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

fn linked_cards_arg(cx: &mut Cx<'_>) -> Result<Option<Vec<crate::ids::CardId>>, ScriptError> {
    cx.check_count(3)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(None);
    }
    let loc = |cx: &mut Cx<'_>, i| -> Result<u8, ScriptError> {
        let l = u16::from_lua(cx, i)?;
        Ok(if l == 1 { crate::field::MZONE } else { l as u8 })
    };
    let (l1, l2) = (loc(cx, 2)?, loc(cx, 3)?);
    Ok(Some(duel(cx)?.field_linked_cards_lua(player, l1, l2)))
}

/// `Duel.GetLinkedGroup(player, location1, location2)`.
fn get_linked_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let Some(cards) = linked_cards_arg(cx)? else {
        return Ok(Flow::Return);
    };
    push_new_group(cx, cards)?;
    Ok(Flow::Return)
}

/// `Duel.GetLinkedGroupCount(player, location1, location2)`.
fn get_linked_group_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let Some(cards) = linked_cards_arg(cx)? else {
        return Ok(Flow::Return);
    };
    cx.push_integer(cards.len() as i64);
    Ok(Flow::Return)
}

fn linked_zone_native(cx: &mut Cx<'_>, free: bool) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let z = duel(cx)?.field_linked_zone_lua(player, free);
    cx.push_integer(i64::from(z));
    Ok(Flow::Return)
}

/// `Duel.GetLinkedZone(player)`.
fn get_linked_zone(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    linked_zone_native(cx, false)
}

/// `Duel.GetFreeLinkedZone(player)`.
fn get_free_linked_zone(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    linked_zone_native(cx, true)
}

/// `Duel.GetReleaseGroup` / `GetReleaseGroupCount`: `field::get_release_list(player, ..., hand, 0, 0, nullptr, nullptr, oppo, reason)`.
fn release_list_native(
    cx: &mut Cx<'_>,
) -> Result<Option<crate::processor::SummonReleaseList>, ScriptError> {
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(None);
    }
    let flag = |cx: &mut Cx<'_>, i: i32| -> Result<bool, ScriptError> {
        if cx.arg_count() >= i && !cx.is_nil(i) {
            bool::from_lua(cx, i)
        } else {
            Ok(false)
        }
    };
    let (hand, oppo) = (flag(cx, 2)?, flag(cx, 3)?);
    let reason =
        Option::<u32>::from_lua(cx, 4)?.unwrap_or(crate::types::constants::REASON_COST as u32);
    let cands = duel(cx)?.release_candidates(player, hand, oppo, false, &[], reason);
    Ok(Some(duel(cx)?.release_lists_from(&cands, reason)))
}

/// `Duel.GetReleaseGroup(player[, hand, oppo, reason])`.
fn get_release_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let Some(l) = release_list_native(cx)? else {
        return Ok(Flow::Return);
    };
    let mut cards = l.release;
    cards.extend(l.ex_list);
    cards.extend(l.oneof);
    cards.sort_unstable();
    cards.dedup();
    push_new_group(cx, cards)?;
    Ok(Flow::Return)
}

/// `Duel.GetReleaseGroupCount(player[, hand, oppo, reason])`: the count of `get_release_list` (a one-of card counts once).
fn get_release_group_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let Some(l) = release_list_native(cx)? else {
        return Ok(Flow::Return);
    };
    cx.push_integer(i64::from(l.rcount));
    Ok(Flow::Return)
}

/// `Duel.GetTributeGroup(card)`: every list of `get_summon_release_list` in one group.
fn get_tribute_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let target = crate::ids::CardId::from_lua(cx, 1)?;
    let (mut cards, ex_list, oneof, _) = duel(cx)?.summon_release_lists_lua(target, None, false);
    cards.extend(ex_list);
    cards.extend(oneof);
    cards.sort_unstable();
    cards.dedup();
    push_new_group(cx, cards)?;
    Ok(Flow::Return)
}

/// `Duel.GetTributeCount(card[, group, ex])`.
fn get_tribute_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let target = crate::ids::CardId::from_lua(cx, 1)?;
    let mg = if cx.arg_count() >= 2 && !cx.is_nil(2) {
        let g = crate::ids::GroupId::from_lua(cx, 2)?;
        Some(duel(cx)?.group_cards(g))
    } else {
        None
    };
    let ex = cx.arg_count() >= 3 && !cx.is_nil(3) && bool::from_lua(cx, 3)?;
    let (_, _, _, rcount) = duel(cx)?.summon_release_lists_lua(target, mg, ex);
    cx.push_integer(i64::from(rcount));
    Ok(Flow::Return)
}

fn optional_group_cards(
    cx: &mut Cx<'_>,
    idx: i32,
) -> Result<Option<Vec<crate::ids::CardId>>, ScriptError> {
    if cx.arg_count() >= idx && !cx.is_nil(idx) {
        let g = crate::ids::GroupId::from_lua(cx, idx)?;
        Ok(Some(duel(cx)?.group_cards(g)))
    } else {
        Ok(None)
    }
}

/// `Duel.CheckTribute(card, min[, max, group, to_player, zone])`.
fn check_tribute(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let target = crate::ids::CardId::from_lua(cx, 1)?;
    let min = u16::from_lua(cx, 2)?;
    let max = Option::<u16>::from_lua(cx, 3)?.unwrap_or(min);
    let mg = optional_group_cards(cx, 4)?;
    let controller = duel(cx)?.card_controller(target);
    let toplayer = Option::<u8>::from_lua(cx, 5)?.unwrap_or(controller);
    let zone = Option::<u32>::from_lua(cx, 6)?.unwrap_or(0x1f);
    let r = duel(cx)?.check_tribute_lua(target, min, max, mg, toplayer, zone);
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// `Duel.SelectTribute(player, card, min, max[, group, to_player, zone, cancelable])`.
fn select_tribute(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(4)?;
    let target = crate::ids::CardId::from_lua(cx, 2)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let (min, max) = (u16::from_lua(cx, 3)?, u16::from_lua(cx, 4)?);
    let mg = optional_group_cards(cx, 5)?;
    let toplayer = Option::<u8>::from_lua(cx, 6)?.unwrap_or(player);
    if toplayer > 1 {
        return Ok(Flow::Return);
    }
    let ex = toplayer != player;
    let zone = Option::<u32>::from_lua(cx, 7)?.unwrap_or(0x1f);
    let cancelable = opt_bool(cx, 8)?;
    let (release, ex_list, oneof, rcount) = duel(cx)?.summon_release_lists_lua(target, mg, ex);
    let lists = crate::processor::SummonReleaseList {
        release,
        ex_list,
        oneof,
        rcount,
    };
    duel(cx)?.start_select_tribute(player, cancelable, min, max, toplayer, zone, target, lists);
    Ok(Flow::YieldThen(select_matching_card_done))
}

/// `Duel.Readjust()`.
fn readjust(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let sent = duel(cx)?.lua_readjust().map_err(|m| ScriptError::new(&m))?;
    Ok(if sent { Flow::Yield } else { Flow::Return })
}

/// `Duel.AdjustInstantly([card])`.
fn adjust_instantly(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    if cx.arg_count() > 0 {
        let _ = crate::ids::CardId::from_lua(cx, 1)?;
    }
    duel(cx)?.lua_adjust_instantly();
    Ok(Flow::Return)
}

/// `Duel.SetSelectedCard(card_or_group)`.
fn set_selected_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.set_must_select_cards(cards);
    Ok(Flow::Return)
}

/// `Duel.GrabSelectedCard()`.
fn grab_selected_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let must = duel(cx)?.must_select_cards();
    duel(cx)?.set_must_select_cards(Vec::new());
    push_new_group(cx, must)?;
    Ok(Flow::Return)
}

/// `Duel.ChangeTargetCard(chain_count, group)`.
fn change_target_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let count = u8::from_lua(cx, 1)?;
    let g = crate::ids::GroupId::from_lua(cx, 2)?;
    let cards = duel(cx)?.group_cards(g);
    duel(cx)?.lua_change_target_cards(count, cards);
    Ok(Flow::Return)
}

/// `Duel.ChangeTargetPlayer(chain_count, player)`.
fn change_target_player(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 2)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let count = u8::from_lua(cx, 1)?;
    duel(cx)?.lua_change_target_player(count, player);
    Ok(Flow::Return)
}

/// `Duel.ChangeTargetParam(chain_count, param)`.
fn change_target_param(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let count = u8::from_lua(cx, 1)?;
    let param = i32::from_lua(cx, 2)?;
    duel(cx)?.lua_change_target_param(count, param);
    Ok(Flow::Return)
}

/// `Duel.CheckChainTarget(chain_count, card)`.
fn check_chain_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let count = u8::from_lua(cx, 1)?;
    let card = crate::ids::CardId::from_lua(cx, 2)?;
    let ok = duel(cx)?.lua_check_chain_target(count, card);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Duel.IsAbleToEnterBP()`.
fn is_able_to_enter_bp(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let ok = duel(cx)?.is_able_to_enter_bp();
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

fn lp_change_native(cx: &mut Cx<'_>, recover: bool) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(3)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let amount = i64::from_lua(cx, 2)?;
    let amount = if amount > 0 { amount as u32 } else { 0 };
    let reason = u32::from_lua(cx, 3)?;
    let is_step = <Option<bool>>::from_lua(cx, 4)?.unwrap_or(false);
    let rp = <Option<u8>>::from_lua(cx, 5)?.filter(|&r| r <= 2);
    duel(cx)?.script_lp_change(p, amount, recover, reason, rp, is_step);
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.MajesticCopy(card, source[, reset, count])`: copies the source's initial effects onto the card.
fn majestic_copy(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let target = crate::ids::CardId::from_lua(cx, 1)?;
    let source = crate::ids::CardId::from_lua(cx, 2)?;
    let (mut reset, count) = match Option::<u32>::from_lua(cx, 3)? {
        Some(r) => (r, Option::<u16>::from_lua(cx, 4)?.unwrap_or(1)),
        None => {
            use crate::types::constants as k;
            (
                (k::RESET_EVENT
                    + 0x1fe_0000
                    + k::RESET_PHASE
                    + k::PHASE_END
                    + k::RESET_SELF_TURN
                    + k::RESET_OPPO_TURN) as u32,
                1,
            )
        }
    };
    let (rp, sot) = (
        crate::types::constants::RESET_PHASE as u32,
        (crate::types::constants::RESET_SELF_TURN | crate::types::constants::RESET_OPPO_TURN)
            as u32,
    );
    if reset & rp != 0 && reset & sot == 0 {
        reset |= sot;
    }
    for e in duel(cx)?.majestic_source_effects(source) {
        let (clone, _handle) = super::effect::clone_effect_object(cx, e)?;
        duel(cx)?
            .majestic_register(target, clone, reset, count)
            .map_err(ScriptError::new)?;
    }
    Ok(Flow::Return)
}

/// `Duel.RDComplete()`: runs the reserved step-form damage and recover units.
fn rd_complete(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    duel(cx)?.rd_complete();
    Ok(Flow::Yield)
}

/// `Duel.Damage(player, amount, reason[, is_step[, reason_player]])`.
fn damage(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    lp_change_native(cx, false)
}

/// `Duel.Recover(player, amount, reason[, is_step[, reason_player]])`.
fn recover(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    lp_change_native(cx, true)
}

/// `Duel.IsPlayerAffectedByEffect(player, code)`: the first such effect, or nil.
fn is_player_affected_by_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        cx.push_nil();
        return Ok(Flow::Return);
    }
    let code = u32::from_lua(cx, 2)?;
    let d = duel(cx)?;
    let first = d.player_affected_by_effect(p, code);
    let handle = match first {
        Some(e) => super::card::effect_object(cx, e)?,
        None => crate::script::lua::ObjHandle::default(),
    };
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// `Duel.GetPlayerEffect(player[, code = 0])`: every such effect, or nil.
fn get_player_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        cx.push_nil();
        return Ok(Flow::Return);
    }
    let code = <Option<u32>>::from_lua(cx, 2)?.unwrap_or(0);
    let effects = duel(cx)?.player_effects_any_code(p, code);
    if effects.is_empty() {
        cx.push_nil();
        return Ok(Flow::Return);
    }
    for e in effects {
        let handle = super::card::effect_object(cx, e)?;
        cx.push_object(&handle);
    }
    Ok(Flow::Return)
}

/// The parameters shared by `Duel.SpecialSummon` and `Duel.SpecialSummonStep`.
fn special_summon_params(
    cx: &mut Cx<'_>,
) -> Result<Option<(u32, u8, u8, bool, bool, u32, u32)>, ScriptError> {
    cx.check_count(7)?;
    let sumtype = u32::from_lua(cx, 2)?;
    let sumplayer = u8::from_lua(cx, 3)?;
    if sumplayer >= 2 {
        return Ok(None);
    }
    let playerid = u8::from_lua(cx, 4)?;
    let nocheck = bool::from_lua(cx, 5)?;
    let nolimit = bool::from_lua(cx, 6)?;
    let positions = u8::from_lua(cx, 7)?;
    let zone = <Option<u32>>::from_lua(cx, 8)?.unwrap_or(0xff);
    Ok(Some((
        sumtype,
        sumplayer,
        playerid,
        nocheck,
        nolimit,
        u32::from(positions),
        zone,
    )))
}

/// `Duel.SpecialSummon(cards, sumtype, sumplayer, player, nocheck, nolimit, positions[, zone])`.
fn special_summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    let Some((sumtype, sumplayer, playerid, nocheck, nolimit, positions, zone)) =
        special_summon_params(cx)?
    else {
        return Ok(Flow::Return);
    };
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.script_special_summon(
        cards, sumtype, sumplayer, playerid, nocheck, nolimit, positions, zone,
    );
    Ok(Flow::YieldThen(draw_done))
}

/// The continuation of `Duel.SpecialSummonStep`.
fn special_summon_step_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let ok = duel(cx)?.script_returns_i32() != 0;
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Duel.SpecialSummonStep(card, sumtype, sumplayer, player, nocheck, nolimit, positions[, zone])`.
fn special_summon_step(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    let card = crate::ids::CardId::from_lua(cx, 1)?;
    let Some((sumtype, sumplayer, playerid, nocheck, nolimit, positions, zone)) =
        special_summon_params(cx)?
    else {
        return Ok(Flow::Return);
    };
    duel(cx)?.script_special_summon_step(
        card, sumtype, sumplayer, playerid, nocheck, nolimit, positions, zone,
    );
    Ok(Flow::YieldThen(special_summon_step_done))
}

/// `Duel.SpecialSummonComplete()`.
fn special_summon_complete(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    if !duel(cx)?.script_special_summon_complete() {
        cx.push_integer(0);
        return Ok(Flow::Return);
    }
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.GetOperatedGroup()`.
fn get_operated_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let cards = duel(cx)?.operated_cards();
    let id = duel(cx)?.new_group(cards);
    let handle = cx.register_object(crate::script::lua::ObjKind::Group, id.0, true);
    duel(cx)?.set_group_handle(id, handle.clone());
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// `Duel.RegisterEffect(effect, player)`: players other than 0 and 1 are ignored.
fn register_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let effect = crate::ids::EffectId::from_lua(cx, 1)?;
    let player = u8::from_lua(cx, 2)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    if duel(cx)?.effect_mut(effect).is_none() {
        return Err(ScriptError::new("Attempting to access deleted object."));
    }
    duel(cx)?
        .register_global_effect(effect, player)
        .map_err(ScriptError::new)?;
    Ok(Flow::Return)
}

/// `Duel.GetReasonEffect()`: the effect being resolved, or nil.
fn get_reason_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let handle = match duel(cx)?.reason_effect() {
        Some(e) => super::card::effect_object(cx, e)?,
        None => crate::script::lua::ObjHandle::default(),
    };
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// `Duel.IsPlayerCanDraw(player[, count = 0])`.
fn is_player_can_draw(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    let count = <Option<u32>>::from_lua(cx, 2)?.unwrap_or(0);
    let can = player <= 1 && duel(cx)?.player_can_draw(player, count);
    cx.push_boolean(can);
    Ok(Flow::Return)
}

fn is_player_can_discard_deck_impl(cx: &mut Cx<'_>, as_cost: bool) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    let count = u32::from_lua(cx, 2)?;
    if player > 1 {
        cx.push_boolean(false);
        return Ok(Flow::Return);
    }
    match duel(cx)?.player_can_discard_deck(player, count, as_cost) {
        Some(b) => cx.push_boolean(b),
        None => {
            return Err(ScriptError::new(
                "Graveyard redirect effects are not ported yet",
            ))
        }
    }
    Ok(Flow::Return)
}

/// `Duel.Overlay(target, materials[, send_materials_to_grave])`.
fn overlay(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let target = crate::ids::CardId::from_lua(cx, 1)?;
    if duel(cx)?.card_overlay_target(target).is_some() {
        return Err(ScriptError::new(
            "Attempt to overlay materials to a card that is an overlay material.",
        ));
    }
    let materials = card_or_group(cx, 2)?;
    let to_grave = opt_bool(cx, 3)?;
    if materials.contains(&target) {
        return Err(ScriptError::new("Attempt to overlay a card with itself."));
    }
    duel(cx)?.start_overlay(target, materials, to_grave);
    Ok(Flow::Yield)
}

type OverlayParams = (u8, bool, bool, Option<Vec<crate::ids::CardId>>);

fn overlay_params(cx: &mut Cx<'_>) -> Result<Option<OverlayParams>, ScriptError> {
    cx.check_count(3)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(None);
    }
    let (own, oppo) = (u8::from_lua(cx, 2)? != 0, u8::from_lua(cx, 3)? != 0);
    let group = optional_group_cards(cx, 4)?;
    Ok(Some((player, own, oppo, group)))
}

fn overlay_args(cx: &mut Cx<'_>) -> Result<Option<Vec<crate::ids::CardId>>, ScriptError> {
    let Some((player, own, oppo, group)) = overlay_params(cx)? else {
        return Ok(None);
    };
    Ok(Some(duel(cx)?.overlay_cards(player, own, oppo, group)))
}

/// Whether `player` can remove `count` overlay materials (`field::is_player_can_remove_overlay_card`).
fn can_remove_overlay(
    cx: &mut Cx<'_>,
    player: u8,
    own: bool,
    oppo: bool,
    group: Option<Vec<crate::ids::CardId>>,
    count: u16,
    reason: u32,
) -> Result<bool, ScriptError> {
    let d = duel(cx)?;
    if d.get_overlay_count(player, own, oppo, group) >= usize::from(count) {
        return Ok(true);
    }
    Ok(d.remove_overlay_replace_available(player, count, reason))
}

/// `Duel.CheckRemoveOverlayCard(player, self, oppo, count, reason[, group])`.
fn check_remove_overlay_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(5)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let (own, oppo) = (u8::from_lua(cx, 2)? != 0, u8::from_lua(cx, 3)? != 0);
    let count = u16::from_lua(cx, 4)?;
    let reason = u32::from_lua(cx, 5)?;
    let group = optional_group_cards(cx, 6)?;
    let ok = can_remove_overlay(cx, player, own, oppo, group, count, reason)?;
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Duel.RemoveOverlayCard(player, self, oppo, min, max, reason[, group])`.
fn remove_overlay_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(6)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let (own, oppo) = (u8::from_lua(cx, 2)? != 0, u8::from_lua(cx, 3)? != 0);
    let (min, max) = (u16::from_lua(cx, 4)?, u16::from_lua(cx, 5)?);
    let reason = u32::from_lua(cx, 6)?;
    let group = optional_group_cards(cx, 7)?;
    duel(cx)?.start_remove_overlay(reason, group, player, own, oppo, min, max);
    Ok(Flow::YieldThen(draw_done))
}

fn equip_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let ok = duel(cx)?.script_returns_i32() != 0;
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Duel.Equip(player, equip_card, target[, up[, step]])`.
fn equip(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(3)?;
    let equip_card = crate::ids::CardId::from_lua(cx, 2)?;
    let target = crate::ids::CardId::from_lua(cx, 3)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let up = Option::<bool>::from_lua(cx, 4)?.unwrap_or(true);
    let step = Option::<bool>::from_lua(cx, 5)?.unwrap_or(false);
    duel(cx)?.start_equip(player, equip_card, target, up, step);
    Ok(Flow::YieldThen(equip_done))
}

/// `Duel.EquipComplete()`.
fn equip_complete(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    Ok(if duel(cx)?.equip_complete() {
        Flow::Yield
    } else {
        Flow::Return
    })
}

/// `Duel.NegateAttack()`.
fn negate_attack(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    duel(cx)?.start_attack_disable();
    Ok(Flow::YieldThen(equip_done))
}

/// `Duel.GetBattledCount(player)`.
fn get_battled_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let n = duel(cx)?.battled_count(player);
    cx.push_integer(i64::from(n));
    Ok(Flow::Return)
}

/// `Duel.GetOverlayCount(player, self, oppo[, group])`.
fn get_overlay_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let Some((player, own, oppo, group)) = overlay_params(cx)? else {
        return Ok(Flow::Return);
    };
    let count = duel(cx)?.get_overlay_count(player, own, oppo, group);
    cx.push_integer(count as i64);
    Ok(Flow::Return)
}

/// `Duel.GetOverlayGroup(player, self, oppo[, group])`.
fn get_overlay_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let Some(cards) = overlay_args(cx)? else {
        return Ok(Flow::Return);
    };
    push_new_group(cx, cards)?;
    Ok(Flow::Return)
}

/// `Duel.MoveToField(card, move_player, player, location, positions, enable[, zone])`.
fn move_to_field(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(6)?;
    let card = crate::ids::CardId::from_lua(cx, 1)?;
    let move_player = u8::from_lua(cx, 2)?;
    let player = u8::from_lua(cx, 3)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let dest = u16::from_lua(cx, 4)?;
    let positions = u8::from_lua(cx, 5)?;
    let enable = bool::from_lua(cx, 6)?;
    let zone = <Option<u32>>::from_lua(cx, 7)?.unwrap_or(0xff);
    duel(cx)?
        .move_to_field_lua(card, move_player, player, dest, positions, enable, zone)
        .map_err(ScriptError::new)?;
    Ok(Flow::YieldThen(move_to_field_done))
}

fn move_to_field_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let r = duel(cx)?.last_return_bool();
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// `Duel.SwapSequence(card1, card2)`.
fn swap_sequence(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let a = crate::ids::CardId::from_lua(cx, 1)?;
    let b = crate::ids::CardId::from_lua(cx, 2)?;
    duel(cx)?.swap_sequence(a, b);
    Ok(Flow::Return)
}

/// `Duel.SwapDeckAndGrave(player)`.
fn swap_deck_and_grave(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    if p <= 1 {
        duel(cx)?.swap_deck_and_grave(p);
    }
    Ok(Flow::Return)
}

/// `Duel.ShuffleSetCard(group)`.
fn shuffle_set_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let g = crate::ids::GroupId::from_lua(cx, 1)?;
    duel(cx)?.shuffle_set_cards(g);
    Ok(Flow::Yield)
}

/// `Duel.MoveSequence(card, sequence[, location])`.
fn move_sequence(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let card = crate::ids::CardId::from_lua(cx, 1)?;
    let seq = u8::from_lua(cx, 2)?;
    let loc = <Option<u16>>::from_lua(cx, 3)?;
    let r = duel(cx)?
        .move_sequence(card, seq, loc)
        .map_err(ScriptError::new)?;
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// `Duel.CheckEvent(code[, get_info])`.
fn check_event(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let code = u32::from_lua(cx, 1)?;
    let info = <Option<bool>>::from_lua(cx, 2)?.unwrap_or(false);
    let found = duel(cx)?.check_event(code);
    let Some(ev) = found else {
        cx.push_boolean(false);
        return Ok(Flow::Return);
    };
    cx.push_boolean(true);
    if info {
        match ev.event_cards {
            Some(g) => {
                let h = duel(cx)?.group_handle(g);
                cx.push_object(&h);
            }
            None => cx.push_nil(),
        }
        cx.push_integer(i64::from(ev.event_player));
        cx.push_integer(i64::from(ev.event_value));
        match ev.reason_effect {
            Some(e) => {
                let h = super::card::effect_object(cx, e)?;
                cx.push_object(&h);
            }
            None => cx.push_nil(),
        }
        cx.push_integer(i64::from(ev.reason));
        cx.push_integer(i64::from(ev.reason_player));
    }
    Ok(Flow::Return)
}

/// `Duel.RaiseEvent(card_or_group, code, effect, reason, reason_player, event_player, value)`.
fn raise_event(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    cx.check_action_permission()?;
    cx.check_count(7)?;
    let code = u32::from_lua(cx, 2)?;
    let effect = <Option<crate::ids::EffectId>>::from_lua(cx, 3)?;
    let reason = u32::from_lua(cx, 4)?;
    let rp = u8::from_lua(cx, 5)?;
    let ep = u8::from_lua(cx, 6)?;
    let ev = u32::from_lua(cx, 7)?;
    let cards = match cx.object(1) {
        Some(ObjRef::Deleted) => {
            return Err(ScriptError::new("Attempting to access deleted object."))
        }
        Some(ObjRef::Live(ObjKind::Card, id)) => vec![crate::ids::CardId(id)],
        Some(ObjRef::Live(ObjKind::Group, id)) => duel(cx)?.group_cards(crate::ids::GroupId(id)),
        _ => return Err(cx.param_error_for(1, "Card\" or \"Group")),
    };
    duel(cx)?.raise_event_lua(cards, code, effect, reason, rp, ep, ev);
    Ok(Flow::Yield)
}

/// `Duel.RaiseSingleEvent(card, code, effect, reason, reason_player, event_player, value)`.
fn raise_single_event(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(7)?;
    let card = crate::ids::CardId::from_lua(cx, 1)?;
    let code = u32::from_lua(cx, 2)?;
    let effect = <Option<crate::ids::EffectId>>::from_lua(cx, 3)?;
    let reason = u32::from_lua(cx, 4)?;
    let rp = u8::from_lua(cx, 5)?;
    let ep = u8::from_lua(cx, 6)?;
    let ev = u32::from_lua(cx, 7)?;
    duel(cx)?.raise_single_event_lua(card, code, effect, reason, rp, ep, ev);
    Ok(Flow::Yield)
}

/// `Duel.TossCoin(player, count)`.
fn toss_coin(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    let count = u8::from_lua(cx, 2)?;
    if player > 1 || count == 0 {
        return Ok(Flow::Return);
    }
    duel(cx)?.script_toss_coin(player, count.min(5));
    Ok(Flow::YieldThen(toss_coin_done))
}

fn toss_coin_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    for r in duel(cx)?.coin_results() {
        cx.push_integer(i64::from(r));
    }
    Ok(Flow::Return)
}

/// `Duel.TossDice(player, count1[, count2])`.
fn toss_dice(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    let count1 = u8::from_lua(cx, 2)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let count2 = <Option<u8>>::from_lua(cx, 3)?.unwrap_or(0);
    duel(cx)?.script_toss_dice(player, count1, count2);
    Ok(Flow::YieldThen(toss_dice_done))
}

fn toss_dice_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    for r in duel(cx)?.dice_results() {
        cx.push_integer(i64::from(r));
    }
    Ok(Flow::Return)
}

/// `Duel.GetCoinResult()`.
fn get_coin_result(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    toss_coin_done(cx)
}

/// `Duel.SetCoinResult(...)`.
fn set_coin_result(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let expected = duel(cx)?.coin_results().len();
    let passed = cx.arg_count();
    if passed as usize != expected {
        return Err(ScriptError::new(&format!(
            "The number of coin results passed didn't match the expected amount of {expected}. (Passed {passed})"
        )));
    }
    let mut v = Vec::with_capacity(expected);
    for i in 1..=passed {
        v.push(u8::from_lua(cx, i)? != 0);
    }
    duel(cx)?.set_coin_results(v);
    Ok(Flow::Return)
}

/// `Duel.SetDiceResult(...)`.
fn set_dice_result(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let expected = duel(cx)?.dice_results().len();
    let passed = cx.arg_count();
    if passed as usize != expected {
        return Err(ScriptError::new(&format!(
            "The number of dice results passed didn't match the expected amount of {expected}. (Passed {passed})"
        )));
    }
    let mut v = Vec::with_capacity(expected);
    for i in 1..=passed {
        v.push(u8::from_lua(cx, i)?);
    }
    duel(cx)?.set_dice_results(v);
    Ok(Flow::Return)
}

/// `Duel.GetDiceResult()`.
fn get_dice_result(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    toss_dice_done(cx)
}

/// `Duel.SortDecktop(sort_player, target_player, count)` and `Duel.SortDeckbottom(...)`.
fn sort_deck_native(cx: &mut Cx<'_>, bottom: bool) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(3)?;
    let sort_player = u8::from_lua(cx, 1)?;
    let target_player = u8::from_lua(cx, 2)?;
    let count = u16::from_lua(cx, 3)?;
    if sort_player > 1 || target_player > 1 || !(1..=64).contains(&count) {
        return Ok(Flow::Return);
    }
    duel(cx)?.script_sort_deck(sort_player, target_player, count, bottom);
    Ok(Flow::Yield)
}

fn sort_decktop(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    sort_deck_native(cx, false)
}

fn sort_deckbottom(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    sort_deck_native(cx, true)
}

/// The shared shape of `Duel.IsPlayerCanRelease` / `Remove` / `SendtoHand` / `SendtoGrave` / `SendtoDeck` and
/// `Duel.CanPlayerSetSpellTrap`: with one argument the player-level check, with a card the per-card check.
fn player_can_do(cx: &mut Cx<'_>, code: u64, name: &str) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        cx.push_boolean(false);
        return Ok(Flow::Return);
    }
    let card = if cx.arg_count() == 1 {
        None
    } else {
        cx.check_count(2)?;
        Some(crate::ids::CardId::from_lua(cx, 2)?)
    };
    match duel(cx)?.player_can_do(player, code, card) {
        Some(b) => cx.push_boolean(b),
        None => {
            return Err(ScriptError::new(format!(
                "{name} effects with a target function are not ported yet"
            )))
        }
    }
    Ok(Flow::Return)
}

/// `Duel.IsPlayerCanSendtoX(player[, card[, reason[, effect]]])`: one argument is `is_player_can_action`.
fn player_can_send(cx: &mut Cx<'_>, code: u64, name: &str, kind: u8) -> Result<Flow, ScriptError> {
    if cx.arg_count() <= 1 {
        return player_can_do(cx, code, name);
    }
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        cx.push_boolean(false);
        return Ok(Flow::Return);
    }
    let card = crate::ids::CardId::from_lua(cx, 2)?;
    let reason =
        <Option<u32>>::from_lua(cx, 3)?.unwrap_or(crate::types::constants::REASON_EFFECT as u32);
    let effect = <Option<crate::ids::EffectId>>::from_lua(cx, 4)?;
    let b = duel(cx)?.player_can_send_to_lua(kind, player, card, reason, effect);
    cx.push_boolean(b);
    Ok(Flow::Return)
}

fn is_player_can_release(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    if cx.arg_count() <= 1 {
        return player_can_do(
            cx,
            crate::types::constants::EFFECT_CANNOT_RELEASE,
            "EFFECT_CANNOT_RELEASE",
        );
    }
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        cx.push_boolean(false);
        return Ok(Flow::Return);
    }
    let card = crate::ids::CardId::from_lua(cx, 2)?;
    let reason =
        <Option<u32>>::from_lua(cx, 3)?.unwrap_or(crate::types::constants::REASON_COST as u32);
    let effect = <Option<crate::ids::EffectId>>::from_lua(cx, 4)?;
    let b = duel(cx)?.player_can_release_lua(player, card, reason, effect);
    cx.push_boolean(b);
    Ok(Flow::Return)
}

fn is_player_can_remove(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    player_can_send(
        cx,
        crate::types::constants::EFFECT_CANNOT_REMOVE,
        "EFFECT_CANNOT_REMOVE",
        3,
    )
}

fn is_player_can_sendto_hand(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    player_can_send(
        cx,
        crate::types::constants::EFFECT_CANNOT_TO_HAND,
        "EFFECT_CANNOT_TO_HAND",
        1,
    )
}

fn is_player_can_sendto_grave(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    player_can_send(
        cx,
        crate::types::constants::EFFECT_CANNOT_TO_GRAVE,
        "EFFECT_CANNOT_TO_GRAVE",
        0,
    )
}

fn is_player_can_sendto_deck(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    player_can_send(
        cx,
        crate::types::constants::EFFECT_CANNOT_TO_DECK,
        "EFFECT_CANNOT_TO_DECK",
        2,
    )
}

fn can_player_set_spell_trap(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    player_can_do(
        cx,
        crate::types::constants::EFFECT_CANNOT_SSET,
        "EFFECT_CANNOT_SSET",
    )
}

/// `Duel.AnnounceRace(player, count, available)`.
fn announce_race(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(3)?;
    let player = u8::from_lua(cx, 1)?;
    let available = u64::from_lua(cx, 3)?;
    if available & !crate::types::constants::RACE_ALL != 0 {
        return Err(ScriptError::new("Passed an invalid race."));
    }
    let count = u8::from_lua(cx, 2)?.min(available.count_ones() as u8);
    duel(cx)?.start_announce_mask(player, count, available, false);
    Ok(Flow::YieldThen(announce_race_done))
}

fn announce_race_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let v = duel(cx)?.last_return_u64();
    cx.push_integer(v as i64);
    Ok(Flow::Return)
}

/// `Duel.AnnounceAttribute(player, count, available)`.
fn announce_attribute(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(3)?;
    let player = u8::from_lua(cx, 1)?;
    let available = u32::from_lua(cx, 3)?;
    if u64::from(available) & !crate::types::constants::ATTRIBUTE_ALL != 0 {
        return Err(ScriptError::new("Passed an invalid attribute."));
    }
    let count = u8::from_lua(cx, 2)?.min(available.count_ones() as u8);
    duel(cx)?.start_announce_mask(player, count, u64::from(available), true);
    Ok(Flow::YieldThen(announce_attribute_done))
}

fn announce_attribute_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let v = duel(cx)?.last_return_u64() as u32;
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}

/// `Duel.SelectCardsFromCodes(player, min, max, cancelable, return_index, ...)`.
fn select_cards_from_codes(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(6)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let min = u16::from_lua(cx, 2)?;
    let max = u16::from_lua(cx, 3)?;
    let cancelable = bool::from_lua(cx, 4)?;
    let mut codes: Vec<u32> = Vec::new();
    cx.for_each_table_or_stack(6, |cx| {
        codes.push(u32::from_lua(cx, -1)?);
        Ok(())
    })?;
    duel(cx)?.start_select_card_codes(player, min, max, cancelable, codes);
    Ok(Flow::YieldThen(select_cards_from_codes_done))
}

fn select_cards_from_codes_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let (canceled, list) = duel(cx)?.return_card_codes();
    if canceled {
        cx.push_nil();
        return Ok(Flow::Return);
    }
    let ret_index = bool::from_lua(cx, 5)?;
    for (code, index) in list {
        if ret_index {
            cx.push_integer_map(&[(1, i64::from(code)), (2, i64::from(index))]);
        } else {
            cx.push_integer(i64::from(code));
        }
    }
    Ok(Flow::Return)
}

/// The card or group in a release call's exception slot.
fn release_exceptions(cx: &mut Cx<'_>, idx: i32) -> Result<Vec<crate::ids::CardId>, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    match cx.object(idx) {
        Some(ObjRef::Deleted) => Err(ScriptError::new("Attempting to access deleted object.")),
        Some(ObjRef::Live(ObjKind::Card, id)) => Ok(vec![crate::ids::CardId(id)]),
        Some(ObjRef::Live(ObjKind::Group, id)) => {
            Ok(duel(cx)?.group_cards(crate::ids::GroupId(id)))
        }
        _ => Ok(Vec::new()),
    }
}

fn optional_card(cx: &mut Cx<'_>, idx: i32) -> Option<crate::ids::CardId> {
    use crate::script::lua::{ObjKind, ObjRef};
    match cx.object(idx) {
        Some(ObjRef::Live(ObjKind::Card, id)) => Some(crate::ids::CardId(id)),
        _ => None,
    }
}

fn opt_bool(cx: &mut Cx<'_>, idx: i32) -> Result<bool, ScriptError> {
    if cx.arg_count() >= idx && !cx.is_nil(idx) {
        bool::from_lua(cx, idx)
    } else {
        Ok(false)
    }
}

/// The matching release candidates of `Duel.CheckReleaseGroup`/`SelectReleaseGroup` (`field::get_release_list`'s lists).
fn release_matches(
    cx: &mut Cx<'_>,
    player: u8,
    use_hand: bool,
    use_oppo: bool,
    exclude: &[crate::ids::CardId],
    extra_from: i32,
    extra: i32,
) -> Result<crate::processor::SummonReleaseList, ScriptError> {
    if !cx.is_nil(2) && !cx.is_function(2) {
        return Err(cx.param_error_for(2, "Function"));
    }
    let has_filter = !cx.is_nil(2);
    let reason = crate::types::constants::REASON_EFFECT as u32;
    let cands =
        duel(cx)?.release_candidates(player, use_hand, use_oppo, has_filter, exclude, reason);
    let mut found = Vec::new();
    for (c, extra_release) in cands {
        if has_filter {
            let h = duel(cx)?.card_handle(c);
            match cx.check_matching(2, &h, extra_from, extra) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(lines) => {
                    for m in lines {
                        duel(cx)?.log_from_script(&m);
                    }
                    continue;
                }
            }
        }
        found.push((c, extra_release));
    }
    Ok(duel(cx)?.release_lists_from(&found, reason))
}

fn check_release_group_impl(cx: &mut Cx<'_>, mut use_hand: bool) -> Result<Flow, ScriptError> {
    cx.check_count(4)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let min = u16::from_lua(cx, 3)?;
    let mut last = 4;
    let (mut check_field, mut to_check, mut toplayer, mut zone, mut use_oppo) =
        (false, None, player, 0xffu32, false);
    if cx.is_boolean(4) {
        use_hand = bool::from_lua(cx, 4)?;
        check_field = opt_bool(cx, 6)?;
        to_check = optional_card(cx, 7);
        toplayer = Option::<u8>::from_lua(cx, 8)?.unwrap_or(player);
        zone = Option::<u32>::from_lua(cx, 9)?.unwrap_or(0xff);
        use_oppo = opt_bool(cx, 10)?;
        last = 11;
    }
    let exclude = release_exceptions(cx, last)?;
    let extra = (cx.arg_count() - last).max(0);
    let lists = release_matches(cx, player, use_hand, use_oppo, &exclude, last + 1, extra)?;
    let result =
        duel(cx)?.check_release_list_lua(player, min, lists, check_field, to_check, toplayer, zone);
    duel(cx)?.set_must_select_cards(Vec::new());
    cx.push_boolean(result);
    Ok(Flow::Return)
}

/// `Duel.CheckReleaseGroup(player, f, min[, use_hand, max, check_field, to_check, to_player, zone, use_oppo], exception, ...)`.
fn check_release_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    check_release_group_impl(cx, false)
}

fn check_release_group_ex(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    check_release_group_impl(cx, true)
}

fn select_release_group_impl(cx: &mut Cx<'_>, mut use_hand: bool) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(5)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let mut last = 5;
    let (mut cancelable, mut check_field, mut to_check, mut toplayer, mut zone, mut use_oppo) =
        (false, false, None, player, 0xffu32, false);
    if cx.is_boolean(5) {
        use_hand = bool::from_lua(cx, 5)?;
        cancelable = opt_bool(cx, 6)?;
        check_field = opt_bool(cx, 7)?;
        to_check = optional_card(cx, 8);
        toplayer = Option::<u8>::from_lua(cx, 9)?.unwrap_or(player);
        zone = Option::<u32>::from_lua(cx, 10)?.unwrap_or(0xff);
        use_oppo = opt_bool(cx, 11)?;
        last = 12;
    }
    let exclude = release_exceptions(cx, last)?;
    let extra = (cx.arg_count() - last).max(0);
    let (min, max) = (u16::from_lua(cx, 3)?, u16::from_lua(cx, 4)?);
    let lists = release_matches(cx, player, use_hand, use_oppo, &exclude, last + 1, extra)?;
    duel(cx)?.start_select_release(
        player,
        cancelable,
        min,
        max,
        lists,
        check_field,
        to_check,
        toplayer,
        zone,
    );
    Ok(Flow::YieldThen(select_release_group_done))
}

fn select_release_group_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let cancelable = cx.is_boolean(5) && opt_bool(cx, 6)?;
    let (canceled, list) = duel(cx)?.return_cards();
    if canceled && cancelable {
        cx.push_nil();
    } else {
        push_new_group(cx, if canceled { Vec::new() } else { list })?;
    }
    Ok(Flow::Return)
}

/// `Duel.SelectReleaseGroup(player, f, min, max[, use_hand, cancelable, check_field, to_check, to_player, zone, use_oppo], exception, ...)`.
fn select_release_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    select_release_group_impl(cx, false)
}

fn select_release_group_ex(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    select_release_group_impl(cx, true)
}

/// `Duel.AnnounceCard(player[, type | opcodes...])`.
fn announce_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use crate::types::constants as c;
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    let top = cx.arg_count();
    let mut options: Vec<u64> = Vec::new();
    if top > 2 || cx.is_table(2) {
        cx.for_each_table_or_stack(2, |cx| {
            options.push(u64::from_lua(cx, -1)?);
            Ok(())
        })?;
    } else {
        let ttype = if top == 2 {
            u64::from(u32::from_lua(cx, 2)?)
        } else {
            c::TYPE_MONSTER | c::TYPE_SPELL | c::TYPE_TRAP
        };
        options.push(ttype);
        options.push(c::OPCODE_ISTYPE);
    }
    let mut size: i32 = 0;
    let mut has_opcodes = false;
    for &op in &options {
        if op != c::OPCODE_ALLOW_ALIASES && op != c::OPCODE_ALLOW_TOKENS {
            has_opcodes = true;
        }
        match op {
            c::OPCODE_ADD
            | c::OPCODE_SUB
            | c::OPCODE_MUL
            | c::OPCODE_DIV
            | c::OPCODE_AND
            | c::OPCODE_OR
            | c::OPCODE_BAND
            | c::OPCODE_BOR
            | c::OPCODE_BXOR
            | c::OPCODE_LSHIFT
            | c::OPCODE_RSHIFT => size -= 1,
            c::OPCODE_NEG
            | c::OPCODE_NOT
            | c::OPCODE_BNOT
            | c::OPCODE_ISCODE
            | c::OPCODE_ISSETCARD
            | c::OPCODE_ISTYPE
            | c::OPCODE_ISRACE
            | c::OPCODE_ISATTRIBUTE
            | c::OPCODE_ALLOW_ALIASES
            | c::OPCODE_ALLOW_TOKENS => {}
            _ => size += 1,
        }
        if size <= 0 {
            break;
        }
    }
    if size != 1 && has_opcodes {
        return Err(ScriptError::new("Parameters are invalid."));
    }
    if !has_opcodes {
        options.push(c::TYPE_MONSTER | c::TYPE_SPELL | c::TYPE_TRAP);
        options.push(c::OPCODE_ISTYPE);
    }
    duel(cx)?.start_announce_card(player, options);
    Ok(Flow::YieldThen(announce_card_done))
}

fn announce_card_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let n = duel(cx)?.script_returns_i32();
    cx.push_integer(i64::from(n));
    Ok(Flow::Return)
}

/// `Duel.RockPaperScissors(repeat)`: 0 when the first player wins, 1 for the second, 2 for a tie.
fn rock_paper_scissors(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    // upstream `lua_get<bool, true>`: the argument defaults to true (a tie repeats the game)
    let repeat = if cx.arg_count() >= 1 && !cx.is_nil(1) {
        bool::from_lua(cx, 1)?
    } else {
        true
    };
    duel(cx)?.start_rock_paper_scissors(repeat);
    Ok(Flow::YieldThen(rps_done))
}

fn rps_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let v = duel(cx)?.last_return_value();
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}

/// `Duel.AnnounceNumber(player, ...)`.
fn announce_number(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    let mut options: Vec<u64> = Vec::new();
    cx.for_each_table_or_stack(2, |cx| {
        options.push(u64::from_lua(cx, -1)?);
        Ok(())
    })?;
    duel(cx)?.start_announce_number(player, options);
    Ok(Flow::YieldThen(announce_number_done))
}

fn announce_number_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    // `select_options[returns]` and the index; `select_option_chosen` reads the same state
    let (ret, chosen) = duel(cx)?.select_option_chosen();
    cx.push_integer(chosen.map_or(0, |v| v as i64));
    cx.push_integer(i64::from(ret));
    Ok(Flow::Return)
}

/// `Duel.AnnounceNumberRange(player[, min[, max[, excluded...]]])` (also `Duel.AnnounceLevel`).
fn announce_number_range(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    let mut min = <Option<u32>>::from_lua(cx, 2)?.unwrap_or(1);
    let mut max = <Option<u32>>::from_lua(cx, 3)?.unwrap_or(12);
    if min > max {
        std::mem::swap(&mut min, &mut max);
    }
    let mut excluded = std::collections::BTreeSet::new();
    cx.for_each_table_or_stack(4, |cx| {
        if !cx.is_nil(-1) {
            let v = u32::from_lua(cx, -1)?;
            if v >= min && v <= max {
                excluded.insert(v);
            }
        }
        Ok(())
    })?;
    let options: Vec<u64> = (min..=max)
        .filter(|v| !excluded.contains(v))
        .map(u64::from)
        .collect();
    if options.is_empty() {
        return Ok(Flow::Return);
    }
    duel(cx)?.start_announce_number(player, options);
    Ok(Flow::YieldThen(announce_number_done))
}

/// `Duel.AnnounceType(player)`.
fn announce_type(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    duel(cx)?.start_select_option(player, vec![70, 71, 72]);
    Ok(Flow::YieldThen(announce_type_done))
}

fn announce_type_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let player = u8::from_lua(cx, 1)?;
    let (ret, chosen) = duel(cx)?.select_option_chosen();
    if let Some(opt) = chosen {
        duel(cx)?.emit_hint(c_hint_opselected(), player, opt);
    }
    cx.push_integer(i64::from(ret));
    Ok(Flow::Return)
}

/// `Duel.AnnounceCoin(player[, description[, hint]])`.
fn announce_coin(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    let desc = <Option<u64>>::from_lua(cx, 2)?.unwrap_or(552);
    duel(cx)?.emit_hint(crate::types::constants::HINT_SELECTMSG as u8, player, desc);
    duel(cx)?.start_select_option(player, vec![60, 61]);
    Ok(Flow::YieldThen(announce_coin_done))
}

fn announce_coin_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let player = u8::from_lua(cx, 1)?;
    let hint = if cx.is_boolean(2) {
        bool::from_lua(cx, 2)?
    } else {
        true
    };
    let (ret, chosen) = duel(cx)?.select_option_chosen();
    if hint {
        if let Some(opt) = chosen {
            duel(cx)?.emit_hint(c_hint_opselected(), player, opt);
        }
    }
    cx.push_integer(i64::from(1 - ret));
    Ok(Flow::Return)
}

/// `Duel.SelectPosition(player, card, positions)`.
fn select_position(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(3)?;
    let card = crate::ids::CardId::from_lua(cx, 2)?;
    let player = u8::from_lua(cx, 1)?;
    let positions = u8::from_lua(cx, 3)?;
    let code = duel(cx)?.card_data_of_card_code(card);
    duel(cx)?.start_select_position(player, code, positions);
    Ok(Flow::YieldThen(move_to_field_done_pos))
}

fn move_to_field_done_pos(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let r = duel(cx)?.last_return_value();
    cx.push_integer(i64::from(r));
    Ok(Flow::Return)
}

/// `Duel.GetChainEvent(chain_count)`.
fn get_chain_event(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let count = u8::from_lua(cx, 1)?;
    let Some(ev) = duel(cx)?.chain_event(u32::from(count)) else {
        return Ok(Flow::Return);
    };
    match ev.event_cards {
        Some(g) => {
            let h = duel(cx)?.group_handle(g);
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    cx.push_integer(i64::from(ev.event_player));
    cx.push_integer(i64::from(ev.event_value));
    match ev.reason_effect {
        Some(e) => {
            let h = super::card::effect_object(cx, e)?;
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    cx.push_integer(i64::from(ev.reason));
    cx.push_integer(i64::from(ev.reason_player));
    Ok(Flow::Return)
}

/// `Duel.CheckChainUniqueness()`.
fn check_chain_uniqueness(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let codes = duel(cx)?.chain_handler_codes();
    let mut seen = std::collections::HashSet::new();
    let unique = codes.iter().all(|c| seen.insert(*c));
    cx.push_boolean(unique);
    Ok(Flow::Return)
}

/// `Duel.GetOperationCount(chain_count)`.
fn get_operation_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let ct = u32::from_lua(cx, 1)?;
    let Some(n) = duel(cx)?.chain_operation_count(ct) else {
        return Ok(Flow::Return);
    };
    cx.push_integer(n as i64);
    Ok(Flow::Return)
}

/// `Duel.ClearTargetCard()`.
fn clear_target_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    duel(cx)?.clear_chain_target_cards();
    Ok(Flow::Return)
}

/// `Duel.GetTargetCount(f, player, location1, location2, exception, ...)`.
fn get_target_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(5)?;
    matching_query(cx, &MatchMode::Count, 5, true)
}

/// `Duel.CheckTiming(timing)`.
fn check_timing(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let tm = u32::from_lua(cx, 1)?;
    let r = duel(cx)?.hint_timing_hit(tm);
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// `Duel.GetEnvironment()`.
fn get_environment(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let Some((code, player)) = duel(cx)?.environment() else {
        return Err(ScriptError::new(
            "EFFECT_CHANGE_ENVIRONMENT effects are not ported yet",
        ));
    };
    cx.push_integer(i64::from(code));
    cx.push_integer(i64::from(player));
    Ok(Flow::Return)
}

/// `Duel.IsEnvironment(code[, player[, location]])`.
fn is_environment(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let code = u32::from_lua(cx, 1)?;
    let player = <Option<u8>>::from_lua(cx, 2)?.unwrap_or(3);
    let loc = <Option<u16>>::from_lua(cx, 3)?.unwrap_or(
        (crate::types::constants::LOCATION_FZONE | crate::types::constants::LOCATION_ONFIELD)
            as u16,
    );
    if player > 1 && player != 3 {
        return Ok(Flow::Return);
    }
    match duel(cx)?.is_environment(code, player, loc) {
        Some(b) => cx.push_boolean(b),
        None => {
            return Err(ScriptError::new(
                "EFFECT_CHANGE_ENVIRONMENT effects are not ported yet",
            ))
        }
    }
    Ok(Flow::Return)
}

/// `Duel.IsPlayerCanDiscardDeck(player, count)`.
fn is_player_can_discard_deck(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_player_can_discard_deck_impl(cx, false)
}

/// `Duel.IsPlayerCanDiscardDeckAsCost(player, count)`.
fn is_player_can_discard_deck_as_cost(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_player_can_discard_deck_impl(cx, true)
}

/// `Duel.IsDuelType(flags)`: true when all of the bits are set (upstream `is_flag`).
fn is_duel_type(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let flags = u64::from_lua(cx, 1)?;
    let set = duel(cx)?.duel_flags() & flags == flags;
    cx.push_boolean(set);
    Ok(Flow::Return)
}

/// `Duel.GetDuelType()`.
fn get_duel_type(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let flags = duel(cx)?.duel_flags();
    cx.push_integer(i64::try_from(flags).unwrap_or(i64::MAX));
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

/// `Duel.GetTurnCount([player])`: the per-player form reads `turn_id_by_player` (nothing for an invalid player).
fn get_turn_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    if cx.arg_count() > 0 {
        let p = u8::from_lua(cx, 1)?;
        if p > 1 {
            return Ok(Flow::Return);
        }
        let n = duel(cx)?.turn_id_by_player(p);
        cx.push_integer(i64::from(n));
        return Ok(Flow::Return);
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
    let (p, l1, l2) = (
        u8::from_lua(cx, 1)?,
        u16::from_lua(cx, 2)?,
        u16::from_lua(cx, 3)?,
    );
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
    let (p, l1, l2) = (
        u8::from_lua(cx, 1)?,
        u16::from_lua(cx, 2)?,
        u16::from_lua(cx, 3)?,
    );
    let n = duel(cx)?.field_cards(p, l1, l2).len();
    cx.push_integer(i64::try_from(n).unwrap_or(i64::MAX));
    Ok(Flow::Return)
}

/// Reads a script through the host and runs it. Upstream: `duel::read_script` (the host's script
/// reader loads the source with `OCG_LoadScript`). A script the host does not have is not an error.
fn read_script(cx: &mut Cx<'_>, name: &str) -> Result<bool, ScriptError> {
    let Some(source) = duel(cx)?.script_source(name) else {
        return Ok(false);
    };
    match cx.load_chunk(&source, name) {
        Ok(()) => Ok(true),
        Err(msg) => {
            duel(cx)?.log_error(&msg);
            Ok(false)
        }
    }
}

/// `Duel.LoadScript(name, check_cache = true)`.
fn load_script(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    if !cx.is_string(1) {
        return Err(cx.param_error_for(1, "string"));
    }
    let name = cx.display_string(1).unwrap_or_default();
    if name.is_empty() {
        return Err(ScriptError::new(
            "Parameter 1 should be a non empty \"String\".",
        ));
    }
    if name.contains(['/', '\\']) {
        return Err(ScriptError::new(
            "Passed script name containing a path separator",
        ));
    }
    let check_cache = <Option<bool>>::from_lua(cx, 2)?.unwrap_or(true);
    if check_cache {
        match cx.script_status(&name) {
            None => {
                cx.set_script_status(&name, LoadStatus::Loading);
                let ok = read_script(cx, &name)?;
                cx.set_script_status(
                    &name,
                    if ok {
                        LoadStatus::Succeeded
                    } else {
                        LoadStatus::Failed
                    },
                );
                cx.push_boolean(ok);
            }
            Some(LoadStatus::Loading) => {
                return Err(ScriptError::new("Recursive script loading detected."))
            }
            Some(status) => cx.push_boolean(status == LoadStatus::Succeeded),
        }
        return Ok(Flow::Return);
    }
    let ok = read_script(cx, &name)?;
    cx.push_boolean(ok);
    cx.push_global_and_clear("edopro_exports");
    Ok(Flow::Return)
}

/// Creates a group of `cards` and pushes it. Upstream: `pduel->new_group` + `pushobject`.
fn push_new_group(cx: &mut Cx<'_>, cards: Vec<crate::ids::CardId>) -> Result<(), ScriptError> {
    use crate::script::lua::ObjKind;
    let id = duel(cx)?.new_group(cards);
    let handle = cx.register_object(ObjKind::Group, id.0, true);
    duel(cx)?.set_group_handle(id, handle.clone());
    cx.push_object(&handle);
    Ok(())
}

/// `Duel.GetFieldCard(player, location, sequence)`.
fn get_field_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(3)?;
    let (p, l, s) = (
        u8::from_lua(cx, 1)?,
        u16::from_lua(cx, 2)?,
        u32::from_lua(cx, 3)?,
    );
    if p > 1 {
        return Ok(Flow::Return);
    }
    let Some(c) = duel(cx)?.script_field_card_at(p, l, s) else {
        return Ok(Flow::Return);
    };
    let h = duel(cx)?.card_handle(c);
    cx.push_object(&h);
    Ok(Flow::Return)
}

/// Shared body of the deck-end groups: `count` cards from the top (`top`) or bottom.
fn deck_end(cx: &mut Cx<'_>, extra: bool, top: bool) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let p = u8::from_lua(cx, 1)?;
    let n = u32::from_lua(cx, 2)? as usize;
    if p > 1 {
        return Err(ScriptError::new("Parameter 1 should be a player (0 or 1)."));
    }
    let list = duel(cx)?.script_deck_list(p, extra);
    let n = n.min(list.len());
    let cards = match (top, extra) {
        (false, _) => list[..n].to_vec(),
        (true, false) => list[list.len() - n..].to_vec(),
        (true, true) => list.iter().rev().take(n).copied().collect(),
    };
    push_new_group(cx, cards)?;
    Ok(Flow::Return)
}

/// `Duel.GetDecktopGroup(player, count)`.
fn get_decktop_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    deck_end(cx, false, true)
}

/// `Duel.GetDeckbottomGroup(player, count)`.
fn get_deckbottom_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    deck_end(cx, false, false)
}

/// `Duel.GetExtraTopGroup(player, count)`; the pendulum extra count is not tracked (zero).
fn get_extratop_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    deck_end(cx, true, true)
}

/// `Duel.GetLocationCount(player, location, uplayer = reason_player, reason = LOCATION_REASON_TOFIELD,
/// zone = 0xff)`: the free zones and their mask. `reason_player` is not ported: it is PLAYER_NONE.
fn get_location_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let (p, l) = (u8::from_lua(cx, 1)?, u8::from_lua(cx, 2)?);
    if p > 1 {
        return Ok(Flow::Return);
    }
    let default_player = duel(cx)?.reason_player();
    let uplayer: u8 = cx.int_or(3, default_player);
    let reason: u32 = cx.int_or(4, crate::zones::LOCATION_REASON_TOFIELD);
    let zone: u32 = cx.int_or(5, 0xff);
    let (n, list) = duel(cx)?.script_useable_count(p, l, uplayer, reason, zone);
    cx.push_integer(i64::from(n));
    cx.push_integer(i64::from(list));
    Ok(Flow::Return)
}

/// `Duel.GetMZoneCount(player[, excluded card or group[, uplayer[, reason[, zone]]]])`.
fn get_mzone_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let exclude: Option<Vec<crate::ids::CardId>> = match cx.object(2) {
        Some(ObjRef::Deleted) => {
            return Err(ScriptError::new("Attempting to access deleted object."))
        }
        Some(ObjRef::Live(ObjKind::Card, id)) => Some(vec![crate::ids::CardId(id)]),
        Some(ObjRef::Live(ObjKind::Group, id)) => {
            Some(duel(cx)?.group_cards(crate::ids::GroupId(id)))
        }
        _ if cx.is_nil(2) || cx.arg_count() < 2 => None,
        _ => return Err(cx.param_error_for(2, "Card")),
    };
    let default_player = duel(cx)?.reason_player();
    let uplayer: u8 = cx.int_or(3, default_player);
    let reason: u32 = cx.int_or(4, crate::zones::LOCATION_REASON_TOFIELD);
    let zone: u32 = cx.int_or(5, 0xff);
    let (n, list) = duel(cx)?.mzone_count_excluding(p, exclude.as_deref(), uplayer, reason, zone);
    cx.push_integer(i64::from(n));
    cx.push_integer(i64::from(list));
    Ok(Flow::Return)
}

/// The temporary card, created on first use. Upstream: `field::temp_card`.
fn ensure_temp_card(cx: &mut Cx<'_>) -> Result<crate::ids::CardId, ScriptError> {
    use crate::script::lua::ObjKind;
    if let Some(id) = duel(cx)?.temp_card() {
        return Ok(id);
    }
    let next = duel(cx)?.next_card_id();
    let handle = cx.register_object(ObjKind::Card, next.0, false);
    Ok(duel(cx)?.add_temp_card(handle))
}

/// `Duel.GetLocationCountFromEx(player[, uplayer[, excluded card or group[, summoned card or type[, zone]]]])`.
fn get_location_count_fromex(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let default_player = duel(cx)?.reason_player();
    let uplayer: u8 = cx.int_or(2, default_player);
    let exclude: Option<Vec<crate::ids::CardId>> = match cx.object(3) {
        Some(ObjRef::Deleted) => {
            return Err(ScriptError::new("Attempting to access deleted object."))
        }
        Some(ObjRef::Live(ObjKind::Card, id)) => Some(vec![crate::ids::CardId(id)]),
        Some(ObjRef::Live(ObjKind::Group, id)) => {
            Some(duel(cx)?.group_cards(crate::ids::GroupId(id)))
        }
        _ if cx.is_nil(3) || cx.arg_count() < 3 => None,
        _ => return Err(cx.param_error_for(3, "Card")),
    };
    let (card, temp) = if cx.is_nil(4) || cx.arg_count() < 4 {
        (ensure_temp_card(cx)?, Some(None))
    } else {
        match cx.object(4) {
            Some(ObjRef::Deleted) => {
                return Err(ScriptError::new("Attempting to access deleted object."))
            }
            Some(ObjRef::Live(ObjKind::Card, id)) => (crate::ids::CardId(id), None),
            _ => {
                let t: u32 = u32::from_lua(cx, 4)?;
                (ensure_temp_card(cx)?, Some(Some(t)))
            }
        }
    };
    let zone: u32 = cx.int_or(5, 0xff);
    let (n, list) =
        duel(cx)?.location_count_fromex(p, uplayer, exclude.as_deref(), card, temp, zone);
    cx.push_integer(i64::from(n));
    cx.push_integer(i64::from(list));
    Ok(Flow::Return)
}

/// `Duel.GetUsableMZoneCount(player[, uplayer])`.
fn get_usable_mzone_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let default_player = duel(cx)?.reason_player();
    let uplayer: u8 = cx.int_or(2, default_player);
    let temp = ensure_temp_card(cx)?;
    let n = duel(cx)?.usable_mzone_count(p, uplayer, temp);
    cx.push_integer(i64::from(n));
    Ok(Flow::Return)
}

/// `Duel.Summon(player, card, ignore_count, effect[, min_tribute[, zone]])` and `Duel.MSet(...)`.
fn summon_native(cx: &mut Cx<'_>, set: bool) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(4)?;
    if duel(cx)?.in_effect_damage_step() {
        return Ok(Flow::Return);
    }
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let card = crate::ids::CardId::from_lua(cx, 2)?;
    let ignore = bool::from_lua(cx, 3)?;
    let peffect = <Option<crate::ids::EffectId>>::from_lua(cx, 4)?;
    let min_tribute: u8 = cx.int_or(5, 0);
    let zone: u32 = cx.int_or(6, 0x1f);
    duel(cx)?.queue_summon(p, card, ignore, set, peffect, u32::from(min_tribute), zone);
    Ok(Flow::Yield)
}

/// `Duel.SpecialSummonRule(player, card[, sumtype])`: a special summon by the card's own procedure.
fn special_summon_rule(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    if duel(cx)?.in_effect_damage_step() {
        return Ok(Flow::Return);
    }
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let card = crate::ids::CardId::from_lua(cx, 2)?;
    let sumtype = Option::<u32>::from_lua(cx, 3)?.unwrap_or(0);
    duel(cx)?.queue_special_summon_rule(p, card, sumtype);
    Ok(Flow::Yield)
}

/// The cards of a card-or-group argument at `idx` (nil or anything else: none).
pub(super) fn optional_cards(
    cx: &mut Cx<'_>,
    idx: i32,
) -> Result<Option<Vec<crate::ids::CardId>>, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    match cx.object(idx) {
        Some(ObjRef::Deleted) => Err(ScriptError::new("Attempting to access deleted object.")),
        Some(ObjRef::Live(ObjKind::Card, id)) => Ok(Some(vec![crate::ids::CardId(id)])),
        Some(ObjRef::Live(ObjKind::Group, id)) => {
            Ok(Some(duel(cx)?.group_cards(crate::ids::GroupId(id))))
        }
        _ => Ok(None),
    }
}

/// `spsummon_rule`: `Duel.SynchroSummon(player, card[, must, materials, minc, maxc])` and its siblings.
fn procedure_summon_native(
    cx: &mut Cx<'_>,
    summon_type: u32,
    offset: i32,
) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    if duel(cx)?.in_effect_damage_step() {
        return Ok(Flow::Return);
    }
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let card = crate::ids::CardId::from_lua(cx, 2)?;
    let must = optional_cards(cx, 3 + offset)?;
    let only = optional_cards(cx, 4 + offset)?;
    let minc = cx.int_or::<u32>(5 + offset, 0) & 0xffff;
    let maxc = cx.int_or::<u32>(6 + offset, 0) & 0xffff;
    duel(cx)?.queue_procedure_summon(p, card, summon_type, must, only, minc, maxc);
    Ok(Flow::Yield)
}

fn synchro_summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    procedure_summon_native(cx, 0x4600_0000, 0)
}

fn xyz_summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    procedure_summon_native(cx, 0x4900_0000, 0)
}

fn link_summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    procedure_summon_native(cx, 0x4c00_0000, 0)
}

/// `spsummon_rule_group`: `Duel.PendulumSummon(player)` and `Duel.ProcedureSummonGroup(player, sumtype)`.
fn procedure_summon_group_native(cx: &mut Cx<'_>, summon_type: u32) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    duel(cx)?.queue_procedure_summon_group(p, summon_type);
    Ok(Flow::Yield)
}

/// A card or group argument as a group (a card becomes a one-card group, which takes its place among the arguments so
/// that Lua keeps it while the native runs), or `None` for nil/none.
pub(super) fn optional_group_id(
    cx: &mut Cx<'_>,
    idx: i32,
) -> Result<Option<crate::ids::GroupId>, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    match cx.object(idx) {
        Some(ObjRef::Deleted) => Err(ScriptError::new("Attempting to access deleted object.")),
        Some(ObjRef::Live(ObjKind::Group, id)) => Ok(Some(crate::ids::GroupId(id))),
        Some(ObjRef::Live(ObjKind::Card, id)) => {
            let g = duel(cx)?.new_group(vec![crate::ids::CardId(id)]);
            let handle = cx.register_object(ObjKind::Group, g.0, true);
            cx.replace_argument(idx, &handle);
            duel(cx)?.set_group_handle(g, handle);
            Ok(Some(g))
        }
        _ => Ok(None),
    }
}

/// `Duel.SelectFusionMaterial(player, card, materials[, forced, chkf])`: the materials the chosen fusion effect picks.
fn select_fusion_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(3)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let card = crate::ids::CardId::from_lua(cx, 2)?;
    let materials = crate::ids::GroupId::from_lua(cx, 3)?;
    let forced = optional_group_id(cx, 4)?;
    let chkf = cx.int_or::<u64>(5, 2);
    duel(cx)?.queue_select_fusion(p, card, Some(materials), forced, chkf);
    Ok(Flow::YieldThen(select_fusion_done))
}

fn select_fusion_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let cards = duel(cx)?.current_fusion_materials();
    let id = duel(cx)?.new_group(cards);
    let handle = cx.register_object(crate::script::lua::ObjKind::Group, id.0, true);
    duel(cx)?.set_group_handle(id, handle.clone());
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// `Duel.GetFusionMaterial(player)`.
fn get_fusion_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let cards = duel(cx)?.fusion_material_cards(p);
    let id = duel(cx)?.new_group(cards);
    let handle = cx.register_object(crate::script::lua::ObjKind::Group, id.0, true);
    duel(cx)?.set_group_handle(id, handle.clone());
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// `Duel.GetRitualMaterial(player[, check_level = true])`.
fn get_ritual_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let check_level = Option::<bool>::from_lua(cx, 2)?.unwrap_or(true);
    let Some(cards) = duel(cx)?.ritual_material_cards(p, check_level) else {
        return Err(ScriptError::new(
            "release and removal restriction effects are not ported yet",
        ));
    };
    let id = duel(cx)?.new_group(cards);
    let handle = cx.register_object(crate::script::lua::ObjKind::Group, id.0, true);
    duel(cx)?.set_group_handle(id, handle.clone());
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// `Duel.ReleaseRitualMaterial(group[, release_deck])`.
fn release_ritual_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let cards = card_or_group(cx, 1)?;
    let release_deck = Option::<bool>::from_lua(cx, 2)?.unwrap_or(false);
    duel(cx)?.ritual_release(cards, release_deck);
    Ok(Flow::Yield)
}

/// `Duel.SetFusionMaterial(group)`.
fn set_fusion_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let g = crate::ids::GroupId::from_lua(cx, 1)?;
    let cards = duel(cx)?.group_cards(g);
    duel(cx)?.set_fusion_materials(cards);
    Ok(Flow::Return)
}

/// `Duel.GetChainMaterial(player)`: the first `EFFECT_CHAIN_MATERIAL` effect of the player, or nothing.
fn get_chain_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let effects = duel(cx)?
        .player_effects_with_code(p, crate::types::constants::EFFECT_CHAIN_MATERIAL as u32);
    let Some(&first) = effects.first() else {
        return Ok(Flow::Return);
    };
    let handle = super::card::effect_object(cx, first)?;
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// `is_player_can_procedure_summon_group`.
fn can_procedure_summon_group_native(
    cx: &mut Cx<'_>,
    summon_type: u32,
) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    let ok = duel(cx)?.is_player_can_procedure_summon_group(p, summon_type);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

fn is_player_can_pendulum_summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    can_procedure_summon_group_native(cx, 0x4a00_0000)
}

fn is_player_can_procedure_summon_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let sumtype = u32::from_lua(cx, 2)?;
    can_procedure_summon_group_native(cx, sumtype)
}

fn pendulum_summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    procedure_summon_group_native(cx, 0x4a00_0000)
}

fn procedure_summon_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let sumtype = u32::from_lua(cx, 2)?;
    procedure_summon_group_native(cx, sumtype)
}

/// `Duel.ProcedureSummon(player, card, sumtype[, must, materials, minc, maxc])`.
fn procedure_summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(3)?;
    let sumtype = u32::from_lua(cx, 3)?;
    procedure_summon_native(cx, sumtype, 1)
}

fn summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    summon_native(cx, false)
}

fn mset(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    summon_native(cx, true)
}

/// `Duel.EnableGlobalFlag(flag)`: upstream does nothing.
fn enable_global_flag(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    Ok(Flow::Return)
}

/// `Duel.GetDrawCount(player)`.
fn get_draw_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let n = duel(cx)?.draw_count(p);
    cx.push_integer(i64::from(n));
    Ok(Flow::Return)
}

/// `Duel.IsSummonCancelable()`.
fn is_summon_cancelable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let b = duel(cx)?.summon_cancelable();
    cx.push_boolean(b);
    Ok(Flow::Return)
}

/// `Duel.GetCounter(player, own, opponent, countertype)`.
fn get_field_counter(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(4)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let own = u8::from_lua(cx, 2)? != 0;
    let opponent = u8::from_lua(cx, 3)? != 0;
    let kind = u16::from_lua(cx, 4)?;
    let n = duel(cx)?.field_counter(p, own, opponent, kind);
    cx.push_integer(i64::from(n));
    Ok(Flow::Return)
}

/// `Duel.GetCardFromCardID(id)`: nothing when no card has that id.
fn get_card_from_card_id(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let id = u32::from_lua(cx, 1)?;
    match duel(cx)?.card_by_card_id(id) {
        Some(c) => {
            let h = duel(cx)?.card_handle(c);
            cx.push_object(&h);
            Ok(Flow::Return)
        }
        None => Ok(Flow::Return),
    }
}

/// `Duel.GetCard<Attr>FromCode(code)`: one printed attribute of a card by code, nothing for an unknown code.
fn card_attr_from_code(
    cx: &mut Cx<'_>,
    pick: fn(&crate::api::CardData) -> i64,
) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let code = u32::from_lua(cx, 1)?;
    let data = duel(cx)?.card_data_of_code(code);
    if data.code == 0 {
        return Ok(Flow::Return);
    }
    cx.push_integer(pick(&data));
    Ok(Flow::Return)
}
fn get_card_alias_from_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_attr_from_code(cx, |d| i64::from(d.alias))
}
fn get_card_type_from_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_attr_from_code(cx, |d| i64::from(d.card_type))
}
fn get_card_level_from_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_attr_from_code(cx, |d| i64::from(d.level))
}
fn get_card_attribute_from_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_attr_from_code(cx, |d| i64::from(d.attribute))
}
fn get_card_race_from_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_attr_from_code(cx, |d| d.race as i64)
}
fn get_card_attack_from_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_attr_from_code(cx, |d| i64::from(d.attack))
}
fn get_card_defense_from_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_attr_from_code(cx, |d| i64::from(d.defense))
}
fn get_card_rscale_from_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_attr_from_code(cx, |d| i64::from(d.right_scale))
}
fn get_card_lscale_from_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_attr_from_code(cx, |d| i64::from(d.left_scale))
}
fn get_card_link_marker_from_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_attr_from_code(cx, |d| i64::from(d.link_marker))
}

/// `Duel.GetCardSetcodeFromCode(code)`: the setcodes of a card by code, nothing for an unknown code.
fn get_card_setcode_from_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let code = u32::from_lua(cx, 1)?;
    let data = duel(cx)?.card_data_of_code(code);
    if data.code == 0 {
        return Ok(Flow::Return);
    }
    for s in data.setcodes {
        cx.push_integer(i64::from(s));
    }
    Ok(Flow::Return)
}

/// `Duel.IsCanAddCounter(player[, type, count, card])`.
fn is_can_add_counter(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        cx.push_boolean(false);
        return Ok(Flow::Return);
    }
    if cx.arg_count() == 1 {
        let b =
            duel(cx)?.player_can_action(p, crate::types::constants::EFFECT_CANNOT_PLACE_COUNTER);
        cx.push_boolean(b);
        return Ok(Flow::Return);
    }
    cx.check_count(4)?;
    let kind = u16::from_lua(cx, 2)?;
    let count = u32::from_lua(cx, 3)? as u16;
    let card = crate::ids::CardId::from_lua(cx, 4)?;
    match duel(cx)?.player_can_place_counter(p, kind, count, card) {
        Some(b) => cx.push_boolean(b),
        None => {
            return Err(ScriptError::new(
                "EFFECT_CANNOT_PLACE_COUNTER effects are not ported yet",
            ))
        }
    }
    Ok(Flow::Return)
}

/// The shared arguments of `Duel.IsCanRemoveCounter` and `Duel.RemoveCounter`.
fn counter_args(cx: &mut Cx<'_>) -> Result<Option<(u8, bool, bool, u16, u16, u32)>, ScriptError> {
    cx.check_count(6)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(None);
    }
    let own = u8::from_lua(cx, 2)? != 0;
    let opponent = u8::from_lua(cx, 3)? != 0;
    let kind = u16::from_lua(cx, 4)?;
    let count = u32::from_lua(cx, 5)? as u16;
    let reason = u32::from_lua(cx, 6)?;
    Ok(Some((p, own, opponent, kind, count, reason)))
}

/// `Duel.IsCanRemoveCounter(player, own, opponent, type, count, reason)`.
fn is_can_remove_counter(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let Some((p, own, opponent, kind, count, reason)) = counter_args(cx)? else {
        return Ok(Flow::Return);
    };
    let can = duel(cx)?.player_can_remove_counter(p, own, opponent, kind, count, reason);
    cx.push_boolean(can);
    Ok(Flow::Return)
}

/// `Duel.RemoveCounter(player, own, opponent, type, count, reason)`.
fn remove_field_counter(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    let Some((p, own, opponent, kind, count, reason)) = counter_args(cx)? else {
        return Ok(Flow::Return);
    };
    duel(cx)?.start_remove_field_counter(p, own, opponent, kind, count, reason);
    Ok(Flow::YieldThen(yes_no_done_returns))
}

fn yes_no_done_returns(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let r = duel(cx)?.script_returns_i32();
    cx.push_boolean(r != 0);
    Ok(Flow::Return)
}

fn place_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let p = u8::from_lua(cx, 1)?;
    let count = u8::from_lua(cx, 2)?;
    let mask = duel(cx)?.place_selection_mask(p, count);
    cx.push_integer(i64::from(mask));
    Ok(Flow::Return)
}

/// `Duel.SelectDisableField(player, count, location1, location2, filter[, all_field])`.
fn select_disable_field(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(5)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let count = u8::from_lua(cx, 2)?;
    let (l1, l2) = (u16::from_lua(cx, 3)?, u16::from_lua(cx, 4)?);
    let all_field = cx.arg_count() >= 6 && !cx.is_nil(6) && bool::from_lua(cx, 6)?;
    let filter = if cx.arg_count() >= 5 && !cx.is_nil(5) {
        Some(u32::from_lua(cx, 5)?)
    } else {
        None
    };
    if !duel(cx)?.start_select_disable_field(p, count, l1, l2, filter, all_field) {
        return Ok(Flow::Return);
    }
    Ok(Flow::YieldThen(place_done))
}

/// `Duel.SelectFieldZone(player, count, location1, location2[, filter])`.
fn select_field_zone(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(4)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let count = u8::from_lua(cx, 2)?;
    let (l1, l2) = (u16::from_lua(cx, 3)?, u16::from_lua(cx, 4)?);
    let filter = if cx.arg_count() >= 5 && !cx.is_nil(5) {
        Some(u32::from_lua(cx, 5)?)
    } else {
        None
    };
    if !duel(cx)?.start_select_field_zone(p, count, l1, l2, filter) {
        return Ok(Flow::Return);
    }
    Ok(Flow::YieldThen(place_done))
}

/// `Duel.Draw(player, count, reason)`: queues the draw, yields, and returns how many were drawn.
fn draw(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(3)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let (count, reason) = (u32::from_lua(cx, 2)?, u32::from_lua(cx, 3)?);
    duel(cx)?.script_draw_cards(p, count, reason);
    Ok(Flow::YieldThen(draw_done))
}

/// The continuation of `Duel.Draw`.
fn draw_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let n = duel(cx)?.script_returns_i32();
    cx.push_integer(i64::from(n));
    Ok(Flow::Return)
}

/// What a matching query returns.
enum MatchMode {
    /// A new group of every match.
    Group,
    /// How many match.
    Count,
    /// The first match (a card) or nil.
    First,
    /// Whether at least the given count (argument 5) match.
    Exists,
}

/// The shared body of `GetMatchingGroup`, `GetMatchingGroupCount`, `GetFirstMatchingCard` and
/// `IsExistingMatchingCard`. `exception` is the argument index of the exception card or group; the
/// filter is argument 1 (nil means every card matches) and extra arguments follow the exception.
/// Upstream: `field::filter_matching_card`.
fn matching_query(
    cx: &mut Cx<'_>,
    mode: &MatchMode,
    exception: i32,
    is_target: bool,
) -> Result<Flow, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    let has_filter = !cx.is_nil(1);
    if has_filter && !cx.is_function(1) {
        return Err(cx.param_error_for(1, "Function"));
    }
    let (ex_card, ex_group) = if cx.is_nil(exception) {
        (None, Vec::new())
    } else {
        match cx.object(exception) {
            Some(ObjRef::Deleted) => {
                return Err(ScriptError::new("Attempting to access deleted object."))
            }
            Some(ObjRef::Live(ObjKind::Card, id)) => (Some(crate::ids::CardId(id)), Vec::new()),
            Some(ObjRef::Live(ObjKind::Group, id)) => {
                (None, duel(cx)?.group_cards(crate::ids::GroupId(id)))
            }
            // `lua_get<card*>` then `lua_get<group*>` without `forced`: another type means no exception
            _ => (None, Vec::new()),
        }
    };
    let player = u8::from_lua(cx, 2)?;
    let (l1, l2) = (u16::from_lua(cx, 3)?, u16::from_lua(cx, 4)?);
    let fcount = if let MatchMode::Exists = mode {
        u32::from_lua(cx, 5)?
    } else {
        0
    };
    let extra = (cx.arg_count() - exception).max(0);
    let effects = effect_args(cx, exception + 1, extra);
    let candidates = duel(cx)?.script_matching_candidates(player, l1, l2);
    let mut found = Vec::new();
    let mut hit = false;
    for c in candidates {
        if Some(c) == ex_card || ex_group.contains(&c) {
            continue;
        }
        if has_filter {
            let h = duel(cx)?.card_handle(c);
            match cx.check_matching(1, &h, exception + 1, extra) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(lines) => {
                    for m in lines {
                        duel(cx)?.log_from_script(&m);
                    }
                    continue;
                }
            }
        }
        if is_target && !duel(cx)?.can_be_effect_target(c) {
            continue;
        }
        match mode {
            MatchMode::First => {
                found.push(c);
                hit = true;
                break;
            }
            MatchMode::Exists => {
                found.push(c);
                if fcount != 0 && found.len() as u32 >= fcount {
                    hit = true;
                    break;
                }
            }
            _ => found.push(c),
        }
    }
    if has_filter {
        let wanted = if let MatchMode::Exists = mode {
            fcount.max(1) as usize
        } else {
            1
        };
        duel(cx)?.script_note_hand_search(player, l1, l2, found.len(), wanted, &effects);
    }
    match mode {
        MatchMode::Group => push_new_group(cx, found)?,
        MatchMode::Count => cx.push_integer(i64::try_from(found.len()).unwrap_or(i64::MAX)),
        MatchMode::First => match found.first() {
            Some(&c) if hit => {
                let h = duel(cx)?.card_handle(c);
                cx.push_object(&h);
            }
            _ => cx.push_nil(),
        },
        MatchMode::Exists => cx.push_boolean(hit),
    }
    Ok(Flow::Return)
}

/// `Duel.GetMatchingGroup(f, player, location1, location2, exception, ...)`.
fn get_matching_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(5)?;
    matching_query(cx, &MatchMode::Group, 5, false)
}

/// `Duel.GetMatchingGroupCount(f, player, location1, location2, exception, ...)`.
fn get_matching_group_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(5)?;
    matching_query(cx, &MatchMode::Count, 5, false)
}

/// `Duel.GetFirstMatchingCard(f, player, location1, location2, exception, ...)`.
fn get_first_matching_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(5)?;
    matching_query(cx, &MatchMode::First, 5, false)
}

/// `Duel.IsExistingMatchingCard(f, player, location1, location2, count, exception, ...)`.
fn is_existing_matching_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(6)?;
    matching_query(cx, &MatchMode::Exists, 6, false)
}

/// `Duel.IsExistingTarget(f, player, location1, location2, count, exception, ...)`.
fn is_existing_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(6)?;
    matching_query(cx, &MatchMode::Exists, 6, true)
}

/// The effects among the `count` arguments from `first` on.
fn effect_args(cx: &Cx<'_>, first: i32, count: i32) -> Vec<crate::ids::EffectId> {
    use crate::script::lua::{ObjKind, ObjRef};
    (first..first + count)
        .filter_map(|i| match cx.object(i) {
            Some(ObjRef::Live(ObjKind::Effect, id)) => Some(crate::ids::EffectId(id)),
            _ => None,
        })
        .collect()
}

/// The arguments and candidates shared by `Duel.SelectMatchingCard` and `Duel.SelectTarget`:
/// `(player, cancelable, min, max, cards)`, or `None` for a player other than 0 or 1.
#[allow(clippy::type_complexity)]
fn select_candidates(
    cx: &mut Cx<'_>,
    is_target: bool,
) -> Result<Option<(u8, bool, u16, u16, Vec<crate::ids::CardId>)>, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    cx.check_action_permission()?;
    cx.check_count(8)?;
    if !cx.is_nil(2) && !cx.is_function(2) {
        return Err(cx.param_error_for(2, "Function"));
    }
    let has_filter = !cx.is_nil(2);
    let mut lastarg = 8;
    let mut cancelable = false;
    if cx.is_boolean(8) {
        cx.check_count(9)?;
        cancelable = bool::from_lua(cx, 8)?;
        lastarg = 9;
    }
    let (ex_card, ex_group) = match cx.object(lastarg) {
        Some(ObjRef::Deleted) => {
            return Err(ScriptError::new("Attempting to access deleted object."))
        }
        Some(ObjRef::Live(ObjKind::Card, id)) => (Some(crate::ids::CardId(id)), Vec::new()),
        Some(ObjRef::Live(ObjKind::Group, id)) => {
            (None, duel(cx)?.group_cards(crate::ids::GroupId(id)))
        }
        _ if cx.is_nil(lastarg) || cx.arg_count() < lastarg => (None, Vec::new()),
        _ => return Err(cx.param_error_for(lastarg, "Card")),
    };
    let extra = (cx.arg_count() - lastarg).max(0);
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(None);
    }
    let me = u8::from_lua(cx, 3)?;
    let (l1, l2) = (u16::from_lua(cx, 4)?, u16::from_lua(cx, 5)?);
    let (min, max) = (u16::from_lua(cx, 6)?, u16::from_lua(cx, 7)?);
    if is_target && duel(cx)?.current_chain_count(false) == 0 {
        return Ok(None);
    }
    let effects = effect_args(cx, lastarg + 1, extra);
    let mut found = Vec::new();
    for c in duel(cx)?.script_matching_candidates(me, l1, l2) {
        if Some(c) == ex_card || ex_group.contains(&c) {
            continue;
        }
        if has_filter {
            let h = duel(cx)?.card_handle(c);
            match cx.check_matching(2, &h, lastarg + 1, extra) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(lines) => {
                    for m in lines {
                        duel(cx)?.log_from_script(&m);
                    }
                    continue;
                }
            }
        }
        if is_target && !duel(cx)?.can_be_effect_target(c) {
            continue;
        }
        found.push(c);
    }
    if has_filter && !is_target {
        let wanted = usize::from(min).max(1);
        duel(cx)?.script_note_hand_search(me, l1, l2, found.len(), wanted, &effects);
    }
    Ok(Some((player, cancelable, min, max, found)))
}

/// The `cancelable` flag of a select call, which the continuations read from the arguments.
fn cancelable_arg(cx: &Cx<'_>) -> bool {
    cx.is_boolean(8) && bool::from_lua(cx, 8).unwrap_or(false)
}

/// `Duel.SelectMatchingCard(player, f, self, location1, location2, min, max[, cancelable], exception, ...)`.
fn select_matching_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let Some((player, cancelable, min, max, cards)) = select_candidates(cx, false)? else {
        return Ok(Flow::Return);
    };
    duel(cx)?.start_select_cards(player, cancelable, min, max, cards);
    Ok(Flow::YieldThen(select_matching_card_done))
}

/// `push_return_cards`.
fn select_matching_card_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let (canceled, list) = duel(cx)?.return_cards();
    if canceled && cancelable_arg(cx) {
        cx.push_nil();
    } else {
        push_new_group(cx, if canceled { Vec::new() } else { list })?;
    }
    Ok(Flow::Return)
}

/// `Duel.SelectTarget(player, f, self, location1, location2, min, max[, cancelable], exception, ...)`.
fn select_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let Some((player, cancelable, min, max, cards)) = select_candidates(cx, true)? else {
        return Ok(Flow::Return);
    };
    duel(cx)?.start_select_cards(player, cancelable, min, max, cards);
    Ok(Flow::YieldThen(select_target_done))
}

/// The part of `Duel.SelectTarget` after the player chose.
fn select_target_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let (canceled, list) = duel(cx)?.return_cards();
    if canceled {
        cx.push_nil();
        return Ok(Flow::Return);
    }
    match duel(cx)?.add_chain_targets(&list, false, false) {
        // a continuous effect gets its own target group back
        Some(Some(group)) => {
            let h = duel(cx)?.group_handle(group);
            cx.push_object(&h);
        }
        Some(None) => push_new_group(cx, list)?,
        None => {}
    }
    Ok(Flow::Return)
}

/// `Duel.GetFirstTarget()`: every target card of the current link.
fn get_first_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let Some(cards) = duel(cx)?.chain_target_cards() else {
        return Ok(Flow::Return);
    };
    for c in cards {
        let h = duel(cx)?.card_handle(c);
        cx.push_object(&h);
    }
    Ok(Flow::Return)
}

/// `Duel.SetTargetCard(card or group)`.
fn set_target_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let (cards, group) = match cx.object(1) {
        Some(ObjRef::Deleted) => {
            return Err(ScriptError::new("Attempting to access deleted object."))
        }
        Some(ObjRef::Live(ObjKind::Card, id)) => (vec![crate::ids::CardId(id)], false),
        Some(ObjRef::Live(ObjKind::Group, id)) => {
            (duel(cx)?.group_cards(crate::ids::GroupId(id)), true)
        }
        _ => return Err(cx.param_error_for(1, "Card")),
    };
    duel(cx)?.add_chain_targets(&cards, true, group);
    Ok(Flow::Return)
}

/// `Duel.SetTargetPlayer(player)`.
fn set_target_player(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    duel(cx)?.set_chain_target_value(false, i32::from(p));
    Ok(Flow::Return)
}

/// `Duel.SetTargetParam(param)`.
fn set_target_param(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let v = u32::from_lua(cx, 1)?;
    duel(cx)?.set_chain_target_value(true, v as i32);
    Ok(Flow::Return)
}

/// `Duel.GetChainInfo(chain, info...)`.
fn get_chain_info(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use crate::script::lua::{ChainInfo, ObjKind};
    cx.check_count(1)?;
    let ct = u8::from_lua(cx, 1)?;
    if !duel(cx)?.chain_exists(u32::from(ct)) {
        return Ok(Flow::Return);
    }
    for flag in cx.integer_list(2) {
        match duel(cx)?.chain_info(ct, flag) {
            ChainInfo::Int(v) => cx.push_integer(v),
            ChainInfo::Effect(Some(e)) => {
                let h = super::card::effect_object(cx, e)?;
                cx.push_object(&h);
            }
            ChainInfo::Group(Some(g)) => {
                let mut h = duel(cx)?.group_handle(g);
                if h.strong == 0 && h.weak == 0 {
                    h = cx.register_object(ObjKind::Group, g.0, false);
                    duel(cx)?.set_group_handle(g, h.clone());
                }
                cx.push_object(&h);
            }
            ChainInfo::Bool(b) => cx.push_boolean(b),
            ChainInfo::Setcodes(codes) => {
                let pairs: Vec<(i64, i64)> = codes
                    .into_iter()
                    .enumerate()
                    .map(|(i, code)| (i64::try_from(i + 1).unwrap_or(0), i64::from(code)))
                    .collect();
                cx.push_integer_map(&pairs);
            }
            ChainInfo::Effect(None) | ChainInfo::Group(None) => cx.push_nil(),
            ChainInfo::Unsupported => {
                duel(cx)?.note_unported("Duel.GetChainInfo");
                cx.push_nil();
            }
            ChainInfo::Invalid => return Err(ScriptError::new("Passed invalid CHAININFO flag.")),
        }
    }
    Ok(Flow::Return)
}

/// The cards of a card-or-group argument. Upstream: `lua_get_card_or_group`.
fn card_or_group(cx: &mut Cx<'_>, idx: i32) -> Result<Vec<crate::ids::CardId>, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    match cx.object(idx) {
        Some(ObjRef::Deleted) => Err(ScriptError::new("Attempting to access deleted object.")),
        Some(ObjRef::Live(ObjKind::Card, id)) => Ok(vec![crate::ids::CardId(id)]),
        Some(ObjRef::Live(ObjKind::Group, id)) => {
            Ok(duel(cx)?.group_cards(crate::ids::GroupId(id)))
        }
        _ => Err(cx.param_error_for(idx, "Card\" or \"Group")),
    }
}

/// `Duel.SendtoGrave(cards, reason[, player[, reason_player]])`.
fn sendto_grave(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let reason = u32::from_lua(cx, 2)?;
    let player = Option::<u8>::from_lua(cx, 3)?.unwrap_or(2);
    let reason_player = Option::<u8>::from_lua(cx, 4)?;
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.script_send_to_grave(cards, reason, player, reason_player);
    Ok(Flow::YieldThen(draw_done))
}

fn yes_no_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let answer = duel(cx)?.last_answer();
    cx.push_boolean(answer != 0);
    Ok(Flow::Return)
}

/// `Duel.SelectYesNo(player, description)`.
fn select_yes_no(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let description = u64::from_lua(cx, 2)?;
    duel(cx)?.start_select_yes_no(player, description, None);
    Ok(Flow::YieldThen(yes_no_done))
}

/// `Duel.SelectOption(player[, hint], option, ...)`; options may also be given as tables.
fn select_option(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let from = if cx.is_boolean(2) { 3 } else { 2 };
    let mut options: Vec<u64> = Vec::new();
    cx.for_each_table_or_stack(from, |cx| {
        options.push(u64::from_lua(cx, -1)?);
        Ok(())
    })?;
    duel(cx)?.start_select_option(player, options);
    Ok(Flow::YieldThen(select_option_done))
}

fn select_option_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let player = u8::from_lua(cx, 1)?;
    let hint = if cx.is_boolean(2) {
        bool::from_lua(cx, 2)?
    } else {
        true
    };
    let (ret, chosen) = duel(cx)?.select_option_chosen();
    if hint {
        if let Some(opt) = chosen {
            duel(cx)?.emit_hint(c_hint_opselected(), player, opt);
        }
    }
    cx.push_integer(i64::from(ret));
    Ok(Flow::Return)
}

fn c_hint_opselected() -> u8 {
    crate::types::constants::HINT_OPSELECTED as u8
}

/// `Duel.SelectEffectYesNo(player, card[, description])`.
fn select_effect_yes_no(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let card = crate::ids::CardId::from_lua(cx, 2)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let description = Option::<u64>::from_lua(cx, 3)?.unwrap_or(95);
    duel(cx)?.start_select_yes_no(player, description, Some(card));
    Ok(Flow::YieldThen(yes_no_done))
}

/// `Duel.ConfirmCards(player, cards)`.
fn confirm_cards(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let cards = card_or_group(cx, 2)?;
    if cards.is_empty() {
        return Ok(Flow::Return);
    }
    duel(cx)?.confirm_cards(player, cards);
    Ok(Flow::Yield)
}

/// `Duel.BreakEffect()`.
fn break_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    duel(cx)?.script_break_effect();
    Ok(Flow::Yield)
}

/// `Duel.SendtoHand(cards, player, reason[, reason_player])`.
fn sendto_hand(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(3)?;
    let player = Option::<u8>::from_lua(cx, 2)?.unwrap_or(2);
    if player > 2 {
        return Ok(Flow::Return);
    }
    let reason = u32::from_lua(cx, 3)?;
    let reason_player = Option::<u8>::from_lua(cx, 4)?;
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.send_to(
        cards,
        crate::field::HAND,
        reason,
        player,
        0,
        crate::types::constants::POS_FACEUP as u32,
        reason_player,
    );
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.SendtoDeck(cards, player, sequence, reason[, reason_player])`.
fn sendto_deck(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(4)?;
    let player = Option::<u8>::from_lua(cx, 2)?.unwrap_or(2);
    if player > 2 {
        return Ok(Flow::Return);
    }
    let sequence = i32::from_lua(cx, 3)?;
    let reason = u32::from_lua(cx, 4)?;
    let reason_player = Option::<u8>::from_lua(cx, 5)?;
    let cards = card_or_group(cx, 1)?;
    // a sequence of -2 takes the cards out of the game
    let destination = if sequence == -2 {
        0
    } else {
        crate::field::DECK
    };
    duel(cx)?.send_to(
        cards,
        destination,
        reason,
        player,
        sequence.cast_unsigned(),
        crate::types::constants::POS_FACEUP as u32,
        reason_player,
    );
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.SendtoExtraP(cards, player, reason[, reason_player])`.
fn sendto_extra_p(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(3)?;
    let player = Option::<u8>::from_lua(cx, 2)?.unwrap_or(2);
    if player > 2 {
        return Ok(Flow::Return);
    }
    let reason = u32::from_lua(cx, 3)?;
    let reason_player = Option::<u8>::from_lua(cx, 4)?;
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.send_to(
        cards,
        crate::field::EXTRA,
        reason,
        player,
        0,
        crate::types::constants::POS_FACEUP as u32,
        reason_player,
    );
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.Remove(cards, position, reason[, player[, reason_player]])`.
fn remove(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(3)?;
    let position = Option::<u8>::from_lua(cx, 2)?.unwrap_or(0);
    let reason = u32::from_lua(cx, 3)?;
    let player = Option::<u8>::from_lua(cx, 4)?.unwrap_or(2);
    let reason_player = Option::<u8>::from_lua(cx, 5)?;
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.send_to(
        cards,
        crate::field::REMOVED,
        reason,
        player,
        0,
        u32::from(position),
        reason_player,
    );
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.Destroy(cards, reason[, dest[, reason_player]])`.
fn destroy(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let reason = u32::from_lua(cx, 2)?;
    let dest =
        Option::<u16>::from_lua(cx, 3)?.unwrap_or(crate::types::constants::LOCATION_GRAVE as u16);
    let reason_player = Option::<u8>::from_lua(cx, 4)?;
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.destroy(cards, reason, dest, reason_player);
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.HintSelection(cards[, selection])`.
fn hint_selection(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let selection = Option::<bool>::from_lua(cx, 2)?.unwrap_or(true);
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.hint_selection(&cards, selection);
    Ok(Flow::Return)
}

/// `Duel.DisableShuffleCheck([disable])`.
fn disable_shuffle_check(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let disable = Option::<bool>::from_lua(cx, 1)?.unwrap_or(true);
    duel(cx)?.set_shuffle_check_disabled(disable);
    Ok(Flow::Return)
}

fn confirm_decktop_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    deck_end(cx, false, true)
}

/// `Duel.ConfirmDecktop(player, count)`.
fn confirm_decktop(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let count = u32::from_lua(cx, 2)?;
    duel(cx)?.confirm_decktop(player, count);
    Ok(Flow::YieldThen(confirm_decktop_done))
}

fn confirm_extratop_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    deck_end(cx, true, true)
}

/// `Duel.ConfirmExtratop(player, count)`.
fn confirm_extratop(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let count = u32::from_lua(cx, 2)?;
    duel(cx)?.confirm_extratop(player, count);
    Ok(Flow::YieldThen(confirm_extratop_done))
}

/// `Duel.DisableSelfDestroyCheck(disable)`.
fn disable_selfdes_check(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let disable = Option::<bool>::from_lua(cx, 1)?.unwrap_or(true);
    duel(cx)?.set_selfdes_disabled(disable);
    Ok(Flow::Return)
}

/// `Duel.GetRandomNumber(max)` or `Duel.GetRandomNumber(min, max)`.
fn get_random_number(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let (lo, hi) = if cx.arg_count() > 1 {
        (u32::from_lua(cx, 1)?, u32::from_lua(cx, 2)?)
    } else {
        (0, u32::from_lua(cx, 1)?)
    };
    let (lo, hi) = (lo as i32, hi as i32);
    if lo > hi {
        return Err(ScriptError::new(
            "Parameter 1 should not be greater than parameter 2.",
        ));
    }
    let v = duel(cx)?.random_in_range(lo, hi);
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}

/// `Duel.CheckLocation(player, location, sequence)`.
fn check_location(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(3)?;
    let (player, location, sequence) = (
        u8::from_lua(cx, 1)?,
        u16::from_lua(cx, 2)?,
        u32::from_lua(cx, 3)?,
    );
    if player > 1 {
        return Ok(Flow::Return);
    }
    let v = duel(cx)?.location_useable(player, location, sequence);
    cx.push_boolean(v);
    Ok(Flow::Return)
}

/// `Duel.GetPlayersCount(player)`: the extra duelists of the team plus one.
fn get_players_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let n = duel(cx)?.players_count(p);
    cx.push_integer(i64::from(n));
    Ok(Flow::Return)
}

/// `Duel.TagSwap(player)`.
fn tag_swap(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let p = u8::from_lua(cx, 1)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    duel(cx)?.tag_swap_native(p);
    Ok(Flow::Yield)
}

/// `Duel.Sendto(cards, location, reason[, pos[, player[, sequence[, reason_player]]]])`.
fn sendto(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(3)?;
    let location = u16::from_lua(cx, 2)?;
    let reason = u32::from_lua(cx, 3)?;
    let pos = Option::<u8>::from_lua(cx, 4)?.unwrap_or(crate::types::constants::POS_FACEUP as u8);
    let player =
        Option::<u8>::from_lua(cx, 5)?.unwrap_or(crate::types::constants::PLAYER_NONE as u8);
    if u64::from(player) > crate::types::constants::PLAYER_NONE {
        return Ok(Flow::Return);
    }
    let sequence = Option::<u32>::from_lua(cx, 6)?.unwrap_or(0);
    let reason_player = Option::<u8>::from_lua(cx, 7)?;
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.send_to_any(
        cards,
        location as u8,
        reason,
        player,
        sequence,
        u32::from(pos),
        reason_player,
    );
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.RemoveCards(cards)`: takes cards off the field without any effect.
fn remove_cards(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.remove_cards(cards);
    Ok(Flow::Return)
}

/// `Duel.DiscardDeck(player, count, reason)`.
fn discard_deck(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(3)?;
    let (player, count, reason) = (
        u8::from_lua(cx, 1)?,
        u16::from_lua(cx, 2)?,
        u32::from_lua(cx, 3)?,
    );
    if player > 1 {
        return Err(ScriptError::new("Parameter 1 should be a player."));
    }
    duel(cx)?.discard_deck(player, count, reason);
    Ok(Flow::YieldThen(draw_done))
}

fn shuffle_native(cx: &mut Cx<'_>, location: u64) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let player = u8::from_lua(cx, 1)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    duel(cx)?.shuffle(player, location as u8);
    Ok(Flow::Yield)
}

/// `Duel.ShuffleDeck(player)`, `Duel.ShuffleExtra(player)`, `Duel.ShuffleHand(player)`.
fn shuffle_deck(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    shuffle_native(cx, crate::types::constants::LOCATION_DECK)
}

fn shuffle_extra(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    shuffle_native(cx, crate::types::constants::LOCATION_EXTRA)
}

fn shuffle_hand(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    shuffle_native(cx, crate::types::constants::LOCATION_HAND)
}

/// `Duel.ChangePosition(cards, au[, ad[, du[, dd[, noflip]]]])`.
fn change_position(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let au = u8::from_lua(cx, 2)?;
    let ad = Option::<u8>::from_lua(cx, 3)?.unwrap_or(au);
    let du = Option::<u8>::from_lua(cx, 4)?.unwrap_or(au);
    let dd = Option::<u8>::from_lua(cx, 5)?.unwrap_or(au);
    let noflip = Option::<bool>::from_lua(cx, 6)?.unwrap_or(false);
    let flag = if noflip { 0x1_0000 } else { 0 }; // NO_FLIP_EFFECT
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.change_positions(cards, [au, ad, du, dd], flag);
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.Release(cards, reason[, reason_player])`.
fn release(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let reason = u32::from_lua(cx, 2)?;
    let reason_player = Option::<u8>::from_lua(cx, 3)?;
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.release_cards(cards, reason, reason_player);
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.GetControl(cards, player[, reset_phase[, reset_count[, zone[, chose_player]]]])`.
fn get_control(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 2)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let reset_phase = Option::<u16>::from_lua(cx, 3)?.unwrap_or(0) & 0x3ff;
    let reset_count = Option::<u8>::from_lua(cx, 4)?.unwrap_or(0);
    let zone = Option::<u32>::from_lua(cx, 5)?.unwrap_or(0xff);
    let chose = Option::<u8>::from_lua(cx, 6)?;
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.script_get_control(cards, player, reset_phase, reset_count, zone, chose);
    Ok(Flow::YieldThen(draw_done))
}

/// `Duel.ReturnToField(card[, position[, zone]])`: a card removed with `REASON_TEMPORARY` returns to where it was.
fn return_to_field(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let card = crate::ids::CardId::from_lua(cx, 1)?;
    let position = Option::<u8>::from_lua(cx, 2)?;
    let zone = Option::<u32>::from_lua(cx, 3)?.unwrap_or(0xff);
    if !duel(cx)?.start_return_to_field(card, position, zone) {
        return Ok(Flow::Return);
    }
    Ok(Flow::YieldThen(equip_done))
}

/// `Duel.ChangeAttackTarget(target[, ignore])`.
fn change_attack_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let target = if cx.is_nil(1) {
        None
    } else {
        Some(crate::ids::CardId::from_lua(cx, 1)?)
    };
    let ignore = Option::<bool>::from_lua(cx, 2)?.unwrap_or(false);
    let done = duel(cx)?.script_change_attack_target(target, ignore);
    cx.push_boolean(done);
    Ok(Flow::Return)
}

/// `Duel.ChangeAttacker(new_attacker[, ignore_count])`.
fn change_attacker(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let card = crate::ids::CardId::from_lua(cx, 1)?;
    let ignore = Option::<bool>::from_lua(cx, 2)?.unwrap_or(false);
    if duel(cx)?.battle_cards().0.is_none() {
        return Err(ScriptError::new(
            "Duel.ChangeAttacker needs a battle in progress",
        ));
    }
    duel(cx)?.script_change_attacker(card, ignore);
    Ok(Flow::Return)
}

/// `Duel.ChainAttack([target])`.
fn chain_attack(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let set = cx.arg_count() > 0;
    let target = if set {
        Some(crate::ids::CardId::from_lua(cx, 1)?)
    } else {
        None
    };
    duel(cx)?.script_start_chain_attack(target, set);
    Ok(Flow::Return)
}

/// `Duel.AssumeReset()`.
fn assume_reset(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    duel(cx)?.assume_reset();
    Ok(Flow::Return)
}

/// `Duel.NegateSummon(card_or_group)`: Normal Summons only.
fn negate_summon(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(1)?;
    let cards = card_or_group(cx, 1)?;
    duel(cx)?.negate_summon(cards).map_err(ScriptError::new)?;
    Ok(Flow::Return)
}

/// `Duel.SwapControl(card_or_group1, card_or_group2[, reset_phase[, reset_count]])`.
fn swap_control(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    cx.check_action_permission()?;
    cx.check_count(2)?;
    let reset_phase = Option::<u16>::from_lua(cx, 3)?.unwrap_or(0) & 0x3ff;
    let reset_count = Option::<u8>::from_lua(cx, 4)?.unwrap_or(0);
    let first_is_card = matches!(cx.object(1), Some(ObjRef::Live(ObjKind::Card, _)));
    let cards1 = card_or_group(cx, 1)?;
    let second_ok = match cx.object(2) {
        Some(ObjRef::Live(ObjKind::Card, _)) => first_is_card,
        Some(ObjRef::Live(ObjKind::Group, _)) => !first_is_card,
        Some(ObjRef::Deleted) => {
            return Err(ScriptError::new("Attempting to access deleted object."))
        }
        _ => false,
    };
    if !second_ok {
        return Err(cx.param_error_for(2, if first_is_card { "Card" } else { "Group" }));
    }
    let cards2 = card_or_group(cx, 2)?;
    duel(cx)?.script_swap_control(cards1, cards2, reset_phase, reset_count);
    Ok(Flow::YieldThen(equip_done))
}

/// `Duel.Hint(type, player, description)`.
fn hint(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(3)?;
    let mut p = u8::from_lua(cx, 2)?;
    if p > 1 {
        return Ok(Flow::Return);
    }
    let (htype, desc) = (u8::from_lua(cx, 1)?, u64::from_lua(cx, 3)?);
    if u64::from(htype) == crate::types::constants::HINT_OPSELECTED {
        p = 1 - p;
    }
    duel(cx)?.emit_hint(htype, p, desc);
    Ok(Flow::Return)
}

/// `Duel.GetCurrentChain([real])`.
fn get_current_chain(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let real = if cx.arg_count() >= 1 && !cx.is_nil(1) {
        bool::from_lua(cx, 1)?
    } else {
        false
    };
    let n = duel(cx)?.current_chain_count(real);
    cx.push_integer(i64::from(n));
    Ok(Flow::Return)
}

/// `Duel.SetOperationInfo(chain, category, cards, count, player, param)`.
fn set_operation_info(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    set_operation_info_impl(cx, false)
}

/// `Duel.SetPossibleOperationInfo(chain, category, cards, count, player, param)`.
fn set_possible_operation_info(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    set_operation_info_impl(cx, true)
}

fn set_operation_info_impl(cx: &mut Cx<'_>, possible: bool) -> Result<Flow, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    cx.check_action_permission()?;
    cx.check_count(6)?;
    let ct = u32::from_lua(cx, 1)?;
    let cate = u64::from_lua(cx, 2)?;
    let (count, player, param) = (
        u8::from_lua(cx, 4)?,
        u8::from_lua(cx, 5)?,
        i32::from_lua(cx, 6)?,
    );
    if !duel(cx)?.chain_exists(ct) {
        return Ok(Flow::Return);
    }
    let cards = match cx.object(3) {
        Some(ObjRef::Live(ObjKind::Card, id)) => Some(vec![crate::ids::CardId(id)]),
        Some(ObjRef::Live(ObjKind::Group, id)) => {
            Some(duel(cx)?.group_cards(crate::ids::GroupId(id)))
        }
        _ => None,
    };
    let group = match cards {
        Some(cards) => {
            // `CATEGORY_SPECIAL_SUMMON` with `PLAYER_ALL` assumes exactly two cards
            if !possible && cate == 0x200 && player == 3 && cards.len() != 2 {
                return Err(ScriptError::new("Called Duel.SetOperationInfo with CATEGORY_SPECIAL_SUMMON and PLAYER_ALL but the group size wasn't exactly 2."));
            }
            let id = duel(cx)?.new_group(cards);
            let handle = cx.register_object(ObjKind::Group, id.0, false);
            duel(cx)?.set_group_handle(id, handle);
            if let Some(g) = duel(cx)?.group_mut(id) {
                g.read_only = true;
            }
            Some(id)
        }
        None => None,
    };
    duel(cx)?.set_operation_info(ct, cate, group, count, player, param, possible);
    Ok(Flow::Return)
}

/// `Duel.GetOperationInfo(chain, category)`.
fn get_operation_info(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    get_operation_info_impl(cx, false)
}

/// `Duel.GetPossibleOperationInfo(chain, category)`.
fn get_possible_operation_info(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    get_operation_info_impl(cx, true)
}

fn get_operation_info_impl(cx: &mut Cx<'_>, possible: bool) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let (ct, cate) = (u32::from_lua(cx, 1)?, u64::from_lua(cx, 2)?);
    match duel(cx)?.get_operation_info(ct, cate, possible) {
        None => Ok(Flow::Return),
        Some(None) => {
            cx.push_boolean(false);
            Ok(Flow::Return)
        }
        Some(Some((cards, count, player, param))) => {
            cx.push_boolean(true);
            match cards {
                Some(g) => {
                    let h = duel(cx)?.group_handle(g);
                    cx.push_object(&h);
                }
                None => cx.push_nil(),
            }
            cx.push_integer(i64::from(count));
            cx.push_integer(i64::from(player));
            cx.push_integer(i64::from(param));
            Ok(Flow::Return)
        }
    }
}

/// `Duel.ClearOperationInfo(chain)`.
fn clear_operation_info(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(1)?;
    let ct = u32::from_lua(cx, 1)?;
    duel(cx)?.clear_operation_info(ct);
    Ok(Flow::Return)
}

/// Registers the `Duel` table (the functions ported so far).
pub fn register(state: &mut State) {
    state.register_library(
        "Duel",
        &[
            ("LoadScript", load_script),
            ("GetLP", get_lp),
            ("CheckLPCost", check_lp_cost),
            ("NegateActivation", negate_activation),
            ("NegateEffect", negate_effect),
            ("IsChainNegatable", is_chain_negatable),
            ("IsChainDisablable", is_chain_disablable),
            ("ChangeChainOperation", change_chain_operation),
            ("Activate", activate),
            ("ForceAttack", force_attack),
            ("CalculateDamage", calculate_damage),
            ("SetChainLimit", set_chain_limit),
            ("IsChainSolving", is_chain_solving),
            ("Release", release),
            ("GetControl", get_control),
            ("DiscardDeck", discard_deck),
            ("Sendto", sendto),
            ("HintSelection", hint_selection),
            ("DisableShuffleCheck", disable_shuffle_check),
            ("ConfirmDecktop", confirm_decktop),
            ("ConfirmExtratop", confirm_extratop),
            ("DisableSelfDestroyCheck", disable_selfdes_check),
            ("SetPossibleOperationInfo", set_possible_operation_info),
            ("GetPossibleOperationInfo", get_possible_operation_info),
            ("GetRandomNumber", get_random_number),
            ("CheckLocation", check_location),
            ("GetPlayersCount", get_players_count),
            ("TagSwap", tag_swap),
            ("RemoveCards", remove_cards),
            ("ShuffleDeck", shuffle_deck),
            ("ShuffleExtra", shuffle_extra),
            ("ShuffleHand", shuffle_hand),
            ("ChangePosition", change_position),
            ("CheckPhaseActivity", check_phase_activity),
            ("GetReasonPlayer", get_reason_player),
            ("IsBattlePhase", is_battle_phase),
            ("GetAttacker", get_attacker),
            ("GetAttackTarget", get_attack_target),
            ("GetBattleMonster", get_battle_monster),
            ("AddCustomActivityCounter", add_custom_activity_counter),
            ("GetCustomActivityCount", get_custom_activity_count),
            ("SetChainLimitTillChainEnd", set_chain_limit_till_chain_end),
            ("NegateRelatedChain", negate_related_chain),
            ("GetOperatedGroup", get_operated_group),
            ("SpecialSummon", special_summon),
            ("SpecialSummonStep", special_summon_step),
            ("SpecialSummonComplete", special_summon_complete),
            ("IsPlayerAffectedByEffect", is_player_affected_by_effect),
            ("GetPlayerEffect", get_player_effect),
            ("Damage", damage),
            ("PayLPCost", pay_lp_cost),
            (
                "IsPlayerCanSpecialSummonMonster",
                is_player_can_special_summon_monster,
            ),
            ("CreateToken", create_token),
            ("SSet", sset),
            ("GetMZoneCount", get_mzone_count),
            ("GetLocationCountFromEx", get_location_count_fromex),
            ("EnableGlobalFlag", enable_global_flag),
            ("GetDrawCount", get_draw_count),
            ("IsSummonCancelable", is_summon_cancelable),
            ("GetCounter", get_field_counter),
            ("SelectDisableField", select_disable_field),
            ("SelectFieldZone", select_field_zone),
            ("IsCanAddCounter", is_can_add_counter),
            ("IsCanRemoveCounter", is_can_remove_counter),
            ("RemoveCounter", remove_field_counter),
            ("GetCardFromCardID", get_card_from_card_id),
            ("GetCardSetcodeFromCode", get_card_setcode_from_code),
            ("GetCardAliasFromCode", get_card_alias_from_code),
            ("GetCardTypeFromCode", get_card_type_from_code),
            ("GetCardLevelFromCode", get_card_level_from_code),
            ("GetCardAttributeFromCode", get_card_attribute_from_code),
            ("GetCardRaceFromCode", get_card_race_from_code),
            ("GetCardAttackFromCode", get_card_attack_from_code),
            ("GetCardDefenseFromCode", get_card_defense_from_code),
            ("GetCardRscaleFromCode", get_card_rscale_from_code),
            ("GetCardLscaleFromCode", get_card_lscale_from_code),
            ("GetCardLinkMarkerFromCode", get_card_link_marker_from_code),
            ("Summon", summon),
            ("SpecialSummonRule", special_summon_rule),
            ("SynchroSummon", synchro_summon),
            ("XyzSummon", xyz_summon),
            ("LinkSummon", link_summon),
            ("ProcedureSummon", procedure_summon),
            ("PendulumSummon", pendulum_summon),
            ("GetFusionMaterial", get_fusion_material),
            ("SelectFusionMaterial", select_fusion_material),
            ("SetFusionMaterial", set_fusion_material),
            ("GetChainMaterial", get_chain_material),
            ("IsPlayerCanPendulumSummon", is_player_can_pendulum_summon),
            (
                "IsPlayerCanProcedureSummonGroup",
                is_player_can_procedure_summon_group,
            ),
            ("ProcedureSummonGroup", procedure_summon_group),
            ("MSet", mset),
            ("GetUsableMZoneCount", get_usable_mzone_count),
            ("SelectOption", select_option),
            ("DiscardHand", discard_hand),
            ("Recover", recover),
            ("IsAbleToEnterBP", is_able_to_enter_bp),
            ("GetActivityCount", get_activity_count),
            ("RegisterFlagEffect", register_flag_effect),
            ("GetFlagEffect", get_flag_effect),
            ("ResetFlagEffect", reset_flag_effect),
            ("SetFlagEffectLabel", set_flag_effect_label),
            ("GetFlagEffectLabel", get_flag_effect_label),
            ("IsPhase", is_phase),
            ("IsDuelType", is_duel_type),
            ("IsPlayerCanDraw", is_player_can_draw),
            ("IsEnvironment", is_environment),
            ("CheckTiming", check_timing),
            ("GetChainEvent", get_chain_event),
            ("CheckChainUniqueness", check_chain_uniqueness),
            ("GetReleaseGroup", get_release_group),
            ("ChangeTargetCard", change_target_card),
            ("ChangeTargetPlayer", change_target_player),
            ("ChangeTargetParam", change_target_param),
            ("CheckChainTarget", check_chain_target),
            ("SetSelectedCard", set_selected_card),
            ("GrabSelectedCard", grab_selected_card),
            ("Readjust", readjust),
            ("AdjustInstantly", adjust_instantly),
            ("GetTributeGroup", get_tribute_group),
            ("GetTributeCount", get_tribute_count),
            ("GetReleaseGroupCount", get_release_group_count),
            ("GetLinkedGroup", get_linked_group),
            ("GetLinkedGroupCount", get_linked_group_count),
            ("GetLinkedZone", get_linked_zone),
            ("GetFreeLinkedZone", get_free_linked_zone),
            ("IsPlayerCanSummon", is_player_can_summon),
            ("CanPlayerSetMonster", can_player_set_monster),
            ("IsPlayerCanFlipSummon", is_player_can_flip_summon),
            ("IsPlayerCanSpecialSummon", is_player_can_special_summon),
            (
                "IsPlayerCanSpecialSummonCount",
                is_player_can_special_summon_count,
            ),
            (
                "IsPlayerCanAdditionalSummon",
                is_player_can_additional_summon,
            ),
            ("Win", win),
            ("GetStartingHand", get_starting_hand),
            ("CheckSummonedCount", check_summoned_count),
            ("IncreaseSummonedCount", increase_summoned_count),
            ("SetCoinResult", set_coin_result),
            ("SetDiceResult", set_dice_result),
            ("GetOperationCount", get_operation_count),
            ("ClearTargetCard", clear_target_card),
            ("GetTargetCount", get_target_count),
            ("SelectPosition", select_position),
            ("AnnounceRace", announce_race),
            ("AnnounceAttribute", announce_attribute),
            ("AnnounceNumber", announce_number),
            ("AnnounceCard", announce_card),
            ("CheckTribute", check_tribute),
            ("SelectTribute", select_tribute),
            ("CheckReleaseGroup", check_release_group),
            ("CheckReleaseGroupEx", check_release_group_ex),
            ("SelectReleaseGroup", select_release_group),
            ("SelectReleaseGroupEx", select_release_group_ex),
            ("SelectCardsFromCodes", select_cards_from_codes),
            ("AnnounceNumberRange", announce_number_range),
            ("AnnounceLevel", announce_number_range),
            ("AnnounceType", announce_type),
            ("AnnounceCoin", announce_coin),
            ("GetEnvironment", get_environment),
            ("IsPlayerCanRelease", is_player_can_release),
            ("IsPlayerCanRemove", is_player_can_remove),
            ("IsPlayerCanSendtoHand", is_player_can_sendto_hand),
            ("IsPlayerCanSendtoGrave", is_player_can_sendto_grave),
            ("IsPlayerCanSendtoDeck", is_player_can_sendto_deck),
            ("CanPlayerSetSpellTrap", can_player_set_spell_trap),
            ("SortDecktop", sort_decktop),
            ("CheckEvent", check_event),
            ("MoveSequence", move_sequence),
            ("SwapSequence", swap_sequence),
            ("ShuffleSetCard", shuffle_set_card),
            ("SwapDeckAndGrave", swap_deck_and_grave),
            ("MoveToField", move_to_field),
            ("Overlay", overlay),
            ("GetOverlayCount", get_overlay_count),
            ("GetBattledCount", get_battled_count),
            ("Equip", equip),
            ("NegateAttack", negate_attack),
            ("SkipPhase", skip_phase),
            ("SwapControl", swap_control),
            ("NegateSummon", negate_summon),
            ("AssumeReset", assume_reset),
            ("ChangeAttacker", change_attacker),
            ("ChainAttack", chain_attack),
            ("ChangeAttackTarget", change_attack_target),
            ("ReturnToField", return_to_field),
            ("RockPaperScissors", rock_paper_scissors),
            ("EquipComplete", equip_complete),
            ("AttackCostPaid", attack_cost_paid),
            ("IsAttackCostPaid", is_attack_cost_paid),
            ("IsDamageCalculated", is_damage_calculated),
            ("GetBattleDamage", get_battle_damage),
            ("ChangeBattleDamage", change_battle_damage),
            ("CheckRemoveOverlayCard", check_remove_overlay_card),
            ("RemoveOverlayCard", remove_overlay_card),
            ("GetOverlayGroup", get_overlay_group),
            ("RaiseEvent", raise_event),
            ("RaiseSingleEvent", raise_single_event),
            ("TossCoin", toss_coin),
            ("TossDice", toss_dice),
            ("GetCoinResult", get_coin_result),
            ("GetDiceResult", get_dice_result),
            ("SortDeckbottom", sort_deckbottom),
            ("IsPlayerCanDiscardDeck", is_player_can_discard_deck),
            (
                "IsPlayerCanDiscardDeckAsCost",
                is_player_can_discard_deck_as_cost,
            ),
            ("RegisterEffect", register_effect),
            ("GetReasonEffect", get_reason_effect),
            ("GetDuelType", get_duel_type),
            ("SetLP", set_lp),
            ("GetTurnPlayer", get_turn_player),
            ("IsTurnPlayer", is_turn_player),
            ("GetTurnCount", get_turn_count),
            ("GetCurrentPhase", get_current_phase),
            ("IsMainPhase", is_main_phase),
            ("GetFieldGroup", get_field_group),
            ("GetFieldGroupCount", get_field_group_count),
            ("GetFieldCard", get_field_card),
            ("Draw", draw),
            ("Hint", hint),
            ("SendtoGrave", sendto_grave),
            ("Destroy", destroy),
            ("SendtoHand", sendto_hand),
            ("SendtoDeck", sendto_deck),
            ("SendtoExtraP", sendto_extra_p),
            ("RDComplete", rd_complete),
            ("MajesticCopy", majestic_copy),
            ("GetRitualMaterial", get_ritual_material),
            ("ReleaseRitualMaterial", release_ritual_material),
            ("Remove", remove),
            ("BreakEffect", break_effect),
            ("ConfirmCards", confirm_cards),
            ("SelectYesNo", select_yes_no),
            ("SelectEffectYesNo", select_effect_yes_no),
            ("GetChainInfo", get_chain_info),
            ("GetFirstTarget", get_first_target),
            ("SetTargetCard", set_target_card),
            ("SetTargetPlayer", set_target_player),
            ("SetTargetParam", set_target_param),
            ("IsExistingTarget", is_existing_target),
            ("SelectMatchingCard", select_matching_card),
            ("SelectTarget", select_target),
            ("GetCurrentChain", get_current_chain),
            ("SetOperationInfo", set_operation_info),
            ("GetOperationInfo", get_operation_info),
            ("ClearOperationInfo", clear_operation_info),
            ("GetLocationCount", get_location_count),
            ("GetDecktopGroup", get_decktop_group),
            ("GetDeckbottomGroup", get_deckbottom_group),
            ("GetExtraTopGroup", get_extratop_group),
            ("GetMatchingGroup", get_matching_group),
            ("GetMatchingGroupCount", get_matching_group_count),
            ("GetFirstMatchingCard", get_first_matching_card),
            ("IsExistingMatchingCard", is_existing_matching_card),
        ],
    );
}
