//! Slice T4: differential scenarios for the Set / Summon / Xyz paths: Xyz-material effects (single and
//! field kinds: attach, detach, trigger), `EFFECT_SKIP_BP` / `EFFECT_SKIP_TURN`, `Duel.Summon` with a procedure
//! effect, `EFFECT_FLAG_LIMIT_ZONE` activations, `EFFECT_CANNOT_MSET` (also against an Advance Set), and the
//! Tribute checks of the ordinary Summon and Set (zone, release mask, optional Tributes).
//!
//! Each scenario serves a synthetic script to both cores, feeds the same responses and compares every
//! `process` call (messages, log lines, status) and the visible state at every prompt.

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

/// A real Xyz Monster (it only needs to sit in the Monster Zone and take Overlay Units).
const XYZ: u32 = 11398059;

const SYNTH_DECK: Card = card(0, 0, 0x01, 0, 0x8);
const SYNTH_HAND: Card = card(0, 0, 0x02, 0, 0x8);
const SPELL_IN_HAND: Card = card(0, 0, 0x02, 0, 0x8);

fn mzone(sequence: u32) -> Card {
    card(0, 1, 0x04, sequence, 0x1)
}

// ---- Xyz-material effects ----

const XYZ_PRELUDE: &str = "function s.initial_effect(c)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e3:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local xyz, m1, m2
    for tc in aux.Next(g) do
      if tc:GetCode() == 11398059 then xyz = tc elseif not m1 then m1 = tc else m2 = tc end
    end
";

fn xyz_script(body: &str) -> &'static str {
    Box::leak(
        format!("{XYZ_PRELUDE}{body}\n  end)\n  Duel.RegisterEffect(e3, 0)\nend").into_boxed_str(),
    )
}

/// The same prelude, but run from the activation of a Spell in the hand (so that triggers go through a chain).
fn xyz_spell_script(body: &str) -> &'static str {
    Box::leak(
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE) e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local xyz, m1, m2
    for tc in aux.Next(g) do
      if tc:GetCode() == 11398059 then xyz = tc elseif not m1 then m1 = tc else m2 = tc end
    end
{body}
  end)
  c:RegisterEffect(e1)
end"
        )
        .into_boxed_str(),
    )
}

#[test]
fn a_single_xyz_material_effect_applies_only_while_attached() {
    run_with(
        &Scenario {
            name: "xmaterial single",
            script: xyz_script(
                "    local ex = Effect.CreateEffect(m1)
    ex:SetType(EFFECT_TYPE_XMATERIAL) ex:SetCode(EFFECT_UPDATE_ATTACK) ex:SetValue(700)
    m1:RegisterEffect(ex)
    local ey = Effect.CreateEffect(m1)
    ey:SetType(EFFECT_TYPE_XMATERIAL) ey:SetCode(EFFECT_UPDATE_DEFENSE) ey:SetValue(-200)
    m1:RegisterEffect(ey)
    Debug.Message('before', xyz:GetAttack(), xyz:GetDefense(), xyz:GetOverlayCount(), m1:GetAttack(), m1:GetEffectCount(EFFECT_UPDATE_ATTACK))
    Duel.Overlay(xyz, m1)
    Debug.Message('attached', xyz:GetAttack(), xyz:GetDefense(), xyz:GetOverlayCount(), m1:IsLocation(LOCATION_OVERLAY), xyz:GetCardEffect(EFFECT_UPDATE_ATTACK) ~= nil, xyz:IsHasEffect(EFFECT_UPDATE_DEFENSE) ~= nil)
    Duel.Overlay(xyz, m2)
    Debug.Message('two', xyz:GetAttack(), xyz:GetOverlayCount())
    xyz:RemoveOverlayCard(0, 1, 1, REASON_COST)
    Debug.Message('detached', xyz:GetAttack(), xyz:GetDefense(), xyz:GetOverlayCount(), m1:GetLocation(), m2:GetLocation())
    Duel.SendtoGrave(xyz:GetOverlayGroup(), REASON_EFFECT)
    Debug.Message('after', xyz:GetAttack(), xyz:GetDefense(), xyz:GetOverlayCount())",
            ),
            cards: &[SYNTH_DECK, card(0, XYZ, 0x04, 0, 0x1), mzone(1), mzone(2)],
            responses: &[vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0]],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn a_field_xyz_material_aura_follows_the_attached_material() {
    run_with(
        &Scenario {
            name: "xmaterial field",
            script: xyz_script(
                "    local ex = Effect.CreateEffect(m1)
    ex:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_XMATERIAL) ex:SetCode(EFFECT_UPDATE_ATTACK)
    ex:SetTargetRange(LOCATION_MZONE, 0) ex:SetTarget(function(e, c) return c ~= e:GetHandler() end) ex:SetValue(300)
    m1:RegisterEffect(ex)
    Debug.Message('before', xyz:GetAttack(), m2:GetAttack(), m1:GetAttack())
    Duel.Overlay(xyz, m1)
    Duel.Readjust()
    Debug.Message('attached', xyz:GetAttack(), m2:GetAttack())
    Duel.Overlay(xyz, m2)
    Debug.Message('two', xyz:GetAttack(), xyz:GetOverlayCount())
    Duel.SendtoGrave(xyz:GetOverlayGroup(), REASON_EFFECT)
    Debug.Message('after', xyz:GetAttack(), xyz:GetOverlayCount())
    Duel.Overlay(xyz, m1)
    Debug.Message('again', xyz:GetAttack())
    Duel.Overlay(m2, m1)",
            ),
            cards: &[SYNTH_DECK, card(0, XYZ, 0x04, 0, 0x1), mzone(1), mzone(2)],
            responses: &[],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn a_single_xyz_material_trigger_fires_for_the_xyz_monster() {
    run_with(
        &Scenario {
            name: "xmaterial trigger",
            script: xyz_spell_script(
                "    local ex = Effect.CreateEffect(m1)
    ex:SetType(EFFECT_TYPE_XMATERIAL+EFFECT_TYPE_TRIGGER_F) ex:SetCode(EVENT_CHANGE_POS)
    ex:SetCondition(function(e, tp) Debug.Message('material cond') return true end)
    ex:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('material trigger', e:GetHandler():GetCode(), eg == nil, e:GetOwner():GetCode()) end)
    m1:RegisterEffect(ex)
    Duel.Overlay(xyz, m1)
    Debug.Message('attached', xyz:GetOverlayCount())
    Duel.ChangePosition(xyz, POS_FACEUP_DEFENSE)
    Debug.Message('changed', xyz:GetPosition())",
            ),
            cards: &[SPELL_IN_HAND, card(0, XYZ, 0x04, 0, 0x1), mzone(1)],
            responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn an_optional_xyz_material_trigger_is_offered_and_chained() {
    run_with(
        &Scenario {
            name: "xmaterial trigger optional",
            script: xyz_spell_script(
                "    local ex = Effect.CreateEffect(m1)
    ex:SetType(EFFECT_TYPE_XMATERIAL+EFFECT_TYPE_TRIGGER_O) ex:SetCode(EVENT_CHANGE_POS)
    ex:SetOperation(function(e, tp) Debug.Message('material optional', e:GetHandler():GetCode()) Duel.Draw(tp, 1, REASON_EFFECT) end)
    m1:RegisterEffect(ex)
    Duel.Overlay(xyz, m1)
    Duel.ChangePosition(xyz, POS_FACEUP_DEFENSE)",
            ),
            cards: &[SPELL_IN_HAND, card(0, XYZ, 0x04, 0, 0x1), mzone(1)],
            responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(1), resp(-1), resp(-1), resp(-1), resp(-1)],
            expect: &[0x0b, 0x5a],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

// ---- skip effects ----

const SKIP_PRELUDE: &str = "function s.initial_effect(c)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e3:SetCountLimit(1)
  e3:SetOperation(function(e, tp)
";

fn skip_script(body: &str) -> &'static str {
    Box::leak(
        format!("{SKIP_PRELUDE}{body}\n  end)\n  Duel.RegisterEffect(e3, 0)\nend").into_boxed_str(),
    )
}

#[test]
fn a_skip_battle_phase_effect_removes_the_battle_phase() {
    run_with(
        &Scenario {
            name: "skip bp",
            script: skip_script(
                "    local e1 = Effect.CreateEffect(e:GetHandler())
    e1:SetType(EFFECT_TYPE_FIELD) e1:SetCode(EFFECT_SKIP_BP) e1:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    e1:SetTargetRange(1, 0) e1:SetReset(RESET_PHASE+PHASE_END)
    Duel.RegisterEffect(e1, tp)
    Debug.Message('skip bp', Duel.IsPlayerAffectedByEffect(tp, EFFECT_SKIP_BP) ~= nil)",
            ),
            cards: &[SYNTH_DECK, mzone(0)],
            // the idle prompt offers no Battle Phase; end the turn and watch the opponent's turn pass
            responses: &[resp(7), resp(-1), resp(7), resp(-1)],
            expect: &[0x0b, 0x29],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn a_skip_battle_phase_effect_for_the_opponent_applies_on_their_turn() {
    run_with(
        &Scenario {
            name: "skip bp opponent",
            script: skip_script(
                "    local e1 = Effect.CreateEffect(e:GetHandler())
    e1:SetType(EFFECT_TYPE_FIELD) e1:SetCode(EFFECT_SKIP_BP) e1:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    e1:SetTargetRange(0, 1) e1:SetReset(RESET_PHASE+PHASE_END+RESET_OPPO_TURN)
    Duel.RegisterEffect(e1, tp)
    Debug.Message('skip bp opponent', Duel.IsPlayerAffectedByEffect(1 - tp, EFFECT_SKIP_BP) ~= nil)",
            ),
            cards: &[SYNTH_DECK, mzone(0), card(1, 1, 0x04, 0, 0x1)],
            responses: &[resp(7), resp(-1), resp(7), resp(-1)],
            expect: &[0x0b, 0x29],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn a_skip_turn_effect_gives_the_turn_back() {
    run_with(
        &Scenario {
            name: "skip turn",
            script: skip_script(
                "    local e1 = Effect.CreateEffect(e:GetHandler())
    e1:SetType(EFFECT_TYPE_FIELD) e1:SetCode(EFFECT_SKIP_TURN) e1:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    e1:SetTargetRange(0, 1) e1:SetReset(RESET_PHASE+PHASE_END+RESET_OPPO_TURN)
    Duel.RegisterEffect(e1, tp)
    Debug.Message('skip turn', Duel.GetTurnCount(), Duel.GetTurnPlayer())",
            ),
            cards: &[SYNTH_DECK, mzone(0)],
            // the opponent's turn is skipped: the next idle prompt is again player 0's, in turn 3
            responses: &[resp(7), resp(-1), resp(7), resp(-1)],
            expect: &[0x0b, 0x28],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

// ---- Duel.Summon with a procedure effect ----

#[test]
fn duel_summon_with_a_procedure_effect_runs_its_operation() {
    run_with(
        &Scenario {
            name: "duel summon proc",
            script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local m = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(function(c) return c ~= e:GetHandler() end, nil):GetFirst()
    local pe = Effect.CreateEffect(m)
    pe:SetType(EFFECT_TYPE_SINGLE) pe:SetProperty(EFFECT_FLAG_CANNOT_DISABLE+EFFECT_FLAG_UNCOPYABLE)
    pe:SetCode(EFFECT_SUMMON_PROC) pe:SetValue(SUMMON_TYPE_TRIBUTE+0x100)
    pe:SetCondition(function(e, c, minc, zone, rel, exe)
      if c == nil then return true end
      Debug.Message('proc cond', minc, zone, rel, exe == nil)
      return true
    end)
    pe:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk, c, minc, zone, rel, exe)
      Debug.Message('proc target', chk, c:GetCode(), minc, zone)
      return true
    end)
    pe:SetOperation(function(e, tp, eg, ep, ev, re, r, rp, c, minc, zone, rel, exe)
      Debug.Message('proc op', c:GetCode(), minc, zone, rel, exe == nil, c:GetSummonType() & 0xff00000)
    end)
    m:RegisterEffect(pe)
    Debug.Message('summonable', m:IsSummonable(true, pe), m:IsSummonable(true, nil), m:IsSummonable(true, pe, 1, 0x4))
    Duel.Summon(tp, m, false, pe, 0, 0x7)
    Debug.Message('after', m:IsLocation(LOCATION_MZONE), m:GetSummonType() & 0xff00000, Duel.GetActivityCount(tp, ACTIVITY_NORMALSUMMON))
  end)
  c:RegisterEffect(e1)
end",
            cards: &[SPELL_IN_HAND, card(0, 1, 0x02, 1, 0x8), card(0, 1, 0x02, 2, 0x8)],
            responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
            expect: &[0x0b],
            activations: Some(1),
            draws: (0, 0),
        },
        true,
        None,
    );
}

// ---- LIMIT_ZONE activation ----

fn limit_zone_script(value: &str) -> &'static str {
    Box::leak(
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetProperty(EFFECT_FLAG_LIMIT_ZONE)
  e1:SetValue(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('limit zone value', tp, eg == nil, ep, ev, re == nil, r, rp) return {value} end)
  e1:SetOperation(function(e, tp) Debug.Message('limit zone op', e:GetHandler():GetSequence(), e:GetHandler():GetLocation()) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)
end"
        )
        .into_boxed_str(),
    )
}

#[test]
fn a_limit_zone_activation_from_the_hand_is_placed_in_the_allowed_zone() {
    run_with(
        &Scenario {
            name: "limit zone hand",
            script: limit_zone_script("0x4"),
            cards: &[SPELL_IN_HAND, card(0, 1, 0x01, 6, 0x8)],
            responses: &[
                resp(5),
                vec![0, 0x08, 2],
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b, 0x32],
            activations: Some(1),
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn a_limit_zone_activation_with_no_zone_is_not_offered() {
    run_with(
        &Scenario {
            name: "limit zone none",
            script: limit_zone_script("0"),
            cards: &[SPELL_IN_HAND],
            responses: &[resp(7)],
            expect: &[0x0b],
            activations: Some(0),
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn a_set_spell_cannot_activate_outside_its_limit_zone() {
    // the Spell sits in Spell/Trap Zone 0 but may only be activated from zone 1
    run_with(
        &Scenario {
            name: "limit zone set outside",
            script: limit_zone_script("0x2"),
            cards: &[card(0, 0, 0x08, 0, 0x8)],
            responses: &[resp(7)],
            expect: &[0x0b],
            activations: Some(0),
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn a_set_spell_activates_inside_its_limit_zone() {
    run_with(
        &Scenario {
            name: "limit zone set inside",
            script: limit_zone_script("0x1"),
            cards: &[card(0, 0, 0x08, 0, 0x8)],
            responses: &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
            expect: &[0x0b, 0x32],
            activations: Some(1),
            draws: (0, 0),
        },
        true,
        None,
    );
}

// ---- CANNOT_MSET and the Advance Set ----

const LEVEL5: &str = "  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_SINGLE) e0:SetCode(EFFECT_UPDATE_LEVEL) e0:SetValue(1)
  c:RegisterEffect(e0)
";

fn mset_script(extra: &str, check: &str) -> &'static str {
    Box::leak(
        format!(
            "function s.initial_effect(c)
{LEVEL5}{extra}
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e3:SetOperation(function(e, tp)
    {check}
  end)
  Duel.RegisterEffect(e3, 0)
end"
        )
        .into_boxed_str(),
    )
}

const MSET_CHECK: &str = "Debug.Message('level', c:GetLevel(), 'msetable', c:IsMSetable(false), c:IsMSetable(true), c:IsMSetable(false, nil, 1), c:IsMSetable(false, nil, 2), 'summonable', c:IsSummonable(false, nil))";

#[test]
fn an_advance_set_asks_for_the_tribute() {
    run_with(
        &Scenario {
            name: "advance set",
            script: mset_script("", MSET_CHECK),
            cards: &[SYNTH_HAND, mzone(1)],
            responses: &[resp(3), vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]],
            expect: &[0x0b, 0x02],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn an_advance_set_with_a_full_field_picks_a_tribute_in_the_chosen_zone() {
    run_with(
        &Scenario {
            name: "advance set full field",
            script: mset_script("", "Debug.Message('msetable', c:IsMSetable(false), c:IsMSetable(false, nil, 0, 0x1), c:IsMSetable(false, nil, 0, 0x10), c:IsSummonable(false, nil, 0, 0x2))"),
            cards: &[SYNTH_HAND, mzone(0), mzone(1), mzone(2), mzone(3), mzone(4)],
            responses: &[resp(3), vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]],
            expect: &[0x0b, 0x02],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn cannot_mset_forbids_the_set_but_not_the_summon() {
    run_with(
        &Scenario {
            name: "cannot mset field",
            script: mset_script(
                "  local ef = Effect.CreateEffect(c)
  ef:SetType(EFFECT_TYPE_FIELD) ef:SetCode(EFFECT_CANNOT_MSET) ef:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
  ef:SetTargetRange(1, 0)
  ef:SetTarget(function(e, c, tp, sumtp) Debug.Message('cannot mset target', c:GetCode() ~= 0, tp, sumtp) return c:IsLevelAbove(5) end)
  Duel.RegisterEffect(ef, 0)",
                MSET_CHECK,
            ),
            cards: &[SYNTH_HAND, mzone(1)],
            // activations of the idle prompt differ from the plain Advance Set: no Set is offered
            responses: &[resp(0), vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn a_single_cannot_mset_effect_forbids_an_ordinary_set() {
    run_with(
        &Scenario {
            name: "cannot mset single",
            script: mset_script(
                "  local ec = Effect.CreateEffect(c)
  ec:SetType(EFFECT_TYPE_SINGLE) ec:SetCode(EFFECT_CANNOT_MSET) ec:SetProperty(EFFECT_FLAG_CANNOT_DISABLE)
  c:RegisterEffect(ec)",
                MSET_CHECK,
            ),
            cards: &[SYNTH_HAND, mzone(1)],
            responses: &[resp(0), vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

// ---- Tribute checks and the optional Tribute question ----

fn decrease_script(code: &str, check: &str) -> &'static str {
    mset_script(
        &format!(
            "  local ed = Effect.CreateEffect(c)
  ed:SetType(EFFECT_TYPE_SINGLE) ed:SetCode({code}) ed:SetProperty(EFFECT_FLAG_CANNOT_DISABLE) ed:SetValue(1)
  c:RegisterEffect(ed)"
        ),
        check,
    )
}

#[test]
fn an_optional_tribute_set_asks_yes_no_and_can_decline() {
    run_with(
        &Scenario {
            name: "optional tribute set no",
            script: decrease_script("EFFECT_DECREASE_TRIBUTE_SET", MSET_CHECK),
            cards: &[SYNTH_HAND, mzone(1)],
            // Set, answer "yes" to the question "without Tributes?" (the answer 1 skips the selection)
            responses: &[resp(3), resp(1), vec![0, 0x04, 0]],
            expect: &[0x0b, 0x02, 0x0d],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn an_optional_tribute_set_asks_yes_no_and_can_tribute() {
    run_with(
        &Scenario {
            name: "optional tribute set yes",
            script: decrease_script("EFFECT_DECREASE_TRIBUTE_SET", MSET_CHECK),
            cards: &[SYNTH_HAND, mzone(1)],
            responses: &[resp(3), resp(0), vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]],
            expect: &[0x0b, 0x02, 0x0d],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn an_optional_tribute_summon_asks_yes_no() {
    run_with(
        &Scenario {
            name: "optional tribute summon",
            script: decrease_script("EFFECT_DECREASE_TRIBUTE", MSET_CHECK),
            cards: &[SYNTH_HAND, mzone(1)],
            responses: &[resp(0), resp(0), vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]],
            expect: &[0x0b, 0x0d],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn the_tribute_check_honours_unreleasable_monsters() {
    // the only monster cannot be released for a Summon (`EFFECT_UNRELEASABLE_SUM`): the Advance Summon / Set are impossible
    run_with(
        &Scenario {
            name: "unreleasable tribute",
            script: mset_script(
                "  local eu = Effect.CreateEffect(c)
  eu:SetType(EFFECT_TYPE_FIELD) eu:SetCode(EFFECT_UNRELEASABLE_SUM) eu:SetRange(LOCATION_HAND) eu:SetTargetRange(LOCATION_MZONE, 0) eu:SetValue(1)
  c:RegisterEffect(eu)",
                MSET_CHECK,
            ),
            cards: &[SYNTH_HAND, mzone(1)],
            responses: &[resp(7)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}
