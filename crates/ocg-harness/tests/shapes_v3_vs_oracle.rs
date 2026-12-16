//! Slice V3: shapes the wide sweep showed refused and that stock cards rarely reach, each run in both cores with the same
//! scripted responses: `EFFECT_RCOUNTER_REPLACE`, global triggers, counter events, custom marker effects with a condition
//! and an operation, global auras (type adders, discard restrictions, `EFFECT_DEVINE_LIGHT`), `EFFECT_SSET_COST` and a
//! trigger whose range is the Deck. Message bytes, log lines and the visible state at every prompt must agree.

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
const HAND2: Card = Card {
    team: 0,
    code: 1,
    location: 0x02,
    sequence: 2,
    position: 0x8,
};
const DECK0: Card = Card {
    team: 0,
    code: 1,
    location: 0x01,
    sequence: 0,
    position: 0x8,
};
const DECK1: Card = Card {
    team: 0,
    code: 1,
    location: 0x01,
    sequence: 1,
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

/// `run_spell` for an operation that Special Summons a monster: a Monster Zone prompt follows the two chain windows of the activation.
fn run_spell_summoning(name: &'static str, body: &str, list: Vec<Card>, yes: u8) {
    run(&Scenario {
        name,
        script: spell_script(body),
        cards: cards(list),
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            vec![0, 0x04, 0],
            resp(1),
            vec![0xff, yes],
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

/// Activate the spell (place prompt for its zone), then pass every window; `yes` answers a yes/no prompt.
fn run_spell(name: &'static str, body: &str, list: Vec<Card>, yes: u8) {
    run(&Scenario {
        name,
        script: spell_script(body),
        cards: cards(list),
        responses: &[resp(5), vec![0, 0x08, 0], vec![0xff, yes]],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

// ---- EFFECT_RCOUNTER_REPLACE ----

const RCOUNTER_BODY: &str = "local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    m:AddCounter(0x1, 2)
    Debug.Message('can before', Duel.IsCanRemoveCounter(tp, 1, 0, 0x1, 3, REASON_COST), m:IsCanRemoveCounter(tp, 0x1, 3, REASON_COST))
    local er = Effect.CreateEffect(c)
    er:SetDescription(1234)
    er:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
    er:SetCode(EFFECT_RCOUNTER_REPLACE+0x1)
    er:SetCondition(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('rcon', tp, ep, ev, r, rp) return ev >= 3 end)
    er:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('rop', tp, ep, ev, r, rp) end)
    Duel.RegisterEffect(er, tp)
    Debug.Message('can after', Duel.IsCanRemoveCounter(tp, 1, 0, 0x1, 3, REASON_COST), m:IsCanRemoveCounter(tp, 0x1, 3, REASON_COST), Duel.IsCanRemoveCounter(tp, 1, 0, 0x1, 2, REASON_COST))
    Debug.Message('removed', Duel.RemoveCounter(tp, 1, 0, 0x1, 3, REASON_COST))
    Debug.Message('left', m:GetCounter(0x1))
    Debug.Message('removed2', Duel.RemoveCounter(tp, 1, 0, 0x1, 2, REASON_COST))
    Debug.Message('left2', m:GetCounter(0x1))";

#[test]
fn counter_removal_replacement_is_offered_and_may_be_declined() {
    run_spell(
        "rcounter replace yes",
        RCOUNTER_BODY,
        vec![SPELL_HAND, MZONE0],
        1,
    );
    run_spell(
        "rcounter replace no",
        RCOUNTER_BODY,
        vec![SPELL_HAND, MZONE0],
        0,
    );
}

// ---- counter events ----

#[test]
fn counter_events_trigger_the_card_and_the_field() {
    let body = "local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    m:EnableCounterPermit(0x1)
    local ea = Effect.CreateEffect(m)
    ea:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_F)
    ea:SetCode(EVENT_ADD_COUNTER+0x1)
    ea:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('added', ev, r, rp) end)
    m:RegisterEffect(ea)
    local er = Effect.CreateEffect(m)
    er:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
    er:SetCode(EVENT_REMOVE_COUNTER+0x1)
    er:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('removed event', ev, r, rp) end)
    Duel.RegisterEffect(er, tp)
    local et = Effect.CreateEffect(m)
    et:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_F)
    et:SetCode(EVENT_REMOVE_COUNTER+0x1)
    et:SetRange(LOCATION_MZONE)
    et:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('removed trigger', ev, r, rp) end)
    m:RegisterEffect(et)
    Debug.Message('added?', m:AddCounter(0x1, 2))
    Debug.Message('removed?', Duel.RemoveCounter(tp, 1, 0, 0x1, 1, REASON_EFFECT))
    Debug.Message('left', m:GetCounter(0x1))";
    run_spell("counter events", body, vec![SPELL_HAND, MZONE0], 0);
}

// ---- global triggers, custom markers ----

#[test]
fn global_triggers_fire_on_summon_events() {
    let body = "local g = Effect.CreateEffect(c)
    g:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_F)
    g:SetCode(EVENT_SPSUMMON_SUCCESS)
    g:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('global forced', eg:GetCount(), tp, ep, r, rp) end)
    Duel.RegisterEffect(g, tp)
    local o = Effect.CreateEffect(c)
    o:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_O)
    o:SetCode(EVENT_SPSUMMON_SUCCESS)
    o:SetCondition(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('optional cond', tp, ep) return true end)
    o:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('global optional', eg:GetCount(), tp, ep) end)
    Duel.RegisterEffect(o, tp)
    local h = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    Debug.Message('summoned', Duel.SpecialSummon(h, 0, tp, tp, false, false, POS_FACEUP))";
    run_spell_summoning("global triggers", body, vec![SPELL_HAND, HAND1, HAND2], 1);
    run_spell_summoning(
        "global triggers no",
        body,
        vec![SPELL_HAND, HAND1, HAND2],
        0,
    );
}

#[test]
fn custom_marker_effects_may_carry_a_condition_and_an_operation() {
    let body = "local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local e1 = Effect.CreateEffect(c)
    e1:SetType(EFFECT_TYPE_SINGLE)
    e1:SetCode(2097153)
    e1:SetCondition(function(e) Debug.Message('single cond') return true end)
    e1:SetOperation(function(e) Debug.Message('single op') end)
    m:RegisterEffect(e1)
    Debug.Message('has', m:IsHasEffect(2097153) ~= nil)
    local e2 = Effect.CreateEffect(c)
    e2:SetType(EFFECT_TYPE_FIELD)
    e2:SetCode(2097154)
    e2:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    e2:SetTargetRange(1, 0)
    Duel.RegisterEffect(e2, tp)
    Debug.Message('player affected', Duel.IsPlayerAffectedByEffect(tp, 2097154) ~= nil, Duel.IsPlayerAffectedByEffect(1 - tp, 2097154) ~= nil)";
    run_spell("custom markers", body, vec![SPELL_HAND, MZONE0], 0);
}

// ---- global auras ----

#[test]
fn global_auras_of_the_sweep_codes() {
    let body = "local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local h = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    Debug.Message('type before', m:GetType(), h:IsDiscardable(), Duel.IsPlayerCanDiscardDeck(tp, 1))
    local t = Effect.CreateEffect(c)
    t:SetType(EFFECT_TYPE_FIELD)
    t:SetCode(EFFECT_ADD_TYPE)
    t:SetTargetRange(LOCATION_MZONE, 0)
    t:SetValue(TYPE_TUNER)
    Duel.RegisterEffect(t, tp)
    local d1 = Effect.CreateEffect(c)
    d1:SetType(EFFECT_TYPE_FIELD)
    d1:SetCode(EFFECT_CANNOT_DISCARD_HAND)
    d1:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    d1:SetTargetRange(1, 0)
    d1:SetValue(function(e, re, r, rp) Debug.Message('discard hand value', r, rp) return true end)
    Duel.RegisterEffect(d1, tp)
    local d2 = Effect.CreateEffect(c)
    d2:SetType(EFFECT_TYPE_FIELD)
    d2:SetCode(EFFECT_CANNOT_DISCARD_DECK)
    d2:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    d2:SetTargetRange(1, 0)
    Duel.RegisterEffect(d2, tp)
    local ts = Effect.CreateEffect(c)
    ts:SetType(EFFECT_TYPE_FIELD)
    ts:SetCode(EFFECT_CANNOT_TURN_SET)
    ts:SetTargetRange(LOCATION_MZONE, LOCATION_MZONE)
    Duel.RegisterEffect(ts, tp)
    Debug.Message('type after', m:GetType(), h:IsDiscardable(), Duel.IsPlayerCanDiscardDeck(tp, 1), m:IsCanTurnSet())
    Debug.Message('discard', Duel.DiscardDeck(tp, 1, REASON_EFFECT))";
    run_spell(
        "global auras",
        body,
        vec![SPELL_HAND, MZONE0, HAND1, DECK0, DECK1],
        0,
    );
}

#[test]
fn light_of_intervention_forces_face_up_positions() {
    let body = "local h = Duel.GetFieldGroup(tp, LOCATION_HAND, 0)
    local first = h:GetFirst()
    local li = Effect.CreateEffect(c)
    li:SetType(EFFECT_TYPE_FIELD)
    li:SetCode(EFFECT_DEVINE_LIGHT)
    li:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    li:SetTargetRange(1, 1)
    Duel.RegisterEffect(li, tp)
    Debug.Message('can spsummon facedown', first:IsCanBeSpecialSummoned(e, 0, tp, false, false, POS_FACEDOWN_DEFENSE))
    Debug.Message('summoned', Duel.SpecialSummon(first, 0, tp, tp, false, false, POS_FACEDOWN_DEFENSE))
    Debug.Message('position', first:GetPosition(), first:IsFaceup())
    local second = h:GetNext()
    Debug.Message('summonable', second:IsSummonable(true, nil))";
    run_spell(
        "light of intervention",
        body,
        vec![SPELL_HAND, HAND1, HAND2],
        0,
    );
}

// ---- EFFECT_SSET_COST ----

#[test]
fn spell_set_cost_effects_are_checked_and_their_operation_runs() {
    let body = "local h = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    local sc = Effect.CreateEffect(c)
    sc:SetType(EFFECT_TYPE_FIELD)
    sc:SetCode(EFFECT_SSET_COST)
    sc:SetTargetRange(LOCATION_HAND, 0)
    sc:SetCost(function(e, c, tp) Debug.Message('sset cost check', c:GetCode(), tp) return COSTRESULT end)
    sc:SetOperation(function(e, tp) Debug.Message('sset cost op', tp) end)
    Duel.RegisterEffect(sc, tp)
    Debug.Message('setable', h:IsSSetable(true))
    Debug.Message('set', Duel.SSet(tp, h))";
    run_spell(
        "sset cost",
        &body.replace("COSTRESULT", "true"),
        vec![SPELL_HAND, HAND1],
        0,
    );
    run_spell(
        "sset cost refused",
        &body.replace("COSTRESULT", "false"),
        vec![SPELL_HAND, HAND1],
        0,
    );
}

// ---- triggers whose range is the Deck ----

#[test]
fn a_trigger_with_a_deck_range_activates_from_the_deck() {
    let body = "local d = Duel.GetFieldGroup(tp, LOCATION_DECK, 0):GetFirst()
    local et = Effect.CreateEffect(d)
    et:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_F)
    et:SetCode(EVENT_SPSUMMON_SUCCESS)
    et:SetRange(LOCATION_DECK)
    et:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('deck trigger', eg:GetCount(), e:GetHandler():GetLocation()) end)
    d:RegisterEffect(et)
    local h = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    Debug.Message('summoned', Duel.SpecialSummon(h, 0, tp, tp, false, false, POS_FACEUP))";
    run_spell_summoning("deck trigger", body, vec![SPELL_HAND, HAND1, DECK0], 0);
}
