//! Master Rule 5 / `DUEL_EMZONE`: the Extra Monster Zone rules, scenario by scenario against the C++ oracle.
//!
//! Ported with these scenarios: the zone counts and masks of a Special Summon from the Extra Deck (Link markers,
//! the extra-link rule, the opponent's mirrored Extra Monster Zone), `MoveToField` step 0 (`get_useable_count`
//! dispatch to the Extra Deck rules, explicit `0x20`/`0x40` zone requests, `rule`), the Extra Monster Zone block of
//! `Processors::SpSummonStep` for a group, and the `Duel.GetLocationCountFromEx`
//! / `Duel.GetMZoneCount` / `Duel.GetUsableMZoneCount` variants. Every scenario runs a Normal Spell whose operation
//! does the work; both cores must give the same message bytes (the Monster Zone masks of `MSG_SELECT_PLACE` included),
//! log lines and visible state at every prompt.

mod common;
use common::*;
use ocgcore::types::constants::{DUEL_MODE_MR5, DUEL_NO_HAND_LIMIT};

const MR5: u64 = DUEL_MODE_MR5 | DUEL_NO_HAND_LIMIT;
/// Extra Monster Zones and the Pendulum zones, nothing else of Master Rule 5.
const EMZ_ONLY: u64 = 0x100_0000 | 0x800 | 0x2000;

/// Link-1 monsters: the marker of each is its `def` column (bottom, top, right, bottom-left).
const LINK_BOTTOM: u32 = 98978921;
const LINK_TOP: u32 = 1482001;
const LINK_RIGHT: u32 = 2220237;
const LINK_BOTTOM2: u32 = 298846;
/// A Fusion, a Synchro and an Xyz monster (they obey the rule-zone of the Extra Deck, but not the Link rule).
const FUSION: u32 = 50123605;
const SYNCHRO: u32 = 50065971;

const fn card(team: u8, code: u32, location: u32, sequence: u32, position: u32) -> Card {
    Card {
        team,
        code,
        location,
        sequence,
        position,
    }
}
const SPELL_HAND: Card = card(0, 0, 0x02, 0, 0x8);

fn mzone(code: u32, sequence: u32) -> Card {
    card(0, code, 0x04, sequence, 0x1)
}
fn opp_mzone(sequence: u32) -> Card {
    card(1, 1, 0x04, sequence, 0x1)
}
fn extra(code: u32, sequence: u32) -> Card {
    card(0, code, 0x40, sequence, 0x8)
}
fn deck(sequence: u32) -> Card {
    card(0, 1, 0x01, sequence, 0x8)
}
fn hand(sequence: u32) -> Card {
    card(0, 1, 0x02, sequence, 0x8)
}

/// A Normal Spell whose activation runs `body` (`e`, `tp` and `c` in scope).
fn spell_script(body: &str) -> &'static str {
    Box::leak(
        format!(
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
        )
        .into_boxed_str(),
    )
}

fn cards(list: Vec<Card>) -> &'static [Card] {
    Box::leak(list.into_boxed_slice())
}

/// Activates the Spell (zone prompt for the Spell, two chain windows) and then answers the successive Monster Zone
/// prompts of its operation: `0` takes the first free zone of the mask, `1` the last one (an Extra Monster Zone when
/// one is offered); a `true` marks a monster that also asks for a position (every Link does not).
fn emz_run(name: &'static str, body: &str, list: Vec<Card>, prompts: &[(u8, bool)], flags: u64) {
    let mut responses = vec![resp(5), vec![0, 0x08, 0], resp(-1), resp(-1)];
    for &(seq, position) in prompts {
        responses.push(vec![0xfd, seq]);
        if position {
            responses.push(vec![0xfd, 0]);
        }
    }
    responses.push(vec![0xff, 0]);
    let responses: &'static [Vec<u8>] = Box::leak(responses.into_boxed_slice());
    run_full(
        &Scenario {
            name,
            script: spell_script(body),
            cards: cards(list),
            responses,
            expect: &[0x0b, 0x12],
            activations: None,
            draws: (0, 0),
        },
        false,
        None,
        flags,
    );
}

/// Prints the counts the Extra Deck rules give for the Extra Deck monster `ex` (the C core's numbers, then the port's).
const COUNTS: &str = "local ex = Duel.GetFieldGroup(tp, LOCATION_EXTRA, 0):GetFirst()
    Debug.Message('counts', Duel.GetLocationCountFromEx(tp, tp, nil, ex), Duel.GetLocationCount(tp, LOCATION_MZONE), Duel.GetUsableMZoneCount(tp), Duel.GetMZoneCount(tp), Duel.GetLocationCountFromEx(tp, tp, nil, nil), Duel.GetLocationCountFromEx(1 - tp, tp, nil, ex))";

fn summon_extra(position: bool) -> String {
    let _ = position;
    format!("{COUNTS}\n    Debug.Message('summoned', Duel.SpecialSummon(ex, 0, tp, tp, false, false, POS_FACEUP))\n    Debug.Message('seq', ex:GetSequence(), ex:GetLocation())")
}

// ---- Special Summon from the Extra Deck: counts and masks ----

#[test]
fn link_summon_with_both_extra_monster_zones_free() {
    for (flags, name) in [(MR5, "free emz mr5"), (EMZ_ONLY, "free emz")] {
        emz_run(
            name,
            &summon_extra(false),
            vec![SPELL_HAND, extra(LINK_BOTTOM, 0)],
            &[(0, false)],
            flags,
        );
        emz_run(
            name,
            &summon_extra(false),
            vec![SPELL_HAND, extra(LINK_BOTTOM, 0)],
            &[(1, false)],
            flags,
        );
    }
}

#[test]
fn extra_deck_summon_with_a_monster_in_the_main_zone() {
    emz_run(
        "emz with a main monster",
        &summon_extra(false),
        vec![SPELL_HAND, mzone(1, 2), extra(LINK_TOP, 0)],
        &[(2, false)],
        MR5,
    );
    emz_run(
        "emz with five main monsters",
        &summon_extra(false),
        vec![
            SPELL_HAND,
            mzone(1, 0),
            mzone(1, 1),
            mzone(1, 2),
            mzone(1, 3),
            mzone(1, 4),
            extra(LINK_TOP, 0),
        ],
        &[(1, false)],
        MR5,
    );
}

#[test]
fn extra_deck_summon_into_a_linked_main_zone() {
    // a Link monster in the main Monster Zone whose marker points at zone 3 and at EMZ 5 (above)
    emz_run(
        "link-linked main zone",
        &summon_extra(false),
        vec![SPELL_HAND, mzone(LINK_RIGHT, 2), extra(SYNCHRO, 0)],
        &[(0, true)],
        MR5,
    );
    emz_run(
        "link-linked main zone, link",
        &summon_extra(false),
        vec![SPELL_HAND, mzone(LINK_RIGHT, 2), extra(LINK_BOTTOM, 0)],
        &[(0, false)],
        MR5,
    );
    emz_run(
        "linked zone below the Extra Monster Zone",
        &summon_extra(false),
        vec![SPELL_HAND, mzone(LINK_TOP, 1), extra(FUSION, 0)],
        &[(2, true)],
        MR5,
    );
}

#[test]
fn the_extra_link_rule_blocks_the_second_extra_monster_zone() {
    // one Extra Monster Zone is taken: the other one is offered only if the Link would be linked to it (`check_extra_link`)
    emz_run(
        "emz taken (5), link",
        &summon_extra(false),
        vec![SPELL_HAND, mzone(LINK_RIGHT, 5), extra(LINK_BOTTOM, 0)],
        &[(0, false)],
        MR5,
    );
    emz_run(
        "emz taken (6), link",
        &summon_extra(false),
        vec![SPELL_HAND, mzone(LINK_TOP, 6), extra(LINK_BOTTOM2, 0)],
        &[(0, false)],
        MR5,
    );
    emz_run(
        "emz taken (5), fusion",
        &summon_extra(false),
        vec![SPELL_HAND, mzone(1, 5), extra(FUSION, 0)],
        &[(0, true)],
        MR5,
    );
    emz_run(
        "both emz taken",
        &summon_extra(false),
        vec![SPELL_HAND, mzone(1, 5), mzone(1, 6), extra(LINK_BOTTOM, 0)],
        &[(0, false)],
        MR5,
    );
}

#[test]
fn the_opponents_extra_monster_zone_mirrors_ours() {
    // the opponent's EMZ 5 is our 6 (`is_location_useable`: `11 - sequence`)
    emz_run(
        "opponent emz 5",
        &summon_extra(false),
        vec![SPELL_HAND, opp_mzone(5), extra(LINK_BOTTOM, 0)],
        &[(2, false)],
        MR5,
    );
    emz_run(
        "opponent emz 6",
        &summon_extra(false),
        vec![SPELL_HAND, opp_mzone(6), extra(LINK_BOTTOM, 0)],
        &[(1, false)],
        MR5,
    );
    emz_run(
        "opponent both",
        &summon_extra(false),
        vec![
            SPELL_HAND,
            opp_mzone(5),
            opp_mzone(6),
            extra(LINK_BOTTOM, 0),
        ],
        &[(0, false)],
        MR5,
    );
}

// ---- Special Summon of a monster that is not in the Extra Deck ----

#[test]
fn a_hand_monster_is_not_offered_the_extra_monster_zones_with_emz_taken() {
    let body = "local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(function(c) return c:GetCode() ~= e:GetHandler():GetCode() end, nil)
    Debug.Message('counts', Duel.GetLocationCount(tp, LOCATION_MZONE), Duel.GetMZoneCount(tp), Duel.GetUsableMZoneCount(tp))
    Debug.Message('summoned', Duel.SpecialSummon(g:GetFirst(), 0, tp, tp, false, false, POS_FACEUP))";
    emz_run(
        "hand summon, emz free",
        body,
        vec![SPELL_HAND, hand(1)],
        &[(0, true)],
        MR5,
    );
    emz_run(
        "hand summon, full main zones",
        body,
        vec![
            SPELL_HAND,
            hand(1),
            mzone(1, 0),
            mzone(1, 1),
            mzone(1, 2),
            mzone(1, 3),
            mzone(1, 4),
        ],
        &[(2, true)],
        MR5,
    );
    emz_run(
        "hand summon, full zones and emz",
        body,
        vec![
            SPELL_HAND,
            hand(1),
            mzone(1, 0),
            mzone(1, 1),
            mzone(1, 2),
            mzone(1, 3),
            mzone(1, 4),
            mzone(1, 5),
        ],
        &[],
        MR5,
    );
}

#[test]
fn explicit_extra_monster_zone_requests() {
    // `zone & 0x60` without `rule`: the Extra Monster Zones are offered on top of the zone count (MoveToField step 0)
    let body = "local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(function(c) return c:GetCode() ~= e:GetHandler():GetCode() end, nil)
    Debug.Message('summoned', Duel.SpecialSummon(g:GetFirst(), 0, tp, tp, false, false, POS_FACEUP, ZONE))";
    for (zone, name) in [
        ("0x20", "zone 0x20"),
        ("0x40", "zone 0x40"),
        ("0x60", "zone 0x60"),
        ("0x61", "zone 0x61"),
        ("0x7f", "zone 0x7f"),
    ] {
        let body = body.replace("ZONE", zone);
        let name: &'static str = Box::leak(name.to_string().into_boxed_str());
        emz_run(name, &body, vec![SPELL_HAND, hand(1)], &[(2, true)], MR5);
        let name: &'static str = Box::leak(format!("{name} with emz 5 taken").into_boxed_str());
        emz_run(
            name,
            &body,
            vec![SPELL_HAND, hand(1), mzone(1, 5)],
            &[(2, true)],
            MR5,
        );
    }
}

#[test]
fn special_summoning_a_group_splits_the_zones_between_extra_deck_and_other_monsters() {
    // `Processors::SpSummonStep` with a group: the Extra Deck monster takes an Extra Monster Zone, the others the main zones
    let body = "local ex = Duel.GetFieldGroup(tp, LOCATION_EXTRA, 0):GetFirst()
    local g = Group.FromCards(ex)
    local h = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(function(c) return c:GetCode() ~= e:GetHandler():GetCode() end, nil)
    g:Merge(h)
    Debug.Message('group', Duel.SpecialSummon(g, 0, tp, tp, false, false, POS_FACEUP))";
    emz_run(
        "group extra+hand",
        body,
        vec![SPELL_HAND, extra(FUSION, 0), hand(1)],
        &[(2, true), (0, true)],
        MR5,
    );
    emz_run(
        "group extra+hand, main full but one",
        body,
        vec![
            SPELL_HAND,
            extra(FUSION, 0),
            hand(1),
            mzone(1, 1),
            mzone(1, 2),
            mzone(1, 3),
            mzone(1, 4),
        ],
        &[(2, true), (0, true)],
        MR5,
    );
    emz_run(
        "group extra+two hand, one main free",
        body,
        vec![
            SPELL_HAND,
            extra(FUSION, 0),
            hand(1),
            hand(2),
            mzone(1, 1),
            mzone(1, 2),
            mzone(1, 3),
            mzone(1, 4),
        ],
        &[(2, true), (0, true), (1, true)],
        MR5,
    );
    emz_run("group link+link", "local g = Duel.GetFieldGroup(tp, LOCATION_EXTRA, 0)\n    Debug.Message('group', Duel.SpecialSummon(g, 0, tp, tp, false, false, POS_FACEUP))", vec![SPELL_HAND, extra(LINK_BOTTOM, 0), extra(LINK_TOP, 1)], &[(2, false), (1, false)], MR5);
}

#[test]
fn special_summon_step_and_complete_use_the_same_rules() {
    let body = "local ex = Duel.GetFieldGroup(tp, LOCATION_EXTRA, 0):GetFirst()
    local h = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(function(c) return c:GetCode() ~= e:GetHandler():GetCode() end, nil):GetFirst()
    Debug.Message('step', Duel.SpecialSummonStep(ex, 0, tp, tp, false, false, POS_FACEUP), Duel.SpecialSummonStep(h, 0, tp, tp, false, false, POS_FACEUP))
    Duel.SpecialSummonComplete()";
    emz_run(
        "step ex+hand",
        body,
        vec![SPELL_HAND, extra(FUSION, 0), hand(1)],
        &[(2, true), (0, true)],
        MR5,
    );
    emz_run(
        "step ex+hand, emz taken",
        body,
        vec![SPELL_HAND, extra(FUSION, 0), hand(1), mzone(1, 5)],
        &[(0, true), (0, true)],
        MR5,
    );
}

// ---- count natives ----

#[test]
fn zone_counts_with_materials_and_masks() {
    let body = "local ex = Duel.GetFieldGroup(tp, LOCATION_EXTRA, 0):GetFirst()
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local m = g:GetFirst()
    Debug.Message('a', Duel.GetLocationCountFromEx(tp, tp, m, ex), Duel.GetLocationCountFromEx(tp, tp, g, ex), Duel.GetLocationCountFromEx(tp, tp, nil, ex, 0x1f), Duel.GetLocationCountFromEx(tp, tp, nil, ex, 0x60), Duel.GetLocationCountFromEx(tp, tp, nil, ex, 0x20))
    Debug.Message('b', Duel.GetLocationCountFromEx(tp, 1 - tp, nil, ex), Duel.GetLocationCountFromEx(1 - tp, tp, nil, ex), Duel.GetLocationCountFromEx(1 - tp, 1 - tp, nil, ex))
    Debug.Message('c', Duel.GetMZoneCount(tp, m), Duel.GetMZoneCount(tp, g), Duel.GetMZoneCount(tp, nil, tp, LOCATION_REASON_TOFIELD, 0x60), Duel.GetMZoneCount(tp, nil, tp, LOCATION_REASON_TOFIELD, 0x7f))
    Debug.Message('d', Duel.GetLocationCount(tp, LOCATION_MZONE, tp, LOCATION_REASON_TOFIELD, 0x60), Duel.GetLocationCount(tp, LOCATION_MZONE, tp, LOCATION_REASON_TOFIELD, 0x7f), Duel.GetLocationCount(1 - tp, LOCATION_MZONE), Duel.GetUsableMZoneCount(tp), Duel.GetUsableMZoneCount(1 - tp))";
    for (name, list) in [
        (
            "counts: monsters in the main zones",
            vec![
                SPELL_HAND,
                mzone(LINK_RIGHT, 1),
                mzone(1, 3),
                extra(LINK_BOTTOM, 0),
            ],
        ),
        (
            "counts: emz taken",
            vec![
                SPELL_HAND,
                mzone(LINK_RIGHT, 5),
                mzone(1, 3),
                extra(LINK_BOTTOM, 0),
            ],
        ),
        (
            "counts: emz taken by the opponent",
            vec![SPELL_HAND, mzone(1, 3), opp_mzone(5), extra(FUSION, 0)],
        ),
        (
            "counts: five main + emz",
            vec![
                SPELL_HAND,
                mzone(1, 0),
                mzone(1, 1),
                mzone(1, 2),
                mzone(1, 3),
                mzone(1, 4),
                mzone(1, 6),
                extra(FUSION, 0),
            ],
        ),
    ] {
        emz_run(name, body, list, &[], MR5);
    }
}

#[test]
fn zone_counts_with_a_monster_zone_limit() {
    let body = "local ex = Duel.GetFieldGroup(tp, LOCATION_EXTRA, 0):GetFirst()
    local l = Effect.CreateEffect(e:GetHandler())
    l:SetType(EFFECT_TYPE_FIELD)
    l:SetCode(EFFECT_MAX_MZONE)
    l:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    l:SetTargetRange(1, 0)
    l:SetValue(2)
    Duel.RegisterEffect(l, tp)
    Debug.Message('limited', Duel.GetLocationCountFromEx(tp, tp, nil, ex), Duel.GetLocationCount(tp, LOCATION_MZONE), Duel.GetMZoneCount(tp), Duel.GetUsableMZoneCount(tp))
    Debug.Message('summoned', Duel.SpecialSummon(ex, 0, tp, tp, false, false, POS_FACEUP))";
    emz_run(
        "limit 2, emz and main used",
        body,
        vec![SPELL_HAND, mzone(1, 1), mzone(1, 5), extra(FUSION, 0)],
        &[],
        MR5,
    );
    emz_run(
        "limit 2, one monster",
        body,
        vec![SPELL_HAND, mzone(1, 1), extra(FUSION, 0)],
        &[(2, true)],
        MR5,
    );
}

#[test]
fn must_use_zone_effects_follow_the_forced_zones() {
    // `EFFECT_MUST_USE_MZONE`: the forced zones decide the mask (and the Extra Deck rule zone)
    let body = "local ex = Duel.GetFieldGroup(tp, LOCATION_EXTRA, 0):GetFirst()
    local l = Effect.CreateEffect(e:GetHandler())
    l:SetType(EFFECT_TYPE_FIELD)
    l:SetCode(EFFECT_MUST_USE_MZONE)
    l:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    l:SetTargetRange(1, 0)
    l:SetValue(0x1e | 0x20)
    Duel.RegisterEffect(l, tp)
    Debug.Message('forced', Duel.GetLocationCountFromEx(tp, tp, nil, ex), Duel.GetLocationCount(tp, LOCATION_MZONE))
    Debug.Message('summoned', Duel.SpecialSummon(ex, 0, tp, tp, false, false, POS_FACEUP))";
    emz_run(
        "forced zones",
        body,
        vec![SPELL_HAND, extra(FUSION, 0)],
        &[(2, true)],
        MR5,
    );
}
