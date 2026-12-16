//! Slice Z1: shapes the full-corpus run showed refused and that the sampled sweeps never reached: a ranged `EFFECT_SPSUMMON_COST`,
//! quick and field-trigger effects on script-raised events, ranged single continuous effects, `EFFECT_SWAP_ATTACK_FINAL`,
//! `EFFECT_DECREASE_TRIBUTE_SET` and `EFFECT_CANNOT_TO_GRAVE_AS_COST` auras, summon-conditional field properties, the global
//! timing markers, level overrides and material restrictions, and `Duel.GetTurnCount(player)`. Each scenario runs in both cores with
//! the same scripted responses; message bytes, log lines and the visible state at every prompt must agree.

mod common;
use common::*;

const SPELL_HAND: Card = Card {
    team: 0,
    code: 0,
    location: 0x02,
    sequence: 0,
    position: 0x8,
};
const MZONE0: Card = Card {
    team: 0,
    code: 1,
    location: 0x04,
    sequence: 0,
    position: 0x1,
};
const HAND1: Card = Card {
    team: 0,
    code: 1,
    location: 0x02,
    sequence: 1,
    position: 0x8,
};
/// Blue-Eyes White Dragon: a Level 8 Normal Monster that needs two Tributes.
const BIG_HAND: Card = Card {
    team: 0,
    code: 89_631_139,
    location: 0x02,
    sequence: 2,
    position: 0x8,
};

/// A Normal Spell whose activation runs `body` (`e`, `tp` and `c` in scope).
fn spell_script(body: &str) -> &'static str {
    let script = format!(
        "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local c = e:GetHandler()
    local hand = Duel.GetFieldGroup(tp, LOCATION_HAND, 0)
    local h = hand:GetFirst()
    local mz = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    {body}
  end)
  c:RegisterEffect(e1)
end"
    );
    Box::leak(script.into_boxed_str())
}

fn cards(list: Vec<Card>) -> &'static [Card] {
    Box::leak(list.into_boxed_slice())
}

fn responses(list: Vec<Vec<u8>>) -> &'static [Vec<u8>] {
    Box::leak(list.into_boxed_slice())
}

/// Activates the spell, lets everything resolve and stops at the next Idle prompt.
fn plain() -> Vec<Vec<u8>> {
    vec![resp(5), vec![0, 0x08, 0], AUTO_PASS.to_vec()]
}

fn scenario(name: &'static str, body: &str, list: Vec<Card>, resp_list: Vec<Vec<u8>>) {
    run(&Scenario {
        name,
        script: spell_script(body),
        cards: cards(list),
        responses: responses(resp_list),
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

// ---- EFFECT_SPSUMMON_COST with EFFECT_FLAG_SINGLE_RANGE ----

fn spsummon_cost_body(cost_result: &str) -> String {
    format!(
        "local e = Effect.CreateEffect(h)
    e:SetType(EFFECT_TYPE_SINGLE)
    e:SetCode(EFFECT_SPSUMMON_COST)
    e:SetProperty(EFFECT_FLAG_CANNOT_DISABLE+EFFECT_FLAG_SINGLE_RANGE)
    e:SetRange(LOCATION_GRAVE)
    e:SetCost(function(e2, c2, tp2) Debug.Message('cost', c2 ~= nil, tp2) return {cost_result} end)
    e:SetOperation(function(e2, tp2) Debug.Message('cost operation', tp2) end)
    h:RegisterEffect(e)
    Debug.Message('can from hand', h:IsCanBeSpecialSummoned(e, 0, tp, false, false))
    Debug.Message('from hand', Duel.SpecialSummon(h, 0, tp, tp, false, false, POS_FACEUP_ATTACK))
    Debug.Message('to grave', Duel.SendtoGrave(h, REASON_EFFECT))
    Debug.Message('can from grave', h:IsCanBeSpecialSummoned(e, 0, tp, false, false))
    Debug.Message('from grave', Duel.SpecialSummon(h, 0, tp, tp, false, false, POS_FACEUP_ATTACK))"
    )
}

#[test]
fn ranged_spsummon_cost_applies_only_in_its_range() {
    // the Special Summon from the hand and (when the cost is paid) the one from the Graveyard each ask for a zone
    let answers = |places: usize| {
        let mut v = vec![resp(5), vec![0, 0x08, 0], resp(-1), resp(-1)];
        v.extend((0..places).map(|_| vec![0, 0x04, 0]));
        v.push(AUTO_PASS.to_vec());
        v
    };
    scenario(
        "spsummon cost paid",
        &spsummon_cost_body("true"),
        vec![SPELL_HAND, HAND1],
        answers(2),
    );
    scenario(
        "spsummon cost refused",
        &spsummon_cost_body("false"),
        vec![SPELL_HAND, HAND1],
        answers(1),
    );
}

// ---- quick effects and field triggers on script-raised events ----

#[test]
fn quick_effect_on_a_custom_event() {
    let body = "local e = Effect.CreateEffect(h)
    e:SetType(EFFECT_TYPE_QUICK_O)
    e:SetCode(EVENT_CUSTOM+1234)
    e:SetProperty(EFFECT_FLAG_DELAY)
    e:SetRange(LOCATION_HAND)
    e:SetCondition(function(e2, tp2, eg, ep, ev) Debug.Message('quick condition', tp2, ep, ev) return true end)
    e:SetOperation(function(e2, tp2, eg, ep, ev) Debug.Message('quick operation', tp2, ep, ev) end)
    h:RegisterEffect(e)
    Duel.RaiseEvent(c, EVENT_CUSTOM+1234, e1, 0, tp, tp, 5)";
    // the condition runs in both cores; the quick effect is not offered at a chain window opened by the raise
    scenario(
        "quick custom event",
        body,
        vec![SPELL_HAND, HAND1],
        vec![
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            AUTO_PASS.to_vec(),
        ],
    );
}

#[test]
fn field_trigger_on_a_card_id_sized_event() {
    let body = "local e = Effect.CreateEffect(mz)
    e:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_F)
    e:SetCode(73734821)
    e:SetRange(LOCATION_MZONE)
    e:SetCountLimit(1, 0, EFFECT_COUNT_CODE_SINGLE)
    e:SetCondition(function(e2, tp2, eg, ep, ev) Debug.Message('trigger condition', tp2, ep, ev) return true end)
    e:SetOperation(function(e2, tp2, eg, ep, ev) Debug.Message('trigger operation', tp2, ep, ev) end)
    mz:RegisterEffect(e)
    Duel.RaiseEvent(c, 73734821, e1, 0, tp, tp, 3)
    Duel.RaiseEvent(c, 73734821, e1, 0, tp, tp, 4)";
    scenario(
        "field trigger id event",
        body,
        vec![SPELL_HAND, MZONE0],
        plain(),
    );
}

// ---- a ranged single continuous / trigger effect ----

#[test]
fn ranged_single_continuous_effect_runs_only_in_its_range() {
    let body = "local function reg(range, name)
      local e = Effect.CreateEffect(mz)
      e:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS)
      e:SetCode(EVENT_CHANGE_POS)
      e:SetProperty(EFFECT_FLAG_SINGLE_RANGE)
      e:SetRange(range)
      e:SetOperation(function(e2, tp2, eg, ep, ev) Debug.Message('ranged continuous', name, tp2) end)
      mz:RegisterEffect(e)
    end
    reg(LOCATION_MZONE, 'mzone')
    reg(LOCATION_GRAVE, 'grave')
    Debug.Message('pos', Duel.ChangePosition(mz, POS_FACEUP_DEFENSE))
    Debug.Message('pos', Duel.ChangePosition(mz, POS_FACEUP_ATTACK))";
    scenario(
        "ranged single continuous",
        body,
        vec![SPELL_HAND, MZONE0],
        plain(),
    );
}

#[test]
fn ranged_single_trigger_effect_runs_only_in_its_range() {
    let body = "local e = Effect.CreateEffect(mz)
    e:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_F)
    e:SetCode(EVENT_CHANGE_POS)
    e:SetProperty(EFFECT_FLAG_SINGLE_RANGE)
    e:SetRange(LOCATION_MZONE)
    e:SetOperation(function(e2, tp2, eg, ep, ev) Debug.Message('ranged trigger', tp2) end)
    mz:RegisterEffect(e)
    Debug.Message('pos', Duel.ChangePosition(mz, POS_FACEUP_DEFENSE))";
    scenario(
        "ranged single trigger",
        body,
        vec![SPELL_HAND, MZONE0],
        plain(),
    );
}

// ---- EFFECT_SWAP_ATTACK_FINAL / EFFECT_SWAP_DEFENSE_FINAL ----

#[test]
fn swap_attack_and_defense_final() {
    let body = "Debug.Message('before', mz:GetAttack(), mz:GetDefense())
    local e1 = Effect.CreateEffect(c)
    e1:SetType(EFFECT_TYPE_SINGLE)
    e1:SetCode(EFFECT_SWAP_ATTACK_FINAL)
    e1:SetProperty(EFFECT_FLAG_CANNOT_DISABLE)
    e1:SetValue(mz:GetDefense())
    e1:SetReset(RESETS_STANDARD_PHASE_END)
    mz:RegisterEffect(e1)
    local e2 = e1:Clone()
    e2:SetCode(EFFECT_SWAP_DEFENSE_FINAL)
    e2:SetValue(mz:GetAttack())
    mz:RegisterEffect(e2)
    Debug.Message('after', mz:GetAttack(), mz:GetDefense())";
    scenario("swap final", body, vec![SPELL_HAND, MZONE0], plain());
}

// ---- field auras: EFFECT_DECREASE_TRIBUTE_SET and EFFECT_CANNOT_TO_GRAVE_AS_COST ----

#[test]
fn decrease_tribute_set_aura() {
    let body = "local big = hand:Filter(Card.IsLevelAbove, nil, 7):GetFirst()
    Debug.Message('before', big ~= nil, big:IsMSetable(false, nil))
    local e = Effect.CreateEffect(mz)
    e:SetType(EFFECT_TYPE_FIELD)
    e:SetCode(EFFECT_DECREASE_TRIBUTE_SET)
    e:SetRange(LOCATION_MZONE)
    e:SetTargetRange(LOCATION_HAND, LOCATION_HAND)
    e:SetTarget(function(e2, c2) return c2:IsAttribute(ATTRIBUTE_LIGHT) end)
    e:SetValue(0x20002)
    mz:RegisterEffect(e)
    Debug.Message('after', big:IsMSetable(false, nil))";
    scenario(
        "decrease tribute set",
        body,
        vec![SPELL_HAND, MZONE0, BIG_HAND],
        plain(),
    );
}

#[test]
fn cannot_to_grave_as_cost_aura() {
    let body = "Debug.Message('before', h:IsAbleToGraveAsCost())
    local e = Effect.CreateEffect(mz)
    e:SetType(EFFECT_TYPE_FIELD)
    e:SetCode(EFFECT_CANNOT_TO_GRAVE_AS_COST)
    e:SetRange(LOCATION_MZONE)
    e:SetTargetRange(LOCATION_HAND, 0)
    e:SetCondition(function(e2) Debug.Message('condition') return true end)
    mz:RegisterEffect(e)
    Debug.Message('after', h:IsAbleToGraveAsCost())
    Debug.Message('discard cost', Duel.SendtoGrave(h, REASON_COST))";
    scenario(
        "cannot to grave as cost",
        body,
        vec![SPELL_HAND, MZONE0, HAND1],
        plain(),
    );
}

// ---- a summon-conditional property on a field aura ----

#[test]
fn field_attribute_change_with_a_summon_condition() {
    let body = "local e = Effect.CreateEffect(mz)
    e:SetType(EFFECT_TYPE_FIELD)
    e:SetCode(EFFECT_CHANGE_ATTRIBUTE)
    e:SetRange(LOCATION_MZONE)
    e:SetTargetRange(LOCATION_MZONE, LOCATION_MZONE)
    e:SetValue(ATTRIBUTE_DARK)
    e:SetOperation(function(scard, sumtype, tp2) Debug.Message('operation', sumtype, tp2) return (sumtype & MATERIAL_FUSION) ~= 0 end)
    mz:RegisterEffect(e)
    Debug.Message('plain', mz:GetAttribute())
    Debug.Message('fusion', mz:GetAttribute(c, MATERIAL_FUSION, tp), mz:GetAttribute(c, MATERIAL_FUSION, 1-tp))
    Debug.Message('link', mz:GetAttribute(c, MATERIAL_LINK, tp))
    Debug.Message('plain again', mz:GetAttribute())";
    scenario(
        "field attribute operation",
        body,
        vec![SPELL_HAND, MZONE0],
        plain(),
    );
}

// ---- global effects: timing markers, level overrides, material restrictions ----

#[test]
fn global_trap_act_in_hand_with_a_chain_reset() {
    let body = "local e = Effect.CreateEffect(c)
    e:SetType(EFFECT_TYPE_FIELD)
    e:SetCode(EFFECT_TRAP_ACT_IN_HAND)
    e:SetTargetRange(LOCATION_HAND, 0)
    e:SetReset(RESET_CHAIN)
    e:SetDescription(aux and 0 or 0)
    Duel.RegisterEffect(e, tp)
    Debug.Message('affected', h:IsHasEffect(EFFECT_TRAP_ACT_IN_HAND) ~= nil)";
    scenario(
        "global trap act in hand",
        body,
        vec![SPELL_HAND, HAND1],
        plain(),
    );
}

#[test]
fn global_xyz_level_and_material_restrictions() {
    let body = "local e1 = Effect.CreateEffect(c)
    e1:SetType(EFFECT_TYPE_FIELD)
    e1:SetProperty(EFFECT_FLAG_IGNORE_IMMUNE)
    e1:SetCode(EFFECT_XYZ_LEVEL)
    e1:SetTargetRange(LOCATION_MZONE, 0)
    e1:SetTarget(function(e2, c2) return c2:IsLevelBelow(4) end)
    e1:SetValue(function(e2, c2, rc) return 0x50000 + c2:GetLevel() end)
    e1:SetReset(RESET_PHASE+PHASE_END)
    Duel.RegisterEffect(e1, tp)
    Debug.Message('xyz level', mz:IsXyzLevel(c, 4), mz:IsXyzLevel(c, 5), mz:IsXyzLevel(c, 6))
    local e2 = Effect.CreateEffect(c)
    e2:SetType(EFFECT_TYPE_FIELD)
    e2:SetCode(EFFECT_CANNOT_BE_FUSION_MATERIAL)
    e2:SetTargetRange(LOCATION_ALL, LOCATION_ALL)
    e2:SetValue(function(e3, c3) if not c3 then return false end return c3:IsControler(e3:GetHandlerPlayer()) end)
    e2:SetReset(RESET_PHASE+PHASE_END)
    Duel.RegisterEffect(e2, tp)
    Debug.Message('fusion material', mz:IsCanBeFusionMaterial(c))
    local e3 = e2:Clone()
    e3:SetCode(EFFECT_CANNOT_BE_SYNCHRO_MATERIAL)
    Duel.RegisterEffect(e3, tp)
    Debug.Message('synchro material', mz:IsCanBeSynchroMaterial(c))";
    scenario(
        "global xyz level and materials",
        body,
        vec![SPELL_HAND, MZONE0],
        plain(),
    );
}

// ---- Duel.GetTurnCount(player) ----

#[test]
fn turn_count_by_player() {
    let body = "Debug.Message('count', Duel.GetTurnCount(), Duel.GetTurnCount(tp), Duel.GetTurnCount(1-tp), Duel.GetTurnCount(2), Duel.GetTurnCount(-1))";
    scenario("turn count by player", body, vec![SPELL_HAND], plain());
}
