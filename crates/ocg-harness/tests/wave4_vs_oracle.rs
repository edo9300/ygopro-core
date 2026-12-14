//! Differential scenarios of the "wave4" work: `core.summon_depth` (nested Normal Summon), natives no sweep reached, and the
//! PhaseEvent step-26 clearing. Each scenario must give the same messages in both cores.

mod common;
use common::*;

const fn card(team: u8, code: u32, location: u32, sequence: u32, position: u32) -> Card {
    Card { team, code, location, sequence, position }
}

#[test]
fn a_summon_inside_a_summon_procedure_operation_is_nested() {
    // `SummonRule` counts its nesting in `core.summon_depth` (step 0 raises it, steps 5/8/10 lower it): a Normal Summon started
    // by the operation of another Summon's procedure stops at step 8 (no placement, no summon count, no events) and is not
    // cancelable. Without the counter the inner Summon is fully carried out.
    run_with(
        &Scenario {
            name: "nested summon",
            script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(function(c) return c ~= e:GetHandler() end, nil)
    local m, n = g:GetFirst(), g:GetNext()
    local pe = Effect.CreateEffect(m)
    pe:SetType(EFFECT_TYPE_SINGLE) pe:SetProperty(EFFECT_FLAG_CANNOT_DISABLE+EFFECT_FLAG_UNCOPYABLE)
    pe:SetCode(EFFECT_SUMMON_PROC) pe:SetValue(SUMMON_TYPE_TRIBUTE+0x100)
    pe:SetCondition(function(e, c) return c == nil or true end)
    pe:SetOperation(function(e, tp, eg, ep, ev, re, r, rp, c)
      Debug.Message('outer op', Duel.IsSummonCancelable(), Duel.GetActivityCount(tp, ACTIVITY_NORMALSUMMON))
      Duel.Summon(tp, n, true, nil)
      Debug.Message('inner done', n:GetLocation(), Duel.IsSummonCancelable(), Duel.GetActivityCount(tp, ACTIVITY_NORMALSUMMON))
    end)
    m:RegisterEffect(pe)
    Duel.Summon(tp, m, false, pe, 0, 0x7)
    Debug.Message('after', m:GetLocation(), n:GetLocation(), Duel.GetActivityCount(tp, ACTIVITY_NORMALSUMMON), Duel.GetFlagEffect(tp, 1))
  end)
  c:RegisterEffect(e1)
end",
            cards: &[card(0, 0, 0x02, 0, 0x8), card(0, 1, 0x02, 1, 0x8), card(0, 1, 0x02, 2, 0x8)],
            responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
            expect: &[0x0b],
            activations: Some(1),
            draws: (0, 0),
        },
        true,
        None,
    );
}
