//! The `Card` script library. Upstream: `libcard.cpp`.
//!
//! The getters and predicates here return the printed values, adjusted for the card's state
//! (status, position, zone). Continuous effects registered on the card are *not* consulted yet:
//! a card with a stat-, type- or code-changing effect gets the wrong answer. They must be
//! re-pointed at the effect-aware versions (`card_filter_effect` / `effect_get_value`).
//! `script_vs_oracle.rs` checks the ported functions against the C++ core on effect-free cards.

use crate::card::Card;
use crate::ids::{CardId, EffectId};
use crate::script::lua::{Cx, DuelHandle, Flow, FromLua, ScriptError, Stat, State};
use crate::types::constants as c;

fn card_of<'a>(cx: &'a mut Cx<'_>, id: CardId) -> Result<&'a Card, ScriptError> {
    let duel = cx
        .context::<DuelHandle>()
        .map(DuelHandle::duel)
        .ok_or_else(|| ScriptError::new("no duel"))?;
    duel.card(id)
        .ok_or_else(|| ScriptError::new("Attempting to access deleted object."))
}

fn has_status_bit(k: &Card, mask: u64) -> bool {
    u64::from(k.status) & mask != 0
}

/// A getter with no extra parameters that returns one integer.
macro_rules! getter {
    ($name:ident, |$c:ident| $body:expr) => {
        fn $name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let id = CardId::from_lua(cx, 1)?;
            let $c = card_of(cx, id)?;
            let v: i64 = $body;
            cx.push_integer(v);
            Ok(Flow::Return)
        }
    };
}

fn duel_of<'a>(cx: &'a mut Cx<'_>) -> Result<&'a mut crate::api::Duel, ScriptError> {
    cx.context::<DuelHandle>()
        .map(DuelHandle::duel)
        .ok_or_else(|| ScriptError::new("no duel"))
}

/// The `(scard, sumtype)` arguments starting at `base`.
fn summon_ctx_parts(cx: &mut Cx<'_>, base: i32) -> Result<(Option<CardId>, u64), ScriptError> {
    let scard = if cx.arg_count() >= base && !cx.is_nil(base) {
        Some(CardId::from_lua(cx, base)?)
    } else {
        None
    };
    let sumtype = Option::<u64>::from_lua(cx, base + 1)?.unwrap_or(0);
    Ok((scard, sumtype))
}

/// The `(scard, sumtype, playerid)` arguments starting at `base`: the player is read when its slot (`base + 2`) exists
/// (`lua_gettop(L) > base + 1`), else it is the reason player for a Fusion summon type (`fusion_default`: the getters; the
/// predicates use `PLAYER_NONE`) or `PLAYER_NONE`.
fn summon_ctx(
    cx: &mut Cx<'_>,
    base: i32,
    fusion_default: bool,
) -> Result<(Option<CardId>, u64, u8), ScriptError> {
    let (scard, sumtype) = summon_ctx_parts(cx, base)?;
    let player = if cx.arg_count() > base + 1 {
        u8::from_lua(cx, base + 2)?
    } else if fusion_default && sumtype == 0x4300_0000 {
        duel_of(cx)?.reason_player()
    } else {
        2
    };
    Ok((scard, sumtype, player))
}

/// `Card:GetCode()`: the current name and second name, or with summon-context arguments every summon-time code.
fn get_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    if cx.arg_count() > 1 {
        let (scard, sumtype, player) = summon_ctx(cx, 2, true)?;
        let codes = duel_of(cx)?.script_card_get_summon_codes(id, scard, sumtype, player);
        if codes.is_empty() {
            cx.push_nil();
            return Ok(Flow::Return);
        }
        for code in codes {
            cx.push_integer(i64::from(code));
        }
        return Ok(Flow::Return);
    }
    let v = duel_of(cx)?.script_card_get_code(id);
    cx.push_integer(i64::from(v));
    let other = duel_of(cx)?.script_card_get_another_code(id);
    if other != 0 {
        cx.push_integer(i64::from(other));
    }
    Ok(Flow::Return)
}

/// A getter that goes through the duel (effects applied); extra arguments are ignored, as upstream does.
macro_rules! effect_getter {
    ($name:ident, $method:ident) => {
        fn $name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let id = CardId::from_lua(cx, 1)?;
            let v = duel_of(cx)?.$method(id);
            cx.push_integer(i64::try_from(v).unwrap_or(i64::MAX));
            Ok(Flow::Return)
        }
    };
}
/// `Card:GetAttribute([scard[, sumtype[, playerid]]])`.
fn get_attribute(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (scard, sumtype, player) = summon_ctx(cx, 2, true)?;
    let v = duel_of(cx)?.script_card_get_attribute_ctx(id, scard, sumtype, player);
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}
/// `Card:GetRace([scard[, sumtype[, playerid]]])`.
fn get_race(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (scard, sumtype, player) = summon_ctx(cx, 2, true)?;
    let v = duel_of(cx)?.script_card_get_race_ctx(id, scard, sumtype, player);
    cx.push_integer(i64::try_from(v).unwrap_or(i64::MAX));
    Ok(Flow::Return)
}
effect_getter!(get_level, card_get_level);
effect_getter!(get_rank, card_get_rank);

/// `Card:GetType()`: the current type, effects applied.
fn get_type(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (scard, sumtype, player) = summon_ctx(cx, 2, true)?;
    let v = duel_of(cx)?.script_card_get_type_ctx(id, scard, sumtype, player);
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}

getter!(get_original_code, |k| {
    let d = k.data();
    let dif = i64::from(d.code) - i64::from(d.alias);
    i64::from(if d.alias != 0 && dif > -10 && dif < 10 {
        d.alias
    } else {
        d.code
    })
});
getter!(get_original_type, |k| i64::from(k.data().card_type));
getter!(
    get_original_attribute,
    |k| if has_status_bit(k, c::STATUS_NO_LEVEL) {
        0
    } else {
        i64::from(k.data().attribute)
    }
);
getter!(
    get_original_race,
    |k| if has_status_bit(k, c::STATUS_NO_LEVEL) {
        0
    } else {
        i64::try_from(k.data().race).unwrap_or(i64::MAX)
    }
);
getter!(get_original_level, |k| {
    if k.data().card_type & (c::TYPE_XYZ | c::TYPE_LINK) as u32 != 0
        || has_status_bit(k, c::STATUS_NO_LEVEL)
    {
        0
    } else {
        i64::from(k.data().level)
    }
});
getter!(
    get_original_rank,
    |k| if k.data().card_type & c::TYPE_XYZ as u32 == 0 {
        0
    } else {
        i64::from(k.data().level)
    }
);
getter!(get_original_left_scale, |k| i64::from(k.data().left_scale));
getter!(get_original_right_scale, |k| i64::from(
    k.data().right_scale
));
effect_getter!(get_link, card_get_link);
effect_getter!(get_link_marker, card_get_link_marker);
/// An attack/defense getter: the current value (effects applied), never negative.
macro_rules! stat_getter {
    ($name:ident, $stat:expr) => {
        fn $name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let id = CardId::from_lua(cx, 1)?;
            let v = duel_of(cx)?.card_get_stat(id, $stat);
            cx.push_integer(i64::from(v.max(0)));
            Ok(Flow::Return)
        }
    };
}
stat_getter!(get_attack, Stat::Attack);
stat_getter!(get_defense, Stat::Defense);
stat_getter!(get_base_attack, Stat::BaseAttack);
stat_getter!(get_base_defense, Stat::BaseDefense);
getter!(get_owner, |k| i64::from(k.owner.id()));
getter!(get_controler, |k| k
    .controller
    .map_or(2, |p| i64::from(p.id())));
getter!(get_previous_controler, |k| k
    .previous
    .controller
    .map_or(2, |p| i64::from(p.id())));
getter!(get_reason, |k| i64::from(k.reason));
getter!(get_reason_player, |k| i64::from(k.reason_player));
fn get_left_scale(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let v = duel_of(cx)?.card_scale(id, true);
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}
fn get_right_scale(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let v = duel_of(cx)?.card_scale(id, false);
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}
getter!(
    get_text_attack,
    |k| if has_status_bit(k, c::STATUS_NO_LEVEL) {
        0
    } else {
        i64::from(k.data().attack)
    }
);
getter!(
    get_text_defense,
    |k| if has_status_bit(k, c::STATUS_NO_LEVEL) {
        0
    } else {
        i64::from(k.data().defense)
    }
);
getter!(get_destination, |k| i64::from(k.sendto.location));
getter!(get_position, |k| i64::from(k.position));
getter!(get_previous_position, |k| i64::from(k.previous.position));
getter!(get_previous_location, |k| i64::from(k.previous.location));
getter!(get_sequence, |k| i64::from(k.sequence));
getter!(get_previous_sequence, |k| i64::from(k.previous.sequence));
getter!(get_field_id, |k| i64::from(k.fieldid));
getter!(get_turn_id, |k| i64::from(k.turnid));
getter!(get_turn_counter, |k| i64::from(k.turn_counter));
getter!(get_battle_position, |k| i64::from(k.temp_position));
getter!(get_real_field_id, |k| i64::from(k.fieldid_r));
getter!(get_location, |k| {
    let hidden = c::STATUS_SUMMONING
        | c::STATUS_SUMMON_DISABLED
        | c::STATUS_ACTIVATE_DISABLED
        | c::STATUS_SPSUMMON_STEP;
    if u64::from(k.status) & hidden != 0 {
        0
    } else {
        i64::from(k.location)
    }
});

/// A predicate on the card with one integer argument (`self` plus the argument are required).
macro_rules! test_with {
    ($name:ident, $t:ty, |$c:ident, $v:ident| $body:expr) => {
        fn $name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let id = CardId::from_lua(cx, 1)?;
            cx.check_count(2)?;
            let $v = <$t as FromLua>::from_lua(cx, 2)?;
            let $c = card_of(cx, id)?;
            let r: bool = $body;
            cx.push_boolean(r);
            Ok(Flow::Return)
        }
    };
}

/// Whether any value in the table or argument list from index 2 equals `val` (nil entries are
/// skipped; the search stops at the first match). Upstream: `is_prop` / `lua_find_in_table_or_in_stack`.
fn find_value(cx: &mut Cx<'_>, val: u32) -> Result<bool, ScriptError> {
    let mut found = false;
    cx.for_each_table_or_stack(2, |cx| {
        if found || cx.is_nil(-1) {
            return Ok(());
        }
        found = u32::from_lua(cx, -1)? == val;
        Ok(())
    })?;
    Ok(found)
}

/// A predicate over "one of these values" arguments; `$val` is computed from the card.
macro_rules! prop_test {
    ($name:ident, |$c:ident| $val:expr) => {
        fn $name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let id = CardId::from_lua(cx, 1)?;
            cx.check_count(2)?;
            let $c = card_of(cx, id)?;
            let val: u32 = $val;
            let r = find_value(cx, val)?;
            cx.push_boolean(r);
            Ok(Flow::Return)
        }
    };
}

/// `Card:IsCode(...)`: the current name or the current second name matches any argument.
fn is_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let code1 = duel_of(cx)?.script_card_get_code(id);
    let code2 = duel_of(cx)?.script_card_get_another_code(id);
    let mut found = false;
    cx.for_each_table_or_stack(2, |cx| {
        if found || cx.is_nil(-1) {
            return Ok(());
        }
        let t = u32::from_lua(cx, -1)?;
        found = code1 == t || (code2 != 0 && code2 == t);
        Ok(())
    })?;
    cx.push_boolean(found);
    Ok(Flow::Return)
}
/// `Card:IsAbleToHand(player, reason, effect)`, `IsAbleToDeck`, `IsAbleToExtra` (same arguments),
/// `IsAbleToGrave(reason, player, effect)` and `IsAbleToRemove(player, pos, reason, effect)`.
/// `kind`: 0 Grave, 1 Hand, 2 Deck, 3 Extra, 4 Remove.
fn is_able_to(cx: &mut Cx<'_>, kind: u8) -> Result<Flow, ScriptError> {
    use crate::types::constants as k;
    let id = CardId::from_lua(cx, 1)?;
    // `lua_get<T>(L, idx, default)`: absent, nil or of another type gives the default
    let (player, pos, reason, re) = match kind {
        0 => (
            <Option<u8>>::from_lua(cx, 3)?,
            1,
            <Option<u32>>::from_lua(cx, 2)?.unwrap_or(k::REASON_EFFECT as u32),
            <Option<crate::ids::EffectId>>::from_lua(cx, 4)?,
        ),
        4 => (
            <Option<u8>>::from_lua(cx, 2)?,
            <Option<u8>>::from_lua(cx, 3)?.map_or(5, u32::from),
            <Option<u32>>::from_lua(cx, 4)?.unwrap_or(k::REASON_EFFECT as u32),
            <Option<crate::ids::EffectId>>::from_lua(cx, 5)?,
        ),
        _ => (
            <Option<u8>>::from_lua(cx, 2)?,
            1,
            <Option<u32>>::from_lua(cx, 3)?.unwrap_or(k::REASON_EFFECT as u32),
            <Option<crate::ids::EffectId>>::from_lua(cx, 4)?,
        ),
    };
    let b = duel_of(cx)?.card_able_to_args(id, kind, player, pos, reason, re);
    cx.push_boolean(b);
    Ok(Flow::Return)
}
fn is_able_to_hand(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_able_to(cx, 1)
}
fn is_able_to_grave(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_able_to(cx, 0)
}
fn is_able_to_remove(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_able_to(cx, 4)
}
fn is_able_to_deck(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_able_to(cx, 2)
}
fn is_able_to_extra(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_able_to(cx, 3)
}
/// `Card:IsCanBeEffectTarget([effect])`.
fn is_can_be_effect_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let effect = if cx.arg_count() > 1 {
        Some(crate::ids::EffectId::from_lua(cx, 2)?)
    } else {
        None
    };
    let ok = match effect {
        Some(e) => duel_of(cx)?.can_be_effect_target_by(id, Some(e)),
        None => duel_of(cx)?.can_be_effect_target(id),
    };
    cx.push_boolean(ok);
    Ok(Flow::Return)
}
/// `Card:IsDestructable([effect])`.
fn is_destructable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let effect = if cx.arg_count() > 1 {
        Some(crate::ids::EffectId::from_lua(cx, 2)?)
    } else {
        None
    };
    match duel_of(cx)?.card_destructable(id, effect) {
        Some(b) => cx.push_boolean(b),
        None => {
            return Err(ScriptError::new(
                "indestructibility effects are not ported yet",
            ))
        }
    }
    Ok(Flow::Return)
}
/// `Card:IsAbleToGraveAsCost([player[, effect]])` and `Card:IsAbleToRemoveAsCost([pos[, player[, effect]]])`.
fn is_able_to_cost(cx: &mut Cx<'_>, to: crate::script::lua::SendTo) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let remove = matches!(to, crate::script::lua::SendTo::Remove);
    let player_idx = if remove { 3 } else { 2 };
    let player = <Option<u8>>::from_lua(cx, player_idx)?;
    let pos = if remove {
        <Option<u8>>::from_lua(cx, 2)?.map_or(5, u32::from)
    } else {
        1
    };
    let re = <Option<crate::ids::EffectId>>::from_lua(cx, player_idx + 1)?;
    let ok = duel_of(cx)?.card_able_to_cost(id, to, player, pos, re);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}
/// `Card:IsAbleToHandAsCost`, `IsAbleToDeckAsCost`, `IsAbleToExtraAsCost` and `IsAbleToDeckOrExtraAsCost`.
fn is_able_to_zone_cost(cx: &mut Cx<'_>, kind: u8) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let player = <Option<u8>>::from_lua(cx, 2)?;
    let re = <Option<crate::ids::EffectId>>::from_lua(cx, 3)?;
    let ok = duel_of(cx)?.card_able_to_cost_zone(id, kind, player, re);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}
fn is_able_to_hand_as_cost(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_able_to_zone_cost(cx, 0)
}
fn is_able_to_deck_as_cost(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_able_to_zone_cost(cx, 1)
}
fn is_able_to_extra_as_cost(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_able_to_zone_cost(cx, 2)
}
fn is_able_to_deck_or_extra_as_cost(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_able_to_zone_cost(cx, 3)
}
/// `Card:IsReleasable([reason, player])` and `Card:IsReleasableByEffect([effect, player])`.
fn is_releasable_native(cx: &mut Cx<'_>, by_effect: bool) -> Result<Flow, ScriptError> {
    use crate::types::constants as k;
    let id = CardId::from_lua(cx, 1)?;
    let player = <Option<u8>>::from_lua(cx, 3)?;
    let player = match player {
        Some(p) => p,
        None => duel_of(cx)?.reason_player_value(),
    };
    let (reason, effect) = if by_effect {
        let re = <Option<crate::ids::EffectId>>::from_lua(cx, 2)?;
        (
            k::REASON_EFFECT as u32,
            Some(match re {
                Some(e) => Some(e),
                None => duel_of(cx)?.reason_effect_value(),
            }),
        )
    } else {
        (
            <Option<u32>>::from_lua(cx, 2)?.unwrap_or(k::REASON_COST as u32),
            None,
        )
    };
    let b = duel_of(cx)?.card_releasable_lua(id, player, reason, effect);
    cx.push_boolean(b);
    Ok(Flow::Return)
}
fn is_releasable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_releasable_native(cx, false)
}
fn is_releasable_by_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_releasable_native(cx, true)
}
/// `Card:GetTributeRequirement()`.
fn get_tribute_requirement(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let Some((min, max)) = duel_of(cx)?.card_summon_tribute_count(id) else {
        return Err(ScriptError::new(
            "EFFECT_DECREASE_TRIBUTE effects are not ported yet",
        ));
    };
    cx.push_integer(i64::from(min));
    cx.push_integer(i64::from(max));
    Ok(Flow::Return)
}
fn is_able_to_grave_as_cost(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_able_to_cost(cx, crate::script::lua::SendTo::Grave)
}
fn is_able_to_remove_as_cost(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_able_to_cost(cx, crate::script::lua::SendTo::Remove)
}
/// `Card:IsCanBeSpecialSummoned(effect, sumtype, sumplayer, nocheck, nolimit[, sumpos[, toplayer[, zone]]])`.
fn is_can_be_special_summoned(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(6)?;
    let effect = crate::ids::EffectId::from_lua(cx, 2)?;
    let sumtype = u32::from_lua(cx, 3)?;
    let sumplayer = u8::from_lua(cx, 4)?;
    let nocheck = bool::from_lua(cx, 5)?;
    let nolimit = bool::from_lua(cx, 6)?;
    let sumpos =
        <Option<u8>>::from_lua(cx, 7)?.unwrap_or(crate::types::constants::POS_FACEUP as u8);
    let toplayer = <Option<u8>>::from_lua(cx, 8)?.unwrap_or(sumplayer);
    let zone = <Option<u32>>::from_lua(cx, 9)?.unwrap_or(0xff);
    let ok = duel_of(cx)?.script_card_can_be_special_summoned(
        id,
        effect,
        sumtype,
        u32::from(sumpos),
        sumplayer,
        toplayer,
        nocheck,
        nolimit,
        zone,
    );
    cx.push_boolean(ok);
    Ok(Flow::Return)
}
/// `Card:GetSummonType()`.
fn get_summon_type(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (t, _, _) = duel_of(cx)?.card_summon_info(id);
    cx.push_integer(i64::from(t));
    Ok(Flow::Return)
}
/// `Card:GetSummonLocation()`.
fn get_summon_location(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (_, l, _) = duel_of(cx)?.card_summon_info(id);
    cx.push_integer(i64::from(l));
    Ok(Flow::Return)
}
/// `Card:GetSummonPlayer()`.
fn get_summon_player(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (_, _, p) = duel_of(cx)?.card_summon_info(id);
    cx.push_integer(i64::from(p));
    Ok(Flow::Return)
}
/// `Card:IsSetCard(...)`: any current setcode matches any argument (`match_setcode`).
fn is_set_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let sets = if cx.arg_count() > 2 {
        let (scard, sumtype) = summon_ctx_parts(cx, 3)?;
        let player = if cx.arg_count() > 4 {
            Option::<u8>::from_lua(cx, 5)?.unwrap_or(2)
        } else {
            2
        };
        duel_of(cx)?.script_card_get_summon_set_card(id, scard, sumtype, player)
    } else {
        duel_of(cx)?.script_card_get_set_card(id)
    };
    let mut found = false;
    cx.for_each_table_or_stack_to(2, 2, |cx| {
        if found || cx.is_nil(-1) {
            return Ok(());
        }
        let want = u16::from_lua(cx, -1)?;
        found = sets
            .iter()
            .any(|&sc| (want & 0xfff) == (sc & 0xfff) && (want & sc) == want);
        Ok(())
    })?;
    cx.push_boolean(found);
    Ok(Flow::Return)
}
/// The setcodes as upstream's ordered `std::set`.
fn ordered_setcodes(mut v: Vec<u16>) -> Vec<u16> {
    v.sort_unstable();
    v.dedup();
    v
}

/// `Card:GetSetCard()`; the optional summon-context arguments are `(scard, sumtype, playerid)`.
fn get_set_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let sets = if cx.arg_count() > 1 {
        let (scard, sumtype, player) = summon_ctx(cx, 2, true)?;
        duel_of(cx)?.script_card_get_summon_set_card(id, scard, sumtype, player)
    } else {
        duel_of(cx)?.script_card_get_set_card(id)
    };
    let sets = ordered_setcodes(sets);
    if sets.is_empty() {
        cx.push_nil();
    }
    for s in sets {
        cx.push_integer(i64::from(s));
    }
    Ok(Flow::Return)
}

/// `Card:GetPreviousSetCard()`.
fn get_previous_set_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let sets = ordered_setcodes(duel_of(cx)?.script_card_get_pre_set_card(id));
    if sets.is_empty() {
        cx.push_nil();
    }
    for s in sets {
        cx.push_integer(i64::from(s));
    }
    Ok(Flow::Return)
}

/// `Card:IsPreviousSetCard(...)`.
fn is_previous_set_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let sets = duel_of(cx)?.script_card_get_pre_set_card(id);
    let mut found = false;
    cx.for_each_table_or_stack(2, |cx| {
        if found || cx.is_nil(-1) {
            return Ok(());
        }
        let want = u16::from_lua(cx, -1)?;
        found = sets
            .iter()
            .any(|&sc| (want & 0xfff) == (sc & 0xfff) && (want & sc) == want);
        Ok(())
    })?;
    cx.push_boolean(found);
    Ok(Flow::Return)
}

/// `Card:GetPreviousCodeOnField()`: the code, and the second code when there is one.
fn get_previous_code_on_field(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (code, code2) = {
        let p = &card_of(cx, id)?.prev_state;
        (p.code, p.code2)
    };
    cx.push_integer(i64::from(code));
    if code2 != 0 {
        cx.push_integer(i64::from(code2));
    }
    Ok(Flow::Return)
}

getter!(get_previous_type_on_field, |k| i64::from(
    k.prev_state.card_type
));
getter!(get_previous_level_on_field, |k| i64::from(
    k.prev_state.level
));
getter!(get_previous_rank_on_field, |k| i64::from(k.prev_state.rank));
getter!(get_previous_attribute_on_field, |k| i64::from(
    k.prev_state.attribute
));
getter!(get_previous_race_on_field, |k| i64::try_from(
    k.prev_state.race
)
.unwrap_or(i64::MAX));
getter!(get_previous_attack_on_field, |k| i64::from(
    k.prev_state.attack
));
getter!(get_previous_defense_on_field, |k| i64::from(
    k.prev_state.defense
));

/// `Card:SetStatus(status, enable)`: ignored while the card is copying an effect.
fn set_status(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    if u64::from(card_of(cx, id)?.status) & c::STATUS_COPYING_EFFECT != 0 {
        return Ok(Flow::Return);
    }
    let status = u32::from_lua(cx, 2)?;
    let enable = bool::from_lua(cx, 3)?;
    duel_of(cx)?.card_set_status(id, status, enable);
    Ok(Flow::Return)
}

/// `Card:GetCardEffect([code])`: the effects, or nil when there are none.
fn get_card_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let code: u32 = cx.int_or(2, 0);
    let effects = duel_of(cx)?.script_card_get_card_effect(id, code);
    let mut handles = Vec::new();
    for e in effects {
        handles.push(effect_object(cx, e)?);
    }
    if handles.is_empty() {
        cx.push_nil();
        return Ok(Flow::Return);
    }
    for h in &handles {
        cx.push_object(h);
    }
    Ok(Flow::Return)
}

/// `Card:GetOwnEffects()`.
fn get_own_effects(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    for e in duel_of(cx)?.script_card_get_own_effects(id) {
        let h = effect_object(cx, e)?;
        cx.push_object(&h);
    }
    Ok(Flow::Return)
}

/// `Card:GetEffectCount(code)`.
fn get_effect_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let code = u32::from_lua(cx, 2)?;
    let n = duel_of(cx)?.card_effect_count(id, code);
    cx.push_integer(n as i64);
    Ok(Flow::Return)
}

/// `Card:CreateRelation(card, reset)`.
fn create_relation(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let target = CardId::from_lua(cx, 2)?;
    let reset = u32::from_lua(cx, 3)?;
    duel_of(cx)?.card_create_relation(id, target, reset);
    Ok(Flow::Return)
}

/// `Card:ReleaseRelation(card)`.
fn release_relation(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let target = CardId::from_lua(cx, 2)?;
    duel_of(cx)?.card_release_relation(id, target);
    Ok(Flow::Return)
}

/// `Card:IsRelateToCard(card)`.
fn is_relate_to_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let target = CardId::from_lua(cx, 2)?;
    let b = duel_of(cx)?.card_is_related_to_card(id, target);
    cx.push_boolean(b);
    Ok(Flow::Return)
}

/// `Card:CreateEffectRelation(effect)`.
fn create_effect_relation(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let e = crate::ids::EffectId::from_lua(cx, 2)?;
    duel_of(cx)?.card_create_effect_relation(id, e);
    Ok(Flow::Return)
}

/// `Card:ReleaseEffectRelation(effect)`.
fn release_effect_relation(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let e = crate::ids::EffectId::from_lua(cx, 2)?;
    duel_of(cx)?.card_release_effect_relation(id, e);
    Ok(Flow::Return)
}

/// `Card:ClearEffectRelation()`.
fn clear_effect_relation(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    duel_of(cx)?.card_clear_effect_relation(id);
    Ok(Flow::Return)
}

/// `Card:SetMaterial(card or group or nil)`.
fn set_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use crate::script::lua::{ObjKind, ObjRef};
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let materials = match cx.object(2) {
        Some(ObjRef::Deleted) => {
            return Err(ScriptError::new("Attempting to access deleted object."))
        }
        Some(ObjRef::Live(ObjKind::Card, c)) => vec![CardId(c)],
        Some(ObjRef::Live(ObjKind::Group, g)) => duel_of(cx)?.group_cards(crate::ids::GroupId(g)),
        _ if cx.is_nil(2) => Vec::new(),
        _ => return Err(cx.param_error_for(2, "Card\" or \"Group")),
    };
    duel_of(cx)?.card_set_material(id, materials);
    Ok(Flow::Return)
}

/// `Card:GetMaterial()`.
fn get_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let cards = card_of(cx, id)?.material_cards.clone();
    push_cards_group(cx, cards)?;
    Ok(Flow::Return)
}

/// `Card:GetMaterialCount()`.
fn get_material_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let n = card_of(cx, id)?.material_cards.len();
    cx.push_integer(n as i64);
    Ok(Flow::Return)
}

/// `Card:IsGeminiState()`.
fn is_gemini_state(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let b = duel_of(cx)?.card_is_gemini_state(id);
    cx.push_boolean(b);
    Ok(Flow::Return)
}

/// Upstream `pduel->new_effect()` gives every effect a Lua object; effects the core builds for a
/// native (markers, counter and Gemini effects) need one too, or scripts that list the card's
/// effects (`GetOwnEffects`, `GetCardEffect`, `IsHasEffect`) get nil for them.
fn give_lua_object(cx: &mut Cx<'_>, effect: EffectId) -> Result<(), ScriptError> {
    if duel_of(cx)?.effect_handle(effect).strong != 0 {
        return Ok(());
    }
    let handle = cx.register_object(crate::script::lua::ObjKind::Effect, effect.0, false);
    duel_of(cx)?
        .effect_mut(effect)
        .ok_or_else(|| ScriptError::new("Attempting to access deleted object."))?
        .lua = handle;
    Ok(())
}

/// The effect's Lua object, created now when the core built the effect without one (upstream creates it in `duel::new_effect`).
pub(super) fn effect_object(
    cx: &mut Cx<'_>,
    effect: EffectId,
) -> Result<crate::script::lua::ObjHandle, ScriptError> {
    give_lua_object(cx, effect)?;
    Ok(duel_of(cx)?.effect_handle(effect))
}

/// `Card:EnableGeminiState()`.
fn enable_gemini_state(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let effect = duel_of(cx)?.card_enable_gemini_state(id);
    give_lua_object(cx, effect)?;
    Ok(Flow::Return)
}

/// `Card:GetActivateEffect()`.
fn get_activate_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    for e in duel_of(cx)?.card_activate_effects(id) {
        let h = effect_object(cx, e)?;
        cx.push_object(&h);
    }
    Ok(Flow::Return)
}

/// `Card:IsSummonable(ignore_count[, effect[, min_tribute[, zone]]])` and `Card:IsMSetable(...)`.
fn summonable_native(cx: &mut Cx<'_>, set: bool) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let ignore = bool::from_lua(cx, 2)?;
    let default_zone: u32 = if set { 0xff } else { 0x1f };
    let peffect = if cx.arg_count() >= 3 && !cx.is_nil(3) {
        Some(crate::ids::EffectId::from_lua(cx, 3)?)
    } else {
        None
    };
    let (min_tribute, zone) = (cx.int_or::<u32>(4, 0), cx.int_or::<u32>(5, default_zone));
    let b = duel_of(cx)?.script_card_is_summonable(id, ignore, set, peffect, min_tribute, zone);
    cx.push_boolean(b);
    Ok(Flow::Return)
}

fn is_summonable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    summonable_native(cx, false)
}

fn is_msetable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    summonable_native(cx, true)
}

/// `Card:CanAttack()`.
fn can_attack(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let b = duel_of(cx)?.card_is_capable_attack(id);
    cx.push_boolean(b);
    Ok(Flow::Return)
}

/// `Card:GetOriginalSetCard()`.
fn get_original_set_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let sets = ordered_setcodes(card_of(cx, id)?.data.setcodes.clone());
    for s in sets {
        cx.push_integer(i64::from(s));
    }
    Ok(Flow::Return)
}

/// `Card:IsOriginalSetCard(...)`.
fn is_original_set_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let sets = card_of(cx, id)?.data.setcodes.clone();
    let mut found = false;
    cx.for_each_table_or_stack(2, |cx| {
        if found {
            return Ok(());
        }
        let want = u16::from_lua(cx, -1)?;
        found = sets
            .iter()
            .any(|&sc| (want & 0xfff) == (sc & 0xfff) && (want & sc) == want);
        Ok(())
    })?;
    cx.push_boolean(found);
    Ok(Flow::Return)
}

/// `Card:IsLevel(...)` / `Card:IsRank(...)`: the current value matches any argument.
fn level_or_rank_is(cx: &mut Cx<'_>, rank: bool) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let v = if rank {
        duel_of(cx)?.script_card_get_rank(id)
    } else {
        duel_of(cx)?.script_card_get_level(id)
    };
    let found = find_value(cx, v)?;
    cx.push_boolean(found);
    Ok(Flow::Return)
}
fn is_level(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    level_or_rank_is(cx, false)
}
fn is_rank(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    level_or_rank_is(cx, true)
}
fn is_link(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let v = duel_of(cx)?.script_card_get_link(id);
    let found = find_value(cx, v)?;
    cx.push_boolean(found);
    Ok(Flow::Return)
}
prop_test!(is_original_code, |k| {
    let d = k.data();
    let dif = i64::from(d.code) - i64::from(d.alias);
    if d.alias != 0 && dif > -10 && dif < 10 {
        d.alias
    } else {
        d.code
    }
});

/// `Card:IsAttack(...)` / `Card:IsDefense(...)`: false for non-monsters (and Link monsters for
/// defense), else the current value matches any argument.
fn stat_is(cx: &mut Cx<'_>, stat: Stat) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let kind = card_of(cx, id)?.data().card_type;
    let monster = kind & c::TYPE_MONSTER as u32 != 0
        || duel_of(cx)?.script_card_get_type(id) & c::TYPE_MONSTER as u32 != 0;
    let link = kind & c::TYPE_LINK as u32 != 0;
    let defense = stat == Stat::Defense;
    let pre_monster = !monster
        && !duel_of(cx)?
            .filter_effect(id, c::EFFECT_PRE_MONSTER as u32)
            .is_empty();
    if (defense && link) || !(monster || pre_monster) {
        cx.push_boolean(false);
        return Ok(Flow::Return);
    }
    let v = duel_of(cx)?.card_get_stat(id, stat) as u32;
    let found = find_value(cx, v)?;
    cx.push_boolean(found);
    Ok(Flow::Return)
}
fn is_attack(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    stat_is(cx, Stat::Attack)
}
fn is_defense(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    stat_is(cx, Stat::Defense)
}

/// `Card:IsType(mask)`; the optional summon-context arguments are `(scard, sumtype, playerid)`.
fn is_type(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let mask = u32::from_lua(cx, 2)?;
    let (scard, sumtype, player) = summon_ctx(cx, 3, true)?;
    let v = duel_of(cx)?.script_card_get_type_ctx(id, scard, sumtype, player);
    cx.push_boolean(v & mask != 0);
    Ok(Flow::Return)
}
/// `Card:IsRace(mask)`; the optional summon-context arguments are `(scard, sumtype, playerid)`.
fn is_race(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let mask = u64::from_lua(cx, 2)?;
    let (scard, sumtype, player) = summon_ctx(cx, 3, true)?;
    let v = duel_of(cx)?.script_card_get_race_ctx(id, scard, sumtype, player);
    cx.push_boolean(v & mask != 0);
    Ok(Flow::Return)
}

/// `Card:IsAttribute(mask)`; the optional summon-context arguments are `(scard, sumtype, playerid)`.
fn is_attribute(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let mask = u32::from_lua(cx, 2)?;
    let (scard, sumtype, player) = summon_ctx(cx, 3, true)?;
    let v = duel_of(cx)?.script_card_get_attribute_ctx(id, scard, sumtype, player);
    cx.push_boolean(v & mask != 0);
    Ok(Flow::Return)
}

/// `IsAttackAbove/Below`, `IsDefenseAbove/Below`: false for non-monsters (and Link monsters for
/// defense). `IsDefenseBelow` tests the monster zone where the others test `EFFECT_PRE_MONSTER`.
macro_rules! bound_test {
    ($name:ident, $stat:expr, $link_excluded:expr, $by_zone:expr, |$cur:ident, $v:ident| $cmp:expr) => {
        fn $name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let id = CardId::from_lua(cx, 1)?;
            cx.check_count(2)?;
            let $v = i32::from_lua(cx, 2)?;
            let (kind, in_zone) = {
                let k = card_of(cx, id)?;
                (
                    k.data().card_type,
                    u64::from(k.location) & c::LOCATION_MZONE != 0,
                )
            };
            let monster = kind & c::TYPE_MONSTER as u32 != 0
                || duel_of(cx)?.script_card_get_type(id) & c::TYPE_MONSTER as u32 != 0;
            let excluded = $link_excluded && kind & c::TYPE_LINK as u32 != 0;
            let pre_monster = !$by_zone
                && duel_of(cx)?
                    .filter_effect(id, c::EFFECT_PRE_MONSTER as u32)
                    .first()
                    .is_some();
            if excluded || !(monster || pre_monster || ($by_zone && in_zone)) {
                cx.push_boolean(false);
                return Ok(Flow::Return);
            }
            let $cur = duel_of(cx)?.card_get_stat(id, $stat);
            cx.push_boolean($cmp);
            Ok(Flow::Return)
        }
    };
}
bound_test!(is_attack_above, Stat::Attack, false, false, |cur, v| cur
    >= v);
bound_test!(is_attack_below, Stat::Attack, false, false, |cur, v| cur
    >= 0
    && cur <= v);
bound_test!(is_defense_above, Stat::Defense, true, false, |cur, v| cur
    >= v);
bound_test!(is_defense_below, Stat::Defense, true, true, |cur, v| cur
    >= 0
    && cur <= v);

test_with!(is_original_type, u32, |k, v| k.data().card_type & v != 0);
test_with!(is_original_race, u64, |k, v| !has_status(
    k,
    c::STATUS_NO_LEVEL
) && k.data().race & v != 0);
test_with!(is_original_attribute, u32, |k, v| !has_status(
    k,
    c::STATUS_NO_LEVEL
) && k.data().attribute
    & v
    != 0);

/// A predicate on the card with no arguments.
macro_rules! test {
    ($name:ident, |$c:ident| $body:expr) => {
        fn $name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let id = CardId::from_lua(cx, 1)?;
            let $c = card_of(cx, id)?;
            let r: bool = $body;
            cx.push_boolean(r);
            Ok(Flow::Return)
        }
    };
}

fn has_status(k: &Card, mask: u64) -> bool {
    u64::from(k.status) & mask != 0
}

test!(is_faceup, |k| u64::from(k.position) & c::POS_FACEUP != 0);
test!(is_facedown, |k| u64::from(k.position) & c::POS_FACEDOWN
    != 0);
test!(is_attack_pos, |k| u64::from(k.position) & c::POS_ATTACK
    != 0);
test!(is_defense_pos, |k| u64::from(k.position) & c::POS_DEFENSE
    != 0);
test!(is_disabled, |k| has_status(k, c::STATUS_DISABLED));
test!(is_forbidden, |k| has_status(k, c::STATUS_FORBIDDEN));
test!(is_on_field, |k| {
    let hidden = c::STATUS_SUMMONING
        | c::STATUS_SUMMON_DISABLED
        | c::STATUS_ACTIVATE_DISABLED
        | c::STATUS_SPSUMMON_STEP;
    u64::from(k.location) & c::LOCATION_ONFIELD != 0 && !has_status(k, hidden)
});
test_with!(is_position, u8, |k, v| u64::from(k.position) & u64::from(v)
    != 0);
test_with!(is_previous_position, u8, |k, v| u64::from(
    k.previous.position
) & u64::from(v)
    != 0);
test_with!(is_controler, u8, |k, v| k.controller.map_or(2, |p| p.id())
    == v);
test_with!(is_previous_controler, u8, |k, v| k
    .previous
    .controller
    .map_or(2, |p| p.id())
    == v);
test_with!(is_reason, u32, |k, v| k.reason & v != 0);
test_with!(is_status, u32, |k, v| k.status & v != 0);
/// `IsLevelBelow/Above`, `IsRankBelow/Above`: a positive current value within the bound.
macro_rules! level_bound {
    ($name:ident, $method:ident, |$cur:ident, $v:ident| $cmp:expr) => {
        fn $name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let id = CardId::from_lua(cx, 1)?;
            cx.check_count(2)?;
            let $v = u32::from_lua(cx, 2)?;
            let $cur = duel_of(cx)?.$method(id);
            cx.push_boolean($cur > 0 && $cmp);
            Ok(Flow::Return)
        }
    };
}
level_bound!(is_level_below, card_get_level, |cur, v| cur <= v);
level_bound!(is_level_above, card_get_level, |cur, v| cur >= v);
level_bound!(is_rank_below, card_get_rank, |cur, v| cur <= v);
level_bound!(is_rank_above, card_get_rank, |cur, v| cur >= v);
level_bound!(is_link_below, card_get_link, |cur, v| cur <= v);
level_bound!(is_link_above, card_get_link, |cur, v| cur >= v);
test_with!(is_location, u16, |k, v| {
    let l = u64::from(k.location);
    if l == c::LOCATION_MZONE {
        k.is_location(v)
            && !has_status(
                k,
                c::STATUS_SUMMONING | c::STATUS_SUMMON_DISABLED | c::STATUS_SPSUMMON_STEP,
            )
    } else if l == c::LOCATION_SZONE {
        k.is_location(v) && !has_status(k, c::STATUS_ACTIVATE_DISABLED)
    } else {
        l & u64::from(v) != 0
    }
});
test_with!(is_previous_location, u16, |k, v| {
    let (l, seq, loc) = (
        u64::from(k.previous.location),
        k.previous.sequence,
        u64::from(v),
    );
    l & (loc & 0xff) != 0
        || (loc & c::LOCATION_EMZONE != 0 && l == c::LOCATION_MZONE && seq >= 5)
        || (loc & c::LOCATION_MMZONE != 0 && l == c::LOCATION_MZONE && seq < 5)
        || (loc & c::LOCATION_STZONE != 0 && l == c::LOCATION_SZONE && seq < 5)
        || (loc & c::LOCATION_FZONE != 0 && l == c::LOCATION_SZONE && seq == 5)
});

/// Upstream: `duel::delete_effect` over `duel::uncopy` after a copy: the effects a copy refused to register are
/// unregistered, so scripts still holding them see a deleted object.
fn delete_uncopied_effects(cx: &mut Cx<'_>) -> Result<(), ScriptError> {
    for mut handle in duel_of(cx)?.take_uncopied_effect_handles() {
        cx.delete_object(&mut handle);
    }
    Ok(())
}

/// `Card:CopyEffect(code, reset[, count = 1])`: the id of the copy (or -1 for a Normal Monster).
fn copy_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let code = u32::from_lua(cx, 2)?;
    let mut reset = u32::from_lua(cx, 3)?;
    let mut count = Option::<u8>::from_lua(cx, 4)?.unwrap_or(1);
    if count == 0 {
        count = 1;
    }
    let phase = c::RESET_PHASE as u32;
    if reset & phase != 0 && reset & (c::RESET_SELF_TURN | c::RESET_OPPO_TURN) as u32 == 0 {
        reset |= (c::RESET_SELF_TURN | c::RESET_OPPO_TURN) as u32;
    }
    let result = duel_of(cx)?.copy_effect(card, code, reset, count);
    delete_uncopied_effects(cx)?;
    let id = result.map_err(|m| ScriptError::new(&m))?;
    cx.push_integer(i64::from(id));
    Ok(Flow::Return)
}

/// `Card:CheckActivateEffect(neglect_con, neglect_cost, copy_info)`: the activation effect (and, for an event
/// effect with `copy_info`, its event information) that is ready now.
fn check_activate_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(4)?;
    let neglect_con = bool::from_lua(cx, 2)?;
    let neglect_cost = bool::from_lua(cx, 3)?;
    let copy_info = bool::from_lua(cx, 4)?;
    let apply = cx.check_action_permission().is_ok();
    let Some((e, ev)) =
        duel_of(cx)?.check_activate_effect(card, neglect_con, neglect_cost, copy_info, apply)
    else {
        return Ok(Flow::Return);
    };
    let h = effect_object(cx, e)?;
    cx.push_object(&h);
    if !copy_info || u64::from(ev.event_code) == c::EVENT_FREE_CHAIN {
        return Ok(Flow::Return);
    }
    match ev.event_cards {
        Some(g) => {
            let h = duel_of(cx)?.group_handle(g);
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    cx.push_integer(i64::from(ev.event_player));
    cx.push_integer(i64::from(ev.event_value));
    match ev.reason_effect {
        Some(r) => {
            let h = effect_object(cx, r)?;
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    cx.push_integer(i64::from(ev.reason));
    cx.push_integer(i64::from(ev.reason_player));
    Ok(Flow::Return)
}

/// `Card:ReplaceEffect(code, reset[, count = 0])`: like `CopyEffect`, but first removes the card's own effects.
fn replace_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let code = u32::from_lua(cx, 2)?;
    let mut reset = u32::from_lua(cx, 3)?;
    let mut count = Option::<u8>::from_lua(cx, 4)?.unwrap_or(0);
    if count == 0 {
        count = 1;
    }
    let phase = c::RESET_PHASE as u32;
    if reset & phase != 0 && reset & (c::RESET_SELF_TURN | c::RESET_OPPO_TURN) as u32 == 0 {
        reset |= (c::RESET_SELF_TURN | c::RESET_OPPO_TURN) as u32;
    }
    let result = duel_of(cx)?.replace_effect(card, code, reset, count, false);
    delete_uncopied_effects(cx)?;
    let id = result.map_err(|m| ScriptError::new(&m))?;
    cx.push_integer(i64::from(id));
    Ok(Flow::Return)
}

/// `Card:Recreate(code[, alias[, setcodes[, type[, level[, attribute[, race[, atk[, def[, lscale[, rscale[, link_marker[, replace_effects]]]]]]]]]]]])`.
fn recreate(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let code = u32::from_lua(cx, 2)?;
    if !duel_of(cx)?.recreate_card_data(card, code) {
        return Ok(Flow::Return);
    }
    let mut patch = crate::script::lua::CardDataPatch {
        alias: Option::<u32>::from_lua(cx, 3)?,
        ..Default::default()
    };
    if cx.arg_count() > 3 && !cx.is_nil(4) {
        cx.for_each_table_or_stack(4, |cx| {
            patch.setcodes.push(u16::from_lua(cx, -1)?);
            Ok(())
        })?;
    }
    patch.card_type = Option::<u32>::from_lua(cx, 5)?;
    patch.level = Option::<u32>::from_lua(cx, 6)?;
    patch.attribute = Option::<u32>::from_lua(cx, 7)?;
    patch.race = Option::<u64>::from_lua(cx, 8)?;
    patch.attack = Option::<i32>::from_lua(cx, 9)?;
    patch.defense = Option::<i32>::from_lua(cx, 10)?;
    patch.left_scale = Option::<u32>::from_lua(cx, 11)?;
    patch.right_scale = Option::<u32>::from_lua(cx, 12)?;
    patch.link_marker = Option::<u32>::from_lua(cx, 13)?;
    let replace = Option::<bool>::from_lua(cx, 14)?.unwrap_or(false);
    duel_of(cx)?.overwrite_card_data(card, patch);
    if replace {
        let result = duel_of(cx)?.replace_effect(card, code, 0, 0, true);
        delete_uncopied_effects(cx)?;
        result.map_err(|m| ScriptError::new(&m))?;
    }
    Ok(Flow::Return)
}

/// `Card:RegisterEffect(effect, forced = false)`: returns the effect's id, or -1 when the effect
/// is already registered. `forced` only matters while another effect is being resolved, which
/// cannot happen yet.
fn register_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let effect = EffectId::from_lua(cx, 2)?;
    let forced = Option::<bool>::from_lua(cx, 3)?.unwrap_or(false);
    {
        // an effect owned by the temp card is dropped; unless `forced`, a card that the reason effect does not affect
        // (immune to it) does not get the effect either: it is freed with the reset effects
        let duel = duel_of(cx)?;
        if duel.temp_card().is_some() && duel.effect_owner_card(effect) == duel.temp_card() {
            return Ok(Flow::Return);
        }
        if !forced {
            if let Some(re) = duel.reason_effect_value() {
                if duel.card_immune_to_effect(card, re) == Some(true) {
                    duel.push_reseted_effect(effect);
                    return Ok(Flow::Return);
                }
            }
        }
    }
    let duel = cx
        .context::<DuelHandle>()
        .map(DuelHandle::duel)
        .ok_or_else(|| ScriptError::new("no duel"))?;
    let id = match duel.effect_mut(effect) {
        None => return Err(ScriptError::new("Attempting to access deleted object.")),
        Some(e) if e.handler.is_some() => -1,
        Some(_) => i64::from(
            duel.register_effect(card, effect)
                .map_err(ScriptError::new)?,
        ),
    };
    cx.push_integer(id);
    Ok(Flow::Return)
}

/// The effect code a flag effect is stored under.
fn flag_code(cx: &Cx<'_>) -> Result<u32, ScriptError> {
    Ok((u32::from_lua(cx, 2)? & 0xfff_ffff) | 0x1000_0000)
}

/// `Card:RegisterFlagEffect(code, reset, flag, count[, label[, description]])`.
fn register_flag_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(5)?;
    let code = flag_code(cx)?;
    let mut reset = u32::from_lua(cx, 3)?;
    let flag = u32::from_lua(cx, 4)?;
    let mut count = u16::from_lua(cx, 5)?;
    let label = Option::<i64>::from_lua(cx, 6)?.unwrap_or(0);
    let description = Option::<u64>::from_lua(cx, 7)?.unwrap_or(0);
    if count == 0 {
        count = 1;
    }
    let (rp, sot) = (
        u32::try_from(crate::types::constants::RESET_PHASE).unwrap(),
        u32::try_from(
            crate::types::constants::RESET_SELF_TURN | crate::types::constants::RESET_OPPO_TURN,
        )
        .unwrap(),
    );
    if reset & rp != 0 && reset & sot == 0 {
        reset |= sot;
    }
    let id = duel_of(cx)?.new_effect(card);
    let handle = cx.register_object(crate::script::lua::ObjKind::Effect, id.0, false);
    let duel = duel_of(cx)?;
    let e = duel
        .effect_mut(id)
        .ok_or_else(|| ScriptError::new("Attempting to access deleted object."))?;
    e.lua = handle.clone();
    e.kind = u16::try_from(crate::types::constants::EFFECT_TYPE_SINGLE).unwrap();
    e.code = code;
    e.reset_flag = reset;
    e.flag[0] = flag | 0x0000_0400; // EFFECT_FLAG_CANNOT_DISABLE
    e.reset_count = count;
    e.label = vec![label];
    e.description = description;
    duel.register_effect(card, id).map_err(ScriptError::new)?;
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// `Card:EnableUnsummonable()`, `Card:EnableReviveLimit()`: not while the card is copying effects.
fn enable_marker_effects(cx: &mut Cx<'_>, codes: &[u64]) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    if duel_of(cx)?
        .card(card)
        .is_some_and(|k| u64::from(k.status) & crate::types::constants::STATUS_COPYING_EFFECT != 0)
    {
        return Ok(Flow::Return);
    }
    for &code in codes {
        let effect = duel_of(cx)?.add_marker_effect(card, code);
        give_lua_object(cx, effect)?;
    }
    Ok(Flow::Return)
}

fn enable_unsummonable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    enable_marker_effects(cx, &[crate::types::constants::EFFECT_UNSUMMONABLE_CARD])
}

fn enable_revive_limit(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    enable_marker_effects(
        cx,
        &[
            crate::types::constants::EFFECT_UNSUMMONABLE_CARD,
            crate::types::constants::EFFECT_REVIVE_LIMIT,
        ],
    )
}

/// `Card:IsSummonableCard()`.
fn is_summonable_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let r = duel_of(cx)?.script_is_summonable_card(card);
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// `Card:IsAbleToChangeControler()`.
fn is_able_to_change_controler(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let r = duel_of(cx)?.is_capable_change_control(card);
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// `Card:IsControlerCanBeChanged([ignore_mzone[, zone]])`.
fn is_controler_can_be_changed(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let ignore = Option::<bool>::from_lua(cx, 2)?.unwrap_or(false);
    let zone = Option::<u32>::from_lua(cx, 3)?.unwrap_or(0xff);
    let r = duel_of(cx)?.is_control_can_be_changed(card, ignore, zone);
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// `Card:CompleteProcedure()`.
fn complete_procedure(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    duel_of(cx)?.set_card_status(
        card,
        u32::try_from(crate::types::constants::STATUS_PROC_COMPLETE).expect("fits"),
        true,
    );
    Ok(Flow::Return)
}

/// `Card:GetFlagEffect(code)`.
fn get_flag_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let code = flag_code(cx)?;
    let n = duel_of(cx)?.single_effects_with_code(card, code).len();
    cx.push_integer(i64::try_from(n).unwrap_or(i64::MAX));
    Ok(Flow::Return)
}

/// `Card:ResetFlagEffect(code)`.
fn reset_flag_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let code = flag_code(cx)?;
    duel_of(cx)?.reset_card(
        card,
        code,
        u32::try_from(crate::types::constants::RESET_CODE).unwrap(),
    );
    Ok(Flow::Return)
}

/// `Card:SetFlagEffectLabel(code, label)`: sets the first effect with that code.
fn set_flag_effect_label(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let code = flag_code(cx)?;
    let label = u32::from_lua(cx, 3)?;
    let duel = duel_of(cx)?;
    let first = duel.single_effects_with_code(card, code).first().copied();
    let found = first
        .and_then(|e| duel.effect_mut(e))
        .map(|e| e.label = vec![i64::from(label)])
        .is_some();
    cx.push_boolean(found);
    Ok(Flow::Return)
}

/// `Card:GetFlagEffectLabel(code)`: one label per effect with that code, or nil.
fn get_flag_effect_label(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let code = flag_code(cx)?;
    let duel = duel_of(cx)?;
    let effects = duel.single_effects_with_code(card, code);
    if effects.is_empty() {
        cx.push_nil();
        return Ok(Flow::Return);
    }
    let labels: Vec<i64> = effects
        .into_iter()
        .map(|e| {
            duel.effect_mut(e)
                .and_then(|d| d.label.first().copied())
                .unwrap_or(0)
        })
        .collect();
    for &l in &labels {
        cx.push_integer(l);
    }
    Ok(Flow::Return)
}

/// `Card:ResetEffect(code, type)`.
fn reset_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let (code, kind) = (u32::from_lua(cx, 2)?, u32::from_lua(cx, 3)?);
    duel_of(cx)?.reset_card(card, code, kind);
    Ok(Flow::Return)
}

/// `Card:ResetNegateEffect(code, ...)` (codes as arguments or one table): `reset(code, RESET_CARD)` for each.
fn reset_negate_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let kind = u32::try_from(crate::types::constants::RESET_CARD).expect("fits");
    cx.for_each_table_or_stack(2, |cx| {
        let code = u32::from_lua(cx, -1)?;
        duel_of(cx)?.reset_card(card, code, kind);
        Ok(())
    })?;
    Ok(Flow::Return)
}

/// `Card:IsHasEffect(code, check_player = PLAYER_NONE)`: every effect of that code that applies
/// to the card, or nil. The per-player count-limit filter is not ported, so a `check_player`
/// other than `PLAYER_NONE` is refused.
fn is_has_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let code = u32::from_lua(cx, 2)?;
    let check_player = Option::<u8>::from_lua(cx, 3)?.unwrap_or(2);
    let duel = cx
        .context::<DuelHandle>()
        .map(DuelHandle::duel)
        .ok_or_else(|| ScriptError::new("no duel"))?;
    let mut effects = duel.filter_effect(card, code);
    if check_player != 2 {
        effects.retain(|&e| duel.effect_check_count(e, check_player));
    }
    let mut handles = Vec::new();
    for e in effects {
        handles.push(effect_object(cx, e)?);
    }
    if handles.is_empty() {
        cx.push_nil();
    }
    for h in &handles {
        cx.push_object(h);
    }
    Ok(Flow::Return)
}

/// `Card:IsImmuneToEffect(effect)`.
fn is_immune_to_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let e = crate::ids::EffectId::from_lua(cx, 2)?;
    match duel_of(cx)?.card_immune_to_effect(card, e) {
        Some(b) => cx.push_boolean(b),
        None => {
            return Err(ScriptError::new(
                "EFFECT_IMMUNE_EFFECT effects are not ported yet",
            ))
        }
    }
    Ok(Flow::Return)
}

/// `Card:IsCanBeDisabledByEffect(effect, is_monster_effect)`.
fn is_can_be_disabled_by_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let e = crate::ids::EffectId::from_lua(cx, 2)?;
    let monster = Option::<bool>::from_lua(cx, 3)?.unwrap_or(true);
    match duel_of(cx)?.card_can_be_disabled_by_effect(card, e, monster) {
        Some(b) => cx.push_boolean(b),
        None => {
            return Err(ScriptError::new(
                "EFFECT_IMMUNE_EFFECT effects are not ported yet",
            ))
        }
    }
    Ok(Flow::Return)
}

/// `Card:IsCanBeBattleTarget(attacker)`.
fn is_can_be_battle_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let attacker = CardId::from_lua(cx, 2)?;
    let b = duel_of(cx)?.card_can_be_battle_target(card, attacker);
    cx.push_boolean(b);
    Ok(Flow::Return)
}

/// `Card:GetLeaveFieldDest()`.
fn get_leave_field_dest(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    match duel_of(cx)?.card_leave_field_dest(card) {
        Some(v) => cx.push_integer(i64::from(v)),
        None => {
            return Err(ScriptError::new(
                "EFFECT_LEAVE_FIELD_REDIRECT effects are not ported yet",
            ))
        }
    }
    Ok(Flow::Return)
}

/// Shared body of the `Card:IsCanBe*Material` natives: `kind` selects the check (0 = by summon type).
fn can_be_material(cx: &mut Cx<'_>, kind: u8) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let default_player = duel_of(cx)?.reason_player();
    let (scard, summon_type, player, reason);
    let xyz_reason = u32::try_from(
        crate::types::constants::REASON_XYZ | crate::types::constants::REASON_MATERIAL,
    )
    .expect("fits");
    match kind {
        0 => {
            cx.check_count(2)?;
            summon_type = u64::from_lua(cx, 2)?;
            scard = if cx.arg_count() >= 3 {
                Some(CardId::from_lua(cx, 3)?)
            } else {
                None
            };
            player = Option::<u8>::from_lua(cx, 4)?.unwrap_or(default_player);
            reason = 0;
        }
        1 => {
            scard = if cx.arg_count() >= 2 && !cx.is_nil(2) {
                Some(CardId::from_lua(cx, 2)?)
            } else {
                None
            };
            summon_type = Option::<u64>::from_lua(cx, 3)?.unwrap_or(0x4300_0000);
            player = Option::<u8>::from_lua(cx, 4)?.unwrap_or(default_player);
            reason = 0;
        }
        2 => {
            scard = if cx.arg_count() >= 2 {
                Some(CardId::from_lua(cx, 2)?)
            } else {
                None
            };
            // the tuner argument is unused upstream
            player = Option::<u8>::from_lua(cx, 4)?.unwrap_or(default_player);
            summon_type = 0;
            reason = 0;
        }
        4 => {
            scard = if !cx.is_nil(2) {
                Some(CardId::from_lua(cx, 2)?)
            } else {
                None
            };
            player = Option::<u8>::from_lua(cx, 3)?.unwrap_or(default_player);
            reason = Option::<u32>::from_lua(cx, 4)?.unwrap_or(xyz_reason);
            summon_type = 0;
        }
        5 => {
            scard = if cx.arg_count() >= 2 {
                Some(CardId::from_lua(cx, 2)?)
            } else {
                None
            };
            player = Option::<u8>::from_lua(cx, 3)?.unwrap_or(default_player);
            summon_type = 0;
            reason = 0;
        }
        _ => {
            scard = if cx.arg_count() >= 2 && !cx.is_nil(2) {
                Some(CardId::from_lua(cx, 2)?)
            } else {
                None
            };
            player = Option::<u8>::from_lua(cx, 3)?.unwrap_or(default_player);
            summon_type = 0;
            reason = 0;
        }
    }
    match duel_of(cx)?.card_can_be_material(card, kind, scard, player, summon_type, reason) {
        Some(b) => cx.push_boolean(b),
        None => {
            return Err(ScriptError::new(
                "material restriction effects are not ported yet",
            ))
        }
    }
    Ok(Flow::Return)
}

fn is_can_be_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    can_be_material(cx, 0)
}
fn is_can_be_fusion_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    can_be_material(cx, 1)
}
fn is_can_be_synchro_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    can_be_material(cx, 2)
}
fn is_can_be_ritual_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    can_be_material(cx, 3)
}
fn is_can_be_xyz_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    can_be_material(cx, 4)
}
fn is_can_be_link_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    can_be_material(cx, 5)
}

/// `Card:CanChainAttack([ac = 2[, monsters_only = false]])`.
fn can_chain_attack(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let ac = Option::<u8>::from_lua(cx, 2)?.unwrap_or(2);
    let monsters_only = Option::<bool>::from_lua(cx, 3)?.unwrap_or(false);
    let b = duel_of(cx)?.script_card_can_chain_attack(card, ac, monsters_only);
    cx.push_boolean(b);
    Ok(Flow::Return)
}

/// `Card:IsSSetable([ignore_field[, player]])`.
fn is_ssetable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let ignore = cx.arg_count() >= 2 && !cx.is_nil(2) && bool::from_lua(cx, 2)?;
    let default_player = duel_of(cx)?.reason_player();
    let player: u8 = cx.int_or(3, default_player);
    match duel_of(cx)?.card_setable_szone(card, player, ignore) {
        Some(b) => cx.push_boolean(b),
        None => {
            return Err(ScriptError::new(
                "set restriction and cost effects are not ported yet",
            ))
        }
    }
    Ok(Flow::Return)
}

/// `Card:GetCounter(type)`.
fn get_counter(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let kind = u16::from_lua(cx, 2)?;
    if kind == 0 {
        return Err(ScriptError::new(
            "Counter type cannot be 0, use Card.GetAllCounters instead",
        ));
    }
    let n = duel_of(cx)?.card_counter(card, kind);
    cx.push_integer(i64::from(n));
    Ok(Flow::Return)
}

/// `Card:GetAllCounters()`: a table of type -> count.
fn get_all_counters(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let all = duel_of(cx)?.card_all_counters(card);
    cx.push_integer_map(
        &all.iter()
            .map(|&(k, n)| (i64::from(k), i64::from(n)))
            .collect::<Vec<_>>(),
    );
    Ok(Flow::Return)
}

/// `Card:HasCounters()`.
fn has_counters(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let any = !duel_of(cx)?.card_all_counters(card).is_empty();
    cx.push_boolean(any);
    Ok(Flow::Return)
}

/// `Card:EnableCounterPermit(type[, range[, condition]])`.
fn enable_counter_permit(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let kind = u16::from_lua(cx, 2)?;
    let range: u16 = if cx.arg_count() > 2 {
        u16::from_lua(cx, 3)?
    } else if duel_of(cx)?.card_data_type(card) & crate::types::constants::TYPE_MONSTER as u32 != 0
    {
        crate::types::constants::LOCATION_MZONE as u16
    } else {
        (crate::types::constants::LOCATION_SZONE | crate::types::constants::LOCATION_FZONE) as u16
    };
    let target = if cx.arg_count() > 3 && cx.is_function(4) {
        cx.function_ref(4).unwrap_or(0)
    } else {
        0
    };
    let effect = duel_of(cx)?.add_counter_effect(
        card,
        crate::types::constants::EFFECT_COUNTER_PERMIT | u64::from(kind),
        i32::from(range),
        target,
    );
    give_lua_object(cx, effect)?;
    Ok(Flow::Return)
}

/// `Card:SetCounterLimit(type, limit)`.
fn set_counter_limit(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let kind = u16::from_lua(cx, 2)?;
    let limit = u32::from_lua(cx, 3)?;
    let effect = duel_of(cx)?.add_counter_effect(
        card,
        crate::types::constants::EFFECT_COUNTER_LIMIT | u64::from(kind),
        limit as i32,
        0,
    );
    give_lua_object(cx, effect)?;
    Ok(Flow::Return)
}

/// `Card:IsCanAddCounter(type[, count[, singly[, location]]])`.
fn is_can_add_counter(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let kind = u16::from_lua(cx, 2)?;
    let count: u16 = cx.int_or(3, 0);
    let singly = cx.arg_count() >= 4 && !cx.is_nil(4) && bool::from_lua(cx, 4)?;
    let loc: u16 = cx.int_or(5, 0);
    let rp = duel_of(cx)?.reason_player();
    match duel_of(cx)?.card_can_add_counter(card, rp, kind, count, singly, u32::from(loc)) {
        Some(b) => cx.push_boolean(b),
        None => {
            return Err(ScriptError::new(
                "EFFECT_CANNOT_PLACE_COUNTER effects are not ported yet",
            ))
        }
    }
    Ok(Flow::Return)
}

/// `Card:AddCounter(type, count[, singly])`.
fn add_counter(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let (kind, count) = (u16::from_lua(cx, 2)?, u16::from_lua(cx, 3)?);
    let singly = cx.arg_count() >= 4 && !cx.is_nil(4) && bool::from_lua(cx, 4)?;
    let rp = duel_of(cx)?.reason_player();
    // upstream: `self->is_affect_by_effect(core.reason_effect)` gates the whole call
    if let Some(re) = duel_of(cx)?.reason_effect_value() {
        if duel_of(cx)?.card_immune_to_effect(card, re) == Some(true) {
            cx.push_boolean(false);
            return Ok(Flow::Return);
        }
    }
    match duel_of(cx)?.card_add_counter(card, rp, kind, count, singly) {
        Some(b) => cx.push_boolean(b),
        None => {
            return Err(ScriptError::new(
                "EFFECT_CANNOT_PLACE_COUNTER effects are not ported yet",
            ))
        }
    }
    Ok(Flow::Return)
}

/// `Card:RemoveCounter(player, type, count, reason)`.
fn remove_counter(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_action_permission()?;
    cx.check_count(5)?;
    let kind = u16::from_lua(cx, 3)?;
    if kind == 0 {
        return Err(ScriptError::new(
            "Counter type cannot be 0, use Card.RemoveAllCounters instead",
        ));
    }
    let rplayer = u8::from_lua(cx, 2)?;
    let count = u16::from_lua(cx, 4)?;
    let reason = u32::from_lua(cx, 5)?;
    duel_of(cx)?.start_remove_counter(card, rplayer, kind, count, reason);
    Ok(Flow::YieldThen(remove_counter_done))
}

fn remove_counter_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let r = duel_of(cx)?.script_returns_i32();
    cx.push_boolean(r != 0);
    Ok(Flow::Return)
}

/// `Card:RemoveAllCounters()`.
fn remove_all_counters(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_action_permission()?;
    let total = duel_of(cx)?.card_remove_all_counters(card);
    cx.push_integer(i64::from(total));
    Ok(Flow::Return)
}

/// `Card:IsCanRemoveCounter(player, type, count, reason)`.
fn is_can_remove_counter(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(5)?;
    let player = u8::from_lua(cx, 2)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let (kind, count) = (u16::from_lua(cx, 3)?, u16::from_lua(cx, 4)?);
    let reason = u32::from_lua(cx, 5)?;
    let can = duel_of(cx)?.card_can_remove_counter(player, card, kind, count, reason);
    cx.push_boolean(can);
    Ok(Flow::Return)
}

/// `Card:GetUnionCount()`.
fn get_union_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (u, o) = duel_of(cx)?.card_union_counts(id);
    cx.push_integer(i64::from(u));
    cx.push_integer(i64::from(o));
    Ok(Flow::Return)
}

fn push_opt_card(cx: &mut Cx<'_>, card: Option<CardId>) -> Result<(), ScriptError> {
    match card {
        Some(t) => {
            let h = duel_of(cx)?.card_handle(t);
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    Ok(())
}

fn get_equip_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (t, _, _) = duel_of(cx)?.card_equip_info(id);
    push_opt_card(cx, t)?;
    Ok(Flow::Return)
}

fn get_previous_equip_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (_, p, _) = duel_of(cx)?.card_equip_info(id);
    push_opt_card(cx, p)?;
    Ok(Flow::Return)
}

fn get_equip_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (_, _, cards) = duel_of(cx)?.card_equip_info(id);
    push_cards_group(cx, cards)?;
    Ok(Flow::Return)
}

fn get_equip_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (_, _, cards) = duel_of(cx)?.card_equip_info(id);
    cx.push_integer(cards.len() as i64);
    Ok(Flow::Return)
}

fn get_card_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let cards = duel_of(cx)?.card_target_cards(id);
    push_cards_group(cx, cards)?;
    Ok(Flow::Return)
}

fn get_first_card_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    match duel_of(cx)?.card_target_cards(id).first().copied() {
        Some(t) => {
            let h = duel_of(cx)?.card_handle(t);
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    Ok(Flow::Return)
}

fn get_card_target_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let n = duel_of(cx)?.card_target_cards(id).len();
    cx.push_integer(n as i64);
    Ok(Flow::Return)
}

fn get_owner_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let cards = duel_of(cx)?.card_target_owners(id);
    push_cards_group(cx, cards)?;
    Ok(Flow::Return)
}

fn get_owner_target_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let n = duel_of(cx)?.card_target_owners(id).len();
    cx.push_integer(n as i64);
    Ok(Flow::Return)
}

/// `Card:IsHasCardTarget(card)`.
fn is_has_card_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let other = CardId::from_lua(cx, 2)?;
    let has = duel_of(cx)?.card_target_cards(id).contains(&other);
    cx.push_boolean(has);
    Ok(Flow::Return)
}

/// `Card:SetCardTarget(card)`.
fn set_card_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let other = CardId::from_lua(cx, 2)?;
    duel_of(cx)?.card_set_card_target(id, other);
    Ok(Flow::Return)
}

/// `Card:CancelCardTarget(card)`.
fn cancel_card_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let other = CardId::from_lua(cx, 2)?;
    duel_of(cx)?.card_cancel_target(id, other);
    Ok(Flow::Return)
}

/// `Card:SetReason(reason[, add])`.
fn set_reason(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let reason = u32::from_lua(cx, 2)?;
    let add = cx.arg_count() >= 3 && !cx.is_nil(3) && bool::from_lua(cx, 3)?;
    duel_of(cx)?.card_set_reason(id, reason, add);
    Ok(Flow::Return)
}

/// `Card:SetReasonCard(card)`.
fn set_reason_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let rc = CardId::from_lua(cx, 2)?;
    duel_of(cx)?.card_set_reason_card(id, rc);
    Ok(Flow::Return)
}

/// `Card:SetReasonEffect(effect)`.
fn set_reason_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let e = crate::ids::EffectId::from_lua(cx, 2)?;
    duel_of(cx)?.card_set_reason_effect(id, e);
    Ok(Flow::Return)
}

/// `Card:SetReasonPlayer(player)`: any value up to `PLAYER_ALL`, others are ignored.
fn set_reason_player(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let p = u8::from_lua(cx, 2)?;
    if p <= 3 {
        duel_of(cx)?.card_set_reason_player(id, p);
    }
    Ok(Flow::Return)
}

/// `Card:IsSummonType(...)`.
fn is_summon_type(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let info = duel_of(cx)?.card_summon_info(id).0;
    let mut found = false;
    cx.for_each_table_or_stack(2, |cx| {
        if !found && !cx.is_nil(-1) {
            let t = u32::from_lua(cx, -1)?;
            found = info & t == t;
        }
        Ok(())
    })?;
    cx.push_boolean(found);
    Ok(Flow::Return)
}

/// `Card:IsExactType(mask)`; the optional summon-context arguments are `(scard, sumtype, playerid)`.
fn is_exact_type(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let mask = u32::from_lua(cx, 2)?;
    let (scard, sumtype, player) = summon_ctx(cx, 3, true)?;
    let v = duel_of(cx)?.script_card_get_type_ctx(id, scard, sumtype, player);
    cx.push_boolean(v & mask == mask);
    Ok(Flow::Return)
}

fn push_cards_group(cx: &mut Cx<'_>, cards: Vec<CardId>) -> Result<(), ScriptError> {
    let g = duel_of(cx)?.new_group(cards);
    let h = cx.register_object(crate::script::lua::ObjKind::Group, g.0, true);
    duel_of(cx)?.set_group_handle(g, h.clone());
    cx.push_object(&h);
    Ok(())
}

fn controller_of(cx: &mut Cx<'_>, id: CardId) -> Result<u8, ScriptError> {
    Ok(card_of(cx, id)?.controller.map_or(2, |p| p.id()))
}

/// The optional `(left, right)` pair at argument positions `at`, `at + 1` (`lua_get<uint8_t, 0>`).
fn optional_u8(cx: &mut Cx<'_>, idx: i32) -> Result<u8, ScriptError> {
    if cx.arg_count() >= idx && !cx.is_nil(idx) {
        u8::from_lua(cx, idx)
    } else {
        Ok(0)
    }
}

/// `Card:GetColumnGroup([left, right])`.
fn get_column_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (l, r) = (optional_u8(cx, 2)?, optional_u8(cx, 3)?);
    let cards = duel_of(cx)?.script_card_column_cards(id, l, r);
    push_cards_group(cx, cards)?;
    Ok(Flow::Return)
}

/// `Card:GetColumnGroupCount([left, right])`.
fn get_column_group_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (l, r) = (optional_u8(cx, 2)?, optional_u8(cx, 3)?);
    let n = duel_of(cx)?.script_card_column_cards(id, l, r).len();
    cx.push_integer(n as i64);
    Ok(Flow::Return)
}

/// Mirrors a zone mask when it is read from the other player's side.
fn zone_for_player(cx: &mut Cx<'_>, id: CardId, zone: u32, cp: u8) -> Result<u32, ScriptError> {
    let ctrl = controller_of(cx, id)?;
    Ok(
        if u16::from(cp) == 1 - u16::from(ctrl).min(1) && ctrl <= 1 {
            crate::card_link::swap_halves(zone)
        } else {
            zone
        },
    )
}

/// `Card:GetColumnZone(location[, left, right, player])`.
fn get_column_zone(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let loc = u16::from_lua(cx, 2)?;
    let (l, r) = (optional_u8(cx, 3)?, optional_u8(cx, 4)?);
    let ctrl = controller_of(cx, id)?;
    let cp = if cx.arg_count() >= 5 && !cx.is_nil(5) {
        u8::from_lua(cx, 5)?
    } else {
        ctrl
    };
    let zone = duel_of(cx)?.script_card_column_zone(id, loc, l, r);
    let zone = zone_for_player(cx, id, zone, cp)?;
    cx.push_integer(i64::from(zone));
    Ok(Flow::Return)
}

/// `Card:IsAllColumn()`.
fn is_all_column(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let b = duel_of(cx)?.script_card_is_all_column(id);
    cx.push_boolean(b);
    Ok(Flow::Return)
}

/// `Card:IsLinkMarker(dir)`.
/// Upstream: `card::is_link_marker`.
fn is_link_marker(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let dir = u32::from_lua(cx, 2)?;
    let b = duel_of(cx)?.script_card_get_link_marker(id) & dir != 0;
    cx.push_boolean(b);
    Ok(Flow::Return)
}

/// `Card:GetLinkedGroup()`.
fn get_linked_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let cards = duel_of(cx)?.script_card_linked_cards(id);
    push_cards_group(cx, cards)?;
    Ok(Flow::Return)
}

/// `Card:GetLinkedGroupCount()`.
fn get_linked_group_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let n = duel_of(cx)?.script_card_linked_cards(id).len();
    cx.push_integer(n as i64);
    Ok(Flow::Return)
}

fn linked_zone_native(cx: &mut Cx<'_>, free: bool) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let ctrl = controller_of(cx, id)?;
    let cp = if cx.arg_count() >= 2 && !cx.is_nil(2) {
        u8::from_lua(cx, 2)?
    } else {
        ctrl
    };
    let zone = duel_of(cx)?.script_card_linked_zone(id, free);
    let zone = zone_for_player(cx, id, zone, cp)?;
    cx.push_integer(i64::from(zone));
    Ok(Flow::Return)
}

/// `Card:GetLinkedZone([player])`.
fn get_linked_zone(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    linked_zone_native(cx, false)
}

/// `Card:GetFreeLinkedZone()`.
fn get_free_linked_zone(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    linked_zone_native(cx, true)
}

/// `Card:GetMutualLinkedGroup()`.
fn get_mutual_linked_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let cards = duel_of(cx)?.script_card_mutual_linked_cards(id);
    push_cards_group(cx, cards)?;
    Ok(Flow::Return)
}

/// `Card:GetMutualLinkedGroupCount()`.
fn get_mutual_linked_group_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let n = duel_of(cx)?.script_card_mutual_linked_cards(id).len();
    cx.push_integer(n as i64);
    Ok(Flow::Return)
}

/// `Card:GetMutualLinkedZone([player])`.
fn get_mutual_linked_zone(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let ctrl = controller_of(cx, id)?;
    let cp = if cx.arg_count() >= 2 && !cx.is_nil(2) {
        u8::from_lua(cx, 2)?
    } else {
        ctrl
    };
    let zone = duel_of(cx)?.script_card_mutual_linked_zone(id);
    let zone = zone_for_player(cx, id, zone, cp)?;
    cx.push_integer(i64::from(zone));
    Ok(Flow::Return)
}

/// `Card:IsLinked()`.
fn is_linked(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let b = duel_of(cx)?.script_card_is_link_state(id);
    cx.push_boolean(b);
    Ok(Flow::Return)
}

/// `Card:IsExtraLinked()`.
fn is_extra_linked(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let b = duel_of(cx)?.script_card_is_extra_link_state(id);
    cx.push_boolean(b);
    Ok(Flow::Return)
}

/// `Card:IsNotTuner(card, player)`.
fn is_not_tuner(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let scard = CardId::from_lua(cx, 2)?;
    let player = u8::from_lua(cx, 3)?;
    let b = duel_of(cx)?.card_is_not_tuner(id, Some(scard), player);
    cx.push_boolean(b);
    Ok(Flow::Return)
}

/// `Card:GetSynchroLevel(scard)` and `Card:GetRitualLevel(scard)`; the summoned card must be a card.
fn level_for_summon(cx: &mut Cx<'_>, ritual: bool) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let scard = Some(CardId::from_lua(cx, 2)?);
    let v = if ritual {
        duel_of(cx)?.script_card_ritual_level(id, scard)
    } else {
        duel_of(cx)?.script_card_synchro_level(id, scard)
    };
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}

fn get_synchro_level(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    level_for_summon(cx, false)
}

fn get_ritual_level(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    level_for_summon(cx, true)
}

/// `Card:IsXyzLevel(xyzcard, level)`.
fn is_xyz_level(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let xyz = Some(CardId::from_lua(cx, 2)?);
    let lv = u32::from_lua(cx, 3)?;
    let b = duel_of(cx)?.script_card_check_xyz_level(id, xyz, lv);
    cx.push_boolean(b);
    Ok(Flow::Return)
}

/// `infos.card_id` starts at 1 and the temporary card (created with the duel) takes the first id.
const CARD_ID_OFFSET: i64 = 2;

/// `Card:GetCardID()`: the card's creation order. Upstream: `cardid`, from `infos.card_id++` starting at 1.
fn get_card_id(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.push_integer(i64::from(id.0) + CARD_ID_OFFSET);
    Ok(Flow::Return)
}

/// `Card:SetTurnCounter(count)`.
fn set_turn_counter(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let count = u16::from_lua(cx, 2)?;
    duel_of(cx)?.card_set_turn_counter(id, count);
    Ok(Flow::Return)
}

/// `Card:GetOriginalCodeRule()`: the original code in the duel and, with an `EFFECT_ADD_CODE` effect, its value.
fn get_original_code_rule(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (code, other) = duel_of(cx)?.card_original_code_rule(id);
    cx.push_integer(i64::from(code));
    if let Some(other) = other {
        cx.push_integer(i64::from(other));
        return Ok(Flow::Return);
    }
    Ok(Flow::Return)
}

/// `Card:IsOriginalCodeRule(...)`.
fn is_original_code_rule(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let (code1, other) = duel_of(cx)?.card_original_code_rule(id);
    let code2 = other.unwrap_or(0);
    let mut found = false;
    cx.for_each_table_or_stack(2, |cx| {
        if found || cx.is_nil(-1) {
            return Ok(());
        }
        let t = u32::from_lua(cx, -1)?;
        found = code1 == t || (code2 != 0 && code2 == t);
        Ok(())
    })?;
    cx.push_boolean(found);
    Ok(Flow::Return)
}

/// `Card:GetReasonEffect()`.
fn get_reason_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let e = card_of(cx, id)?.reason_effect;
    match e {
        Some(e) => {
            let h = effect_object(cx, e)?;
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    Ok(Flow::Return)
}

fn attack_info(cx: &mut Cx<'_>) -> Result<crate::script::lua::AttackInfo, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    Ok(duel_of(cx)?.card_attack_info(id))
}

/// `Card:GetAttackedGroup()`.
fn get_attacked_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let i = attack_info(cx)?;
    push_cards_group(cx, i.attacked)?;
    Ok(Flow::Return)
}

/// `Card:GetAttackedGroupCount()`.
fn get_attacked_group_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let i = attack_info(cx)?;
    cx.push_integer(i.attacked_len as i64);
    Ok(Flow::Return)
}

/// `Card:GetAttackedCount()`.
fn get_attacked_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let i = attack_info(cx)?;
    cx.push_integer(i64::from(i.attacked_count));
    Ok(Flow::Return)
}

/// `Card:GetBattledGroup()`.
fn get_battled_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let i = attack_info(cx)?;
    push_cards_group(cx, i.battled)?;
    Ok(Flow::Return)
}

/// `Card:GetBattledGroupCount()`.
fn get_battled_group_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let i = attack_info(cx)?;
    cx.push_integer(i.battled_len as i64);
    Ok(Flow::Return)
}

/// `Card:GetAttackAnnouncedCount()`.
fn get_attack_announced_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let i = attack_info(cx)?;
    cx.push_integer(i64::from(i.announce));
    Ok(Flow::Return)
}

/// `Card:IsDirectAttacked()`.
fn is_direct_attacked(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let i = attack_info(cx)?;
    cx.push_boolean(i.direct);
    Ok(Flow::Return)
}

/// `Card:IsSummonCode(scard, sumtype, player, code...)`.
fn is_summon_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(5)?;
    let scard = Option::<CardId>::from_lua(cx, 2)?;
    let sumtype = u64::from_lua(cx, 3)?;
    let player = Option::<u8>::from_lua(cx, 4)?.unwrap_or(2);
    let codes = duel_of(cx)?.script_card_is_summon_code_set(id, scard, sumtype, player);
    let mut found = false;
    cx.for_each_table_or_stack(5, |cx| {
        if found || cx.is_nil(-1) {
            return Ok(());
        }
        let t = u32::from_lua(cx, -1)?;
        found = codes.contains(&t);
        Ok(())
    })?;
    cx.push_boolean(found);
    Ok(Flow::Return)
}

/// `Card:CheckEquipTarget(target)`.
fn check_equip_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let target = CardId::from_lua(cx, 2)?;
    let ok = duel_of(cx)?.card_check_equip_like(
        id,
        target,
        u32::try_from(crate::types::constants::EFFECT_EQUIP_LIMIT).expect("fits"),
    );
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Card:CheckUnionTarget(target)`.
fn check_union_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let target = CardId::from_lua(cx, 2)?;
    let ok = duel_of(cx)?.card_check_equip_like(
        id,
        target,
        u32::try_from(crate::types::constants::EFFECT_UNION_LIMIT).expect("fits"),
    );
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Card:SetHint(type, value)`.
fn set_hint(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(3)?;
    let card = CardId::from_lua(cx, 1)?;
    let hint = u8::from_lua(cx, 2)?;
    let value = u64::from_lua(cx, 3)?;
    if u64::from(hint) < crate::types::constants::CHINT_DESC_ADD {
        duel_of(cx)?.card_hint(card, hint, value);
    }
    Ok(Flow::Return)
}

/// `Card:Setcode([setcode | {setcodes}])`: replaces the printed set codes, or returns them.
fn setcode(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    if cx.arg_count() > 1 {
        let mut sets = Vec::new();
        cx.for_each_table_or_stack(2, |cx| {
            sets.push(u16::from_lua(cx, -1)?);
            Ok(())
        })?;
        duel_of(cx)?.set_card_setcodes(id, sets);
        return Ok(Flow::Return);
    }
    for s in ordered_setcodes(card_of(cx, id)?.data.setcodes.clone()) {
        cx.push_integer(i64::from(s));
    }
    Ok(Flow::Return)
}

/// `CARD_INFO_FUNC(name, attr)`: with an argument, sets the card's data field; otherwise returns it.
fn card_info(cx: &mut Cx<'_>, field: &str) -> Result<Flow, ScriptError> {
    use crate::script::lua::CardDataPatch;
    let id = CardId::from_lua(cx, 1)?;
    if cx.arg_count() > 1 {
        let mut patch = CardDataPatch::default();
        match field {
            "code" => {
                let v = u32::from_lua(cx, 2)?;
                duel_of(cx)?.set_card_code(id, v);
                return Ok(Flow::Return);
            }
            "alias" => patch.alias = Some(u32::from_lua(cx, 2)?),
            "type" => patch.card_type = Some(u32::from_lua(cx, 2)?),
            "level" => patch.level = Some(u32::from_lua(cx, 2)?),
            "attribute" => patch.attribute = Some(u32::from_lua(cx, 2)?),
            "race" => patch.race = Some(u64::from_lua(cx, 2)?),
            "attack" => patch.attack = Some(i32::from_lua(cx, 2)?),
            "defense" => patch.defense = Some(i32::from_lua(cx, 2)?),
            "rscale" => patch.right_scale = Some(u32::from_lua(cx, 2)?),
            "lscale" => patch.left_scale = Some(u32::from_lua(cx, 2)?),
            _ => patch.link_marker = Some(u32::from_lua(cx, 2)?),
        }
        duel_of(cx)?.overwrite_card_data(id, patch);
        return Ok(Flow::Return);
    }
    let d = &card_of(cx, id)?.data;
    let v: i64 = match field {
        "code" => i64::from(d.code),
        "alias" => i64::from(d.alias),
        "type" => i64::from(d.card_type),
        "level" => i64::from(d.level),
        "attribute" => i64::from(d.attribute),
        "race" => d.race as i64,
        "attack" => i64::from(d.attack),
        "defense" => i64::from(d.defense),
        "rscale" => i64::from(d.right_scale),
        "lscale" => i64::from(d.left_scale),
        _ => i64::from(d.link_marker),
    };
    cx.push_integer(v);
    Ok(Flow::Return)
}
fn info_code(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_info(cx, "code")
}
fn info_alias(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_info(cx, "alias")
}
fn info_type(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_info(cx, "type")
}
fn info_level(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_info(cx, "level")
}
fn info_attribute(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_info(cx, "attribute")
}
fn info_race(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_info(cx, "race")
}
fn info_attack(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_info(cx, "attack")
}
fn info_defense(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_info(cx, "defense")
}
fn info_rscale(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_info(cx, "rscale")
}
fn info_lscale(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_info(cx, "lscale")
}
fn info_link_marker(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    card_info(cx, "link_marker")
}

/// `Card:Cover([cover])`.
fn cover(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    if cx.arg_count() > 1 {
        let v = u32::from_lua(cx, 2)?;
        duel_of(cx)?.set_card_cover(id, v);
        return Ok(Flow::Return);
    }
    let v = card_of(cx, id)?.cover;
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}

/// `Card:GetAttackableTarget()`: the group of cards it could attack and whether it could attack directly.
fn get_attackable_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let (targets, direct) = duel_of(cx)?.card_attackable_targets(id);
    push_cards_group(cx, targets)?;
    cx.push_boolean(direct);
    Ok(Flow::Return)
}

/// `Card:AssumeProperty(assume, value)`: `assume` is `ASSUME_CODE` (1) to `ASSUME_LINKMARKER` (10).
fn assume_property(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let kind = u32::from_lua(cx, 2)?;
    if !(1..=10).contains(&kind) {
        return Err(ScriptError::new("Invalid ASSUME value"));
    }
    let value = u64::from_lua(cx, 3)?;
    duel_of(cx)?.assume_property(id, kind, value);
    Ok(Flow::Return)
}

/// `Card:SetSPSummonOnce(code)`: ignored while the card is copying an effect.
fn set_spsummon_once(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    if u64::from(card_of(cx, id)?.status) & c::STATUS_COPYING_EFFECT != 0 {
        return Ok(Flow::Return);
    }
    let code = u32::from_lua(cx, 2)?;
    duel_of(cx)?.set_spsummon_code(id, code);
    Ok(Flow::Return)
}

/// `Card:AddMonsterAttribute(type[, attribute, race, level, atk, def])`.
fn add_monster_attribute(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let card = CardId::from_lua(cx, 1)?;
    let kind = u32::from_lua(cx, 2)?;
    let attribute = Option::<u32>::from_lua(cx, 3)?.unwrap_or(0);
    let race = Option::<u64>::from_lua(cx, 4)?.unwrap_or(0);
    let level = Option::<u32>::from_lua(cx, 5)?.unwrap_or(0);
    let attack = Option::<i32>::from_lua(cx, 6)?.unwrap_or(0);
    let defense = Option::<i32>::from_lua(cx, 7)?.unwrap_or(0);
    duel_of(cx)?
        .add_monster_attribute(card, kind, attribute, race, level, attack, defense)
        .map_err(ScriptError::new)?;
    Ok(Flow::Return)
}

/// `Card:AddMonsterAttributeComplete()`: a no-op upstream.
fn add_monster_attribute_complete(_cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    Ok(Flow::Return)
}

/// `spsummonable_rule`: `Card:IsSynchroSummonable([must, materials, minc, maxc])` and siblings.
fn is_procedure_summonable_native(
    cx: &mut Cx<'_>,
    card_type: u32,
    summon_type: u32,
    offset: i32,
) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let must = super::duel::optional_cards(cx, 2 + offset)?;
    let only = super::duel::optional_cards(cx, 3 + offset)?;
    let minc = cx.int_or::<u32>(4 + offset, 0) & 0xffff;
    let maxc = cx.int_or::<u32>(5 + offset, 0) & 0xffff;
    // a card of another type returns nothing (nil), as upstream
    if let Some(ok) = duel_of(cx)?.card_is_procedure_summonable(
        card,
        card_type,
        summon_type,
        must,
        only,
        minc,
        maxc,
    ) {
        cx.push_boolean(ok);
    }
    Ok(Flow::Return)
}

fn is_synchro_summonable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_procedure_summonable_native(cx, c::TYPE_SYNCHRO as u32, 0x4600_0000, 0)
}

fn is_xyz_summonable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_procedure_summonable_native(cx, c::TYPE_XYZ as u32, 0x4900_0000, 0)
}

fn is_link_summonable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    is_procedure_summonable_native(cx, c::TYPE_LINK as u32, 0x4c00_0000, 0)
}

/// `Card:IsProcedureSummonable(cardtype, sumtype[, must, materials, minc, maxc])`.
fn is_procedure_summonable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(3)?;
    let card_type = u32::from_lua(cx, 2)?;
    let summon_type = u32::from_lua(cx, 3)?;
    is_procedure_summonable_native(cx, card_type, summon_type, 2)
}

/// `Card:IsSpecialSummonable([sumtype])`.
fn is_special_summonable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let sumtype = Option::<u32>::from_lua(cx, 2)?.unwrap_or(0);
    let ok = duel_of(cx)?.card_is_special_summonable_by_rule(card, sumtype);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Card:IsFusionSummonableCard([sumtype])`.
fn is_fusion_summonable_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let sumtype = Option::<u32>::from_lua(cx, 2)?.unwrap_or(0);
    let ok = duel_of(cx)?.card_is_fusion_summonable_card(card, sumtype);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Card:CheckFusionSubstitute(fusion_card)`.
fn check_fusion_substitute(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let card = CardId::from_lua(cx, 1)?;
    let fcard = CardId::from_lua(cx, 2)?;
    let ok = duel_of(cx)?.card_check_fusion_substitute(card, fcard);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Card:CheckFusionMaterial([materials, forced, chkf])`.
fn check_fusion_material(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let materials = super::duel::optional_group_id(cx, 2)?;
    let forced = super::duel::optional_group_id(cx, 3)?;
    let chkf = cx.int_or::<u64>(4, 2);
    let ok = duel_of(cx)?.card_fusion_check(card, materials, forced, chkf);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Card:ReverseInDeck()`.
fn reverse_in_deck(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    duel_of(cx)?.reverse_in_deck(card);
    Ok(Flow::Return)
}

/// `Card:SetUniqueOnField(self_pos, oppo_pos, code_or_function[, location])`.
fn set_unique_on_field(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(4)?;
    let card = CardId::from_lua(cx, 1)?;
    let pos = [u8::from_lua(cx, 2)?, u8::from_lua(cx, 3)?];
    let (code, function) = if cx.is_function(4) {
        (1, cx.function_ref(4).unwrap_or(0))
    } else {
        (u32::from_lua(cx, 4)?, 0)
    };
    let location = Option::<u8>::from_lua(cx, 5)?.unwrap_or(0x0c) & 0x0c;
    duel_of(cx)?
        .set_unique_on_field(card, pos, code, function, u32::from(location))
        .map_err(ScriptError::new)?;
    Ok(Flow::Return)
}

/// `Card:CheckUniqueOnField(player[, location[, ignore]])`.
fn check_unique_on_field(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(2)?;
    let card = CardId::from_lua(cx, 1)?;
    let player = u8::from_lua(cx, 2)?;
    let location = Option::<u8>::from_lua(cx, 3)?.unwrap_or(0x0c) & 0x0c;
    let ignore = Option::<CardId>::from_lua(cx, 4)?;
    let violated = duel_of(cx)?.check_unique_onfield(card, player, u32::from(location), ignore);
    cx.push_boolean(!violated);
    Ok(Flow::Return)
}

/// `Card:CheckRemoveOverlayCard(player, count, reason)`.
fn check_remove_overlay_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_count(4)?;
    let id = CardId::from_lua(cx, 1)?;
    let player = u8::from_lua(cx, 2)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let count = u16::from_lua(cx, 3)?;
    let reason = u32::from_lua(cx, 4)?;
    let d = duel_of(cx)?;
    let ok = d.overlay_cards(player, false, false, Some(vec![id])).len() >= usize::from(count)
        || d.remove_overlay_replace_available(player, count, reason);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Card:RemoveOverlayCard(player, min, max, reason)`.
fn remove_overlay_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    cx.check_action_permission()?;
    cx.check_count(5)?;
    let id = CardId::from_lua(cx, 1)?;
    let player = u8::from_lua(cx, 2)?;
    if player > 1 {
        return Ok(Flow::Return);
    }
    let (min, max) = (u16::from_lua(cx, 3)?, u16::from_lua(cx, 4)?);
    let reason = u32::from_lua(cx, 5)?;
    duel_of(cx)?.start_remove_overlay(reason, Some(vec![id]), player, false, false, min, max);
    Ok(Flow::YieldThen(remove_overlay_done))
}

fn remove_overlay_done(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let n = duel_of(cx)?.script_returns_i32();
    cx.push_integer(i64::from(n));
    Ok(Flow::Return)
}

/// `Card:GetOverlayCount()`.
fn get_overlay_count(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let n = duel_of(cx)?.card_overlay_cards(id).len();
    cx.push_integer(n as i64);
    Ok(Flow::Return)
}

/// `Card:GetOverlayGroup()`.
fn get_overlay_group(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let cards = duel_of(cx)?.card_overlay_cards(id);
    push_cards_group(cx, cards)?;
    Ok(Flow::Return)
}

/// `Card:GetOverlayTarget()`.
fn get_overlay_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    match duel_of(cx)?.card_overlay_target(id) {
        Some(t) => {
            let h = duel_of(cx)?.card_handle(t);
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    Ok(Flow::Return)
}

/// `Card:IsCanTurnSet()`.
fn is_can_turn_set(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    match duel_of(cx)?.card_can_turn_set(id) {
        Some(b) => cx.push_boolean(b),
        None => {
            return Err(ScriptError::new(
                "EFFECT_CANNOT_TURN_SET effects are not ported yet",
            ))
        }
    }
    Ok(Flow::Return)
}

/// `Card:IsCanChangePosition()`.
fn is_can_change_position(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let r = duel_of(cx)?.card_can_change_position_by_effect(id);
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// `Card:IsDiscardable([reason[, player]])`.
fn is_discardable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let reason = <Option<u32>>::from_lua(cx, 2)?.unwrap_or(c::REASON_COST as u32);
    let player = <Option<u8>>::from_lua(cx, 3)?;
    match duel_of(cx)?.card_discardable(id, reason, player) {
        Some(b) => cx.push_boolean(b),
        None => {
            return Err(ScriptError::new(
                "EFFECT_CANNOT_DISCARD_HAND effects are not ported yet",
            ))
        }
    }
    Ok(Flow::Return)
}

/// `Card:IsSummonLocation(location)`.
fn is_summon_location(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let loc = u16::from_lua(cx, 2)?;
    let r = duel_of(cx)?.card_summon_is_location(id, loc);
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// `Card:IsSummonPlayer(player)`.
fn is_summon_player(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let player = u8::from_lua(cx, 2)?;
    let (_, _, p) = duel_of(cx)?.card_summon_info(id);
    cx.push_boolean(p == player);
    Ok(Flow::Return)
}

/// `Card:GetReasonCard()`.
fn get_reason_card(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    match duel_of(cx)?.card_reason_card(id) {
        Some(c) => {
            let h = duel_of(cx)?.card_handle(c);
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    Ok(Flow::Return)
}

/// `Card:CancelToGrave([cancel])`.
fn cancel_to_grave(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = CardId::from_lua(cx, 1)?;
    let cancel = if cx.arg_count() >= 2 && !cx.is_nil(2) {
        bool::from_lua(cx, 2)?
    } else {
        true
    };
    duel_of(cx)?.set_leave_confirmed(id, cancel);
    Ok(Flow::Return)
}

/// `Card:IsRelateToBattle()`.
fn is_relate_to_battle(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let r = duel_of(cx)?.card_relate_to_battle(card);
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// `Card:GetBattleTarget()`.
fn get_battle_target(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let (attacker, target) = duel_of(cx)?.battle_cards();
    let other = if attacker == Some(card) {
        target
    } else if target == Some(card) {
        attacker
    } else {
        None
    };
    match other {
        Some(o) => {
            let h = duel_of(cx)?.card_handle(o);
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    Ok(Flow::Return)
}

/// `Card.IsRelateToEffect(effect)`.
fn is_relate_to_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let e = crate::ids::EffectId::from_lua(cx, 2)?;
    let duel = cx
        .context::<DuelHandle>()
        .map(DuelHandle::duel)
        .ok_or_else(|| ScriptError::new("no duel"))?;
    let r = duel.card_has_relation(card, Some(e), 0);
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// `Card.IsRelateToChain(chain_count)`.
fn is_relate_to_chain(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let n = u8::from_lua(cx, 2)?;
    let duel = cx
        .context::<DuelHandle>()
        .map(DuelHandle::duel)
        .ok_or_else(|| ScriptError::new("no duel"))?;
    if duel.current_chain_count(false) == 0 {
        return Err(ScriptError::new(
            "Card.IsRelateToChain called without a chain",
        ));
    }
    let r = duel.card_has_relation(card, None, n);
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// Registers the `Card` table (the functions ported so far).
pub fn register(state: &mut State) {
    state.register_library("Card", &super::refs::CARD);
    state.register_library(
        "Card",
        &[
            ("RegisterEffect", register_effect),
            ("CopyEffect", copy_effect),
            ("ReplaceEffect", replace_effect),
            ("CheckActivateEffect", check_activate_effect),
            ("Recreate", recreate),
            ("RegisterFlagEffect", register_flag_effect),
            ("GetFlagEffect", get_flag_effect),
            ("ResetFlagEffect", reset_flag_effect),
            ("SetFlagEffectLabel", set_flag_effect_label),
            ("GetFlagEffectLabel", get_flag_effect_label),
            ("ResetEffect", reset_effect),
            ("ResetNegateEffect", reset_negate_effect),
            ("SetSPSummonOnce", set_spsummon_once),
            ("Setcode", setcode),
            ("Code", info_code),
            ("Alias", info_alias),
            ("Type", info_type),
            ("Level", info_level),
            ("Attribute", info_attribute),
            ("Race", info_race),
            ("Attack", info_attack),
            ("Defense", info_defense),
            ("Rscale", info_rscale),
            ("Lscale", info_lscale),
            ("LinkMarker", info_link_marker),
            ("AssumeProperty", assume_property),
            ("GetAttackableTarget", get_attackable_target),
            ("Cover", cover),
            ("IsHasEffect", is_has_effect),
            ("IsRelateToEffect", is_relate_to_effect),
            ("IsRelateToBattle", is_relate_to_battle),
            ("GetCounter", get_counter),
            ("IsSummonLocation", is_summon_location),
            ("IsCanTurnSet", is_can_turn_set),
            ("GetOverlayCount", get_overlay_count),
            ("GetAttackedGroup", get_attacked_group),
            ("GetAttackedGroupCount", get_attacked_group_count),
            ("GetAttackedCount", get_attacked_count),
            ("GetBattledGroup", get_battled_group),
            ("GetBattledGroupCount", get_battled_group_count),
            ("GetAttackAnnouncedCount", get_attack_announced_count),
            ("IsDirectAttacked", is_direct_attacked),
            ("SetHint", set_hint),
            ("CheckEquipTarget", check_equip_target),
            ("CheckUnionTarget", check_union_target),
            ("IsSummonCode", is_summon_code),
            ("SetUniqueOnField", set_unique_on_field),
            ("ReverseInDeck", reverse_in_deck),
            ("IsSpecialSummonable", is_special_summonable),
            ("IsFusionSummonableCard", is_fusion_summonable_card),
            ("CheckFusionSubstitute", check_fusion_substitute),
            ("CheckFusionMaterial", check_fusion_material),
            ("IsSynchroSummonable", is_synchro_summonable),
            ("IsXyzSummonable", is_xyz_summonable),
            ("IsLinkSummonable", is_link_summonable),
            ("IsProcedureSummonable", is_procedure_summonable),
            ("AddMonsterAttribute", add_monster_attribute),
            (
                "AddMonsterAttributeComplete",
                add_monster_attribute_complete,
            ),
            ("CheckUniqueOnField", check_unique_on_field),
            ("CheckRemoveOverlayCard", check_remove_overlay_card),
            ("RemoveOverlayCard", remove_overlay_card),
            ("GetEquipTarget", get_equip_target),
            ("GetEquipGroup", get_equip_group),
            ("GetUnionCount", get_union_count),
            ("GetCardTarget", get_card_target),
            ("GetFirstCardTarget", get_first_card_target),
            ("GetCardTargetCount", get_card_target_count),
            ("IsHasCardTarget", is_has_card_target),
            ("GetOwnerTarget", get_owner_target),
            ("GetOwnerTargetCount", get_owner_target_count),
            ("SetCardTarget", set_card_target),
            ("CancelCardTarget", cancel_card_target),
            ("GetOverlayGroup", get_overlay_group),
            ("GetOverlayTarget", get_overlay_target),
            ("IsCanChangePosition", is_can_change_position),
            ("IsDiscardable", is_discardable),
            ("IsSummonPlayer", is_summon_player),
            ("IsDisabled", is_disabled),
            ("GetReasonCard", get_reason_card),
            ("CancelToGrave", cancel_to_grave),
            ("RemoveCounter", remove_counter),
            ("RemoveAllCounters", remove_all_counters),
            ("IsCanRemoveCounter", is_can_remove_counter),
            ("GetAllCounters", get_all_counters),
            ("HasCounters", has_counters),
            ("EnableCounterPermit", enable_counter_permit),
            ("SetCounterLimit", set_counter_limit),
            ("IsCanAddCounter", is_can_add_counter),
            ("AddCounter", add_counter),
            ("IsSSetable", is_ssetable),
            ("IsImmuneToEffect", is_immune_to_effect),
            ("CanChainAttack", can_chain_attack),
            ("IsCanBeMaterial", is_can_be_material),
            ("IsCanBeFusionMaterial", is_can_be_fusion_material),
            ("IsCanBeSynchroMaterial", is_can_be_synchro_material),
            ("IsCanBeRitualMaterial", is_can_be_ritual_material),
            ("IsCanBeXyzMaterial", is_can_be_xyz_material),
            ("IsCanBeLinkMaterial", is_can_be_link_material),
            ("GetLeaveFieldDest", get_leave_field_dest),
            ("IsCanBeDisabledByEffect", is_can_be_disabled_by_effect),
            ("IsCanBeBattleTarget", is_can_be_battle_target),
            ("GetBattleTarget", get_battle_target),
            ("IsRelateToChain", is_relate_to_chain),
            ("GetCode", get_code),
            ("GetOriginalCode", get_original_code),
            ("GetType", get_type),
            ("GetOriginalType", get_original_type),
            ("GetLevel", get_level),
            ("GetRank", get_rank),
            ("GetAttribute", get_attribute),
            ("GetRace", get_race),
            ("GetAttack", get_attack),
            ("GetDefense", get_defense),
            ("GetOwner", get_owner),
            ("GetControler", get_controler),
            ("GetPreviousControler", get_previous_controler),
            ("GetReason", get_reason),
            ("GetReasonPlayer", get_reason_player),
            ("GetReasonEffect", get_reason_effect),
            ("SetReason", set_reason),
            ("IsNotTuner", is_not_tuner),
            ("GetSynchroLevel", get_synchro_level),
            ("GetRitualLevel", get_ritual_level),
            ("IsXyzLevel", is_xyz_level),
            ("GetOriginalCodeRule", get_original_code_rule),
            ("IsOriginalCodeRule", is_original_code_rule),
            ("GetColumnGroup", get_column_group),
            ("GetColumnGroupCount", get_column_group_count),
            ("GetColumnZone", get_column_zone),
            ("IsAllColumn", is_all_column),
            ("IsLinkMarker", is_link_marker),
            ("GetLinkedGroup", get_linked_group),
            ("GetLinkedGroupCount", get_linked_group_count),
            ("GetLinkedZone", get_linked_zone),
            ("GetFreeLinkedZone", get_free_linked_zone),
            ("GetMutualLinkedGroup", get_mutual_linked_group),
            ("GetMutualLinkedGroupCount", get_mutual_linked_group_count),
            ("GetMutualLinkedZone", get_mutual_linked_zone),
            ("IsLinked", is_linked),
            ("IsExtraLinked", is_extra_linked),
            ("SetReasonCard", set_reason_card),
            ("SetReasonEffect", set_reason_effect),
            ("SetReasonPlayer", set_reason_player),
            ("IsSummonType", is_summon_type),
            ("IsExactType", is_exact_type),
            ("GetLeftScale", get_left_scale),
            ("GetRightScale", get_right_scale),
            ("GetTextAttack", get_text_attack),
            ("GetTextDefense", get_text_defense),
            ("GetDestination", get_destination),
            ("GetEquipCount", get_equip_count),
            ("GetPreviousEquipTarget", get_previous_equip_target),
            ("GetPosition", get_position),
            ("GetPreviousPosition", get_previous_position),
            ("GetLocation", get_location),
            ("IsCode", is_code),
            ("IsSetCard", is_set_card),
            ("GetSetCard", get_set_card),
            ("GetOriginalSetCard", get_original_set_card),
            ("IsOriginalSetCard", is_original_set_card),
            ("GetSummonType", get_summon_type),
            ("GetSummonLocation", get_summon_location),
            ("GetSummonPlayer", get_summon_player),
            ("IsCanBeSpecialSummoned", is_can_be_special_summoned),
            ("IsAbleToHand", is_able_to_hand),
            ("IsAbleToGrave", is_able_to_grave),
            ("IsAbleToGraveAsCost", is_able_to_grave_as_cost),
            ("GetTributeRequirement", get_tribute_requirement),
            ("IsReleasable", is_releasable),
            ("IsReleasableByEffect", is_releasable_by_effect),
            ("IsAbleToHandAsCost", is_able_to_hand_as_cost),
            ("IsAbleToDeckAsCost", is_able_to_deck_as_cost),
            ("IsAbleToExtraAsCost", is_able_to_extra_as_cost),
            (
                "IsAbleToDeckOrExtraAsCost",
                is_able_to_deck_or_extra_as_cost,
            ),
            ("IsAbleToDeck", is_able_to_deck),
            ("IsCanBeEffectTarget", is_can_be_effect_target),
            ("IsDestructable", is_destructable),
            ("IsAbleToExtra", is_able_to_extra),
            ("IsAbleToRemoveAsCost", is_able_to_remove_as_cost),
            ("IsAbleToRemove", is_able_to_remove),
            ("IsLevel", is_level),
            ("IsRank", is_rank),
            ("IsLink", is_link),
            ("IsOriginalCode", is_original_code),
            ("IsAttack", is_attack),
            ("IsAttackAbove", is_attack_above),
            ("IsAttackBelow", is_attack_below),
            ("IsDefenseAbove", is_defense_above),
            ("IsDefenseBelow", is_defense_below),
            ("IsDefense", is_defense),
            ("IsType", is_type),
            ("IsRace", is_race),
            ("IsAttribute", is_attribute),
            ("IsOriginalType", is_original_type),
            ("IsOriginalRace", is_original_race),
            ("IsOriginalAttribute", is_original_attribute),
            ("GetOriginalAttribute", get_original_attribute),
            ("GetOriginalRace", get_original_race),
            ("GetOriginalLevel", get_original_level),
            ("GetOriginalRank", get_original_rank),
            ("GetOriginalLeftScale", get_original_left_scale),
            ("GetOriginalRightScale", get_original_right_scale),
            ("GetBaseAttack", get_base_attack),
            ("GetBaseDefense", get_base_defense),
            ("GetLink", get_link),
            ("GetLinkMarker", get_link_marker),
            ("IsFaceup", is_faceup),
            ("IsPublic", is_faceup),
            ("IsFacedown", is_facedown),
            ("IsAttackPos", is_attack_pos),
            ("IsDefensePos", is_defense_pos),
            ("IsForbidden", is_forbidden),
            ("IsOnField", is_on_field),
            ("IsPosition", is_position),
            ("IsPreviousPosition", is_previous_position),
            ("IsControler", is_controler),
            ("IsPreviousControler", is_previous_controler),
            ("IsReason", is_reason),
            ("IsStatus", is_status),
            ("EnableUnsummonable", enable_unsummonable),
            ("EnableReviveLimit", enable_revive_limit),
            ("CompleteProcedure", complete_procedure),
            ("IsSummonableCard", is_summonable_card),
            ("IsAbleToChangeControler", is_able_to_change_controler),
            ("IsControlerCanBeChanged", is_controler_can_be_changed),
            ("IsLevelBelow", is_level_below),
            ("IsLevelAbove", is_level_above),
            ("IsRankBelow", is_rank_below),
            ("IsRankAbove", is_rank_above),
            ("IsLinkBelow", is_link_below),
            ("IsLinkAbove", is_link_above),
            ("IsLocation", is_location),
            ("IsPreviousLocation", is_previous_location),
            ("GetPreviousLocation", get_previous_location),
            ("GetFieldID", get_field_id),
            ("IsSummonable", is_summonable),
            ("IsMSetable", is_msetable),
            ("CanAttack", can_attack),
            ("SetMaterial", set_material),
            ("GetMaterial", get_material),
            ("GetMaterialCount", get_material_count),
            ("IsGeminiState", is_gemini_state),
            ("EnableGeminiState", enable_gemini_state),
            ("GetActivateEffect", get_activate_effect),
            ("CreateRelation", create_relation),
            ("ReleaseRelation", release_relation),
            ("IsRelateToCard", is_relate_to_card),
            ("CreateEffectRelation", create_effect_relation),
            ("ReleaseEffectRelation", release_effect_relation),
            ("ClearEffectRelation", clear_effect_relation),
            ("SetStatus", set_status),
            ("GetCardEffect", get_card_effect),
            ("GetOwnEffects", get_own_effects),
            ("GetEffectCount", get_effect_count),
            ("GetPreviousSetCard", get_previous_set_card),
            ("IsPreviousSetCard", is_previous_set_card),
            ("GetPreviousCodeOnField", get_previous_code_on_field),
            ("GetPreviousTypeOnField", get_previous_type_on_field),
            ("GetPreviousLevelOnField", get_previous_level_on_field),
            ("GetPreviousRankOnField", get_previous_rank_on_field),
            (
                "GetPreviousAttributeOnField",
                get_previous_attribute_on_field,
            ),
            ("GetPreviousRaceOnField", get_previous_race_on_field),
            ("GetPreviousAttackOnField", get_previous_attack_on_field),
            ("GetPreviousDefenseOnField", get_previous_defense_on_field),
            ("GetTurnID", get_turn_id),
            ("GetTurnCounter", get_turn_counter),
            ("SetTurnCounter", set_turn_counter),
            ("GetBattlePosition", get_battle_position),
            ("GetCardID", get_card_id),
            ("GetRealFieldID", get_real_field_id),
            ("GetSequence", get_sequence),
            ("GetPreviousSequence", get_previous_sequence),
        ],
    );
}
