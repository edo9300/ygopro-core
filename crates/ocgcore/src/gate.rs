//! The effect-support gate: which registered effect shapes the processor models. `Duel::effect_is_supported` judges one effect;
//! a shape the processor does not model is refused (the processor stops) instead of silently diverging from the C++ core.
//!
//! One method of [`Gate`] per shape, so a new shape is an addition here and not an edit of a 280-line boolean.
//! The verdict is a pure function of the fields in `processor::GateSig` and the handler's card type: a new input needs a `GateSig` word.

use crate::api::Duel;
use crate::chain::eflag;
use crate::ids::EffectId;
use crate::script::effect::EffectData;
use crate::types::constants as c;

/// Events a global continuous effect may listen to: each is raised at every site of the units this core
/// runs. See the raise-site map in `PORT_STATUS.md`.
/// Events raised on the card itself by a ported operation (`raise_single_event`), whose card triggers run.
const SINGLE_TRIGGER_EVENTS: [u64; 47] = [
    c::EVENT_PRE_BATTLE_DAMAGE,
    c::EVENT_PREDRAW,
    c::EVENT_EQUIP,
    c::EVENT_ADJUST,
    c::EVENT_CHAIN_DISABLED,
    c::EVENT_CHAIN_NEGATED,
    c::EVENT_BECOME_TARGET,
    c::EVENT_DESTROY,
    c::EVENT_BATTLE_CONFIRM,
    c::EVENT_DAMAGE,
    c::EVENT_RECOVER,
    c::EVENT_BE_MATERIAL,
    c::EVENT_BE_PRE_MATERIAL,
    c::EVENT_BATTLED,
    c::EVENT_BATTLE_DESTROYING,
    c::EVENT_CHANGE_POS,
    c::EVENT_BATTLE_START,
    c::EVENT_FLIP,
    c::EVENT_RELEASE,
    c::EVENT_DAMAGE_STEP_END,
    c::EVENT_BE_BATTLE_TARGET,
    c::EVENT_CHAINING,
    c::EVENT_CHAIN_SOLVED,
    c::EVENT_ATTACK_ANNOUNCE,
    c::EVENT_BATTLE_DAMAGE,
    c::EVENT_DRAW,
    c::EVENT_LEAVE_FIELD_P,
    c::EVENT_BATTLE_DESTROYED,
    c::EVENT_SUMMON_SUCCESS,
    c::EVENT_FLIP_SUMMON_SUCCESS,
    c::EVENT_SPSUMMON_SUCCESS,
    c::EVENT_TO_GRAVE,
    c::EVENT_LEAVE_FIELD,
    c::EVENT_MOVE,
    c::EVENT_DESTROYED,
    c::EVENT_REMOVE,
    c::EVENT_TO_HAND,
    c::EVENT_TO_DECK,
    c::EVENT_CONTROL_CHANGED,
    c::EVENT_PRE_DAMAGE_CALCULATE,
    // slice T3: EVENT_DISCARD, EVENT_LEAVE_GRAVE, EVENT_TOHAND_CONFIRM, EVENT_CONFIRM, EVENT_LEVEL_UP, EVENT_DETACH_MATERIAL, EVENT_SSET
    c::EVENT_DISCARD,
    c::EVENT_LEAVE_GRAVE,
    c::EVENT_TOHAND_CONFIRM,
    c::EVENT_CONFIRM,
    c::EVENT_LEVEL_UP,
    c::EVENT_DETACH_MATERIAL,
    c::EVENT_SSET,
];

const CONTINUOUS_EVENTS: [u64; 65] = [
    c::EVENT_PRE_BATTLE_DAMAGE,
    c::EVENT_PREDRAW,
    c::EVENT_EQUIP,
    c::EVENT_ADJUST,
    c::EVENT_CHAIN_DISABLED,
    c::EVENT_CHAIN_NEGATED,
    c::EVENT_BECOME_TARGET,
    c::EVENT_BE_MATERIAL,
    c::EVENT_DESTROY,
    c::EVENT_PAY_LPCOST,
    c::EVENT_LEAVE_FIELD,
    c::EVENT_BATTLE_DESTROYING,
    c::EVENT_BATTLE_START,
    c::EVENT_FLIP,
    c::EVENT_RELEASE,
    c::EVENT_DAMAGE_STEP_END,
    c::EVENT_TOSS_COIN,
    c::EVENT_DRAW,
    c::EVENT_TO_HAND,
    c::EVENT_REMOVE,
    c::EVENT_LEAVE_FIELD_P,
    c::EVENT_BATTLE_DESTROYED,
    c::EVENT_TURN_END,
    c::EVENT_FLIP_SUMMON_SUCCESS,
    c::EVENT_FLIP_SUMMON,
    c::EVENT_SPSUMMON,
    c::EVENT_FLIP_SUMMON_NEGATED,
    c::EVENT_SPSUMMON_NEGATED,
    c::EVENT_PRE_DAMAGE_CALCULATE,
    c::EVENT_TO_GRAVE,
    c::EVENT_DESTROYED,
    c::EVENT_BATTLED,
    c::EVENT_SUMMON_NEGATED,
    c::EVENT_CONTROL_CHANGED,
    c::EVENT_ATTACK_ANNOUNCE,
    c::EVENT_BE_BATTLE_TARGET,
    c::EVENT_ATTACK_DISABLED,
    c::EVENT_STARTUP,
    c::EVENT_CHAINING,
    c::EVENT_CHAIN_ACTIVATING,
    c::EVENT_CHAIN_SOLVING,
    c::EVENT_CHAIN_SOLVED,
    c::EVENT_CHAIN_END,
    c::EVENT_DISCARD,
    c::EVENT_SUMMON,
    c::EVENT_SUMMON_SUCCESS,
    c::EVENT_MSET,
    c::EVENT_SSET,
    c::EVENT_CHANGE_POS,
    c::EVENT_DAMAGE,
    c::EVENT_BATTLE_DAMAGE,
    c::EVENT_RECOVER,
    // no ported unit raises it yet; `SpecialSummon` must wire it when ported
    c::EVENT_SPSUMMON_SUCCESS,
    // slice T3: EVENT_LEAVE_GRAVE, EVENT_TOHAND_CONFIRM, EVENT_CONFIRM, EVENT_MOVE, EVENT_TOSS_DICE, EVENT_TOSS_COIN_NEGATE, EVENT_TOSS_DICE_NEGATE, EVENT_LEVEL_UP, EVENT_DETACH_MATERIAL, EVENT_TO_DECK, EVENT_BE_PRE_MATERIAL
    c::EVENT_LEAVE_GRAVE,
    c::EVENT_TOHAND_CONFIRM,
    c::EVENT_CONFIRM,
    c::EVENT_MOVE,
    c::EVENT_TOSS_DICE,
    c::EVENT_TOSS_COIN_NEGATE,
    c::EVENT_TOSS_DICE_NEGATE,
    c::EVENT_LEVEL_UP,
    c::EVENT_DETACH_MATERIAL,
    c::EVENT_TO_DECK,
    c::EVENT_BE_PRE_MATERIAL,
    // gate P3: raised by `Duel.BreakEffect` (`break_effect` + `process_instant_event`); `process_trigger` skips it (processor.cpp:1218)
    c::EVENT_BREAK_EFFECT,
];

/// Continuous events whose listeners may have a Deck or Extra Deck range: the Special Summon raise reaches a continuous effect
/// whatever the location of its handler (`process_instant_event` -> `effect::is_activateable` -> `in_range`), verified against the oracle.
/// The start of the duel (Skill cards) and a destruction (Dark Paladin - Wave-Motion) are raised the same way.
const DECK_RANGE_CONTINUOUS_EVENTS: [u64; 3] = [
    c::EVENT_SPSUMMON_SUCCESS,
    c::EVENT_STARTUP,
    c::EVENT_DESTROYED,
];

/// Codes that are a card id (a script's own marker): the core reads none of them. The ids of the Skill cards start at 300,000,000.
const CARD_ID_CODES: std::ops::Range<u64> = 0x10_0000..0x2000_0000;

/// `TYPE_SKILL` of the card scripts (`constant.lua`); upstream has no name for it.
const TYPE_SKILL: u64 = 0x0800_0000;

/// Events upstream raises with `raise_event` alone, never `raise_single_event`: a single continuous effect of a card may be
/// registered for them (Soul Crossing, Turbo-Tainted Hot Rod GT19) and is inert.
const GROUP_ONLY_EVENTS: [u64; 2] = [c::EVENT_MSET, c::EVENT_SPSUMMON_NEGATED];

/// `EVENT_PHASE_START + phase` and `EVENT_PHASE + phase` for any phase bit: upstream raises the start events of the six main
/// phases (`Turn`) and `EVENT_PHASE` from `PhaseEvent` of Draw, Standby, Battle Start, Battle and End only; the other codes
/// (`EVENT_PHASE + PHASE_MAIN1` = 4100, `EVENT_PHASE + PHASE_MAIN2` = 4608, ...) are never raised, so an effect on them is inert.
fn phase_event_code(code: u64) -> bool {
    let (base, phase) = (code & 0xffff_f000, code & 0x0fff);
    (base == c::EVENT_PHASE_START || base == c::EVENT_PHASE) && phase != 0
}

/// Slice T3 auras: `EFFECT_SET_SUMMON_COUNT_LIMIT` (`get_summon_count_limit`) and `EFFECT_BP_TWICE` (`BattleCommand` / `Turn`).
const T3_AURA_CODES: [u64; 2] = [c::EFFECT_SET_SUMMON_COUNT_LIMIT, c::EFFECT_BP_TWICE];

/// Slice T3: events raised only through the group form of `raise_event` (no single-card raise), listened to by a field trigger.
const T3_FIELD_TRIGGER_EVENTS: [u64; 5] = [
    c::EVENT_TOSS_COIN,
    c::EVENT_TOSS_DICE,
    c::EVENT_TOSS_COIN_NEGATE,
    c::EVENT_TOSS_DICE_NEGATE,
    c::EVENT_TOHAND_CONFIRM,
];

/// Global aura effects whose consumers are all ported or sit behind an unported native.
/// `EFFECT_FORCE_SPSUMMON_POSITION` is read only by the unported special-summon functions;
/// `EFFECT_FORCE_MZONE` (= `EFFECT_MUST_USE_MZONE`) by `forced_zones`, which is ported.
/// Effect codes the upstream core never reads (only scripts do, through `Card.IsHasEffect` / `Duel.IsPlayerAffectedByEffect`):
/// registering one changes nothing in the engine, so the gate treats them like script-defined markers.
const SCRIPT_ONLY_CODES: [u64; 19] = [
    358, // EFFECT_EXTRA_MATERIAL (a script constant the core never reads)
    c::EFFECT_XYZ_MATERIAL,
    c::EFFECT_SYNCHRO_MATERIAL_CUSTOM,
    c::EFFECT_SPIRIT_DONOT_RETURN,
    c::EFFECT_SPIRIT_MAYNOT_RETURN,
    c::EFFECT_NECRO_VALLEY,
    c::EFFECT_NECRO_VALLEY_IM,
    c::EFFECT_SYNCHRO_CHECK,
    c::EFFECT_MUST_BE_SMATERIAL,
    c::EFFECT_MUST_BE_FMATERIAL,
    c::EFFECT_MUST_BE_XMATERIAL,
    c::EFFECT_MUST_BE_LMATERIAL,
    c::EFFECT_NO_EFFECT_DAMAGE,
    c::EFFECT_DISCARD_COST_CHANGE,
    c::EFFECT_HAND_SYNCHRO,
    c::EFFECT_REMOVE_SETCODE,
    c::EFFECT_EXTRA_PENDULUM_SUMMON,
    c::EFFECT_IRON_WALL,
    // gate P3: `EFFECT_HAND_SYNCHRO + EFFECT_SYNCHRO_CHECK`, the code a Synchro-material value function registers on a hand monster
    // (c3096468 and 6 more): the core reads neither constant, only `Card.IsHasEffect` / `Card.GetCardEffect` in `proc_synchro.lua` do
    c::EFFECT_HAND_SYNCHRO + c::EFFECT_SYNCHRO_CHECK,
];

/// Property, stat and procedure codes a global field effect (`Duel.RegisterEffect`) may carry: every one is read through
/// `card_filter_effect` / `card_is_affected_by_effect`, which look at the field's aura effects (`card::filter_effect`).
const GLOBAL_CARD_CODES: [u64; 40] = [
    c::EFFECT_UPDATE_LINK,
    c::EFFECT_CHANGE_LINK,
    c::EFFECT_CHANGE_LINK_FINAL,
    c::EFFECT_ADD_LINKMARKER,
    c::EFFECT_REMOVE_LINKMARKER,
    c::EFFECT_CHANGE_LINKMARKER,
    c::EFFECT_UPDATE_ATTACK,
    c::EFFECT_SET_ATTACK,
    c::EFFECT_SET_ATTACK_FINAL,
    c::EFFECT_UPDATE_DEFENSE,
    c::EFFECT_SET_DEFENSE,
    c::EFFECT_SET_DEFENSE_FINAL,
    c::EFFECT_REVERSE_UPDATE,
    c::EFFECT_SWAP_AD,
    c::EFFECT_SWAP_BASE_AD,
    c::EFFECT_UPDATE_LEVEL,
    c::EFFECT_UPDATE_RANK,
    c::EFFECT_CHANGE_RANK,
    c::EFFECT_CHANGE_LEVEL_FINAL,
    c::EFFECT_CHANGE_RANK_FINAL,
    c::EFFECT_ADD_ATTRIBUTE,
    c::EFFECT_ADD_RACE,
    c::EFFECT_CHANGE_LEVEL,
    c::EFFECT_SET_BASE_ATTACK,
    c::EFFECT_SET_BASE_DEFENSE,
    c::EFFECT_REMOVE_ATTRIBUTE,
    c::EFFECT_CHANGE_ATTRIBUTE,
    c::EFFECT_REMOVE_RACE,
    c::EFFECT_CHANGE_RACE,
    c::EFFECT_ADD_CODE,
    c::EFFECT_REMOVE_CODE,
    c::EFFECT_CHANGE_CODE,
    c::EFFECT_CHANGE_SETCODE,
    c::EFFECT_ADD_TYPE,
    c::EFFECT_REMOVE_TYPE,
    c::EFFECT_CHANGE_TYPE,
    c::EFFECT_PUBLIC,
    c::EFFECT_SET_POSITION,
    c::EFFECT_SUMMON_PROC,
    c::EFFECT_EXTRA_SUMMON_COUNT,
];

/// Slice V3: field-kind (aura) codes whose consumers all read the card or player effect lists (`card_filter_effect`,
/// `card_is_affected_by_effect`, `filter_player_effect`), so the card-owned and the global (`Duel.RegisterEffect`) forms are one shape:
/// the type adders, the summon / set procedure and cost codes, the Normal Summon / Special Summon disable guards, the battle
/// restrictions, the discard / counter / turn-set restrictions, the leave-field redirect, `EFFECT_DEVINE_LIGHT` and the battle-destruction redirect.
const V3_FIELD_CODES: [u64; 32] = [
    c::EFFECT_ADD_TYPE,
    c::EFFECT_REMOVE_TYPE,
    c::EFFECT_CHANGE_TYPE,
    c::EFFECT_SUMMON_COST,
    c::EFFECT_SUMMON_PROC,
    c::EFFECT_LIMIT_SUMMON_PROC,
    c::EFFECT_EXTRA_SET_COUNT,
    c::EFFECT_SET_PROC,
    c::EFFECT_LIMIT_SET_PROC,
    c::EFFECT_MSET_COST,
    c::EFFECT_CANNOT_DISABLE_SUMMON,
    c::EFFECT_CANNOT_DISABLE_SPSUMMON,
    c::EFFECT_IGNORE_BATTLE_TARGET,
    c::EFFECT_MUST_ATTACK,
    c::EFFECT_ONLY_ATTACK_MONSTER,
    c::EFFECT_MUST_ATTACK_MONSTER,
    c::EFFECT_EXTRA_ATTACK_MONSTER,
    c::EFFECT_EXTRA_ATTACK,
    c::EFFECT_ONLY_BE_ATTACKED,
    c::EFFECT_CANNOT_DISCARD_HAND,
    c::EFFECT_CANNOT_DISCARD_DECK,
    c::EFFECT_CANNOT_PLACE_COUNTER,
    c::EFFECT_LEAVE_FIELD_REDIRECT,
    c::EFFECT_CANNOT_TURN_SET,
    c::EFFECT_DEVINE_LIGHT,
    c::EFFECT_BATTLE_DESTROY_REDIRECT,
    c::EFFECT_REMOVE_BRAINWASHING,
    c::EFFECT_CANNOT_DISABLE_FLIP_SUMMON,
    c::EFFECT_SPSUMMON_COST,
    c::EFFECT_SSET_COST,
    // slice Z1: `EFFECT_DECREASE_TRIBUTE_SET` (`get_set_tribute_count`) and `EFFECT_CANNOT_TO_GRAVE_AS_COST` (`card_capable_cost_to`)
    c::EFFECT_DECREASE_TRIBUTE_SET,
    c::EFFECT_CANNOT_TO_GRAVE_AS_COST,
];

/// Slice V3: codes an Equip Spell may grant (`EFFECT_TYPE_EQUIP`): the equipped card reads them through `card_filter_effect`.
const V3_EQUIP_CODES: [u64; 12] = [
    c::EFFECT_BATTLE_DESTROY_REDIRECT,
    c::EFFECT_CANNOT_SELECT_BATTLE_TARGET,
    c::EFFECT_ONLY_BE_ATTACKED,
    c::EFFECT_CANNOT_BE_MATERIAL,
    c::EFFECT_SPIRIT_MAYNOT_RETURN,
    c::EFFECT_CANNOT_BE_BATTLE_TARGET,
    c::EFFECT_CANNOT_DIRECT_ATTACK,
    c::EFFECT_GEMINI_STATUS,
    c::EFFECT_CANNOT_ATTACK_ANNOUNCE,
    c::EFFECT_ATTACK_ALL,
    c::EFFECT_IGNORE_BATTLE_TARGET,
    c::EFFECT_MUST_ATTACK,
];

/// Continuous field effects that decide a coin toss or a dice roll: read by the `TossCoin` and `TossDice` units.
const TOSS_CODES: [u64; 4] = [
    c::EFFECT_TOSS_COIN_REPLACE,
    c::EFFECT_TOSS_DICE_REPLACE,
    c::EFFECT_TOSS_COIN_CHOOSE,
    c::EFFECT_TOSS_DICE_CHOOSE,
];

/// Continuous field effects that replace a cost: `EFFECT_OVERLAY_REMOVE_REPLACE` (`RemoveOverlay`) and `EFFECT_LPCOST_REPLACE` (`PayLPCost`, `check_lp_cost`).
const REPLACE_COST_CODES: [u64; 2] = [c::EFFECT_OVERLAY_REMOVE_REPLACE, c::EFFECT_LPCOST_REPLACE];

const AURA_CODES: [u64; 92] = [
    c::EFFECT_BECOME_LINKED_ZONE,
    c::EFFECT_OPPO_CHOOSES_SPSUMMON_ZONE,
    c::EFFECT_DARKNESS_HIDE,
    c::EFFECT_SPSUMMON_COUNT_LIMIT,
    c::EFFECT_CHAIN_MATERIAL,
    c::EFFECT_CANNOT_TRIGGER,
    c::EFFECT_ADD_SETCODE,
    c::EFFECT_CANNOT_MSET,
    c::EFFECT_CANNOT_DRAW,
    c::EFFECT_TO_HAND_REDIRECT,
    c::EFFECT_TO_DECK_REDIRECT,
    c::EFFECT_TO_GRAVE_REDIRECT,
    c::EFFECT_REMOVE_REDIRECT,
    c::EFFECT_MAX_MZONE,
    c::EFFECT_MAX_SZONE,
    c::EFFECT_DRAW_COUNT,
    c::EFFECT_LPCOST_CHANGE,
    c::EFFECT_DECREASE_TRIBUTE,
    c::EFFECT_REVERSE_DECK,
    c::EFFECT_LEFT_SPSUMMON_COUNT,
    c::EFFECT_SKIP_TURN,
    c::EFFECT_DISABLE_TRAPMONSTER,
    c::EFFECT_CHANGE_ENVIRONMENT,
    c::EFFECT_DIRECT_ATTACK,
    c::EFFECT_CANNOT_DIRECT_ATTACK,
    c::EFFECT_PIERCE,
    c::EFFECT_DISABLE_FIELD,
    c::EFFECT_USE_EXTRA_MZONE,
    c::EFFECT_USE_EXTRA_SZONE,
    c::EFFECT_CANNOT_LOSE_LP,
    c::EFFECT_REVERSE_DAMAGE,
    c::EFFECT_REFLECT_DAMAGE,
    c::EFFECT_CHANGE_DAMAGE,
    c::EFFECT_REVERSE_RECOVER,
    c::EFFECT_ACTIVATE_COST,
    c::EFFECT_EXTRA_SUMMON_COUNT,
    c::EFFECT_CANNOT_SUMMON,
    c::EFFECT_IMMUNE_EFFECT,
    c::EFFECT_DISABLE,
    c::EFFECT_CANNOT_DISABLE,
    c::EFFECT_FORBIDDEN,
    c::EFFECT_AVOID_BATTLE_DAMAGE,
    c::EFFECT_REFLECT_BATTLE_DAMAGE,
    c::EFFECT_ALSO_BATTLE_DAMAGE,
    c::EFFECT_CHANGE_BATTLE_DAMAGE,
    c::EFFECT_NO_BATTLE_DAMAGE,
    c::EFFECT_CHANGE_BATTLE_STAT,
    c::EFFECT_CANNOT_SSET,
    c::EFFECT_CANNOT_INACTIVATE,
    c::EFFECT_CANNOT_DISEFFECT,
    c::EFFECT_CANNOT_CHANGE_POSITION,
    c::EFFECT_CANNOT_CHANGE_POS_E,
    c::EFFECT_CANNOT_FLIP_SUMMON,
    c::EFFECT_CANNOT_BE_EFFECT_TARGET,
    c::EFFECT_CANNOT_SELECT_EFFECT_TARGET,
    c::EFFECT_CANNOT_SPECIAL_SUMMON,
    c::EFFECT_CANNOT_TO_HAND,
    c::EFFECT_CANNOT_TO_GRAVE,
    c::EFFECT_CANNOT_TO_DECK,
    c::EFFECT_CANNOT_REMOVE,
    c::EFFECT_CANNOT_RELEASE,
    c::EFFECT_UNRELEASABLE_SUM,
    c::EFFECT_UNRELEASABLE_NONSUM,
    c::EFFECT_UNRELEASABLE_EFFECT,
    c::EFFECT_TRIBUTE_LIMIT,
    c::EFFECT_INDESTRUCTABLE,
    c::EFFECT_INDESTRUCTABLE_BATTLE,
    c::EFFECT_INDESTRUCTABLE_EFFECT,
    c::EFFECT_INDESTRUCTABLE_COUNT,
    c::EFFECT_DESTROY_SUBSTITUTE,
    c::EFFECT_CANNOT_ACTIVATE,
    c::EFFECT_HAND_LIMIT,
    c::EFFECT_CANNOT_ATTACK,
    c::EFFECT_PATRICIAN_OF_DARKNESS,
    c::EFFECT_ATTACK_COST,
    c::EFFECT_SKIP_M1,
    c::EFFECT_SKIP_M2,
    c::EFFECT_CANNOT_BP,
    c::EFFECT_CANNOT_EP,
    c::EFFECT_BP_FIRST_TURN,
    c::EFFECT_CANNOT_ATTACK_ANNOUNCE,
    c::EFFECT_CANNOT_M2,
    c::EFFECT_SELF_ATTACK,
    c::EFFECT_SKIP_DP,
    c::EFFECT_SKIP_SP,
    c::EFFECT_SKIP_BP,
    c::EFFECT_SKIP_EP,
    c::EFFECT_EXTRA_FUSION_MATERIAL,
    c::EFFECT_FORCE_SPSUMMON_POSITION,
    c::EFFECT_MUST_USE_MZONE,
    c::EFFECT_CANNOT_SELECT_BATTLE_TARGET,
    c::EFFECT_CANNOT_BE_BATTLE_TARGET,
];

/// One effect, as the gate sees it (`kind` is normalised: the transient Activate bit and the Xyz-material bit are removed).
struct Gate<'a> {
    duel: &'a Duel,
    d: &'a EffectData,
    kind: u64,
}

impl<'a> Gate<'a> {
    fn new(duel: &'a Duel, d: &'a EffectData) -> Self {
        let mut kind = u64::from(d.kind);
        // A Continuous Trap's own quick or trigger effect carries a transient `EFFECT_TYPE_ACTIVATE` bit while it is the
        // chain link (AddChain step 5 sets it, chain-solved step 10 clears it): judge the shape without it.
        // An Xyz material's effect (`EFFECT_TYPE_XMATERIAL`) is the same shape as its single / field twin: it is stored on the material,
        // looked up through the Xyz monster's filters, put on the field while attached, and its handler is the Xyz monster.
        if kind & c::EFFECT_TYPE_XMATERIAL != 0 {
            kind &= !c::EFFECT_TYPE_XMATERIAL;
            if kind & c::EFFECT_TYPE_FIELD == 0 {
                kind |= c::EFFECT_TYPE_SINGLE;
            }
        }
        let own_speed = c::EFFECT_TYPE_IGNITION
            | c::EFFECT_TYPE_QUICK_O
            | c::EFFECT_TYPE_QUICK_F
            | c::EFFECT_TYPE_TRIGGER_O
            | c::EFFECT_TYPE_TRIGGER_F;
        if kind & c::EFFECT_TYPE_ACTIVATE != 0 && kind & own_speed != 0 {
            kind &= !c::EFFECT_TYPE_ACTIVATE;
        }
        Gate { duel, d, kind }
    }

    /// A flag effect (`Card.RegisterFlagEffect`) or a hint effect (code 0) only carries a counter, a label, a description and resets.
    fn flag_effect(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && (d.code == 0 || u64::from(d.code) & 0x1000_0000 != 0)
            && d.handler.is_some()
    }

    /// `EFFECT_ADD_SETCODE` on a card is read only by `card_get_set_card` (its previous-setcode snapshot is not ported).
    fn setcode_effect(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_ADD_SETCODE
            && d.handler.is_some()
    }

    /// `EVENT_CUSTOM + n`: raised only by `Duel.RaiseEvent` / `Duel.RaiseSingleEvent`, both ported.
    fn custom_event(&self) -> bool {
        let d = self.d;
        d.code & 0x1000_0000 != 0 && d.code & 0xe000_0000 == 0
    }

    /// slice Z1: a card-id-sized code (`Duel.RaiseEvent(c, id, ...)`) is as inert as a custom event: only the script raises it.
    fn script_event(&self) -> bool {
        let d = self.d;
        self.custom_event() || CARD_ID_CODES.contains(&u64::from(d.code))
    }

    /// A trigger on the card itself (`process_single_event`) for an event whose single-event raise sites are all ported.
    /// Slice V3: `EVENT_ADD_COUNTER + type` (raised on the card by `add_counter`) and `EVENT_REMOVE_COUNTER + type` (raised by the field
    /// `RemoveCounter` unit); `EFFECT_RCOUNTER_REPLACE + type` is read by `RemoveCounter` step 0 and `is_player_can_remove_counter`.
    fn counter_event(&self) -> bool {
        let d = self.d;
        (0x1_0000..0x3_0000).contains(&u64::from(d.code))
    }

    fn rcounter_replace(&self) -> bool {
        let d = self.d;
        (0x3_0000..0x4_0000).contains(&u64::from(d.code))
    }

    fn single_trigger(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        // gate P1: a Flip effect (`EFFECT_TYPE_FLIP`; `Effect:SetType` makes it a forced trigger on `EVENT_FLIP` unless it is optional)
        let flip = if u64::from(d.code) == c::EVENT_FLIP {
            c::EFFECT_TYPE_FLIP
        } else {
            0
        };
        kind & (c::EFFECT_TYPE_TRIGGER_O | c::EFFECT_TYPE_TRIGGER_F | c::EFFECT_TYPE_CONTINUOUS)
            != 0
            && kind
                & !(c::EFFECT_TYPE_SINGLE
                    | c::EFFECT_TYPE_TRIGGER_O
                    | c::EFFECT_TYPE_TRIGGER_F
                    | c::EFFECT_TYPE_CONTINUOUS
                    | c::EFFECT_TYPE_ACTIONS
                    | flip)
                == 0
            && kind & c::EFFECT_TYPE_SINGLE != 0
            && (SINGLE_TRIGGER_EVENTS.contains(&u64::from(d.code))
                || (kind & c::EFFECT_TYPE_CONTINUOUS != 0
                    && GROUP_ONLY_EVENTS.contains(&u64::from(d.code)))
                || self.custom_event()
                || self.counter_event())
            && d.handler.is_some()
    }

    /// The activation-timing and field-residence markers on a card: read by `is_can_be_activated` / `can_activate_effect`
    /// (`EFFECT_TRAP_ACT_IN_HAND`, `EFFECT_QP_ACT_IN_NTPHAND`, the set-turn pair, `EFFECT_BECOME_QUICK`) and by chain resolution (`EFFECT_REMAIN_FIELD`).
    fn timing_marker(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE
            || (kind == c::EFFECT_TYPE_FIELD && u64::from(d.code) != c::EFFECT_REMAIN_FIELD))
            && [
                c::EFFECT_TRAP_ACT_IN_HAND,
                c::EFFECT_QP_ACT_IN_NTPHAND,
                c::EFFECT_TRAP_ACT_IN_SET_TURN,
                c::EFFECT_QP_ACT_IN_SET_TURN,
                c::EFFECT_BECOME_QUICK,
                c::EFFECT_REMAIN_FIELD,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// The mark `Duel.NegateRelatedChain` puts on a card; read only by `is_chain_disabled` and removed by `RESET_CHAIN`.
    fn chain_mark(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_DISABLE_CHAIN
            && d.handler.is_some()
    }

    /// The summon restrictions `Card:EnableReviveLimit` and the script's own `EFFECT_SPSUMMON_CONDITION` add; read only by
    /// `is_summonable_card`, `is_can_be_special_summoned` and the special summon step.
    fn summon_limit(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && [
                c::EFFECT_UNSUMMONABLE_CARD,
                c::EFFECT_REVIVE_LIMIT,
                c::EFFECT_SPSUMMON_CONDITION,
                c::EFFECT_CANNOT_SUMMON,
                c::EFFECT_CANNOT_FLIP_SUMMON,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// The unconditional `EFFECT_SET_CONTROL` with a plain value `field::set_control` adds; read by `refresh_control_status`.
    /// Conditional, function-valued and field-kind (aura) forms are read the same way (`filter_effect`); `card_reset` freezes them on `RESET_TURN_SET`.
    fn control_effect(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE || kind == c::EFFECT_TYPE_FIELD)
            && u64::from(d.code) == c::EFFECT_SET_CONTROL
            && d.handler.is_some()
    }

    /// `Card:EnableCounterPermit` / `SetCounterLimit`: read only by `is_can_add_counter` and `add_counter`.
    fn counter_effect(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && matches!(
                u64::from(d.code) & 0xf_0000,
                c::EFFECT_COUNTER_PERMIT | c::EFFECT_COUNTER_LIMIT
            )
            && d.handler.is_some()
    }

    /// The level overrides for a summon: read only by `get_synchro_level`, `get_ritual_level` and `check_xyz_level`.
    fn level_effect(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE || kind == c::EFFECT_TYPE_FIELD)
            && [
                c::EFFECT_SYNCHRO_LEVEL,
                c::EFFECT_RITUAL_LEVEL,
                c::EFFECT_XYZ_LEVEL,
                c::EFFECT_GEMINI_STATUS,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// The Pendulum scale effects: read only by `get_lscale`/`get_rscale`, which look at a card in the Pendulum Zone.
    fn scale_effect(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && (c::EFFECT_UPDATE_LSCALE..=c::EFFECT_CHANGE_RSCALE).contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// The `EFFECT_UNIQUE_CHECK` marker `Card:SetUniqueOnField` adds: only its removal reads it, and that is refused.
    fn unique_marker(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_UNIQUE_CHECK
            && d.handler.is_some()
    }

    /// `EFFECT_EQUIP_LIMIT`/`EFFECT_UNION_LIMIT` on a card: read only by `Card:CheckEquipTarget`/`CheckUnionTarget` (equipping is unported).
    fn equip_limit(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && ([
                c::EFFECT_EQUIP_LIMIT,
                c::EFFECT_UNION_LIMIT,
                89_785_779,
                89_785_779 + c::EFFECT_EQUIP_LIMIT,
            ])
            .contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// The type-changing single effect `Duel.Equip` gives a non-equip card: read by `card_get_type`.
    fn equip_type(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && [c::EFFECT_ADD_TYPE, c::EFFECT_CHANGE_TYPE].contains(&u64::from(d.code))
            && d.handler.is_some()
            && d.condition == 0
            && d.operation == 0
            && d.flag[0] & 0x400 != 0
            && d.flag[0] & 0x2 == 0
    }

    /// The marker `Duel.NegateAttack` adds to the attacker: read by the battle command, which resets it.
    fn attack_disabled(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_ATTACK_DISABLED
            && d.handler.is_some()
    }

    /// The `EFFECT_CANNOT_BE_*_MATERIAL` restrictions and `EFFECT_MATERIAL_CHECK` on a card: read by `card_can_be_material` and `card_set_material`.
    fn material_marker(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE || kind == c::EFFECT_TYPE_FIELD)
            && [
                c::EFFECT_CANNOT_BE_FUSION_MATERIAL,
                c::EFFECT_CANNOT_BE_SYNCHRO_MATERIAL,
                c::EFFECT_CANNOT_BE_XYZ_MATERIAL,
                c::EFFECT_CANNOT_BE_LINK_MATERIAL,
                c::EFFECT_CANNOT_BE_MATERIAL,
                c::EFFECT_MATERIAL_CHECK,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// `EFFECT_SELF_DESTROY` on a card: read only by `adjust_self_destroy_set` (`is_affected_by_effect`, which also reads the
    /// `EFFECT_TYPE_EQUIP` effects of the cards equipped to the card: Explossum).
    fn self_destroy(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE
            || kind == c::EFFECT_TYPE_FIELD
            || kind == c::EFFECT_TYPE_EQUIP)
            && [c::EFFECT_SELF_DESTROY, c::EFFECT_SELF_TOGRAVE].contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// `EFFECT_SPSUMMON_COST` on a card: read by the summon units and `check_spsummon_cost_condition`.
    fn spsummon_cost(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_SPSUMMON_COST
            && d.handler.is_some()
    }

    /// `EFFECT_FLIPSUMMON_COST` / `EFFECT_SUMMON_COST` on a card: read by `is_can_be_flip_summoned`, `is_can_be_summoned` and the (flip) summon units.
    fn flipsummon_cost(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && [c::EFFECT_FLIPSUMMON_COST, c::EFFECT_SUMMON_COST].contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// `EFFECT_FUSION_MATERIAL` on a card: only its condition is read (`fusion_check`, `fusion_filter_valid`), and the operation by `SelectFusion`.
    fn fusion_material(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_FUSION_MATERIAL
            && d.handler.is_some()
    }

    /// A special summon procedure on a card (`EFFECT_SPSUMMON_PROC`, not the group form): read by `card_filter_spsummon_procedure`.
    fn spsummon_proc(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_FIELD
            && [c::EFFECT_SPSUMMON_PROC, c::EFFECT_SPSUMMON_PROC_G].contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// A Normal Summon procedure on a card (`EFFECT_SUMMON_PROC`): read by `card_filter_summon_procedure` and `SummonRule`
    /// (`EFFECT_LIMIT_SUMMON_PROC` replaces the ordinary Summon in `card_filter_summon_procedure`).
    fn summon_proc(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE || kind == c::EFFECT_TYPE_FIELD)
            && [
                c::EFFECT_SUMMON_PROC,
                c::EFFECT_LIMIT_SUMMON_PROC,
                c::EFFECT_EXTRA_SUMMON_COUNT,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// The Set procedures (`EFFECT_SET_PROC`, `EFFECT_LIMIT_SET_PROC`), the extra Set count and `EFFECT_MSET_COST`: read by
    /// `card_filter_set_procedure`, `card_check_set_procedure`, `card_is_setable_mzone` and the `MonsterSet` unit.
    fn set_proc(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE || kind == c::EFFECT_TYPE_FIELD)
            && [
                c::EFFECT_SET_PROC,
                c::EFFECT_LIMIT_SET_PROC,
                c::EFFECT_EXTRA_SET_COUNT,
                c::EFFECT_MSET_COST,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// The plain-value monster properties `Card:AddMonsterAttribute` adds: read only by `card_props`.
    fn monster_props(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE
            || kind == c::EFFECT_TYPE_FIELD
            || kind == c::EFFECT_TYPE_EQUIP)
            && [
                c::EFFECT_ADD_ATTRIBUTE,
                c::EFFECT_ADD_RACE,
                c::EFFECT_CHANGE_LEVEL,
                c::EFFECT_SET_BASE_ATTACK,
                c::EFFECT_SET_BASE_DEFENSE,
                c::EFFECT_REMOVE_ATTRIBUTE,
                c::EFFECT_CHANGE_ATTRIBUTE,
                c::EFFECT_REMOVE_RACE,
                c::EFFECT_CHANGE_RACE,
                c::EFFECT_ADD_CODE,
                c::EFFECT_REMOVE_CODE,
                c::EFFECT_CHANGE_CODE,
                c::EFFECT_CHANGE_SETCODE,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
            && d.operation == 0
    }

    /// `EFFECT_PRE_MONSTER`: the card becomes a monster when it reaches the Monster Zone (`MoveToField` step 2); a Trap Monster
    /// also takes the Spell/Trap Zone of that sequence (`refresh_location_info`).
    fn pre_monster(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_PRE_MONSTER
            && d.handler.is_some()
            && d.condition == 0
            && d.operation == 0
            && d.flag[0] & 0x2 == 0
    }

    /// `EFFECT_DISABLE_TRAPMONSTER` on a card: read only by `Adjust` (`TrapMonsterAdjust`) through `card_is_affected_by_effect`.
    fn disable_trapmonster(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_DISABLE_TRAPMONSTER
            && d.handler.is_some()
            && d.operation == 0
            && d.flag[0] & 0x2 == 0
    }

    /// A summon-conditional property effect (it carries an operation): read only by the summon-context getters of `card_props`.
    fn summon_property(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE || kind == c::EFFECT_TYPE_FIELD)
            && [
                c::EFFECT_ADD_TYPE,
                c::EFFECT_REMOVE_TYPE,
                c::EFFECT_CHANGE_TYPE,
                c::EFFECT_ADD_ATTRIBUTE,
                c::EFFECT_REMOVE_ATTRIBUTE,
                c::EFFECT_CHANGE_ATTRIBUTE,
                c::EFFECT_ADD_RACE,
                c::EFFECT_REMOVE_RACE,
                c::EFFECT_CHANGE_RACE,
                c::EFFECT_ADD_CODE,
                c::EFFECT_REMOVE_CODE,
                c::EFFECT_CHANGE_CODE,
                c::EFFECT_ADD_SETCODE,
                c::EFFECT_CHANGE_SETCODE,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
            && d.operation != 0
            && d.condition == 0
    }

    /// The single effects `get_attack_target` and the battle command read.
    fn battle_restriction(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE
            || (kind == c::EFFECT_TYPE_EQUIP
                && [
                    c::EFFECT_EXTRA_ATTACK,
                    c::EFFECT_EXTRA_ATTACK_MONSTER,
                    c::EFFECT_ATTACK_ALL,
                    c::EFFECT_DIRECT_ATTACK,
                ]
                .contains(&u64::from(d.code)))
            || (kind == c::EFFECT_TYPE_FIELD
                && [
                    c::EFFECT_CANNOT_SELECT_BATTLE_TARGET,
                    c::EFFECT_CANNOT_BE_BATTLE_TARGET,
                    c::EFFECT_CANNOT_DIRECT_ATTACK,
                    c::EFFECT_DIRECT_ATTACK,
                    c::EFFECT_BATTLE_DESTROY_REDIRECT,
                    c::EFFECT_MUST_ATTACK,
                    c::EFFECT_MUST_ATTACK_MONSTER,
                    c::EFFECT_ONLY_ATTACK_MONSTER,
                    c::EFFECT_EXTRA_ATTACK_MONSTER,
                    c::EFFECT_EXTRA_ATTACK,
                    c::EFFECT_ONLY_BE_ATTACKED,
                    c::EFFECT_IGNORE_BATTLE_TARGET,
                    c::EFFECT_FIRST_ATTACK,
                ]
                .contains(&u64::from(d.code))))
            && [
                c::EFFECT_ONLY_BE_ATTACKED,
                c::EFFECT_ONLY_ATTACK_MONSTER,
                c::EFFECT_MUST_ATTACK_MONSTER,
                c::EFFECT_EXTRA_ATTACK,
                c::EFFECT_EXTRA_ATTACK_MONSTER,
                c::EFFECT_ATTACK_ALL,
                c::EFFECT_DIRECT_ATTACK,
                c::EFFECT_CANNOT_DIRECT_ATTACK,
                c::EFFECT_IGNORE_BATTLE_TARGET,
                c::EFFECT_CANNOT_BE_BATTLE_TARGET,
                c::EFFECT_CANNOT_SELECT_BATTLE_TARGET,
                c::EFFECT_FIRST_ATTACK,
                c::EFFECT_MUST_ATTACK,
                c::EFFECT_BATTLE_DESTROY_REDIRECT,
                c::EFFECT_CANNOT_ATTACK,
                c::EFFECT_MATCH_KILL,
                c::EFFECT_CANNOT_ATTACK_ANNOUNCE,
                // read by `card_is_capable_attack(_announce)` and the Adjust attack-cancel step
                c::EFFECT_UNSTOPPABLE_ATTACK,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// A field aura on a card whose consumers are ported: the hand limit (end phase) and `EFFECT_CANNOT_ATTACK` (`card_is_capable_attack`).
    fn card_aura(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_FIELD || (kind == c::EFFECT_TYPE_EQUIP && u64::from(d.code) == c::EFFECT_CANNOT_ATTACK)) && [c::EFFECT_DISABLE_TRAPMONSTER, c::EFFECT_CHANGE_ENVIRONMENT, c::EFFECT_HAND_LIMIT, c::EFFECT_CANNOT_ATTACK, c::EFFECT_CANNOT_ACTIVATE, c::EFFECT_ACTIVATE_COST, c::EFFECT_DISABLE_FIELD, c::EFFECT_USE_EXTRA_MZONE, c::EFFECT_USE_EXTRA_SZONE, c::EFFECT_CANNOT_LOSE_LP, c::EFFECT_REVERSE_DAMAGE, c::EFFECT_REFLECT_DAMAGE, c::EFFECT_CHANGE_DAMAGE, c::EFFECT_REVERSE_RECOVER, c::EFFECT_CANNOT_SPECIAL_SUMMON, c::EFFECT_CANNOT_RELEASE, c::EFFECT_CANNOT_TO_HAND, c::EFFECT_CANNOT_TO_GRAVE, c::EFFECT_CANNOT_TO_DECK, c::EFFECT_CANNOT_REMOVE, c::EFFECT_CANNOT_TRIGGER, c::EFFECT_CANNOT_SUMMON, c::EFFECT_CANNOT_ATTACK_ANNOUNCE].contains(&u64::from(d.code)) && d.handler.is_some()
            // every global aura's consumer looks the player / card effects up through the generic field lookups, so the card-owned form is the same shape
            || (kind == c::EFFECT_TYPE_FIELD && (AURA_CODES.contains(&u64::from(d.code)) || T3_AURA_CODES.contains(&u64::from(d.code)) || V3_FIELD_CODES.contains(&u64::from(d.code))) && d.handler.is_some())
    }

    /// an Equip Spell's granted effect (slice V3): same consumers as the single twin
    fn v3_equip(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_EQUIP
            && d.handler.is_some()
            && (V3_EQUIP_CODES.contains(&u64::from(d.code))
                || SCRIPT_ONLY_CODES.contains(&u64::from(d.code))
                || CARD_ID_CODES.contains(&u64::from(d.code)))
            && d.operation == 0
    }

    /// Single stat effects: read only by the stat and level getters of `card_props` (`stat_effects`, `level_or_rank`).
    fn stat_effect(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE
            || kind == c::EFFECT_TYPE_FIELD
            || kind == c::EFFECT_TYPE_EQUIP)
            && [
                c::EFFECT_UPDATE_ATTACK,
                c::EFFECT_SET_ATTACK,
                c::EFFECT_SET_ATTACK_FINAL,
                c::EFFECT_UPDATE_DEFENSE,
                c::EFFECT_SET_DEFENSE,
                c::EFFECT_SET_DEFENSE_FINAL,
                c::EFFECT_REVERSE_UPDATE,
                c::EFFECT_SWAP_AD,
                c::EFFECT_SWAP_BASE_AD,
                c::EFFECT_UPDATE_LEVEL,
                c::EFFECT_UPDATE_RANK,
                c::EFFECT_CHANGE_RANK,
                c::EFFECT_CHANGE_LEVEL_FINAL,
                c::EFFECT_CHANGE_RANK_FINAL,
                c::EFFECT_SWAP_ATTACK_FINAL,
                c::EFFECT_SWAP_DEFENSE_FINAL,
                c::EFFECT_UPDATE_LINK,
                c::EFFECT_CHANGE_LINK,
                c::EFFECT_CHANGE_LINK_FINAL,
                c::EFFECT_ADD_LINKMARKER,
                c::EFFECT_REMOVE_LINKMARKER,
                c::EFFECT_CHANGE_LINKMARKER,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// Indestructibility, substitute and replacement effects: read by `Destroy`, `DestroyReplace` and `card_is_destructable_by_effect`
    /// (the battle destruction asserts that none exists).
    fn destroy_effect(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        d.handler.is_some()
            && match u64::from(d.code) {
                c::EFFECT_CANNOT_SPECIAL_SUMMON
                | c::EFFECT_CANNOT_SSET
                | c::EFFECT_CANNOT_INACTIVATE
                | c::EFFECT_CANNOT_DISEFFECT
                | c::EFFECT_CANNOT_CHANGE_POSITION
                | c::EFFECT_CANNOT_CHANGE_POS_E
                | c::EFFECT_CANNOT_FLIP_SUMMON
                | c::EFFECT_CANNOT_BE_EFFECT_TARGET
                | c::EFFECT_CANNOT_SELECT_EFFECT_TARGET
                | c::EFFECT_CANNOT_TO_HAND
                | c::EFFECT_CANNOT_TO_GRAVE
                | c::EFFECT_CANNOT_TO_DECK
                | c::EFFECT_CANNOT_REMOVE
                | c::EFFECT_UNRELEASABLE_SUM
                | c::EFFECT_UNRELEASABLE_NONSUM
                | c::EFFECT_UNRELEASABLE_EFFECT
                | c::EFFECT_TRIBUTE_LIMIT
                | c::EFFECT_INDESTRUCTABLE
                | c::EFFECT_INDESTRUCTABLE_BATTLE
                | c::EFFECT_INDESTRUCTABLE_EFFECT
                | c::EFFECT_INDESTRUCTABLE_COUNT
                | c::EFFECT_DESTROY_SUBSTITUTE => {
                    kind == c::EFFECT_TYPE_SINGLE
                        || kind == c::EFFECT_TYPE_FIELD
                        || kind == c::EFFECT_TYPE_EQUIP
                }
                c::EFFECT_DESTROY_REPLACE | c::EFFECT_SEND_REPLACE | c::EFFECT_RELEASE_REPLACE => {
                    (kind
                        == c::EFFECT_TYPE_SINGLE
                            | c::EFFECT_TYPE_ACTIONS
                            | c::EFFECT_TYPE_CONTINUOUS
                        || kind
                            == c::EFFECT_TYPE_FIELD
                                | c::EFFECT_TYPE_ACTIONS
                                | c::EFFECT_TYPE_CONTINUOUS
                        || (kind
                            == c::EFFECT_TYPE_EQUIP
                                | c::EFFECT_TYPE_ACTIONS
                                | c::EFFECT_TYPE_CONTINUOUS
                            && u64::from(d.code) == c::EFFECT_DESTROY_REPLACE))
                        && u64::from(d.range) & (c::LOCATION_DECK | c::LOCATION_EXTRA) == 0
                }
                _ => false,
            }
    }

    /// The battle damage modifiers read by `calculate_battle_damage` (`EFFECT_BATTLE_DAMAGE_TO_EFFECT` included).
    fn battle_damage_effect(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE
            || kind == c::EFFECT_TYPE_FIELD
            || kind == c::EFFECT_TYPE_EQUIP)
            && [
                c::EFFECT_DEFENSE_ATTACK,
                c::EFFECT_CHANGE_BATTLE_STAT,
                c::EFFECT_NO_BATTLE_DAMAGE,
                c::EFFECT_AVOID_BATTLE_DAMAGE,
                c::EFFECT_REFLECT_BATTLE_DAMAGE,
                c::EFFECT_PIERCE,
                c::EFFECT_BOTH_BATTLE_DAMAGE,
                c::EFFECT_ALSO_BATTLE_DAMAGE,
                c::EFFECT_CHANGE_BATTLE_DAMAGE,
                c::EFFECT_BATTLE_DAMAGE_TO_EFFECT,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// The disable / forbidden / immune effects: read by `card_refresh_disable_status` through the disable-check list.
    fn disable_effect(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE
            || kind == c::EFFECT_TYPE_FIELD
            || kind == c::EFFECT_TYPE_EQUIP)
            && [
                c::EFFECT_IMMUNE_EFFECT,
                c::EFFECT_DISABLE,
                c::EFFECT_DISABLE_EFFECT,
                c::EFFECT_CANNOT_DISABLE,
                c::EFFECT_FORBIDDEN,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// `SINGLE_RANGE` is modelled by `effect_is_available` (range, enabled and face-up checks); admitted for the property-style shapes
    /// `EFFECT_PUBLIC`: read by draw/add_card/adjust (hand position) and by card queries (`is_public`).
    fn public_effect(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE || kind == c::EFFECT_TYPE_FIELD)
            && [c::EFFECT_PUBLIC, c::EFFECT_SET_POSITION].contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// A script-defined marker: a plain single effect whose code is a card-id-sized custom value (`Auxiliary.DoubleSnareValidity`).
    /// Nothing in the engine reads such a code; only `Card.IsHasEffect(code)` does, and that goes through `card_is_affected_by_effect`.
    fn script_only(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE || kind == c::EFFECT_TYPE_FIELD)
            && SCRIPT_ONLY_CODES.contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// (slice V3: a single marker may carry a condition and an operation as well: `is_available` evaluates the condition, the operation is the script's own)
    fn custom_marker(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        self.script_only()
            || ((kind == c::EFFECT_TYPE_SINGLE || kind == c::EFFECT_TYPE_FIELD)
                && CARD_ID_CODES.contains(&u64::from(d.code))
                && d.handler.is_some())
    }

    /// (a typeless field effect's operation is never run by the engine: only the script calls it, as `aux.CheckCostReplace` does with `EFFECT_COST_REPLACE`)
    /// The Xyz procedure's check effect (`proc_xyz.lua`, code 946): only ever reached as a label object by its own procedure.
    fn xyz_check(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE && u64::from(d.code) == 946 && d.handler.is_some()
    }

    /// `EFFECT_LEAVE_FIELD_REDIRECT` on a card: read by `card_leave_field_redirect` (the send step and `Card:GetLeaveFieldDest`).
    fn leave_redirect(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_LEAVE_FIELD_REDIRECT
            && d.handler.is_some()
    }

    /// `EFFECT_MONSTER_SSET` on a card: read by `card_setable_szone`, `is_setable_szone`, `spell_set` and `spell_set_group`.
    fn monster_sset(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_MONSTER_SSET
            && d.handler.is_some()
    }

    /// The type effect a monster gets when Set in the Spell/Trap Zone (`add_monster_sset_type`): read by `card_get_type`.
    fn monster_sset_type(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_CHANGE_TYPE
            && d.handler.is_some()
            && d.condition == 0
            && d.operation == 0
            && d.flag[0] == 0
            && u64::from(d.reset_flag) == c::RESET_EVENT + 0x1fe_0000
    }

    /// `EFFECT_FUSION_SUBSTITUTE` on a card: read only by `Card.CheckFusionSubstitute`.
    fn fusion_substitute(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_FUSION_SUBSTITUTE
            && d.handler.is_some()
    }

    /// `EFFECT_CANNOT_USE_AS_COST` as an aura (`Duel.RegisterEffect`): read by `card_is_affected_by_effect` in the cost checks (`restrict.rs`, `card_capable_cost_to`).
    fn cannot_use_as_cost(&self) -> bool {
        u64::from(self.d.code) == c::EFFECT_CANNOT_USE_AS_COST && self.d.handler.is_some()
    }

    /// `EFFECT_EXTRA_RITUAL_MATERIAL` on a card or as an aura: read by `ritual_material_cards` and `card_can_be_material`.
    fn extra_ritual_material(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE || kind == c::EFFECT_TYPE_FIELD)
            && u64::from(d.code) == c::EFFECT_EXTRA_RITUAL_MATERIAL
            && d.handler.is_some()
    }

    /// `EFFECT_DOUBLE_TRIBUTE` / `EFFECT_TRIPLE_TRIBUTE`: read by `set_summon_release_param` (tribute selection and counting).
    fn tribute_weight(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE
            || kind == c::EFFECT_TYPE_FIELD
            || kind == c::EFFECT_TYPE_EQUIP)
            && [c::EFFECT_DOUBLE_TRIBUTE, c::EFFECT_TRIPLE_TRIBUTE].contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// `EFFECT_TO_GRAVE_REDIRECT_CB` on a card: read by the `SendTo` unit (steps 3, 5, 7 and 8).
    fn to_grave_redirect_cb(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_TO_GRAVE_REDIRECT_CB
            && d.handler.is_some()
    }

    /// Plain single effects whose consumers all go through `card_is_affected_by_effect` / `card_filter_effect`:
    /// `EFFECT_CANNOT_CHANGE_CONTROL` (`is_control_can_be_changed`), `EFFECT_ADD_EXTRA_TRIBUTE` (tribute lists), `EFFECT_DECREASE_TRIBUTE` / `_SET` (`tribute_count`, `set_tribute_count`), `EFFECT_CANNOT_MSET` (`card_is_setable_mzone`),
    /// `EFFECT_ATTACK_COST` (attack announcement) and the type effects (`card_get_type`).
    fn single_misc(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE
            && [
                c::EFFECT_CANNOT_CHANGE_CONTROL,
                c::EFFECT_ADD_EXTRA_TRIBUTE,
                c::EFFECT_DECREASE_TRIBUTE,
                c::EFFECT_DECREASE_TRIBUTE_SET,
                c::EFFECT_CANNOT_MSET,
                c::EFFECT_ATTACK_COST,
                c::EFFECT_ADD_TYPE,
                c::EFFECT_REMOVE_TYPE,
                c::EFFECT_CHANGE_TYPE,
                c::EFFECT_CANNOT_TRIGGER,
                c::EFFECT_TO_GRAVE_REDIRECT,
                c::EFFECT_TO_DECK_REDIRECT,
                c::EFFECT_CANNOT_TURN_SET,
                c::EFFECT_SYNCHRO_MATERIAL,
                c::EFFECT_NONTUNER,
                c::EFFECT_GEMINI_SUMMONABLE,
                c::EFFECT_UNION_STATUS,
                c::EFFECT_OLDUNION_STATUS,
                c::EFFECT_CANNOT_ACTIVATE,
                c::EFFECT_CANNOT_SELECT_BATTLE_TARGET,
                c::EFFECT_DARKNESS_HIDE,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
            && (d.operation == 0 || u64::from(d.code) == c::EFFECT_ATTACK_COST)
    }

    /// `EFFECT_SET_CONTROL` / `EFFECT_CANNOT_TRIGGER` granted by an Equip Spell: both are read through `filter_effect` / `is_affected_by_effect`.
    fn equip_misc(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_EQUIP
            && [
                c::EFFECT_SET_CONTROL,
                c::EFFECT_CANNOT_TRIGGER,
                c::EFFECT_ADD_TYPE,
                c::EFFECT_REMOVE_TYPE,
                c::EFFECT_CHANGE_TYPE,
                c::EFFECT_ADD_SETCODE,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
            && d.operation == 0
    }

    fn single_range_ok(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_SINGLE && (self.spsummon_cost() || self.control_effect() || self.set_proc() || self.single_misc() || self.setcode_effect() || self.tribute_weight() || self.fusion_substitute() || self.extra_ritual_material() || self.battle_damage_effect() || self.leave_redirect() || self.level_effect() || self.custom_marker() || self.xyz_check() || self.scale_effect() || self.public_effect() || self.monster_props() || self.stat_effect() || self.disable_effect() || self.summon_proc() || self.summon_limit() || self.battle_restriction() || self.material_marker() || self.self_destroy() || self.summon_property() || (self.destroy_effect() && d.operation == 0))
            // a destroy replacement on the card itself (`EFFECT_TYPE_SINGLE | CONTINUOUS`, ranged): `destroy_replace_unit` runs it
            || (self.destroy_effect() && kind == c::EFFECT_TYPE_SINGLE | c::EFFECT_TYPE_ACTIONS | c::EFFECT_TYPE_CONTINUOUS && u64::from(d.code) == c::EFFECT_DESTROY_REPLACE)
            // slice Z1: a ranged trigger / continuous effect on the card itself (`process_single_event_effect` -> `is_activateable` -> `is_available`)
            || self.single_trigger()
    }

    /// `EFFECT_CANNOT_DISABLE_SUMMON` / `EFFECT_CANNOT_DISABLE_SPSUMMON` on a card or as an aura: read only by the Normal Summon (step 13) and Special Summon units, through `card_is_affected_by_effect`.
    fn cannot_disable_summon(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE || kind == c::EFFECT_TYPE_FIELD)
            && [
                c::EFFECT_CANNOT_DISABLE_SUMMON,
                c::EFFECT_CANNOT_DISABLE_SPSUMMON,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// `EFFECT_TYPE_FIELD | EFFECT_TYPE_GRANT`: copies its label-object effect onto the cards it affects (`field::adjust_grant_effect`, `Adjust` step 8).
    fn grant(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        kind == c::EFFECT_TYPE_FIELD | c::EFFECT_TYPE_GRANT && d.handler.is_some()
    }

    /// `EFFECT_EXTRA_RELEASE` / `_SUM` / `_NONSUM` on a card or as an aura: read by `get_release_list` / `get_summon_release_list`
    /// (through `card_is_affected_by_effect`), the SelectRelease / SelectTribute units and the Release unit (`dec_count_reserve`).
    fn extra_release(&self) -> bool {
        let d = self.d;
        let kind = self.kind;
        (kind == c::EFFECT_TYPE_SINGLE || kind == c::EFFECT_TYPE_FIELD)
            && [
                c::EFFECT_EXTRA_RELEASE,
                c::EFFECT_EXTRA_RELEASE_SUM,
                c::EFFECT_EXTRA_RELEASE_NONSUM,
            ]
            .contains(&u64::from(d.code))
            && d.handler.is_some()
    }

    /// The shape of a card-owned effect: which processor path consumes it.
    fn card_shape(&self) -> bool {
        let (d, kind) = (self.d, self.kind);
        if self.extra_release()
            || self.v3_equip()
            || self.grant()
            || self.cannot_disable_summon()
            || self.set_proc()
            || self.equip_misc()
            || self.single_misc()
            || self.to_grave_redirect_cb()
            || self.tribute_weight()
            || self.fusion_substitute()
            || self.extra_ritual_material()
            || self.monster_sset()
            || self.monster_sset_type()
            || self.leave_redirect()
            || self.custom_marker()
            || self.xyz_check()
            || self.public_effect()
            || self.material_marker()
            || self.disable_effect()
            || self.battle_damage_effect()
            || self.pre_monster()
            || self.disable_trapmonster()
            || self.timing_marker()
            || self.destroy_effect()
            || self.stat_effect()
            || self.card_aura()
            || self.summon_property()
            || self.fusion_material()
            || self.spsummon_cost()
            || self.flipsummon_cost()
            || self.spsummon_proc()
            || self.summon_proc()
            || self.monster_props()
            || self.battle_restriction()
            || self.self_destroy()
            || self.attack_disabled()
            || self.equip_type()
            || self.equip_limit()
            || self.unique_marker()
            || self.level_effect()
            || self.scale_effect()
            || self.flag_effect()
            || self.setcode_effect()
            || self.single_trigger()
            || self.chain_mark()
            || self.summon_limit()
            || self.control_effect()
            || self.counter_effect()
        {
            true
        } else if kind & c::EFFECT_TYPE_ACTIVATE != 0 {
            // A Normal Spell activated from the hand or from the Spell/Trap Zone, or the Pendulum Scale activation of a monster
            // (any monster: `Card.CopyEffect` of a Pendulum Monster puts the copy on a non-Pendulum one; speed 0 there). Its speed is 1, so
            // `is_chainable` refuses it and the free-chain, phase and event windows never list it;
            // that is what lets those windows ignore the `activate` registry.
            let ok_card = d.handler.is_some_and(|h| {
                // a Token (Command Duel) or a Skill is activated as the Spell/Trap it also is
                let card_type = u64::from(self.duel.cards[h.0 as usize].data.card_type)
                    & !(c::TYPE_TOKEN | TYPE_SKILL);
                [
                    c::TYPE_SPELL,
                    c::TYPE_TRAP,
                    c::TYPE_SPELL | c::TYPE_QUICKPLAY,
                    c::TYPE_SPELL | c::TYPE_CONTINUOUS,
                    c::TYPE_TRAP | c::TYPE_CONTINUOUS,
                    c::TYPE_SPELL | c::TYPE_FIELD,
                    c::TYPE_SPELL | c::TYPE_EQUIP,
                    c::TYPE_SPELL | c::TYPE_RITUAL,
                    c::TYPE_TRAP | c::TYPE_COUNTER,
                ]
                .contains(&card_type)
                    || card_type & c::TYPE_MONSTER != 0
            });
            ok_card
                && kind & !(c::EFFECT_TYPE_ACTIVATE | c::EFFECT_TYPE_ACTIONS | c::EFFECT_TYPE_FIELD)
                    == 0
                && d.flag[1] & !crate::chain::eflag::FLAG2_FORCE_ACTIVATE_LOCATION == 0
        } else if kind & c::EFFECT_TYPE_IGNITION != 0 {
            kind & !(c::EFFECT_TYPE_IGNITION | c::EFFECT_TYPE_ACTIONS | c::EFFECT_TYPE_FIELD) == 0
        } else if kind & (c::EFFECT_TYPE_QUICK_O | c::EFFECT_TYPE_QUICK_F) != 0 {
            // A quick effect of a card on the field: listed by the free-chain windows (`QUICK_O` on
            // `EVENT_FREE_CHAIN`) or keyed by an event whose raise sites are all ported.
            let code = u64::from(d.code);
            let free_chain = kind & c::EFFECT_TYPE_QUICK_O != 0 && code == c::EVENT_FREE_CHAIN;
            kind & !(c::EFFECT_TYPE_QUICK_O
                | c::EFFECT_TYPE_QUICK_F
                | c::EFFECT_TYPE_ACTIONS
                | c::EFFECT_TYPE_FIELD)
                == 0
                && (free_chain
                    || self.script_event()
                    || (code != c::EVENT_FREE_CHAIN && CONTINUOUS_EVENTS.contains(&code)))
                && d.handler.is_some()
        } else {
            // a field trigger on `EVENT_DRAW` or on an event whose raise sites are all ported (the single-trigger list)
            (kind & (c::EFFECT_TYPE_TRIGGER_F | c::EFFECT_TYPE_TRIGGER_O) != 0
                && kind
                    & !(c::EFFECT_TYPE_TRIGGER_F
                        | c::EFFECT_TYPE_TRIGGER_O
                        | c::EFFECT_TYPE_ACTIONS
                        | c::EFFECT_TYPE_FIELD)
                    == 0
                && (u64::from(d.code) == c::EVENT_DRAW
                    || u64::from(d.code) == c::EVENT_PAY_LPCOST
                    || u64::from(d.code) == c::EVENT_CHAIN_END
                    || SINGLE_TRIGGER_EVENTS.contains(&u64::from(d.code))
                    || T3_FIELD_TRIGGER_EVENTS.contains(&u64::from(d.code))
                    || self.counter_event()
                    || u64::from(d.code) == c::EVENT_MSET
                    || self.script_event()
                    || phase_event_code(u64::from(d.code))))
                || (kind
                    == c::EFFECT_TYPE_FIELD | c::EFFECT_TYPE_ACTIONS | c::EFFECT_TYPE_CONTINUOUS
                    && (CONTINUOUS_EVENTS.contains(&u64::from(d.code))
                        || u64::from(d.code) == c::EVENT_FREE_CHAIN
                        || REPLACE_COST_CODES.contains(&u64::from(d.code))
                        || TOSS_CODES.contains(&u64::from(d.code))
                        || self.counter_event()
                        || self.rcounter_replace()
                        || self.custom_event()
                        || phase_event_code(u64::from(d.code)))
                    && d.handler.is_some()
                    && (u64::from(d.range) & (c::LOCATION_DECK | c::LOCATION_EXTRA) == 0
                        || DECK_RANGE_CONTINUOUS_EVENTS.contains(&u64::from(d.code))))
        }
    }

    /// The verdict, before the reset check: a card-owned effect is judged by `card_shape`, a global one (`Duel.RegisterEffect`) by the
    /// global shapes, and the single-range flag needs a single shape that reads the range.
    fn shape_ok(&self) -> bool {
        let (d, kind) = (self.d, self.kind);
        let shape = self.card_shape();
        // A global effect (`Duel.RegisterEffect`): a continuous effect on an event every raise site of which is
        // ported, or an aura whose consumers are all ported. Count limits are modelled for these (`SolveContinuous`).
        let global = d.flag[0] & eflag::FIELD_ONLY != 0;
        let global_continuous = global
            && kind == c::EFFECT_TYPE_FIELD | c::EFFECT_TYPE_ACTIONS | c::EFFECT_TYPE_CONTINUOUS
            && (CONTINUOUS_EVENTS.contains(&u64::from(d.code))
                || u64::from(d.code) == c::EVENT_FREE_CHAIN
                || u64::from(d.code) == c::EFFECT_DESTROY_REPLACE
                || u64::from(d.code) == c::EFFECT_SEND_REPLACE
                || u64::from(d.code) == c::EFFECT_RELEASE_REPLACE
                || REPLACE_COST_CODES.contains(&u64::from(d.code))
                || TOSS_CODES.contains(&u64::from(d.code))
                || self.counter_event()
                || self.rcounter_replace()
                || self.custom_event()
                || phase_event_code(u64::from(d.code)));
        // the same registered as a single effect (Basiltrice): `field::add_effect` files it by `EFFECT_TYPE_CONTINUOUS` alone
        let global_single_continuous = global
            && kind == c::EFFECT_TYPE_SINGLE | c::EFFECT_TYPE_ACTIONS | c::EFFECT_TYPE_CONTINUOUS
            && CONTINUOUS_EVENTS.contains(&u64::from(d.code));
        // a restriction registered as a continuous effect by mistake (two Skill cards): the restrictions are read from the auras, and
        // no event has these codes, so it is inert
        let global_inert_continuous = global
            && kind == c::EFFECT_TYPE_FIELD | c::EFFECT_TYPE_ACTIONS | c::EFFECT_TYPE_CONTINUOUS
            && [
                c::EFFECT_CANNOT_SUMMON,
                c::EFFECT_CANNOT_FLIP_SUMMON,
                c::EFFECT_CANNOT_SPECIAL_SUMMON,
                c::EFFECT_CANNOT_MSET,
            ]
            .contains(&u64::from(d.code));
        // an ignition effect of the player (Victory of the Shadow Riders): listed by the idle command like a card's own
        let global_ignition = global
            && kind == c::EFFECT_TYPE_FIELD | c::EFFECT_TYPE_ACTIONS | c::EFFECT_TYPE_IGNITION;
        // a global trigger (`Duel.RegisterEffect` of a field trigger effect): its handler is the owner card; `queue_trigger` treats `FIELD_ONLY`
        let global_trigger = global
            && kind & (c::EFFECT_TYPE_TRIGGER_F | c::EFFECT_TYPE_TRIGGER_O) != 0
            && kind
                & !(c::EFFECT_TYPE_TRIGGER_F
                    | c::EFFECT_TYPE_TRIGGER_O
                    | c::EFFECT_TYPE_ACTIONS
                    | c::EFFECT_TYPE_FIELD)
                == 0
            && (u64::from(d.code) == c::EVENT_DRAW
                || u64::from(d.code) == c::EVENT_PAY_LPCOST
                || u64::from(d.code) == c::EVENT_CHAIN_END
                || SINGLE_TRIGGER_EVENTS.contains(&u64::from(d.code))
                || T3_FIELD_TRIGGER_EVENTS.contains(&u64::from(d.code))
                || self.counter_event()
                || u64::from(d.code) == c::EVENT_MSET
                || self.custom_event()
                || phase_event_code(u64::from(d.code)));
        let global_aura = global
            && kind == c::EFFECT_TYPE_FIELD
            && ((AURA_CODES.contains(&u64::from(d.code)) || T3_AURA_CODES.contains(&u64::from(d.code))) || (GLOBAL_CARD_CODES.contains(&u64::from(d.code)) && d.operation == 0) || u64::from(d.code) == c::EFFECT_REMOVE_BRAINWASHING || u64::from(d.code) == c::EFFECT_REVERSE_DECK || u64::from(d.code) == c::EFFECT_MATERIAL_CHECK || SCRIPT_ONLY_CODES.contains(&u64::from(d.code)) || d.code & 0x1000_0000 != 0
            || V3_FIELD_CODES.contains(&u64::from(d.code)) || CARD_ID_CODES.contains(&u64::from(d.code))
            // slice Z1: the activation-timing markers (`is_can_be_activated`), the Xyz / Synchro / Ritual level overrides and the material restrictions, read through `card_filter_effect`
            || [c::EFFECT_TRAP_ACT_IN_HAND, c::EFFECT_QP_ACT_IN_NTPHAND, c::EFFECT_TRAP_ACT_IN_SET_TURN, c::EFFECT_QP_ACT_IN_SET_TURN, c::EFFECT_BECOME_QUICK].contains(&u64::from(d.code))
            || [c::EFFECT_SYNCHRO_LEVEL, c::EFFECT_RITUAL_LEVEL, c::EFFECT_XYZ_LEVEL, c::EFFECT_CANNOT_BE_FUSION_MATERIAL, c::EFFECT_CANNOT_BE_SYNCHRO_MATERIAL, c::EFFECT_CANNOT_BE_XYZ_MATERIAL, c::EFFECT_CANNOT_BE_LINK_MATERIAL, c::EFFECT_CANNOT_BE_MATERIAL].contains(&u64::from(d.code))
            // read for the attacker and the position changes, through `card_is_affected_by_effect`
            || (u64::from(d.code) == c::EFFECT_DEFENSE_ATTACK && d.operation == 0));
        // `aux.RegisterClientHint`: a typeless global effect that only carries a player hint (`MSG_PLAYER_HINT` on add and reset).
        let global_hint = global
            && kind == 0
            && (d.code == 0 || CARD_ID_CODES.contains(&u64::from(d.code)))
            && d.flag[0] & 0x800 != 0
            && d.flag[0] & 0x0400_0000 != 0;
        // a typeless, codeless global effect with no hint flags: a label carrier (`SetLabelObject` target); an inert aura effect (`field::add_effect`)
        let global_carrier = global
            && kind == 0
            && d.code == 0
            && d.operation == 0
            && d.condition == 0
            && d.flag[0] & (0x800 | 0x0400_0000) == 0;
        // a `SINGLE` effect registered by `Duel.RegisterEffect`: it sits in the field's aura list, which `card_is_affected_by_effect` never reads, so it is inert
        let global_single_inert = global
            && kind == c::EFFECT_TYPE_SINGLE
            && u64::from(d.code) == c::EFFECT_CANNOT_SELECT_BATTLE_TARGET
            && d.operation == 0;
        let global_grant = global && kind == c::EFFECT_TYPE_FIELD | c::EFFECT_TYPE_GRANT;
        let shape = if global {
            global_continuous
                || global_single_continuous
                || global_inert_continuous
                || global_ignition
                || global_trigger
                || global_aura
                || global_hint
                || global_carrier
                || global_single_inert
                || global_grant
                || (self.extra_release() && kind == c::EFFECT_TYPE_FIELD)
                || (kind == c::EFFECT_TYPE_FIELD
                    && (self.extra_ritual_material() || self.cannot_use_as_cost()))
        } else {
            shape
        };
        shape
            // `EFFECT_FLAG_EVENT_PLAYER` picks the triggering player from the event (`is_activateable`, `check_count_limit` / trigger
            // queueing, chain-building): every consumer is ported and every raise site's `event_player` was audited against the oracle
            // (slice W3), so any event is admitted.
            // `EFFECT_FLAG_SINGLE_RANGE` is only read for single effects (`effect::is_available`, `card::filter_effect`)
            && (d.flag[0] & eflag::SINGLE_RANGE == 0 || self.single_range_ok() || kind & c::EFFECT_TYPE_FIELD != 0)
    }
}

impl Duel {
    /// Whether the effect, as registered, only uses features the processor models. The processor
    /// refuses to run otherwise instead of silently diverging from the C++ core.
    pub(crate) fn effect_is_supported(&self, e: EffectId) -> bool {
        let d = &self.effects[e.0 as usize];
        Gate::new(self, d).shape_ok() && self.reset_is_supported(d.reset_flag)
    }

    /// Whether every reset the effect asks for fires at a ported site. Every upstream `reset_phase` call site
    /// (all five main phases, the four battle sub-phases and the skipped-turn / skipped-phase branches) is ported.
    #[allow(clippy::unused_self)]
    fn reset_is_supported(&self, _reset_flag: u32) -> bool {
        true
    }
}
