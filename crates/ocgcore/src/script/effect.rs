//! Effect data and the `Effect` script library. Upstream: `effect.h`, `libeffect.cpp`.
//! Only the plain-data fields and the functions that touch just them are ported so far.

use crate::ids::{CardId, EffectId};
use crate::script::lua::{Cx, DuelAccess, DuelHandle, Flow, FromLua, ObjHandle, ObjKind, ScriptError, State};
use crate::types::constants as c;

/// `EFFECT_FLAG_ABSOLUTE_TARGET` (`effect_constants.h`).
const FLAG_ABSOLUTE_TARGET: u32 = 0x0040;
const PLAYER_NONE: u8 = 2;

/// The data an effect carries. Upstream: `class effect` (the fields that are plain values).
#[derive(Debug, Clone)]
pub struct EffectData {
    /// Upstream: `effect_owner`.
    pub effect_owner: u8,
    /// Upstream: `type`.
    pub kind: u16,
    /// Upstream: `range`.
    pub range: u16,
    /// Upstream: `s_range`.
    pub s_range: u16,
    /// Upstream: `o_range`.
    pub o_range: u16,
    /// Upstream: `code`.
    pub code: u32,
    /// Upstream: `flag`.
    pub flag: [u32; 2],
    /// Upstream: `hint_timing`.
    pub hint_timing: [u32; 2],
    /// Upstream: `category`.
    pub category: u64,
    /// Upstream: `description`.
    pub description: u64,
    /// Upstream: `owner`.
    pub owner: Option<CardId>,
    /// The effect's Lua object.
    pub lua: ObjHandle,
}

impl EffectData {
    /// A fresh effect owned by `owner`. Upstream: `duel::new_effect` plus `CreateEffect`.
    #[must_use]
    pub fn new(owner: Option<CardId>, effect_owner: u8) -> Self {
        Self {
            effect_owner,
            kind: 0,
            range: 0,
            s_range: 0,
            o_range: 0,
            code: 0,
            flag: [0; 2],
            hint_timing: [0; 2],
            category: 0,
            description: 0,
            owner,
            lua: ObjHandle::default(),
        }
    }
}

fn duel<'a>(cx: &'a mut Cx<'_>) -> Result<&'a mut dyn DuelAccess, ScriptError> {
    cx.context::<DuelHandle>().map(DuelHandle::duel).ok_or_else(|| ScriptError::new("no duel"))
}

fn effect<'a>(cx: &'a mut Cx<'_>, id: EffectId) -> Result<&'a mut EffectData, ScriptError> {
    duel(cx)?.effect_mut(id).ok_or_else(|| ScriptError::new("Attempting to access deleted object."))
}

/// `Effect.CreateEffect(card)`.
fn create_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let card = CardId::from_lua(cx, 1)?;
    let id = duel(cx)?.new_effect(card);
    let handle = cx.register_object(ObjKind::Effect, id.0, false);
    effect(cx, id)?.lua = handle.clone();
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// A setter: `self` plus at least `$n` arguments, the first of which is converted to `$t`.
macro_rules! setter {
    ($name:ident, $n:expr, |$e:ident, $v:ident : $t:ty| $body:block) => {
        fn $name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let id = EffectId::from_lua(cx, 1)?;
            cx.check_count($n)?;
            let $v = <$t as FromLua>::from_lua(cx, 2)?;
            let $e = effect(cx, id)?;
            $body
            Ok(Flow::Return)
        }
    };
}

/// A getter returning one integer.
macro_rules! getter {
    ($name:ident, |$e:ident| $body:expr) => {
        fn $name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let id = EffectId::from_lua(cx, 1)?;
            let $e = effect(cx, id)?;
            let v: i64 = i64::from($body);
            cx.push_integer(v);
            Ok(Flow::Return)
        }
    };
}

setter!(set_description, 2, |e, v: u64| { e.description = v });
setter!(set_code, 2, |e, v: u32| { e.code = v });
setter!(set_category, 2, |e, v: u64| { e.category = v });

/// `Effect:SetRange`: the combined zone bits collapse into `LOCATION_MZONE` / `LOCATION_SZONE`.
fn set_range(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let mut range = u16::from_lua(cx, 2)?;
    let has = |r: u16, bits: u64| u64::from(r) & bits;
    let (mm, em) = (c::LOCATION_MMZONE, c::LOCATION_EMZONE);
    if has(range, mm | em) == mm | em {
        range |= u16::try_from(c::LOCATION_MZONE).unwrap();
    }
    if has(range, c::LOCATION_MZONE) != 0 {
        range &= !u16::try_from(mm | em).unwrap();
    }
    let (f, st, p) = (c::LOCATION_FZONE, c::LOCATION_STZONE, c::LOCATION_PZONE);
    if has(range, f | st | p) == f | st | p {
        range |= u16::try_from(c::LOCATION_SZONE).unwrap();
    }
    if has(range, c::LOCATION_SZONE) != 0 {
        range &= !u16::try_from(f | st | p).unwrap();
    }
    effect(cx, id)?.range = range;
    Ok(Flow::Return)
}

/// `Effect:SetTargetRange(self_range, opponent_range)`.
fn set_target_range(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(3)?;
    let (s, o) = (u16::from_lua(cx, 2)?, u16::from_lua(cx, 3)?);
    let e = effect(cx, id)?;
    e.s_range = s;
    e.o_range = o;
    e.flag[0] &= !FLAG_ABSOLUTE_TARGET;
    Ok(Flow::Return)
}

/// `Effect:SetAbsoluteRange(player, s, o)`.
fn set_absolute_range(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(4)?;
    let (player, s, o) = (u8::from_lua(cx, 2)?, u16::from_lua(cx, 3)?, u16::from_lua(cx, 4)?);
    let e = effect(cx, id)?;
    (e.s_range, e.o_range) = if player == 0 { (s, o) } else { (o, s) };
    e.flag[0] |= FLAG_ABSOLUTE_TARGET;
    Ok(Flow::Return)
}

/// `Effect:SetType(type)`.
fn set_type(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let mut v = u16::from_lua(cx, 2)?;
    let t = |x: u64| u16::try_from(x).unwrap();
    if v & 0x0ff0 != 0 {
        v |= t(c::EFFECT_TYPE_ACTIONS);
    } else {
        v &= !t(c::EFFECT_TYPE_ACTIONS);
    }
    if v & t(c::EFFECT_TYPE_ACTIVATE | c::EFFECT_TYPE_IGNITION | c::EFFECT_TYPE_QUICK_O | c::EFFECT_TYPE_QUICK_F) != 0 {
        v |= t(c::EFFECT_TYPE_FIELD);
    }
    let e = effect(cx, id)?;
    if v & t(c::EFFECT_TYPE_ACTIVATE) != 0 {
        e.range = t(c::LOCATION_SZONE + c::LOCATION_FZONE + c::LOCATION_HAND);
    }
    if v & t(c::EFFECT_TYPE_FLIP) != 0 {
        e.code = u32::try_from(c::EVENT_FLIP).unwrap();
        if v & t(c::EFFECT_TYPE_TRIGGER_O) == 0 {
            v |= t(c::EFFECT_TYPE_TRIGGER_F);
        }
    }
    e.kind = v;
    Ok(Flow::Return)
}

/// `Effect:SetProperty(flag, flag2 = 0)`: the low bits `0x4f` of the first flag word are kept.
fn set_property(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let v1 = u32::from_lua(cx, 2)?;
    let v2 = Option::<u32>::from_lua(cx, 3)?.unwrap_or(0);
    let e = effect(cx, id)?;
    e.flag[0] = (e.flag[0] & 0x4f) | (v1 & !0x4f);
    e.flag[1] = v2;
    Ok(Flow::Return)
}

/// `Effect:SetHintTiming(self_timing, opponent_timing = self_timing)`.
fn set_hint_timing(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let vs = u32::from_lua(cx, 2)?;
    let vo = Option::<u32>::from_lua(cx, 3)?.unwrap_or(vs);
    effect(cx, id)?.hint_timing = [vs, vo];
    Ok(Flow::Return)
}

getter!(get_code, |e| e.code);
getter!(get_range, |e| e.range);
getter!(get_target_range, |e| e.s_range);
getter!(get_type, |e| e.kind);
getter!(get_property, |e| e.flag[0]);

/// `Effect:GetOwner()`.
fn get_owner(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let owner = effect(cx, id)?.owner;
    match owner {
        Some(card) => {
            let h = duel(cx)?.card_handle(card);
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    Ok(Flow::Return)
}

/// Registers the `Effect` table (the functions ported so far).
pub fn register(state: &mut State) {
    state.register_library(
        "Effect",
        &[
            ("CreateEffect", create_effect),
            ("SetDescription", set_description),
            ("SetCode", set_code),
            ("SetRange", set_range),
            ("SetTargetRange", set_target_range),
            ("SetAbsoluteRange", set_absolute_range),
            ("SetType", set_type),
            ("SetProperty", set_property),
            ("SetCategory", set_category),
            ("SetHintTiming", set_hint_timing),
            ("GetCode", get_code),
            ("GetRange", get_range),
            ("GetTargetRange", get_target_range),
            ("GetType", get_type),
            ("GetProperty", get_property),
            ("GetOwner", get_owner),
        ],
    );
}

/// The effect owner a script-created effect starts with when no reason player is set.
pub const DEFAULT_EFFECT_OWNER: u8 = PLAYER_NONE;
