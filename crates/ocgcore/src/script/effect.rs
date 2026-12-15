//! Effect data and the `Effect` script library. Upstream: `effect.h`, `libeffect.cpp`.
//! Only the plain-data fields and the functions that touch just them are ported so far.

use crate::ids::{CardId, EffectId};
use crate::script::lua::{Cx, DuelHandle, Flow, FromLua, ObjHandle, ObjKind, ScriptError, State};
use crate::types::constants as c;

/// `EFFECT_FLAG_ABSOLUTE_TARGET` (`effect_constants.h`).
const FLAG_ABSOLUTE_TARGET: u32 = 0x0040;
const FLAG_FUNC_VALUE: u32 = 0x0002;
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
    /// Registry references of the Lua functions; 0 for none. Upstream: `condition`, `cost`,
    /// `target`, `operation`.
    pub condition: i32,
    /// See `condition`.
    pub cost: i32,
    /// See `condition`.
    pub target: i32,
    /// See `condition`.
    pub operation: i32,
    /// A plain value, or a registry reference when `EFFECT_FLAG_FUNC_VALUE` is set. Upstream:
    /// `value`.
    pub value: i32,
    /// Upstream: `id`: set on registration from the shared counter.
    pub id: u32,
    /// Upstream: `initial_id`.
    pub initial_id: u32,
    /// The card the effect is registered on. Upstream: `handler`.
    pub handler: Option<CardId>,
    /// Upstream: `card_type`: the owner's type at registration.
    pub card_type: u32,
    /// Remaining uses. Upstream: `count_limit`.
    pub count_limit: u8,
    /// Upstream: `count_limit_max`.
    pub count_limit_max: u8,
    /// Upstream: `count_code`.
    pub count_code: u32,
    /// Upstream: `count_flag` (`EFFECT_COUNT_CODE_*`).
    pub count_flag: u8,
    /// Upstream: `count_hopt_index`.
    pub count_hopt_index: u8,
    /// Upstream: `reset_flag`.
    pub reset_flag: u32,
    /// Upstream: `reset_count`.
    pub reset_count: u16,
    /// Upstream: `copy_id`: which `Card.CopyEffect` call created the effect (0 for none).
    pub copy_id: u16,
    /// Registry reference of the label object (a script object or table); 0 for none.
    pub label_object: i32,
    /// Upstream: `label`.
    pub label: Vec<i64>,
    /// Upstream: `status` (`EFFECT_STATUS_*`).
    pub status: u16,
    /// Upstream: `owner`.
    pub owner: Option<CardId>,
    /// Upstream: `active_location`, `active_sequence`: where the handler was when the effect
    /// was last offered (`set_activate_location`).
    pub active_location: u32,
    /// See `active_location`.
    pub active_sequence: u32,
    /// Upstream: `active_type`: the handler's type while the effect is on the chain.
    pub active_type: u32,
    /// Upstream: `active_handler`: the Xyz monster a chained effect's handler was attached to when it was put on the chain.
    pub active_handler: Option<CardId>,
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
            condition: 0,
            cost: 0,
            target: 0,
            operation: 0,
            value: 0,
            id: 0,
            initial_id: 0,
            handler: None,
            card_type: 0,
            label_object: 0,
            count_limit: 0,
            count_limit_max: 0,
            count_code: 0,
            count_flag: 0,
            count_hopt_index: 0,
            reset_flag: 0,
            reset_count: 0,
            copy_id: 0,
            label: Vec::new(),
            status: 0,
            owner,
            active_location: 0,
            active_sequence: 0,
            active_type: 0,
            active_handler: None,
            lua: ObjHandle::default(),
        }
    }
}

fn duel<'a>(cx: &'a mut Cx<'_>) -> Result<&'a mut crate::api::Duel, ScriptError> {
    cx.context::<DuelHandle>()
        .map(DuelHandle::duel)
        .ok_or_else(|| ScriptError::new("no duel"))
}

fn effect<'a>(cx: &'a mut Cx<'_>, id: EffectId) -> Result<&'a mut EffectData, ScriptError> {
    duel(cx)?
        .effect_mut(id)
        .ok_or_else(|| ScriptError::new("Attempting to access deleted object."))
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

/// `Effect.GlobalEffect()`: an effect owned by the temporary card, belonging to player 0.
fn global_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let temp = match duel(cx)?.temp_card() {
        Some(id) => id,
        None => {
            let next = duel(cx)?.next_card_id();
            let card_handle = cx.register_object(ObjKind::Card, next.0, false);
            duel(cx)?.add_temp_card(card_handle)
        }
    };
    let id = duel(cx)?.new_effect(temp);
    let handle = cx.register_object(ObjKind::Effect, id.0, false);
    let e = effect(cx, id)?;
    e.effect_owner = 0;
    e.lua = handle.clone();
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// `Effect:CheckCountLimit(player)`.
fn check_count_limit(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 2)?;
    effect(cx, id)?;
    let ok = duel(cx)?.effect_check_count(id, player);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Effect:UseCountLimit(player[, count = 1[, oath_only = false]])`, and `RestoreCountLimit`.
fn use_count(cx: &mut Cx<'_>, restore: bool) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 2)?;
    let count = <Option<u32>>::from_lua(cx, 3)?.unwrap_or(1);
    let oath_only = <Option<bool>>::from_lua(cx, 4)?.unwrap_or(false);
    effect(cx, id)?;
    duel(cx)?.effect_use_count(id, player, count, oath_only, restore);
    Ok(Flow::Return)
}

fn use_count_limit(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use_count(cx, false)
}

fn restore_count_limit(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    use_count(cx, true)
}

/// `Effect:Reset()`: takes the effect off the field or its card.
fn reset_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    effect(cx, id)?;
    duel(cx)?.reset_effect_object(id);
    Ok(Flow::Return)
}

/// `Effect:Clone()`: a copy that is not registered on any card; function references are
/// duplicated so both effects own theirs.
fn clone_effect(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let (_, handle) = clone_effect_object(cx, id)?;
    cx.push_object(&handle);
    Ok(Flow::Return)
}

/// Upstream: `effect::clone`. The `majestic` variant only differs in sharing the label object, which a fresh reference
/// is indistinguishable from.
pub(super) fn clone_effect_object(
    cx: &mut Cx<'_>,
    id: EffectId,
) -> Result<(EffectId, crate::script::lua::ObjHandle), ScriptError> {
    let src = effect(cx, id)?.clone();
    let owner = src
        .owner
        .ok_or_else(|| ScriptError::new("Effect has no owner."))?;
    let new_id = duel(cx)?.new_effect(owner);
    let handle = cx.register_object(ObjKind::Effect, new_id.0, false);
    let condition = cx.clone_ref(src.condition);
    let cost = cx.clone_ref(src.cost);
    let target = cx.clone_ref(src.target);
    let operation = cx.clone_ref(src.operation);
    let label_object = cx.clone_ref(src.label_object);
    let value = if src.flag[0] & FLAG_FUNC_VALUE != 0 {
        cx.clone_ref(src.value)
    } else {
        src.value
    };
    let e = effect(cx, new_id)?;
    *e = EffectData {
        handler: None,
        lua: handle.clone(),
        condition,
        cost,
        target,
        operation,
        label_object,
        value,
        ..src
    };
    Ok((new_id, handle))
}

/// `Effect:SetCountLimit(count, code = 0 | {code, hopt_index}, flag = 0)`.
fn set_count_limit(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    const DUEL: u8 = 0x2;
    const SINGLE: u8 = 0x4;
    const CHAIN: u8 = 0x8;
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let count = u8::from_lua(cx, 2)?;
    if count == 0 {
        return Err(ScriptError::new("The count must not be 0"));
    }
    let (code, hopt) = if cx.is_table(3) {
        // A missing code element reads as 0 here, where upstream would raise a type error.
        let code = cx.table_integer(3, 1).unwrap_or(0) as u32;
        let hopt = if code != 0 {
            cx.table_integer(3, 2).unwrap_or(0) as u8
        } else {
            0
        };
        (code, hopt)
    } else {
        (<Option<u32>>::from_lua(cx, 3)?.unwrap_or(0), 0)
    };
    let mut flag = <Option<u8>>::from_lua(cx, 4)?.unwrap_or(0);
    if flag & CHAIN != 0 && code == 0 {
        flag |= SINGLE;
    }
    if flag & (DUEL | CHAIN) == (DUEL | CHAIN) {
        return Err(ScriptError::new(
            "Cannot use EFFECT_COUNT_CODE_DUEL together with EFFECT_COUNT_CODE_CHAIN",
        ));
    }
    if flag & DUEL != 0 && code == 0 {
        return Err(ScriptError::new(
            "EFFECT_COUNT_CODE_DUEL must have an associated code",
        ));
    }
    let e = effect(cx, id)?;
    e.flag[0] |= 0x0004;
    e.count_limit = count;
    e.count_limit_max = count;
    e.count_code = code;
    e.count_flag = flag;
    e.count_hopt_index = hopt;
    Ok(Flow::Return)
}

/// `Effect:SetReset(flags, count = 1)`: phase resets apply to both turns unless one is named.
fn set_reset(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    const SELF_TURN: u32 = 0x1000_0000;
    const OPPO_TURN: u32 = 0x2000_0000;
    const PHASE: u32 = 0x4000_0000;
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let mut v = u32::from_lua(cx, 2)?;
    let c = <Option<u16>>::from_lua(cx, 3)?.unwrap_or(0).max(1);
    if v & PHASE != 0 && v & (SELF_TURN | OPPO_TURN) == 0 {
        v |= SELF_TURN | OPPO_TURN;
    }
    let e = effect(cx, id)?;
    e.reset_flag = v;
    e.reset_count = c;
    Ok(Flow::Return)
}

/// `Effect:GetCountLimit()`: remaining, maximum, code, flag and hopt index.
fn get_count_limit(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let e = effect(cx, id)?;
    let v = [
        i64::from(e.count_limit),
        i64::from(e.count_limit_max),
        i64::from(e.count_code),
        i64::from(e.count_flag),
        i64::from(e.count_hopt_index),
    ];
    for x in v {
        cx.push_integer(x);
    }
    Ok(Flow::Return)
}

/// `Effect:GetReset()`.
fn get_reset(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let e = effect(cx, id)?;
    let (f, c) = (i64::from(e.reset_flag), i64::from(e.reset_count));
    cx.push_integer(f);
    cx.push_integer(c);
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
    let (player, s, o) = (
        u8::from_lua(cx, 2)?,
        u16::from_lua(cx, 3)?,
        u16::from_lua(cx, 4)?,
    );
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
    if v & t(c::EFFECT_TYPE_ACTIVATE
        | c::EFFECT_TYPE_IGNITION
        | c::EFFECT_TYPE_QUICK_O
        | c::EFFECT_TYPE_QUICK_F)
        != 0
    {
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
getter!(get_type, |e| e.kind);

/// `Effect:GetTargetRange()`: the self range and the opponent range (two results).
fn get_target_range(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let e = effect(cx, id)?;
    let (s, o) = (i64::from(e.s_range), i64::from(e.o_range));
    cx.push_integer(s);
    cx.push_integer(o);
    Ok(Flow::Return)
}

/// `Effect:GetProperty()`: both property words (two results).
fn get_property(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let e = effect(cx, id)?;
    let (a, b) = (i64::from(e.flag[0]), i64::from(e.flag[1]));
    cx.push_integer(a);
    cx.push_integer(b);
    Ok(Flow::Return)
}

/// `Effect:GetOwner()`.
fn get_owner(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    effect(cx, id)?;
    let owner = duel(cx)?.effect_owner_card(id);
    match owner {
        Some(card) => {
            let h = duel(cx)?.card_handle(card);
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    Ok(Flow::Return)
}

/// A function-valued setter: the argument must be a function (`required`) or may be anything
/// (a non-function clears the field, like `lua_get<function>` returning 0).
macro_rules! function_setter {
    ($name:ident, $field:ident, $required:expr) => {
        fn $name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let id = EffectId::from_lua(cx, 1)?;
            cx.check_count(2)?;
            if $required && !cx.is_function(2) {
                return Err(cx.param_error_for(2, "Function"));
            }
            let new = cx.function_ref(2).unwrap_or(0);
            let old = std::mem::replace(&mut effect(cx, id)?.$field, new);
            cx.release_ref(old);
            Ok(Flow::Return)
        }
    };
}

function_setter!(set_condition, condition, true);
function_setter!(set_target, target, true);
function_setter!(set_cost, cost, true);
function_setter!(set_operation, operation, false);

/// `Effect:SetValue(value)`: a function, a boolean or an integer.
fn set_value(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let (old, was_function) = {
        let e = effect(cx, id)?;
        (e.value, e.flag[0] & FLAG_FUNC_VALUE != 0)
    };
    if old != 0 && was_function {
        cx.release_ref(old);
    }
    let (value, function) = if let Some(r) = cx.function_ref(2) {
        (r, true)
    } else if cx.is_boolean(2) {
        (i32::from(cx.boolean(2)?), false)
    } else {
        let v = i64::from_lua(cx, 2)?;
        match i32::try_from(v) {
            Ok(v) => (v, false),
            // a number outside 32 bits becomes a function value that returns it
            Err(_) => (cx.constant_function_ref(v), true),
        }
    };
    let e = effect(cx, id)?;
    e.value = value;
    if function {
        e.flag[0] |= FLAG_FUNC_VALUE;
    } else {
        e.flag[0] &= !FLAG_FUNC_VALUE;
    }
    Ok(Flow::Return)
}

/// `Effect:SetOwnerPlayer(player)`: only 0 and 1 are accepted.
fn set_owner_player(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let p = u8::from_lua(cx, 2)?;
    if p <= 1 {
        effect(cx, id)?.effect_owner = p;
    }
    Ok(Flow::Return)
}

/// `Effect:SetLabel(...)`: integers from the arguments, or from a table argument.
fn set_label(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    effect(cx, id)?.label.clear();
    let mut label = Vec::new();
    cx.for_each_table_or_stack(2, |cx| {
        label.push(i64::from_lua(cx, -1)?);
        Ok(())
    })?;
    effect(cx, id)?.label = label;
    Ok(Flow::Return)
}

/// `Effect:GetLabel()`: every label value, or 0 when there is none.
fn get_label(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let label = effect(cx, id)?.label.clone();
    if label.is_empty() {
        cx.push_integer(0);
    }
    for v in label {
        cx.push_integer(v);
    }
    Ok(Flow::Return)
}

/// `Effect:SetLabelObject(obj)`: a card, effect, group or table; nil clears it.
fn set_label_object(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let old = std::mem::take(&mut effect(cx, id)?.label_object);
    cx.release_ref(old);
    if cx.is_nil(2) || cx.arg_count() < 2 {
        return Ok(Flow::Return);
    }
    if cx.object(2).is_none() && !cx.is_table(2) {
        return Err(ScriptError::new(
            "Parameter 2 should be \"Card\" or \"Effect\" or \"Group\" or \"table\".",
        ));
    }
    let r = cx.value_ref(2).unwrap_or(0);
    effect(cx, id)?.label_object = r;
    Ok(Flow::Return)
}

/// `Effect:GetLabelObject()`.
fn get_label_object(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let r = effect(cx, id)?.label_object;
    if r == 0 {
        cx.push_nil();
    } else {
        cx.push_ref_object_or_table(r);
    }
    Ok(Flow::Return)
}

getter!(get_description, |e| e.description as i64);

macro_rules! ref_getter {
    ($name:ident, $field:ident) => {
        fn $name(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
            let id = EffectId::from_lua(cx, 1)?;
            let r = effect(cx, id)?.$field;
            cx.push_ref(r);
            Ok(Flow::Return)
        }
    };
}
ref_getter!(get_condition, condition);
ref_getter!(get_target, target);
ref_getter!(get_cost, cost);
ref_getter!(get_operation, operation);

/// `Effect:GetValue()`: the function when `EFFECT_FLAG_FUNC_VALUE` is set, else the integer.
fn get_value(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let e = effect(cx, id)?;
    let (func, v) = (e.flag[0] & FLAG_FUNC_VALUE != 0, e.value);
    if func {
        cx.push_ref(v);
    } else {
        cx.push_integer(i64::from(v));
    }
    Ok(Flow::Return)
}

getter!(get_category, |e| e.category as i64);
getter!(get_field_id, |e| e.id);

/// `Effect:GetHintTiming()`: both words.
fn get_hint_timing(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let [a, b] = effect(cx, id)?.hint_timing;
    cx.push_integer(i64::from(a));
    cx.push_integer(i64::from(b));
    Ok(Flow::Return)
}

/// `Effect:GetHandler()`: the card the effect is registered on, nil until it is. (Upstream also
/// consults the chain's "real handler", which does not exist until chains are ported.)
fn get_handler(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    effect(cx, id)?;
    match duel(cx)?.effect_handler_card(id) {
        Some(card) => {
            let h = duel(cx)?.card_handle(card);
            cx.push_object(&h);
        }
        None => cx.push_nil(),
    }
    Ok(Flow::Return)
}

/// The controller of a card as a player number (PLAYER_NONE when unplaced).
fn controller_of(cx: &mut Cx<'_>, card: Option<crate::ids::CardId>) -> Result<i64, ScriptError> {
    let c = card.and_then(|c| {
        duel(cx)
            .ok()
            .and_then(|d| d.card(c))
            .and_then(|c| c.controller)
    });
    Ok(c.map_or(2, |p| i64::from(p.id())))
}

/// `Effect:GetOwnerPlayer()`.
fn get_owner_player(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let e = effect(cx, id)?;
    let (eo, owner) = (e.effect_owner, e.owner);
    let v = if eo == 2 {
        controller_of(cx, owner)?
    } else {
        i64::from(eo)
    };
    cx.push_integer(v);
    Ok(Flow::Return)
}

/// `Effect:GetHandlerPlayer()`.
fn get_handler_player(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    effect(cx, id)?;
    let v = duel(cx)?.script_effect_handler_player(id);
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}

/// `Effect:IsActivatable(player[, neglect_loc, neglect_target])`.
fn is_activatable(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let player = u8::from_lua(cx, 2)?;
    let flag = |cx: &mut Cx<'_>, i: i32| -> Result<bool, ScriptError> {
        if cx.arg_count() >= i && !cx.is_nil(i) {
            bool::from_lua(cx, i)
        } else {
            Ok(false)
        }
    };
    let (loc, target) = (flag(cx, 3)?, flag(cx, 4)?);
    let ok = cx
        .context::<DuelHandle>()
        .map(DuelHandle::duel)
        .ok_or_else(|| ScriptError::new("no duel"))?
        .effect_activatable_lua(id, player, loc, target);
    cx.push_boolean(ok);
    Ok(Flow::Return)
}

/// `Effect:IsActivated()`.
fn is_activated(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let k = effect(cx, id)?.kind;
    cx.push_boolean(k & 0x7f0 != 0);
    Ok(Flow::Return)
}

/// `Effect:GetActivateLocation()`.
fn get_activate_location(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let v = effect(cx, id)?.active_location;
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}

/// `Effect:GetActivateSequence()`.
fn get_activate_sequence(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let v = effect(cx, id)?.active_sequence;
    cx.push_integer(i64::from(v));
    Ok(Flow::Return)
}

/// `Effect:GetActiveType()`.
fn get_active_type(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    let t = duel(cx)?.effect_active_type(id);
    cx.push_integer(i64::from(t));
    Ok(Flow::Return)
}

/// `Effect:IsActiveType(mask)`.
fn is_active_type(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let mask = u32::from_lua(cx, 2)?;
    let t = duel(cx)?.effect_active_type(id);
    cx.push_boolean(t & mask != 0);
    Ok(Flow::Return)
}

/// `Effect:IsHasProperty(flag1, flag2 = 0)`.
fn is_has_property(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let f1 = u32::from_lua(cx, 2)?;
    let f2 = <Option<u32>>::from_lua(cx, 3)?.unwrap_or(0);
    let e = effect(cx, id)?;
    let r = (f1 == 0 || e.flag[0] & f1 != 0) && (f2 == 0 || e.flag[1] & f2 != 0);
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// `Effect:IsHasCategory(mask)`.
fn is_has_category(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let m = u64::from_lua(cx, 2)?;
    let r = effect(cx, id)?.category & m != 0;
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// `Effect:IsHasType(mask)`.
fn is_has_type(cx: &mut Cx<'_>) -> Result<Flow, ScriptError> {
    let id = EffectId::from_lua(cx, 1)?;
    cx.check_count(2)?;
    let m = u16::from_lua(cx, 2)?;
    let r = effect(cx, id)?.kind & m != 0;
    cx.push_boolean(r);
    Ok(Flow::Return)
}

/// Registers the `Effect` table (the functions ported so far).
pub fn register(state: &mut State) {
    state.register_library("Effect", &super::refs::EFFECT);
    state.register_library(
        "Effect",
        &[
            ("CreateEffect", create_effect),
            ("GlobalEffect", global_effect),
            ("Reset", reset_effect),
            ("CheckCountLimit", check_count_limit),
            ("UseCountLimit", use_count_limit),
            ("RestoreCountLimit", restore_count_limit),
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
            ("SetCondition", set_condition),
            ("SetTarget", set_target),
            ("SetCost", set_cost),
            ("SetOperation", set_operation),
            ("SetValue", set_value),
            ("SetOwnerPlayer", set_owner_player),
            ("GetDescription", get_description),
            ("SetLabel", set_label),
            ("GetLabel", get_label),
            ("Clone", clone_effect),
            ("SetCountLimit", set_count_limit),
            ("SetReset", set_reset),
            ("GetCountLimit", get_count_limit),
            ("GetReset", get_reset),
            ("GetCondition", get_condition),
            ("GetTarget", get_target),
            ("GetCost", get_cost),
            ("GetOperation", get_operation),
            ("GetValue", get_value),
            ("GetCategory", get_category),
            ("GetFieldID", get_field_id),
            ("GetHintTiming", get_hint_timing),
            ("GetHandler", get_handler),
            ("GetOwnerPlayer", get_owner_player),
            ("GetHandlerPlayer", get_handler_player),
            ("GetActiveType", get_active_type),
            ("IsActivated", is_activated),
            ("IsActivatable", is_activatable),
            ("GetActivateLocation", get_activate_location),
            ("GetActivateSequence", get_activate_sequence),
            ("IsActiveType", is_active_type),
            ("IsHasProperty", is_has_property),
            ("IsHasCategory", is_has_category),
            ("IsHasType", is_has_type),
            ("SetLabelObject", set_label_object),
            ("GetLabelObject", get_label_object),
        ],
    );
}

/// The effect owner a script-created effect starts with when no reason player is set.
pub const DEFAULT_EFFECT_OWNER: u8 = PLAYER_NONE;
