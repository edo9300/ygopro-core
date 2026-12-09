//! The `Card` script library. Upstream: `libcard.cpp`.
//!
//! Only getters that read plain card state are ported. They return the printed values because no
//! continuous effects can exist yet (cards with scripts are rejected). When effect registration
//! lands, the getters that go through `effect` lookups (`GetCode`, `GetType`, `GetAttack`, ...)
//! must be re-pointed at the effect-aware versions.

use crate::card::Card;
use crate::ids::{CardId, EffectId};
use crate::script::lua::{Cx, DuelHandle, Flow, FromLua, ScriptError, State};
use crate::types::constants as c;

fn card_of<'a>(cx: &'a mut Cx<'_>, id: CardId) -> Result<&'a Card, ScriptError> {
    let duel = cx.context::<DuelHandle>().map(DuelHandle::duel).ok_or_else(|| ScriptError::new("no duel"))?;
    duel.card(id).ok_or_else(|| ScriptError::new("Attempting to access deleted object."))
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

/// A getter that, upstream, takes optional summon-context arguments. With effects out of the
/// picture they cannot change the result, but a call that passes them is refused rather than
/// answered wrongly.
macro_rules! summon_getter {
    ($name:ident, |$c:ident| $body:expr) => {
        fn $name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let id = CardId::from_lua(cx, 1)?;
            if cx.arg_count() > 1 {
                return Err(ScriptError::new("summon-context arguments are not supported yet"));
            }
            let $c = card_of(cx, id)?;
            let v: i64 = $body;
            cx.push_integer(v);
            Ok(Flow::Return)
        }
    };
}

summon_getter!(get_code, |k| i64::from(k.code()));
summon_getter!(get_type, |k| i64::from(k.card_type()));
summon_getter!(get_attribute, |k| i64::from(k.attribute()));
summon_getter!(get_race, |k| i64::try_from(k.race()).unwrap_or(i64::MAX));

getter!(get_original_code, |k| {
    let d = k.data();
    let dif = i64::from(d.code) - i64::from(d.alias);
    i64::from(if d.alias != 0 && dif > -10 && dif < 10 { d.alias } else { d.code })
});
getter!(get_original_type, |k| i64::from(k.data().card_type));
getter!(get_original_attribute, |k| if has_status_bit(k, c::STATUS_NO_LEVEL) { 0 } else { i64::from(k.data().attribute) });
getter!(get_original_race, |k| if has_status_bit(k, c::STATUS_NO_LEVEL) { 0 } else { i64::try_from(k.data().race).unwrap_or(i64::MAX) });
getter!(get_original_level, |k| {
    if k.data().card_type & (c::TYPE_XYZ | c::TYPE_LINK) as u32 != 0 || has_status_bit(k, c::STATUS_NO_LEVEL) { 0 } else { i64::from(k.data().level) }
});
getter!(get_original_rank, |k| if k.data().card_type & c::TYPE_XYZ as u32 == 0 { 0 } else { i64::from(k.data().level) });
getter!(get_original_left_scale, |k| i64::from(k.data().left_scale));
getter!(get_original_right_scale, |k| i64::from(k.data().right_scale));
getter!(get_base_attack, |k| i64::from(k.attack().max(0)));
getter!(get_base_defense, |k| i64::from(k.defense().max(0)));
getter!(get_link, |k| i64::from(k.link()));
getter!(get_link_marker, |k| i64::from(k.link_marker()));
getter!(get_level, |k| i64::from(k.level()));
getter!(get_rank, |k| i64::from(k.rank()));
getter!(get_attack, |k| i64::from(k.attack().max(0)));
getter!(get_defense, |k| i64::from(k.defense().max(0)));
getter!(get_owner, |k| i64::from(k.owner.id()));
getter!(get_controler, |k| k.controller.map_or(2, |p| i64::from(p.id())));
getter!(get_previous_controler, |k| k.previous.controller.map_or(2, |p| i64::from(p.id())));
getter!(get_reason, |k| i64::from(k.reason));
getter!(get_position, |k| i64::from(k.position));
getter!(get_previous_position, |k| i64::from(k.previous.position));
getter!(get_previous_location, |k| i64::from(k.previous.location));
getter!(get_sequence, |k| i64::from(k.sequence));
getter!(get_previous_sequence, |k| i64::from(k.previous.sequence));
getter!(get_field_id, |k| i64::from(k.fieldid));
getter!(get_real_field_id, |k| i64::from(k.fieldid_r));
getter!(get_location, |k| {
    let hidden = c::STATUS_SUMMONING | c::STATUS_SUMMON_DISABLED | c::STATUS_ACTIVATE_DISABLED | c::STATUS_SPSUMMON_STEP;
    if u64::from(k.status) & hidden != 0 { 0 } else { i64::from(k.location) }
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
test!(is_facedown, |k| u64::from(k.position) & c::POS_FACEDOWN != 0);
test!(is_attack_pos, |k| u64::from(k.position) & c::POS_ATTACK != 0);
test!(is_defense_pos, |k| u64::from(k.position) & c::POS_DEFENSE != 0);
test!(is_forbidden, |k| has_status(k, c::STATUS_FORBIDDEN));
test!(is_on_field, |k| {
    let hidden = c::STATUS_SUMMONING | c::STATUS_SUMMON_DISABLED | c::STATUS_ACTIVATE_DISABLED | c::STATUS_SPSUMMON_STEP;
    u64::from(k.location) & c::LOCATION_ONFIELD != 0 && !has_status(k, hidden)
});
test_with!(is_position, u8, |k, v| u64::from(k.position) & u64::from(v) != 0);
test_with!(is_previous_position, u8, |k, v| u64::from(k.previous.position) & u64::from(v) != 0);
test_with!(is_controler, u8, |k, v| k.controller.map_or(2, |p| p.id()) == v);
test_with!(is_previous_controler, u8, |k, v| k.previous.controller.map_or(2, |p| p.id()) == v);
test_with!(is_reason, u32, |k, v| k.reason & v != 0);
test_with!(is_status, u32, |k, v| k.status & v != 0);
test_with!(is_level_below, u32, |k, v| k.level() > 0 && k.level() <= v);
test_with!(is_level_above, u32, |k, v| k.level() > 0 && k.level() >= v);
test_with!(is_rank_below, u32, |k, v| k.rank() > 0 && k.rank() <= v);
test_with!(is_rank_above, u32, |k, v| k.rank() > 0 && k.rank() >= v);
test_with!(is_link_below, u32, |k, v| k.link() > 0 && k.link() <= v);
test_with!(is_link_above, u32, |k, v| k.link() > 0 && k.link() >= v);
test_with!(is_location, u16, |k, v| {
    let l = u64::from(k.location);
    if l == c::LOCATION_MZONE {
        k.is_location(v) && !has_status(k, c::STATUS_SUMMONING | c::STATUS_SUMMON_DISABLED | c::STATUS_SPSUMMON_STEP)
    } else if l == c::LOCATION_SZONE {
        k.is_location(v) && !has_status(k, c::STATUS_ACTIVATE_DISABLED)
    } else {
        l & u64::from(v) != 0
    }
});
test_with!(is_previous_location, u16, |k, v| {
    let (l, seq, loc) = (u64::from(k.previous.location), k.previous.sequence, u64::from(v));
    l & (loc & 0xff) != 0
        || (loc & c::LOCATION_EMZONE != 0 && l == c::LOCATION_MZONE && seq >= 5)
        || (loc & c::LOCATION_MMZONE != 0 && l == c::LOCATION_MZONE && seq < 5)
        || (loc & c::LOCATION_STZONE != 0 && l == c::LOCATION_SZONE && seq < 5)
        || (loc & c::LOCATION_FZONE != 0 && l == c::LOCATION_SZONE && seq == 5)
});

/// `Card:RegisterEffect(effect, forced = false)`: returns the effect's id, or -1 when the effect
/// is already registered. `forced` only matters while another effect is being resolved, which
/// cannot happen yet.
fn register_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let effect = EffectId::from_lua(cx, 2)?;
    let _forced = Option::<bool>::from_lua(cx, 3)?.unwrap_or(false);
    let duel = cx.context::<DuelHandle>().map(DuelHandle::duel).ok_or_else(|| ScriptError::new("no duel"))?;
    let id = match duel.effect_mut(effect) {
        None => return Err(ScriptError::new("Attempting to access deleted object.")),
        Some(e) if e.handler.is_some() => -1,
        Some(_) => i64::from(duel.register_effect(card, effect).map_err(ScriptError::new)?),
    };
    cx.push_integer(id);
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
    if check_player != 2 {
        return Err(ScriptError::new("IsHasEffect with a check player is not supported yet"));
    }
    let duel = cx.context::<DuelHandle>().map(DuelHandle::duel).ok_or_else(|| ScriptError::new("no duel"))?;
    let effects = duel.filter_effect(card, code);
    let handles: Vec<_> = effects.into_iter().map(|e| duel.effect_handle(e)).collect();
    if handles.is_empty() {
        cx.push_nil();
    }
    for h in &handles {
        cx.push_object(h);
    }
    Ok(Flow::Return)
}

/// Registers the `Card` table (the functions ported so far).
pub fn register(state: &mut State) {
    state.register_library(
        "Card",
        &[
            ("RegisterEffect", register_effect),
            ("IsHasEffect", is_has_effect),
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
            ("GetPosition", get_position),
            ("GetPreviousPosition", get_previous_position),
            ("GetLocation", get_location),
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
            ("GetRealFieldID", get_real_field_id),
            ("GetSequence", get_sequence),
            ("GetPreviousSequence", get_previous_sequence),
        ],
    );
}
