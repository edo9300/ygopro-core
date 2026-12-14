//! Differential scenarios for the assert and native tails of the Rust port (the "P4" package of the census): each
//! used to stop the port with an assert or a "not ported yet" script error, and is now ported from the C++ core.
//! Every `process` call must give the same status, message bytes, logs and field queries in both cores.

mod common;
use common::*;

const SPELL_HAND: Card = Card { team: 0, code: 0, location: 0x02, sequence: 0, position: 0x8 };
const fn card(team: u8, code: u32, location: u32, sequence: u32, position: u32) -> Card {
    Card { team, code, location, sequence, position }
}

#[test]
fn reset_disable_removes_the_permitted_counters_of_a_card_that_is_enabled_while_disabled() {
    // `card::reset(RESET_DISABLE, RESET_EVENT)` (run by `enable_field_effect(true)` on a disabled card) removes the
    // counters that a counter permit allowed (`counters[type][1]`), with MSG_REMOVE_COUNTER (0x66). A control change
    // under a global EFFECT_DISABLE toggles the field effects of the monster.
    run(&Scenario {
        name: "reset disable counters",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.GetFieldCard(0, LOCATION_MZONE, 0)
    a:EnableCounterPermit(0x1)
    Debug.Message('add', a:AddCounter(0x1, 2), a:GetCounter(0x1))
    local d = Effect.CreateEffect(e:GetHandler())
    d:SetType(EFFECT_TYPE_FIELD)
    d:SetCode(EFFECT_DISABLE)
    d:SetTargetRange(LOCATION_MZONE, LOCATION_MZONE)
    Duel.RegisterEffect(d, 0)
    Duel.AdjustInstantly()
    Debug.Message('disabled', a:IsDisabled())
    Debug.Message('control', Duel.GetControl(a, 1))
    Debug.Message('after', a:GetCounter(0x1), a:GetControler())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, card(0, 1, 0x04, 0, 0x1)],
        responses: &[resp(5), vec![0, 0x08, 0], vec![0xfe]],
        expect: &[0x0b, 0x65, 0x66],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn cannot_draw_stops_an_effect_draw_and_is_player_can_draw() {
    // `field::process(Draw)` returns 0 for a non-rule draw when the player is affected by EFFECT_CANNOT_DRAW (no card moves);
    // a rule draw (REASON_RULE) ignores it.
    run(&Scenario {
        name: "cannot draw",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local d = Effect.CreateEffect(e:GetHandler())
    d:SetType(EFFECT_TYPE_FIELD)
    d:SetCode(EFFECT_CANNOT_DRAW)
    d:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    d:SetTargetRange(1, 0)
    Duel.RegisterEffect(d, tp)
    Debug.Message('can', Duel.IsPlayerCanDraw(tp), Duel.IsPlayerCanDraw(tp, 1), Duel.IsPlayerCanDraw(1 - tp, 1))
    Debug.Message('draw', Duel.Draw(tp, 1, REASON_EFFECT), Duel.GetFieldGroupCount(tp, LOCATION_HAND, 0))
    Debug.Message('rule', Duel.Draw(tp, 1, REASON_RULE), Duel.GetFieldGroupCount(tp, LOCATION_HAND, 0))
    Debug.Message('other', Duel.Draw(1 - tp, 1, REASON_EFFECT))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[resp(5), vec![0, 0x08, 0], vec![0xfe]],
        expect: &[0x0b, 0x32, 0x5a],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn add_code_natives_and_is_summon_code() {
    // Card.GetOriginalCodeRule / IsOriginalCodeRule read the last EFFECT_ADD_CODE effect; Card.IsSummonCode applies the conditional
    // ADD_CODE / REMOVE_CODE / CHANGE_CODE effects (those with an operation) on top of the current names.
    run(&Scenario {
        name: "add code",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local f = Duel.GetFieldCard(tp, LOCATION_MZONE, 0)
    local own = f:GetOriginalCode()
    Debug.Message('before', f:GetOriginalCodeRule())
    Debug.Message('before2', f:IsOriginalCodeRule(own), f:IsOriginalCodeRule(777), f:IsSummonCode(nil, 0, tp, own), f:IsSummonCode(nil, 0, tp, 777))
    local a = Effect.CreateEffect(e:GetHandler())
    a:SetType(EFFECT_TYPE_SINGLE)
    a:SetCode(EFFECT_ADD_CODE)
    a:SetValue(777)
    f:RegisterEffect(a)
    Debug.Message('add1', f:GetOriginalCodeRule())
    Debug.Message('add2', f:IsOriginalCodeRule(own), f:IsOriginalCodeRule(777), f:IsOriginalCodeRule(1, 2, 777), f:IsCode(777), f:GetCode())
    Debug.Message('add3', f:IsSummonCode(nil, 0, tp, 777), f:IsSummonCode(nil, 0, tp, own, 5), f:IsSummonCode(nil, 0, tp, 5))
    local b = Effect.CreateEffect(e:GetHandler())
    b:SetType(EFFECT_TYPE_SINGLE)
    b:SetCode(EFFECT_ADD_CODE)
    b:SetValue(888)
    b:SetOperation(function(e, scard, sumtype, p) return sumtype == SUMMON_TYPE_FUSION end)
    f:RegisterEffect(b)
    local r = Effect.CreateEffect(e:GetHandler())
    r:SetType(EFFECT_TYPE_SINGLE)
    r:SetCode(EFFECT_REMOVE_CODE)
    r:SetValue(777)
    r:SetOperation(function(e, scard, sumtype, p) return sumtype == SUMMON_TYPE_SYNCHRO end)
    f:RegisterEffect(r)
    Debug.Message('cond1', f:IsSummonCode(nil, SUMMON_TYPE_FUSION, tp, 888), f:IsSummonCode(nil, 0, tp, 888), f:IsSummonCode(nil, SUMMON_TYPE_FUSION, tp, own))
    Debug.Message('cond2', f:IsSummonCode(nil, SUMMON_TYPE_SYNCHRO, tp, 777), f:IsSummonCode(nil, SUMMON_TYPE_SYNCHRO, tp, own), f:IsSummonCode(nil, SUMMON_TYPE_LINK, tp, 777))
    local ch = Effect.CreateEffect(e:GetHandler())
    ch:SetType(EFFECT_TYPE_SINGLE)
    ch:SetCode(EFFECT_CHANGE_CODE)
    ch:SetValue(999)
    ch:SetOperation(function(e, scard, sumtype, p) return sumtype == SUMMON_TYPE_XYZ end)
    f:RegisterEffect(ch)
    Debug.Message('cond3', f:IsSummonCode(nil, SUMMON_TYPE_XYZ, tp, 999), f:IsSummonCode(nil, SUMMON_TYPE_XYZ, tp, own), f:IsSummonCode(nil, SUMMON_TYPE_XYZ, tp, 777), f:IsSummonCode(nil, 0, tp, 999))
    Debug.Message('cond4', f:GetCode(), f:GetCode(nil, SUMMON_TYPE_XYZ, tp))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, card(0, 1, 0x04, 0, 0x1)],
        responses: &[resp(5), vec![0, 0x08, 0], vec![0xfe]],
        expect: &[0x0b, 0x32],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn resetting_a_unique_check_effect_clears_the_unique_state() {
    // `Card:ResetEffect(EFFECT_UNIQUE_CHECK, RESET_CODE)` removes the marker `Card:SetUniqueOnField` registered:
    // `card::remove_effect` takes the card out of the unique-card set and clears `unique_pos` / `unique_code`
    // (the port refused this with an assert).
    run(&Scenario {
        name: "unique removal",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local f = Duel.GetFieldCard(tp, LOCATION_MZONE, 0)
    f:SetUniqueOnField(1, 0, f:GetCode(), LOCATION_MZONE)
    Debug.Message('set', f:CheckUniqueOnField(tp, LOCATION_MZONE))
    f:ResetEffect(EFFECT_UNIQUE_CHECK, RESET_CODE)
    Debug.Message('reset', f:CheckUniqueOnField(tp, LOCATION_MZONE))
    f:SetUniqueOnField(1, 0, f:GetCode(), LOCATION_MZONE)
    Debug.Message('again', f:CheckUniqueOnField(tp, LOCATION_MZONE))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, card(0, 1, 0x04, 0, 0x1), card(0, 1, 0x04, 1, 0x1)],
        // the marker set again at the end violates the uniqueness: the controller chooses which twin to destroy
        responses: &[resp(5), vec![0, 0x08, 0], vec![0xfe], ocg_harness::prompt::cards_response(&[0]), vec![0xfe], resp(7)],
        expect: &[0x0b, 0x32],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn flip_summon_is_not_offered_against_a_unique_on_field_card() {
    // `card::is_can_be_flip_summoned` fails when `check_unique_onfield(this, player, LOCATION_MZONE)` finds a face-up twin: the
    // Set copy is left out of the idle prompt's list. The uniqueness is registered at run time (a Spell's operation), so the
    // twin is in the unique-card set.
    let script = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    for tc in aux.Next(g) do tc:SetUniqueOnField(1, 0, tc:GetCode(), LOCATION_MZONE) end
  end)
  c:RegisterEffect(e1)
end";
    run_with(&Scenario {
        name: "flip summon unique",
        script,
        cards: &[SPELL_HAND, card(0, 1, 0x04, 0, 0x1), card(0, 1, 0x04, 1, 0x8)],
        responses: &[resp(5), vec![0, 0x08, 0], vec![0xfe], resp(7)],
        expect: &[0x0b, 0x32],
        activations: None, draws: (0, 0),
    }, true, None);
}
