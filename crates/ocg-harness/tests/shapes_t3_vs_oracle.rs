//! Slice T3 differential scenarios: events whose raise sites were audited and admitted by the effect gate
//! (`EVENT_LEAVE_GRAVE`, `EVENT_TOHAND_CONFIRM`, `EVENT_CONFIRM`, `EVENT_DISCARD`, `EVENT_MOVE`, `EVENT_DRAW`, the toss events,
//! `EVENT_LEVEL_UP`, `EVENT_DETACH_MATERIAL`, hand-ranged `EVENT_CHAINING`, phase codes nothing raises), the
//! `EFFECT_LIMIT_SUMMON_PROC` / `EFFECT_SET_SUMMON_COUNT_LIMIT` / `EFFECT_ATTACK_COST` consumers and `EFFECT_BP_TWICE`.
//! Every scenario compares the Rust core with the C++ oracle at each `process` call (messages, log lines, queries).

mod common;
use common::*;

const MZONE0: Card = Card {
    team: 0,
    code: 0,
    location: 0x04,
    sequence: 0,
    position: 0x1,
};
const MZONE1: Card = Card {
    team: 0,
    code: 0,
    location: 0x04,
    sequence: 1,
    position: 0x1,
};
const FILLER_MZONE: Card = Card {
    team: 0,
    code: 1,
    location: 0x04,
    sequence: 2,
    position: 0x1,
};
const GRAVE0: Card = Card {
    team: 0,
    code: 0,
    location: 0x10,
    sequence: 0,
    position: 0x1,
};
const GRAVE1: Card = Card {
    team: 0,
    code: 1,
    location: 0x10,
    sequence: 1,
    position: 0x1,
};
const HAND0: Card = Card {
    team: 0,
    code: 0,
    location: 0x02,
    sequence: 0,
    position: 0x8,
};
const HAND1: Card = Card {
    team: 0,
    code: 1,
    location: 0x02,
    sequence: 1,
    position: 0x8,
};
const OPP_HAND: Card = Card {
    team: 1,
    code: 1,
    location: 0x02,
    sequence: 0,
    position: 0x8,
};

/// Which listener shapes a scenario registers for the event.
#[derive(Clone, Copy)]
struct Shapes {
    single: bool,
    field: bool,
    cont: bool,
    card_cont: bool,
    quick: bool,
}

const ALL: Shapes = Shapes {
    single: true,
    field: true,
    cont: true,
    card_cont: true,
    quick: false,
};
const FIELD_ONLY: Shapes = Shapes {
    single: false,
    field: true,
    cont: true,
    card_cont: true,
    quick: false,
};

/// A script whose cards listen to `event` in the chosen shapes (each listener logs what it received) and
/// whose Main Phase 1 start runs `action` (as a global continuous effect).
fn listeners(event: &str, shapes: Shapes, action: &str) -> &'static str {
    let mut s = String::from(
        "local function log(tag)
  return function(e, tp, eg, ep, ev, re, r, rp)
    local n, first = 0, 0
    if eg then n = eg:GetCount() local f = eg:GetFirst() if f then first = f:GetCode() end end
    Debug.Message(tag, n, first, ep, ev, r, rp, re ~= nil, tp)
  end
end
function s.initial_effect(c)
",
    );
    if shapes.single {
        s += &format!("  local e1 = Effect.CreateEffect(c) e1:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_F) e1:SetCode({event}) e1:SetOperation(log('single')) c:RegisterEffect(e1)\n");
    }
    if shapes.field {
        s += &format!("  local e2 = Effect.CreateEffect(c) e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_F) e2:SetCode({event}) e2:SetRange(LOCATION_MZONE) e2:SetOperation(log('field')) c:RegisterEffect(e2)\n");
    }
    if shapes.card_cont {
        s += &format!("  local e3 = Effect.CreateEffect(c) e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode({event}) e3:SetRange(LOCATION_MZONE) e3:SetOperation(log('card_cont')) c:RegisterEffect(e3)\n");
    }
    if shapes.quick {
        s += &format!("  local e5 = Effect.CreateEffect(c) e5:SetType(EFFECT_TYPE_QUICK_F) e5:SetCode({event}) e5:SetRange(LOCATION_MZONE) e5:SetOperation(log('quick')) c:RegisterEffect(e5)\n");
    }
    if shapes.cont {
        s += &format!("  if not s.reg then s.reg = true local e4 = Effect.CreateEffect(c) e4:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e4:SetCode({event}) e4:SetOperation(log('global')) Duel.RegisterEffect(e4, 0) end\n");
    }
    // the action is the operation of an ignition effect of the first card (activated with response 5), so that the
    // triggers it raises chain after the operation as in a real duel
    s += &format!(
        "  if s.act then return end
  s.act = true
  local ea = Effect.CreateEffect(c) ea:SetType(EFFECT_TYPE_IGNITION) ea:SetRange(LOCATION_MZONE)
  ea:SetOperation(function(e, tp)
    {action}
  end)
  c:RegisterEffect(ea)
end"
    );
    Box::leak(s.into_boxed_str())
}

fn check(name: &'static str, script: &'static str, cards: &'static [Card]) {
    check_with(name, script, cards, &[]);
}

fn check_with(
    name: &'static str,
    script: &'static str,
    cards: &'static [Card],
    responses: &[Vec<u8>],
) {
    // activate the ignition effect that runs the action, pass the two chain windows of the activation, answer the prompts
    // the operation raises, then pass whatever windows and forced triggers follow until the next idle prompt
    let mut all = vec![resp(5), resp(-1), resp(-1)];
    all.extend(responses.iter().cloned());
    all.push(AUTO_PASS.to_vec());
    let all: &'static [Vec<u8>] = Box::leak(all.into_boxed_slice());
    run_with(
        &Scenario {
            name,
            script,
            cards,
            responses: all,
            expect: &[0x28],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

const ZONE_CARDS: &[Card] = &[
    MZONE0,
    MZONE1,
    FILLER_MZONE,
    GRAVE0,
    GRAVE1,
    HAND0,
    HAND1,
    OPP_HAND,
];

fn grave_group() -> &'static str {
    "local g = Duel.GetFieldGroup(0, LOCATION_GRAVE, 0)"
}

// ---- EVENT_LEAVE_GRAVE (1031) ----

#[test]
fn leave_grave_by_send_to_hand() {
    check(
        "leave grave hand",
        listeners(
            "EVENT_LEAVE_GRAVE",
            ALL,
            &format!("{} Duel.SendtoHand(g, nil, REASON_EFFECT)", grave_group()),
        ),
        ZONE_CARDS,
    );
}

#[test]
fn leave_grave_by_special_summon() {
    check_with(
        "leave grave spsummon",
        listeners(
            "EVENT_LEAVE_GRAVE",
            ALL,
            &format!(
                "{} Duel.SpecialSummon(g, 0, 0, 0, false, false, POS_FACEUP_ATTACK, 0x18)",
                grave_group()
            ),
        ),
        ZONE_CARDS,
        &[vec![0, 0x04, 3], vec![0, 0x04, 4]],
    );
}

#[test]
fn leave_grave_by_remove() {
    check(
        "leave grave remove",
        listeners(
            "EVENT_LEAVE_GRAVE",
            ALL,
            &format!(
                "{} Duel.Remove(g, POS_FACEUP, REASON_EFFECT)",
                grave_group()
            ),
        ),
        ZONE_CARDS,
    );
}

#[test]
fn leave_grave_by_send_to_deck() {
    check(
        "leave grave deck",
        listeners(
            "EVENT_LEAVE_GRAVE",
            ALL,
            &format!(
                "{} Duel.SendtoDeck(g, nil, SEQ_DECKTOP, REASON_EFFECT)",
                grave_group()
            ),
        ),
        ZONE_CARDS,
    );
}

#[test]
fn leave_grave_by_move_to_field() {
    check_with("leave grave move to field", listeners("EVENT_LEAVE_GRAVE", ALL, &format!("{} Duel.MoveToField(g:GetFirst(), 0, 0, LOCATION_MZONE, POS_FACEUP_ATTACK, true, 0x8)", grave_group())), ZONE_CARDS, &[vec![0, 0x04, 3]]);
}

#[test]
fn leave_grave_by_single_send_to_hand_step() {
    check(
        "leave grave step",
        listeners(
            "EVENT_LEAVE_GRAVE",
            ALL,
            &format!(
                "{} local tc = g:GetFirst() Duel.SendtoHand(tc, nil, REASON_EFFECT)",
                grave_group()
            ),
        ),
        ZONE_CARDS,
    );
}

// ---- EVENT_TOHAND_CONFIRM (1212) and EVENT_CONFIRM (1211) ----

/// Registered by the action: confirms what was added to the hand, which is when `EVENT_TOHAND_CONFIRM` is raised.
const CONFIRM_ON_TO_HAND: &str = "local ep = Effect.CreateEffect(e:GetHandler()) ep:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) ep:SetCode(EVENT_TO_HAND)
    ep:SetOperation(function(e, tp, eg) Debug.Message('to hand', eg:GetCount()) Duel.ConfirmCards(1, eg) end)
    Duel.RegisterEffect(ep, 0)";

#[test]
fn tohand_confirm_during_a_to_hand_event() {
    check(
        "tohand confirm",
        listeners(
            "EVENT_TOHAND_CONFIRM",
            ALL,
            &format!(
                "{CONFIRM_ON_TO_HAND} {} Duel.SendtoHand(g, nil, REASON_EFFECT)",
                grave_group()
            ),
        ),
        ZONE_CARDS,
    );
}

#[test]
fn tohand_confirm_of_a_single_card_during_a_to_hand_event() {
    check(
        "tohand confirm single",
        listeners(
            "EVENT_TOHAND_CONFIRM",
            ALL,
            &format!(
                "local ep = Effect.CreateEffect(e:GetHandler()) ep:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) ep:SetCode(EVENT_TO_HAND)
    ep:SetOperation(function(e, tp, eg) Debug.Message('to hand', eg:GetCount()) Duel.ConfirmCards(1, eg:GetFirst()) end)
    Duel.RegisterEffect(ep, 0) {} Duel.SendtoHand(g:GetFirst(), nil, REASON_EFFECT)",
                grave_group()
            ),
        ),
        ZONE_CARDS,
    );
}

#[test]
fn tohand_confirm_is_not_raised_outside_a_to_hand_event() {
    check(
        "tohand confirm outside",
        listeners(
            "EVENT_TOHAND_CONFIRM",
            ALL,
            "local g = Duel.GetFieldGroup(0, LOCATION_HAND, 0) Duel.ConfirmCards(1, g)",
        ),
        ZONE_CARDS,
    );
}

#[test]
fn confirm_by_confirm_cards() {
    check("confirm", listeners("EVENT_CONFIRM", ALL, "local g = Duel.GetFieldGroup(0, LOCATION_HAND+LOCATION_GRAVE, 0) Duel.ConfirmCards(1, g)"), ZONE_CARDS);
}

#[test]
fn confirm_by_single_card() {
    check(
        "confirm single",
        listeners(
            "EVENT_CONFIRM",
            ALL,
            "local g = Duel.GetFieldGroup(0, LOCATION_HAND, 0) Duel.ConfirmCards(1, g:GetFirst())",
        ),
        ZONE_CARDS,
    );
}

// ---- EVENT_DISCARD (1018), EVENT_MOVE (1030), EVENT_DRAW (1110) ----

#[test]
fn discard_by_send_to_grave() {
    check("discard", listeners("EVENT_DISCARD", ALL, "local g = Duel.GetFieldGroup(0, LOCATION_HAND, 0) Duel.SendtoGrave(g, REASON_EFFECT+REASON_DISCARD)"), ZONE_CARDS);
}

#[test]
fn discard_by_discard_hand() {
    check_with(
        "discard hand",
        listeners(
            "EVENT_DISCARD",
            ALL,
            "Duel.DiscardHand(0, nil, 1, 1, REASON_EFFECT+REASON_DISCARD, nil)",
        ),
        ZONE_CARDS,
        &[ocg_harness::prompt::cards_response(&[0])],
    );
}

#[test]
fn discard_by_discard_deck() {
    check(
        "discard deck",
        listeners(
            "EVENT_DISCARD",
            ALL,
            "Duel.DiscardDeck(0, 2, REASON_EFFECT+REASON_DISCARD)",
        ),
        ZONE_CARDS,
    );
}

#[test]
fn move_by_send_to_grave() {
    check(
        "move grave",
        listeners(
            "EVENT_MOVE",
            ALL,
            "local g = Duel.GetFieldGroup(0, LOCATION_MZONE, 0) Duel.SendtoGrave(g, REASON_EFFECT)",
        ),
        ZONE_CARDS,
    );
}

#[test]
fn move_by_sequence_change() {
    check("move sequence", listeners("EVENT_MOVE", ALL, "local g = Duel.GetFieldGroup(0, LOCATION_MZONE, 0) Duel.MoveSequence(g:GetFirst(), 3) Duel.SwapSequence(g:GetFirst(), g:GetNext())"), ZONE_CARDS);
}

#[test]
fn move_by_draw_and_summon() {
    check_with(
        "move draw",
        listeners("EVENT_MOVE", ALL, "Duel.Draw(0, 2, REASON_EFFECT) local g = Duel.GetFieldGroup(0, LOCATION_GRAVE, 0) Duel.SpecialSummon(g, 0, 0, 0, false, false, POS_FACEUP_ATTACK, 0x18)"),
        ZONE_CARDS,
        &[vec![0, 0x04, 3], vec![0, 0x04, 4]],
    );
}

#[test]
fn move_by_control_change() {
    check_with("move control", listeners("EVENT_MOVE", ALL, "local g = Duel.GetFieldGroup(0, LOCATION_MZONE, 0) Duel.GetControl(g:GetFirst(), 1, 0, 0, 0x1)"), ZONE_CARDS, &[vec![1, 0x04, 0]]);
}

#[test]
fn draw_listeners_all_shapes() {
    check(
        "draw",
        listeners(
            "EVENT_DRAW",
            Shapes { quick: true, ..ALL },
            "Duel.Draw(0, 2, REASON_EFFECT) Duel.Draw(1, 1, REASON_EFFECT)",
        ),
        ZONE_CARDS,
    );
}

// ---- toss events (1150-1153) ----

#[test]
fn toss_coin_events() {
    check(
        "toss coin",
        listeners(
            "EVENT_TOSS_COIN",
            FIELD_ONLY,
            "local a, b = Duel.TossCoin(0, 2) Debug.Message('coins', a, b)",
        ),
        ZONE_CARDS,
    );
}

#[test]
fn toss_dice_events() {
    check(
        "toss dice",
        listeners(
            "EVENT_TOSS_DICE",
            FIELD_ONLY,
            "local a, b = Duel.TossDice(0, 2) Debug.Message('dice', a, b)",
        ),
        ZONE_CARDS,
    );
}

#[test]
fn toss_coin_negate_events() {
    check(
        "toss coin negate",
        listeners(
            "EVENT_TOSS_COIN_NEGATE",
            FIELD_ONLY,
            "local a = Duel.TossCoin(0, 1) Debug.Message('coin', a)",
        ),
        ZONE_CARDS,
    );
}

#[test]
fn toss_dice_negate_events() {
    check(
        "toss dice negate",
        listeners(
            "EVENT_TOSS_DICE_NEGATE",
            FIELD_ONLY,
            "local a = Duel.TossDice(0, 1) Debug.Message('die', a)",
        ),
        ZONE_CARDS,
    );
}

// ---- phase codes nothing raises (4608 = EVENT_PHASE + PHASE_MAIN2) ----

#[test]
fn inert_phase_events_are_admitted() {
    check(
        "phase main2",
        listeners(
            "EVENT_PHASE+PHASE_MAIN2",
            Shapes {
                single: false,
                field: true,
                cont: true,
                card_cont: true,
                quick: false,
            },
            "Debug.Message('main1')",
        ),
        ZONE_CARDS,
    );
}

// ---- EVENT_LEVEL_UP, EVENT_DETACH_MATERIAL ----

#[test]
fn level_up_is_raised_when_an_update_level_effect_is_registered() {
    check(
        "level up",
        listeners(
            "EVENT_LEVEL_UP",
            ALL,
            "local g = Duel.GetFieldGroup(0, LOCATION_MZONE, 0) local tc = g:GetFirst()
    local e1 = Effect.CreateEffect(tc) e1:SetType(EFFECT_TYPE_SINGLE) e1:SetCode(EFFECT_UPDATE_LEVEL) e1:SetValue(2) tc:RegisterEffect(e1)
    local e2 = Effect.CreateEffect(tc) e2:SetType(EFFECT_TYPE_SINGLE) e2:SetCode(EFFECT_UPDATE_LEVEL) e2:SetValue(-1) tc:RegisterEffect(e2)
    local e3 = Effect.CreateEffect(tc) e3:SetType(EFFECT_TYPE_SINGLE) e3:SetCode(EFFECT_UPDATE_LEVEL) e3:SetProperty(EFFECT_FLAG_SINGLE_RANGE) e3:SetRange(LOCATION_MZONE) e3:SetValue(3) tc:RegisterEffect(e3)",
        ),
        ZONE_CARDS,
    );
}

const OVERLAY_CARDS: &[Card] = &[
    MZONE0,
    MZONE1,
    HAND1,
    Card {
        team: 0,
        code: 1,
        location: 0x02,
        sequence: 2,
        position: 0x8,
    },
    GRAVE1,
];

#[test]
fn detach_material_is_raised_when_overlay_units_are_sent_away() {
    check(
        "detach",
        listeners(
            "EVENT_DETACH_MATERIAL",
            ALL,
            "local tc = Duel.GetFieldGroup(0, LOCATION_MZONE, 0):GetFirst()
    Duel.Overlay(tc, Duel.GetFieldGroup(0, LOCATION_HAND, 0))
    Debug.Message('overlay', tc:GetOverlayCount())
    Duel.SendtoGrave(tc:GetOverlayGroup(), REASON_EFFECT)",
        ),
        OVERLAY_CARDS,
    );
}

#[test]
fn detach_material_is_raised_when_one_overlay_unit_is_removed() {
    check_with(
        "detach remove overlay",
        listeners(
            "EVENT_DETACH_MATERIAL",
            ALL,
            "local tc = Duel.GetFieldGroup(0, LOCATION_MZONE, 0):GetFirst()
    Duel.Overlay(tc, Duel.GetFieldGroup(0, LOCATION_HAND, 0))
    Debug.Message('removed', tc:RemoveOverlayCard(0, 1, 1, REASON_EFFECT))",
        ),
        OVERLAY_CARDS,
        &[ocg_harness::prompt::cards_response(&[0])],
    );
}

// ---- EFFECT_LIMIT_SUMMON_PROC ----

fn limit_summon_proc(cond: bool) -> &'static str {
    Box::leak(
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_SINGLE) e1:SetProperty(EFFECT_FLAG_CANNOT_DISABLE+EFFECT_FLAG_UNCOPYABLE)
  e1:SetCode(EFFECT_LIMIT_SUMMON_PROC) e1:SetValue(SUMMON_TYPE_TRIBUTE)
  e1:SetCondition(function(e, c, minc, zone, rel, exe)
    if c == nil then return true end
    Debug.Message('cond', c:GetCode(), minc, zone, rel, exe == nil)
    return {cond}
  end)
  e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp, c, minc, zone, rel, exe)
    Debug.Message('op', c:GetCode(), minc, zone, rel, exe == nil, c:GetSummonType())
  end)
  c:RegisterEffect(e1)
  if s.reg then return end
  s.reg = true
  local ea = Effect.CreateEffect(c) ea:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) ea:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  ea:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_HAND, 0)
    for tc in aux.Next(g) do Debug.Message('summonable', tc:GetCode(), tc:IsSummonable(true, nil), tc:IsSummonable(false, nil, 0, 0x1f)) end
  end)
  Duel.RegisterEffect(ea, 0)
end"
        )
        .into_boxed_str(),
    )
}

#[test]
fn a_limit_summon_procedure_replaces_the_ordinary_summon() {
    run_with(
        &Scenario {
            name: "limit summon proc",
            script: limit_summon_proc(true),
            cards: &[HAND0, HAND1],
            responses: &[resp(0), vec![0, 0x04, 0]],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn a_failing_limit_summon_procedure_forbids_the_summon() {
    run_with(
        &Scenario {
            name: "limit summon proc fails",
            script: limit_summon_proc(false),
            cards: &[HAND0, HAND1],
            responses: &[resp(0), vec![0, 0x04, 0]],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

// ---- EFFECT_SET_SUMMON_COUNT_LIMIT ----

#[test]
fn a_summon_count_limit_effect_allows_a_second_normal_summon() {
    run_with(
        &Scenario {
            name: "summon count limit",
            script: "function s.initial_effect(c)
  if s.reg then return end
  s.reg = true
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD) e1:SetCode(EFFECT_SET_SUMMON_COUNT_LIMIT) e1:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
  e1:SetTargetRange(1, 0) e1:SetValue(2)
  Duel.RegisterEffect(e1, 0)
  local ea = Effect.CreateEffect(c) ea:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) ea:SetCode(EVENT_SUMMON_SUCCESS)
  ea:SetOperation(function(e, tp, eg) Debug.Message('summoned', eg:GetFirst():GetCode(), Duel.CheckSummonedCount(), Duel.CheckSummonedCount(eg:GetFirst())) end)
  Duel.RegisterEffect(ea, 0)
end",
            cards: &[HAND0, HAND1, Card { team: 0, code: 1, location: 0x02, sequence: 2, position: 0x8 }],
            responses: &[resp(0), vec![0, 0x04, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(0), vec![0, 0x04, 1]],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

// ---- EFFECT_ATTACK_COST on the attacker itself, with an operation ----

const ATTACK_COST_CARDS: &[Card] = &[
    MZONE0,
    Card {
        team: 1,
        code: 1,
        location: 0x04,
        sequence: 0,
        position: 0x4,
    },
];
const TO_BATTLE_AND_ATTACK: [i32; 7] = [7, -1, 7, -1, 6, -1, 1];

fn attack_cost_script(with_player_cost: bool) -> &'static str {
    let player = if with_player_cost {
        "local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local eb = Effect.CreateEffect(e:GetHandler())
    eb:SetType(EFFECT_TYPE_FIELD) eb:SetCode(EFFECT_ATTACK_COST)
    eb:SetProperty(EFFECT_FLAG_PLAYER_TARGET) eb:SetTargetRange(1, 0)
    eb:SetOperation(function(e, tp) Debug.Message('player cost', Duel.GetLP(tp)) Duel.PayLPCost(tp, 300) Duel.AttackCostPaid() end)
    Duel.RegisterEffect(eb, 0)
  end)
  Duel.RegisterEffect(e1, 0)"
    } else {
        ""
    };
    Box::leak(
        format!(
            "function s.initial_effect(c)
  local ea = Effect.CreateEffect(c)
  ea:SetType(EFFECT_TYPE_SINGLE) ea:SetCode(EFFECT_ATTACK_COST)
  ea:SetCost(function(e, c, tp) Debug.Message('card cost check', c:GetSequence(), tp) return Duel.GetLP(tp) > 1000 end)
  ea:SetOperation(function(e, tp) Debug.Message('card cost paid', Duel.GetLP(tp)) Duel.PayLPCost(tp, 500) Duel.AttackCostPaid() end)
  c:RegisterEffect(ea)
  {player}
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_ATTACK_ANNOUNCE)
  e0:SetOperation(function(e, tp) Debug.Message('announce', Duel.GetLP(tp), Duel.IsAttackCostPaid()) end)
  Duel.RegisterEffect(e0, 0)
end"
        )
        .into_boxed_str(),
    )
}

fn attack_responses(sort: bool) -> &'static [Vec<u8>] {
    let mut r: Vec<Vec<u8>> = TO_BATTLE_AND_ATTACK.iter().map(|v| resp(*v)).collect();
    if sort {
        r.push(vec![1, 0]);
    }
    r.push(vec![2, 0, 0, 0, 1, 0, 0, 0, 0]);
    r.extend((0..8).map(|_| resp(-1)));
    Box::leak(r.into_boxed_slice())
}

// ---- EFFECT_BP_TWICE ----

fn bp_twice_script(value: &str) -> &'static str {
    Box::leak(
        format!(
            "function s.initial_effect(c)
  if s.reg then return end
  s.reg = true
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD) e1:SetCode(EFFECT_BP_TWICE) e1:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
  e1:SetTargetRange(1, 0) {value}
  Duel.RegisterEffect(e1, 0)
  for _, code in ipairs({{EVENT_PHASE_START+PHASE_BATTLE_START, EVENT_PHASE_START+PHASE_MAIN2, EVENT_ATTACK_ANNOUNCE}}) do
    local e = Effect.CreateEffect(c)
    e:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e:SetCode(code)
    e:SetOperation(function(e, tp, eg, ep) Debug.Message('event', code, Duel.GetCurrentPhase(), Duel.GetBattlePhaseCount and Duel.GetActivityCount(tp, ACTIVITY_BATTLE_PHASE) or -1) end)
    Duel.RegisterEffect(e, 0)
  end
end"
        )
        .into_boxed_str(),
    )
}

fn bp_twice_run(name: &'static str, value: &str, responses: &'static [Vec<u8>]) {
    run_full(
        &Scenario {
            name,
            script: bp_twice_script(value),
            cards: ATTACK_COST_CARDS,
            responses,
            expect: &[0x0b, 0x0a],
            activations: None,
            draws: (0, 0),
        },
        false,
        None,
        0x100_0000,
    );
}

const TO_MY_BATTLE_PHASE: [i32; 5] = [7, -1, 7, -1, 6];

/// The turns up to the first Battle Phase, then the automatic answers (`[0xff, yes]`: chain windows passed, yes/no answered
/// with `yes`, battle prompts answered with "to Main Phase 2", stop at the next idle prompt).
fn to_battle_phase_then(rest: Vec<u8>) -> &'static [Vec<u8>] {
    let mut r: Vec<Vec<u8>> = TO_MY_BATTLE_PHASE.iter().map(|v| resp(*v)).collect();
    r.push(rest);
    Box::leak(r.into_boxed_slice())
}

#[test]
fn bp_twice_with_a_value_other_than_one_is_not_optional() {
    bp_twice_run(
        "bp twice value 2",
        "e1:SetValue(2)",
        to_battle_phase_then(vec![0xff, 0]),
    );
}

#[test]
fn bp_twice_with_an_optional_second_battle_phase() {
    bp_twice_run(
        "bp twice optional",
        "e1:SetValue(1)",
        to_battle_phase_then(vec![0xff, 1]),
    );
}

#[test]
fn an_optional_second_battle_phase_can_be_declined() {
    bp_twice_run(
        "bp twice declined",
        "e1:SetValue(1)",
        to_battle_phase_then(vec![0xff, 0]),
    );
}

#[test]
fn bp_twice_without_a_value_forces_the_second_battle_phase() {
    bp_twice_run("bp twice forced", "", to_battle_phase_then(vec![0xff, 0]));
}

#[test]
fn an_attack_cost_effect_on_the_attacker_runs_its_operation() {
    run_full(
        &Scenario {
            name: "card attack cost",
            script: attack_cost_script(false),
            cards: ATTACK_COST_CARDS,
            responses: attack_responses(false),
            expect: &[0x0b, 0x0a],
            activations: None,
            draws: (0, 0),
        },
        false,
        None,
        0x100_0000,
    );
}

#[test]
fn attack_costs_of_the_attacker_and_the_player_are_sorted_then_paid() {
    run_full(
        &Scenario {
            name: "card and player attack cost",
            script: attack_cost_script(true),
            cards: ATTACK_COST_CARDS,
            responses: attack_responses(true),
            expect: &[0x0b, 0x0a],
            activations: None,
            draws: (0, 0),
        },
        false,
        None,
        0x100_0000,
    );
}
