//! Slice T1: effect shapes that the gate used to refuse, checked against the oracle:
//! script-only custom-code field effects that carry an operation (`EFFECT_COST_REPLACE`),
//! `EFFECT_CANNOT_DISABLE_SUMMON` (code 26) as single and field effects, and `EFFECT_TYPE_GRANT`.

mod common;
use common::*;

const HAND: Card = Card {
    team: 0,
    code: 0,
    location: 0x02,
    sequence: 0,
    position: 0x8,
};
const MZONE: Card = Card {
    team: 0,
    code: 0,
    location: 0x04,
    sequence: 1,
    position: 0x1,
};

#[test]
fn a_custom_code_field_effect_with_a_range_and_an_operation_is_found_by_the_script() {
    run_with(
        &Scenario {
            name: "cost replace shape",
            script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetDescription(aux.Stringid(84012625, 1))
  e2:SetType(EFFECT_TYPE_FIELD)
  e2:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
  e2:SetCode(EFFECT_COST_REPLACE)
  e2:SetRange(LOCATION_HAND)
  e2:SetTargetRange(1, 0)
  e2:SetCondition(function(e) return e:GetHandler():IsAbleToRemoveAsCost() end)
  e2:SetValue(function(base, extracon, e, tp) return tp == 0 end)
  e2:SetOperation(function(base) Debug.Message('cost replace operation', base:GetHandler():GetLocation()) end)
  c:RegisterEffect(e2)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e3:SetOperation(function(e, tp)
    for _, eff in ipairs({Duel.GetPlayerEffect(0, EFFECT_COST_REPLACE)}) do
      Debug.Message('found', eff:GetValue()(eff, nil, eff, 0))
      eff:GetOperation()(eff)
    end
    Debug.Message('opponent', #{Duel.GetPlayerEffect(1, EFFECT_COST_REPLACE)})
  end)
  Duel.RegisterEffect(e3, 0)
end",
            cards: &[HAND],
            responses: &[resp(7)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn cannot_disable_summon_on_the_card_skips_the_summon_window() {
    run_with(
        &Scenario {
            name: "cannot disable summon single",
            script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_SINGLE)
  e1:SetCode(EFFECT_CANNOT_DISABLE_SUMMON)
  e1:SetProperty(EFFECT_FLAG_CANNOT_DISABLE+EFFECT_FLAG_UNCOPYABLE)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_SUMMON_SUCCESS)
  e2:SetOperation(function(e, tp) Debug.Message('summon success', e:GetHandler():IsHasEffect(EFFECT_CANNOT_DISABLE_SUMMON) ~= nil) end)
  c:RegisterEffect(e2)
end",
            cards: &[HAND],
            responses: &[resp(0), vec![0, 0x04, 0], resp(-1)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn cannot_disable_summon_as_a_field_effect_applies_to_the_cards_it_targets() {
    run_with(
        &Scenario {
            name: "cannot disable summon field",
            script: "function s.initial_effect(c)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD)
  e3:SetCode(EFFECT_CANNOT_DISABLE_SUMMON)
  e3:SetRange(LOCATION_HAND)
  e3:SetProperty(EFFECT_FLAG_IGNORE_RANGE+EFFECT_FLAG_SET_AVAILABLE)
  e3:SetTarget(function(e, c) return c:IsLevelBelow(4) end)
  c:RegisterEffect(e3)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_SUMMON_SUCCESS)
  e2:SetOperation(function(e, tp) Debug.Message('summon success', e:GetHandler():IsHasEffect(EFFECT_CANNOT_DISABLE_SUMMON) ~= nil) end)
  c:RegisterEffect(e2)
end",
            cards: &[HAND],
            responses: &[resp(0), vec![0, 0x04, 0], resp(-1)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

fn grant_script(extra: &str) -> &'static str {
    let script = format!(
        "function s.initial_effect(c)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e3:SetOperation(function(e, tp)
    local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    Debug.Message('before', m:GetAttack(), m:GetCardEffect(EFFECT_UPDATE_ATTACK) ~= nil)
    local ge = Effect.CreateEffect(e:GetHandler())
    local ce = Effect.CreateEffect(e:GetHandler())
    ce:SetType(EFFECT_TYPE_SINGLE) ce:SetCode(EFFECT_UPDATE_ATTACK) ce:SetValue(700)
    ge:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_GRANT)
    ge:SetTargetRange(LOCATION_MZONE, 0)
    ge:SetTarget(function(e, c) return c:IsLevelBelow(4) end)
    ge:SetLabelObject(ce)
    {extra}
    Duel.RegisterEffect(ge, tp)
    Duel.Readjust()
    Debug.Message('granted', m:GetAttack(), #{{m:GetCardEffect(EFFECT_UPDATE_ATTACK)}})
  end)
  Duel.RegisterEffect(e3, 0)
  local e4 = Effect.CreateEffect(c)
  e4:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e4:SetCode(EVENT_PHASE+PHASE_END)
  e4:SetOperation(function(e, tp)
    local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    Debug.Message('end phase', m and m:GetAttack(), m and #{{m:GetCardEffect(EFFECT_UPDATE_ATTACK)}})
  end)
  Duel.RegisterEffect(e4, 0)
end"
    );
    Box::leak(script.into_boxed_str())
}

#[test]
fn a_grant_effect_gives_its_label_effect_to_the_cards_it_targets() {
    run_with(
        &Scenario {
            name: "grant",
            script: grant_script(""),
            cards: &[MZONE],
            responses: &[resp(7)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn a_grant_effect_stops_giving_when_it_is_reset() {
    run_with(
        &Scenario {
            name: "grant reset",
            script: grant_script("ge:SetReset(RESET_PHASE+PHASE_END)"),
            cards: &[MZONE],
            responses: &[resp(7), resp(-1)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn a_grant_effect_follows_its_condition() {
    run_with(
        &Scenario {
            name: "grant condition",
            script: grant_script(
                "ge:SetCondition(function(e) return Duel.GetCurrentPhase() == PHASE_MAIN1 end)",
            ),
            cards: &[MZONE],
            responses: &[resp(7), resp(-1)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}
