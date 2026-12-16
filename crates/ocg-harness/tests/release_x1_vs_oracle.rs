//! Slice X1: further differential scenarios for `EFFECT_EXTRA_RELEASE` (153), `EFFECT_EXTRA_RELEASE_SUM` (155)
//! and `EFFECT_EXTRA_RELEASE_NONSUM` (158): cost releases through an activated effect, tribute summons,
//! ritual / fusion material lists and count-limit variants. Complements `release_v1_vs_oracle.rs`.
//!
//! The effects sit on the synthetic card in the hand (a ranged field effect targeting the opponent's
//! Monster Zone); each scenario runs a `Duel.*` sequence at the start of the Main Phase 1 and compares every
//! `process` call, as the other `*_vs_oracle` files do.

mod common;
use common::*;

const fn card(team: u8, code: u32, location: u32, sequence: u32, position: u32) -> Card {
    Card {
        team,
        code,
        location,
        sequence,
        position,
    }
}

const SYNTH_HAND: Card = card(0, 0, 0x02, 0, 0x8);

fn mine(sequence: u32) -> Card {
    card(0, 1, 0x04, sequence, 0x1)
}

fn theirs(sequence: u32) -> Card {
    card(1, 1, 0x04, sequence, 0x1)
}

/// The response of a card selection prompt: indexes of the offered cards, one byte each.
fn pick(indexes: &[u8]) -> Vec<u8> {
    let mut v = vec![2, 0, 0, 0];
    v.extend((indexes.len() as u32).to_le_bytes());
    v.extend_from_slice(indexes);
    v
}

/// The response of a select-or-unselect prompt: the index into the offered cards followed by the already chosen ones.
fn unsel(index: u8) -> Vec<u8> {
    vec![1, 0, 0, 0, index, 0, 0, 0]
}

const LEVEL5: &str = "  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_SINGLE) e0:SetCode(EFFECT_UPDATE_LEVEL) e0:SetValue(1)
  c:RegisterEffect(e0)
";

/// The extra-release effect on the opponent's monsters: `code` is the constant, `value` the Lua value expression.
fn extra_effect(code: &str, value: &str, count_limit: bool) -> String {
    let limit = if count_limit {
        "ex:SetCountLimit(1)"
    } else {
        ""
    };
    format!(
        "  local ex = Effect.CreateEffect(c)
  ex:SetType(EFFECT_TYPE_FIELD) ex:SetCode({code}) ex:SetRange(LOCATION_HAND) ex:SetTargetRange(0, LOCATION_MZONE)
  {limit}
  ex:SetValue({value})
  c:RegisterEffect(ex)
"
    )
}

const VALUE_FN: &str =
    "function(e, re, r, rp) Debug.Message('value', re ~= nil, r, rp) return true end";

/// A script with `setup` in `initial_effect` and `op` run at the start of Main Phase 1 (`tp` = 0).
fn script(setup: &str, op: &str) -> &'static str {
    leak(format!(
        "function s.initial_effect(c)
{setup}
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e3:SetOperation(function(e, tp)
{op}
  end)
  Duel.RegisterEffect(e3, 0)
end"
    ))
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn go(
    name: &'static str,
    script: &'static str,
    cards: &[Card],
    responses: &[Vec<u8>],
    expect: &[u8],
) {
    run_with(
        &Scenario {
            name,
            script,
            cards,
            responses,
            expect,
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

const LOG_COUNT: &str = "    Debug.Message('limit left', ex:CheckCountLimit(tp))";

const HAND_CARD: &str = "    local c = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()\n";

/// Like `extra_effect` but with an arbitrary count limit.
fn extra_limited(code: &str, value: &str, limit: u32) -> String {
    extra_effect(code, value, true).replace("SetCountLimit(1)", &format!("SetCountLimit({limit})"))
}

#[test]
fn cost_release_through_the_nonsum_card_with_a_limit_of_two() {
    let op = format!(
        "    local g = Duel.SelectReleaseGroup(tp, nil, 2, 2, nil)
    Debug.Message('selected', g:GetCount())
    Duel.Release(g, REASON_COST)
{LOG_COUNT}
    Debug.Message('after', Duel.GetReleaseGroupCount(tp), Duel.CheckReleaseGroup(tp, nil, 2, nil))"
    );
    for (name, r) in [
        ("limit2 pick opp", vec![unsel(2), unsel(0)]),
        ("limit2 pick own", vec![unsel(0), unsel(0)]),
    ] {
        go(
            name,
            script(
                &extra_limited("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, 2),
                &op,
            ),
            &[SYNTH_HAND, mine(0), mine(1), theirs(0), theirs(1)],
            &r,
            &[0x1a, 0x32],
        );
    }
}

#[test]
fn cost_release_of_the_extra_release_card_with_a_count_limit() {
    let op = format!(
        "    local g = Duel.SelectReleaseGroup(tp, nil, 1, 1, nil)
    Debug.Message('selected', g:GetCount(), g:GetFirst():GetControler())
    Duel.Release(g, REASON_COST)
{LOG_COUNT}"
    );
    go(
        "extra release limited",
        script(&extra_effect("EFFECT_EXTRA_RELEASE", "1", true), &op),
        &[SYNTH_HAND, mine(0), theirs(0)],
        &[pick(&[0])],
        &[0x0f, 0x32],
    );
}

#[test]
fn nonsum_card_released_by_effect_reason_is_not_offered_through_the_cost_value() {
    let op = "    Debug.Message('cost', Duel.GetReleaseGroupCount(tp), Duel.GetReleaseGroup(tp, false, false, REASON_COST):GetCount())
    Debug.Message('effect', Duel.GetReleaseGroup(tp, false, false, REASON_EFFECT):GetCount(), Duel.GetReleaseGroup(tp, false, false, REASON_SUMMON):GetCount())";
    go(
        "reason values",
        script(
            &extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, true),
            op,
        ),
        &[SYNTH_HAND, mine(0), theirs(0)],
        &[],
        &[0x0b],
    );
    go(
        "reason values sum",
        script(
            &extra_effect("EFFECT_EXTRA_RELEASE_SUM", VALUE_FN, true),
            op,
        ),
        &[SYNTH_HAND, mine(0), theirs(0)],
        &[],
        &[0x0b],
    );
}

#[test]
fn release_with_a_filter_and_exclusion_keeps_the_extra_cards() {
    let op = "    local ex = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    Debug.Message('filter', Duel.CheckReleaseGroup(tp, function(c) return c:GetControler() == 1 end, 1, ex), Duel.CheckReleaseGroup(tp, nil, 2, ex), Duel.CheckReleaseGroup(tp, nil, 1, nil, 2))
    local g = Duel.SelectReleaseGroup(tp, function(c) return c:GetControler() == 1 end, 1, 1, ex)
    Debug.Message('selected', g:GetCount())";
    go(
        "filter except",
        script(
            &extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, true),
            op,
        ),
        &[SYNTH_HAND, mine(0), theirs(0), theirs(1)],
        &[unsel(0)],
        &[0x1a],
    );
}

#[test]
fn ritual_and_fusion_material_lists_with_extra_release_effects() {
    let op = "    local rg = Duel.GetRitualMaterial(tp)
    Debug.Message('ritual', rg:GetCount())
    local fg = Duel.GetFusionMaterial(tp)
    Debug.Message('fusion', fg:GetCount())
    Debug.Message('release', Duel.GetReleaseGroupCount(tp))";
    for code in [
        "EFFECT_EXTRA_RELEASE",
        "EFFECT_EXTRA_RELEASE_SUM",
        "EFFECT_EXTRA_RELEASE_NONSUM",
    ] {
        go(
            code,
            script(&extra_effect(code, "1", true), op),
            &[SYNTH_HAND, mine(0), theirs(0), theirs(1)],
            &[],
            &[0x0b],
        );
    }
}

#[test]
fn releasing_ritual_material_from_the_extra_release_list() {
    let op = "    local rg = Duel.GetRitualMaterial(tp)
    Debug.Message('ritual', rg:GetCount())
    Duel.ReleaseRitualMaterial(rg)
    Debug.Message('after', Duel.GetFieldGroupCount(tp, LOCATION_MZONE, LOCATION_MZONE))
    Debug.Message('limit', ex:CheckCountLimit(tp))";
    go(
        "ritual release extra",
        script(&extra_effect("EFFECT_EXTRA_RELEASE", "1", true), op),
        &[SYNTH_HAND, mine(0), theirs(0)],
        &[],
        &[0x0b, 0x32],
    );
    go(
        "ritual release nonsum",
        script(
            &extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, true),
            op,
        ),
        &[SYNTH_HAND, mine(0), theirs(0)],
        &[],
        &[0x0b, 0x32],
    );
}

#[test]
fn tribute_counts_and_checks_for_the_summoned_card() {
    let op = format!(
        "{HAND_CARD}    Debug.Message('tribute', Duel.GetTributeCount(c), Duel.GetTributeGroup(c):GetCount(), Duel.CheckTribute(c, 1), Duel.CheckTribute(c, 2), Duel.CheckTribute(c, 3), Duel.CheckTribute(c, 1, 2))"
    );
    for code in [
        "EFFECT_EXTRA_RELEASE",
        "EFFECT_EXTRA_RELEASE_SUM",
        "EFFECT_EXTRA_RELEASE_NONSUM",
    ] {
        go(
            code,
            script(&extra_effect(code, "1", true), &op),
            &[SYNTH_HAND, mine(0), theirs(0), theirs(1)],
            &[],
            &[0x0b],
        );
    }
}

#[test]
fn select_tribute_with_a_sum_card_and_a_limit_of_two() {
    let op = format!(
        "{HAND_CARD}    local g = Duel.SelectTribute(tp, c, 2, 2)
    Debug.Message('tribute', g:GetCount())
    Duel.Release(g, REASON_COST)
{LOG_COUNT}"
    );
    go(
        "tribute sum limit2",
        script(&extra_limited("EFFECT_EXTRA_RELEASE_SUM", "1", 2), &op),
        &[SYNTH_HAND, mine(0), theirs(0), theirs(1)],
        &[unsel(1), unsel(0)],
        &[0x1a, 0x32],
    );
}

#[test]
fn an_advance_summon_with_two_level_tributes_and_a_sum_card() {
    // level 7 needs two tributes
    let lvl7 = LEVEL5.replace("SetValue(1)", "SetValue(3)");
    let setup = format!(
        "{lvl7}{}",
        extra_effect("EFFECT_EXTRA_RELEASE_SUM", "1", true)
    );
    let s = leak(format!(
        "function s.initial_effect(c)
{setup}
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e3:SetOperation(function(e, tp)
    Debug.Message('summonable', c:IsSummonable(true, nil), c:GetLevel(), Duel.GetTributeCount(c))
  end)
  Duel.RegisterEffect(e3, 0)
  local e4 = Effect.CreateEffect(c)
  e4:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e4:SetCode(EVENT_SUMMON_SUCCESS)
  e4:SetOperation(function(e, tp) Debug.Message('summoned', ex:CheckCountLimit(tp)) end)
  Duel.RegisterEffect(e4, 0)
end"
    ));
    go(
        "advance two with sum",
        s,
        &[SYNTH_HAND, mine(0), theirs(0)],
        &[resp(0)],
        &[0x0b],
    );
    go(
        "advance two with sum pick",
        s,
        &[SYNTH_HAND, mine(0), mine(1), theirs(0)],
        &[resp(0), unsel(0), unsel(1)],
        &[0x1a, 0x32],
    );
}

#[test]
fn an_advance_summon_with_a_nonsum_card_does_not_use_it() {
    let setup = format!(
        "{LEVEL5}{}",
        extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, true)
    );
    let s = leak(format!(
        "function s.initial_effect(c)
{setup}
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e3:SetOperation(function(e, tp)
    Debug.Message('summonable', c:IsSummonable(true, nil), Duel.GetTributeCount(c), Duel.CheckTribute(c, 1))
  end)
  Duel.RegisterEffect(e3, 0)
end"
    ));
    go("advance nonsum", s, &[SYNTH_HAND, theirs(0)], &[], &[0x0b]);
    go(
        "advance nonsum own",
        s,
        &[SYNTH_HAND, mine(0), theirs(0)],
        &[resp(0), pick(&[0])],
        &[0x14, 0x32],
    );
}

#[test]
fn an_activated_effect_pays_a_cost_with_the_extra_release_card() {
    // an ignition effect of a monster on the field whose cost releases one card
    let setup = format!(
        "{}  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetCost(function(e, tp, eg, ep, ev, re, r, rp, chk)
    local f = function(c) return c ~= e:GetHandler() end
    if chk == 0 then return Duel.CheckReleaseGroup(tp, f, 1, nil) end
    local g = Duel.SelectReleaseGroup(tp, f, 1, 1, nil)
    Duel.Release(g, REASON_COST)
  end)
  e1:SetOperation(function(e, tp) Debug.Message('resolved', ex:CheckCountLimit(tp)) end)
  c:RegisterEffect(e1)
",
        extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, true)
            .replace("LOCATION_HAND", "LOCATION_MZONE")
    );
    let s = leak(format!("function s.initial_effect(c)\n{setup}end"));
    let on_field = card(0, 0, 0x04, 0, 0x1);
    go(
        "cost activation",
        s,
        &[on_field, mine(1), theirs(0)],
        &[resp(5), unsel(1)],
        &[0x0b, 0x1a, 0x32],
    );
}
