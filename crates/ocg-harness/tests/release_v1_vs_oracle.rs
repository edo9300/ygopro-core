//! Slice V1: differential scenarios for the release-selection machinery: `EFFECT_EXTRA_RELEASE`,
//! `EFFECT_EXTRA_RELEASE_SUM` and `EFFECT_EXTRA_RELEASE_NONSUM` through `Duel.GetReleaseGroup*`,
//! `Duel.CheckReleaseGroup*`, `Duel.SelectReleaseGroup*`, `Duel.SelectTribute` and the Advance Summon / Set.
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

fn theirs_down(sequence: u32) -> Card {
    card(1, 1, 0x04, sequence, 0x8)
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

#[test]
fn release_group_counts_and_checks_see_the_nonsum_cards() {
    let op = "    Debug.Message('count', Duel.GetReleaseGroupCount(tp), Duel.GetReleaseGroupCount(tp, true), Duel.GetReleaseGroupCount(tp, false, true), Duel.GetReleaseGroupCount(1))
    local g = Duel.GetReleaseGroup(tp)
    Debug.Message('group', g:GetCount(), Duel.GetReleaseGroup(tp, false, true):GetCount(), Duel.GetReleaseGroup(tp, true, false, REASON_EFFECT):GetCount())
    Debug.Message('check', Duel.CheckReleaseGroup(tp, nil, 1, nil), Duel.CheckReleaseGroup(tp, nil, 2, nil), Duel.CheckReleaseGroup(tp, nil, 3, nil), Duel.CheckReleaseGroupEx(tp, nil, 3, nil))
    Debug.Message('filtered', Duel.CheckReleaseGroup(tp, function(c) return c:GetControler() == 1 end, 1, nil), Duel.CheckReleaseGroup(tp, function(c) return c:GetControler() == 1 end, 2, nil))";
    go(
        "release counts nonsum",
        script(
            &extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, true),
            op,
        ),
        &[SYNTH_HAND, mine(0), theirs(0), theirs(1)],
        &[],
        &[0x0b],
    );
}

#[test]
fn release_group_counts_with_extra_release_and_unconditional_values() {
    let op = "    Debug.Message('count', Duel.GetReleaseGroupCount(tp), Duel.GetReleaseGroup(tp):GetCount())
    Debug.Message('check', Duel.CheckReleaseGroup(tp, nil, 2, nil), Duel.CheckReleaseGroup(tp, nil, 3, nil), Duel.CheckReleaseGroup(tp, nil, 4, nil))";
    go(
        "release counts extra",
        script(&extra_effect("EFFECT_EXTRA_RELEASE", "1", false), op),
        &[SYNTH_HAND, mine(0), theirs(0), theirs(1)],
        &[],
        &[0x0b],
    );
    go(
        "release counts nonsum numeric",
        script(&extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", "1", false), op),
        &[SYNTH_HAND, mine(0), theirs(0), theirs(1)],
        &[],
        &[0x0b],
    );
    go(
        "release counts nonsum refused",
        script(
            &extra_effect(
                "EFFECT_EXTRA_RELEASE_NONSUM",
                "function(e, re, r, rp) return false end",
                false,
            ),
            op,
        ),
        &[SYNTH_HAND, mine(0), theirs(0)],
        &[],
        &[0x0b],
    );
}

#[test]
fn a_facedown_opponent_monster_is_listed_only_without_a_filter() {
    let op = "    Debug.Message('count', Duel.GetReleaseGroupCount(tp), Duel.GetReleaseGroup(tp):GetCount())
    Debug.Message('check', Duel.CheckReleaseGroup(tp, aux.TRUE, 1, nil), Duel.CheckReleaseGroup(tp, aux.TRUE, 2, nil))";
    go(
        "release facedown",
        script(&extra_effect("EFFECT_EXTRA_RELEASE", "1", false), op),
        &[SYNTH_HAND, mine(0), theirs_down(0)],
        &[],
        &[0x0b],
    );
}

#[test]
fn selecting_the_nonsum_card_spends_its_count_limit() {
    let op = format!(
        "    local g = Duel.SelectReleaseGroup(tp, nil, 1, 1, nil)
    Debug.Message('selected', g:GetCount(), g:GetFirst():GetControler())
    Duel.Release(g, REASON_COST)
{LOG_COUNT}"
    );
    for (name, idx) in [
        ("select release nonsum first", 0u8),
        ("select release nonsum second", 1),
        ("select release nonsum third", 2),
    ] {
        go(
            name,
            script(
                &extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, true),
                &op,
            ),
            &[SYNTH_HAND, mine(0), theirs(0), theirs(1)],
            &[unsel(idx)],
            &[0x1a, 0x32],
        );
    }
}

#[test]
fn selecting_two_cards_with_a_nonsum_card() {
    let op = format!(
        "    local g = Duel.SelectReleaseGroup(tp, nil, 2, 2, nil)
    Debug.Message('selected', g:GetCount())
    Duel.Release(g, REASON_COST)
{LOG_COUNT}"
    );
    go(
        "select release two",
        script(
            &extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, true),
            &op,
        ),
        &[SYNTH_HAND, mine(0), mine(1), theirs(0), theirs(1)],
        &[unsel(2), unsel(0)],
        &[0x1a, 0x32],
    );
    go(
        "select release two own",
        script(
            &extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, true),
            &op,
        ),
        &[SYNTH_HAND, mine(0), mine(1), theirs(0), theirs(1)],
        &[unsel(0), unsel(0)],
        &[0x1a, 0x32],
    );
}

#[test]
fn selecting_with_a_single_candidate_needs_no_unselect_prompt() {
    // allminimum: the one-of list has one card and the total equals `min`
    let op = format!(
        "    local g = Duel.SelectReleaseGroup(tp, nil, 2, 2, nil)
    Debug.Message('selected', g:GetCount())
    Duel.Release(g, REASON_COST)
{LOG_COUNT}"
    );
    go(
        "select release allminimum",
        script(
            &extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, true),
            &op,
        ),
        &[SYNTH_HAND, mine(0), theirs(0)],
        &[pick(&[0, 1])],
        &[0x0f, 0x32],
    );
}

#[test]
fn an_extra_release_card_must_be_chosen() {
    let op = "    local g = Duel.SelectReleaseGroup(tp, nil, 1, 2, nil)
    Debug.Message('selected', g:GetCount())
    Duel.Release(g, REASON_COST)";
    go(
        "select release extra",
        script(&extra_effect("EFFECT_EXTRA_RELEASE", "1", false), op),
        &[SYNTH_HAND, mine(0), mine(1), theirs(0)],
        &[unsel(2), resp(-1)],
        &[0x1a, 0x32],
    );
    go(
        "select release extra allmust",
        script(&extra_effect("EFFECT_EXTRA_RELEASE", "1", false), op),
        &[SYNTH_HAND, mine(0), theirs(0), theirs(1)],
        &[pick(&[0, 1])],
        &[0x0f, 0x32],
    );
}

#[test]
fn cancelling_a_release_selection_returns_nothing() {
    let op = "    local g = Duel.SelectReleaseGroup(tp, nil, 1, 1, false, true)
    Debug.Message('selected', g == nil)";
    go(
        "select release cancel",
        script(
            &extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, true),
            op,
        ),
        &[SYNTH_HAND, mine(0), theirs(0), theirs(1)],
        &[resp(-1)],
        &[0x1a],
    );
}

#[test]
fn check_field_with_a_full_field_requires_a_monster_in_the_zone() {
    let op = format!(
        "{HAND_CARD}    Debug.Message('check', Duel.CheckReleaseGroup(tp, nil, 1, false, 1, true, c, tp, 0xff, false, nil))
    local g = Duel.SelectReleaseGroup(tp, nil, 1, 1, false, false, true, c, tp, 0xff, false, nil)
    Debug.Message('selected', g:GetCount(), g:GetFirst():GetControler())
    Duel.Release(g, REASON_COST)
{LOG_COUNT}"
    );
    go(
        "select release full field",
        script(
            &extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, true),
            &op,
        ),
        &[
            SYNTH_HAND,
            mine(0),
            mine(1),
            mine(2),
            mine(3),
            mine(4),
            theirs(0),
        ],
        &[unsel(0)],
        &[0x1a],
    );
}

#[test]
fn selected_cards_restrict_the_release_check() {
    let op = "    local own = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local opp = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE)
    Duel.SetSelectedCard(opp)
    Debug.Message('opp selected', Duel.CheckReleaseGroup(tp, nil, 1, nil))
    Duel.SetSelectedCard(own)
    Debug.Message('own selected', Duel.CheckReleaseGroup(tp, nil, 2, nil), Duel.CheckReleaseGroup(tp, nil, 3, nil))
    Duel.SetSelectedCard(own + opp)
    Debug.Message('both', Duel.CheckReleaseGroup(tp, nil, 1, nil))";
    go(
        "check selected",
        script(
            &extra_effect("EFFECT_EXTRA_RELEASE_NONSUM", VALUE_FN, true),
            op,
        ),
        &[SYNTH_HAND, mine(0), theirs(0)],
        &[],
        &[0x0b],
    );
}

#[test]
fn select_tribute_with_a_sum_card() {
    let op = format!(
        "{HAND_CARD}    local g = Duel.SelectTribute(tp, c, 1, 1)
    Debug.Message('tribute', g:GetCount(), g:GetFirst():GetControler())
    Duel.Release(g, REASON_COST)
{LOG_COUNT}"
    );
    for (name, idx) in [
        ("select tribute sum first", 0u8),
        ("select tribute sum second", 1),
    ] {
        go(
            name,
            script(&extra_effect("EFFECT_EXTRA_RELEASE_SUM", "1", true), &op),
            &[SYNTH_HAND, mine(0), theirs(0)],
            &[unsel(idx)],
            &[0x1a, 0x32],
        );
    }
}

#[test]
fn select_tribute_with_two_sum_cards_offers_only_one() {
    let op = format!(
        "{HAND_CARD}    local g = Duel.SelectTribute(tp, c, 2, 2)
    Debug.Message('tribute', g:GetCount())
    Duel.Release(g, REASON_COST)
{LOG_COUNT}"
    );
    go(
        "select tribute two sum",
        script(&extra_effect("EFFECT_EXTRA_RELEASE_SUM", "1", true), &op),
        &[SYNTH_HAND, mine(0), mine(1), theirs(0), theirs(1)],
        &[unsel(2), unsel(0)],
        &[0x1a],
    );
}

#[test]
fn select_tribute_with_an_extra_release_card() {
    let op = format!("{HAND_CARD}    local g = Duel.SelectTribute(tp, c, 1, 2)\n    Debug.Message('tribute', g:GetCount())");
    go(
        "select tribute extra",
        script(&extra_effect("EFFECT_EXTRA_RELEASE", "1", false), &op),
        &[SYNTH_HAND, mine(0), theirs(0)],
        &[unsel(1), resp(-1)],
        &[0x1a],
    );
    go(
        "select tribute extra full",
        script(&extra_effect("EFFECT_EXTRA_RELEASE", "1", false), &op),
        &[SYNTH_HAND, mine(0), mine(1), theirs(0)],
        &[unsel(2), resp(-1)],
        &[0x1a],
    );
}

#[test]
fn a_spent_sum_effect_is_not_offered() {
    let op = format!(
        "    ex:UseCountLimit(tp, 1)
    Debug.Message('limit', ex:CheckCountLimit(tp))
{HAND_CARD}    Debug.Message('count', Duel.GetTributeCount(c), Duel.GetTributeGroup(c):GetCount(), Duel.CheckTribute(c, 2))"
    );
    go(
        "sum spent",
        script(&extra_effect("EFFECT_EXTRA_RELEASE_SUM", "1", true), &op),
        &[SYNTH_HAND, mine(0), theirs(0)],
        &[],
        &[0x0b],
    );
}

#[test]
fn an_advance_summon_tributes_a_sum_card_and_spends_it() {
    let setup = format!(
        "{LEVEL5}{}",
        extra_effect("EFFECT_EXTRA_RELEASE_SUM", "1", true)
    );
    let s = leak(format!(
        "function s.initial_effect(c)
{setup}
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e3:SetOperation(function(e, tp)
    Debug.Message('summonable', c:IsSummonable(true, nil), c:GetLevel())
  end)
  Duel.RegisterEffect(e3, 0)
  local e4 = Effect.CreateEffect(c)
  e4:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e4:SetCode(EVENT_SUMMON_SUCCESS)
  e4:SetOperation(function(e, tp) Debug.Message('summoned', ex:CheckCountLimit(tp)) end)
  Duel.RegisterEffect(e4, 0)
end"
    ));
    go(
        "advance summon sum",
        s,
        &[SYNTH_HAND, theirs(0)],
        &[resp(0), unsel(0)],
        &[0x1a, 0x32],
    );
    go(
        "advance summon sum with own",
        s,
        &[SYNTH_HAND, mine(0), theirs(0)],
        &[resp(0), unsel(1)],
        &[0x1a, 0x32],
    );
}

#[test]
fn an_advance_set_tributes_an_extra_release_card() {
    let setup = format!(
        "{LEVEL5}{}",
        extra_effect("EFFECT_EXTRA_RELEASE", "1", false)
    );
    let s = leak(format!(
        "function s.initial_effect(c)
{setup}
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e3:SetOperation(function(e, tp)
    Debug.Message('msetable', c:IsMSetable(true, nil), c:IsSummonable(true, nil), Duel.GetTributeCount(c), Duel.CheckTribute(c, 1))
  end)
  Duel.RegisterEffect(e3, 0)
end"
    ));
    go(
        "advance set extra",
        s,
        &[SYNTH_HAND, theirs(0)],
        &[resp(3), pick(&[0])],
        &[0x14, 0x32],
    );
    go(
        "advance summon extra",
        s,
        &[SYNTH_HAND, theirs(0), mine(0)],
        &[resp(0), pick(&[0])],
        &[0x14, 0x32],
    );
}
