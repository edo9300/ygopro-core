//! Slice T2: the replace and check shapes that used to be refused, each run in both cores with the same
//! scripted responses (`EFFECT_OVERLAY_REMOVE_REPLACE`, `EFFECT_LPCOST_REPLACE` / `EFFECT_LPCOST_CHANGE`,
//! `EFFECT_CHAIN_MATERIAL`, field-kind `EFFECT_MATERIAL_CHECK`, field-kind `EFFECT_SET_CONTROL` with conditions,
//! `EFFECT_DESTROY_REPLACE` and field auras with a hand range). Message bytes, log lines and the visible state
//! at every prompt must agree.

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
const OPP_MZONE0: Card = Card {
    team: 1,
    code: 1,
    location: 0x04,
    sequence: 0,
    position: 0x1,
};

/// A Normal Spell whose activation runs `body` (`e`, `tp` and `c` in scope).
fn spell_script(prepare: &str, body: &str) -> &'static str {
    let script = format!(
        "function s.initial_effect(c)
  {prepare}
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

// ---- EFFECT_OVERLAY_REMOVE_REPLACE ----

const OVERLAY_PREPARE: &str = "";
const OVERLAY_SETUP: &str = "local xyz = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    Duel.Overlay(xyz, Duel.GetFieldGroup(tp, LOCATION_HAND, 0))
    local er = Effect.CreateEffect(c)
    er:SetDescription(1234)
    er:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
    er:SetCode(EFFECT_OVERLAY_REMOVE_REPLACE)
    er:SetCondition(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('rcon', tp, ep, ev, r, rp, re == nil) return ev >= 1 end)
    er:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('rop', tp, ep, ev & 0xffff, ev >> 16, r) return REPLACED end)
    Duel.RegisterEffect(er, tp)";

fn overlay_body(replaced: i32, calls: &str) -> &'static str {
    let setup = OVERLAY_SETUP.replace("REPLACED", &replaced.to_string());
    Box::leak(format!("{setup}\n    {calls}").into_boxed_str())
}

fn overlay_cards() -> &'static [Card] {
    cards(vec![SPELL_HAND, MZONE0, HAND1, HAND2])
}

#[test]
fn an_overlay_removal_offers_the_replacement_and_the_replacement_pays_part() {
    // the replacement reports 1 detached: one more material is chosen (a card prompt follows the yes/no)
    let script = spell_script(OVERLAY_PREPARE, overlay_body(1, "Debug.Message('check', Duel.CheckRemoveOverlayCard(tp, 1, 0, 2, REASON_COST), Duel.CheckRemoveOverlayCard(tp, 1, 0, 3, REASON_COST), xyz:CheckRemoveOverlayCard(tp, 2, REASON_COST), xyz:CheckRemoveOverlayCard(tp, 5, REASON_COST))
    Debug.Message('removed', Duel.RemoveOverlayCard(tp, 1, 0, 1, 2, REASON_COST))
    Debug.Message('left', xyz:GetOverlayCount())"));
    run(&Scenario {
        name: "overlay replace partial",
        script,
        cards: overlay_cards(),
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(1),
            vec![0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x0c],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn an_overlay_removal_may_decline_the_replacement() {
    let script = spell_script(
        OVERLAY_PREPARE,
        overlay_body(
            1,
            "Debug.Message('removed', Duel.RemoveOverlayCard(tp, 1, 0, 2, 2, REASON_COST))
    Debug.Message('left', xyz:GetOverlayCount())",
        ),
    );
    run(&Scenario {
        name: "overlay replace declined",
        script,
        cards: overlay_cards(),
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(0),
            vec![0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0],
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x0c],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn an_overlay_replacement_that_pays_everything_ends_the_removal() {
    let script = spell_script(
        OVERLAY_PREPARE,
        overlay_body(
            2,
            "Debug.Message('removed', Duel.RemoveOverlayCard(tp, 1, 0, 2, 2, REASON_COST))
    Debug.Message('left', xyz:GetOverlayCount())
    Debug.Message('card', xyz:RemoveOverlayCard(tp, 1, 2, REASON_EFFECT))",
        ),
    );
    run(&Scenario {
        name: "overlay replace all",
        script,
        cards: overlay_cards(),
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(1),
            resp(1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x0c],
        activations: None,
        draws: (0, 0),
    });
}

// ---- EFFECT_LPCOST_REPLACE / EFFECT_LPCOST_CHANGE ----

const LP_REPLACE: &str = "local er = Effect.CreateEffect(c)
    er:SetDescription(4321)
    er:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
    er:SetCode(EFFECT_LPCOST_REPLACE)
    er:SetCondition(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('lcon', tp, ep, ev, r, rp, re ~= nil) return ev >= 1000 end)
    er:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('lop', tp, ep, ev, r) end)
    Duel.RegisterEffect(er, tp)";

const LP_REPLACE_2: &str = "local er2 = Effect.CreateEffect(c)
    er2:SetDescription(4322)
    er2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
    er2:SetCode(EFFECT_LPCOST_REPLACE)
    er2:SetCondition(function(e, tp, eg, ep, ev, re, r, rp) return ev >= 1000 end)
    er2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('lop2', tp, ep, ev, r) end)
    Duel.RegisterEffect(er2, tp)";

const LP_CHANGE: &str = "local ec = Effect.CreateEffect(c)
    ec:SetType(EFFECT_TYPE_FIELD)
    ec:SetCode(EFFECT_LPCOST_CHANGE)
    ec:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    ec:SetTargetRange(1, 0)
    ec:SetValue(function(e, re, rp, val) Debug.Message('lchg', re ~= nil, rp, val) return val * 2 end)
    Duel.RegisterEffect(ec, tp)";

#[test]
fn an_lp_cost_may_be_paid_or_replaced() {
    let body = format!(
        "{LP_REPLACE}
    Debug.Message('check', Duel.CheckLPCost(tp, 9000), Duel.CheckLPCost(tp, 1000), Duel.CheckLPCost(tp, 500), Duel.CheckLPCost(tp, 0))
    Duel.PayLPCost(tp, 1000)
    Debug.Message('lp', Duel.GetLP(tp))
    Duel.PayLPCost(tp, 9000)
    Debug.Message('lp', Duel.GetLP(tp))
    Duel.PayLPCost(tp, 500)
    Debug.Message('lp', Duel.GetLP(tp))"
    );
    let script = spell_script("", Box::leak(body.into_boxed_str()));
    for (name, answer) in [("lp replace declined", 0), ("lp replace used", 1)] {
        run(&Scenario {
            name,
            script,
            cards: cards(vec![SPELL_HAND]),
            responses: &[
                resp(5),
                vec![0, 0x08, 0],
                resp(-1),
                resp(-1),
                resp(answer),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b, 0x0c],
            activations: None,
            draws: (0, 0),
        });
    }
}

#[test]
fn several_lp_cost_replacements_are_offered_as_options() {
    let body = format!(
        "{LP_REPLACE}
    {LP_REPLACE_2}
    Duel.PayLPCost(tp, 2000)
    Debug.Message('lp', Duel.GetLP(tp))"
    );
    let script = spell_script("", Box::leak(body.into_boxed_str()));
    for (name, answer) in [
        ("lp options plain", 0),
        ("lp options first", 1),
        ("lp options second", 2),
    ] {
        run(&Scenario {
            name,
            script,
            cards: cards(vec![SPELL_HAND]),
            responses: &[
                resp(5),
                vec![0, 0x08, 0],
                resp(-1),
                resp(-1),
                resp(answer),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b, 0x0e],
            activations: None,
            draws: (0, 0),
        });
    }
}

#[test]
fn an_lp_cost_change_rewrites_the_cost_before_the_replacement() {
    let body = format!(
        "{LP_CHANGE}
    {LP_REPLACE}
    Debug.Message('check', Duel.CheckLPCost(tp, 4000), Duel.CheckLPCost(tp, 4500), Duel.CheckLPCost(tp, 900))
    Duel.PayLPCost(tp, 4000)
    Debug.Message('lp', Duel.GetLP(tp))
    Duel.PayLPCost(tp, 300)
    Debug.Message('lp', Duel.GetLP(tp))"
    );
    let script = spell_script("", Box::leak(body.into_boxed_str()));
    run(&Scenario {
        name: "lp change",
        script,
        cards: cards(vec![SPELL_HAND]),
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(0),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x0c],
        activations: None,
        draws: (0, 0),
    });
}

// ---- EFFECT_CHAIN_MATERIAL ----

#[test]
fn a_chain_material_effect_is_found_for_its_player() {
    let body = "local er = Effect.CreateEffect(c)
    er:SetType(EFFECT_TYPE_FIELD)
    er:SetCode(EFFECT_CHAIN_MATERIAL)
    er:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    er:SetTargetRange(1, 0)
    er:SetValue(aux.TRUE)
    er:SetTarget(function() end)
    er:SetOperation(function() end)
    Duel.RegisterEffect(er, tp)
    Debug.Message('cm', Duel.GetChainMaterial(tp) == er, Duel.GetChainMaterial(1 - tp) == nil, Duel.GetChainMaterial(2))
    Debug.Message('aff', Duel.IsPlayerAffectedByEffect(tp, EFFECT_CHAIN_MATERIAL) == er, Duel.IsPlayerAffectedByEffect(1 - tp, EFFECT_CHAIN_MATERIAL) == nil)";
    run_with(
        &Scenario {
            name: "chain material",
            script: spell_script("", body),
            cards: cards(vec![SPELL_HAND]),
            responses: &[resp(5), vec![0, 0x08, 0], resp(-1)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

// ---- field-kind EFFECT_SET_CONTROL with a condition ----

/// A face-up Spell in the Spell/Trap Zone that takes the opponent's monsters while player 0 has more than 1000 life
/// points (`flip`: it turns the stolen monster face-down first, which freezes the control into a plain effect).
fn control_script(flip: bool) -> &'static str {
    let flip = if flip {
        "Duel.ChangePosition(tc, POS_FACEDOWN_DEFENSE)"
    } else {
        ""
    };
    let script = format!(
        "function s.initial_effect(c)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_ACTIVATE)
  e0:SetCode(EVENT_FREE_CHAIN)
  c:RegisterEffect(e0)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD)
  e1:SetCode(EFFECT_SET_CONTROL)
  e1:SetRange(LOCATION_SZONE)
  e1:SetTargetRange(0, LOCATION_MZONE)
  e1:SetCondition(function(e) return Duel.GetLP(0) > 1000 end)
  e1:SetValue(function(e, tc) return e:GetHandlerPlayer() end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_IGNITION)
  e2:SetRange(LOCATION_SZONE)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetMatchingGroup(function(c) return c:GetOwner() ~= tp end, tp, LOCATION_MZONE, 0, nil):GetFirst()
    Debug.Message('stolen', tc ~= nil and tc:GetControler())
    {flip}
    Duel.SetLP(tp, 500)
    Duel.Readjust()
    Debug.Message('after', tc:GetControler(), tc:GetOwner())
    Duel.Destroy(e:GetHandler(), REASON_EFFECT)
    Debug.Message('gone', tc:GetControler())
    Duel.Readjust()
    Duel.RaiseEvent(c, EVENT_CUSTOM+1, nil, 0, 0, 0, 0)
    Debug.Message('end', tc:GetControler(), Duel.GetMatchingGroupCount(function(c) return c:GetOwner() ~= tp end, tp, LOCATION_MZONE, 0, nil))
  end)
  c:RegisterEffect(e2)
end"
    );
    Box::leak(script.into_boxed_str())
}

fn control_cards() -> &'static [Card] {
    cards(vec![
        Card {
            team: 0,
            code: 0,
            location: 0x08,
            sequence: 0,
            position: 0x1,
        },
        OPP_MZONE0,
    ])
}

#[test]
fn a_conditional_field_control_effect_follows_its_condition() {
    run(&Scenario {
        name: "field control",
        script: control_script(false),
        cards: control_cards(),
        responses: &[vec![0, 0x04, 1], resp(5), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn turning_a_controlled_monster_face_down_freezes_the_control() {
    run(&Scenario {
        name: "field control frozen",
        script: control_script(true),
        cards: control_cards(),
        responses: &[vec![0, 0x04, 1], resp(5), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: None,
        draws: (0, 0),
    });
}

// ---- EFFECT_DESTROY_REPLACE and field auras with a hand range ----

#[test]
fn a_destroy_replacement_in_the_hand_may_take_the_place_of_a_destruction() {
    let script = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_HAND)
  e1:SetOperation(function(e, tp)
    Debug.Message('destroy', Duel.Destroy(Duel.GetFieldGroup(tp, LOCATION_MZONE, 0), REASON_EFFECT))
    Debug.Message('hand', e:GetHandler():GetLocation())
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
  e2:SetCode(EFFECT_DESTROY_REPLACE)
  e2:SetRange(LOCATION_HAND)
  e2:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return eg:IsExists(Card.IsLocation, 1, nil, LOCATION_MZONE) end
    return Duel.SelectEffectYesNo(tp, e:GetHandler())
  end)
  e2:SetValue(function(e, c) return c:IsLocation(LOCATION_MZONE) and c:IsControler(e:GetHandlerPlayer()) end)
  e2:SetOperation(function(e, tp) Debug.Message('replaced', e:GetHandler():GetLocation()) Duel.SendtoGrave(e:GetHandler(), REASON_EFFECT+REASON_REPLACE) end)
  c:RegisterEffect(e2)
end";
    let hand = || Card {
        team: 0,
        code: 0,
        location: 0x02,
        sequence: 0,
        position: 0x8,
    };
    for (name, answer) in [
        ("hand destroy replace used", 1),
        ("hand destroy replace declined", 0),
    ] {
        run(&Scenario {
            name,
            script,
            cards: cards(vec![hand(), MZONE0, OPP_MZONE0]),
            responses: &[
                resp(5),
                resp(-1),
                resp(-1),
                resp(answer),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b, 0x0c],
            activations: None,
            draws: (0, 0),
        });
    }
}

#[test]
fn field_auras_of_a_card_in_the_hand_apply() {
    let script = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_HAND)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local tc = g:GetFirst()
    Debug.Message('atk', tc:GetAttack(), tc:GetDefense())
    Debug.Message('grave', Duel.SendtoGrave(tc, REASON_EFFECT))
    Debug.Message('atk2', Duel.GetFieldGroup(1 - tp, LOCATION_MZONE, 0):GetFirst():GetAttack())
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD)
  e2:SetCode(EFFECT_UPDATE_ATTACK)
  e2:SetRange(LOCATION_HAND)
  e2:SetTargetRange(LOCATION_MZONE, LOCATION_MZONE)
  e2:SetValue(500)
  c:RegisterEffect(e2)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD)
  e3:SetCode(EFFECT_CANNOT_TO_GRAVE)
  e3:SetRange(LOCATION_HAND)
  e3:SetTargetRange(LOCATION_MZONE, 0)
  c:RegisterEffect(e3)
  local e4 = Effect.CreateEffect(c)
  e4:SetType(EFFECT_TYPE_FIELD)
  e4:SetCode(EFFECT_CANNOT_SUMMON)
  e4:SetRange(LOCATION_HAND)
  e4:SetTargetRange(1, 0)
  c:RegisterEffect(e4)
end";
    let hand = || Card {
        team: 0,
        code: 0,
        location: 0x02,
        sequence: 0,
        position: 0x8,
    };
    run(&Scenario {
        name: "hand auras",
        script,
        cards: cards(vec![hand(), MZONE0, OPP_MZONE0]),
        responses: &[resp(5), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

// ---- field-kind EFFECT_MATERIAL_CHECK ----

#[test]
fn a_field_material_check_runs_when_materials_are_set() {
    let body = "local er = Effect.CreateEffect(c)
    er:SetType(EFFECT_TYPE_FIELD)
    er:SetCode(EFFECT_MATERIAL_CHECK)
    er:SetProperty(EFFECT_FLAG_CANNOT_DISABLE+EFFECT_FLAG_SET_AVAILABLE+EFFECT_FLAG_IGNORE_RANGE)
    er:SetTargetRange(0xff, 0xff)
    er:SetValue(function(e, tc) Debug.Message('check', tc:GetCode() > 0, tc:GetMaterialCount(), tc:GetMaterial():GetCount()) return 0 end)
    Duel.RegisterEffect(er, tp)
    local xyz = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local mats = Duel.GetFieldGroup(tp, LOCATION_HAND, 0)
    xyz:SetMaterial(mats)
    Debug.Message('set', xyz:GetMaterialCount())
    xyz:SetMaterial(nil)
    Debug.Message('cleared', xyz:GetMaterialCount())";
    run(&Scenario {
        name: "field material check",
        script: spell_script("", body),
        cards: overlay_cards(),
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn a_card_owned_field_material_check_runs_from_the_spell_zone() {
    let prepare = "local em = Effect.CreateEffect(c)
  em:SetType(EFFECT_TYPE_FIELD)
  em:SetCode(EFFECT_MATERIAL_CHECK)
  em:SetRange(LOCATION_SZONE)
  em:SetTargetRange(LOCATION_MZONE, 0)
  em:SetValue(function(e, tc) Debug.Message('mcheck', tc:GetMaterialCount()) return 0 end)
  c:RegisterEffect(em)";
    let body = "local xyz = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    xyz:SetMaterial(Duel.GetFieldGroup(tp, LOCATION_HAND, 0))
    Debug.Message('set', xyz:GetMaterialCount())";
    run(&Scenario {
        name: "card field material check",
        script: spell_script(prepare, body),
        cards: overlay_cards(),
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}
