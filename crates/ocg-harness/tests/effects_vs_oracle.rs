//! Process-level differential tests of effects: a synthetic card script is served to both cores,
//! the same scripted responses are fed, and every `process` call must give the same status and
//! message bytes. Each scenario also names the message ids the oracle must have produced, so a
//! scenario that exercises nothing fails instead of passing vacuously.

mod common;
use common::*;

#[test]
fn ignition_effect_draws_a_card() {
    run(&Scenario {
        name: "ignition draw",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)
end",
        cards: &[Card {
            team: 0,
            code: 0,
            location: 0x04,
            sequence: 0,
            position: 0x1,
        }],
        // skip to the first idle prompt, activate effect 0 (command 5), then pass
        responses: &[resp(5), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x5a],
        activations: Some(1),
        draws: (0, 0),
    });
}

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
const CHAIN_FLOW: [i32; 4] = [-1, -1, -1, 0];

fn flow(first: i32) -> Vec<Vec<u8>> {
    vec![resp(first), resp(-1), resp(-1), resp(-1)]
}

#[test]
fn condition_false_is_not_offered() {
    run(&Scenario {
        name: "condition false",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetCondition(function(e, tp) Debug.Message('condition', tp) return false end)
  e1:SetOperation(function(e, tp) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(0),
        draws: (0, 0),
    });
}

#[test]
fn cost_false_at_check_is_not_offered() {
    run(&Scenario {
        name: "cost false",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetCost(function(e, tp, eg, ep, ev, re, r, rp, chk) Debug.Message('cost', tp, chk) if chk == 0 then return false end end)
  e1:SetOperation(function(e, tp) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(0), draws: (0, 0),
    });
}

#[test]
fn cost_target_and_operation_run_in_order_with_their_parameters() {
    run(&Scenario {
        name: "cost target operation",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetCost(function(e, tp, eg, ep, ev, re, r, rp, chk)
    Debug.Message('cost', tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return true end
    Duel.Draw(tp, 1, REASON_COST)
  end)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
    Debug.Message('target', tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return true end
  end)
  e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    Debug.Message('operation', tp, eg, ep, ev, re, r, rp)
    Duel.Draw(tp, 1, REASON_EFFECT)
    Duel.Draw(tp, 1, REASON_EFFECT)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0],
        responses: &flow(5),
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x5a],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn hand_effect_shuffles_the_hand_after_resolving() {
    run(&Scenario {
        name: "hand effect",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_HAND)
  e1:SetOperation(function(e, tp) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)
end",
        cards: &[
            Card {
                team: 0,
                code: 0,
                location: 0x02,
                sequence: 0,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x02,
                sequence: 1,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x02,
                sequence: 2,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x01,
                sequence: 0,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x01,
                sequence: 1,
                position: 0x8,
            },
        ],
        responses: &flow(5),
        expect: &[0x0b, 0x46, 0x47, 0x49, 0x4a, 0x21],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn two_effects_are_listed_in_order_and_both_can_be_used() {
    let responses = vec![
        resp((1 << 16) | 5),
        resp(-1),
        resp(-1),
        resp(-1),
        resp(-1),
        resp(5),
        resp(-1),
        resp(-1),
        resp(-1),
    ];
    run(&Scenario {
        name: "two effects",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) Debug.Message('op', e:GetHandler():GetSequence()) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0, MZONE1],
        responses: &responses,
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x5a],
        activations: Some(2), draws: (0, 0),
    });
    let _ = CHAIN_FLOW;
}

#[test]
fn an_error_after_a_yield_is_logged_and_the_chain_still_resolves() {
    run(&Scenario {
        name: "error after draw",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) Duel.Draw(tp, 1, REASON_EFFECT) error('boom') end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0],
        responses: &flow(5),
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x5a],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn drawing_from_an_empty_deck_loses() {
    run(&Scenario {
        name: "deck out",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) Debug.Message('drew', Duel.Draw(tp, 10, REASON_EFFECT)) end)
  c:RegisterEffect(e1)
end",
        cards: &[
            MZONE0,
            Card {
                team: 0,
                code: 1,
                location: 0x02,
                sequence: 0,
                position: 0x1,
            },
        ],
        responses: &flow(5),
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x5a, 0x05, 0x21],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn an_error_in_initial_effect_is_logged_with_its_traceback() {
    run(&Scenario {
        name: "initial_effect error",
        script: "function s.initial_effect(c)
  error('broken')
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(0),
        draws: (0, 0),
    });
}

const OPP_MZONE: Card = Card {
    team: 1,
    code: 0,
    location: 0x04,
    sequence: 0,
    position: 0x1,
};

#[test]
fn turn_two_activations_use_the_other_player() {
    // 7 ends the turn; the second player then gets the idle prompt and activates
    run(&Scenario {
        name: "turn two",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetCost(function(e, tp, eg, ep, ev, re, r, rp, chk) Debug.Message('cost', tp, ep, rp, chk) return true end)
  e1:SetOperation(function(e, tp) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)
end",
        cards: &[OPP_MZONE],
        responses: &[resp(7), resp(-1), resp(5), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x5a],
        activations: None, draws: (0, 0),
    });
}

const DRAW_TRIGGER_SCRIPT: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) Debug.Message('ignition op', tp) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_TRIGGER_F) e2:SetCode(EVENT_DRAW) e2:SetRange(LOCATION_MZONE)
  e2:SetCondition(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('trigger condition', tp, eg ~= nil, ep, ev, r, rp) return true end)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('trigger operation', tp, ep, ev, r, rp) end)
  c:RegisterEffect(e2)
end";

#[test]
fn a_forced_trigger_on_draw_chains_after_the_drawing_effect() {
    run(&Scenario {
        name: "forced draw trigger",
        script: DRAW_TRIGGER_SCRIPT,
        cards: &[
            MZONE0,
            Card {
                team: 0,
                code: 1,
                location: 0x01,
                sequence: 0,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x01,
                sequence: 1,
                position: 0x8,
            },
        ],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x5a],
        activations: Some(1),
        draws: (0, 0),
    });
}

const MULTI_TRIGGER_SCRIPT: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_TRIGGER_F) e2:SetCode(EVENT_DRAW) e2:SetRange(LOCATION_MZONE)
  e2:SetCondition(function(e, tp) Debug.Message('condition', tp, e:GetHandler():GetSequence()) return true end)
  e2:SetOperation(function(e, tp) Debug.Message('operation', tp, e:GetHandler():GetSequence()) end)
  c:RegisterEffect(e2)
end";

#[test]
fn several_forced_triggers_are_ordered_per_player() {
    run(&Scenario {
        name: "several forced triggers",
        script: MULTI_TRIGGER_SCRIPT,
        cards: &[
            MZONE0,
            MZONE1,
            OPP_MZONE,
            Card {
                team: 0,
                code: 1,
                location: 0x01,
                sequence: 0,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x01,
                sequence: 1,
                position: 0x8,
            },
        ],
        responses: &[
            resp(5),
            resp(-1),
            resp(-1),
            resp(0),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x5a],
        activations: Some(2),
        draws: (0, 0),
    });
}

#[test]
fn the_second_forced_trigger_can_be_chained_first() {
    run(&Scenario {
        name: "second trigger first",
        script: MULTI_TRIGGER_SCRIPT,
        cards: &[
            MZONE0,
            MZONE1,
            OPP_MZONE,
            Card {
                team: 0,
                code: 1,
                location: 0x01,
                sequence: 0,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x01,
                sequence: 1,
                position: 0x8,
            },
        ],
        responses: &[
            resp(5),
            resp(-1),
            resp(-1),
            resp(1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x5a],
        activations: Some(2),
        draws: (0, 0),
    });
}

const OPTIONAL_TRIGGER_SCRIPT: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_TRIGGER_O) e2:SetCode(EVENT_DRAW) e2:SetRange(LOCATION_MZONE)
  e2:SetCondition(function(e, tp) Debug.Message('condition', tp, e:GetHandler():GetSequence()) return true end)
  e2:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk) Debug.Message('target', tp, chk) return true end)
  e2:SetOperation(function(e, tp) Debug.Message('operation', tp, e:GetHandler():GetSequence()) end)
  c:RegisterEffect(e2)
end";

fn optional_trigger(name: &'static str, cards: &'static [Card], responses: &[Vec<u8>]) {
    run(&Scenario {
        name,
        script: OPTIONAL_TRIGGER_SCRIPT,
        cards,
        responses,
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x5a],
        activations: None,
        draws: (0, 0),
    });
}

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

#[test]
fn an_optional_trigger_asks_yes_or_no() {
    optional_trigger(
        "optional trigger yes",
        &[MZONE0, DECK0, DECK1],
        &[
            resp(5),
            resp(-1),
            resp(-1),
            resp(1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
    );
}

#[test]
fn declining_an_optional_trigger_skips_it() {
    optional_trigger(
        "optional trigger no",
        &[MZONE0, DECK0, DECK1],
        &[resp(5), resp(-1), resp(-1), resp(0)],
    );
}

#[test]
fn two_optional_triggers_offer_a_chain_selection() {
    optional_trigger(
        "two optional triggers",
        &[MZONE0, MZONE1, DECK0, DECK1],
        &[
            resp(5),
            resp(-1),
            resp(-1),
            resp(0),
            resp(0),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
    );
}

#[test]
fn optional_triggers_of_both_players_are_asked_in_turn_order() {
    optional_trigger(
        "optional triggers both players",
        &[MZONE0, OPP_MZONE, DECK0, DECK1],
        &[
            resp(5),
            resp(-1),
            resp(-1),
            resp(1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
    );
}

fn trigger_after_cost_draw(name: &'static str, trigger_type: &'static str, responses: &[Vec<u8>]) {
    let script: &'static str = Box::leak(
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetCost(function(e, tp, eg, ep, ev, re, r, rp, chk) if chk == 0 then return true end Duel.Draw(tp, 1, REASON_COST) end)
  e1:SetOperation(function(e, tp) Debug.Message('operation') end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD + {trigger_type}) e2:SetCode(EVENT_DRAW) e2:SetRange(LOCATION_MZONE)
  e2:SetOperation(function(e, tp) Debug.Message('trigger operation', tp) end)
  c:RegisterEffect(e2)
end"
        )
        .into_boxed_str(),
    );
    run(&Scenario {
        name,
        script,
        cards: &[MZONE0, DECK0, DECK1],
        responses,
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x5a],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn an_optional_trigger_raised_by_a_cost_misses_its_timing() {
    trigger_after_cost_draw(
        "optional trigger missed",
        "EFFECT_TYPE_TRIGGER_O",
        &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
    );
}

#[test]
fn a_forced_trigger_raised_by_a_cost_still_fires() {
    trigger_after_cost_draw(
        "forced trigger after cost",
        "EFFECT_TYPE_TRIGGER_F",
        &[
            resp(5),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
    );
}

#[test]
fn a_forced_trigger_fires_on_the_starting_hand_draw() {
    run(&Scenario {
        name: "starting draw trigger",
        script: DRAW_TRIGGER_SCRIPT,
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x5a],
        activations: None,
        draws: (1, 0),
    });
}

#[test]
fn a_forced_trigger_fires_on_the_draw_phase_draw() {
    run(&Scenario {
        name: "draw phase trigger",
        script: DRAW_TRIGGER_SCRIPT,
        cards: &[OPP_MZONE],
        responses: &[resp(7), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x5a, 0x46],
        activations: None,
        draws: (0, 1),
    });
}

fn custom_trigger(
    name: &'static str,
    ignition_op: &str,
    trigger: &str,
    cards: &'static [Card],
    responses: &[Vec<u8>],
) {
    let script: &'static str = Box::leak(
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) {ignition_op} end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  {trigger}
  c:RegisterEffect(e2)
end"
        )
        .into_boxed_str(),
    );
    run(&Scenario {
        name,
        script,
        cards,
        responses,
        expect: &[0x0b, 0x46],
        activations: None,
        draws: (0, 0),
    });
}

const FORCED_DRAW: &str = "e2:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_TRIGGER_F) e2:SetCode(EVENT_DRAW) e2:SetRange(LOCATION_MZONE)";

#[test]
fn two_draws_in_one_operation_queue_two_trigger_events() {
    custom_trigger(
        "two draws",
        "Duel.Draw(tp, 1, REASON_EFFECT) Duel.Draw(tp, 1, REASON_EFFECT)",
        &format!("{FORCED_DRAW} e2:SetOperation(function(e, tp, eg, ep, ev) Debug.Message('trigger', tp, ev) end)"),
        &[MZONE0],
        &[resp(5), resp(-1), resp(-1), resp(0), resp(-1), resp(-1), resp(-1), resp(-1)],
    );
}

#[test]
fn a_trigger_condition_that_fails_is_never_queued() {
    custom_trigger(
        "condition false",
        "Duel.Draw(tp, 1, REASON_EFFECT)",
        &format!("{FORCED_DRAW} e2:SetCondition(function() Debug.Message('condition') return false end) e2:SetOperation(function() Debug.Message('never') end)"),
        &[MZONE0],
        &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
    );
}

#[test]
fn a_trigger_cost_that_fails_at_check_is_dropped_before_selection() {
    custom_trigger(
        "cost false",
        "Duel.Draw(tp, 1, REASON_EFFECT)",
        &format!("{FORCED_DRAW} e2:SetCost(function(e, tp, eg, ep, ev, re, r, rp, chk) Debug.Message('cost', chk) return false end) e2:SetOperation(function() Debug.Message('never') end)"),
        &[MZONE0],
        &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
    );
}

#[test]
fn a_trigger_whose_operation_draws_retriggers_until_the_deck_is_empty() {
    custom_trigger(
        "retrigger",
        "Duel.Draw(tp, 1, REASON_EFFECT)",
        &format!("{FORCED_DRAW} e2:SetOperation(function(e, tp) Debug.Message('trigger', Duel.Draw(tp, 1, REASON_EFFECT)) end)"),
        &[MZONE0],
        &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
    );
}

#[test]
fn the_opponent_can_accept_their_optional_trigger() {
    optional_trigger(
        "opponent accepts",
        &[MZONE0, OPP_MZONE, DECK0, DECK1],
        &[
            resp(5),
            resp(-1),
            resp(-1),
            resp(1),
            resp(0),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
    );
}

const NORMAL_SPELL_DRAW: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetCondition(function(e, tp) Debug.Message('condition', tp) return true end)
  e1:SetCost(function(e, tp, eg, ep, ev, re, r, rp, chk) Debug.Message('cost', tp, chk) return true end)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk) Debug.Message('target', tp, chk) return true end)
  e1:SetOperation(function(e, tp) Debug.Message('operation', tp) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)
end";

const SPELL_HAND: Card = Card {
    team: 0,
    code: 0,
    location: 0x02,
    sequence: 0,
    position: 0x8,
};

#[test]
fn normal_spell_activated_from_the_hand() {
    run(&Scenario {
        name: "normal spell",
        script: NORMAL_SPELL_DRAW,
        cards: &[SPELL_HAND],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x32, 0x46, 0x47, 0x49, 0x4a, 0x5a],
        activations: Some(1),
        draws: (0, 0),
    });
}

const SPELL_SET: Card = Card {
    team: 0,
    code: 0,
    location: 0x08,
    sequence: 0,
    position: 0x8,
};

#[test]
fn set_normal_spell_is_flipped_by_activating_it() {
    run(&Scenario {
        name: "set spell",
        script: NORMAL_SPELL_DRAW,
        cards: &[SPELL_SET],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x46, 0x47, 0x49, 0x4a, 0x5a, 0x35],
        activations: Some(1),
        draws: (0, 0),
    });
}

const FALSE_CONDITION_SPELL: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetCondition(function(e, tp) Debug.Message('condition', tp) return false end)
  e1:SetOperation(function(e, tp) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)
end";

#[test]
fn spell_with_a_false_condition_is_not_offered() {
    run(&Scenario {
        name: "spell condition false",
        script: FALSE_CONDITION_SPELL,
        cards: &[SPELL_HAND],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(0),
        draws: (0, 0),
    });
}

#[test]
fn spell_is_not_offered_when_the_spell_zones_are_full() {
    let mut cards = vec![SPELL_HAND];
    for sequence in 0..5 {
        cards.push(Card {
            team: 0,
            code: 1,
            location: 0x08,
            sequence,
            position: 0x8,
        });
    }
    let cards: &'static [Card] = Box::leak(cards.into_boxed_slice());
    run(&Scenario {
        name: "spell zones full",
        script: NORMAL_SPELL_DRAW,
        cards,
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(0),
        draws: (0, 0),
    });
}

#[test]
fn face_up_spell_on_the_field_is_not_offered() {
    run(&Scenario {
        name: "face-up spell",
        script: NORMAL_SPELL_DRAW,
        cards: &[Card {
            team: 0,
            code: 0,
            location: 0x08,
            sequence: 0,
            position: 0x1,
        }],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(0),
        draws: (0, 0),
    });
}

#[test]
fn spell_cost_false_at_check_is_not_offered() {
    run(&Scenario {
        name: "spell cost false",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetCost(function(e, tp, eg, ep, ev, re, r, rp, chk) Debug.Message('cost', chk) if chk == 0 then return false end end)
  e1:SetOperation(function(e, tp) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(0), draws: (0, 0),
    });
}

#[test]
fn spell_whose_operation_errors_still_goes_to_the_graveyard() {
    run(&Scenario {
        name: "spell operation error",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp) local x = nil; x.y = 1 end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[
            resp(5),
            vec![0, 0x08, 2],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x32, 0x46, 0x47, 0x49, 0x4a],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn operation_info_hint_and_chain_count_are_visible_to_scripts() {
    run(&Scenario {
        name: "operation info",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetCategory(CATEGORY_DRAW)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return true end
    Duel.Hint(HINT_SELECTMSG, tp, 501)
    Duel.Hint(HINT_OPSELECTED, tp, 502)
    Duel.Hint(HINT_MESSAGE, 5, 503)
    Duel.SetOperationInfo(0, CATEGORY_DRAW, nil, 0, tp, 1)
    Duel.SetOperationInfo(0, CATEGORY_TOHAND, e:GetHandler(), 1, tp, LOCATION_GRAVE)
    local g = Duel.GetFieldGroup(tp, LOCATION_DECK, 0)
    Duel.SetOperationInfo(1, CATEGORY_DESTROY, g, 2, 1 - tp, 7)
    Debug.Message('chains', Duel.GetCurrentChain(), Duel.GetCurrentChain(true))
  end)
  e1:SetOperation(function(e, tp)
    local ok, g, n, p, v = Duel.GetOperationInfo(0, CATEGORY_DRAW)
    Debug.Message('draw info', ok, g, n, p, v)
    local ok2, g2, n2, p2, v2 = Duel.GetOperationInfo(0, CATEGORY_TOHAND)
    Debug.Message('tohand info', ok2, g2 == e:GetHandler(), n2, p2, v2)
    local ok3, g3, n3 = Duel.GetOperationInfo(0, CATEGORY_DESTROY)
    Debug.Message('destroy info', ok3, g3 and g3:GetCount(), n3)
    Debug.Message('none', Duel.GetOperationInfo(5, CATEGORY_DRAW))
    Duel.ClearOperationInfo(0)
    Debug.Message('cleared', Duel.GetOperationInfo(0, CATEGORY_DRAW))
    Duel.Draw(tp, 1, REASON_EFFECT)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x32, 0x46, 0x47, 0x49, 0x4a, 0x02],
        activations: Some(1),
        draws: (0, 0),
    });
}

const TARGET_SPELL: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return Duel.IsExistingTarget(nil, tp, 0, LOCATION_MZONE, 1, nil) end
    Duel.Hint(HINT_SELECTMSG, tp, 551)
    local g = Duel.SelectTarget(tp, nil, tp, 0, LOCATION_MZONE, 1, 1, nil)
    Debug.Message('selected', g:GetCount())
    Duel.SetOperationInfo(0, CATEGORY_DRAW, g, 1, tp, 0)
  end)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFirstTarget()
    Debug.Message('target', tc ~= nil, tc and tc:IsRelateToEffect(e))
    Duel.Draw(tp, 1, REASON_EFFECT)
  end)
  c:RegisterEffect(e1)
end";

#[test]
fn spell_selects_a_target_on_the_field() {
    run(&Scenario {
        name: "target spell",
        script: TARGET_SPELL,
        cards: &[SPELL_HAND, OPP_MZONE],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            vec![2, 0, 0, 0, 1, 0, 0, 0, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x32, 0x46, 0x47, 0x49, 0x4a],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn spell_selects_matching_cards_with_a_filter_and_extra_arguments() {
    run(&Scenario {
        name: "select matching",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    Duel.Hint(HINT_SELECTMSG, tp, 501)
    local g = Duel.SelectMatchingCard(tp, function(c, a, b) Debug.Message('filter', c:GetCode() > 0, a, b) return true end, tp, LOCATION_MZONE, LOCATION_MZONE, 1, 2, nil, 'x', 7)
    Debug.Message('picked', g:GetCount())
    local g2 = Duel.SelectMatchingCard(tp, nil, tp, LOCATION_MZONE, LOCATION_MZONE, 0, 1, true, g:GetFirst())
    Debug.Message('second', g2 == nil, g2 and g2:GetCount())
    local g3 = Duel.SelectMatchingCard(tp, nil, tp, LOCATION_GRAVE, 0, 0, 1, nil)
    Debug.Message('third', g3:GetCount())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE1, OPP_MZONE],
        // first pick: the first listed card; second pick: cancelled
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32, 0x0f],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn chain_info_reports_the_link_and_the_triggering_card() {
    run(&Scenario {
        name: "chain info",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local function show(label, ...) Debug.Message(label, ...) end
    show('basic', Duel.GetChainInfo(0, CHAININFO_TRIGGERING_PLAYER, CHAININFO_TRIGGERING_CONTROLER, CHAININFO_TRIGGERING_LOCATION, CHAININFO_TRIGGERING_SEQUENCE, CHAININFO_TRIGGERING_POSITION))
    show('symbolic', Duel.GetChainInfo(1, CHAININFO_TRIGGERING_LOCATION_SYMBOLIC, CHAININFO_TRIGGERING_SEQUENCE_SYMBOLIC))
    show('card', Duel.GetChainInfo(0, {CHAININFO_TRIGGERING_CODE, CHAININFO_TRIGGERING_CODE2, CHAININFO_TRIGGERING_TYPE, CHAININFO_TRIGGERING_LEVEL, CHAININFO_TRIGGERING_RANK, CHAININFO_TRIGGERING_ATTRIBUTE, CHAININFO_TRIGGERING_RACE, CHAININFO_TRIGGERING_ATTACK, CHAININFO_TRIGGERING_DEFENSE, CHAININFO_TRIGGERING_STATUS}))
    show('misc', Duel.GetChainInfo(0, CHAININFO_TARGET_CARDS, CHAININFO_TARGET_PLAYER, CHAININFO_TARGET_PARAM, CHAININFO_DISABLE_REASON, CHAININFO_DISABLE_PLAYER, CHAININFO_TYPE, CHAININFO_EXTTYPE))
    local re = Duel.GetChainInfo(0, CHAININFO_TRIGGERING_EFFECT)
    show('effect', re == e)
    show('chain id', Duel.GetChainInfo(0, CHAININFO_CHAIN_ID) > 0)
    show('none', Duel.GetChainInfo(5, CHAININFO_CHAIN_ID))
    Duel.Draw(tp, 1, REASON_EFFECT)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32, 0x49],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn chain_ids_follow_the_shared_field_id_counter() {
    run(&Scenario {
        name: "chain id ignition",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) Debug.Message('id', Duel.GetChainInfo(0, CHAININFO_CHAIN_ID), e:GetFieldID(), e:GetHandler():GetFieldID()) end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0],
        responses: &flow(5),
        expect: &[0x0b, 0x46],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn spell_sends_a_target_and_the_hand_to_the_graveyard() {
    run(&Scenario {
        name: "sendtograve",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return Duel.IsExistingTarget(nil, tp, 0, LOCATION_MZONE, 1, nil) end
    local g = Duel.SelectTarget(tp, nil, tp, 0, LOCATION_MZONE, 1, 1, nil)
    Duel.SetOperationInfo(0, CATEGORY_TOGRAVE, g, 1, 0, 0)
  end)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFirstTarget()
    if tc and tc:IsRelateToEffect(e) then
      Debug.Message('sent', Duel.SendtoGrave(tc, REASON_EFFECT))
    end
    local hand = Duel.GetFieldGroup(tp, LOCATION_HAND, 0)
    Debug.Message('hand', hand:GetCount())
    Debug.Message('discarded', Duel.SendtoGrave(hand, REASON_EFFECT + REASON_DISCARD))
    Debug.Message('again', Duel.SendtoGrave(tc, REASON_EFFECT))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            OPP_MZONE,
            Card {
                team: 0,
                code: 1,
                location: 0x02,
                sequence: 1,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x02,
                sequence: 2,
                position: 0x8,
            },
        ],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            vec![2, 0, 0, 0, 1, 0, 0, 0, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x32, 0x0f, 0x53],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn spell_destroys_a_target_and_repeats_on_it() {
    run(&Scenario {
        name: "destroy",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return Duel.IsExistingTarget(nil, tp, 0, LOCATION_MZONE, 1, nil) end
    local g = Duel.SelectTarget(tp, nil, tp, 0, LOCATION_MZONE, 1, 1, nil)
    Duel.SetOperationInfo(0, CATEGORY_DESTROY, g, 1, 0, 0)
  end)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFirstTarget()
    if tc and tc:IsRelateToEffect(e) then
      Debug.Message('destroyed', Duel.Destroy(tc, REASON_EFFECT))
      Debug.Message('reason', tc:GetReason() & (REASON_EFFECT | REASON_DESTROY))
    end
    Debug.Message('again', Duel.Destroy(tc, REASON_EFFECT))
    Debug.Message('own', Duel.Destroy(Duel.GetFieldGroup(tp, LOCATION_HAND, 0), REASON_EFFECT))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            OPP_MZONE,
            Card {
                team: 0,
                code: 1,
                location: 0x02,
                sequence: 1,
                position: 0x8,
            },
        ],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            vec![2, 0, 0, 0, 1, 0, 0, 0, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x32, 0x0f, 0x53],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn break_effect_separates_two_draws() {
    run(&Scenario {
        name: "breakeffect",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    Debug.Message('first', Duel.Draw(tp, 1, REASON_EFFECT))
    Debug.Message('break', Duel.BreakEffect())
    Debug.Message('second', Duel.Draw(tp, 1, REASON_EFFECT))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card {
                team: 0,
                code: 1,
                location: 0x01,
                sequence: 0,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x01,
                sequence: 1,
                position: 0x8,
            },
        ],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x32, 0x5a],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn yes_no_prompts_return_booleans() {
    run(&Scenario {
        name: "yesno",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    Debug.Message('yn', Duel.SelectYesNo(tp, 1190))
    Debug.Message('eyn', Duel.SelectEffectYesNo(tp, e:GetHandler(), 7))
    Debug.Message('opp', Duel.SelectYesNo(1 - tp, 5))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(1),
            resp(0),
            resp(1),
        ],
        expect: &[0x0b, 0x0c, 0x0d, 0x49],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn confirm_cards_reveals_a_card_and_a_group() {
    run(&Scenario {
        name: "confirm",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_DECK, 0)
    Duel.ConfirmCards(1 - tp, g:GetFirst())
    Duel.ConfirmCards(tp, g)
    Duel.ConfirmCards(tp, Group.CreateGroup())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card {
                team: 0,
                code: 1,
                location: 0x01,
                sequence: 0,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x01,
                sequence: 1,
                position: 0x8,
            },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x1f],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn flag_effects_count_carry_labels_and_reset_with_the_event() {
    run(&Scenario {
        name: "flag reset event",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    tc:RegisterFlagEffect(1, RESET_EVENT + RESET_TOGRAVE, 0, 1, 11)
    tc:RegisterFlagEffect(2, RESET_EVENT + RESET_TOHAND, 0, 1, 22)
    tc:RegisterFlagEffect(3, 0, 0, 1, 33)
    tc:RegisterFlagEffect(4, RESET_EVENT + 0x1fe0000, 0, 1)
    tc:RegisterFlagEffect(3, 0, 0, 1, 34)
    Debug.Message('before', tc:GetFlagEffect(1), tc:GetFlagEffect(2), tc:GetFlagEffect(3), tc:GetFlagEffect(4))
    Debug.Message('labels', tc:GetFlagEffectLabel(3))
    Debug.Message('absent', tc:GetFlagEffectLabel(9))
    Debug.Message('set', tc:SetFlagEffectLabel(3, 77), tc:SetFlagEffectLabel(9, 1))
    Debug.Message('labels', tc:GetFlagEffectLabel(3))
    Debug.Message('sent', Duel.SendtoGrave(tc, REASON_EFFECT))
    Debug.Message('after', tc:GetFlagEffect(1), tc:GetFlagEffect(2), tc:GetFlagEffect(3), tc:GetFlagEffect(4))
    tc:ResetFlagEffect(3)
    Debug.Message('reset', tc:GetFlagEffect(3))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, Card { team: 0, code: 0, location: 0x02, sequence: 1, position: 0x8 }],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32, 0x49],
        activations: None, draws: (0, 0),
    });
}

const PHASE_RESET_SCRIPT: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    tc:RegisterFlagEffect(1, RESET_PHASE + PHASE_END, 0, 1)
    tc:RegisterFlagEffect(2, RESET_PHASE + PHASE_END + RESET_SELF_TURN, 0, 2)
    tc:RegisterFlagEffect(3, RESET_PHASE + PHASE_END + RESET_OPPO_TURN, 0, 1)
    tc:RegisterFlagEffect(4, RESET_PHASE + PHASE_END, 0, 2)
  end)
  c:RegisterEffect(e1)
  for code = 1, 4 do
    local e = Effect.CreateEffect(c)
    e:SetType(EFFECT_TYPE_IGNITION)
    e:SetRange(LOCATION_HAND)
    e:SetCondition(function(e) return e:GetHandler():GetFlagEffect(code) == 0 end)
    e:SetOperation(function(e, tp) Debug.Message('ignition', code) end)
    c:RegisterEffect(e)
  end
end";

#[test]
fn phase_resets_count_down_by_turn_owner() {
    run(&Scenario {
        name: "flag reset phase",
        script: PHASE_RESET_SCRIPT,
        cards: &[
            SPELL_HAND,
            Card {
                team: 0,
                code: 0,
                location: 0x02,
                sequence: 1,
                position: 0x8,
            },
        ],
        responses: &[
            resp((4 << 16) | 5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(7),
            resp(-1),
            resp(7),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn spell_moves_a_card_between_hand_deck_banished_and_graveyard() {
    run(&Scenario {
        name: "sendto hand deck remove",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return Duel.IsExistingTarget(nil, tp, 0, LOCATION_MZONE, 1, nil) end
    Duel.SelectTarget(tp, nil, tp, 0, LOCATION_MZONE, 1, 1, nil)
  end)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFirstTarget()
    local function where(label) Debug.Message(label, tc:GetLocation(), tc:GetControler(), tc:GetSequence(), tc:GetPosition(), tc:GetFlagEffect(1), tc:GetFlagEffect(2)) end
    tc:RegisterFlagEffect(1, RESET_EVENT + RESET_TOHAND, 0, 1)
    tc:RegisterFlagEffect(2, RESET_EVENT + RESET_REMOVE, 0, 1)
    where('start')
    Debug.Message('hand', Duel.SendtoHand(tc, nil, REASON_EFFECT))
    where('in hand')
    Debug.Message('hand again', Duel.SendtoHand(tc, nil, REASON_EFFECT))
    Debug.Message('banish', Duel.Remove(tc, POS_FACEUP, REASON_EFFECT))
    where('banished')
    Debug.Message('deck', Duel.SendtoDeck(tc, nil, 0, REASON_EFFECT))
    where('deck top')
    Debug.Message('owner', Duel.SendtoHand(tc, 1 - tp, REASON_EFFECT))
    where('owner hand')
    Debug.Message('bottom', Duel.SendtoDeck(tc, nil, 1, REASON_EFFECT))
    where('deck bottom')
    Debug.Message('grave', Duel.SendtoGrave(tc, REASON_EFFECT))
    where('grave')
    Debug.Message('return', Duel.Remove(tc, POS_FACEDOWN, REASON_EFFECT))
    where('face-down banished')
    Debug.Message('back', Duel.SendtoGrave(tc, REASON_EFFECT + REASON_RETURN))
    where('grave again')
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, OPP_MZONE],
        responses: &[resp(5), vec![0, 0x08, 0], vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32, 0xa0],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn flag_effects_reset_when_a_monster_is_summoned() {
    run(&Scenario {
        name: "flag reset tofield",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0)
    local mc = g:Filter(Card.IsType, nil, TYPE_MONSTER):GetFirst()
    mc:RegisterFlagEffect(1, RESET_EVENT + RESET_TOFIELD, 0, 1)
    mc:RegisterFlagEffect(2, RESET_EVENT + RESET_LEAVE, 0, 1)
    mc:RegisterFlagEffect(3, RESET_EVENT + RESET_TOGRAVE, 0, 1)
  end)
  c:RegisterEffect(e1)
  for code = 1, 3 do
    local e = Effect.CreateEffect(c)
    e:SetType(EFFECT_TYPE_IGNITION)
    e:SetRange(LOCATION_HAND)
    e:SetCondition(function(e, tp)
      return Duel.IsExistingMatchingCard(function(c) return c:GetFlagEffect(code) > 0 end, tp, LOCATION_HAND + LOCATION_MZONE, 0, 1, nil)
    end)
    e:SetOperation(function(e, tp) end)
    c:RegisterEffect(e)
  end
end",
        cards: &[SPELL_HAND, Card { team: 0, code: 0, location: 0x02, sequence: 1, position: 0x8 }, Card { team: 0, code: 1, location: 0x02, sequence: 2, position: 0x8 }],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(0), vec![0, 0x04, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn drawing_a_card_owned_by_the_opponent_and_same_location_moves() {
    run(&Scenario {
        name: "foreign draw and same-location moves",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return Duel.IsExistingTarget(nil, tp, 0, LOCATION_MZONE, 1, nil) end
    Duel.SelectTarget(tp, nil, tp, 0, LOCATION_MZONE, 1, 1, nil)
  end)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFirstTarget()
    local function where(label) Debug.Message(label, tc:GetLocation(), tc:GetControler(), tc:GetSequence(), tc:GetPosition(), tc:GetFlagEffect(1)) end
    tc:RegisterFlagEffect(1, RESET_EVENT + RESET_TOHAND, 0, 1)
    Debug.Message('deck', Duel.SendtoDeck(tc, tp, 0, REASON_EFFECT))
    where('deck top')
    Debug.Message('deck again', Duel.SendtoDeck(tc, tp, 0, REASON_EFFECT))
    Debug.Message('deck bottom', Duel.SendtoDeck(tc, tp, 1, REASON_EFFECT))
    where('deck bottom')
    Debug.Message('deck top again', Duel.SendtoDeck(tc, tp, 0, REASON_EFFECT))
    where('deck top 2')
    Debug.Message('draw', Duel.Draw(tp, 1, REASON_EFFECT))
    where('drawn')
    Debug.Message('grave', Duel.SendtoGrave(tc, REASON_EFFECT))
    Debug.Message('grave again', Duel.SendtoGrave(tc, REASON_EFFECT))
    where('grave')
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, OPP_MZONE],
        responses: &[resp(5), vec![0, 0x08, 0], vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32, 0xa0],
        activations: None, draws: (0, 0),
    });
}

const GLOBAL_EFFECTS_SCRIPT: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp) Debug.Message('resolve', tp, Duel.GetCurrentChain()) end)
  c:RegisterEffect(e1)
  local function global(code, who, name, limit, reset)
    local g = Effect.GlobalEffect()
    g:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_CONTINUOUS)
    g:SetCode(code)
    if limit then g:SetCountLimit(limit) end
    g:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
      Debug.Message(name, e:GetOwnerPlayer(), e:GetHandlerPlayer(), tp, ep, ev, r, rp, eg and eg:GetCount() or -1, re and 1 or 0, Duel.GetCurrentChain())
      if s.kept then Debug.Message('kept', pcall(Effect.GetOwnerPlayer, s.kept)) end
      if reset then e:Reset() end
    end)
    Duel.RegisterEffect(g, who)
    if reset then s.kept = g end
    return g
  end
  if s.done then return end -- only the first copy registers the globals
  s.done = true
  global(EVENT_STARTUP, 0, 'startup')
  global(EVENT_CHAIN_SOLVING, 0, 'solving p0')
  global(EVENT_CHAIN_SOLVING, 1, 'solving p1')
  global(EVENT_CHAINING, 1, 'chaining once', 1)
  global(EVENT_CHAIN_END, 0, 'chain end reset', nil, true)
  global(EVENT_CHAIN_SOLVED, 1, 'solved limited', 1)
  Debug.Message('types', Effect.GlobalEffect():GetOwner():IsCode(0), Duel.IsDuelType(0x100000), Duel.IsDuelType(0x1000000), Duel.IsDuelType(0x1100000), Duel.GetDuelType())
end";

#[test]
fn global_continuous_effects_run_on_chain_events() {
    run(&Scenario {
        name: "global continuous",
        script: GLOBAL_EFFECTS_SCRIPT,
        cards: &[SPELL_HAND],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x32, 0x46],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn global_effect_count_limits_recharge_on_the_next_turn() {
    run(&Scenario {
        name: "global count limits",
        script: GLOBAL_EFFECTS_SCRIPT,
        cards: &[
            SPELL_HAND,
            Card {
                team: 1,
                code: 0,
                location: 0x02,
                sequence: 0,
                position: 0x8,
            },
        ],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(7),
            resp(-1),
            resp(5),
            vec![1, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x32, 0x46],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn real_pot_of_greed_with_the_real_utility_script() {
    run_with(
        &Scenario {
            name: "real pot of greed",
            script: "",
            cards: &[SPELL_HAND],
            responses: &[
                resp(5),
                vec![0, 0x08, 0],
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b, 0x32, 0x5a],
            activations: Some(1),
            draws: (0, 0),
        },
        true,
        Some(55_144_522),
    );
}

#[test]
fn count_limits_with_codes_are_shared_and_recharged() {
    // an activation opens four chain windows (two before and two after the resolution)
    let activate = |first: i32| vec![resp(first), resp(-1), resp(-1), resp(-1), resp(-1)];
    let mut responses = activate(5); // e1 (code 7777)
    responses.extend(activate(0x0001_0005)); // 2 left (e1's code is spent for e2): the second is e3
    responses.extend(activate(5));
    responses.extend(activate(5));
    responses.extend([resp(7), resp(-1), resp(7), resp(-1)]); // the opponent passes; turn 3 recharges everything
    run(&Scenario {
        name: "count codes",
        script: "function s.initial_effect(c)
  local function eff(name, count, code, flag)
    local e = Effect.CreateEffect(c)
    e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
    if code then e:SetCountLimit(count, code, flag) else e:SetCountLimit(count) end
    e:SetOperation(function(e, tp) Debug.Message(name, tp, e:CheckCountLimit(tp)) end)
    c:RegisterEffect(e)
  end
  eff('e1 hard 7777', 1, 7777)
  eff('e2 hard 7777', 1, 7777)
  eff('e3 soft 2', 2)
  eff('e4 oath 8888', 1, 8888, EFFECT_COUNT_CODE_OATH)
end",
        cards: &[MZONE0],
        responses: &responses,
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x49, 0x4a],
        activations: Some(4),
        draws: (0, 0),
    });
}

#[test]
fn phase_and_lp_cost_checks_gate_an_activation() {
    run(&Scenario {
        name: "phase and lp cost",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp) return Duel.IsPhase(PHASE_MAIN1) and not Duel.IsPhase(PHASE_MAIN2) and Duel.CheckLPCost(tp, 8000) and not Duel.CheckLPCost(tp, 8001) and Duel.CheckLPCost(tp, 0) end)
  e:SetCost(function(e, tp, eg, ep, ev, re, r, rp, chk) if chk == 0 then return Duel.CheckLPCost(tp, 100) end Debug.Message('cost', Duel.CheckLPCost(1 - tp, 9000), Duel.CheckLPCost(3, 1)) end)
  e:SetOperation(function(e, tp) Debug.Message('op', Duel.IsPhase(PHASE_MAIN1)) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1), resp(7)],
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x49, 0x4a],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn able_to_checks_gate_an_activation() {
    run(&Scenario {
        name: "able to",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('able', c:IsAbleToHand(), c:IsAbleToGrave(), c:IsAbleToRemove(), c:IsAbleToRemove(tp, POS_FACEDOWN), c:IsAbleToHand(1 - tp, REASON_COST), c:IsAbleToGrave(REASON_COST, tp))
    return c:IsAbleToHand() and c:IsAbleToGrave() and c:IsAbleToRemove()
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn able_to_cost_checks_gate_an_activation() {
    run(&Scenario {
        name: "able to cost",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('cost', c:IsAbleToGraveAsCost(), c:IsAbleToRemoveAsCost(), c:IsAbleToRemoveAsCost(POS_FACEDOWN), c:IsAbleToRemoveAsCost(POS_FACEUP, tp), c:IsAbleToGraveAsCost(tp))
    return c:IsAbleToGraveAsCost() and c:IsAbleToRemoveAsCost()
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn able_to_deck_and_extra_gate_an_activation() {
    run(&Scenario {
        name: "able to deck",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('deck', c:IsAbleToDeck(), c:IsAbleToExtra(), c:IsAbleToDeck(tp, REASON_COST), c:IsAbleToExtra(1 - tp))
    return c:IsAbleToDeck()
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn discard_hand_selects_and_discards() {
    let second = Card {
        team: 0,
        code: 1,
        location: 0x02,
        sequence: 1,
        position: 0x8,
    };
    run(&Scenario {
        name: "discard hand",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local n = Duel.DiscardHand(tp, function(c, a) Debug.Message('filter', a) return true end, 1, 1, REASON_EFFECT+REASON_DISCARD, nil, 'x')
    Debug.Message('discarded', n, Duel.GetFieldGroupCount(tp, LOCATION_HAND, 0), Duel.GetFieldGroupCount(tp, LOCATION_GRAVE, 0))
    local m = Duel.DiscardHand(tp, Card.IsCode, 1, 1, REASON_EFFECT, nil, 99)
    Debug.Message('none', m)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, HAND_MONSTER, second],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1)],
        expect: &[0x0b, 0x32, 0x0f],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn sort_decktop_and_deckbottom_reorder_the_deck() {
    let d2 = Card {
        team: 0,
        code: 1,
        location: 0x01,
        sequence: 2,
        position: 0x8,
    };
    let d3 = Card {
        team: 0,
        code: 1,
        location: 0x01,
        sequence: 3,
        position: 0x8,
    };
    run(&Scenario {
        name: "sort deck",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    Duel.SortDecktop(tp, tp, 3)
    local g = Duel.GetFieldGroup(tp, LOCATION_DECK, 0)
    local tc = g:GetFirst()
    while tc do Debug.Message('s', tc:GetSequence(), tc:GetFieldID()) tc = g:GetNext() end
    Duel.SortDeckbottom(tp, tp, 2)
    Duel.SortDecktop(tp, tp, 0)
    Duel.SortDecktop(tp, 1 - tp, 2)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, DECK0, DECK1, d2, d3],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            vec![2, 0, 1],
            vec![1, 0],
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x19, 0x32],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn toss_coin_and_dice_roll_and_report() {
    run(&Scenario {
        name: "toss",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    Debug.Message('coin', Duel.TossCoin(tp, 3))
    Debug.Message('coin2', Duel.GetCoinResult())
    Debug.Message('dice', Duel.TossDice(tp, 2))
    Debug.Message('dice2', Duel.TossDice(1 - tp, 1, 2))
    Debug.Message('dice3', Duel.GetDiceResult())
    Debug.Message('big', Duel.TossCoin(tp, 9))
    Duel.TossCoin(tp, 2)
    Duel.SetCoinResult(1, 0)
    Debug.Message('sc', Duel.GetCoinResult())
    Debug.Message('sc2', pcall(Duel.SetCoinResult, 1))
    Duel.TossDice(tp, 2)
    Duel.SetDiceResult(6, 1)
    Debug.Message('sd', Duel.GetDiceResult())
    Debug.Message('sd2', pcall(Duel.SetDiceResult, 1, 2, 3))
    Debug.Message('bad', Duel.TossCoin(2, 1), Duel.TossCoin(tp, 0), Duel.TossDice(2, 1))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x82, 0x83],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn raise_event_and_check_event_reach_continuous_effects() {
    run(&Scenario {
        name: "raise event",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local c = e:GetHandler()
    local e2 = Effect.GlobalEffect()
    e2:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_CONTINUOUS)
    e2:SetCode(EVENT_CUSTOM + 7)
    e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
      Debug.Message('cont', eg:GetCount(), ep, ev, r, rp, re ~= nil)
      Debug.Message('chk', Duel.CheckEvent(EVENT_CUSTOM + 7), Duel.CheckEvent(EVENT_CUSTOM + 8))
      local a, b, c2, d, e3, f, g = Duel.CheckEvent(EVENT_CUSTOM + 7, true)
      Debug.Message('chk2', a, b ~= nil, c2, d, e3 ~= nil, f, g)
    end)
    Duel.RegisterEffect(e2, tp)
    Debug.Message('before', Duel.CheckEvent(EVENT_CUSTOM + 7))
    Duel.RaiseEvent(c, EVENT_CUSTOM + 7, e, REASON_EFFECT, tp, tp, 5)
    Duel.RaiseEvent(Duel.GetFieldGroup(tp, LOCATION_HAND, 0), EVENT_CUSTOM + 7, nil, 0, 1 - tp, 1 - tp, 6)
    Duel.RaiseSingleEvent(c, EVENT_CUSTOM + 8, e, REASON_EFFECT, tp, tp, 1)
    Debug.Message('after', Duel.CheckEvent(EVENT_CUSTOM + 7))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn overlay_getters_without_xyz_materials() {
    run(&Scenario {
        name: "overlay getters",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('o', c:GetOverlayCount(), c:GetOverlayGroup():GetCount(), c:GetOverlayTarget() == nil)
    Debug.Message('d', Duel.GetOverlayCount(tp, 1, 1), Duel.GetOverlayGroup(tp, 1, 1):GetCount(), Duel.GetOverlayCount(3, 1, 1))
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn move_sequence_moves_within_a_zone() {
    let m3 = Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: 3,
        position: 0x1,
    };
    run(&Scenario {
        name: "move sequence",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    local b = g:GetNext()
    Debug.Message('m', a:GetSequence(), b:GetSequence())
    Debug.Message('same', Duel.MoveSequence(a, a:GetSequence()))
    Debug.Message('occupied', Duel.MoveSequence(a, b:GetSequence()))
    Debug.Message('ok', Duel.MoveSequence(a, 1), a:GetSequence(), a:GetPreviousSequence())
    Debug.Message('ok2', Duel.MoveSequence(a, 4, LOCATION_MZONE), a:GetSequence())
    Debug.Message('bad', pcall(Duel.MoveSequence, a, 5))
    Debug.Message('bad2', pcall(Duel.MoveSequence, a, 0, LOCATION_SZONE))
    Debug.Message('bad3', pcall(Duel.MoveSequence, a, 1, LOCATION_FZONE))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE0, m3],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x32],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn move_to_field_places_cards_with_prompts() {
    run(&Scenario {
        name: "move to field",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local hm = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    Debug.Message('a', Duel.MoveToField(hm, tp, tp, LOCATION_MZONE, POS_FACEUP_ATTACK, true), hm:GetLocation(), hm:GetSequence(), hm:GetPosition())
    Debug.Message('sa', hm:IsStatus(STATUS_EFFECT_ENABLED))
    local dk = Duel.GetFieldGroup(tp, LOCATION_DECK, 0):GetFirst()
    Debug.Message('b', Duel.MoveToField(dk, tp, tp, LOCATION_MZONE, POS_FACEDOWN_DEFENSE, false, 0x08), dk:GetLocation(), dk:GetSequence(), dk:GetPosition())
    Debug.Message('sb', dk:IsStatus(STATUS_EFFECT_ENABLED))
    Debug.Message('c', Duel.MoveToField(dk, tp, tp, LOCATION_MZONE, POS_FACEUP_ATTACK, false))
    Debug.Message('d', pcall(Duel.MoveToField, dk, tp, 2, LOCATION_MZONE, POS_FACEUP_ATTACK, false))
    Debug.Message('e', Duel.MoveToField(hm, tp, tp, LOCATION_GRAVE, POS_FACEUP_ATTACK, false))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, HAND_MONSTER, DECK0],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 2], vec![0, 0x04, 3], resp(-1), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn swap_sequence_swaps_two_monsters() {
    let m3 = Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: 3,
        position: 0x1,
    };
    let opp = Card {
        team: 1,
        code: 1,
        location: 0x04,
        sequence: 0,
        position: 0x1,
    };
    run(&Scenario {
        name: "swap sequence",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    local b = g:GetNext()
    local o = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE):GetFirst()
    Debug.Message('before', a:GetSequence(), b:GetSequence())
    Duel.SwapSequence(a, b)
    Debug.Message('after', a:GetSequence(), b:GetSequence(), a:GetPreviousSequence(), b:GetPreviousSequence())
    Duel.SwapSequence(a, o)
    Duel.SwapSequence(a, a)
    Duel.SwapSequence(a, e:GetHandler())
    Debug.Message('end', a:GetSequence(), b:GetSequence(), o:GetSequence())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE1, m3, opp],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1)],
        expect: &[0x0b, 0x37],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn shuffle_set_card_shuffles_facedown_monsters() {
    let fd = |seq| Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: seq,
        position: 0x8,
    };
    let up = Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: 4,
        position: 0x1,
    };
    run(&Scenario {
        name: "shuffle set card",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetMatchingGroup(Card.IsFacedown, tp, LOCATION_MZONE, 0, nil)
    Debug.Message('n', g:GetCount())
    Duel.ShuffleSetCard(g)
    local c = g:GetFirst()
    while c do
      Debug.Message('seq', c:GetSequence(), c:GetPreviousSequence())
      c = g:GetNext()
    end
    local all = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    Duel.ShuffleSetCard(all)
    Debug.Message('after', Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetCount())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, fd(0), fd(1), fd(3), up],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1)],
        expect: &[0x0b, 0x24],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn swap_deck_and_grave_moves_extra_monsters_to_the_extra_deck() {
    let deck = |code, seq| Card {
        team: 0,
        code,
        location: 0x01,
        sequence: seq,
        position: 0x8,
    };
    let grave = |code, seq| Card {
        team: 0,
        code,
        location: 0x10,
        sequence: seq,
        position: 0x1,
    };
    run(&Scenario {
        name: "swap deck and grave",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    Debug.Message('before', Duel.GetFieldGroupCount(tp, LOCATION_DECK, 0), Duel.GetFieldGroupCount(tp, LOCATION_GRAVE, 0), Duel.GetFieldGroupCount(tp, LOCATION_EXTRA, 0))
    Duel.SwapDeckAndGrave(tp)
    Debug.Message('after', Duel.GetFieldGroupCount(tp, LOCATION_DECK, 0), Duel.GetFieldGroupCount(tp, LOCATION_GRAVE, 0), Duel.GetFieldGroupCount(tp, LOCATION_EXTRA, 0))
    Duel.SwapDeckAndGrave(2)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, deck(1, 0), deck(1, 1), grave(1, 0), grave(98978921, 1), grave(1, 2)],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1)],
        expect: &[0x0b, 0x23],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn equip_and_target_getters_without_relations() {
    run(&Scenario {
        name: "relation getters",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('eq', c:GetEquipTarget() == nil, c:GetEquipGroup():GetCount(), c:GetFirstCardTarget() == nil)
    Debug.Message('tg', c:GetCardTarget():GetCount(), c:GetCardTargetCount(), c:IsHasCardTarget(c), c:GetOwnerTarget():GetCount(), c:GetOwnerTargetCount())
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn reason_scale_text_and_destination_getters() {
    run(&Scenario {
        name: "misc getters",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND + LOCATION_MZONE, 0)
    local tc = g:GetFirst()
    while tc do
      Debug.Message('t', tc:GetCode(), tc:GetReasonPlayer(), tc:GetReasonEffect() == nil, tc:GetLeftScale(), tc:GetRightScale(), tc:GetTextAttack(), tc:GetTextDefense(), tc:GetDestination(), tc:GetEquipCount(), tc:GetPreviousEquipTarget() == nil)
      tc = g:GetNext()
    end
    local hm = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    Duel.SendtoGrave(hm, REASON_EFFECT)
    Debug.Message('after', hm:GetReasonPlayer(), hm:GetReasonEffect() == e, hm:GetDestination(), hm:GetReason())
    Duel.SendtoDeck(hm, nil, SEQ_DECKTOP, REASON_COST)
    Debug.Message('after2', hm:GetReasonPlayer(), hm:GetReasonEffect() == e, hm:GetDestination(), hm:GetReason())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, HAND_MONSTER, MZONE0],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn player_can_do_checks_without_restrictions() {
    run(&Scenario {
        name: "player can",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('a', Duel.IsPlayerCanRelease(tp), Duel.IsPlayerCanRemove(tp), Duel.IsPlayerCanSendtoHand(tp), Duel.IsPlayerCanSendtoGrave(tp), Duel.IsPlayerCanSendtoDeck(tp), Duel.CanPlayerSetSpellTrap(tp))
    Debug.Message('b', Duel.IsPlayerCanRelease(tp, c), Duel.IsPlayerCanRemove(1 - tp, c, REASON_COST), Duel.IsPlayerCanSendtoHand(tp, c), Duel.IsPlayerCanSendtoGrave(tp, c), Duel.IsPlayerCanSendtoDeck(tp, c), Duel.CanPlayerSetSpellTrap(tp, c))
    Debug.Message('c', Duel.IsPlayerCanRelease(2), Duel.IsPlayerCanSendtoHand(3, c), Duel.CanPlayerSetSpellTrap(2, c))
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn timing_environment_and_activation_position_getters() {
    run(&Scenario {
        name: "timing env",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    Debug.Message('c', e:IsActivated(), e:GetActivateLocation(), e:GetActivateSequence(), Duel.CheckTiming(TIMING_MAIN_END), Duel.CheckTiming(TIMING_DRAW_PHASE))
    Debug.Message('env', Duel.GetEnvironment())
    return true
  end)
  e:SetOperation(function(e, tp)
    Debug.Message('o', e:GetActivateLocation(), e:GetActivateSequence(), Duel.CheckTiming(TIMING_CHAIN_END))
  end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE1],
        responses: &[resp(5), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn group_class_and_bin_class_count() {
    run(&Scenario {
        name: "group class",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND + LOCATION_MZONE, 0)
    local t = g:GetClass(Card.GetCode)
    Debug.Message('cls', #t, t[1], t[2], t[3])
    local t2 = g:GetClass(function(c, m) return c:GetCode() % m end, 7)
    Debug.Message('cls2', #t2, t2[1], t2[2])
    Debug.Message('bin', g:GetBinClassCount(Card.GetAttribute), g:GetBinClassCount(Card.GetCode), g:GetBinClassCount(function(c, a) return a end, 0x30))
    Debug.Message('empty', #Group.CreateGroup():GetClass(Card.GetCode), Group.CreateGroup():GetBinClassCount(Card.GetCode))
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0, HAND_MONSTER, SPELL_HAND],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn group_sum_checks() {
    run(&Scenario {
        name: "group sums",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND + LOCATION_MZONE, 0)
    local f = function(c, m) local v = c:GetSequence() + 1 if c:IsLocation(LOCATION_HAND) then v = 4 end return v * (m or 1) end
    local f2 = function(c) if c:IsLocation(LOCATION_HAND) then return 2 + (5 << 16) end return 1 end
    Debug.Message('eq', g:CheckWithSumEqual(f, 3, 1, 2))
    Debug.Message('eq2', g:CheckWithSumEqual(f, 7, 1, 3))
    Debug.Message('eq3', g:CheckWithSumEqual(f, 8, 1, 3))
    Debug.Message('eq4', g:CheckWithSumEqual(f, 100, 1, 3))
    Debug.Message('eq5', g:CheckWithSumEqual(f, 0, 0, 0), g:CheckWithSumEqual(f, 0, 1, 1))
    Debug.Message('eq6', g:CheckWithSumEqual(f, 6, 3, 1), g:CheckWithSumEqual(f, 6, -2, 1))
    Debug.Message('eq7', g:CheckWithSumEqual(f, 6, 1, 3, 1), g:CheckWithSumEqual(f, 12, 1, 3, 2))
    Debug.Message('eq8', g:CheckWithSumEqual(f2, 5, 1, 2), g:CheckWithSumEqual(f2, 7, 2, 2), g:CheckWithSumEqual(f2, 3, 3, 3))
    Debug.Message('gt', g:CheckWithSumGreater(f, 5), g:CheckWithSumGreater(f, 8), g:CheckWithSumGreater(f, 20))
    Debug.Message('gt2', g:CheckWithSumGreater(f, 0), g:CheckWithSumGreater(f2, 6), g:CheckWithSumGreater(f, 2, 3))
    Debug.Message('zero', pcall(g.CheckWithSumEqual, g, function() return 0 end, 1, 1, 1))
    Debug.Message('zero2', pcall(g.CheckWithSumGreater, g, function() return 0 end, 1))
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0, MZONE1, HAND_MONSTER],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(2), draws: (0, 0),
    });
}

#[test]
fn select_position_prompts_and_shortcuts() {
    run(&Scenario {
        name: "select position",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local hm = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    Debug.Message('a', Duel.SelectPosition(tp, hm, POS_FACEUP_ATTACK))
    Debug.Message('b', Duel.SelectPosition(tp, hm, POS_FACEUP))
    Debug.Message('c', Duel.SelectPosition(tp, hm, POS_FACEDOWN_DEFENSE + POS_FACEUP_DEFENSE + POS_FACEUP_ATTACK))
    Debug.Message('d', Duel.SelectPosition(tp, hm, 0))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, HAND_MONSTER],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(4), resp(8), resp(-1)],
        expect: &[0x0b, 0x13],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn overlay_attaches_and_detaches_materials() {
    let m = |seq| Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: seq,
        position: 0x1,
    };
    let g = Card {
        team: 0,
        code: 1,
        location: 0x10,
        sequence: 0,
        position: 0x1,
    };
    run(&Scenario {
        name: "overlay",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local all = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local a = all:GetFirst()
    local b = all:GetNext()
    local c = all:GetNext()
    local mats = Group.FromCards(b, c)
    Duel.Overlay(a, mats)
    Debug.Message('o1', a:GetOverlayCount(), a:GetOverlayGroup():GetCount(), Duel.GetOverlayCount(tp, 1, 0), Duel.GetOverlayGroup(tp, 1, 0):GetCount(), Duel.GetOverlayCount(tp, 0, 1))
    Debug.Message('o2', b:GetOverlayTarget() == a, b:GetLocation(), b:GetControler(), b:GetSequence(), c:GetSequence())
    Debug.Message('o3', Duel.GetFieldGroupCount(tp, LOCATION_MZONE, 0), Duel.GetOverlayCount(tp, 1, 0, Group.FromCards(a)))
    Duel.SendtoGrave(b, REASON_EFFECT)
    Debug.Message('o4', a:GetOverlayCount(), c:GetSequence(), b:GetLocation(), b:GetPreviousLocation(), b:GetPreviousControler())
    local gy = Duel.GetFieldGroup(tp, LOCATION_GRAVE, 0)
    Duel.Overlay(a, gy:GetFirst())
    Debug.Message('o5', a:GetOverlayCount(), Duel.GetFieldGroupCount(tp, LOCATION_GRAVE, 0))
    Debug.Message('bad', pcall(Duel.Overlay, c, a))
    Debug.Message('bad2', pcall(Duel.Overlay, a, a))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, m(0), m(1), m(2), g],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn remove_overlay_cards_sends_selected_materials_to_grave() {
    let m = |seq| Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: seq,
        position: 0x1,
    };
    run(&Scenario {
        name: "remove_overlay",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local all = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local a = all:GetFirst()
    local b = all:GetNext()
    local c = all:GetNext()
    Duel.Overlay(a, Group.FromCards(b, c))
    Debug.Message('r1', a:CheckRemoveOverlayCard(tp, 2, REASON_COST), a:CheckRemoveOverlayCard(tp, 3, REASON_COST), Duel.CheckRemoveOverlayCard(tp, 1, 0, 2, REASON_COST), Duel.CheckRemoveOverlayCard(tp, 0, 1, 1, REASON_COST))
    Debug.Message('r2', a:RemoveOverlayCard(tp, 5, 6, REASON_COST))
    Debug.Message('r3', a:RemoveOverlayCard(tp, 1, 1, REASON_COST), a:GetOverlayCount(), Duel.GetFieldGroupCount(tp, LOCATION_GRAVE, 0))
    Debug.Message('r4', Duel.RemoveOverlayCard(tp, 1, 0, 1, 1, REASON_EFFECT), a:GetOverlayCount(), Duel.GetFieldGroupCount(tp, LOCATION_GRAVE, 0))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, m(0), m(1), m(2)],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn check_unique_on_field_counts_matching_cards() {
    let m = |seq| Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: seq,
        position: 0x1,
    };
    run(&Scenario {
        name: "unique check",
        script: "function s.initial_effect(c)
  c:SetUniqueOnField(1, 0, 425934, LOCATION_MZONE)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('u1', c:CheckUniqueOnField(tp), c:CheckUniqueOnField(tp, LOCATION_MZONE), c:CheckUniqueOnField(tp, LOCATION_SZONE), c:CheckUniqueOnField(1 - tp, LOCATION_MZONE))
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    Debug.Message('u2', c:CheckUniqueOnField(tp, LOCATION_MZONE, g:GetFirst()))
    local f = g:GetFirst()
    Debug.Message('u3', f:GetCode(), c:GetCode(), f:GetLocation(), f:IsFaceup())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, m(0), m(1)],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn card_set_hint_emits_card_hint() {
    run(&Scenario {
        name: "card hint",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local tc = g:GetFirst()
    tc:SetHint(CHINT_NUMBER, 3)
    tc:SetHint(CHINT_CARD, 55)
    tc:SetHint(6, 9)
    tc:SetHint(200, 9)
    Debug.Message('hint', tc:GetCode())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE0],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn is_summon_code_matches_card_names() {
    run(&Scenario {
        name: "summon code",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local code = tc:GetCode()
    Debug.Message('sc', tc:IsSummonCode(nil, 0, tp, code), tc:IsSummonCode(nil, 0, tp, 1, 2, code), tc:IsSummonCode(tc, SUMMON_TYPE_SPECIAL, tp, 1, 2), tc:IsSummonCode(nil, 0, PLAYER_NONE, nil, code), tc:IsSummonCode(nil, 0, nil, {1, code}))
    Debug.Message('sc2', pcall(tc.IsSummonCode, tc, nil, 0))
    Debug.Message('sc3', tc:GetUnionCount())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE0],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn check_equip_target_reads_the_equip_limit() {
    let m = |seq| Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: seq,
        position: 0x1,
    };
    run(&Scenario {
        name: "equip limit",
        script: "function s.initial_effect(c)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_SINGLE)
  e0:SetCode(EFFECT_EQUIP_LIMIT)
  e0:SetValue(function(e, tc) return tc:GetSequence() == 0 end)
  c:RegisterEffect(e0)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_SINGLE)
  e2:SetCode(EFFECT_UNION_LIMIT)
  e2:SetValue(1)
  c:RegisterEffect(e2)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local c = e:GetHandler()
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    local b = g:GetNext()
    Debug.Message('eq', c:CheckEquipTarget(a), c:CheckEquipTarget(b), c:CheckUnionTarget(a), c:CheckUnionTarget(b), a:CheckEquipTarget(b))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, m(0), m(1)],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn equip_links_a_hand_card_to_a_monster() {
    let hand = Card {
        team: 0,
        code: 1,
        location: 0x02,
        sequence: 1,
        position: 0x1,
    };
    run(&Scenario {
        name: "equip",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local ec = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    local e0 = Effect.CreateEffect(ec)
    e0:SetType(EFFECT_TYPE_SINGLE)
    e0:SetCode(EFFECT_EQUIP_LIMIT)
    e0:SetValue(1)
    ec:RegisterEffect(e0)
    Debug.Message('e0', ec:GetEquipTarget() == nil, tc:GetEquipCount(), ec:GetType(), ec:GetLocation())
    Debug.Message('e1', Duel.Equip(tp, ec, tc))
    Debug.Message('e2', ec:GetEquipTarget() == tc, tc:GetEquipCount(), tc:GetEquipGroup():GetCount(), ec:GetType() & TYPE_EQUIP, ec:GetPreviousEquipTarget() == nil, ec:GetLocation(), ec:GetPosition())
    Debug.Message('e3', Duel.Equip(tp, ec, tc), ec:CheckEquipTarget(tc), tc:GetUnionCount())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE0, hand],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x08, 1], resp(-1), resp(-1)],
        expect: &[0x0b, 0x5d],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn equip_type_effects_apply_to_the_equipped_monster() {
    let hand = Card {
        team: 0,
        code: 1,
        location: 0x02,
        sequence: 1,
        position: 0x1,
    };
    run(&Scenario {
        name: "equip type effects",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local ec = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    local e0 = Effect.CreateEffect(ec)
    e0:SetType(EFFECT_TYPE_SINGLE) e0:SetCode(EFFECT_EQUIP_LIMIT) e0:SetValue(1)
    ec:RegisterEffect(e0)
    local ea = Effect.CreateEffect(ec)
    ea:SetType(EFFECT_TYPE_EQUIP) ea:SetCode(EFFECT_UPDATE_ATTACK) ea:SetValue(700)
    ec:RegisterEffect(ea)
    local eb = Effect.CreateEffect(ec)
    eb:SetType(EFFECT_TYPE_EQUIP) eb:SetCode(EFFECT_INDESTRUCTABLE_EFFECT) eb:SetValue(1)
    ec:RegisterEffect(eb)
    local ec2 = Effect.CreateEffect(ec)
    ec2:SetType(EFFECT_TYPE_EQUIP) ec2:SetCode(EFFECT_CANNOT_ATTACK)
    ec:RegisterEffect(ec2)
    local ed = Effect.CreateEffect(ec)
    ed:SetType(EFFECT_TYPE_EQUIP) ed:SetCode(EFFECT_CHANGE_RACE) ed:SetValue(RACE_PYRO)
    ec:RegisterEffect(ed)
    Debug.Message('race', tc:GetRace())
    Debug.Message('before', tc:GetAttack(), tc:IsHasEffect(EFFECT_CANNOT_ATTACK) ~= nil)
    Debug.Message('equip', Duel.Equip(tp, ec, tc))
    Debug.Message('after', tc:GetAttack(), tc:IsHasEffect(EFFECT_CANNOT_ATTACK) ~= nil, tc:IsHasEffect(EFFECT_INDESTRUCTABLE_EFFECT) ~= nil)
    Debug.Message('race after', tc:GetRace())
    Debug.Message('destroy', Duel.Destroy(tc, REASON_EFFECT), tc:GetLocation())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE0, hand],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x08, 1], resp(-1), resp(-1)],
        expect: &[0x0b, 0x5d],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn equipped_card_sent_away_unequips() {
    let hand = Card {
        team: 0,
        code: 1,
        location: 0x02,
        sequence: 1,
        position: 0x1,
    };
    run(&Scenario {
        name: "equipped_card_sent_away_unequips",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local ec = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    local e0 = Effect.CreateEffect(ec)
    e0:SetType(EFFECT_TYPE_SINGLE)
    e0:SetCode(EFFECT_EQUIP_LIMIT)
    e0:SetValue(1)
    ec:RegisterEffect(e0)
    Debug.Message('eq', Duel.Equip(tp, ec, tc))
    Debug.Message('s', Duel.SendtoGrave(ec, REASON_EFFECT))
    Debug.Message('after', tc:GetEquipCount(), ec:GetEquipTarget() == nil, ec:GetPreviousEquipTarget() == tc, tc:GetLocation(), ec:GetLocation())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE0, hand],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x08, 1], resp(-1), resp(-1)],
        expect: &[0x0b, 0x5d],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn equipped_monster_destroyed_destroys_its_equips() {
    let hand = Card {
        team: 0,
        code: 1,
        location: 0x02,
        sequence: 1,
        position: 0x1,
    };
    run(&Scenario {
        name: "equipped_monster_destroyed_destroys_its_equips",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local ec = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    local e0 = Effect.CreateEffect(ec)
    e0:SetType(EFFECT_TYPE_SINGLE)
    e0:SetCode(EFFECT_EQUIP_LIMIT)
    e0:SetValue(1)
    ec:RegisterEffect(e0)
    Debug.Message('eq', Duel.Equip(tp, ec, tc))
    Debug.Message('d', Duel.Destroy(tc, REASON_EFFECT))
    Debug.Message('after', tc:GetEquipCount(), ec:GetEquipTarget() == nil, ec:GetPreviousEquipTarget() == tc, tc:GetLocation(), ec:GetLocation())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE0, hand],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x08, 1], resp(-1), resp(-1)],
        expect: &[0x0b, 0x5d],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn equipped_monster_set_face_down_destroys_its_equips() {
    let hand = Card {
        team: 0,
        code: 1,
        location: 0x02,
        sequence: 1,
        position: 0x1,
    };
    run(&Scenario {
        name: "equipped_monster_set_face_down_destroys_its_equips",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local ec = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    local e0 = Effect.CreateEffect(ec)
    e0:SetType(EFFECT_TYPE_SINGLE)
    e0:SetCode(EFFECT_EQUIP_LIMIT)
    e0:SetValue(1)
    ec:RegisterEffect(e0)
    Debug.Message('eq', Duel.Equip(tp, ec, tc))
    Debug.Message('p', Duel.ChangePosition(tc, POS_FACEDOWN_DEFENSE))
    Debug.Message('after', tc:GetEquipCount(), ec:GetEquipTarget() == nil, ec:GetPreviousEquipTarget() == tc, tc:GetLocation(), ec:GetLocation())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE0, hand],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x08, 1], resp(-1), resp(-1)],
        expect: &[0x0b, 0x5d],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn confirm_extratop_and_disable_selfdestroy_check() {
    let ex = |code, seq| Card {
        team: 0,
        code,
        location: 0x40,
        sequence: seq,
        position: 0x8,
    };
    run(&Scenario {
        name: "confirm extratop",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.ConfirmExtratop(tp, 2)
    Debug.Message('g', g:GetCount(), g:GetFirst():GetSequence())
    Debug.Message('big', Duel.ConfirmExtratop(tp, 9):GetCount())
    Debug.Message('none', Duel.ConfirmExtratop(2, 1))
    Duel.DisableSelfDestroyCheck(true)
    Duel.DisableSelfDestroyCheck(false)
    Debug.Message('bad', pcall(Duel.DisableSelfDestroyCheck))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            ex(98978921, 0),
            ex(98978921, 1),
            ex(98978921, 2),
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x2a],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn set_and_cancel_card_target_relations() {
    let m3 = Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: 3,
        position: 0x1,
    };
    run(&Scenario {
        name: "card target",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    local b = g:GetNext()
    local c = g:GetNext()
    a:SetCardTarget(b)
    a:SetCardTarget(c)
    a:SetCardTarget(c)
    Debug.Message('t1', a:GetCardTargetCount(), a:IsHasCardTarget(b), a:GetFirstCardTarget():GetSequence(), b:GetOwnerTargetCount(), c:GetOwnerTarget():GetCount())
    a:CancelCardTarget(c)
    a:CancelCardTarget(c)
    Debug.Message('t2', a:GetCardTarget():GetCount(), c:GetOwnerTargetCount(), a:IsHasCardTarget(c))
    Duel.SendtoGrave(b, REASON_EFFECT)
    Debug.Message('t3', a:GetCardTargetCount(), b:GetOwnerTargetCount())
    c:SetCardTarget(a)
    a:SetCardTarget(c)
    Debug.Message('t4', c:GetCardTargetCount(), a:GetCardTargetCount(), a:GetOwnerTargetCount())
    Duel.ChangePosition(c, POS_FACEDOWN_DEFENSE)
    Debug.Message('t5', c:GetCardTargetCount(), a:GetCardTargetCount(), a:GetOwnerTargetCount())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE0, MZONE1, m3],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x60, 0x61],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn select_tribute_with_a_full_field() {
    let m = |seq| Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: seq,
        position: 0x1,
    };
    let bewd = Card {
        team: 0,
        code: 89631139,
        location: 0x02,
        sequence: 1,
        position: 0x1,
    };
    run(&Scenario {
        name: "tribute full field",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local t = Duel.GetFirstMatchingCard(function(c) return c:IsCode(89631139) end, tp, LOCATION_HAND, 0, nil)
    Debug.Message('chk', Duel.CheckTribute(t, 2))
    local g = Duel.SelectTribute(tp, t, 2, 2)
    Debug.Message('g', g:GetCount())
    local g2 = Duel.SelectTribute(tp, t, 1, 2, nil, tp, 0x1f, true)
    Debug.Message('g2', g2 == nil)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, bewd, m(0), m(1), m(2), m(3), m(4)],
        responses: &[
            resp(5), vec![0, 0x08, 0], resp(-1), resp(-1),
            vec![1, 0, 0, 0, 0, 0, 0, 0],
            vec![1, 0, 0, 0, 1, 0, 0, 0],
            resp(-1),
        ],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn select_release_group_must_free_a_zone() {
    let m = |seq| Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: seq,
        position: 0x1,
    };
    let bewd = Card {
        team: 0,
        code: 89631139,
        location: 0x02,
        sequence: 1,
        position: 0x1,
    };
    run(&Scenario {
        name: "release frees zone",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local t = Duel.GetFirstMatchingCard(function(c) return c:IsCode(89631139) end, tp, LOCATION_HAND, 0, nil)
    Debug.Message('chk', Duel.CheckReleaseGroup(tp, nil, 1, false, 1, true, t))
    Debug.Message('chk2', Duel.CheckReleaseGroup(tp, nil, 2, false, 2, true, t))
    local g = Duel.SelectReleaseGroup(tp, nil, 1, 2, false, false, true, t)
    Debug.Message('g', g:GetCount())
    local g2 = Duel.SelectReleaseGroup(tp, nil, 1, 1, false, true, true, t)
    Debug.Message('g2', g2 == nil)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, bewd, m(0), m(1), m(2), m(3), m(4)],
        responses: &[
            resp(5), vec![0, 0x08, 0], resp(-1), resp(-1),
            vec![1, 0, 0, 0, 1, 0, 0, 0],
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn group_select_unselect_picks_one_card() {
    let m3 = Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: 3,
        position: 0x1,
    };
    run(&Scenario {
        name: "select unselect",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local all = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local first = all:GetFirst()
    local rest = all:Clone()
    rest:RemoveCard(first)
    local a = rest:SelectUnselect(Group.FromCards(first), tp)
    Debug.Message('a', a:GetSequence())
    local b = rest:SelectUnselect(Group.FromCards(first), tp, true, false, 1, 2)
    Debug.Message('b', b:GetSequence())
    local c = rest:SelectUnselect(nil, tp, true, true)
    Debug.Message('c', c == nil)
    Debug.Message('d', rest:SelectUnselect(all, tp) == nil)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE0, MZONE1, m3],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            vec![1, 0, 0, 0, 0, 0, 0, 0],
            vec![1, 0, 0, 0, 2, 0, 0, 0],
            resp(-1),
        ],
        expect: &[0x0b],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn swap_control_exchanges_two_monsters() {
    run(&Scenario {
        name: "swap control",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local b = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE):GetFirst()
    Debug.Message('swap', Duel.SwapControl(a, b), a:GetControler(), a:GetSequence(), b:GetControler(), b:GetSequence(), Duel.GetOperatedGroup():GetCount())
    Debug.Message('swap2', Duel.SwapControl(a, a), Duel.SwapControl(Group.FromCards(a), Group.FromCards(b)))
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_CONTROL_CHANGED)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('cc', eg:GetCount(), ep, r) end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[SPELL_HAND, MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 1], vec![1, 0x04, 2], vec![1, 0x04, 3], vec![0, 0x04, 3], resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn swap_control_of_a_unique_monster_moves_its_uniqueness_to_the_new_controller() {
    run(&Scenario {
        name: "swap control unique",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local b = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE):GetFirst()
    a:SetUniqueOnField(1, 0, 38142739, LOCATION_MZONE)
    Debug.Message('u1', a:CheckUniqueOnField(tp), a:CheckUniqueOnField(1 - tp), b:CheckUniqueOnField(tp), b:CheckUniqueOnField(1 - tp))
    Debug.Message('swap', Duel.SwapControl(a, b), a:GetControler(), a:GetSequence(), b:GetControler(), b:GetSequence())
    Debug.Message('u2', a:CheckUniqueOnField(tp), a:CheckUniqueOnField(1 - tp), b:CheckUniqueOnField(tp), b:CheckUniqueOnField(1 - tp))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, Card { team: 0, code: 38142739, location: 0x04, sequence: 0, position: 0x1 }, Card { team: 1, code: 38142739, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 1], vec![1, 0x04, 2], resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn remove_brainwashing_returns_stolen_monsters_to_their_owners() {
    run(&Scenario {
        name: "remove brainwashing",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local mc = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE):GetFirst()
    Debug.Message('got', Duel.GetControl(mc, tp), mc:GetControler(), mc:GetSequence())
    local e2 = Effect.CreateEffect(e:GetHandler())
    e2:SetType(EFFECT_TYPE_FIELD)
    e2:SetCode(EFFECT_REMOVE_BRAINWASHING)
    e2:SetTargetRange(LOCATION_MZONE, LOCATION_MZONE)
    Duel.RegisterEffect(e2, tp)
    Duel.Readjust()
    Debug.Message('after', mc:GetControler(), mc:GetSequence())
    Debug.Message('again', Duel.GetControl(mc, tp), mc:GetControler(), mc:GetSequence())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card {
                team: 1,
                code: 1,
                location: 0x04,
                sequence: 0,
                position: 0x1,
            },
        ],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            vec![0, 0x04, 1],
            vec![1, 0x04, 2],
            resp(-1),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn reset_negate_effect_removes_effects_owned_by_a_card_code() {
    run(&Scenario {
        name: "reset negate",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local h = e:GetHandler()
    local x = Effect.CreateEffect(h)
    x:SetType(EFFECT_TYPE_SINGLE) x:SetCode(0) x:SetDescription(5)
    tc:RegisterEffect(x)
    Debug.Message('n1', #{tc:GetCardEffect(0)})
    tc:ResetNegateEffect(1234)
    Debug.Message('n2', #{tc:GetCardEffect(0)})
    tc:ResetNegateEffect(h:GetOriginalCode())
    Debug.Message('n3', #{tc:GetCardEffect(0)})
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE0],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn check_and_select_tribute() {
    let bewd = Card {
        team: 0,
        code: 89631139,
        location: 0x02,
        sequence: 1,
        position: 0x1,
    };
    run(&Scenario {
        name: "tribute",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local t = Duel.GetFirstMatchingCard(function(c) return c:IsCode(89631139) end, tp, LOCATION_HAND, 0, nil)
    Debug.Message('c1', Duel.CheckTribute(t, 2))
    Debug.Message('c2', Duel.CheckTribute(t, 3))
    Debug.Message('c3', Duel.CheckTribute(t, 0, 2))
    Debug.Message('c4', Duel.CheckTribute(t, 1, 1, nil, 1))
    Debug.Message('n', Duel.GetTributeCount(t))
    local g = Duel.SelectTribute(tp, t, 2, 2)
    Debug.Message('s', g:GetCount(), g:GetFirst():GetControler())
    local g2 = Duel.SelectTribute(tp, t, 1, 2, nil, tp, 0x1f, true)
    Debug.Message('s2', g2 == nil)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, bewd, MZONE0, MZONE1],
        responses: &[
            resp(5), vec![0, 0x08, 0], resp(-1), resp(-1),
            vec![2, 0, 0, 0, 2, 0, 0, 0, 0, 1],
            resp(-1),
        ],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn check_and_select_release_group() {
    run(&Scenario {
        name: "release group",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local f = function(c, n) return c:GetSequence() < (n or 5) end
    Debug.Message('c1', Duel.CheckReleaseGroup(tp, nil, 2, nil))
    Debug.Message('c2', Duel.CheckReleaseGroup(tp, nil, 3, nil))
    Debug.Message('c3', Duel.CheckReleaseGroup(tp, f, 2, nil, 1))
    Debug.Message('c4', Duel.CheckReleaseGroup(tp, nil, 3, false, 3, false, nil, tp, 0xff, true, nil))
    Debug.Message('c5', Duel.CheckReleaseGroupEx(tp, nil, 3, nil))
    Debug.Message('c6', Duel.CheckReleaseGroup(tp, nil, 1, false, 1, true, nil, tp, 0x1f, false, nil))
    local g = Duel.SelectReleaseGroup(tp, nil, 1, 2, nil)
    Debug.Message('s1', g:GetCount(), Duel.GetOperatedGroup():GetCount())
    local g2 = Duel.SelectReleaseGroup(tp, f, 1, 1, false, true, false, nil, tp, 0xff, false, nil, 2)
    Debug.Message('s2', g2)
    local g3 = Duel.SelectReleaseGroup(tp, nil, 1, 1, false, false, false, nil, tp, 0xff, true, nil)
    Debug.Message('s3', g3:GetCount(), g3:GetFirst():GetControler())
    Debug.Message('s4', Duel.SelectReleaseGroup(tp, nil, 0, 0, nil):GetCount())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE0, MZONE1, OPP_MZONE],
        responses: &[
            resp(5), vec![0, 0x08, 0], resp(-1), resp(-1),
            vec![2, 0, 0, 0, 2, 0, 0, 0, 0, 1],
            resp(-1),
            vec![2, 0, 0, 0, 1, 0, 0, 0, 2],
        ],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn select_cards_from_codes_returns_codes_and_indices() {
    run(&Scenario {
        name: "select cards from codes",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a, b = Duel.SelectCardsFromCodes(tp, 2, 2, false, false, 10, 20, 30)
    Debug.Message('plain', a, b)
    local t = Duel.SelectCardsFromCodes(tp, 1, 1, false, true, {10, 20, 30})
    Debug.Message('idx', t[1], t[2])
    local n = Duel.SelectCardsFromCodes(tp, 1, 2, true, false, 7, 8)
    Debug.Message('cancel', n)
    Debug.Message('none', Duel.SelectCardsFromCodes(tp, 0, 0, false, false, 5))
    Debug.Message('bad', pcall(Duel.SelectCardsFromCodes, tp, 1, 1, false, 1, 5))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            vec![2, 0, 0, 0, 2, 0, 0, 0, 0, 2],
            vec![2, 0, 0, 0, 1, 0, 0, 0, 1],
            resp(-1),
        ],
        expect: &[0x0b],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn announce_card_filters_by_opcodes() {
    run(&Scenario {
        name: "announce card",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    Debug.Message('mon', Duel.AnnounceCard(tp, TYPE_MONSTER))
    Debug.Message('any', Duel.AnnounceCard(tp))
    Debug.Message('ops', Duel.AnnounceCard(tp, {89631139, OPCODE_ISCODE}))
    Debug.Message('race', Duel.AnnounceCard(tp, TYPE_MONSTER, OPCODE_ISTYPE, RACE_DRAGON, OPCODE_ISRACE, OPCODE_AND))
    Debug.Message('bad', pcall(Duel.AnnounceCard, tp, OPCODE_ADD))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[
            resp(5), vec![0, 0x08, 0], resp(-1), resp(-1),
            resp(98978921), resp(89631139), resp(89631139), resp(89631139),
        ],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn announce_natives_prompt_and_report() {
    run(&Scenario {
        name: "announce",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    Debug.Message('race', Duel.AnnounceRace(tp, 1, RACE_WARRIOR + RACE_SPELLCASTER))
    Debug.Message('zero', Duel.AnnounceRace(tp, 0, RACE_WARRIOR))
    Debug.Message('attr', Duel.AnnounceAttribute(tp, 1, ATTRIBUTE_LIGHT + ATTRIBUTE_DARK))
    Debug.Message('num', Duel.AnnounceNumber(tp, 5, 10, 15))
    Debug.Message('numt', Duel.AnnounceNumber(tp, {7, 8, 9}))
    Debug.Message('range', Duel.AnnounceNumberRange(tp, 1, 5, 2, 4))
    Debug.Message('level', Duel.AnnounceLevel(tp))
    Debug.Message('swap', Duel.AnnounceNumberRange(tp, 6, 4, 5))
    Debug.Message('none', Duel.AnnounceNumberRange(tp, 3, 3, 3))
    Debug.Message('type', Duel.AnnounceType(tp))
    Debug.Message('coin', Duel.AnnounceCoin(tp))
    Debug.Message('coin2', Duel.AnnounceCoin(tp, 700, false))
    Debug.Message('bad', pcall(Duel.AnnounceRace, tp, 1, 0xffffffffff))
    Debug.Message('bad2', pcall(Duel.AnnounceAttribute, tp, 1, 0x1000))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            1u64.to_le_bytes().to_vec(),
            resp(0x10),
            resp(1),
            resp(2),
            resp(2),
            resp(10),
            resp(1),
            resp(2),
            resp(1),
            resp(0),
            resp(-1),
        ],
        expect: &[0x0b, 0x8c, 0x8d, 0x8f],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn chain_event_operation_count_and_target_count() {
    run(&Scenario {
        name: "chain event and counts",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return Duel.GetTargetCount(nil, tp, LOCATION_MZONE, 0, nil) > 0 end
    Debug.Message('tc', Duel.GetTargetCount(nil, tp, LOCATION_MZONE, 0, nil), Duel.GetTargetCount(nil, tp, LOCATION_MZONE, 0, e:GetHandler()))
    Duel.SetOperationInfo(0, CATEGORY_DRAW, nil, 0, tp, 1)
    Duel.SetOperationInfo(0, CATEGORY_DESTROY, nil, 0, tp, 1)
  end)
  e1:SetOperation(function(e, tp)
    Debug.Message('cu', Duel.CheckChainUniqueness())
    Debug.Message('oc', Duel.GetOperationCount(0), Duel.GetOperationCount(1), Duel.GetOperationCount(2))
    Debug.Message('ce', select('#', Duel.GetChainEvent(1)), select('#', Duel.GetChainEvent(5)))
    local a, b, c, d, f, g = Duel.GetChainEvent(1)
    Debug.Message('ce1', a, b, c, d, f, g)
    Duel.ClearTargetCard()
    Duel.ClearTargetCard()
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE1],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn summoned_count_and_starting_hand_getters() {
    run(&Scenario {
        name: "summoned count",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local hm = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    Debug.Message('sh', Duel.GetStartingHand(0), Duel.GetStartingHand(1), Duel.GetStartingHand(2))
    Debug.Message('c1', Duel.CheckSummonedCount(), Duel.CheckSummonedCount(hm))
    Duel.IncreaseSummonedCount()
    Debug.Message('c2', Duel.CheckSummonedCount(), Duel.CheckSummonedCount(hm))
    Duel.IncreaseSummonedCount(hm)
    Debug.Message('c3', Duel.CheckSummonedCount(hm))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, HAND_MONSTER],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1)],
        expect: &[0x0b],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn duel_win_reports_after_adjust() {
    run(&Scenario {
        name: "duel win",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    Duel.Win(3, 1)
    Duel.Win(0, 0x10)
    Duel.Win(1, 0x11)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1)],
        expect: &[0x0b, 0x05],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn player_can_summon_family_with_and_without_restrictions() {
    run(&Scenario {
        name: "player can summon",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local hm = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    local function report(tag)
      Debug.Message(tag, Duel.IsPlayerCanSummon(tp), Duel.IsPlayerCanSummon(tp, 0, hm), Duel.CanPlayerSetMonster(tp), Duel.CanPlayerSetMonster(tp, 0, hm),
        Duel.IsPlayerCanFlipSummon(tp), Duel.IsPlayerCanFlipSummon(tp, hm), Duel.IsPlayerCanSpecialSummon(tp),
        Duel.IsPlayerCanSpecialSummon(tp, 0, POS_FACEUP, tp, hm), Duel.IsPlayerCanSpecialSummonCount(tp, 2),
        Duel.IsPlayerCanAdditionalSummon(tp), Duel.IsPlayerCanSummon(2), Duel.IsPlayerCanSpecialSummon(2))
    end
    report('a')
    for _, code in ipairs({EFFECT_CANNOT_SUMMON, EFFECT_CANNOT_MSET, EFFECT_CANNOT_FLIP_SUMMON, EFFECT_CANNOT_SPECIAL_SUMMON}) do
      local r = Effect.GlobalEffect()
      r:SetType(EFFECT_TYPE_FIELD)
      r:SetCode(code)
      r:SetTargetRange(1, 0)
      r:SetTarget(function(e, c) return c:IsCode(1) end)
      Duel.RegisterEffect(r, tp)
    end
    report('b')
    local r = Effect.GlobalEffect()
    r:SetType(EFFECT_TYPE_FIELD)
    r:SetCode(EFFECT_CANNOT_SUMMON)
    r:SetTargetRange(1, 0)
    Duel.RegisterEffect(r, tp)
    report('c')
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, HAND_MONSTER],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn card_reason_setters_summon_type_and_exact_type() {
    run(&Scenario {
        name: "reason setters",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local hm = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    local c = e:GetHandler()
    Debug.Message('r0', hm:GetReason(), hm:GetReasonPlayer(), hm:GetReasonCard() == nil, hm:GetReasonEffect() == nil)
    hm:SetReason(REASON_EFFECT)
    hm:SetReason(REASON_COST, true)
    hm:SetReason(REASON_BATTLE, false)
    hm:SetReason(REASON_RELEASE, nil)
    Debug.Message('r1', hm:GetReason())
    hm:SetReasonPlayer(1)
    hm:SetReasonCard(c)
    hm:SetReasonEffect(e)
    Debug.Message('r2', hm:GetReason(), hm:GetReasonPlayer(), hm:GetReasonCard() == c, hm:GetReasonEffect() == e)
    hm:SetReasonPlayer(0)
    Debug.Message('r3', hm:GetReasonPlayer())
    Debug.Message('st', hm:IsSummonType(0), hm:IsSummonType(SUMMON_TYPE_NORMAL), hm:IsSummonType(SUMMON_TYPE_NORMAL, 0), hm:IsSummonType({SUMMON_TYPE_SPECIAL, 0}), pcall(hm.IsSummonType, hm))
    Debug.Message('et', hm:IsExactType(TYPE_MONSTER), hm:IsExactType(TYPE_MONSTER + TYPE_NORMAL), hm:IsExactType(TYPE_MONSTER + TYPE_EFFECT + TYPE_SPELL), c:IsExactType(TYPE_SPELL), hm:IsExactType(0))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, HAND_MONSTER],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn link_zone_column_and_linked_group_getters() {
    run(&Scenario {
        name: "link zones",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    Debug.Message('duel', Duel.GetLinkedZone(0), Duel.GetLinkedZone(1), Duel.GetFreeLinkedZone(0), Duel.GetFreeLinkedZone(1),
      Duel.GetLinkedGroupCount(0, 1, 1), Duel.GetLinkedGroupCount(0, LOCATION_ONFIELD, LOCATION_ONFIELD), Duel.GetLinkedGroup(1, LOCATION_MZONE, 0):GetCount(), Duel.GetLinkedZone(2))
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, LOCATION_MZONE)
    local tc = g:GetFirst()
    while tc do
      Debug.Message('card', tc:GetCode(), tc:GetControler(), tc:GetSequence(), tc:GetLinkMarker(), tc:IsLinkMarker(LINK_MARKER_BOTTOM), tc:IsLinkMarker(LINK_MARKER_TOP + LINK_MARKER_LEFT))
      Debug.Message('link', tc:GetLinkedZone(), tc:GetLinkedZone(1 - tc:GetControler()), tc:GetFreeLinkedZone(), tc:GetLinkedGroupCount(), tc:GetLinkedGroup():GetCount(), tc:IsLinked(), tc:IsExtraLinked())
      Debug.Message('mutual', tc:GetMutualLinkedZone(), tc:GetMutualLinkedGroupCount(), tc:GetMutualLinkedGroup():GetCount())
      Debug.Message('col', tc:GetColumnZone(LOCATION_MZONE), tc:GetColumnZone(LOCATION_ONFIELD, 1, 1), tc:GetColumnZone(LOCATION_SZONE, 0, 2, 1 - tc:GetControler()),
        tc:GetColumnZone(LOCATION_GRAVE), tc:GetColumnGroupCount(), tc:GetColumnGroupCount(1, 1), tc:GetColumnGroup(2, 2):GetCount(), tc:IsAllColumn())
      tc = g:GetNext()
    end
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 98978921, location: 0x04, sequence: 1, position: 0x1 },
            Card { team: 0, code: 1861629, location: 0x04, sequence: 2, position: 0x1 },
            Card { team: 0, code: 1861629, location: 0x04, sequence: 3, position: 0x4 },
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
            Card { team: 1, code: 98978921, location: 0x04, sequence: 2, position: 0x1 },
            Card { team: 1, code: 1, location: 0x04, sequence: 3, position: 0x1 },
            Card { team: 1, code: 1, location: 0x08, sequence: 2, position: 0x8 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn able_to_hand_deck_extra_as_cost() {
    run(&Scenario {
        name: "as cost",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetMatchingGroup(nil, tp, LOCATION_HAND + LOCATION_MZONE + LOCATION_DECK + LOCATION_EXTRA + LOCATION_GRAVE, 0, nil)
    local tc = g:GetFirst()
    while tc do
      Debug.Message('c', tc:GetCode(), tc:GetLocation(), tc:IsAbleToHandAsCost(), tc:IsAbleToDeckAsCost(), tc:IsAbleToExtraAsCost(), tc:IsAbleToDeckOrExtraAsCost(), tc:IsAbleToHandAsCost(1), tc:IsAbleToDeckAsCost(0, e))
      tc = g:GetNext()
    end
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x02, sequence: 1, position: 0x8 },
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
            Card { team: 0, code: 1, location: 0x01, sequence: 0, position: 0x8 },
            Card { team: 0, code: 1, location: 0x10, sequence: 0, position: 0x1 },
            Card { team: 0, code: 98978921, location: 0x40, sequence: 0, position: 0x8 },
            Card { team: 0, code: 98978921, location: 0x04, sequence: 3, position: 0x1 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn is_releasable_and_releasable_by_effect() {
    run(&Scenario {
        name: "releasable",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetMatchingGroup(nil, tp, LOCATION_HAND + LOCATION_ONFIELD + LOCATION_DECK + LOCATION_GRAVE, 0, nil)
    local tc = g:GetFirst()
    while tc do
      Debug.Message('r', tc:GetCode(), tc:GetLocation(), tc:IsReleasable(), tc:IsReleasable(REASON_EFFECT), tc:IsReleasable(REASON_COST, 1), tc:IsReleasableByEffect(), tc:IsReleasableByEffect(e, 0))
      tc = g:GetNext()
    end
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x02, sequence: 1, position: 0x8 },
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
            Card { team: 0, code: 1, location: 0x01, sequence: 0, position: 0x8 },
            Card { team: 0, code: 1, location: 0x10, sequence: 0, position: 0x1 },
            Card { team: 0, code: 1, location: 0x08, sequence: 1, position: 0x8 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn get_tribute_requirement_by_level() {
    run(&Scenario {
        name: "tribute requirement",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0)
    local tc = g:GetFirst()
    while tc do
      Debug.Message('t', tc:GetCode(), tc:GetLevel(), tc:GetTributeRequirement())
      tc = g:GetNext()
    end
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card {
                team: 0,
                code: 1,
                location: 0x02,
                sequence: 1,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 89631139,
                location: 0x02,
                sequence: 2,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 46986414,
                location: 0x02,
                sequence: 3,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 70781052,
                location: 0x02,
                sequence: 4,
                position: 0x8,
            },
        ],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn release_group_and_count() {
    run(&Scenario {
        name: "release group",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local function codes(g)
      local t = {}
      local tc = g:GetFirst()
      while tc do t[#t + 1] = tc:GetLocation() * 100 + tc:GetControler() * 10 + tc:GetSequence() tc = g:GetNext() end
      return table.concat(t, ',')
    end
    Debug.Message('g', codes(Duel.GetReleaseGroup(tp)), codes(Duel.GetReleaseGroup(tp, true)), codes(Duel.GetReleaseGroup(tp, true, true)), codes(Duel.GetReleaseGroup(tp, false, true, REASON_EFFECT)))
    local hm = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    local mg = Duel.GetFieldGroup(tp, LOCATION_MZONE, LOCATION_MZONE)
    Debug.Message('tr', codes(Duel.GetTributeGroup(hm)), Duel.GetTributeCount(hm), Duel.GetTributeCount(hm, nil, true), Duel.GetTributeCount(hm, mg), Duel.GetTributeCount(hm, mg, true), Duel.GetTributeCount(hm, Group.CreateGroup()))
    Debug.Message('n', Duel.GetReleaseGroupCount(tp), Duel.GetReleaseGroupCount(tp, true), Duel.GetReleaseGroupCount(tp, true, true), Duel.GetReleaseGroupCount(1 - tp, true, false), Duel.GetReleaseGroupCount(2), Duel.GetReleaseGroup(2))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x02, sequence: 1, position: 0x8 },
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
            Card { team: 0, code: 1, location: 0x04, sequence: 2, position: 0x4 },
            Card { team: 0, code: 1, location: 0x10, sequence: 0, position: 0x1 },
            Card { team: 1, code: 1, location: 0x04, sequence: 1, position: 0x1 },
            Card { team: 1, code: 1, location: 0x04, sequence: 3, position: 0x8 },
            Card { team: 1, code: 1, location: 0x02, sequence: 0, position: 0x8 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn readjust_and_adjust_instantly_run_without_side_effects() {
    run(&Scenario {
        name: "readjust",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local hm = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    Debug.Message('a', Duel.Readjust(), Duel.Readjust(), Duel.Readjust())
    Debug.Message('b', Duel.AdjustInstantly(), Duel.AdjustInstantly(hm))
    Duel.Damage(tp, 8000, REASON_EFFECT)
    Debug.Message('c', e:GetHandler():GetLocation())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card {
                team: 0,
                code: 1,
                location: 0x02,
                sequence: 1,
                position: 0x8,
            },
        ],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x05],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn is_not_tuner_and_original_code_rule() {
    run(&Scenario {
        name: "tuner and code rule",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0)
    local sc = e:GetHandler()
    local tc = g:GetFirst()
    while tc do
      Debug.Message('t', tc:GetCode(), tc:IsNotTuner(sc, tp), tc:GetOriginalCodeRule(), tc:IsOriginalCodeRule(tc:GetCode()), tc:IsOriginalCodeRule(1, 2), tc:IsOriginalCodeRule({5, tc:GetCode()}))
      tc = g:GetNext()
    end
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x02, sequence: 1, position: 0x8 },
            Card { team: 0, code: 63977008, location: 0x02, sequence: 2, position: 0x8 },
            Card { team: 0, code: 97268402, location: 0x02, sequence: 3, position: 0x8 },
            Card { team: 0, code: 46986414, location: 0x02, sequence: 4, position: 0x8 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn effect_is_activatable_checks_conditions_and_locations() {
    run(&Scenario {
        name: "is activatable",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    Debug.Message('act', e:IsActivatable(tp), e:IsActivatable(tp, true), e:IsActivatable(1 - tp), e:IsActivatable(tp, false, true))
    Debug.Message('s', s.effs and #s.effs)
    for _, f in ipairs(s.effs or {}) do Debug.Message('f', f:IsActivatable(tp), f:IsActivatable(tp, true, true)) end
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_IGNITION)
  e2:SetRange(LOCATION_MZONE)
  e2:SetCondition(function(e, tp) return Duel.GetFieldGroupCount(tp, LOCATION_HAND, 0) > 0 end)
  e2:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk) if chk == 0 then return Duel.GetFieldGroupCount(tp, LOCATION_DECK, 0) > 0 end end)
  e2:SetOperation(function() end)
  c:RegisterEffect(e2)
  s.effs = {e2}
end",
        cards: &[SPELL_HAND, MZONE0, HAND_MONSTER, DECK0],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(2), draws: (0, 0),
    });
}

#[test]
fn group_select_with_sum_equal_and_greater() {
    run(&Scenario {
        name: "select with sum",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0)
    local f = function(c) return c:GetLevel() end
    local a = g:SelectWithSumEqual(tp, f, 13, 2, 2)
    Debug.Message('a', a:GetCount(), a:GetSum(f))
    local b = g:SelectWithSumGreater(tp, f, 12)
    Debug.Message('b', b:GetCount(), b:GetSum(f))
    local c = g:SelectWithSumEqual(tp, f, 100, 1, 4)
    Debug.Message('c', c:GetCount())
    Debug.Message('d', pcall(g.SelectWithSumEqual, g, tp, function() return 0 end, 4, 1, 2))
    Debug.Message('e', g:SelectWithSumEqual(2, f, 4, 1, 1))
    Duel.SetSelectedCard(g:GetFirst())
    Debug.Message('m1', g:CheckWithSumEqual(f, 12, 1, 2), g:CheckWithSumEqual(f, 12, 1, 2))
    Duel.SetSelectedCard(g:GetFirst())
    Debug.Message('m2', g:CheckWithSumGreater(f, 14))
    Duel.SetSelectedCard(g:GetFirst())
    local m = g:SelectWithSumEqual(tp, f, 12, 1, 2)
    Debug.Message('m3', m:GetCount(), m:GetFirst():GetLevel(), Duel.GrabSelectedCard():GetCount())
    Duel.SetSelectedCard(g)
    Debug.Message('m4', Duel.GrabSelectedCard():GetCount(), Duel.GrabSelectedCard():GetCount())
    Duel.SetSelectedCard(g:GetFirst())
    local m2 = g:SelectWithSumGreater(tp, f, 14)
    Debug.Message('m5', m2:GetCount())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card {
                team: 0,
                code: 1,
                location: 0x02,
                sequence: 1,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 89631139,
                location: 0x02,
                sequence: 2,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 46986414,
                location: 0x02,
                sequence: 3,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 70781052,
                location: 0x02,
                sequence: 4,
                position: 0x8,
            },
        ],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            vec![2, 0, 0, 0, 2, 0, 0, 0, 2, 3],
            vec![2, 0, 0, 0, 2, 0, 0, 0, 0, 1],
            vec![2, 0, 0, 0, 1, 0, 0, 0, 0],
            vec![2, 0, 0, 0, 2, 0, 0, 0, 1, 2],
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x17],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn change_target_and_check_chain_target() {
    run(&Scenario {
        name: "change target",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk, chkc)
    if chkc then return chkc:IsLocation(LOCATION_MZONE) and chkc:IsControler(tp) end
    if chk == 0 then return Duel.IsExistingTarget(nil, tp, LOCATION_MZONE, 0, 1, nil) end
    Duel.SelectTarget(tp, nil, tp, LOCATION_MZONE, 0, 1, 1, nil)
  end)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local t = Duel.GetChainInfo(0, CHAININFO_TARGET_CARDS)
    local a, b = g:GetFirst(), g:GetNext()
    Debug.Message('t0', t:GetCount(), t:GetFirst():GetSequence(), Duel.CheckChainTarget(0, a), Duel.CheckChainTarget(1, b), Duel.CheckChainTarget(2, a), Duel.CheckChainTarget(0, e:GetHandler()))
    Duel.ChangeTargetCard(0, Group.FromCards(b))
    local t2 = Duel.GetChainInfo(0, CHAININFO_TARGET_CARDS)
    Debug.Message('t1', t2:GetCount(), t2:GetFirst():GetSequence(), a:IsRelateToEffect(e), b:IsRelateToEffect(e))
    Duel.ChangeTargetPlayer(1, 1)
    Duel.ChangeTargetParam(0, 77)
    Duel.ChangeTargetPlayer(0, 2)
    Duel.ChangeTargetCard(9, Group.FromCards(a, b))
    Debug.Message('t2', Duel.GetChainInfo(0, CHAININFO_TARGET_PLAYER, CHAININFO_TARGET_PARAM), Duel.GetChainInfo(0, CHAININFO_TARGET_CARDS):GetCount())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
            Card { team: 0, code: 1, location: 0x04, sequence: 1, position: 0x1 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x53],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn location_count_from_ex_and_usable_mzone_count() {
    run(&Scenario {
        name: "fromex",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    Debug.Message('fromex', Duel.GetLocationCountFromEx(tp))
    Debug.Message('fromex2', Duel.GetLocationCountFromEx(tp, tp, a))
    Debug.Message('fromex3', Duel.GetLocationCountFromEx(tp, tp, g))
    Debug.Message('fromex4', Duel.GetLocationCountFromEx(tp, tp, nil, TYPE_LINK))
    Debug.Message('fromex5', Duel.GetLocationCountFromEx(tp, tp, nil, TYPE_XYZ, 0x1c))
    Debug.Message('fromex6', Duel.GetLocationCountFromEx(tp, 1 - tp))
    Debug.Message('fromex7', Duel.GetLocationCountFromEx(1 - tp, tp))
    Debug.Message('usable', Duel.GetUsableMZoneCount(tp), Duel.GetUsableMZoneCount(1 - tp), Duel.GetUsableMZoneCount(tp, 2))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
            Card { team: 0, code: 1, location: 0x04, sequence: 2, position: 0x1 },
            Card { team: 1, code: 1, location: 0x04, sequence: 1, position: 0x1 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn location_count_from_ex_with_extra_monster_zones() {
    run_full(&Scenario {
        name: "fromex emz",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    Debug.Message('fromex', Duel.GetLocationCountFromEx(tp))
    Debug.Message('fromex2', Duel.GetLocationCountFromEx(tp, tp, a))
    Debug.Message('fromex3', Duel.GetLocationCountFromEx(tp, tp, g))
    Debug.Message('fromex4', Duel.GetLocationCountFromEx(tp, tp, nil, TYPE_LINK))
    Debug.Message('fromex5', Duel.GetLocationCountFromEx(tp, tp, nil, TYPE_XYZ, 0x1c))
    Debug.Message('fromex6', Duel.GetLocationCountFromEx(tp, 1 - tp))
    Debug.Message('fromex7', Duel.GetLocationCountFromEx(1 - tp, tp))
    Debug.Message('usable', Duel.GetUsableMZoneCount(tp), Duel.GetUsableMZoneCount(1 - tp), Duel.GetUsableMZoneCount(tp, 2))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
            Card { team: 0, code: 1, location: 0x04, sequence: 5, position: 0x1 },
            Card { team: 1, code: 1, location: 0x04, sequence: 1, position: 0x1 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    }, false, None, 0x100_0000 | 0x2000 | 0x4000);
}

#[test]
fn synchro_ritual_and_xyz_level_checks() {
    run(&Scenario {
        name: "summon levels",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.GetFieldCard(tp, LOCATION_MZONE, 0)
    local l = Duel.GetFieldCard(tp, LOCATION_MZONE, 1)
    local function show(tag)
      Debug.Message(tag, a:GetSynchroLevel(l), a:GetRitualLevel(l), l:GetSynchroLevel(a), l:GetRitualLevel(a), a:IsXyzLevel(l, 4), a:IsXyzLevel(l, 5), a:IsXyzLevel(l, 3), l:IsXyzLevel(a, 0))
    end
    show('before')
    local function reg(card, code, value)
      local ef = Effect.CreateEffect(e:GetHandler())
      ef:SetType(EFFECT_TYPE_SINGLE)
      ef:SetCode(code)
      ef:SetValue(value)
      card:RegisterEffect(ef)
    end
    reg(a, EFFECT_SYNCHRO_LEVEL, function(ef, c) Debug.Message('sync fn', c and c:GetCode() or -1) return 6 end)
    reg(a, EFFECT_RITUAL_LEVEL, 7)
    reg(a, EFFECT_XYZ_LEVEL, function(ef, c, rc) return 5, 3 end)
    reg(l, EFFECT_SYNCHRO_LEVEL, 3)
    show('after')
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
            Card { team: 0, code: 98978921, location: 0x04, sequence: 1, position: 0x1 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn card_id_turn_id_and_turn_counter() {
    run(&Scenario {
        name: "card ids",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.GetFieldCard(tp, LOCATION_MZONE, 0)
    local b = Duel.GetFieldCard(tp, LOCATION_MZONE, 1)
    local h = e:GetHandler()
    Debug.Message('ids', a:GetCardID(), b:GetCardID(), h:GetCardID())
    Debug.Message('turn', a:GetTurnID(), b:GetTurnID(), h:GetTurnID(), a:GetBattlePosition())
    Debug.Message('counter', a:GetTurnCounter())
    a:SetTurnCounter(3)
    b:SetTurnCounter(65540)
    Debug.Message('counter2', a:GetTurnCounter(), b:GetTurnCounter())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card {
                team: 0,
                code: 1,
                location: 0x04,
                sequence: 0,
                position: 0x1,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x04,
                sequence: 1,
                position: 0x1,
            },
        ],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0xa0],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn previous_on_field_stats_and_setcodes() {
    run(&Scenario {
        name: "previous on field",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.GetFieldCard(tp, LOCATION_MZONE, 0)
    local b = Duel.GetFieldCard(tp, LOCATION_MZONE, 1)
    local d = Duel.GetFieldCard(tp, LOCATION_MZONE, 2)
    local ef = Effect.CreateEffect(e:GetHandler())
    ef:SetType(EFFECT_TYPE_SINGLE)
    ef:SetCode(EFFECT_ADD_SETCODE)
    ef:SetValue(0x123)
    a:RegisterEffect(ef)
    Debug.Message('pre', a:GetPreviousCodeOnField(), a:GetPreviousTypeOnField(), a:GetPreviousAttackOnField(), a:GetPreviousSetCard())
    Duel.SendtoGrave(Group.FromCards(a, b, d), REASON_EFFECT)
    for _, c in ipairs({a, b, d}) do
      Debug.Message('prev', c:GetPreviousCodeOnField())
      Debug.Message('stats', c:GetPreviousTypeOnField(), c:GetPreviousLevelOnField(), c:GetPreviousRankOnField(), c:GetPreviousAttributeOnField(), c:GetPreviousRaceOnField(), c:GetPreviousAttackOnField(), c:GetPreviousDefenseOnField())
      Debug.Message('sets', c:GetPreviousSetCard())
      Debug.Message('isset', c:IsPreviousSetCard(0x123), c:IsPreviousSetCard(0x1), c:IsPreviousSetCard({0x123, 0x4}))
    end
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
            Card { team: 0, code: 98978921, location: 0x04, sequence: 1, position: 0x1 },
            Card { team: 0, code: 1, location: 0x04, sequence: 2, position: 0x8 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn card_effect_queries_and_set_status() {
    run(&Scenario {
        name: "card effects",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.GetFieldCard(tp, LOCATION_MZONE, 0)
    local function reg(code, label)
      local ef = Effect.CreateEffect(e:GetHandler())
      ef:SetType(EFFECT_TYPE_SINGLE)
      ef:SetCode(code)
      ef:SetValue(0x10)
      ef:SetLabel(label)
      a:RegisterEffect(ef)
    end
    Debug.Message('none', a:GetCardEffect(EFFECT_ADD_SETCODE), a:GetEffectCount(EFFECT_ADD_SETCODE))
    reg(EFFECT_ADD_SETCODE, 1)
    reg(EFFECT_SYNCHRO_LEVEL, 2)
    reg(EFFECT_ADD_SETCODE, 3)
    local function labels(...)
      local out = {}
      for _, ef in ipairs({...}) do out[#out + 1] = ef:GetLabel() end
      return table.concat(out, ',')
    end
    Debug.Message('code', labels(a:GetCardEffect(EFFECT_ADD_SETCODE)))
    Debug.Message('all', labels(a:GetCardEffect()))
    Debug.Message('own', labels(a:GetOwnEffects()), select('#', e:GetHandler():GetOwnEffects()))
    Debug.Message('count', a:GetEffectCount(EFFECT_ADD_SETCODE), a:GetEffectCount(EFFECT_SYNCHRO_LEVEL), a:GetEffectCount(EFFECT_CHANGE_CODE))
    Debug.Message('status', a:IsStatus(STATUS_DISABLED))
    a:SetStatus(STATUS_DISABLED, true)
    Debug.Message('status2', a:IsStatus(STATUS_DISABLED), a:IsDisabled())
    a:SetStatus(STATUS_DISABLED, false)
    Debug.Message('status3', a:IsStatus(STATUS_DISABLED))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn card_and_effect_relations() {
    run(&Scenario {
        name: "relations",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.GetFieldCard(tp, LOCATION_MZONE, 0)
    local b = Duel.GetFieldCard(tp, LOCATION_MZONE, 1)
    local d = Duel.GetFieldCard(tp, LOCATION_MZONE, 2)
    local h = e:GetHandler()
    Debug.Message('start', a:IsRelateToCard(b), a:IsRelateToEffect(e), h:IsRelateToEffect(e))
    a:CreateRelation(b, RESET_EVENT + RESET_TOGRAVE)
    a:CreateRelation(d, RESET_EVENT + RESET_REMOVE)
    Debug.Message('rel', a:IsRelateToCard(b), a:IsRelateToCard(d), b:IsRelateToCard(a))
    a:ReleaseRelation(d)
    Debug.Message('rel2', a:IsRelateToCard(b), a:IsRelateToCard(d))
    a:CreateEffectRelation(e)
    Debug.Message('eff', a:IsRelateToEffect(e), a:IsRelateToChain(1))
    a:ReleaseEffectRelation(e)
    Debug.Message('eff2', a:IsRelateToEffect(e), a:IsRelateToChain(1))
    a:CreateEffectRelation(e)
    b:CreateEffectRelation(e)
    a:ClearEffectRelation()
    Debug.Message('eff3', a:IsRelateToEffect(e), b:IsRelateToEffect(e))
    a:CreateRelation(d, RESET_EVENT + RESET_TOGRAVE)
    Duel.SendtoGrave(a, REASON_EFFECT)
    Debug.Message('after', a:IsRelateToCard(b), a:IsRelateToCard(d))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card {
                team: 0,
                code: 1,
                location: 0x04,
                sequence: 0,
                position: 0x1,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x04,
                sequence: 1,
                position: 0x1,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x04,
                sequence: 2,
                position: 0x1,
            },
        ],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn materials_gemini_state_and_activate_effect() {
    run(&Scenario {
        name: "materials",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.GetFieldCard(tp, LOCATION_MZONE, 0)
    local b = Duel.GetFieldCard(tp, LOCATION_MZONE, 1)
    local d = Duel.GetFieldCard(tp, LOCATION_MZONE, 2)
    local h = e:GetHandler()
    Debug.Message('mat0', a:GetMaterialCount(), a:GetMaterial():GetCount(), b:GetReasonCard() == nil)
    a:SetMaterial(Group.FromCards(d, b))
    Debug.Message('mat1', a:GetMaterialCount(), a:GetMaterial():GetFirst():GetSequence(), b:GetReasonCard() == a, d:GetReasonCard() == a)
    a:SetMaterial(b)
    Debug.Message('mat2', a:GetMaterialCount())
    a:SetMaterial(nil)
    Debug.Message('mat3', a:GetMaterialCount())
    Debug.Message('gem', a:IsGeminiState(), b:IsGeminiState())
    a:EnableGeminiState()
    Debug.Message('gem2', a:IsGeminiState(), b:IsGeminiState())
    local n = 0
    for _, ef in ipairs({h:GetActivateEffect()}) do n = n + 1 end
    Debug.Message('act', n, select('#', a:GetActivateEffect()), e:GetHandler():GetActivateEffect() == e)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
            Card { team: 0, code: 1, location: 0x04, sequence: 1, position: 0x1 },
            Card { team: 0, code: 1, location: 0x04, sequence: 2, position: 0x1 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0xa0],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn is_summonable_is_msetable_and_can_attack() {
    run_with(&Scenario {
        name: "summonable",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local hand = Duel.GetFieldGroup(tp, LOCATION_HAND, 0)
    local low, high = nil, nil
    for tc in aux.Next(hand) do
      if tc:GetLevel() == 4 then low = tc elseif tc:GetLevel() == 8 then high = tc end
    end
    local atk = Duel.GetFieldCard(tp, LOCATION_MZONE, 0)
    local def = Duel.GetFieldCard(tp, LOCATION_MZONE, 1)
    local fd = Duel.GetFieldCard(tp, LOCATION_MZONE, 2)
    local function show(tag)
      Debug.Message(tag, low:IsSummonable(false), low:IsSummonable(true), high:IsSummonable(false), low:IsMSetable(false), low:IsMSetable(true), high:IsMSetable(false))
      Debug.Message(tag .. 'atk', atk:CanAttack(), def:CanAttack(), fd:CanAttack(), low:CanAttack(), atk:IsSummonable(false), atk:IsMSetable(true))
    end
    show('before')
    Duel.IncreaseSummonedCount()
    show('after')
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            HAND_MONSTER,
            Card { team: 0, code: 89631139, location: 0x02, sequence: 1, position: 0x8 },
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
            Card { team: 0, code: 1, location: 0x04, sequence: 1, position: 0x4 },
            Card { team: 0, code: 1, location: 0x04, sequence: 2, position: 0x8 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    }, true, None);
}

#[test]
fn duel_summon_runs_after_the_chain_resolves() {
    run(&Scenario {
        name: "duel summon",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local m = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    Debug.Message('before', m:IsLocation(LOCATION_HAND), Duel.GetFieldGroupCount(tp, LOCATION_MZONE, 0))
    Duel.Summon(tp, m, false, nil)
    Debug.Message('after', m:IsLocation(LOCATION_HAND), Duel.GetFieldGroupCount(tp, LOCATION_MZONE, 0), Duel.GetActivityCount(tp, ACTIVITY_NORMALSUMMON))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, HAND_MONSTER, Card { team: 0, code: 1, location: 0x02, sequence: 2, position: 0x8 }],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn duel_mset_runs_after_the_chain_resolves() {
    run(&Scenario {
        name: "duel mset",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local m = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    Debug.Message('before', m:IsLocation(LOCATION_HAND), Duel.GetFieldGroupCount(tp, LOCATION_MZONE, 0))
    Duel.MSet(tp, m, false, nil)
    Debug.Message('after', m:IsLocation(LOCATION_HAND), Duel.GetFieldGroupCount(tp, LOCATION_MZONE, 0), Duel.GetActivityCount(tp, ACTIVITY_NORMALSUMMON))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, HAND_MONSTER, Card { team: 0, code: 1, location: 0x02, sequence: 2, position: 0x8 }],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn field_counters_draw_count_and_card_lookup_natives() {
    run(&Scenario {
        name: "misc duel natives",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.GetFieldCard(tp, LOCATION_MZONE, 0)
    local b = Duel.GetFieldCard(1 - tp, LOCATION_MZONE, 0)
    a:EnableCounterPermit(0x1234)
    b:EnableCounterPermit(0x1234)
    a:AddCounter(0x1234, 2)
    b:AddCounter(0x1234, 3)
    Debug.Message('counters', Duel.GetCounter(tp, 1, 0, 0x1234), Duel.GetCounter(tp, 0, 1, 0x1234), Duel.GetCounter(tp, 1, 1, 0x1234), Duel.GetCounter(tp, 0, 0, 0x1234), Duel.GetCounter(1 - tp, 1, 0, 0x1234), Duel.GetCounter(2, 1, 1, 0x1234))
    Debug.Message('draw', Duel.GetDrawCount(tp), Duel.GetDrawCount(1 - tp), Duel.GetDrawCount(2))
    Debug.Message('cancel', Duel.IsSummonCancelable())
    Duel.EnableGlobalFlag(1)
    local id = a:GetCardID()
    Debug.Message('ids', Duel.GetCardFromCardID(id) == a, Duel.GetCardFromCardID(id + 1) == b, Duel.GetCardFromCardID(99999) == nil, select('#', Duel.GetCardFromCardID(99999)))
    Debug.Message('sets', Duel.GetCardSetcodeFromCode(a:GetCode()))
    Debug.Message('sets2', select('#', Duel.GetCardSetcodeFromCode(0)), Duel.GetCardSetcodeFromCode(98978921))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
            Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn duel_remove_counter_selects_counters_and_checks() {
    run(&Scenario {
        name: "field counters",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.GetFieldCard(tp, LOCATION_MZONE, 0)
    local c2 = Duel.GetFieldCard(tp, LOCATION_MZONE, 1)
    local b = Duel.GetFieldCard(1 - tp, LOCATION_MZONE, 0)
    for _, card in ipairs({a, c2, b}) do card:EnableCounterPermit(0x1234) end
    a:AddCounter(0x1234, 2)
    c2:AddCounter(0x1234, 1)
    b:AddCounter(0x1234, 3)
    Debug.Message('can', Duel.IsCanRemoveCounter(tp, 1, 0, 0x1234, 3, REASON_EFFECT), Duel.IsCanRemoveCounter(tp, 1, 0, 0x1234, 4, REASON_EFFECT), Duel.IsCanRemoveCounter(tp, 1, 1, 0x1234, 6, REASON_EFFECT), Duel.IsCanRemoveCounter(tp, 0, 0, 0x1234, 1, REASON_EFFECT), Duel.IsCanRemoveCounter(2, 1, 1, 0x1234, 1, REASON_EFFECT))
    Debug.Message('canadd', Duel.IsCanAddCounter(tp), Duel.IsCanAddCounter(tp, 0x1234, 1, a), Duel.IsCanAddCounter(2))
    Debug.Message('rm0', Duel.RemoveCounter(tp, 0, 0, 0x1234, 1, REASON_EFFECT), Duel.RemoveCounter(tp, 1, 0, 0x5555, 1, REASON_EFFECT))
    Debug.Message('rm1', Duel.RemoveCounter(tp, 1, 1, 0x1234, 4, REASON_EFFECT))
    Debug.Message('left', a:GetCounter(0x1234), c2:GetCounter(0x1234), b:GetCounter(0x1234), Duel.GetCounter(tp, 1, 1, 0x1234))
    Debug.Message('rm2', Duel.RemoveCounter(tp, 1, 0, 0x1234, 1, REASON_EFFECT))
    Debug.Message('left2', a:GetCounter(0x1234), c2:GetCounter(0x1234), Duel.GetCounter(tp, 1, 1, 0x1234))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
            Card { team: 0, code: 1, location: 0x04, sequence: 1, position: 0x1 },
            Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![2, 0, 1, 0, 1, 0], resp(-1), resp(-1)],
        expect: &[0x0b, 0x16],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn select_disable_field_and_field_zone() {
    run(&Scenario {
        name: "select zones",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local z1 = Duel.SelectDisableField(tp, 1, LOCATION_MZONE, 0, 0)
    Debug.Message('z1', z1)
    local z2 = Duel.SelectFieldZone(tp, 1, LOCATION_MZONE, LOCATION_MZONE, 0)
    Debug.Message('z2', z2)
    local z3 = Duel.SelectDisableField(tp, 2, LOCATION_MZONE, LOCATION_SZONE, 0, true)
    Debug.Message('z3', z3)
    Debug.Message('z4', Duel.SelectDisableField(tp, 0, LOCATION_MZONE, 0, 0), Duel.SelectFieldZone(tp, 1, 0, 0, 0xffffffff))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[
            SPELL_HAND,
            Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 },
        ],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 1], vec![1, 0x04, 2], vec![0, 0x04, 2, 1, 0x08, 0], resp(-1), resp(-1)],
        expect: &[0x0b, 0x18],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn select_option_chooses_with_and_without_hint() {
    run(&Scenario {
        name: "select option",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.SelectOption(tp, 100, 200, 300)
    local b = Duel.SelectOption(tp, false, {400, 500})
    local c = Duel.SelectOption(tp, true, 600)
    Debug.Message('chose', a, b, c)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(2),
            resp(1),
            resp(0),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x32, 0x0e],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn destructable_and_effect_target_checks() {
    run(&Scenario {
        name: "destructable target",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('d', c:IsDestructable(), c:IsDestructable(e), c:IsCanBeEffectTarget(e))
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND + LOCATION_DECK + LOCATION_MZONE, 0)
    local tc = g:GetFirst()
    while tc do Debug.Message('t', tc:GetCode(), tc:IsDestructable(), tc:IsCanBeEffectTarget(e)) tc = g:GetNext() end
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0, HAND_MONSTER, DECK0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn mzone_count_excludes_cards_and_groups() {
    run(&Scenario {
        name: "mzone count",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local c = e:GetHandler()
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    Debug.Message('n', Duel.GetMZoneCount(tp))
    Debug.Message('c', Duel.GetMZoneCount(tp, c))
    Debug.Message('g', Duel.GetMZoneCount(tp, g))
    Debug.Message('o', Duel.GetMZoneCount(1 - tp, c))
    Debug.Message('z', Duel.GetMZoneCount(tp, c, tp, LOCATION_REASON_TOFIELD, 0x3))
    Debug.Message('nil', Duel.GetMZoneCount(tp, nil, 1 - tp))
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0, MZONE1, OPP_MZONE],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(2),
        draws: (0, 0),
    });
}

#[test]
fn player_can_discard_deck_checks() {
    run(&Scenario {
        name: "can discard deck",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    Debug.Message('a', Duel.IsPlayerCanDiscardDeck(tp, 0), Duel.IsPlayerCanDiscardDeck(tp, 2), Duel.IsPlayerCanDiscardDeck(tp, 3), Duel.IsPlayerCanDiscardDeck(1 - tp, 1), Duel.IsPlayerCanDiscardDeck(5, 1))
    Debug.Message('b', Duel.IsPlayerCanDiscardDeckAsCost(tp, 0), Duel.IsPlayerCanDiscardDeckAsCost(tp, 1), Duel.IsPlayerCanDiscardDeckAsCost(tp, 2), Duel.IsPlayerCanDiscardDeckAsCost(tp, 3), Duel.IsPlayerCanDiscardDeckAsCost(1 - tp, 1))
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0, DECK0, DECK1],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn battle_relation_natives_without_a_battle() {
    run(&Scenario {
        name: "battle relation",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('b', c:IsRelateToBattle(), c:GetBattleTarget() == nil)
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn immune_to_effect_without_immunity_effects() {
    run(&Scenario {
        name: "immune",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('i', c:IsImmuneToEffect(e))
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn summon_reason_and_status_getters() {
    run(&Scenario {
        name: "summon_getters",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('g', c:IsSummonLocation(LOCATION_HAND), c:IsSummonLocation(LOCATION_MZONE), c:IsSummonPlayer(tp), c:IsSummonPlayer(1 - tp))
    Debug.Message('d', c:IsDisabled(), c:GetReasonCard() == nil)
    Debug.Message('a', e:GetActiveType(), e:IsActiveType(TYPE_MONSTER), e:IsActiveType(TYPE_SPELL))
    c:CancelToGrave()
    c:CancelToGrave(false)
    c:CancelToGrave(true)
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn turn_set_position_and_discardable_checks() {
    run(&Scenario {
        name: "turnset_discard",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND + LOCATION_MZONE, 0)
    local tc = g:GetFirst()
    while tc do Debug.Message('t', tc:GetCode(), tc:IsCanTurnSet(), tc:IsCanChangePosition(), tc:IsDiscardable(), tc:IsDiscardable(REASON_EFFECT)) tc = g:GetNext() end
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0, SPELL_HAND, HAND_MONSTER],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn is_environment_checks_field_cards() {
    run(&Scenario {
        name: "environment",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local code = e:GetHandler():GetCode()
    Debug.Message('e', Duel.IsEnvironment(code), Duel.IsEnvironment(code, tp), Duel.IsEnvironment(code, 1 - tp))
    Debug.Message('e', Duel.IsEnvironment(code, tp, LOCATION_MZONE), Duel.IsEnvironment(code, tp, LOCATION_SZONE), Duel.IsEnvironment(1, PLAYER_ALL, LOCATION_MZONE))
    Debug.Message('e', Duel.IsEnvironment(code, 4))
    Debug.Message('x', Duel.IsEnvironment(code, PLAYER_ALL), Duel.IsEnvironment(code, nil), Duel.IsEnvironment(code, 3, LOCATION_MZONE))
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn ssetable_checks() {
    run(&Scenario {
        name: "ssetable",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local c = e:GetHandler()
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND + LOCATION_MZONE, 0)
    local tc = g:GetFirst()
    while tc do Debug.Message('s', tc:GetCode(), tc:IsSSetable(), tc:IsSSetable(true), tc:IsSSetable(false, 1 - tp)) tc = g:GetNext() end
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0, SPELL_HAND, HAND_MONSTER],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn duel_sset_sets_a_group_with_place_prompts() {
    let s2 = Card {
        team: 0,
        code: 0,
        location: 0x02,
        sequence: 1,
        position: 0x8,
    };
    let s3 = Card {
        team: 0,
        code: 0,
        location: 0x02,
        sequence: 2,
        position: 0x8,
    };
    run(&Scenario {
        name: "duel sset",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0)
    Debug.Message('hand', g:GetCount())
    local n = Duel.SSet(tp, g)
    Debug.Message('set', n, Duel.GetFieldGroupCount(tp, LOCATION_SZONE, 0))
    Debug.Message('again', Duel.SSet(tp, g), Duel.SSet(tp, Group.CreateGroup()))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, s2, s3],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            vec![0, 0x08, 3],
            vec![0, 0x08, 1],
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x32],
        activations: Some(3),
        draws: (0, 0),
    });
}

#[test]
fn create_token_makes_an_unplaced_card() {
    run(&Scenario {
        name: "create token",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetOperation(function(e, tp)
    local t = Duel.CreateToken(tp, 1)
    local t2 = Duel.CreateToken(1 - tp, 0)
    Debug.Message('t', t:GetCode(), t:GetOwner(), t:GetControler(), t:GetLocation(), t:IsType(TYPE_MONSTER), t:GetLevel())
    Debug.Message('t2', t2:GetCode(), t2:GetOwner(), t2:GetControler(), t2:GetLocation(), t2:GetType())
    Debug.Message('bad', Duel.CreateToken(5, 1), Duel.CreateToken(2, 1))
  end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(5), resp(-1), resp(-1)],
        expect: &[0x0b, 0x46],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn player_can_special_summon_monster_checks() {
    run(&Scenario {
        name: "can spsummon monster",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    Debug.Message('a', Duel.IsPlayerCanSpecialSummonMonster(tp, 1), Duel.IsPlayerCanSpecialSummonMonster(1 - tp, 1), Duel.IsPlayerCanSpecialSummonMonster(5, 1))
    Debug.Message('b', Duel.IsPlayerCanSpecialSummonMonster(tp, 99, {0x123, 0x45}, TYPE_MONSTER+TYPE_NORMAL, 1000, 500, 4, RACE_WARRIOR, ATTRIBUTE_LIGHT))
    Debug.Message('c', Duel.IsPlayerCanSpecialSummonMonster(tp, 99, 0x123, TYPE_MONSTER+TYPE_LINK, 1000, 0, 2, RACE_WARRIOR, ATTRIBUTE_LIGHT, POS_FACEDOWN_DEFENSE))
    Debug.Message('d', Duel.IsPlayerCanSpecialSummonMonster(tp, 99, nil, TYPE_MONSTER+TYPE_LINK, nil, nil, nil, nil, nil, POS_FACEUP_ATTACK, 1 - tp, SUMMON_TYPE_LINK))
    Debug.Message('e', Duel.IsPlayerCanSpecialSummonMonster(tp, 99, nil, nil, nil, nil, nil, nil, nil, 0))
    Debug.Message('f', Duel.IsPlayerCanSpecialSummonMonster(tp, 99, nil, TYPE_MONSTER+TYPE_TOKEN))
    return true
  end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn card_counters_are_permitted_limited_and_added() {
    run(&Scenario {
        name: "counters",
        script: "function s.initial_effect(c)
  c:EnableCounterPermit(0x1)
  c:SetCounterLimit(0x1, 3)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCountLimit(1)
  e:SetOperation(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('can', c:IsCanAddCounter(0x1, 2), c:IsCanAddCounter(0x1, 4), c:IsCanAddCounter(0x2, 1), c:IsCanAddCounter(0x2, 1, false, LOCATION_GRAVE), c:IsCanAddCounter(0x1, 0))
    Debug.Message('add', c:AddCounter(0x1, 2), c:GetCounter(0x1), c:AddCounter(0x1, 5), c:AddCounter(0x1, 5, true), c:GetCounter(0x1), c:AddCounter(0x2, 1), c:HasCounters())
    local t = c:GetAllCounters()
    Debug.Message('all', t[0x1], t[0x2])
    Debug.Message('canrm', c:IsCanRemoveCounter(tp, 0x1, 2, REASON_COST), c:IsCanRemoveCounter(tp, 0x1, 9, REASON_COST), c:IsCanRemoveCounter(tp, 0x5, 1, REASON_COST))
    Debug.Message('rm', c:RemoveCounter(tp, 0x1, 1, REASON_COST), c:GetCounter(0x1), c:RemoveCounter(tp, 0x1, 9, REASON_COST), c:GetCounter(0x1), c:RemoveCounter(tp, 0x5, 1, REASON_COST))
    Debug.Message('all', c:RemoveAllCounters(), c:HasCounters())
  end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x65, 0x66],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn pay_lp_cost_pays_and_refuses() {
    run(&Scenario {
        name: "pay lp cost",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCountLimit(1)
  e:SetCost(function(e, tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return Duel.CheckLPCost(tp, 1000) end
    Duel.PayLPCost(tp, 1000)
  end)
  e:SetOperation(function(e, tp)
    Debug.Message('lp', Duel.GetLP(tp))
    Duel.PayLPCost(tp, 9000)
    Debug.Message('lp after too much', Duel.GetLP(tp))
    Duel.PayLPCost(tp, 0)
    Duel.PayLPCost(5, 100)
  end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(5), resp(-1), resp(-1)],
        expect: &[0x0b, 0x64],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn player_flag_effects_register_count_and_reset() {
    run(&Scenario {
        name: "player flags",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetOperation(function(e, tp)
    Duel.RegisterFlagEffect(tp, 555, RESET_PHASE+PHASE_END, 0, 1, 7)
    Duel.RegisterFlagEffect(tp, 555, RESET_PHASE+PHASE_END, 0, 1, 9)
    Duel.RegisterFlagEffect(1 - tp, 555, 0, 0, 1)
    Debug.Message('flags', Duel.GetFlagEffect(tp, 555), Duel.GetFlagEffect(1 - tp, 555), Duel.GetFlagEffectLabel(tp, 555))
    Debug.Message('set', Duel.SetFlagEffectLabel(tp, 555, 3), Duel.SetFlagEffectLabel(tp, 556, 3), Duel.GetFlagEffectLabel(tp, 555))
    Duel.ResetFlagEffect(1 - tp, 555)
    Debug.Message('after', Duel.GetFlagEffect(tp, 555), Duel.GetFlagEffect(1 - tp, 555), Duel.GetFlagEffectLabel(1 - tp, 555))
  end)
  e:SetCondition(function(e, tp) return Duel.GetFlagEffect(tp, 555) == 0 end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1), resp(7), resp(-1), resp(7), resp(-1)],
        expect: &[0x0b, 0x46, 0x47, 0x48, 0x49, 0x4a],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn activity_counts_follow_summons() {
    run(&Scenario {
        name: "activity counts",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_HAND)
  e:SetCondition(function(e, tp)
    local a, b, c3, d, e5, f = Duel.GetActivityCount(tp, ACTIVITY_SUMMON, ACTIVITY_NORMALSUMMON, ACTIVITY_SPSUMMON, ACTIVITY_FLIPSUMMON, ACTIVITY_ATTACK, ACTIVITY_BATTLE_PHASE)
    local x, y = Duel.GetActivityCount(1 - tp, {ACTIVITY_SUMMON, ACTIVITY_ATTACK})
    return a == 1 and b == 1 and c3 == 0 and d == 0 and e5 == 0 and f == 0 and x == 0 and y == 0
  end)
  c:RegisterEffect(e)
end",
        cards: &[Card { team: 0, code: 0, location: 0x02, sequence: 0, position: 0x8 }, Card { team: 0, code: 0, location: 0x02, sequence: 1, position: 0x8 }],
        responses: &[resp(0), vec![0, 0x04, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(7)],
        expect: &[0x0b, 0x32],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn negate_summon_sends_a_normal_summoned_monster_to_the_grave() {
    run(&Scenario {
        name: "negate summon",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_SUMMON)
  e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    Debug.Message('summon', eg:GetCount(), ep)
    Duel.NegateSummon(eg)
  end)
  Duel.RegisterEffect(e1, 0)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_SUMMON_NEGATED)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('negated', eg:GetCount(), ep, r, rp) end)
  Duel.RegisterEffect(e2, 0)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_SUMMON_SUCCESS)
  e3:SetOperation(function() Debug.Message('success') end)
  Duel.RegisterEffect(e3, 0)
end",
        cards: &[Card { team: 0, code: 0, location: 0x02, sequence: 0, position: 0x8 }],
        responses: &[resp(0), vec![0, 0x04, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn rock_paper_scissors_repeats_ties_and_reports_the_winner() {
    run(&Scenario {
        name: "rps",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    Debug.Message('r1', Duel.RockPaperScissors(true))
    Debug.Message('r2', Duel.RockPaperScissors(false))
    Debug.Message('r3', Duel.RockPaperScissors(false))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(1),
            resp(1),
            resp(1),
            resp(2),
            resp(3),
            resp(3),
            resp(2),
            resp(1),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn return_to_field_brings_back_a_temporarily_banished_monster() {
    run(&Scenario {
        name: "return to field",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    Debug.Message('noret', Duel.ReturnToField(tc))
    Debug.Message('rm', Duel.Remove(tc, POS_FACEUP, REASON_EFFECT+REASON_TEMPORARY), tc:GetLocation(), tc:IsReason(REASON_TEMPORARY))
    Debug.Message('ret', Duel.ReturnToField(tc), tc:GetLocation(), tc:GetControler(), tc:GetSequence(), tc:GetPosition(), tc:IsReason(REASON_TEMPORARY))
    Debug.Message('again', Duel.ReturnToField(tc))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 0], resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn can_be_material_checks_without_restriction_effects() {
    run(&Scenario {
        name: "can be material",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local h = e:GetHandler()
    local tc = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local hd = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(Card.IsType, nil, TYPE_MONSTER):GetFirst()
    Debug.Message('fus', tc:IsCanBeFusionMaterial(), tc:IsCanBeFusionMaterial(h), tc:IsCanBeFusionMaterial(tc), hd:IsCanBeFusionMaterial(), hd:IsCanBeFusionMaterial(h))
    Debug.Message('syn', tc:IsCanBeSynchroMaterial(h), tc:IsCanBeSynchroMaterial(tc), h:IsCanBeSynchroMaterial(tc))
    Debug.Message('rit', tc:IsCanBeRitualMaterial(h), tc:IsCanBeRitualMaterial(tc), hd:IsCanBeRitualMaterial(h))
    Debug.Message('xyz', tc:IsCanBeXyzMaterial(h), tc:IsCanBeXyzMaterial(nil), tc:IsCanBeXyzMaterial(h, 1, REASON_EFFECT), tc:IsCanBeXyzMaterial(h, 1 - tp, REASON_EFFECT))
    Debug.Message('lnk', tc:IsCanBeLinkMaterial(h), tc:IsCanBeLinkMaterial(tc), tc:IsCanBeLinkMaterial())
    Debug.Message('gen', tc:IsCanBeMaterial(SUMMON_TYPE_FUSION, h), tc:IsCanBeMaterial(SUMMON_TYPE_XYZ, h), tc:IsCanBeMaterial(SUMMON_TYPE_SYNCHRO, h), tc:IsCanBeMaterial(SUMMON_TYPE_RITUAL, h), tc:IsCanBeMaterial(SUMMON_TYPE_LINK, h), tc:IsCanBeMaterial(SUMMON_TYPE_SPECIAL, h), tc:IsCanBeMaterial(SUMMON_TYPE_SPECIAL, tc))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 }, Card { team: 0, code: 1, location: 0x02, sequence: 1, position: 0x8 }],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn enter_bp_check_depends_on_the_turn() {
    run(&Scenario {
        name: "enter bp",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp) return Duel.IsAbleToEnterBP() end)
  e:SetOperation(function(e, tp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7), resp(-1), resp(7), resp(-1)],
        expect: &[0x0b],
        activations: Some(0),
        draws: (0, 0),
    });
}

#[test]
fn damage_and_recover_from_an_effect() {
    run(&Scenario {
        name: "damage recover",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetOperation(function(e, tp)
    Debug.Message('d', Duel.Damage(1 - tp, 1500, REASON_EFFECT), Duel.Damage(tp, 0, REASON_EFFECT), Duel.Damage(tp, -5, REASON_EFFECT))
    Debug.Message('r', Duel.Recover(tp, 700, REASON_EFFECT), Duel.GetLP(tp), Duel.GetLP(1 - tp))
    Duel.Damage(tp, 300, REASON_EFFECT, false, 1 - tp)
  end)
  c:RegisterEffect(e)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_DAMAGE)
  e2:SetOperation(function(e, tp, eg, ep, ev) Debug.Message('ev', ep, ev) end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x46, 0x5b, 0x5c],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn damage_modifying_player_effects_agree_with_the_oracle() {
    run(&Scenario {
        name: "damage modifiers",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetOperation(function(e, tp)
    local r = Effect.CreateEffect(e:GetHandler())
    r:SetType(EFFECT_TYPE_FIELD) r:SetCode(EFFECT_REFLECT_DAMAGE) r:SetProperty(EFFECT_FLAG_PLAYER_TARGET) r:SetTargetRange(1, 0)
    r:SetValue(function(e, re, val, r, rp, rc) return val == 1000 end)
    Duel.RegisterEffect(r, tp)
    local h = Effect.CreateEffect(e:GetHandler())
    h:SetType(EFFECT_TYPE_FIELD) h:SetCode(EFFECT_CHANGE_DAMAGE) h:SetProperty(EFFECT_FLAG_PLAYER_TARGET) h:SetTargetRange(0, 1)
    h:SetValue(function(e, re, val, r, rp) return val // 2 end)
    Duel.RegisterEffect(h, tp)
    local v = Effect.CreateEffect(e:GetHandler())
    v:SetType(EFFECT_TYPE_FIELD) v:SetCode(EFFECT_REVERSE_RECOVER) v:SetProperty(EFFECT_FLAG_PLAYER_TARGET) v:SetTargetRange(1, 0)
    v:SetValue(function(e, re, r, rp) return true end)
    Duel.RegisterEffect(v, tp)
    Debug.Message('a', Duel.Damage(tp, 1000, REASON_EFFECT), Duel.GetLP(tp), Duel.GetLP(1 - tp))
    Debug.Message('b', Duel.Damage(tp, 400, REASON_EFFECT), Duel.GetLP(tp), Duel.GetLP(1 - tp))
    Debug.Message('c', Duel.Recover(tp, 300, REASON_EFFECT), Duel.GetLP(tp), Duel.GetLP(1 - tp))
    Debug.Message('d', Duel.Damage(1 - tp, 600, REASON_EFFECT), Duel.GetLP(tp), Duel.GetLP(1 - tp))
  end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x46, 0x5b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn cannot_lose_lp_clamps_damage_and_blocks_the_win() {
    run(&Scenario {
        name: "cannot lose lp",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetOperation(function(e, tp)
    local r = Effect.CreateEffect(e:GetHandler())
    r:SetType(EFFECT_TYPE_FIELD) r:SetCode(EFFECT_CANNOT_LOSE_LP) r:SetProperty(EFFECT_FLAG_PLAYER_TARGET) r:SetTargetRange(1, 0)
    Duel.RegisterEffect(r, tp)
    Debug.Message('a', Duel.Damage(tp, 9000, REASON_EFFECT), Duel.GetLP(tp), Duel.GetLP(1 - tp))
    Debug.Message('b', Duel.Damage(1 - tp, 3000, REASON_EFFECT), Duel.GetLP(tp), Duel.GetLP(1 - tp))
  end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x46, 0x5b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn player_effect_queries_see_registered_flag_effects() {
    run(&Scenario {
        name: "player effects",
        script: "function s.initial_effect(c)
  local code = 0x10000000 + 555
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetCondition(function(e, tp) return Duel.IsPlayerAffectedByEffect(tp, code) == nil and Duel.GetPlayerEffect(tp, code) == nil end)
  e1:SetOperation(function(e, tp)
    Duel.RegisterFlagEffect(tp, 555, 0, 0, 1)
    Duel.RegisterFlagEffect(tp, 555, 0, 0, 1)
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_IGNITION) e2:SetRange(LOCATION_MZONE)
  e2:SetCondition(function(e, tp)
    return Duel.IsPlayerAffectedByEffect(tp, code) ~= nil and select('#', Duel.GetPlayerEffect(tp, code)) == 2
      and Duel.GetPlayerEffect(1 - tp, code) == nil and Duel.IsPlayerAffectedByEffect(3, code) == nil
  end)
  e2:SetOperation(function(e, tp) end)
  c:RegisterEffect(e2)
end",
        cards: &[MZONE0],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1), resp(7)],
        expect: &[0x0b, 0x46],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn battle_damage_raises_event_damage() {
    run(&Scenario {
        name: "battle damage event",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_DAMAGE)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    Debug.Message('dmg', ep, ev, r, rp, eg and eg:GetCount())
    Duel.Recover(ep, 1, REASON_EFFECT)
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0],
        responses: &[
            resp(7),
            resp(-1),
            resp(7),
            resp(-1),
            resp(6),
            resp(-1),
            resp(1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x5b, 0x5c],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn battle_damage_event_reaches_global_and_single_listeners() {
    run(&Scenario {
        name: "battle damage event listeners",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_BATTLE_DAMAGE)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    Debug.Message('bdmg global', ep, ev, r, rp, eg and eg:GetCount())
  end)
  Duel.RegisterEffect(e2, 0)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_F) e1:SetCode(EVENT_BATTLE_DAMAGE)
  e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('bdmg single', tp, ep, ev, rp) end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x5b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn a_forced_trigger_on_attack_announce_chains_and_resolves() {
    run(&Scenario {
        name: "attack announce trigger",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_F) e1:SetCode(EVENT_ATTACK_ANNOUNCE)
  e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('announce trigger', tp, ep, ev, rp, eg and eg:GetCount()) end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x5b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn release_and_toss_coin_events_reach_global_listeners() {
    run(&Scenario {
        name: "release and coin events",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_RELEASE)
  e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('release event', eg:GetCount(), ep, ev, r, rp) end)
  Duel.RegisterEffect(e1, 0)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_TOSS_COIN)
  e3:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('coin event', ep, ev, rp) end)
  Duel.RegisterEffect(e3, 0)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(0, LOCATION_MZONE, 0):GetFirst()
    Debug.Message('release', Duel.Release(tc, REASON_EFFECT))
    Debug.Message('coin', Duel.TossCoin(0, 1))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn battle_start_event_reaches_global_and_single_listeners() {
    run(&Scenario {
        name: "battle start event",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_BATTLE_START)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('bstart global', ep, ev, r, rp, eg and eg:GetCount(), Duel.GetCurrentPhase()) end)
  Duel.RegisterEffect(e2, 0)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_F) e1:SetCode(EVENT_BATTLE_START)
  e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('bstart single', tp, ep, ev, rp) end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x5b],
        activations: None, draws: (0, 0),
    });
}

fn battle_damage_variant(name: &'static str, setup: &str, opp_position: u32) {
    battle_damage_variant_ex(name, setup, opp_position, false, &[0x0b, 0x5b]);
}

fn battle_damage_variant_ex(
    name: &'static str,
    setup: &str,
    opp_position: u32,
    direct: bool,
    expect: &'static [u8],
) {
    let script: &'static str = Box::leak(
        format!(
            "function s.initial_effect(c)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_DAMAGE)
  e0:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('damage', ep, ev, r) end)
  Duel.RegisterEffect(e0, 0)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local mine = Duel.GetFieldCard(0, LOCATION_MZONE, 0)
    local second = Duel.GetFieldCard(1, LOCATION_MZONE, 1)
    local function add(card, code, value)
      local ef = Effect.CreateEffect(card)
      ef:SetType(EFFECT_TYPE_SINGLE) ef:SetCode(code)
      if value ~= nil then ef:SetValue(value) end
      card:RegisterEffect(ef)
      return ef
    end
    {setup}
  end)
  Duel.RegisterEffect(e1, 0)
end"
        )
        .into_boxed_str(),
    );
    let (cards, responses): (&[Card], Vec<Vec<u8>>) = if direct {
        (
            &[MZONE0],
            vec![
                resp(7),
                resp(-1),
                resp(7),
                resp(-1),
                resp(6),
                resp(-1),
                resp(1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
        )
    } else {
        let cards: &'static [Card] = Box::leak(
            vec![
                MZONE0,
                Card {
                    team: 1,
                    code: 1,
                    location: 0x04,
                    sequence: 0,
                    position: opp_position,
                },
                Card {
                    team: 1,
                    code: 1,
                    location: 0x04,
                    sequence: 1,
                    position: opp_position,
                },
            ]
            .into_boxed_slice(),
        );
        (
            cards,
            vec![
                resp(7),
                resp(-1),
                resp(7),
                resp(-1),
                resp(6),
                resp(-1),
                resp(1),
                vec![2, 0, 0, 0, 1, 0, 0, 0, 0],
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
        )
    };
    run(&Scenario {
        name,
        script,
        cards,
        responses: &responses,
        expect,
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn battle_damage_modifiers_agree_with_the_oracle() {
    // pierce through a defense position monster, plain and doubled
    battle_damage_variant("pierce", "add(mine, EFFECT_PIERCE)", 0x4);
    battle_damage_variant(
        "pierce double",
        "add(mine, EFFECT_PIERCE, DOUBLE_DAMAGE)",
        0x4,
    );
    // direct attacks: the damage modifiers on the attacker and on the players
    let d = |name: &'static str, setup: &str| {
        battle_damage_variant_ex(name, setup, 0x1, true, &[0x0b, 0x5b])
    };
    d(
        "half damage",
        "add(mine, EFFECT_CHANGE_BATTLE_DAMAGE, function(e, p, c) return HALF_DAMAGE end)",
    );
    d("set damage", "add(mine, EFFECT_CHANGE_BATTLE_DAMAGE, function(e, p, c) Debug.Message('chg', p, c:GetCode()) return 300 end)");
    d("both", "add(mine, EFFECT_BOTH_BATTLE_DAMAGE)");
    d("battle stat", "add(mine, EFFECT_CHANGE_BATTLE_STAT, 5000)");
    d("reflect", "add(mine, EFFECT_REFLECT_BATTLE_DAMAGE, 1)");
    d("also", "add(mine, EFFECT_ALSO_BATTLE_DAMAGE, 1)");
    battle_damage_variant_ex(
        "no damage",
        "add(mine, EFFECT_NO_BATTLE_DAMAGE)",
        0x1,
        true,
        &[0x0b],
    );
    battle_damage_variant_ex("avoid player", "local pe = Effect.CreateEffect(mine) pe:SetType(EFFECT_TYPE_FIELD) pe:SetCode(EFFECT_AVOID_BATTLE_DAMAGE) pe:SetProperty(EFFECT_FLAG_PLAYER_TARGET) pe:SetTargetRange(0, 1) pe:SetValue(1) Duel.RegisterEffect(pe, 0)", 0x1, true, &[0x0b]);
}

#[test]
fn battle_damage_that_becomes_effect_damage_and_the_pre_damage_event() {
    let listener = "local pe = Effect.CreateEffect(mine) pe:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) pe:SetCode(EVENT_PRE_BATTLE_DAMAGE)
    pe:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('pre', tp, ep, ev, r, rp, eg and eg:GetCount()) end) Duel.RegisterEffect(pe, 0)
    local se = Effect.CreateEffect(mine) se:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS) se:SetCode(EVENT_PRE_BATTLE_DAMAGE)
    se:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('pre single', tp, ep, ev, r, rp) end) mine:RegisterEffect(se)
    ";
    let d = |name: &'static str, setup: &str| {
        battle_damage_variant_ex(name, setup, 0x1, true, &[0x0b, 0x5b])
    };
    d(
        "pre damage",
        &format!("{listener}add(mine, EFFECT_CHANGE_BATTLE_DAMAGE, 300)"),
    );
    d("to effect", "add(mine, EFFECT_BATTLE_DAMAGE_TO_EFFECT)");
    d(
        "to effect listener",
        &format!("{listener}add(mine, EFFECT_BATTLE_DAMAGE_TO_EFFECT)"),
    );
    battle_damage_variant_ex("to effect reverse", "add(mine, EFFECT_BATTLE_DAMAGE_TO_EFFECT) local pe = Effect.CreateEffect(mine) pe:SetType(EFFECT_TYPE_FIELD) pe:SetCode(EFFECT_REVERSE_DAMAGE) pe:SetProperty(EFFECT_FLAG_PLAYER_TARGET) pe:SetTargetRange(0, 1) pe:SetValue(1) Duel.RegisterEffect(pe, 0)", 0x1, true, &[0x0b, 0x5c]);
    battle_damage_variant_ex("to effect monster", &format!("{listener}add(mine, EFFECT_CHANGE_BATTLE_STAT, 5000) add(mine, EFFECT_BATTLE_DAMAGE_TO_EFFECT)"), 0x1, false, &[0x0b, 0x5b]);
}

#[test]
fn change_position_events_reach_their_listeners() {
    run(&Scenario {
        name: "change pos events",
        script: "function s.initial_effect(c)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_CHANGE_POS)
  e3:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('changepos', eg:GetCount(), r, rp) end)
  Duel.RegisterEffect(e3, 0)
  local e4 = Effect.CreateEffect(c)
  e4:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_F) e4:SetCode(EVENT_CHANGE_POS)
  e4:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('changepos single', tp, ep, ev, rp) end)
  c:RegisterEffect(e4)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(0, LOCATION_MZONE, 0):GetFirst()
    Debug.Message('pos', Duel.ChangePosition(tc, POS_FACEUP_DEFENSE))
    Debug.Message('grave', Duel.SendtoGrave(tc, REASON_EFFECT))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn attack_bookkeeping_getters_after_a_direct_attack() {
    run(&Scenario {
        name: "attack bookkeeping direct",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_DAMAGE)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    local a = Duel.GetAttacker()
    Debug.Message('bk', a:GetAttackedCount(), a:GetAttackAnnouncedCount(), a:IsDirectAttacked(), a:GetAttackedGroupCount(), a:GetAttackedGroup():GetCount(), a:GetBattledGroupCount(), a:GetBattledGroup():GetCount(), Duel.GetBattledCount(0), Duel.GetBattledCount(1), Duel.GetBattledCount(2))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x5b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn battle_damage_and_flag_natives_during_a_direct_attack() {
    run(&Scenario {
        name: "battle flags direct",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_DAMAGE)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    Debug.Message('bf', Duel.IsAttackCostPaid(), Duel.IsDamageCalculated(), Duel.GetBattleDamage(0), Duel.GetBattleDamage(1), Duel.GetBattleDamage(2))
    Duel.ChangeBattleDamage(0, 7)
    Duel.ChangeBattleDamage(1, 5, false)
    Duel.AttackCostPaid()
    Debug.Message('bf2', Duel.IsAttackCostPaid(), Duel.GetBattleDamage(0), Duel.GetBattleDamage(1))
    local a = Duel.GetAttacker()
    Debug.Message('bk', a:GetAttackedCount(), a:GetAttackAnnouncedCount(), a:IsDirectAttacked(), a:GetAttackedGroupCount(), a:GetAttackedGroup():GetCount(), a:GetBattledGroupCount(), a:GetBattledGroup():GetCount(), Duel.GetBattledCount(0), Duel.GetBattledCount(1), Duel.GetBattledCount(2))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x5b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn negate_attack_cancels_a_direct_attack() {
    run(&Scenario {
        name: "negate attack",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_ATTACK_ANNOUNCE)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    Debug.Message('neg', Duel.NegateAttack(), Duel.NegateAttack())
  end)
  Duel.RegisterEffect(e2, 0)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_ATTACK_DISABLED)
  e3:SetOperation(function() Debug.Message('disabled') end)
  Duel.RegisterEffect(e3, 0)
end",
        cards: &[MZONE0],
        responses: &[
            resp(7),
            resp(-1),
            resp(7),
            resp(-1),
            resp(6),
            resp(-1),
            resp(1),
            resp(-1),
            resp(-1),
            resp(2),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn can_be_disabled_and_battle_target_checks() {
    run(&Scenario {
        name: "can be disabled",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local tc = e:GetHandler()
    Debug.Message('dis', tc:IsCanBeDisabledByEffect(e, true), tc:IsCanBeDisabledByEffect(e, false), tc:IsCanBeDisabledByEffect(e))
    Debug.Message('bt', tc:IsCanBeBattleTarget(tc), tc:GetLeaveFieldDest())
    return false
  end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(0), draws: (0, 0),
    });
}

#[test]
fn attack_replays_when_the_defender_gets_a_new_monster() {
    run(&Scenario {
        name: "attack replay",
        script: "local done = false
function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_ATTACK_ANNOUNCE)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    Debug.Message('announce', Duel.GetAttackTarget() == nil)
    if done then return end
    done = true
    local g = Duel.GetFieldGroup(1, LOCATION_HAND, 0)
    Debug.Message('ss', Duel.SpecialSummon(g, 0, 1, 1, false, false, POS_FACEUP_ATTACK))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[
            MZONE0,
            Card {
                team: 1,
                code: 1,
                location: 0x02,
                sequence: 0,
                position: 0x8,
            },
        ],
        responses: &[
            resp(7),
            resp(-1),
            resp(7),
            resp(-1),
            resp(6),
            resp(-1),
            resp(1),
            vec![1, 0x04, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(1),
            vec![2, 0, 0, 0, 1, 0, 0, 0, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn must_attack_replays_without_asking() {
    run(&Scenario {
        name: "must attack replay",
        script: "local done = false
function s.initial_effect(c)
  local em = Effect.CreateEffect(c)
  em:SetType(EFFECT_TYPE_SINGLE) em:SetCode(EFFECT_MUST_ATTACK)
  c:RegisterEffect(em)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_ATTACK_ANNOUNCE)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    Debug.Message('announce', Duel.GetAttackTarget() == nil)
    if done then return end
    done = true
    local g = Duel.GetFieldGroup(1, LOCATION_HAND, 0)
    Debug.Message('ss', Duel.SpecialSummon(g, 0, 1, 1, false, false, POS_FACEUP_ATTACK))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[
            MZONE0,
            Card {
                team: 1,
                code: 1,
                location: 0x02,
                sequence: 0,
                position: 0x8,
            },
        ],
        responses: &[
            resp(7),
            resp(-1),
            resp(7),
            resp(-1),
            resp(6),
            resp(-1),
            resp(1),
            vec![1, 0x04, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            vec![2, 0, 0, 0, 1, 0, 0, 0, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn change_attack_target_redirects_the_attack() {
    run(&Scenario {
        name: "change attack target",
        script: "local done = false
function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_ATTACK_ANNOUNCE)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    if done then return end
    done = true
    local g = Duel.GetFieldGroup(1, LOCATION_MZONE, 0)
    local old = Duel.GetAttackTarget()
    local other = g:Filter(function(c) return c ~= old end, nil):GetFirst()
    Debug.Message('change', old:GetSequence(), Duel.ChangeAttackTarget(other), Duel.GetAttackTarget():GetSequence(), Duel.ChangeAttackTarget(Duel.GetAttacker()))
  end)
  Duel.RegisterEffect(e2, 0)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_BE_BATTLE_TARGET)
  e3:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('bbt', eg:GetFirst():GetSequence(), ep, r) end)
  Duel.RegisterEffect(e3, 0)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }, Card { team: 1, code: 1, location: 0x04, sequence: 1, position: 0x1 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn change_attacker_swaps_the_attacking_monster() {
    run(&Scenario {
        name: "change attacker",
        script: "local done = false
function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_ATTACK_ANNOUNCE)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    if done then return end
    done = true
    local old = Duel.GetAttacker()
    local other = Duel.GetFieldGroup(0, LOCATION_MZONE, 0):Filter(function(c) return c ~= old end, nil):GetFirst()
    Debug.Message('before', old:GetSequence(), old:GetAttackAnnouncedCount(), other:GetAttackAnnouncedCount())
    Duel.ChangeAttacker(other)
    Duel.ChangeAttacker(other)
    Debug.Message('after', Duel.GetAttacker():GetSequence(), old:GetAttackAnnouncedCount(), other:GetAttackAnnouncedCount())
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, Card { team: 0, code: 1, location: 0x04, sequence: 1, position: 0x1 }, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn chain_attack_lets_the_attacker_attack_again() {
    run(&Scenario {
        name: "chain attack",
        script: "local done = false
function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_BATTLED)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    if done then return end
    done = true
    local a = Duel.GetAttacker()
    Debug.Message('can', a:CanChainAttack(), a:CanChainAttack(0), a:CanChainAttack(1, true))
    Duel.ChainAttack()
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[
            MZONE0,
            Card {
                team: 1,
                code: 1,
                location: 0x04,
                sequence: 0,
                position: 0x1,
            },
            Card {
                team: 1,
                code: 1,
                location: 0x04,
                sequence: 1,
                position: 0x1,
            },
        ],
        responses: &[
            resp(7),
            resp(-1),
            resp(7),
            resp(-1),
            resp(6),
            resp(-1),
            resp(1),
            vec![2, 0, 0, 0, 1, 0, 0, 0, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn set_sp_summon_once_blocks_a_second_summon_with_the_same_code() {
    run(&Scenario {
        name: "spsummon once",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(Card.IsType, nil, TYPE_MONSTER)
    local a, b = g:GetFirst(), g:GetNext()
    a:SetSPSummonOnce(77) b:SetSPSummonOnce(77)
    Debug.Message('before', a:IsCanBeSpecialSummoned(e, 0, tp, false, false), b:IsCanBeSpecialSummoned(e, 0, tp, false, false))
    Debug.Message('ss', Duel.SpecialSummon(a, 0, tp, tp, false, false, POS_FACEUP_ATTACK))
    Debug.Message('after', b:IsCanBeSpecialSummoned(e, 0, tp, false, false), Duel.SpecialSummon(b, 0, tp, tp, false, false, POS_FACEUP_ATTACK))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, Card { team: 0, code: 1, location: 0x02, sequence: 1, position: 0x8 }, Card { team: 0, code: 1, location: 0x02, sequence: 2, position: 0x8 }],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 0], resp(-1), resp(-1)],
        expect: &[0x0b, 0x3e, 0x3f],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn setcode_and_cover_read_and_write_printed_values() {
    run(&Scenario {
        name: "setcode cover",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local tc = e:GetHandler()
    Debug.Message('sc0', select('#', tc:Setcode()))
    tc:Setcode({0x8, 0x3008, 0x8, 0x1})
    Debug.Message('sc1', tc:Setcode())
    tc:Setcode(0x77)
    Debug.Message('sc2', tc:Setcode(), tc:IsOriginalSetCard(0x77))
    Debug.Message('cv0', tc:Cover())
    tc:Cover(1234)
    Debug.Message('cv1', tc:Cover())
    return false
  end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(0),
        draws: (0, 0),
    });
}

#[test]
fn get_attackable_target_lists_defenders_or_allows_a_direct_attack() {
    run(&Scenario {
        name: "attackable target",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local g, d = e:GetHandler():GetAttackableTarget()
    Debug.Message('att', g:GetCount(), d)
    return false
  end)
  c:RegisterEffect(e)
end",
        cards: &[
            MZONE0,
            Card {
                team: 1,
                code: 1,
                location: 0x04,
                sequence: 0,
                position: 0x1,
            },
            Card {
                team: 1,
                code: 1,
                location: 0x04,
                sequence: 1,
                position: 0x1,
            },
        ],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(0),
        draws: (0, 0),
    });
}

#[test]
fn self_destroy_effect_destroys_the_card_when_its_condition_holds() {
    run(&Scenario {
        name: "self destroy",
        script: "local armed = false
function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE) e:SetCode(EFFECT_SELF_DESTROY) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e) return armed end)
  c:RegisterEffect(e)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e) armed = true end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_DESTROYED)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('destroyed', eg:GetCount(), r, rp, re ~= nil and re:GetCode()) end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1), resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn self_to_grave_effect_sends_the_card_to_the_graveyard_when_its_condition_holds() {
    run(&Scenario {
        name: "self tograve",
        script: "local armed = false
function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE) e:SetCode(EFFECT_SELF_TOGRAVE) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e) return armed end)
  c:RegisterEffect(e)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e) armed = true end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_TO_GRAVE)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('tograve', eg:GetCount(), r, rp, re ~= nil and re:GetCode()) end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1), resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn unique_on_field_destroys_all_but_one_copy() {
    run(&Scenario {
        name: "unique on field",
        script: "function s.initial_effect(c)
  c:SetUniqueOnField(1, 0, c:GetOriginalCode())
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_DESTROYED)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('destroyed', eg:GetCount(), eg:GetFirst():GetSequence(), r, rp) end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, MZONE1],
        responses: &[resp(7), resp(-1), resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn assume_property_overrides_getters_until_reset() {
    run(&Scenario {
        name: "assume property",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local tc = e:GetHandler()
    Debug.Message('before', tc:GetCode(), tc:GetType(), tc:GetAttack(), tc:GetDefense(), tc:GetLevel(), tc:GetAttribute(), tc:GetRace())
    tc:AssumeProperty(1, 12345) tc:AssumeProperty(2, 0x21) tc:AssumeProperty(3, 7) tc:AssumeProperty(5, 0x10)
    tc:AssumeProperty(6, 0x2) tc:AssumeProperty(7, 2500) tc:AssumeProperty(8, 1800)
    Debug.Message('assumed', tc:GetCode(), tc:GetType(), tc:GetAttack(), tc:GetDefense(), tc:GetLevel(), tc:GetAttribute(), tc:GetRace())
    Duel.AssumeReset()
    Debug.Message('after', tc:GetCode(), tc:GetType(), tc:GetAttack(), tc:GetDefense(), tc:GetLevel(), tc:GetAttribute(), tc:GetRace())
    return false
  end)
  c:RegisterEffect(e)
end",
        cards: &[Card { team: 0, code: 0, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(0), draws: (0, 0),
    });
}

#[test]
fn debug_helpers_set_summon_info_counters_and_messages() {
    run(&Scenario {
        name: "debug helpers",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local tc = e:GetHandler()
    Debug.PreSummon(tc, SUMMON_TYPE_SPECIAL + 5, LOCATION_HAND, 2)
    Debug.PreAddCounter(tc, 0x1, 3)
    Debug.PreAddCounter(tc, 0x1002, 2)
    Debug.ShowHint('a hint')
    Debug.SetAIName('robot')
    Debug.Message('info', tc:GetSummonType(), tc:GetSummonLocation(), tc:GetCounter(0x1), tc:GetCounter(0x2))
    return false
  end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(0), draws: (0, 0),
    });
}

#[test]
fn only_be_attacked_limits_the_attack_targets() {
    run(&Scenario {
        name: "only be attacked",
        script: "function s.initial_effect(c)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_ATTACK_ANNOUNCE)
  e0:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    Debug.Message('announce', Duel.GetAttackTarget():GetSequence())
  end)
  Duel.RegisterEffect(e0, 0)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local second = Duel.GetFieldCard(1, LOCATION_MZONE, 1)
    local ea = Effect.CreateEffect(second)
    ea:SetType(EFFECT_TYPE_SINGLE) ea:SetCode(EFFECT_ONLY_BE_ATTACKED)
    second:RegisterEffect(ea)
    local g2, d = Duel.GetFieldCard(0, LOCATION_MZONE, 0):GetAttackableTarget()
    Debug.Message('targets', g2:GetCount(), d, g2:GetFirst():GetSequence())
  end)
  Duel.RegisterEffect(e1, 0)
end",
        cards: &[
            MZONE0,
            Card {
                team: 1,
                code: 1,
                location: 0x04,
                sequence: 0,
                position: 0x1,
            },
            Card {
                team: 1,
                code: 1,
                location: 0x04,
                sequence: 1,
                position: 0x1,
            },
        ],
        responses: &[
            resp(7),
            resp(-1),
            resp(7),
            resp(-1),
            resp(6),
            resp(-1),
            resp(1),
            vec![2, 0, 0, 0, 1, 0, 0, 0, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn extra_attack_allows_a_second_attack_declaration() {
    run(&Scenario {
        name: "extra attack",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local mine = Duel.GetFieldCard(0, LOCATION_MZONE, 0)
    local ea = Effect.CreateEffect(mine)
    ea:SetType(EFFECT_TYPE_SINGLE) ea:SetCode(EFFECT_EXTRA_ATTACK) ea:SetValue(1)
    mine:RegisterEffect(ea)
  end)
  Duel.RegisterEffect(e1, 0)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_ATTACK_ANNOUNCE)
  e0:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    local a = Duel.GetAttacker()
    local g, d = a:GetAttackableTarget()
    Debug.Message('announce', Duel.GetAttackTarget():GetSequence(), a:GetAttackAnnouncedCount(), g:GetCount(), d, a:IsHasEffect(EFFECT_EXTRA_ATTACK) ~= nil)
  end)
  Duel.RegisterEffect(e0, 0)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x4 }, Card { team: 1, code: 1, location: 0x04, sequence: 1, position: 0x4 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn attack_restriction_effects_change_the_attackable_targets() {
    run(&Scenario {
        name: "attack restrictions",
        script: "local function show(tag, a)
  local g, d = a:GetAttackableTarget()
  local t = {}
  local tc = g:GetFirst()
  while tc do t[#t + 1] = tc:GetSequence() tc = g:GetNext() end
  Debug.Message(tag, g:GetCount(), d, table.concat(t, ','))
end
local function add(c, code, value, valuefn)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE) e:SetCode(code)
  if value then e:SetValue(value) end
  c:RegisterEffect(e)
  return e
end
function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local mine = Duel.GetFieldCard(0, LOCATION_MZONE, 0)
    local o0, o1 = Duel.GetFieldCard(1, LOCATION_MZONE, 0), Duel.GetFieldCard(1, LOCATION_MZONE, 1)
    show('plain', mine)
    local d = add(mine, EFFECT_DIRECT_ATTACK)
    show('direct', mine)
    d:Reset()
    local cd = add(mine, EFFECT_CANNOT_DIRECT_ATTACK)
    show('cannot direct', mine)
    cd:Reset()
    local cb = add(o0, EFFECT_CANNOT_BE_BATTLE_TARGET, 1)
    show('cannot be target', mine)
    cb:Reset()
    local m = add(mine, EFFECT_MUST_ATTACK_MONSTER, function(e, c) return c == o1 end)
    show('must attack', mine)
    m:Reset()
    local oa = add(mine, EFFECT_ONLY_ATTACK_MONSTER, function(e, c) return c == o0 end)
    show('only attack', mine)
    oa:Reset()
    local ig = add(o1, EFFECT_IGNORE_BATTLE_TARGET, 1)
    show('ignore', mine)
  end)
  Duel.RegisterEffect(e1, 0)
end",
        cards: &[
            MZONE0,
            Card {
                team: 1,
                code: 1,
                location: 0x04,
                sequence: 0,
                position: 0x1,
            },
            Card {
                team: 1,
                code: 1,
                location: 0x04,
                sequence: 1,
                position: 0x1,
            },
        ],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn field_battle_target_restrictions_change_the_attackable_targets() {
    run(&Scenario {
        name: "field attack restrictions",
        script: "local function show(tag, a)
  local g, d = a:GetAttackableTarget()
  local t = {}
  local tc = g:GetFirst()
  while tc do t[#t + 1] = tc:GetSequence() tc = g:GetNext() end
  Debug.Message(tag, g:GetCount(), d, table.concat(t, ','))
end
local function add(c, code, value, tr)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_FIELD) e:SetCode(code) e:SetRange(LOCATION_MZONE)
  e:SetTargetRange(tr[1], tr[2])
  e:SetValue(value)
  c:RegisterEffect(e)
  return e
end
function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local mine = Duel.GetFieldCard(0, LOCATION_MZONE, 0)
    local o0 = Duel.GetFieldCard(1, LOCATION_MZONE, 0)
    show('plain', mine)
    local cb = add(o0, EFFECT_CANNOT_BE_BATTLE_TARGET, function(e, a) Debug.Message('cbt', a:GetSequence()) return true end, {0, LOCATION_MZONE})
    show('cannot be target', mine)
    cb:Reset()
    show('reset', mine)
    local cs = add(mine, EFFECT_CANNOT_SELECT_BATTLE_TARGET, function(e, c) Debug.Message('csbt', c:GetSequence()) return c:GetSequence() == 1 end, {LOCATION_MZONE, 0})
    show('cannot select', mine)
  end)
  Duel.RegisterEffect(e1, 0)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }, Card { team: 1, code: 1, location: 0x04, sequence: 1, position: 0x1 }],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn first_attack_and_must_attack_restrict_the_battle_command() {
    run(&Scenario {
        name: "first attack",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local second = Duel.GetFieldCard(0, LOCATION_MZONE, 1)
    local ea = Effect.CreateEffect(second)
    ea:SetType(EFFECT_TYPE_SINGLE) ea:SetCode(EFFECT_FIRST_ATTACK)
    second:RegisterEffect(ea)
    local eb = Effect.CreateEffect(second)
    eb:SetType(EFFECT_TYPE_SINGLE) eb:SetCode(EFFECT_MUST_ATTACK)
    second:RegisterEffect(eb)
  end)
  Duel.RegisterEffect(e1, 0)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_ATTACK_ANNOUNCE)
  e0:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    Debug.Message('announce', Duel.GetAttacker():GetSequence(), Duel.GetAttackTarget():GetSequence())
  end)
  Duel.RegisterEffect(e0, 0)
end",
        cards: &[MZONE0, Card { team: 0, code: 1, location: 0x04, sequence: 1, position: 0x1 }, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x4 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x0a],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn skip_main_phase_effects_jump_to_the_next_phase() {
    run(&Scenario {
        name: "skip main",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    for _, code in ipairs({EFFECT_SKIP_M1, EFFECT_SKIP_M2}) do
      local ea = Effect.CreateEffect(e:GetHandler())
      ea:SetType(EFFECT_TYPE_FIELD) ea:SetCode(code)
      ea:SetProperty(EFFECT_FLAG_PLAYER_TARGET) ea:SetTargetRange(1, 0)
      Duel.RegisterEffect(ea, 0)
    end
  end)
  Duel.RegisterEffect(e1, 0)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_PHASE_START+PHASE_BATTLE_START)
  e0:SetOperation(function(e, tp) Debug.Message('battle start', Duel.GetTurnCount()) end)
  Duel.RegisterEffect(e0, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(7), resp(-1), resp(0)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn attack_cost_is_paid_when_an_attack_is_declared() {
    run(&Scenario {
        name: "attack cost",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local ea = Effect.CreateEffect(e:GetHandler())
    ea:SetType(EFFECT_TYPE_FIELD) ea:SetCode(EFFECT_ATTACK_COST)
    ea:SetProperty(EFFECT_FLAG_PLAYER_TARGET) ea:SetTargetRange(1, 0)
    ea:SetCost(function(e, c, tp) Debug.Message('cost check', c:GetSequence(), tp) return Duel.GetLP(tp) > 1000 end)
    ea:SetOperation(function(e, tp) Debug.Message('cost paid', Duel.GetLP(tp)) Duel.PayLPCost(tp, 500) Duel.AttackCostPaid() end)
    Duel.RegisterEffect(ea, 0)
  end)
  Duel.RegisterEffect(e1, 0)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_ATTACK_ANNOUNCE)
  e0:SetOperation(function(e, tp) Debug.Message('announce', Duel.GetLP(tp), Duel.IsAttackCostPaid()) end)
  Duel.RegisterEffect(e0, 0)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x4 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x0a],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn several_attack_costs_are_sorted_then_paid() {
    run(&Scenario {
        name: "attack costs sorted",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local ea = Effect.CreateEffect(e:GetHandler())
    ea:SetType(EFFECT_TYPE_FIELD) ea:SetCode(EFFECT_ATTACK_COST)
    ea:SetProperty(EFFECT_FLAG_PLAYER_TARGET) ea:SetTargetRange(1, 0)
    ea:SetCost(function(e, c, tp) Debug.Message('cost check', c:GetSequence(), tp) return Duel.GetLP(tp) > 1000 end)
    ea:SetOperation(function(e, tp) Debug.Message('cost paid', Duel.GetLP(tp)) Duel.PayLPCost(tp, 500) Duel.AttackCostPaid() end)
    Duel.RegisterEffect(ea, 0)
    local eb = Effect.CreateEffect(e:GetHandler())
    eb:SetType(EFFECT_TYPE_FIELD) eb:SetCode(EFFECT_ATTACK_COST)
    eb:SetProperty(EFFECT_FLAG_PLAYER_TARGET) eb:SetTargetRange(1, 0)
    eb:SetOperation(function(e, tp) Debug.Message('cost two', Duel.GetLP(tp)) Duel.PayLPCost(tp, 300) Duel.AttackCostPaid() end)
    Duel.RegisterEffect(eb, 0)
  end)
  Duel.RegisterEffect(e1, 0)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_ATTACK_ANNOUNCE)
  e0:SetOperation(function(e, tp) Debug.Message('announce', Duel.GetLP(tp), Duel.IsAttackCostPaid()) end)
  Duel.RegisterEffect(e0, 0)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x4 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![1, 0], vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x0a],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn pre_damage_calculate_is_raised_before_the_damage_is_applied() {
    run(&Scenario {
        name: "pre damage calculate",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_PRE_DAMAGE_CALCULATE)
  e1:SetOperation(function(e, tp) Debug.Message('single pre', e:GetHandler():GetSequence(), Duel.GetBattleDamage(0), Duel.GetBattleDamage(1)) end)
  c:RegisterEffect(e1)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_PRE_DAMAGE_CALCULATE)
  e0:SetOperation(function(e, tp) Debug.Message('field pre', Duel.GetLP(0), Duel.GetLP(1), Duel.GetBattleDamage(1), Duel.GetAttacker():GetSequence()) end)
  Duel.RegisterEffect(e0, 0)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x4 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x0a],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn debug_add_card_places_cards_in_zones() {
    run(&Scenario {
        name: "debug add card",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local a = Debug.AddCard(1, 0, 0, LOCATION_MZONE, 2, POS_FACEUP_ATTACK, true)
    local b = Debug.AddCard(1, 1, 0, LOCATION_HAND, 0, POS_FACEDOWN)
    local d = Debug.AddCard(1, 0, 1, LOCATION_GRAVE, 0, POS_FACEUP)
    local x = Debug.AddCard(1, 0, 1, LOCATION_EXTRA, 0, POS_FACEUP)
    local dup = nil
    local bad = Debug.AddCard(1, 2, 0, LOCATION_MZONE, 3, POS_FACEUP_ATTACK)
    Debug.Message('added', a:GetLocation(), a:GetSequence(), a:GetPosition(), a:IsStatus(STATUS_PROC_COMPLETE), a:GetOwner(), a:GetControler())
    Debug.Message('hand', b:GetLocation(), b:GetPosition(), b:GetOwner(), b:GetControler(), b:IsStatus(STATUS_PROC_COMPLETE))
    Debug.Message('grave', d:GetLocation(), d:GetControler(), d:GetPosition())
    Debug.Message('extra', x:GetLocation(), x:GetPosition())
    Debug.Message('rest', dup == nil, bad == nil, Duel.GetFieldGroupCount(0, LOCATION_MZONE, 0), Duel.GetFieldGroupCount(0, LOCATION_HAND, 0))
  end)
  Duel.RegisterEffect(e1, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn debug_pre_equip_and_pre_set_target_link_cards() {
    run(&Scenario {
        name: "pre equip",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local m = Duel.GetFieldCard(0, LOCATION_MZONE, 0)
    local q = Debug.AddCard(1, 0, 0, LOCATION_SZONE, 0, POS_FACEUP)
    local d = Debug.AddCard(1, 0, 0, LOCATION_MZONE, 3, POS_FACEDOWN_DEFENSE)
    local h = Debug.AddCard(1, 0, 0, LOCATION_HAND, 0, POS_FACEDOWN)
    Debug.Message('bad', Debug.PreEquip(h, m), Debug.PreEquip(q, d), Debug.PreEquip(m, m))
    Debug.Message('ok', Debug.PreEquip(q, m), q:GetEquipTarget() == m, m:GetEquipGroup():GetCount(), q:GetCardTarget():GetCount(), m:GetCardTargetCount())
    Debug.PreSetTarget(m, d)
    Debug.Message('target', m:GetCardTarget():GetCount(), d:IsHasCardTarget(m), m:IsHasCardTarget(d))
  end)
  Duel.RegisterEffect(e1, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn duel_activate_chains_an_effect_from_a_script() {
    run(&Scenario {
        name: "duel activate",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp) Debug.Message('resolved', Duel.GetCurrentChain()) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    Debug.Message('activating')
    Duel.Activate(e1)
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[SPELL_HAND],
        responses: &[
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(7),
        ],
        expect: &[0x0b, 0x10],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn copy_effect_registers_copies_that_reset_by_copy_id() {
    run(&Scenario {
        name: "copy effect",
        script: "local done = false
function s.initial_effect(c)
  if not done then
    done = true
  local e1 = Effect.CreateEffect(c)
    e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
    e1:SetOperation(function(e)
      local tc = Duel.GetFieldCard(0, LOCATION_MZONE, 0)
      Debug.Message('before', tc:IsHasEffect(EFFECT_CANNOT_DIRECT_ATTACK) ~= nil, tc:IsHasEffect(EFFECT_EXTRA_ATTACK) ~= nil)
      local cid = tc:CopyEffect(209710, RESET_EVENT+RESETS_STANDARD)
      Debug.Message('copied', cid, tc:IsHasEffect(EFFECT_CANNOT_DIRECT_ATTACK) ~= nil, tc:IsHasEffect(EFFECT_EXTRA_ATTACK) ~= nil)
      local cid2 = tc:CopyEffect(209710, RESET_EVENT+RESETS_STANDARD)
      Debug.Message('copied again', cid2, tc:IsHasEffect(EFFECT_CANNOT_DIRECT_ATTACK) ~= nil, tc:IsHasEffect(EFFECT_EXTRA_ATTACK) ~= nil)
      tc:ResetEffect(cid, RESET_COPY)
      Debug.Message('reset first', tc:IsHasEffect(EFFECT_CANNOT_DIRECT_ATTACK) ~= nil, tc:IsHasEffect(EFFECT_EXTRA_ATTACK) ~= nil)
      tc:ResetEffect(cid2, RESET_COPY)
      Debug.Message('reset second', tc:IsHasEffect(EFFECT_CANNOT_DIRECT_ATTACK) ~= nil, tc:IsHasEffect(EFFECT_EXTRA_ATTACK) ~= nil)
    end)
    Duel.RegisterEffect(e1, 0)
    return
  end
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE) e:SetCode(EFFECT_CANNOT_DIRECT_ATTACK)
  c:RegisterEffect(e)
  local u = Effect.CreateEffect(c)
  u:SetType(EFFECT_TYPE_SINGLE) u:SetCode(EFFECT_EXTRA_ATTACK) u:SetValue(1) u:SetProperty(EFFECT_FLAG_UNCOPYABLE)
  c:RegisterEffect(u)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn replace_effect_swaps_initial_effects_and_restores_them_on_reset() {
    run(&Scenario {
        name: "replace effect",
        script: "local n = 0
local function add(c, code)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE) e:SetCode(code)
  c:RegisterEffect(e)
end
function s.initial_effect(c)
  n = n + 1
  if n == 1 then
    add(c, EFFECT_CANNOT_DIRECT_ATTACK)
    local e1 = Effect.CreateEffect(c)
    e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
    e1:SetOperation(function(e)
      local tc = Duel.GetFieldCard(0, LOCATION_MZONE, 0)
      local function show(tag) Debug.Message(tag, n, tc:IsHasEffect(EFFECT_CANNOT_DIRECT_ATTACK) ~= nil, tc:IsHasEffect(EFFECT_EXTRA_ATTACK) ~= nil) end
      show('before')
      local cid = tc:ReplaceEffect(209710, RESET_EVENT+RESETS_STANDARD)
      show('replaced ' .. cid)
      tc:ResetEffect(cid, RESET_COPY)
      show('restored')
    end)
    Duel.RegisterEffect(e1, 0)
  elseif n == 2 then
    add(c, EFFECT_EXTRA_ATTACK)
  else
    add(c, EFFECT_CANNOT_DIRECT_ATTACK)
  end
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn recreate_replaces_the_printed_card_data() {
    run(&Scenario {
        name: "recreate",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local tc = Duel.GetFieldCard(0, LOCATION_MZONE, 0)
    Debug.Message('before', tc:GetOriginalCode(), tc:GetAttack(), tc:GetLevel(), tc:GetOriginalType())
    tc:Recreate(7777, 0, {0x1, 0x2}, TYPE_MONSTER+TYPE_EFFECT, 4, ATTRIBUTE_DARK, RACE_FIEND, 1800, 1200)
    Debug.Message('after', tc:GetOriginalCode(), tc:GetAttack(), tc:GetDefense(), tc:GetLevel(), tc:GetOriginalType(), tc:GetOriginalAttribute(), tc:GetOriginalRace(), tc:IsSetCard(0x2))
    tc:Recreate(0, 1)
    Debug.Message('zero', tc:GetOriginalCode())
  end)
  Duel.RegisterEffect(e1, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn check_activate_effect_reports_the_ready_activation() {
    run(&Scenario {
        name: "check activate effect",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetCondition(function(e, tp) return Duel.GetTurnCount() > 5 end)
  e1:SetOperation(function(e, tp) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(0, LOCATION_HAND, 0):GetFirst()
    local a = tc:CheckActivateEffect(false, false, false)
    local b = tc:CheckActivateEffect(true, false, false)
    local d, g, ep, ev, re, r, rp = tc:CheckActivateEffect(true, true, true)
    Debug.Message('check', a == nil, b ~= nil, d ~= nil, g == nil, ep, ev, re == nil, r, rp)
    Debug.Message('same', b == tc:GetActivateEffect(), tc:GetActivateEffect() == nil)
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[SPELL_HAND],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn reverse_in_deck_turns_deck_cards_face_up() {
    run(&Scenario {
        name: "reverse in deck",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_DECK, 0)
    local top = Duel.GetDecktopGroup(0, 1):GetFirst()
    local second = g:GetFirst()
    while second == top do second = g:GetNext() end
    Debug.Message('before', top:IsFaceup(), second:IsFaceup())
    second:ReverseInDeck()
    top:ReverseInDeck()
    Debug.Message('after', top:IsFaceup(), second:IsFaceup(), top:GetPosition())
    Duel.GetFieldCard(0, LOCATION_HAND, 0):ReverseInDeck()
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[SPELL_HAND],
        responses: &[resp(7)],
        expect: &[0x0b, 0x26],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn add_monster_attribute_registers_the_monster_properties() {
    run(&Scenario {
        name: "add monster attribute",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(0, LOCATION_HAND, 0):GetFirst()
    Debug.Message('before', tc:GetType(), tc:GetAttribute(), tc:GetRace(), tc:GetLevel(), tc:GetAttack(), tc:GetDefense())
    tc:AddMonsterAttribute(TYPE_NORMAL, ATTRIBUTE_DARK, RACE_WARRIOR, 4, 1800, 1000)
    tc:AddMonsterAttributeComplete()
    Debug.Message('after', tc:GetType(), tc:GetAttribute(), tc:GetRace(), tc:GetLevel(), tc:GetAttack(), tc:GetDefense())
    tc:AddMonsterAttribute(TYPE_EFFECT)
    Debug.Message('bare', tc:GetType(), tc:GetAttribute(), tc:GetLevel(), tc:GetAttack(), tc:IsHasEffect(EFFECT_PRE_MONSTER) ~= nil)
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[SPELL_HAND],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn debug_print_stacktrace_logs_the_lua_traceback() {
    run(&Scenario {
        name: "print stacktrace",
        script: "local function inner() Debug.PrintStacktrace() Debug.Message('inner done') end
function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp) inner() end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[SPELL_HAND],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn special_summon_procedure_summons_from_the_idle_command() {
    run(&Scenario {
        name: "spsummon proc",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD)
  e1:SetCode(EFFECT_SPSUMMON_PROC)
  e1:SetProperty(EFFECT_FLAG_UNCOPYABLE+EFFECT_FLAG_CANNOT_DISABLE)
  e1:SetRange(LOCATION_HAND)
  e1:SetCondition(function(e, c)
    if c == nil then return true end
    Debug.Message('proc cond', c:GetLocation(), Duel.GetLocationCount(c:GetControler(), LOCATION_MZONE))
    return Duel.GetLocationCount(c:GetControler(), LOCATION_MZONE) > 0
  end)
  e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp, c) Debug.Message('proc op', c:GetLocation(), tp) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_SPSUMMON_SUCCESS)
  e2:SetOperation(function(e) Debug.Message('success', e:GetHandler():GetSummonType(), e:GetHandler():GetLocation()) end)
  c:RegisterEffect(e2)
end",
        cards: &[SPELL_HAND],
        responses: &[resp(1), vec![0, 0x04, 0], resp(1), resp(-1), resp(-1), resp(-1), resp(-1), resp(7), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn special_summon_rule_native_summons_by_the_card_procedure() {
    run(&Scenario {
        name: "spsummon rule native",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD)
  e1:SetCode(EFFECT_SPSUMMON_PROC)
  e1:SetProperty(EFFECT_FLAG_UNCOPYABLE+EFFECT_FLAG_CANNOT_DISABLE)
  e1:SetRange(LOCATION_HAND)
  e1:SetCondition(function(e, c) return c == nil or Duel.GetLocationCount(c:GetControler(), LOCATION_MZONE) > 0 end)
  e1:SetValue(SUMMON_TYPE_SPECIAL+7)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(0, LOCATION_HAND, 0):GetFirst()
    Debug.Message('can', tc:IsSpecialSummonable(), tc:IsSpecialSummonable(SUMMON_TYPE_SPECIAL+7), tc:IsSpecialSummonable(SUMMON_TYPE_SPECIAL+8))
    Duel.SpecialSummonRule(0, tc, 0)
    Debug.Message('queued', tc:GetLocation())
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[SPELL_HAND],
        responses: &[vec![0, 0x04, 0], resp(1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn synchro_summon_native_passes_the_forced_materials_to_the_procedure() {
    run(&Scenario {
        name: "synchro summon native",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD)
  e1:SetCode(EFFECT_SPSUMMON_PROC)
  e1:SetProperty(EFFECT_FLAG_UNCOPYABLE+EFFECT_FLAG_CANNOT_DISABLE)
  e1:SetRange(LOCATION_HAND)
  e1:SetValue(SUMMON_TYPE_SYNCHRO)
  e1:SetCondition(function(e, c, must, only, minc, maxc)
    if c == nil then return true end
    Debug.Message('cond', must ~= nil, only ~= nil, minc, maxc, must and must:GetCount())
    return true
  end)
  e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp, c, must, only, minc, maxc)
    Debug.Message('op', must ~= nil, only ~= nil, minc, maxc, must and must:GetCount())
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(0, LOCATION_HAND, 0):GetFirst()
    Debug.Message('can', tc:IsSpecialSummonable(SUMMON_TYPE_SYNCHRO), tc:IsSpecialSummonable(SUMMON_TYPE_XYZ))
    Duel.SynchroSummon(0, tc, tc, nil, 1, 2)
    Debug.Message('queued')
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[SPELL_HAND],
        responses: &[vec![0, 0x04, 0], resp(1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn is_procedure_summonable_checks_type_and_forced_materials() {
    run(&Scenario {
        name: "is procedure summonable",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD)
  e1:SetCode(EFFECT_SPSUMMON_PROC)
  e1:SetProperty(EFFECT_FLAG_UNCOPYABLE+EFFECT_FLAG_CANNOT_DISABLE)
  e1:SetRange(LOCATION_HAND)
  e1:SetValue(SUMMON_TYPE_SYNCHRO)
  e1:SetCondition(function(e, c, must, only, minc, maxc)
    if c == nil then return true end
    Debug.Message('cond', must ~= nil, only ~= nil, minc, maxc)
    return minc ~= 9
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(0, LOCATION_HAND, 0):GetFirst()
    Debug.Message('r', tc:IsSynchroSummonable(nil), tc:IsXyzSummonable(nil), tc:IsLinkSummonable(nil))
    Debug.Message('p', tc:IsProcedureSummonable(TYPE_MONSTER, SUMMON_TYPE_SYNCHRO), tc:IsProcedureSummonable(TYPE_MONSTER, SUMMON_TYPE_SYNCHRO, tc, nil, 3, 4))
    Debug.Message('p2', tc:IsProcedureSummonable(TYPE_MONSTER, SUMMON_TYPE_SYNCHRO, nil, nil, 9, 9), tc:IsProcedureSummonable(TYPE_SPELL, SUMMON_TYPE_SYNCHRO), tc:IsProcedureSummonable(TYPE_MONSTER, SUMMON_TYPE_XYZ))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[SPELL_HAND],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn group_procedure_summons_a_group_of_cards() {
    run(&Scenario {
        name: "group procedure",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD)
  e1:SetCode(EFFECT_SPSUMMON_PROC_G)
  e1:SetProperty(EFFECT_FLAG_UNCOPYABLE+EFFECT_FLAG_CANNOT_DISABLE)
  e1:SetRange(LOCATION_HAND)
  e1:SetValue(SUMMON_TYPE_PENDULUM)
  e1:SetCondition(function(e, c, inchain, re, tp)
    Debug.Message('gcond', c ~= nil, inchain, tp)
    return true
  end)
  e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp, c, sg, inchain)
    sg:Merge(Duel.GetFieldGroup(tp, LOCATION_HAND, 0))
    Debug.Message('gop', sg:GetCount(), inchain)
  end)
  c:RegisterEffect(e1)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_SPSUMMON_SUCCESS)
  e3:SetOperation(function(e) Debug.Message('success', e:GetHandler():GetSummonType()) end)
  c:RegisterEffect(e3)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    Debug.Message('can', Duel.IsPlayerCanPendulumSummon(0), Duel.IsPlayerCanProcedureSummonGroup(0, SUMMON_TYPE_PENDULUM), Duel.IsPlayerCanProcedureSummonGroup(0, SUMMON_TYPE_LINK), Duel.IsPlayerCanPendulumSummon(1))
    Duel.PendulumSummon(0)
    Debug.Message('queued')
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[SPELL_HAND],
        responses: &[vec![0, 0x04, 0], resp(1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn fusion_material_natives_collect_and_store_materials() {
    run(&Scenario {
        name: "fusion material",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFusionMaterial(0)
    local g1 = Duel.GetFusionMaterial(1)
    Debug.Message('fm', g:GetCount(), g1:GetCount(), Duel.GetFusionMaterial(2) == nil)
    Duel.SetFusionMaterial(g)
    Debug.Message('chain', Duel.GetChainMaterial(0) == nil, Duel.GetChainMaterial(1) == nil, Duel.GetChainMaterial(2) == nil)
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, Card { team: 0, code: 1, location: 0x02, sequence: 0, position: 0x8 }, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn sendto_extra_p_sends_a_monster_to_the_extra_deck() {
    run(&Scenario {
        name: "sendto extra p",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_MZONE, 0)
    local n = Duel.SendtoExtraP(g, 0, REASON_EFFECT)
    Debug.Message('sent', n, Duel.GetFieldGroupCount(0, LOCATION_EXTRA, 0), Duel.GetFieldGroupCount(0, LOCATION_MZONE, 0))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, Card { team: 0, code: 1, location: 0x02, sequence: 0, position: 0x8 }],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn rd_complete_runs_the_reserved_step_damage_and_recover() {
    run(&Scenario {
        name: "rd complete",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local a = Duel.Damage(0, 300, REASON_EFFECT, true)
    local b = Duel.Recover(1, 500, REASON_EFFECT, true)
    Debug.Message('before', a, b, Duel.GetLP(0), Duel.GetLP(1))
    Duel.RDComplete()
    Debug.Message('after', Duel.GetLP(0), Duel.GetLP(1))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[
            MZONE0,
            Card {
                team: 0,
                code: 1,
                location: 0x02,
                sequence: 0,
                position: 0x8,
            },
        ],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn ritual_material_natives_collect_and_release_materials() {
    run(&Scenario {
        name: "ritual material",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetRitualMaterial(0)
    local g2 = Duel.GetRitualMaterial(0, false)
    local g3 = Duel.GetRitualMaterial(1, false)
    Debug.Message('rm', g:GetCount(), g2:GetCount(), g3:GetCount(), Duel.GetRitualMaterial(2) == nil)
    Duel.ReleaseRitualMaterial(g2)
    Debug.Message('rel', Duel.GetFieldGroupCount(0, LOCATION_MZONE, 0), Duel.GetFieldGroupCount(0, LOCATION_HAND, 0), Duel.GetFieldGroupCount(0, LOCATION_GRAVE, 0))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, Card { team: 0, code: 1, location: 0x02, sequence: 0, position: 0x8 }, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn spsummon_cost_effect_runs_its_operation_on_a_special_summon() {
    run(&Scenario {
        name: "spsummon cost",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_SINGLE) e1:SetCode(EFFECT_SPSUMMON_COST)
  e1:SetCost(function(e, cc, tp, st) Debug.Message('cost?', tp, st) return true end)
  e1:SetOperation(function(e, cc, tp, st) Debug.Message('pay', tp) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    Debug.Message('can', c:IsCanBeSpecialSummoned(e, 0, tp, false, false))
    Debug.Message('ss', Duel.SpecialSummon(c, 0, tp, tp, false, false, POS_FACEUP))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[SPELL_HAND],
        responses: &[vec![0, 0x04, 0], resp(1), resp(7)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn negate_summon_cancels_a_flip_summon() {
    run(&Scenario {
        name: "negate flip summon",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_FLIP_SUMMON)
  e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    Debug.Message('flip summon', eg:GetCount(), ep)
    Duel.NegateSummon(eg)
  end)
  Duel.RegisterEffect(e1, 0)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_FLIP_SUMMON_NEGATED)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('negated', eg:GetCount(), ep, r, rp) end)
  Duel.RegisterEffect(e2, 0)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_FLIP_SUMMON_SUCCESS)
  e3:SetOperation(function() Debug.Message('success') end)
  Duel.RegisterEffect(e3, 0)
end",
        cards: &[Card { team: 0, code: 0, location: 0x04, sequence: 0, position: 0x8 }],
        responses: &[resp(2), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn negate_summon_cancels_a_special_summon_procedure() {
    run(&Scenario {
        name: "negate spsummon proc",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD)
  e1:SetCode(EFFECT_SPSUMMON_PROC)
  e1:SetProperty(EFFECT_FLAG_UNCOPYABLE+EFFECT_FLAG_CANNOT_DISABLE)
  e1:SetRange(LOCATION_HAND)
  e1:SetCondition(function(e, c) return c == nil or Duel.GetLocationCount(c:GetControler(), LOCATION_MZONE) > 0 end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_SPSUMMON)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    Debug.Message('spsummon', eg:GetCount(), ep)
    Duel.NegateSummon(eg)
  end)
  Duel.RegisterEffect(e2, 0)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_SPSUMMON_NEGATED)
  e3:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('negated', eg:GetCount(), ep, r, rp) end)
  Duel.RegisterEffect(e3, 0)
  local e4 = Effect.CreateEffect(c)
  e4:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e4:SetCode(EVENT_SPSUMMON_SUCCESS)
  e4:SetOperation(function() Debug.Message('success') end)
  Duel.RegisterEffect(e4, 0)
end",
        cards: &[SPELL_HAND],
        responses: &[resp(1), vec![0, 0x04, 0], resp(1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn patrician_of_darkness_lets_the_opponent_choose_the_attack_target() {
    run(&Scenario {
        name: "patrician",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local ea = Effect.CreateEffect(e:GetHandler())
    ea:SetType(EFFECT_TYPE_FIELD) ea:SetCode(EFFECT_PATRICIAN_OF_DARKNESS)
    ea:SetProperty(EFFECT_FLAG_PLAYER_TARGET) ea:SetTargetRange(1, 0)
    Duel.RegisterEffect(ea, 0)
  end)
  Duel.RegisterEffect(e1, 0)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_ATTACK_ANNOUNCE)
  e0:SetOperation(function(e, tp) Debug.Message('announce', Duel.GetAttackTarget():GetSequence()) end)
  Duel.RegisterEffect(e0, 0)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x4 }, Card { team: 1, code: 1, location: 0x04, sequence: 1, position: 0x4 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 1], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x0a],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn tag_swap_exchanges_the_deck_hand_and_extra_deck() {
    run(&Scenario {
        name: "tag swap",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    Debug.Message('before', Duel.GetPlayersCount(0), Duel.GetPlayersCount(1), Duel.GetFieldGroupCount(0, LOCATION_DECK, 0), Duel.GetFieldGroupCount(0, LOCATION_HAND, 0))
    Duel.TagSwap(0)
    Debug.Message('after', Duel.GetFieldGroupCount(0, LOCATION_DECK, 0), Duel.GetFieldGroupCount(0, LOCATION_HAND, 0))
    Duel.TagSwap(0)
    Debug.Message('back', Duel.GetFieldGroupCount(0, LOCATION_DECK, 0), Duel.GetFieldGroupCount(0, LOCATION_HAND, 0))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, Card { team: 0, code: 1, location: 0x0100_0001, sequence: 0, position: 0x8 }, Card { team: 0, code: 1, location: 0x0100_0001, sequence: 1, position: 0x8 }, Card { team: 0, code: 1, location: 0x0100_0001, sequence: 2, position: 0x8 }],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn relay_duel_replaces_a_defeated_duelist_at_the_next_turn() {
    run_full(&Scenario {
        name: "relay",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    if Duel.GetTurnCount() ~= 1 then return end
    Debug.Message('before', Duel.GetLP(0), Duel.GetFieldGroupCount(0, LOCATION_DECK, 0))
    Duel.SetLP(0, 0)
  end)
  Duel.RegisterEffect(e2, 0)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_DRAW)
  e3:SetOperation(function(e, tp)
    Debug.Message('draw phase', Duel.GetTurnCount(), Duel.GetLP(0), Duel.GetFieldGroupCount(0, LOCATION_DECK, 0))
  end)
  Duel.RegisterEffect(e3, 0)
end",
        cards: &[MZONE0, Card { team: 0, code: 1, location: 0x0100_0001, sequence: 0, position: 0x8 }, Card { team: 0, code: 1, location: 0x0100_0001, sequence: 1, position: 0x8 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(7), resp(-1), resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    }, false, None, 0x100_0000 | 0x80);
}

#[test]
fn majestic_copy_gives_a_card_the_initial_effects_of_another() {
    run(&Scenario {
        name: "majestic copy",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) Debug.Message('ignition of', e:GetHandler():GetSequence(), e:GetOwner():GetSequence()) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    local b = g:GetNext()
    Debug.Message('before', a:GetSequence(), b:GetSequence())
    Duel.MajesticCopy(b, a)
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, Card { team: 0, code: 1, location: 0x04, sequence: 1, position: 0x1 }],
        responses: &[resp(5 + (1 << 16)), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn fusion_material_checks_and_selection_follow_the_effect_condition() {
    run(&Scenario {
        name: "fusion material",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    local b = g:GetNext()
    local e1 = Effect.CreateEffect(a)
    e1:SetType(EFFECT_TYPE_SINGLE) e1:SetCode(EFFECT_FUSION_MATERIAL)
    e1:SetCondition(function(e, gg, gc, chkf) Debug.Message('cond', gg and gg:GetCount() or -1, chkf) return gg ~= nil and gg:GetCount() >= 1 end)
    e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp, gc, chkf) Debug.Message('op', chkf) Duel.SetFusionMaterial(eg) end)
    a:RegisterEffect(e1)
    Debug.Message('summonable', a:IsFusionSummonableCard(), b:IsFusionSummonableCard())
    Debug.Message('check', a:CheckFusionMaterial(g, nil, PLAYER_NONE), a:CheckFusionMaterial(Group.CreateGroup(), nil, PLAYER_NONE))
    Debug.Message('substitute', b:CheckFusionSubstitute(a))
    local m = Duel.SelectFusionMaterial(0, a, g, nil, PLAYER_NONE)
    Debug.Message('selected', m:GetCount())
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, Card { team: 0, code: 1, location: 0x04, sequence: 1, position: 0x1 }],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn flip_summon_cost_effect_gates_and_runs_at_the_flip_summon() {
    run(&Scenario {
        name: "flipsummon cost",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local a = Duel.GetFieldGroup(0, LOCATION_MZONE, 0):GetFirst()
    local e1 = Effect.CreateEffect(a)
    e1:SetType(EFFECT_TYPE_SINGLE) e1:SetCode(EFFECT_FLIPSUMMON_COST)
    e1:SetCost(function(e, c, p) Debug.Message('cost check', p, Duel.CheckLPCost(p, 500)) return Duel.CheckLPCost(p, 500) end)
    e1:SetOperation(function(e, tp) Debug.Message('cost op', tp) Duel.PayLPCost(tp, 500) end)
    a:RegisterEffect(e1)
  end)
  Duel.RegisterEffect(e2, 0)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_FLIP_SUMMON_SUCCESS)
  e3:SetOperation(function(e, tp) Debug.Message('flipped', Duel.GetLP(0)) end)
  Duel.RegisterEffect(e3, 0)
end",
        cards: &[Card { team: 0, code: 0, location: 0x04, sequence: 0, position: 0x8 }],
        responses: &[resp(2), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn summon_context_getters_group_operators_and_lenient_defaults_match() {
    run(&Scenario {
        name: "summon context",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    local b = g:GetNext()
    local e1 = Effect.CreateEffect(a)
    e1:SetType(EFFECT_TYPE_SINGLE) e1:SetCode(EFFECT_ADD_TYPE) e1:SetValue(TYPE_TUNER)
    e1:SetOperation(function(sc, st, p) Debug.Message('type op', st, p) return st == SUMMON_TYPE_FUSION end)
    a:RegisterEffect(e1)
    local e3 = Effect.CreateEffect(a)
    e3:SetType(EFFECT_TYPE_SINGLE) e3:SetCode(EFFECT_ADD_RACE) e3:SetValue(RACE_DRAGON)
    e3:SetOperation(function(sc, st, p) return true end)
    a:RegisterEffect(e3)
    Debug.Message('type', a:GetType(b, 0, 0), a:GetType(b, SUMMON_TYPE_FUSION, 0), a:IsType(TYPE_TUNER, b, SUMMON_TYPE_FUSION, 0), a:IsExactType(TYPE_TUNER, nil, SUMMON_TYPE_FUSION))
    Debug.Message('race', a:GetRace(), a:GetRace(b, SUMMON_TYPE_SYNCHRO, 0), a:IsRace(RACE_DRAGON, b, SUMMON_TYPE_SYNCHRO, 1))
    Debug.Message('attr', a:GetAttribute(b, SUMMON_TYPE_FUSION), a:IsAttribute(ATTRIBUTE_EARTH, b, SUMMON_TYPE_FUSION, 0))
    Debug.Message('code', a:GetCode(), a:GetCode(b, SUMMON_TYPE_FUSION, 0))
    Debug.Message('set', a:IsSetCard(0x1, b, SUMMON_TYPE_FUSION, 0), a:GetSetCard(b, SUMMON_TYPE_FUSION))
    local u = g + a
    local d = g & Group.FromCards(a)
    Debug.Message('group ops', #u, #d, #(a + g), #(g & a), #(g - a))
    Debug.Message('lenient', a:IsAbleToRemove(e, 0), a:IsAbleToGrave(e, 0), a:IsAbleToHand(e))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, Card { team: 0, code: 1, location: 0x04, sequence: 1, position: 0x1 }],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn force_attack_runs_a_forced_battle_phase() {
    run(&Scenario {
        name: "force attack",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.GetFieldCard(0, LOCATION_MZONE, 0)
    local d = Duel.GetFieldCard(1, LOCATION_MZONE, 0)
    Debug.Message('forcing', a:GetAttack(), d:GetDefense())
    Duel.ForceAttack(a, d)
    Debug.Message('queued')
  end)
  c:RegisterEffect(e1)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_ATTACK_ANNOUNCE)
  e0:SetOperation(function(e, tp) Debug.Message('announce', Duel.GetAttacker():GetSequence(), Duel.GetAttackTarget():GetSequence(), Duel.GetCurrentPhase()) end)
  Duel.RegisterEffect(e0, 0)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_BATTLED)
  e3:SetOperation(function(e, tp) Debug.Message('battled', Duel.GetCurrentPhase()) end)
  Duel.RegisterEffect(e3, 0)
end",
        cards: &[SPELL_HAND, Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 }, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x4 }],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x6e],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn calculate_damage_runs_a_damage_step_from_an_effect() {
    run(&Scenario {
        name: "calculate damage",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local a = Duel.GetFieldCard(0, LOCATION_MZONE, 0)
    local d = Duel.GetFieldCard(1, LOCATION_MZONE, 0)
    Debug.Message('calculating', Duel.IsDamageCalculated(), Duel.GetBattleDamage(0), Duel.GetBattleDamage(1))
    Duel.CalculateDamage(a, d)
    Debug.Message('calculated', Duel.IsDamageCalculated(), Duel.GetBattleDamage(0), Duel.GetBattleDamage(1), Duel.GetLP(0), Duel.GetLP(1))
  end)
  c:RegisterEffect(e1)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_BATTLED)
  e0:SetOperation(function(e, tp) Debug.Message('battled', Duel.GetCurrentPhase()) end)
  Duel.RegisterEffect(e0, 0)
end",
        cards: &[SPELL_HAND, Card { team: 0, code: 1, location: 0x04, sequence: 0, position: 0x1 }, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn is_set_card_matches_archetypes_and_sub_archetypes() {
    // logs are compared between the cores, so the printed answers are what is checked
    run(&Scenario {
        name: "is set card",
        script: "function s.initial_effect(c)
  local a = Effect.CreateEffect(c)
  a:SetType(EFFECT_TYPE_SINGLE) a:SetCode(EFFECT_ADD_SETCODE) a:SetValue(0x3008 | (0x7 << 16))
  c:RegisterEffect(a)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_IGNITION) e:SetRange(LOCATION_MZONE)
  e:SetCondition(function(e, tp)
    local tc = e:GetHandler()
    Debug.Message('sets', tc:IsSetCard(0x8), tc:IsSetCard(0x3008), tc:IsSetCard(0x1008), tc:IsSetCard(0x9), tc:IsSetCard(0x7), tc:IsSetCard({0x1, 0x8}), tc:IsSetCard({0x1, 0x2}), tc:IsSetCard(0x2007))
    Debug.Message('getset', tc:GetSetCard())
    Debug.Message('orig', select('#', tc:GetOriginalSetCard()), tc:IsOriginalSetCard(0x8), tc:IsOriginalSetCard({0x1, 0x2}))
    Debug.Message('hm', Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetCount())
    return false
  end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: Some(0), draws: (0, 0),
    });
}

#[test]
fn special_summon_from_the_hand_by_an_effect() {
    run(&Scenario {
        name: "special summon",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(Card.IsType, nil, TYPE_MONSTER)
    local mc = g:GetFirst()
    Debug.Message('can', mc:IsCanBeSpecialSummoned(e, 0, tp, false, false), mc:IsCanBeSpecialSummoned(e, 0, tp, false, false, POS_FACEDOWN_DEFENSE), mc:IsCanBeSpecialSummoned(e, 0, 1 - tp, true, true, POS_FACEUP_ATTACK, tp, 0x3))
    Debug.Message('ss', Duel.SpecialSummon(g, 0, tp, tp, false, false, POS_FACEUP_ATTACK), Duel.GetActivityCount(tp, ACTIVITY_SPSUMMON), mc:GetLocation(), mc:GetPosition(), mc:GetSummonType())
    Debug.Message('again', mc:IsCanBeSpecialSummoned(e, 0, tp, false, false), Duel.GetOperatedGroup():GetCount())
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_SPSUMMON_SUCCESS)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('succ', ep, ev, eg:GetCount(), r, rp, re ~= nil) end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[SPELL_HAND, Card { team: 0, code: 1, location: 0x02, sequence: 1, position: 0x8 }],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 0], resp(-1), resp(-1)],
        expect: &[0x0b, 0x3e, 0x3f],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn skip_phase_skips_the_end_phase_once() {
    run(&Scenario {
        name: "skip phase",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    Duel.SkipPhase(tp, PHASE_END, RESET_PHASE+PHASE_END, 1)
    Duel.SkipPhase(1 - tp, PHASE_DRAW, RESET_PHASE+PHASE_DRAW, 1)
    Duel.SkipPhase(1 - tp, PHASE_STANDBY, RESET_PHASE+PHASE_STANDBY, 2)
    Debug.Message('skipped', Duel.GetCurrentPhase())
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_END)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('end phase start') end)
  Duel.RegisterEffect(e2, 0)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_STANDBY)
  e3:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('standby start') end)
  Duel.RegisterEffect(e3, 0)
  local e4 = Effect.CreateEffect(c)
  e4:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e4:SetCode(EVENT_PHASE_START+PHASE_DRAW)
  e4:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('draw start') end)
  Duel.RegisterEffect(e4, 0)
end",
        cards: &[SPELL_HAND],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(7),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn special_summon_step_and_complete_with_a_full_field() {
    let m = |seq: u32| Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: seq,
        position: 0x1,
    };
    let h = |seq: u32| Card {
        team: 0,
        code: 1,
        location: 0x02,
        sequence: seq,
        position: 0x8,
    };
    run(&Scenario {
        name: "special summon step",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(Card.IsType, nil, TYPE_MONSTER)
    local a, b = g:GetFirst(), g:GetNext()
    Debug.Message('step1', Duel.SpecialSummonStep(a, 0, tp, tp, false, false, POS_FACEUP_DEFENSE), a:IsStatus(STATUS_SPSUMMON_STEP), a:GetLocation())
    Debug.Message('step2', Duel.SpecialSummonStep(b, 0, tp, tp, false, false, POS_FACEUP_DEFENSE), b:GetLocation())
    Debug.Message('complete', Duel.SpecialSummonComplete(), Duel.GetOperatedGroup():GetCount(), a:GetLocation(), b:GetLocation(), a:IsStatus(STATUS_SPSUMMON_TURN))
    Debug.Message('empty', Duel.SpecialSummonComplete(), Duel.GetActivityCount(tp, ACTIVITY_SPSUMMON))
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_SPSUMMON_SUCCESS)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('succ', ep, eg:GetCount()) end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[SPELL_HAND, m(0), m(1), m(2), m(3), h(1), h(2)],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 4], resp(-1), resp(-1)],
        expect: &[0x0b, 0x3e, 0x3f],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn special_summon_with_the_real_utility_script_forces_positions() {
    // proc_maximum.lua registers a global EFFECT_FORCE_SPSUMMON_POSITION whose target is a Lua function
    run_with(
        &Scenario {
            name: "special summon utility",
            script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(Card.IsType, nil, TYPE_MONSTER)
    Debug.Message('ss', Duel.SpecialSummon(g, 0, tp, tp, false, false, POS_FACEUP_ATTACK), g:GetFirst():GetPosition())
  end)
  c:RegisterEffect(e1)
end",
            cards: &[SPELL_HAND, Card { team: 0, code: 1, location: 0x02, sequence: 1, position: 0x8 }],
            responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 0], resp(-1), resp(-1)],
            expect: &[0x0b, 0x3e, 0x3f],
            activations: None, draws: (0, 0),
        },
        true,
        None,
    );
}

fn summon_trigger_scenario(
    name: &'static str,
    trigger_type: &'static str,
    property: &'static str,
    responses: &[Vec<u8>],
) {
    summon_event_scenario(
        name,
        "EVENT_SUMMON_SUCCESS",
        trigger_type,
        property,
        responses,
    );
}

fn summon_event_scenario(
    name: &'static str,
    event: &'static str,
    trigger_type: &'static str,
    property: &'static str,
    responses: &[Vec<u8>],
) {
    let script: &'static str = Box::leak(
        format!(
            "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE+{trigger_type})
  e:SetCode({event})
  {property}
  e:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('summoned', tp, eg and eg:GetCount(), ep, ev, r, rp, e:GetHandler():GetSummonType()) end)
  c:RegisterEffect(e)
  local f = Effect.CreateEffect(c)
  f:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS)
  f:SetCode(EVENT_SUMMON_SUCCESS)
  f:SetOperation(function(e, tp, eg, ep, ev) Debug.Message('conti', tp, eg and eg:GetCount()) end)
  c:RegisterEffect(f)
end"
        )
        .into_boxed_str(),
    );
    run(&Scenario {
        name,
        script,
        cards: &[Card {
            team: 0,
            code: 0,
            location: 0x02,
            sequence: 0,
            position: 0x8,
        }],
        responses,
        expect: &[0x0b, 0x3c],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn a_forced_single_trigger_runs_when_its_card_is_summoned() {
    summon_trigger_scenario(
        "single trigger f",
        "EFFECT_TYPE_TRIGGER_F",
        "",
        &[
            resp(0),
            vec![0, 0x04, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
    );
}

#[test]
fn an_optional_single_trigger_is_offered_when_its_card_is_summoned() {
    // summon, then answer the SELECT_CHAIN for the optional trigger with the first entry
    summon_trigger_scenario(
        "single trigger o",
        "EFFECT_TYPE_TRIGGER_O",
        "",
        &[
            resp(0),
            vec![0, 0x04, 0],
            resp(-1),
            resp(-1),
            resp(1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
    );
}

#[test]
fn a_delayed_single_trigger_runs_when_its_card_is_summoned() {
    summon_trigger_scenario(
        "single trigger f delay",
        "EFFECT_TYPE_TRIGGER_F",
        "e:SetProperty(EFFECT_FLAG_DELAY)",
        &[
            resp(0),
            vec![0, 0x04, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
    );
    summon_trigger_scenario(
        "single trigger o delay",
        "EFFECT_TYPE_TRIGGER_O",
        "e:SetProperty(EFFECT_FLAG_DELAY)",
        &[
            resp(0),
            vec![0, 0x04, 0],
            resp(-1),
            resp(-1),
            resp(1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
    );
}

fn to_grave_trigger_scenario(
    name: &'static str,
    event: &'static str,
    op: &'static str,
    trigger_type: &'static str,
    property: &'static str,
    responses: &[Vec<u8>],
) {
    let script: &'static str = Box::leak(
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) Debug.Message('sending', {op}) end)
  c:RegisterEffect(e1)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE+{trigger_type})
  e:SetCode({event})
  {property}
  e:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('grave', tp, ep, ev, r, rp, e:GetHandler():GetLocation()) end)
  c:RegisterEffect(e)
end"
        )
        .into_boxed_str(),
    );
    run(&Scenario {
        name,
        script,
        cards: &[MZONE0],
        responses,
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn a_to_grave_trigger_runs_after_its_card_is_sent_by_an_effect() {
    let act = resp(5);
    for event in ["EVENT_TO_GRAVE", "EVENT_LEAVE_FIELD", "EVENT_MOVE"] {
        let name: &'static str = Box::leak(format!("{event} f").into_boxed_str());
        to_grave_trigger_scenario(
            name,
            event,
            "Duel.SendtoGrave(e:GetHandler(), REASON_EFFECT)",
            "EFFECT_TYPE_TRIGGER_F",
            "",
            &[
                act.clone(),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
        );
        let name: &'static str = Box::leak(format!("{event} f delay").into_boxed_str());
        to_grave_trigger_scenario(
            name,
            event,
            "Duel.SendtoGrave(e:GetHandler(), REASON_EFFECT)",
            "EFFECT_TYPE_TRIGGER_F",
            "e:SetProperty(EFFECT_FLAG_DELAY)",
            &[
                act.clone(),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
        );
        let name: &'static str = Box::leak(format!("{event} o delay").into_boxed_str());
        to_grave_trigger_scenario(
            name,
            event,
            "Duel.SendtoGrave(e:GetHandler(), REASON_EFFECT)",
            "EFFECT_TYPE_TRIGGER_O",
            "e:SetProperty(EFFECT_FLAG_DELAY)",
            &[
                act.clone(),
                resp(-1),
                resp(-1),
                resp(1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
        );
    }
}

#[test]
fn leaving_the_field_triggers_follow_the_operation_that_moves_the_card() {
    let act = resp(5);
    for (event, op) in [
        (
            "EVENT_DESTROYED",
            "Duel.Destroy(e:GetHandler(), REASON_EFFECT)",
        ),
        (
            "EVENT_REMOVE",
            "Duel.Remove(e:GetHandler(), POS_FACEUP, REASON_EFFECT)",
        ),
        (
            "EVENT_TO_HAND",
            "Duel.SendtoHand(e:GetHandler(), nil, REASON_EFFECT)",
        ),
        (
            "EVENT_TO_DECK",
            "Duel.SendtoDeck(e:GetHandler(), nil, 2, REASON_EFFECT)",
        ),
    ] {
        let name: &'static str = Box::leak(format!("{event} f").into_boxed_str());
        to_grave_trigger_scenario(
            name,
            event,
            op,
            "EFFECT_TYPE_TRIGGER_F",
            "",
            &[
                act.clone(),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
        );
        let name: &'static str = Box::leak(format!("{event} o delay").into_boxed_str());
        // a card that went to the hand or deck is offered through SELECT_CHAIN, not the yes/no prompt
        let hidden = event == "EVENT_TO_HAND" || event == "EVENT_TO_DECK";
        let take = if hidden { resp(0) } else { resp(1) };
        to_grave_trigger_scenario(
            name,
            event,
            op,
            "EFFECT_TYPE_TRIGGER_O",
            "e:SetProperty(EFFECT_FLAG_DELAY)",
            &{
                let mut r = vec![
                    act.clone(),
                    resp(-1),
                    resp(-1),
                    take,
                    resp(-1),
                    resp(-1),
                    resp(-1),
                    resp(-1),
                ];
                if hidden {
                    r.pop();
                }
                r
            },
        );
    }
}

#[test]
fn single_triggers_on_move_events_fire_on_a_normal_summon() {
    for event in ["EVENT_MOVE"] {
        let name: &'static str = Box::leak(format!("summon {event}").into_boxed_str());
        summon_event_scenario(
            name,
            event,
            "EFFECT_TYPE_TRIGGER_F",
            "",
            &[
                resp(0),
                vec![0, 0x04, 0],
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
        );
    }
}

#[test]
fn a_destroyed_trigger_runs_for_a_card_destroyed_by_battle() {
    run(&Scenario {
        name: "battle destroyed trigger",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_F)
  e:SetCode(EVENT_DESTROYED)
  e:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('destroyed', tp, ep, ev, r, rp) end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

const QUICK_SCRIPT: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_QUICK_O) e1:SetCode(EVENT_FREE_CHAIN) e1:SetRange(LOCATION_MZONE)
  e1:SetCondition(function(e, tp) Debug.Message('qcond', tp) return true end)
  e1:SetOperation(function(e, tp) Debug.Message('quick', tp, Duel.GetCurrentChain(), Duel.GetCurrentPhase()) end)
  c:RegisterEffect(e1)
end";

#[test]
fn a_quick_effect_is_offered_in_phase_windows_and_activated_from_the_idle_list() {
    run(&Scenario {
        name: "quick free chain",
        script: QUICK_SCRIPT,
        cards: &[MZONE0],
        responses: &[
            resp(-1),
            resp(-1),
            resp(5),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn quick_effects_of_both_players_chain_on_each_other() {
    run(&Scenario {
        name: "quick both sides",
        script: QUICK_SCRIPT,
        cards: &[MZONE0, OPP_MZONE],
        responses: &[
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(5),
            resp(0),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

fn quick_variant(
    name: &'static str,
    extra: &'static str,
    cards: &'static [Card],
    responses: &[Vec<u8>],
) {
    let script: &'static str = Box::leak(
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_QUICK_O) e1:SetCode(EVENT_FREE_CHAIN) e1:SetRange(LOCATION_MZONE)
  {extra}
  e1:SetOperation(function(e, tp) Debug.Message('quick', tp, Duel.GetCurrentChain(), Duel.GetCurrentPhase()) end)
  c:RegisterEffect(e1)
end"
        )
        .into_boxed_str(),
    );
    run(&Scenario {
        name,
        script,
        cards,
        responses,
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn quick_effect_hint_timing_and_count_limit() {
    // hint timings put the effect in the `spe_count` of the phase windows it is hinted for
    quick_variant(
        "quick hint",
        "e1:SetHintTiming(TIMING_DRAW_PHASE, TIMING_STANDBY_PHASE)",
        &[MZONE0],
        &[
            resp(-1),
            resp(-1),
            resp(5),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
    );
    // after its one activation the effect is neither listed in the windows nor the idle prompt
    quick_variant(
        "quick count limit",
        "e1:SetCountLimit(1)",
        &[MZONE0],
        &[
            resp(-1),
            resp(-1),
            resp(5),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(7),
            resp(-1),
            resp(-1),
        ],
    );
}

#[test]
fn quick_effects_follow_the_damage_step_restrictions() {
    let m = || resp(-1);
    let mut r = vec![
        m(),
        m(),
        m(),
        m(),
        resp(7),
        m(),
        m(),
        m(),
        m(),
        m(),
        m(),
        m(),
        resp(6),
        m(),
        m(),
        m(),
        resp(1),
        vec![2, 0, 0, 0, 1, 0, 0, 0, 0],
    ];
    r.extend((0..14).map(|_| m()));
    quick_variant("quick battle", "", &[MZONE0, OPP_MZONE], &r);
}

#[test]
fn a_quick_effect_activated_in_a_phase_window_restarts_the_window() {
    quick_variant(
        "quick in phase window",
        "e1:SetCountLimit(1)",
        &[MZONE0],
        &[resp(0), resp(-1), resp(-1), resp(-1), resp(-1)],
    );
}

fn event_quick(
    name: &'static str,
    kind: &'static str,
    code: &'static str,
    extra: &'static str,
    cards: &'static [Card],
    responses: &[Vec<u8>],
) {
    let script: &'static str = Box::leak(
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType({kind}) e1:SetCode({code}) e1:SetRange(LOCATION_MZONE)
  {extra}
  e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('quick', tp, ep, ev, r, rp, eg and eg:GetCount(), Duel.GetCurrentChain()) end)
  c:RegisterEffect(e1)
end"
        )
        .into_boxed_str(),
    );
    run(&Scenario {
        name,
        script,
        cards,
        responses,
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

const HAND_MONSTER: Card = Card {
    team: 0,
    code: 1,
    location: 0x02,
    sequence: 0,
    position: 0x8,
};

#[test]
fn a_quick_effect_keyed_by_an_event_is_offered_when_it_is_raised() {
    let m = || resp(-1);
    let mut r = vec![resp(0), vec![0, 0x04, 0], m(), m(), m(), resp(0)];
    r.extend((0..4).map(|_| m()));
    event_quick(
        "quick on summon",
        "EFFECT_TYPE_QUICK_O",
        "EVENT_SUMMON_SUCCESS",
        "",
        &[HAND_MONSTER, OPP_MZONE],
        &r,
    );
}

#[test]
fn delayed_and_forced_quick_effects_keyed_by_an_event() {
    let m = || resp(-1);
    let mut r = vec![resp(0), vec![0, 0x04, 0], m(), m(), m(), resp(0)];
    r.extend((0..4).map(|_| m()));
    event_quick(
        "quick on summon delay",
        "EFFECT_TYPE_QUICK_O",
        "EVENT_SUMMON_SUCCESS",
        "e1:SetProperty(EFFECT_FLAG_DELAY)",
        &[HAND_MONSTER, OPP_MZONE],
        &r,
    );
    let mut r = vec![resp(0), vec![0, 0x04, 0]];
    r.extend((0..6).map(|_| m()));
    event_quick(
        "quick f on summon",
        "EFFECT_TYPE_QUICK_F",
        "EVENT_SUMMON_SUCCESS",
        "",
        &[HAND_MONSTER, OPP_MZONE],
        &r,
    );
}

const NEGATE_SCRIPT: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) Debug.Message('resolved', tp) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_QUICK_O) e2:SetCode(EVENT_CHAINING) e2:SetRange(LOCATION_MZONE)
  e2:SetCondition(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('cond', tp, ev, rp, Duel.IsChainNegatable(ev), Duel.IsChainDisablable(ev)) return rp ~= tp and Duel.IsChainNegatable(ev) end)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('negate', tp, ev, Duel.NegateActivation(ev)) end)
  c:RegisterEffect(e2)
end";

#[test]
fn a_quick_effect_on_chaining_negates_the_activation() {
    run(&Scenario {
        name: "negate activation",
        script: NEGATE_SCRIPT,
        cards: &[MZONE0, OPP_MZONE],
        responses: &[resp(5), resp(0), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x4b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn global_cannot_inactivate_blocks_the_negation() {
    let script: &'static str = Box::leak(
        NEGATE_SCRIPT
            .replace(
                "  c:RegisterEffect(e2)\nend",
                "  c:RegisterEffect(e2)\n  local e3 = Effect.CreateEffect(c)\n  e3:SetType(EFFECT_TYPE_FIELD) e3:SetCode(EFFECT_CANNOT_INACTIVATE)\n  e3:SetValue(function(e, ct) Debug.Message('inactivate value', ct) return ct == 1 end)\n  Duel.RegisterEffect(e3, 0)\n  local e4 = Effect.CreateEffect(c)\n  e4:SetType(EFFECT_TYPE_FIELD) e4:SetCode(EFFECT_CANNOT_DISEFFECT)\n  e4:SetValue(function(e, ct) Debug.Message('diseffect value', ct) return false end)\n  Duel.RegisterEffect(e4, 0)\nend",
            )
            .into_boxed_str(),
    );
    assert!(script.contains("inactivate value"));
    run(&Scenario {
        name: "cannot inactivate",
        script,
        cards: &[MZONE0, OPP_MZONE],
        responses: &[resp(5), resp(0), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn forced_triggers_on_chaining_and_chain_solved_agree_with_the_oracle() {
    run(&Scenario {
        name: "chaining trigger",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) Debug.Message('resolved', tp) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_F) e2:SetCode(EVENT_CHAINING) e2:SetRange(LOCATION_MZONE)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('chaining trigger', tp, ep, ev, rp) end)
  c:RegisterEffect(e2)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_F) e3:SetCode(EVENT_CHAIN_SOLVED) e3:SetRange(LOCATION_MZONE)
  e3:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('solved trigger', tp, ep, ev, rp) end)
  c:RegisterEffect(e3)
end",
        cards: &[MZONE0, OPP_MZONE],
        responses: &[resp(5), resp(-1), resp(-1), resp(0), resp(0), resp(-1), resp(-1), resp(0), resp(0), resp(0), resp(0), resp(0), resp(0), resp(0)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

fn negate_variant(
    name: &'static str,
    op: &'static str,
    e1_extra: &'static str,
    responses: &[Vec<u8>],
    expect: &'static [u8],
) {
    let script: &'static str = Box::leak(
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  {e1_extra}
  e1:SetOperation(function(e, tp) Debug.Message('resolved', tp) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_QUICK_O) e2:SetCode(EVENT_CHAINING) e2:SetRange(LOCATION_MZONE)
  e2:SetCondition(function(e, tp, eg, ep, ev, re, r, rp) return rp ~= tp end)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('negate', tp, ev, {op}(ev)) end)
  c:RegisterEffect(e2)
end"
        )
        .into_boxed_str(),
    );
    run(&Scenario {
        name,
        script,
        cards: &[MZONE0, OPP_MZONE],
        responses,
        expect,
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn negating_the_effect_disables_the_link_and_negating_restores_oath_counts() {
    negate_variant(
        "negate effect",
        "Duel.NegateEffect",
        "",
        &[resp(5), resp(0), resp(-1), resp(-1), resp(-1), resp(-1)],
        &[0x0b, 0x4c],
    );
    // a once-per-turn effect (code-counted oath) can be activated again after its activation was negated
    negate_variant(
        "negate oath",
        "Duel.NegateActivation",
        "e1:SetCountLimit(1, id, EFFECT_COUNT_CODE_OATH)",
        &[
            resp(5),
            resp(0),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(5),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        &[0x0b, 0x4b],
    );
}

#[test]
fn replacing_a_chain_operation_and_negating_related_chains() {
    let r = || vec![resp(5), resp(0), resp(-1), resp(-1), resp(-1), resp(-1)];
    negate_variant(
        "change operation",
        "(function(n) Duel.ChangeChainOperation(n, function() Debug.Message('replaced') end) return 0 end)",
        "",
        &r(),
        &[0x0b],
    );
    negate_variant(
        "negate related chain",
        "(function(n) Duel.NegateRelatedChain(re:GetHandler(), RESET_TURN_SET) return 0 end)",
        "",
        &r(),
        &[0x0b, 0x4c],
    );
}

fn chain_limit_variant(name: &'static str, native: &'static str, responses: &[Vec<u8>]) {
    let script: &'static str = Box::leak(
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk) if chk == 0 then return true end {native}(function(re2, rp2, tp2) Debug.Message('limit', rp2, tp2) return tp2 == rp2 end) end)
  e1:SetOperation(function(e, tp) Debug.Message('resolved', tp) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_QUICK_O) e2:SetCode(EVENT_CHAINING) e2:SetRange(LOCATION_MZONE)
  e2:SetCondition(function(e, tp, eg, ep, ev, re, r, rp) return rp ~= tp end)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('negate', tp, ev, Duel.NegateActivation(ev)) end)
  c:RegisterEffect(e2)
end"
        )
        .into_boxed_str(),
    );
    run(&Scenario {
        name,
        script,
        cards: &[MZONE0, OPP_MZONE],
        responses,
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn chain_limits_block_the_opponents_chaining() {
    chain_limit_variant(
        "chain limit",
        "Duel.SetChainLimit",
        &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
    );
    chain_limit_variant(
        "chain limit till end",
        "Duel.SetChainLimitTillChainEnd",
        &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
    );
}

#[test]
fn custom_activity_counters_count_summons_and_chain_links() {
    let script: &'static str = "function s.initial_effect(c)
  Duel.AddCustomActivityCounter(1001, ACTIVITY_SUMMON, function(c) return false end)
  Duel.AddCustomActivityCounter(1002, ACTIVITY_NORMALSUMMON, function(c) return true end)
  Duel.AddCustomActivityCounter(1003, ACTIVITY_CHAIN, function(re, tp, cid) return false end)
  local f = Effect.CreateEffect(c)
  f:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS)
  f:SetCode(EVENT_SUMMON_SUCCESS)
  f:SetOperation(function(e, tp) Debug.Message('counts', Duel.GetCustomActivityCount(1001, 0, ACTIVITY_SUMMON), Duel.GetCustomActivityCount(1001, 1, ACTIVITY_SUMMON), Duel.GetCustomActivityCount(1002, 0, ACTIVITY_NORMALSUMMON), Duel.GetCustomActivityCount(1003, 0, ACTIVITY_CHAIN)) end)
  c:RegisterEffect(f)
end";
    run(&Scenario {
        name: "custom counters summon",
        script,
        cards: &[Card {
            team: 0,
            code: 0,
            location: 0x02,
            sequence: 0,
            position: 0x8,
        }],
        responses: &[
            resp(0),
            vec![0, 0x04, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x3c],
        activations: None,
        draws: (0, 0),
    });
    let script: &'static str = "function s.initial_effect(c)
  Duel.AddCustomActivityCounter(1001, ACTIVITY_CHAIN, function(re, tp, cid) return false end)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp) Debug.Message('resolved', Duel.GetCustomActivityCount(1001, 0, ACTIVITY_CHAIN), Duel.GetCustomActivityCount(1001, 1, ACTIVITY_CHAIN)) end)
  c:RegisterEffect(e1)
end";
    run(&Scenario {
        name: "custom counters chain",
        script,
        cards: &[MZONE0],
        responses: &[resp(5), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn battle_and_chain_state_queries_match() {
    run(&Scenario {
        name: "state queries",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_F)
  e:SetCode(EVENT_DESTROYED)
  e:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    local a, d = Duel.GetAttacker(), Duel.GetAttackTarget()
    local m0, m1 = Duel.GetBattleMonster(0)
    Debug.Message('state', Duel.IsChainSolving(), Duel.CheckPhaseActivity(), Duel.GetReasonPlayer(), Duel.IsBattlePhase(), a and a:GetControler(), d and d:GetControler(), m0 and m0:GetControler(), m1 and m1:GetControler())
  end)
  c:RegisterEffect(e)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn duel_release_sends_monsters_to_the_grave_as_a_cost_or_effect() {
    run(&Scenario {
        name: "release",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFirstMatchingCard(nil, tp, 0, LOCATION_MZONE, nil)
    Debug.Message('release', Duel.Release(tc, REASON_EFFECT), Duel.GetOperatedGroup():GetCount(), tc:GetLocation(), tc:GetReason(), Duel.Release(tc, REASON_EFFECT))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0, OPP_MZONE],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn duel_change_position_turns_monsters_and_flips_them_up() {
    let script: &'static str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE)
    local tc = g:GetFirst()
    Debug.Message('before', tc:GetPosition())
    Debug.Message('changed', Duel.ChangePosition(g, POS_FACEUP_DEFENSE, POS_FACEUP_ATTACK, POS_FACEDOWN_DEFENSE, POS_FACEUP_DEFENSE), Duel.GetOperatedGroup():GetCount(), tc:GetPosition())
    Debug.Message('again', Duel.ChangePosition(tc, POS_FACEUP_ATTACK, POS_FACEUP_ATTACK, POS_FACEUP_ATTACK, POS_FACEUP_ATTACK), tc:GetPosition())
  end)
  c:RegisterEffect(e1)
end";
    for (name, pos) in [
        ("change pos faceup attack", 0x1u32),
        ("change pos facedown defense", 0x8),
        ("change pos faceup defense", 0x4),
    ] {
        run(&Scenario {
            name,
            script,
            cards: &[
                MZONE0,
                Card {
                    team: 1,
                    code: 1,
                    location: 0x04,
                    sequence: 0,
                    position: pos,
                },
            ],
            responses: &[resp(5), resp(-1), resp(-1), resp(-1)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        });
    }
}

#[test]
fn discarding_and_shuffling_the_deck() {
    let deck = |code: u32, sequence: u32| Card {
        team: 0,
        code,
        location: 0x01,
        sequence,
        position: 0x8,
    };
    run(&Scenario {
        name: "discard deck",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    Debug.Message('discarded', Duel.DiscardDeck(tp, 2, REASON_EFFECT), Duel.GetOperatedGroup():GetCount(), Duel.GetFieldGroupCount(tp, LOCATION_DECK, 0), Duel.GetFieldGroupCount(tp, LOCATION_GRAVE, 0))
    Duel.ShuffleDeck(tp)
    Duel.ShuffleExtra(tp)
    Duel.ShuffleHand(tp)
    Debug.Message('after', Duel.DiscardDeck(tp, 5, REASON_EFFECT), Duel.GetFieldGroupCount(tp, LOCATION_DECK, 0))
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_F) e2:SetCode(EVENT_TO_GRAVE) e2:SetProperty(EFFECT_FLAG_DELAY)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('to grave', tp, r, rp) end)
  c:RegisterEffect(e2)
end",
        cards: &[MZONE0, deck(1, 0), deck(1, 0), deck(0, 0)],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn duel_sendto_banishes_and_returns_cards_and_remove_cards_drops_them() {
    let opp = |sequence: u32| Card {
        team: 1,
        code: 1,
        location: 0x04,
        sequence,
        position: 0x1,
    };
    run(&Scenario {
        name: "sendto",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE)
    local list = {}
    local tc = g:GetFirst()
    while tc do list[#list + 1] = tc tc = g:GetNext() end
    local r1 = Duel.Sendto(list[1], LOCATION_REMOVED, REASON_EFFECT, POS_FACEDOWN)
    Debug.Message('removed', r1, list[1]:GetLocation(), list[1]:GetPosition(), list[1]:GetReason())
    local r2 = Duel.Sendto(list[2], LOCATION_HAND, REASON_EFFECT, POS_FACEUP, 1 - tp)
    Debug.Message('hand', r2, list[2]:GetLocation(), list[2]:GetControler())
    Duel.RemoveCards(list[3])
    Debug.Message('dropped', list[3]:GetLocation(), Duel.GetFieldGroupCount(tp, 0, LOCATION_MZONE))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0, opp(0), opp(1), opp(2)],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn random_numbers_and_location_checks_match() {
    run(&Scenario {
        name: "random and location",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    Debug.Message('random', Duel.GetRandomNumber(10), Duel.GetRandomNumber(5, 9), Duel.GetRandomNumber(100000), Duel.GetPlayersCount(tp))
    Debug.Message('where', Duel.CheckLocation(tp, LOCATION_MZONE, 0), Duel.CheckLocation(tp, LOCATION_MZONE, 1), Duel.CheckLocation(tp, LOCATION_SZONE, 2), Duel.CheckLocation(1 - tp, LOCATION_MZONE, 0), Duel.CheckLocation(tp, LOCATION_MZONE, 5), Duel.CheckLocation(tp, LOCATION_MZONE, 6))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0, OPP_MZONE],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn group_select_filter_select_random_select_and_class_count() {
    run(&Scenario {
        name: "group select",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, LOCATION_MZONE)
    Debug.Message('classes', g:GetClassCount(Card.GetCode), g:GetClassCount(function(c, k) return c:GetControler() * k end, 5))
    local g1 = g:Select(tp, 1, 2, nil)
    Debug.Message('picked', g1:GetCount())
    local g2 = g:FilterSelect(tp, function(c, a) Debug.Message('filter', a) return true end, 0, 1, true, g1:GetFirst(), 9)
    Debug.Message('second', g2 == nil, g2 and g2:GetCount())
    local g3 = g:RandomSelect(tp, 1)
    Debug.Message('random', g3:GetCount(), g3:GetFirst():GetControler(), g:RandomSelect(tp, 5):GetCount(), g:RandomSelect(tp, 0):GetCount())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[SPELL_HAND, MZONE1, OPP_MZONE],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1)],
        expect: &[0x0b, 0x32],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn hints_confirmations_and_possible_operation_info() {
    let deck = |sequence: u32| Card {
        team: 0,
        code: 1,
        location: 0x01,
        sequence,
        position: 0x8,
    };
    run(&Scenario {
        name: "hints and possible info",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, LOCATION_MZONE)
    Duel.HintSelection(g)
    Duel.HintSelection(g:GetFirst(), false)
    local top = Duel.ConfirmDecktop(tp, 3)
    Debug.Message('top', top:GetCount(), top:GetFirst():GetLocation(), Duel.ConfirmDecktop(1 - tp, 2):GetCount(), Duel.ConfirmDecktop(tp, 500):GetCount())
    Duel.DisableShuffleCheck()
    Duel.DisableShuffleCheck(false)
    local ct = Duel.GetCurrentChain()
    Duel.SetPossibleOperationInfo(ct, CATEGORY_DESTROY, g, 2, tp, 5)
    Duel.SetPossibleOperationInfo(ct, CATEGORY_DRAW, nil, 1, 1, 0)
    local ok, cg, n, p, param = Duel.GetPossibleOperationInfo(ct, CATEGORY_DESTROY)
    Debug.Message('possible', ok, cg and cg:GetCount(), n, p, param, Duel.GetPossibleOperationInfo(ct, CATEGORY_DRAW))
    Debug.Message('absent', Duel.GetPossibleOperationInfo(ct, CATEGORY_TOHAND), (Duel.GetOperationInfo(ct, CATEGORY_DESTROY)), (Duel.GetPossibleOperationInfo(ct + 4, CATEGORY_DESTROY)))
  end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0, OPP_MZONE, deck(0), deck(0)],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn revive_limit_unsummonable_and_spsummon_condition() {
    let grave = Card {
        team: 0,
        code: 0,
        location: 0x10,
        sequence: 0,
        position: 0x1,
    };
    run(&Scenario {
        name: "revive limit",
        script: "function s.initial_effect(c)
  c:EnableReviveLimit()
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_SINGLE) e0:SetCode(EFFECT_SPSUMMON_CONDITION)
  e0:SetProperty(EFFECT_FLAG_CANNOT_DISABLE + EFFECT_FLAG_UNCOPYABLE)
  e0:SetValue(function(e, se, sp, st, spos, tgp) Debug.Message('cond', se ~= nil, sp, st, spos, tgp) return true end)
  c:RegisterEffect(e0)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local hand = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    local gy = Duel.GetFieldGroup(tp, LOCATION_GRAVE, 0):GetFirst()
    for _, mc in ipairs({hand, gy}) do
      Debug.Message('can', mc:GetLocation(), mc:IsCanBeSpecialSummoned(e, 0, tp, false, false), mc:IsCanBeSpecialSummoned(e, 0, tp, true, false), mc:IsCanBeSpecialSummoned(e, 0, tp, false, true), mc:IsCanBeSpecialSummoned(e, 0, tp, true, true), mc:IsSummonableCard(), mc:IsStatus(STATUS_PROC_COMPLETE))
    end
    Debug.Message('ss hand', Duel.SpecialSummon(hand, 0, tp, tp, false, false, POS_FACEUP_ATTACK), hand:GetLocation())
    Debug.Message('ss gy', Duel.SpecialSummon(gy, 0, tp, tp, false, false, POS_FACEUP_ATTACK), gy:GetLocation())
    gy:CompleteProcedure()
    Debug.Message('complete', gy:IsStatus(STATUS_PROC_COMPLETE), gy:IsCanBeSpecialSummoned(e, 0, tp, false, false))
    Debug.Message('ss gy2', Duel.SpecialSummon(gy, 0, tp, tp, false, false, POS_FACEUP_ATTACK), gy:GetLocation())
    Debug.Message('ss hand2', Duel.SpecialSummon(hand, 0, tp, tp, true, false, POS_FACEUP_ATTACK), hand:GetLocation())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[MZONE0, Card { team: 0, code: 0, location: 0x02, sequence: 0, position: 0x8 }, grave],
        responses: &[resp(5), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    });
}

#[test]
fn field_triggers_on_summon_and_graveyard_events() {
    run(&Scenario {
        name: "field triggers",
        script: "function s.initial_effect(c)
  for _, code in ipairs({EVENT_SUMMON_SUCCESS, EVENT_TO_GRAVE, EVENT_SPSUMMON_SUCCESS, EVENT_MOVE}) do
    local e = Effect.CreateEffect(c)
    e:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_TRIGGER_F) e:SetCode(code) e:SetRange(LOCATION_MZONE) e:SetProperty(EFFECT_FLAG_DELAY)
    e:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('field', code, eg:GetCount(), ep, ev, r, rp) end)
    c:RegisterEffect(e)
  end
  local o = Effect.CreateEffect(c)
  o:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_TRIGGER_O) o:SetCode(EVENT_SUMMON_SUCCESS) o:SetRange(LOCATION_MZONE) o:SetProperty(EFFECT_FLAG_DELAY)
  o:SetOperation(function(e) Debug.Message('optional') end)
  c:RegisterEffect(o)
end",
        cards: &[MZONE0, HAND_MONSTER],
        responses: &[resp(0), vec![0, 0x04, 1], resp(-1), resp(-1), resp(0), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn field_triggers_on_send_to_events_optional_and_non_delayed() {
    let victim = Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: 1,
        position: 0x1,
    };
    run(&Scenario {
        name: "field send-to triggers",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):Filter(Card.IsCode, nil, 0, 1)
    Debug.Message('sent', Duel.SendtoGrave(Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):Filter(function(c) return c ~= e:GetHandler() end, nil), REASON_EFFECT))
    Debug.Message('after')
  end)
  c:RegisterEffect(e1)
  local o = Effect.CreateEffect(c)
  o:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_TRIGGER_O) o:SetCode(EVENT_TO_GRAVE) o:SetRange(LOCATION_MZONE)
  o:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('optional grave', eg:GetCount(), ep, ev, r, rp) end)
  c:RegisterEffect(o)
  local f = Effect.CreateEffect(c)
  f:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_TRIGGER_F) f:SetCode(EVENT_LEAVE_FIELD) f:SetRange(LOCATION_MZONE) f:SetProperty(EFFECT_FLAG_DELAY)
  f:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('forced leave', eg:GetCount(), ep, ev, r, rp) end)
  c:RegisterEffect(f)
  local m = Effect.CreateEffect(c)
  m:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_TRIGGER_F) m:SetCode(EVENT_REMOVE) m:SetRange(LOCATION_MZONE)
  m:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('forced remove') end)
  c:RegisterEffect(m)
end",
        cards: &[MZONE0, victim],
        responses: &[resp(5), resp(-1), resp(-1), resp(0), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

const CONTROL_SCRIPT: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE)
    local tc = g:GetFirst()
    Debug.Message('can', tc:IsAbleToChangeControler(), tc:IsControlerCanBeChanged(), tc:IsControlerCanBeChanged(true, 0x1))
    Debug.Message('got', Duel.GetControl(g, tp, PHASE_END, 1), tc:GetControler(), tc:GetOwner(), tc:GetPreviousControler(), tc:GetSequence())
    Debug.Message('again', Duel.GetControl(tc, tp))
  end)
  c:RegisterEffect(e1)
  local f = Effect.CreateEffect(c)
  f:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_TRIGGER_F) f:SetCode(EVENT_CONTROL_CHANGED) f:SetRange(LOCATION_MZONE) f:SetProperty(EFFECT_FLAG_DELAY)
  f:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('changed', eg:GetCount(), ep, ev, r, rp) end)
  c:RegisterEffect(f)
end";

#[test]
fn get_control_until_the_end_phase_returns_the_monster() {
    run(&Scenario {
        name: "get control",
        script: CONTROL_SCRIPT,
        cards: &[MZONE0, OPP_MZONE],
        responses: &[
            resp(5),
            resp(-1),
            resp(-1),
            vec![0, 0x04, 1],
            resp(0),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(7),
            resp(-1),
            vec![1, 0x04, 0],
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn get_control_with_a_full_field_destroys_the_target_by_rule() {
    let filler = |seq: u32| Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: seq,
        position: 0x1,
    };
    run(&Scenario {
        name: "get control full field",
        script: CONTROL_SCRIPT,
        cards: &[
            MZONE0,
            filler(1),
            filler(2),
            filler(3),
            filler(4),
            OPP_MZONE,
        ],
        responses: &[resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

const PHASE_EVENTS_SCRIPT: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_PHASE + PHASE_END) e1:SetRange(LOCATION_MZONE) e1:SetCountLimit(1)
  e1:SetOperation(function(e, tp) Debug.Message('end phase', tp, Duel.GetTurnPlayer(), Duel.GetCurrentPhase()) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_TRIGGER_F) e2:SetCode(EVENT_PHASE + PHASE_STANDBY) e2:SetRange(LOCATION_MZONE) e2:SetCountLimit(1)
  e2:SetOperation(function(e, tp) Debug.Message('standby forced', tp, Duel.GetTurnPlayer()) end)
  c:RegisterEffect(e2)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START + PHASE_MAIN1) e3:SetRange(LOCATION_MZONE)
  e3:SetOperation(function(e, tp) Debug.Message('main1 start', tp, Duel.GetCurrentPhase()) end)
  c:RegisterEffect(e3)
  local e4 = Effect.CreateEffect(c)
  e4:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_TRIGGER_O) e4:SetCode(EVENT_PHASE + PHASE_DRAW) e4:SetRange(LOCATION_MZONE) e4:SetCountLimit(1)
  e4:SetOperation(function(e, tp) Debug.Message('draw optional', tp) end)
  c:RegisterEffect(e4)
end";

#[test]
fn phase_keyed_continuous_and_trigger_effects() {
    run(&Scenario {
        name: "phase events",
        script: PHASE_EVENTS_SCRIPT,
        cards: &[MZONE0],
        responses: &[
            resp(1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(0),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(7),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x46],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn destroy_honours_indestructible_count_and_destroy_replace_effects() {
    run(&Scenario {
        name: "destroy effects",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    local b = g:GetNext()
    local c3 = g:GetNext()
    local e1 = Effect.CreateEffect(a)
    e1:SetType(EFFECT_TYPE_SINGLE) e1:SetCode(EFFECT_INDESTRUCTABLE_EFFECT)
    e1:SetValue(function(e, re, rp, c) Debug.Message('indes eff', rp) return true end)
    a:RegisterEffect(e1)
    local e4 = Effect.CreateEffect(b)
    e4:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS) e4:SetCode(EFFECT_DESTROY_REPLACE) e4:SetRange(LOCATION_MZONE)
    e4:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
      if chk == 0 then Debug.Message('rep chk0', eg:GetCount()) return true end
      Debug.Message('rep chk1') return true
    end)
    e4:SetOperation(function(e, tp) Debug.Message('rep op') end)
    b:RegisterEffect(e4)
    local e5 = Effect.CreateEffect(c3)
    e5:SetType(EFFECT_TYPE_SINGLE) e5:SetCode(EFFECT_INDESTRUCTABLE_COUNT) e5:SetValue(1)
    c3:RegisterEffect(e5)
    Debug.Message('destructable', a:IsDestructable(e), c3:IsDestructable(e))
    Debug.Message('d1', Duel.Destroy(g, REASON_EFFECT))
    Debug.Message('d2', Duel.Destroy(c3, REASON_EFFECT))
    Debug.Message('left', Duel.GetFieldGroupCount(0, LOCATION_MZONE, 0), Duel.GetFieldGroupCount(0, LOCATION_GRAVE, 0))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[
            Card { team: 0, code: 0, location: 0x04, sequence: 0, position: 0x8 },
            Card { team: 0, code: 1, location: 0x04, sequence: 1, position: 0x8 },
            Card { team: 0, code: 1, location: 0x04, sequence: 2, position: 0x8 },
        ],
        responses: &[resp(7)],
        expect: &[],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn a_destroy_replace_effect_saves_a_card_from_battle_destruction() {
    run(&Scenario {
        name: "battle destroy replace",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS) e:SetCode(EFFECT_DESTROY_REPLACE) e:SetRange(LOCATION_MZONE)
  e:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then Debug.Message('rep chk0', eg:GetCount(), r) return true end
    Debug.Message('rep chk1') return true
  end)
  e:SetOperation(function(e, tp) Debug.Message('rep op', e:GetHandler():GetLocation()) end)
  c:RegisterEffect(e)
  local d = Effect.CreateEffect(c)
  d:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_F) d:SetCode(EVENT_DESTROYED)
  d:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('destroyed', tp, r) end)
  c:RegisterEffect(d)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn battle_destroy_redirect_sends_the_destroyed_monster_elsewhere() {
    run(&Scenario {
        name: "battle destroy redirect",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_MZONE, LOCATION_MZONE)
    local tc = g:GetFirst()
    while tc do
      local e1 = Effect.CreateEffect(tc)
      e1:SetType(EFFECT_TYPE_SINGLE) e1:SetCode(EFFECT_BATTLE_DESTROY_REDIRECT) e1:SetValue(function(e, c) Debug.Message('redirect value', c:GetCode()) return LOCATION_REMOVED end)
      tc:RegisterEffect(e1)
      local d = Effect.CreateEffect(tc)
      d:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_F) d:SetCode(EVENT_REMOVE)
      d:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('removed', tp, r, e:GetHandler():GetLocation()) end)
      tc:RegisterEffect(d)
      local a = Effect.CreateEffect(tc)
      a:SetType(EFFECT_TYPE_SINGLE) a:SetCode(EFFECT_SET_ATTACK_FINAL) a:SetValue(tc:IsControler(0) and 0 or 3000)
      Debug.Message('reg', tc:RegisterEffect(a))
      Debug.Message('atk', tc:GetAttack(), tc:GetBaseAttack())
      tc = g:GetNext()
    end
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn a_level_effect_changes_the_tributes_an_ordinary_summon_needs() {
    run(&Scenario {
        name: "level changes tributes",
        script: "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE) e:SetCode(EFFECT_UPDATE_LEVEL) e:SetValue(3)
  c:RegisterEffect(e)
  Debug.Message('level', c:GetLevel(), c:GetOriginalLevel(), c:IsLevelAbove(7))
end",
        cards: &[
            Card {
                team: 0,
                code: 0,
                location: 0x02,
                sequence: 0,
                position: 0x8,
            },
            MZONE1,
        ],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn send_replace_effects_apply_to_send_to_grave_and_destroy() {
    run(&Scenario {
        name: "send replace",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    local b = g:GetNext()
    local c3 = g:GetNext()
    for _, tc in ipairs({b, c3}) do
      local e4 = Effect.CreateEffect(tc)
      e4:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS) e4:SetCode(EFFECT_SEND_REPLACE) e4:SetRange(LOCATION_MZONE)
      e4:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
        if chk == 0 then Debug.Message('send chk0', eg:GetCount(), r, e:GetHandler():GetCode()) return true end
        Debug.Message('send chk1') return tc == b
      end)
      e4:SetOperation(function(e, tp) Debug.Message('send op', e:GetHandler():GetLocation()) end)
      tc:RegisterEffect(e4)
    end
    Debug.Message('s1', Duel.SendtoGrave(b, REASON_EFFECT))
    Debug.Message('s2', Duel.SendtoGrave(c3, REASON_EFFECT))
    Debug.Message('d1', Duel.Destroy(a, REASON_EFFECT))
    Debug.Message('left', Duel.GetFieldGroupCount(0, LOCATION_MZONE, 0), Duel.GetFieldGroupCount(0, LOCATION_GRAVE, 0))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[
            Card { team: 0, code: 0, location: 0x04, sequence: 0, position: 0x8 },
            Card { team: 0, code: 1, location: 0x04, sequence: 1, position: 0x8 },
            Card { team: 0, code: 1, location: 0x04, sequence: 2, position: 0x8 },
        ],
        responses: &[resp(7)],
        expect: &[],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn release_replace_effects_keep_a_card_on_the_field() {
    run(&Scenario {
        name: "release replace",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    local b = g:GetNext()
    local e4 = Effect.CreateEffect(b)
    e4:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS) e4:SetCode(EFFECT_RELEASE_REPLACE) e4:SetRange(LOCATION_MZONE)
    e4:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
      if chk == 0 then Debug.Message('rel chk0', eg:GetCount(), r) return true end
      Debug.Message('rel chk1') return true
    end)
    e4:SetOperation(function(e, tp) Debug.Message('rel op') end)
    b:RegisterEffect(e4)
    Debug.Message('r1', Duel.Release(g, REASON_EFFECT))
    Debug.Message('left', Duel.GetFieldGroupCount(0, LOCATION_MZONE, 0), Duel.GetFieldGroupCount(0, LOCATION_GRAVE, 0))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[
            Card { team: 0, code: 0, location: 0x04, sequence: 0, position: 0x8 },
            Card { team: 0, code: 1, location: 0x04, sequence: 1, position: 0x8 },
        ],
        responses: &[resp(7)],
        expect: &[],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn target_filter_pieces_of_a_summon_success_trap_agree() {
    run(&Scenario {
        name: "summon trap filter pieces",
        script: "function s.initial_effect(c)
  if c:IsLocation(LOCATION_DECK) then return end
  local f = Effect.CreateEffect(c)
  f:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
  f:SetCode(EVENT_SUMMON_SUCCESS)
  f:SetOperation(function(e, tp, eg, ep, ev)
    local tc = eg:GetFirst()
    while tc do
      Debug.Message('pieces', tc:IsFaceup(), tc:IsLocation(LOCATION_MZONE), tc:IsAttackBelow(2000), tc:IsCanBeEffectTarget(e), tc:IsControler(tp),
        Duel.IsExistingMatchingCard(Card.IsCode, tp, LOCATION_HAND|LOCATION_DECK, 0, 1, nil, tc:GetCode()),
        Duel.GetFieldGroupCount(tc:GetControler(), LOCATION_HAND|LOCATION_DECK, 0), tc:GetAttack(), eg:GetCount())
      local tg = eg:Filter(function(c) return c:IsFaceup() end, nil)
      Debug.Message('filter', #tg, tg:IsContains(tc))
      tc = eg:GetNext()
    end
  end)
  Duel.RegisterEffect(f, 0)
end",
        cards: &[Card { team: 0, code: 0, location: 0x02, sequence: 0, position: 0x8 }, Card { team: 0, code: 0, location: 0x01, sequence: 0, position: 0x8 }],
        responses: &[resp(0), vec![0, 0x04, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x3c],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn a_card_target_trap_on_summon_success_is_offered_after_a_summon() {
    run(&Scenario {
        name: "summon trap activation",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetCategory(CATEGORY_DESTROY)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetProperty(EFFECT_FLAG_CARD_TARGET)
  e1:SetCode(EVENT_SUMMON_SUCCESS)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk, chkc)
    local tg = eg:Filter(function(c) return c:IsFaceup() and c:IsLocation(LOCATION_MZONE) and c:IsAttackBelow(2000) and c:IsCanBeEffectTarget(e) end, nil)
    Debug.Message('target', chk, #tg, chkc ~= nil)
    if chkc then return tg:IsContains(chkc) end
    if chk == 0 then return #tg > 0 end
    local tc = tg:GetFirst()
    Duel.SetTargetCard(tc)
  end)
  e1:SetOperation(function(e, tp) Debug.Message('trap op', Duel.GetFirstTarget():GetCode()) end)
  c:RegisterEffect(e1)
end",
        cards: &[Card { team: 0, code: 0, location: 0x08, sequence: 0, position: 0x8 }, Card { team: 0, code: 1, location: 0x02, sequence: 0, position: 0x8 }],
        responses: &[resp(0), vec![0, 0x04, 0], resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn chain_destruction_real_card_is_offered_after_a_summon() {
    run_with(
        &Scenario {
            name: "chain destruction real",
            script: "",
            cards: &[
                Card {
                    team: 0,
                    code: 0,
                    location: 0x08,
                    sequence: 0,
                    position: 0x8,
                },
                Card {
                    team: 0,
                    code: 1,
                    location: 0x02,
                    sequence: 0,
                    position: 0x8,
                },
            ],
            responses: &[
                resp(0),
                vec![0, 0x04, 0],
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        Some(1248895),
    );
}

#[test]
fn indestructable_by_battle_keeps_the_monster_on_the_field() {
    run(&Scenario {
        name: "indestructable battle",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_MZONE, LOCATION_MZONE)
    local tc = g:GetFirst()
    while tc do
      local e1 = Effect.CreateEffect(tc)
      e1:SetType(EFFECT_TYPE_SINGLE) e1:SetCode(EFFECT_INDESTRUCTABLE_BATTLE) e1:SetValue(function(e, c) Debug.Message('ind value', c:GetCode()) return 1 end)
      tc:RegisterEffect(e1)
      local a = Effect.CreateEffect(tc)
      a:SetType(EFFECT_TYPE_SINGLE) a:SetCode(EFFECT_SET_ATTACK_FINAL) a:SetValue(tc:IsControler(0) and 3000 or 0)
      tc:RegisterEffect(a)
      tc = g:GetNext()
    end
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn release_restrictions_agree_with_the_oracle() {
    run(&Scenario {
        name: "release restrictions",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_MZONE, LOCATION_MZONE)
    local tc = g:GetFirst()
    Debug.Message('before', tc:IsReleasable(), tc:IsReleasableByEffect(), Duel.IsPlayerCanRelease(0, tc), Duel.IsPlayerCanRelease(0))
    local e1 = Effect.CreateEffect(tc)
    e1:SetType(EFFECT_TYPE_SINGLE) e1:SetCode(EFFECT_UNRELEASABLE_EFFECT)
    e1:SetValue(function(e, re, rp, c) Debug.Message('unrel eff', rp, c:GetCode()) return true end)
    tc:RegisterEffect(e1)
    Debug.Message('after effect', tc:IsReleasable(), tc:IsReleasableByEffect(), tc:IsReleasableByEffect(e, 1))
    local e3 = Effect.CreateEffect(tc)
    e3:SetType(EFFECT_TYPE_FIELD) e3:SetCode(EFFECT_CANNOT_RELEASE)
    e3:SetProperty(EFFECT_FLAG_PLAYER_TARGET) e3:SetTargetRange(1, 0)
    e3:SetTarget(function(e, c, p, r, re) Debug.Message('cannot release', c:GetCode(), p, r, re ~= nil) return r == REASON_COST end)
    Duel.RegisterEffect(e3, 0)
    Debug.Message('player', tc:IsReleasable(), tc:IsReleasable(REASON_EFFECT), Duel.IsPlayerCanRelease(0, tc), Duel.IsPlayerCanRelease(0, tc, REASON_EFFECT), Duel.IsPlayerCanRelease(0))
    local e4 = Effect.CreateEffect(tc)
    e4:SetType(EFFECT_TYPE_SINGLE) e4:SetCode(EFFECT_UNRELEASABLE_NONSUM)
    tc:RegisterEffect(e4)
    Debug.Message('nonsum', tc:IsReleasable(REASON_EFFECT), Duel.Release(tc, REASON_EFFECT))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn remain_field_keeps_a_resolved_spell_on_the_field() {
    run(&Scenario {
        name: "remain field",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp) Debug.Message('operation', tp, e:GetHandler():GetLocation()) end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_SINGLE)
  e2:SetCode(EFFECT_REMAIN_FIELD)
  c:RegisterEffect(e2)
end",
        cards: &[SPELL_HAND],
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b, 0x32, 0x46, 0x47, 0x49, 0x4a],
        activations: Some(1),
        draws: (0, 0),
    });
}

#[test]
fn cannot_send_restrictions_agree_with_the_oracle() {
    run(&Scenario {
        name: "cannot send",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_MZONE, LOCATION_MZONE)
    local tc = g:GetFirst()
    Debug.Message('before', tc:IsAbleToHand(), tc:IsAbleToGrave(), tc:IsAbleToRemove(), tc:IsAbleToDeck(), tc:IsAbleToExtra())
    local e1 = Effect.CreateEffect(tc)
    e1:SetType(EFFECT_TYPE_SINGLE) e1:SetCode(EFFECT_CANNOT_TO_HAND)
    e1:SetValue(function(e, c, p, r, re) Debug.Message('hand value', c:GetCode(), p, r, re ~= nil) return r == REASON_COST end)
    tc:RegisterEffect(e1)
    local e5 = Effect.CreateEffect(tc)
    e5:SetType(EFFECT_TYPE_SINGLE) e5:SetCode(EFFECT_CANNOT_REMOVE)
    e5:SetValue(function(e, c, pos, p, r, re) Debug.Message('remove value', pos, p, r) return pos == POS_FACEDOWN end)
    tc:RegisterEffect(e5)
    Debug.Message('card', tc:IsAbleToHand(), tc:IsAbleToHand(0, REASON_COST), tc:IsAbleToRemove(), tc:IsAbleToRemove(0, POS_FACEDOWN, REASON_EFFECT))
    local e3 = Effect.CreateEffect(tc)
    e3:SetType(EFFECT_TYPE_FIELD) e3:SetCode(EFFECT_CANNOT_TO_GRAVE)
    e3:SetProperty(EFFECT_FLAG_PLAYER_TARGET) e3:SetTargetRange(1, 0)
    e3:SetTarget(function(e, c, p, r, re) Debug.Message('grave target', c:GetCode(), p, r, re ~= nil) return r == REASON_COST end)
    Duel.RegisterEffect(e3, 0)
    local e4 = Effect.CreateEffect(tc)
    e4:SetType(EFFECT_TYPE_FIELD) e4:SetCode(EFFECT_CANNOT_TO_DECK)
    e4:SetProperty(EFFECT_FLAG_PLAYER_TARGET) e4:SetTargetRange(1, 0)
    e4:SetTarget(function(e, c, p, re, r) Debug.Message('deck target', p, re ~= nil, r) return true end)
    Duel.RegisterEffect(e4, 0)
    Debug.Message('player', tc:IsAbleToGrave(), tc:IsAbleToGrave(REASON_COST), Duel.IsPlayerCanSendtoGrave(0, tc), Duel.IsPlayerCanSendtoGrave(0, tc, REASON_COST), Duel.IsPlayerCanSendtoDeck(0, tc), Duel.IsPlayerCanSendtoDeck(0), tc:IsAbleToDeck(), tc:IsAbleToHand())
    Debug.Message('send', Duel.SendtoGrave(tc, REASON_COST), Duel.SendtoHand(tc, nil, REASON_EFFECT), tc:GetLocation())
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn field_race_and_attribute_changes_agree_with_the_oracle() {
    run(&Scenario {
        name: "field race change",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(0, LOCATION_MZONE, 0):GetFirst()
    Debug.Message('before', tc:GetRace(), tc:GetAttribute())
    local e1 = Effect.CreateEffect(tc)
    e1:SetType(EFFECT_TYPE_FIELD) e1:SetCode(EFFECT_CHANGE_RACE) e1:SetRange(LOCATION_MZONE)
    e1:SetTargetRange(LOCATION_MZONE, 0) e1:SetValue(RACE_PYRO)
    e1:SetCondition(function(e) Debug.Message('cond') return true end)
    e1:SetTarget(function(e, c) Debug.Message('tgt', c:GetCode()) return true end)
    tc:RegisterEffect(e1)
    local e3 = Effect.CreateEffect(tc)
    e3:SetType(EFFECT_TYPE_FIELD) e3:SetCode(EFFECT_CHANGE_ATTRIBUTE) e3:SetRange(LOCATION_MZONE)
    e3:SetTargetRange(LOCATION_MZONE, 0) e3:SetValue(ATTRIBUTE_FIRE)
    tc:RegisterEffect(e3)
    Debug.Message('after', tc:GetRace(), tc:GetAttribute(), tc:IsRace(RACE_PYRO))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn cannot_sset_agrees_with_the_oracle() {
    run(&Scenario {
        name: "cannot sset",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(0, LOCATION_HAND, 0):GetFirst()
    Debug.Message('before', tc:IsSSetable())
    local e1 = Effect.CreateEffect(tc)
    e1:SetType(EFFECT_TYPE_FIELD) e1:SetCode(EFFECT_CANNOT_SSET)
    e1:SetProperty(EFFECT_FLAG_PLAYER_TARGET) e1:SetTargetRange(1, 0)
    e1:SetTarget(function(e, c, p) Debug.Message('sset target', c:GetCode(), p) return true end)
    Duel.RegisterEffect(e1, 0)
    Debug.Message('after', tc:IsSSetable(), Duel.SSet(0, tc))
  end)
  Duel.RegisterEffect(e2, 0)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_ACTIVATE) e3:SetCode(EVENT_FREE_CHAIN)
  c:RegisterEffect(e3)
end",
        cards: &[SPELL_HAND],
        responses: &[resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn single_range_property_effects_follow_the_range() {
    run(&Scenario {
        name: "single range",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(0, LOCATION_MZONE, 0):GetFirst()
    local ea = Effect.CreateEffect(tc)
    ea:SetType(EFFECT_TYPE_SINGLE) ea:SetProperty(EFFECT_FLAG_SINGLE_RANGE) ea:SetRange(LOCATION_MZONE)
    ea:SetCode(EFFECT_UPDATE_ATTACK) ea:SetValue(500)
    tc:RegisterEffect(ea)
    local eb = Effect.CreateEffect(tc)
    eb:SetType(EFFECT_TYPE_SINGLE) eb:SetProperty(EFFECT_FLAG_SINGLE_RANGE) eb:SetRange(LOCATION_SZONE)
    eb:SetCode(EFFECT_UPDATE_DEFENSE) eb:SetValue(700)
    tc:RegisterEffect(eb)
    local ec = Effect.CreateEffect(tc)
    ec:SetType(EFFECT_TYPE_SINGLE) ec:SetProperty(EFFECT_FLAG_SINGLE_RANGE) ec:SetRange(LOCATION_MZONE)
    ec:SetCode(EFFECT_CHANGE_RACE) ec:SetValue(RACE_PYRO)
    tc:RegisterEffect(ec)
    Debug.Message('stats', tc:GetAttack(), tc:GetDefense(), tc:GetRace())
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn cannot_change_position_agrees_with_the_oracle() {
    run(&Scenario {
        name: "cannot change position",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_MZONE, 0)
    local tc = g:GetFirst()
    Debug.Message('before', tc:IsCanChangePosition(), tc:IsCanTurnSet())
    local e1 = Effect.CreateEffect(tc)
    e1:SetType(EFFECT_TYPE_SINGLE) e1:SetCode(EFFECT_CANNOT_CHANGE_POSITION)
    tc:RegisterEffect(e1)
    Debug.Message('after', tc:IsCanChangePosition(), tc:IsCanTurnSet())
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn a_global_summon_ban_and_a_draw_trigger_agree() {
    run(&Scenario {
        name: "draw single trigger",
        script: "function s.initial_effect(c)
  local d = Effect.CreateEffect(c)
  d:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_TRIGGER_F) d:SetCode(EVENT_DRAW)
  d:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('drawn', tp, ep, r, e:GetHandler():GetLocation()) end)
  c:RegisterEffect(d)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local b = Effect.CreateEffect(c)
    b:SetType(EFFECT_TYPE_FIELD) b:SetCode(EFFECT_CANNOT_SPECIAL_SUMMON)
    b:SetProperty(EFFECT_FLAG_PLAYER_TARGET) b:SetTargetRange(1, 0)
    Duel.RegisterEffect(b, 0)
    Debug.Message('can', Duel.IsPlayerCanSpecialSummon(0))
    Debug.Message('draw', Duel.Draw(0, 6, REASON_EFFECT))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[Card { team: 0, code: 0, location: 0x01, sequence: 0, position: 0x8 }],
        responses: &[resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn card_attributes_by_code_agree_with_the_oracle() {
    run(&Scenario {
        name: "attributes from code",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local codes = {c:GetCode(), 46986414, 16178681, 89631139, 2857636, 55144522, 1, 0}
    for _, code in ipairs(codes) do
      Debug.Message('code', code, Duel.GetCardAliasFromCode(code), Duel.GetCardTypeFromCode(code), Duel.GetCardLevelFromCode(code), Duel.GetCardAttributeFromCode(code),
        Duel.GetCardRaceFromCode(code), Duel.GetCardAttackFromCode(code), Duel.GetCardDefenseFromCode(code), Duel.GetCardRscaleFromCode(code), Duel.GetCardLscaleFromCode(code), Duel.GetCardLinkMarkerFromCode(code))
    end
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0],
        responses: &[resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn effect_target_restrictions_agree_with_the_oracle() {
    run(&Scenario {
        name: "effect target restrictions",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_MZONE, LOCATION_MZONE)
    local tc = g:GetFirst()
    local re = e
    Debug.Message('before', tc:IsCanBeEffectTarget(re))
    local e1 = Effect.CreateEffect(tc)
    e1:SetType(EFFECT_TYPE_SINGLE) e1:SetCode(EFFECT_CANNOT_BE_EFFECT_TARGET)
    e1:SetValue(function(e, re, rp) Debug.Message('cbet', re == nil, rp, e:GetHandler():GetCode()) return rp == 0 end)
    tc:RegisterEffect(e1)
    Debug.Message('after', tc:IsCanBeEffectTarget(re))
    local e3 = Effect.CreateEffect(c)
    e3:SetType(EFFECT_TYPE_FIELD) e3:SetCode(EFFECT_CANNOT_SELECT_EFFECT_TARGET)
    e3:SetRange(LOCATION_MZONE) e3:SetTargetRange(LOCATION_MZONE, LOCATION_MZONE)
    e3:SetValue(function(e, re, c) Debug.Message('cset', c:GetCode(), re == nil) return false end)
    tc:RegisterEffect(e3)
    Debug.Message('selecting', tc:IsCanBeEffectTarget(re))
    Debug.Message('count', Duel.GetMatchingGroupCount(Card.IsCanBeEffectTarget, 0, LOCATION_MZONE, LOCATION_MZONE, nil, re))
  end)
  Duel.RegisterEffect(e2, 0)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 }],
        responses: &[resp(7), resp(-1)],
        expect: &[0x0b],
        activations: None, draws: (0, 0),
    });
}

#[test]
fn disable_aura_sets_the_disabled_status_and_negates_effects() {
    run(&Scenario {
        name: "disable aura",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE) e1:SetCountLimit(1)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE):GetFirst()
    Debug.Message('before', tc:IsDisabled(), tc:IsForbidden())
    local d = Effect.CreateEffect(e:GetHandler())
    d:SetType(EFFECT_TYPE_FIELD) d:SetCode(EFFECT_DISABLE) d:SetTargetRange(0, LOCATION_MZONE)
    Duel.RegisterEffect(d, tp)
    Debug.Message('registered', tc:IsDisabled())
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_IGNITION) e2:SetRange(LOCATION_MZONE)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE):GetFirst()
    Debug.Message('after', tc:IsDisabled(), tc:IsForbidden(), tc:IsImmuneToEffect(e))
  end)
  c:RegisterEffect(e2)
end",
        cards: &[MZONE0, OPP_MZONE],
        responses: &[
            resp(5),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(5),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn immune_and_forbidden_effects_agree_with_the_oracle() {
    run(&Scenario {
        name: "immune and forbidden",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE) e1:SetCountLimit(1)
  e1:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE):GetFirst()
    local i = Effect.CreateEffect(e:GetHandler())
    i:SetType(EFFECT_TYPE_SINGLE) i:SetCode(EFFECT_IMMUNE_EFFECT)
    i:SetValue(function(e2, te) Debug.Message('immune value', te == e) return te == e end)
    tc:RegisterEffect(i)
    local f = Effect.CreateEffect(e:GetHandler())
    f:SetType(EFFECT_TYPE_SINGLE) f:SetCode(EFFECT_FORBIDDEN)
    tc:RegisterEffect(f)
    Debug.Message('registered', tc:IsForbidden(), tc:IsImmuneToEffect(e))
    Duel.Readjust()
    Debug.Message('adjusted', tc:IsForbidden(), tc:IsImmuneToEffect(e), tc:IsDisabled())
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_IGNITION) e2:SetRange(LOCATION_MZONE)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE):GetFirst()
    Debug.Message('later', tc:IsForbidden(), tc:IsImmuneToEffect(e), tc:IsCanBeDisabledByEffect(e))
  end)
  c:RegisterEffect(e2)
end",
        cards: &[MZONE0, OPP_MZONE],
        responses: &[
            resp(5),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(5),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn pendulum_activation_moves_the_card_into_the_zone() {
    run_full(&Scenario {
        name: "pendulum activation",
        script: "-- pendulum
function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetRange(LOCATION_HAND)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_SINGLE)
  e2:SetCode(EFFECT_UPDATE_LSCALE)
  e2:SetRange(LOCATION_PZONE)
  e2:SetValue(3)
  c:RegisterEffect(e2)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_IGNITION)
  e3:SetRange(LOCATION_PZONE)
  e3:SetOperation(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('p', c:GetLocation(), c:GetSequence(), c:GetType(), c:GetLeftScale(), c:GetRightScale(), c:IsLocation(LOCATION_PZONE), Duel.GetFieldCard(tp, LOCATION_PZONE, 0) == c, Duel.GetFieldCard(tp, LOCATION_PZONE, 1) == nil)
  end)
  c:RegisterEffect(e3)
end",
        cards: &[Card { team: 0, code: 0, location: 0x02, sequence: 0, position: 0x8 }],
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(5), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: Some(1), draws: (0, 0),
    }, false, None, 0x100_0000 | 0x800);
}

#[test]
fn xyz_summon_from_the_extra_deck_with_two_level_4_materials() {
    run_with(
        &Scenario {
            name: "xyz summon",
            script: "",
            cards: &[
                Card {
                    team: 0,
                    code: 0,
                    location: 0x40,
                    sequence: 0,
                    position: 0x8,
                },
                Card {
                    team: 0,
                    code: 1,
                    location: 0x04,
                    sequence: 0,
                    position: 0x1,
                },
                Card {
                    team: 0,
                    code: 1,
                    location: 0x04,
                    sequence: 1,
                    position: 0x1,
                },
            ],
            responses: &[
                resp(1),
                vec![1, 0, 0, 0, 0, 0, 0, 0],
                vec![1, 0, 0, 0, 0, 0, 0, 0],
                vec![0, 0x04, 2],
                resp(1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        Some(11398059),
    );
}

#[test]
fn link_summon_from_the_extra_deck_with_two_materials() {
    run_with(
        &Scenario {
            name: "link summon",
            script: "",
            cards: &[
                Card {
                    team: 0,
                    code: 0,
                    location: 0x40,
                    sequence: 0,
                    position: 0x8,
                },
                Card {
                    team: 0,
                    code: 1,
                    location: 0x04,
                    sequence: 0,
                    position: 0x1,
                },
                Card {
                    team: 0,
                    code: 1,
                    location: 0x04,
                    sequence: 1,
                    position: 0x1,
                },
            ],
            responses: &[
                resp(1),
                vec![1, 0, 0, 0, 0, 0, 0, 0],
                vec![1, 0, 0, 0, 0, 0, 0, 0],
                vec![0, 0x04, 2],
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        Some(34989413),
    );
}

#[test]
fn synchro_summon_from_the_extra_deck_with_a_tuner() {
    run_with(
        &Scenario {
            name: "synchro summon",
            script: "",
            cards: &[
                Card {
                    team: 0,
                    code: 0,
                    location: 0x40,
                    sequence: 0,
                    position: 0x8,
                },
                Card {
                    team: 0,
                    code: 135598,
                    location: 0x04,
                    sequence: 0,
                    position: 0x1,
                },
                Card {
                    team: 0,
                    code: 1,
                    location: 0x04,
                    sequence: 1,
                    position: 0x1,
                },
            ],
            responses: &[
                resp(1),
                vec![1, 0, 0, 0, 0, 0, 0, 0],
                vec![1, 0, 0, 0, 0, 0, 0, 0],
                vec![0, 0x04, 2],
                resp(1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        Some(26593852),
    );
}

#[test]
fn fusion_summon_by_polymerization_with_two_hand_materials() {
    run_with(
        &Scenario {
            name: "fusion summon",
            script: "-- keep scripts: 24094653, 1641882",
            cards: &[
                Card {
                    team: 0,
                    code: 24094653,
                    location: 0x02,
                    sequence: 0,
                    position: 0x8,
                },
                Card {
                    team: 0,
                    code: 38142739,
                    location: 0x02,
                    sequence: 1,
                    position: 0x8,
                },
                Card {
                    team: 0,
                    code: 83464209,
                    location: 0x02,
                    sequence: 2,
                    position: 0x8,
                },
                Card {
                    team: 0,
                    code: 1641882,
                    location: 0x40,
                    sequence: 0,
                    position: 0x8,
                },
            ],
            responses: &[
                resp(5),
                vec![0, 0x08, 0],
                resp(-1),
                resp(-1),
                vec![0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
                vec![1, 0, 0, 0, 0, 0, 0, 0],
                vec![1, 0, 0, 0, 0, 0, 0, 0],
                vec![0, 0x04, 2],
                resp(1),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

// ---- Trap Monsters: `EFFECT_DISABLE_TRAPMONSTER`, control changes and the zone-choice prompts of `RefreshLoc` ----

/// A real Normal Trap standing in for the Trap Monster (its script is hidden; the synthetic card drives the scenario).
const TRAP_CODE: u32 = 126_218;

/// A script that Special Summons the Trap in the hand of `owner` as a Trap Monster for `controller` at Main Phase 1,
/// then runs `after` (Lua with `tc`, `me` bound).
fn trap_monster_script(owner: u8, controller: u8, after: &str) -> &'static str {
    let script = format!(
        "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local me = e:GetHandler()
    local tc = Duel.GetFieldGroup({owner}, LOCATION_HAND, 0):Filter(Card.IsCode, nil, {TRAP_CODE}):GetFirst()
    tc:AddMonsterAttribute(TYPE_EFFECT+TYPE_TRAP)
    Duel.SpecialSummonStep(tc, 0, {controller}, {controller}, true, false, POS_FACEUP_ATTACK)
    tc:AddMonsterAttributeComplete()
    Duel.SpecialSummonComplete()
    Debug.Message('summoned', tc:GetLocation(), tc:GetControler(), tc:GetSequence(), tc:GetType(), tc:IsType(TYPE_TRAPMONSTER))
    {after}
  end)
  Duel.RegisterEffect(e2, 0)
end"
    );
    Box::leak(script.into_boxed_str())
}

/// The synthetic card in the hand of team 0, the Trap in the hand of `owner`, and `extra`.
fn trap_cards(owner: u8, extra: &[Card]) -> &'static [Card] {
    let mut cards = vec![
        Card {
            team: 0,
            code: 0,
            location: 0x02,
            sequence: 0,
            position: 0x8,
        },
        Card {
            team: owner,
            code: TRAP_CODE,
            location: 0x02,
            sequence: 1,
            position: 0x8,
        },
    ];
    cards.extend(extra.iter().map(|c| Card {
        team: c.team,
        code: c.code,
        location: c.location,
        sequence: c.sequence,
        position: c.position,
    }));
    Box::leak(cards.into_boxed_slice())
}

fn full_spell_zone(team: u8) -> Vec<Card> {
    (0..5)
        .map(|sequence| Card {
            team,
            code: 1,
            location: 0x08,
            sequence,
            position: 0x8,
        })
        .collect()
}

const DISABLE_TRAPMONSTER: &str = "local e3 = Effect.CreateEffect(me)
    e3:SetType(EFFECT_TYPE_SINGLE) e3:SetCode(EFFECT_DISABLE_TRAPMONSTER)
    tc:RegisterEffect(e3)";

#[test]
fn disable_trapmonster_returns_the_trap_monster_to_the_spell_trap_zone() {
    let script = trap_monster_script(0, 0, DISABLE_TRAPMONSTER);
    run(&Scenario {
        name: "disable trapmonster",
        script,
        cards: trap_cards(0, &[]),
        responses: &[vec![0, 0x04, 0], resp(7)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn disable_trapmonster_of_the_opponents_monster_returns_it_to_their_zone() {
    let script = trap_monster_script(1, 1, DISABLE_TRAPMONSTER);
    run(&Scenario {
        name: "disable trapmonster opponent",
        script,
        cards: trap_cards(1, &[]),
        responses: &[vec![1, 0x04, 0], resp(7)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

/// `DUEL_TRAP_MONSTERS_NOT_USE_ZONE`: the Trap Monster needs a free Spell/Trap Zone to return to, which it is asked for.
#[test]
fn disable_trapmonster_without_zone_reservation_asks_for_the_zone() {
    let script = trap_monster_script(0, 0, DISABLE_TRAPMONSTER);
    run_full(
        &Scenario {
            name: "disable trapmonster notusezone",
            script,
            cards: trap_cards(0, &[]),
            responses: &[vec![0, 0x04, 0], vec![0, 0x08, 2], resp(7)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        false,
        None,
        0x100_0000 | 0x8000,
    );
}

/// With every Spell/Trap Zone taken the Trap Monster is sent to the Graveyard.
#[test]
fn disable_trapmonster_without_a_free_zone_sends_it_to_the_graveyard() {
    let script = trap_monster_script(0, 0, DISABLE_TRAPMONSTER);
    run_full(
        &Scenario {
            name: "disable trapmonster full",
            script,
            cards: trap_cards(0, &full_spell_zone(0)),
            responses: &[vec![0, 0x04, 0], resp(7)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        false,
        None,
        0x100_0000 | 0x8000,
    );
}

/// Two Trap Monsters and one free zone: the player chooses which one goes back; the other goes to the Graveyard.
#[test]
fn disable_trapmonster_with_too_few_zones_asks_which_ones_stay() {
    let script = "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local me = e:GetHandler()
    local g = Duel.GetFieldGroup(0, LOCATION_HAND, 0):Filter(Card.IsCode, nil, 126218)
    for tc in aux.Next(g) do
      tc:AddMonsterAttribute(TYPE_EFFECT+TYPE_TRAP)
      Duel.SpecialSummonStep(tc, 0, 0, 0, true, false, POS_FACEUP_ATTACK)
      tc:AddMonsterAttributeComplete()
    end
    Duel.SpecialSummonComplete()
    for tc in aux.Next(g) do
      local e3 = Effect.CreateEffect(me)
      e3:SetType(EFFECT_TYPE_SINGLE) e3:SetCode(EFFECT_DISABLE_TRAPMONSTER)
      tc:RegisterEffect(e3)
    end
  end)
  Duel.RegisterEffect(e2, 0)
end";
    let mut cards = vec![
        Card {
            team: 0,
            code: 0,
            location: 0x02,
            sequence: 0,
            position: 0x8,
        },
        Card {
            team: 0,
            code: TRAP_CODE,
            location: 0x02,
            sequence: 1,
            position: 0x8,
        },
        Card {
            team: 0,
            code: TRAP_CODE,
            location: 0x02,
            sequence: 2,
            position: 0x8,
        },
    ];
    cards.extend(full_spell_zone(0).into_iter().take(4));
    let cards: &'static [Card] = Box::leak(cards.into_boxed_slice());
    run_full(
        &Scenario {
            name: "disable trapmonster choose",
            script,
            cards,
            responses: &[
                vec![0, 0x04, 0],
                vec![0, 0x04, 1],
                vec![0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
                vec![0, 0x08, 4],
                resp(7),
            ],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
        0x100_0000 | 0x8000,
    );
}

const GET_CONTROL_OF_TRAP: &str = "Debug.Message('can', tc:IsControlerCanBeChanged(), tc:IsAbleToChangeControler())
    Debug.Message('got', Duel.GetControl(tc, 0), tc:GetControler(), tc:GetLocation(), tc:GetSequence())";

#[test]
fn a_trap_monster_changes_control_while_a_spell_trap_zone_is_free() {
    let script = trap_monster_script(1, 1, GET_CONTROL_OF_TRAP);
    run(&Scenario {
        name: "control trap monster",
        script,
        cards: trap_cards(1, &[]),
        responses: &[
            vec![1, 0x04, 0],
            vec![0, 0x04, 0],
            vec![0, 0x08, 0],
            resp(7),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn a_trap_monster_cannot_change_control_without_a_free_spell_trap_zone() {
    let script = trap_monster_script(1, 1, GET_CONTROL_OF_TRAP);
    run(&Scenario {
        name: "control trap monster full",
        script,
        cards: trap_cards(1, &full_spell_zone(0)),
        responses: &[vec![1, 0x04, 0], resp(7)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn a_trap_monster_can_be_swapped_for_a_monster() {
    let after = "local mine = Duel.GetFieldGroup(0, LOCATION_MZONE, 0):GetFirst()
    Debug.Message('swap', Duel.SwapControl(tc, mine), tc:GetControler(), tc:GetLocation(), tc:GetSequence(), mine:GetControler(), mine:GetSequence())";
    let script = trap_monster_script(1, 1, after);
    let cards = trap_cards(
        1,
        &[Card {
            team: 0,
            code: 1,
            location: 0x04,
            sequence: 1,
            position: 0x1,
        }],
    );
    // the swap asks both players for the new zones
    run(&Scenario {
        name: "swap trap monster",
        script,
        cards,
        responses: &[
            vec![1, 0x04, 0],
            vec![1, 0x04, 2],
            vec![0, 0x04, 3],
            vec![0, 0x08, 0],
            resp(7),
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

const RETURN_TRAP_MONSTER: &str = "Debug.Message('rm', Duel.Remove(tc, POS_FACEUP, REASON_EFFECT+REASON_TEMPORARY), tc:GetLocation(), tc:GetType(), tc:IsReason(REASON_TEMPORARY))
    Debug.Message('ret', Duel.ReturnToField(tc), tc:GetLocation(), tc:GetControler(), tc:GetSequence(), tc:GetType(), tc:IsReason(REASON_TEMPORARY))
    Debug.Message('again', Duel.ReturnToField(tc))";

#[test]
fn return_to_field_of_a_temporarily_banished_trap_monster() {
    let script = trap_monster_script(0, 0, RETURN_TRAP_MONSTER);
    // the plain Trap comes back to its Monster Zone and is sent to the Graveyard
    run(&Scenario {
        name: "return trap monster",
        script,
        cards: trap_cards(0, &[]),
        responses: &[vec![0, 0x04, 0], vec![0, 0x04, 0], resp(7)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn return_to_field_of_a_trap_monster_without_zone_reservation() {
    let script = trap_monster_script(0, 0, RETURN_TRAP_MONSTER);
    run_full(
        &Scenario {
            name: "return trap monster notusezone",
            script,
            cards: trap_cards(0, &[]),
            responses: &[vec![0, 0x04, 0], vec![0, 0x04, 0], resp(7)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        false,
        None,
        0x100_0000 | 0x8000,
    );
}

#[test]
fn return_to_field_of_a_trap_monster_of_the_opponent() {
    let script = trap_monster_script(1, 1, RETURN_TRAP_MONSTER);
    run(&Scenario {
        name: "return trap monster opponent",
        script,
        cards: trap_cards(1, &[]),
        responses: &[vec![1, 0x04, 0], vec![1, 0x04, 0], resp(7)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

// ---- `RefreshLoc`: zone choices of `EFFECT_DISABLE_FIELD` and the extra-zone effects, and the 3-column `used_location` ----

fn refresh_loc_script(register: &str) -> &'static str {
    let script = format!(
        "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local me = e:GetHandler()
    {register}
    Debug.Message('count', Duel.GetLocationCount(0, LOCATION_MZONE), Duel.GetLocationCount(0, LOCATION_SZONE), Duel.GetLocationCount(1, LOCATION_MZONE))
  end)
  Duel.RegisterEffect(e2, 0)
end"
    );
    Box::leak(script.into_boxed_str())
}

const REFRESH_CARD: Card = Card {
    team: 0,
    code: 0,
    location: 0x02,
    sequence: 0,
    position: 0x8,
};

#[test]
fn a_disable_field_effect_with_an_operation_asks_for_its_zone() {
    let script = refresh_loc_script(
        "local e = Effect.CreateEffect(me)
    e:SetType(EFFECT_TYPE_FIELD) e:SetCode(EFFECT_DISABLE_FIELD)
    e:SetOperation(function(e, tp) return Duel.SelectDisableField(tp, 1, LOCATION_MZONE, LOCATION_MZONE, 0) end)
    Duel.RegisterEffect(e, 0)",
    );
    run(&Scenario {
        name: "disable field operation",
        script,
        cards: &[REFRESH_CARD],
        responses: &[vec![0, 0x04, 2], resp(7)],
        expect: &[0x0b, 0x18, 0x38],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn a_disable_field_effect_without_a_value_disables_a_default_zone() {
    let script = refresh_loc_script(
        "local e = Effect.CreateEffect(me)
    e:SetType(EFFECT_TYPE_FIELD) e:SetCode(EFFECT_DISABLE_FIELD)
    Duel.RegisterEffect(e, 0)",
    );
    run(&Scenario {
        name: "disable field default",
        script,
        cards: &[REFRESH_CARD],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn an_extra_monster_zone_effect_asks_for_the_zones_it_reserves() {
    let script = refresh_loc_script(
        "local e = Effect.CreateEffect(me)
    e:SetType(EFFECT_TYPE_FIELD) e:SetCode(EFFECT_USE_EXTRA_MZONE) e:SetValue(2)
    Duel.RegisterEffect(e, 0)",
    );
    run(&Scenario {
        name: "extra mzone prompt",
        script,
        cards: &[REFRESH_CARD],
        responses: &[vec![0, 0x04, 1, 0, 0x04, 3], resp(7)],
        expect: &[0x0b, 0x18, 0x38],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn an_extra_spell_trap_zone_effect_asks_for_the_zones_it_reserves() {
    let script = refresh_loc_script(
        "local e = Effect.CreateEffect(me)
    e:SetType(EFFECT_TYPE_FIELD) e:SetCode(EFFECT_USE_EXTRA_SZONE) e:SetValue(1)
    Duel.RegisterEffect(e, 0)",
    );
    run(&Scenario {
        name: "extra szone prompt",
        script,
        cards: &[REFRESH_CARD],
        responses: &[vec![0, 0x08, 4], resp(7)],
        expect: &[0x0b, 0x18, 0x38],
        activations: None,
        draws: (0, 0),
    });
}

/// `DUEL_3_COLUMNS_FIELD` (Speed Duel): `RefreshLoc` marks the outer columns as used.
#[test]
fn the_three_column_field_marks_its_outer_zones_as_used() {
    let script = refresh_loc_script("");
    run_full(
        &Scenario {
            name: "three columns",
            script,
            cards: &[REFRESH_CARD],
            responses: &[resp(7)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        false,
        None,
        0x100_0000 | 0x40_0000,
    );
}

/// `ChangePos` of Trap Monsters to face-down with fewer free Spell/Trap Zones than monsters: the player chooses which go to the Graveyard.
#[test]
fn turning_trap_monsters_face_down_with_too_few_zones_asks_which_go_to_the_graveyard() {
    let script = "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(0, LOCATION_HAND, 0):Filter(Card.IsCode, nil, 126218)
    for tc in aux.Next(g) do
      tc:AddMonsterAttribute(TYPE_EFFECT+TYPE_TRAP)
      Duel.SpecialSummonStep(tc, 0, 0, 0, true, false, POS_FACEUP_ATTACK)
      tc:AddMonsterAttributeComplete()
    end
    Duel.SpecialSummonComplete()
    Debug.Message('turned', Duel.ChangePosition(g, POS_FACEDOWN_DEFENSE), Duel.GetOperatedGroup():GetCount())
    for tc in aux.Next(g) do Debug.Message('after', tc:GetLocation(), tc:GetSequence(), tc:GetPosition()) end
  end)
  Duel.RegisterEffect(e2, 0)
end";
    let cards: &'static [Card] = Box::leak(
        vec![
            Card {
                team: 0,
                code: 0,
                location: 0x02,
                sequence: 0,
                position: 0x8,
            },
            Card {
                team: 0,
                code: TRAP_CODE,
                location: 0x02,
                sequence: 1,
                position: 0x8,
            },
            Card {
                team: 0,
                code: TRAP_CODE,
                location: 0x02,
                sequence: 2,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x08,
                sequence: 2,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x08,
                sequence: 3,
                position: 0x8,
            },
            Card {
                team: 0,
                code: 1,
                location: 0x08,
                sequence: 4,
                position: 0x8,
            },
        ]
        .into_boxed_slice(),
    );
    run_with(
        &Scenario {
            name: "trap monsters face-down choose",
            script,
            cards,
            responses: &[
                vec![0, 0x04, 0],
                vec![0, 0x04, 1],
                vec![0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
                resp(7),
            ],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn a_set_procedure_sets_a_high_level_monster_without_tributes() {
    run_with(
        &Scenario {
            name: "set proc",
            script: "function s.initial_effect(c)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_SINGLE) e0:SetCode(EFFECT_UPDATE_LEVEL) e0:SetValue(3)
  c:RegisterEffect(e0)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_SINGLE) e1:SetProperty(EFFECT_FLAG_CANNOT_DISABLE+EFFECT_FLAG_UNCOPYABLE)
  e1:SetCode(EFFECT_SET_PROC) e1:SetValue(SUMMON_TYPE_TRIBUTE)
  e1:SetCondition(function(e, c, minc, zone, rel, exe)
    if c == nil then return true end
    Debug.Message('cond', minc, zone, rel, exe == nil)
    return minc == 0 and Duel.GetLocationCount(c:GetControler(), LOCATION_MZONE) > 0
  end)
  e1:SetOperation(function(e, tp, eg, ep, ev, re, r, rp, c, minc, zone, rel, exe)
    Debug.Message('op', c:GetCode(), minc, zone, rel, exe == nil, c:GetSummonType())
  end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_SINGLE) e2:SetCode(EFFECT_MSET_COST)
  e2:SetCost(function(e, c, tp) Debug.Message('mset cost chk', c:GetCode(), tp) return true end)
  e2:SetOperation(function(e, tp) Debug.Message('mset cost op', tp) end)
  c:RegisterEffect(e2)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e3:SetOperation(function(e, tp)
    Debug.Message('msetable', c:IsMSetable(false), c:IsMSetable(false, e1), c:IsMSetable(false, e1, 1), c:IsMSetable(true, nil, 0, 0x3))
  end)
  Duel.RegisterEffect(e3, 0)
end",
            cards: &[Card { team: 0, code: 0, location: 0x02, sequence: 0, position: 0x8 }],
            responses: &[resp(3)],
            expect: &[0x0b, 0x02],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn a_limit_set_procedure_replaces_the_ordinary_set() {
    run_with(
        &Scenario {
            name: "limit set proc",
            script: "function s.initial_effect(c)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_SINGLE) e0:SetCode(EFFECT_UPDATE_LEVEL) e0:SetValue(3)
  c:RegisterEffect(e0)
  aux.AddNormalSetProcedure(c, true, false, 1, 1)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e3:SetOperation(function(e, tp)
    Debug.Message('msetable', c:IsMSetable(false), c:IsMSetable(true))
  end)
  Duel.RegisterEffect(e3, 0)
end",
            cards: &[
                Card {
                    team: 0,
                    code: 0,
                    location: 0x02,
                    sequence: 0,
                    position: 0x8,
                },
                MZONE1,
            ],
            responses: &[resp(3), vec![0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]],
            expect: &[0x0b, 0x02],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

// ---- `EFFECT_REVERSE_DECK` and `Card.ReverseInDeck`: the deck-top messages ----

fn reverse_deck_cards() -> &'static [Card] {
    let mut cards = vec![
        SPELL_HAND,
        Card {
            team: 0,
            code: 1,
            location: 0x02,
            sequence: 1,
            position: 0x8,
        },
    ];
    for sequence in 0..5 {
        cards.push(Card {
            team: 0,
            code: 1,
            location: 0x01,
            sequence,
            position: 0x8,
        });
        cards.push(Card {
            team: 1,
            code: 1,
            location: 0x01,
            sequence,
            position: 0x8,
        });
    }
    Box::leak(cards.into_boxed_slice())
}

fn reverse_deck_script(prepare: &str, body: &str) -> &'static str {
    let script = format!(
        "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    {prepare}
    Duel.Readjust()
    local hd = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(function(c) return c ~= e:GetHandler() end, nil):GetFirst()
    {body}
  end)
  c:RegisterEffect(e1)
end"
    );
    Box::leak(script.into_boxed_str())
}

const REVERSE_DECK_EFFECT: &str = "local er = Effect.CreateEffect(e:GetHandler())
    er:SetType(EFFECT_TYPE_FIELD) er:SetCode(EFFECT_REVERSE_DECK) er:SetProperty(EFFECT_FLAG_PLAYER_TARGET) er:SetTargetRange(1, 1)
    Duel.RegisterEffect(er, tp)";

#[test]
fn a_reversed_deck_shows_its_top_card_after_every_change() {
    let body = "Debug.Message('draw', Duel.Draw(tp, 2, REASON_EFFECT))
    Duel.ConfirmDecktop(tp, 2)
    Duel.ConfirmDecktop(1 - tp, 5)
    Duel.ShuffleDeck(tp)
    Debug.Message('discard', Duel.DiscardDeck(tp, 1, REASON_EFFECT), Duel.DiscardDeck(1 - tp, 2, REASON_EFFECT))
    Debug.Message('todeck', Duel.SendtoDeck(hd, nil, SEQ_DECKTOP, REASON_EFFECT))
    Debug.Message('todeck2', Duel.SendtoDeck(hd, nil, SEQ_DECKSHUFFLE, REASON_EFFECT))
    Debug.Message('grave', Duel.SendtoGrave(Duel.GetDecktopGroup(1 - tp, 1), REASON_EFFECT))
    Debug.Message('hand', Duel.SendtoHand(Duel.GetDecktopGroup(tp, 1), nil, REASON_EFFECT))";
    let script = reverse_deck_script(REVERSE_DECK_EFFECT, body);
    run(&Scenario {
        name: "reverse deck",
        script,
        cards: reverse_deck_cards(),
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x25, 0x26],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn a_card_turned_face_up_in_the_deck_shows_the_top() {
    let prepare = "local top = Duel.GetDecktopGroup(tp, 1):GetFirst()
    top:ReverseInDeck()
    Duel.GetDecktopGroup(1 - tp, 1):GetFirst():ReverseInDeck()";
    let body = "Debug.Message('draw', Duel.Draw(tp, 1, REASON_EFFECT))
    Duel.ShuffleDeck(1 - tp)
    Debug.Message('discard', Duel.DiscardDeck(1 - tp, 1, REASON_EFFECT))
    Debug.Message('todeck', Duel.SendtoDeck(hd, nil, SEQ_DECKTOP, REASON_EFFECT))
    Debug.Message('rev', Duel.GetDecktopGroup(tp, 1):GetFirst():IsPosition(POS_FACEUP_DEFENSE))";
    let script = reverse_deck_script(prepare, body);
    run(&Scenario {
        name: "reverse in deck",
        script,
        cards: reverse_deck_cards(),
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x26],
        activations: None,
        draws: (0, 0),
    });
}

// ---- `DUEL_SIMPLE_AI`: the opponent answers the card, position and zone prompts itself ----

#[test]
fn the_simple_ai_answers_card_position_and_zone_prompts() {
    let script = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local hg = Duel.GetFieldGroup(1, LOCATION_HAND, 0)
    local sel = hg:Select(1, 1, 2, nil)
    Debug.Message('sel', sel:GetCount(), sel:GetFirst():GetSequence())
    local a = hg:SelectUnselect(Group.CreateGroup(), 1, false, false, 1, 2)
    Debug.Message('u', a ~= nil and a:GetSequence())
    local b = hg:SelectUnselect(Group.FromCards(hg:GetFirst()), 1, true, false, 1, 2)
    Debug.Message('u2', b == nil)
    local tc = hg:GetFirst()
    Debug.Message('pos', Duel.SelectPosition(1, tc, POS_FACEUP_DEFENSE + POS_FACEDOWN_DEFENSE), Duel.SelectPosition(1, tc, POS_FACEUP_ATTACK + POS_FACEDOWN_DEFENSE + POS_FACEUP_DEFENSE), Duel.SelectPosition(1, tc, POS_FACEDOWN_DEFENSE + POS_FACEUP_ATTACK))
    Debug.Message('pos2', Duel.SelectPosition(1, tc, POS_FACEDOWN_DEFENSE + POS_FACEUP_DEFENSE))
    local z1 = Duel.SelectDisableField(1, 1, LOCATION_MZONE, LOCATION_MZONE, 0)
    local z2 = Duel.SelectDisableField(1, 1, 0, LOCATION_SZONE, 0)
    local z3 = Duel.SelectDisableField(1, 1, LOCATION_SZONE, 0, 0)
    Debug.Message('zones', z1, z2, z3)
  end)
  c:RegisterEffect(e1)
end";
    let hand = |sequence| Card {
        team: 1,
        code: 1,
        location: 0x02,
        sequence,
        position: 0x8,
    };
    let cards: &'static [Card] =
        Box::leak(vec![SPELL_HAND, hand(0), hand(1), hand(2)].into_boxed_slice());
    run_full(
        &Scenario {
            name: "simple ai",
            script,
            cards,
            responses: &[resp(5), vec![0, 0x08, 0], resp(-1)],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        false,
        None,
        0x100_0000 | 0x40,
    );
}

// ---- field effects whose range includes the hand ----

fn hand_range_script(body: &str) -> &'static str {
    let script = format!(
        "function s.initial_effect(c)
  {body}
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('act', c:GetLocation())
    Debug.Message('draw', Duel.Draw(tp, 1, REASON_EFFECT))
    Debug.Message('hand', Duel.GetFieldGroupCount(tp, LOCATION_HAND, 0))
  end)
  c:RegisterEffect(e1)
end"
    );
    Box::leak(script.into_boxed_str())
}

#[test]
fn a_continuous_field_effect_in_the_hand_listens_to_events() {
    let script = hand_range_script(
        "local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_DRAW) e2:SetRange(LOCATION_HAND)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('drawn', e:GetHandler():GetLocation(), eg:GetCount(), ep, r) end)
  c:RegisterEffect(e2)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e3:SetCode(EVENT_PHASE_START+PHASE_MAIN1) e3:SetRange(LOCATION_HAND)
  e3:SetOperation(function(e, tp) Debug.Message('main1', e:GetHandler():GetLocation()) end)
  c:RegisterEffect(e3)",
    );
    let deck = Card {
        team: 0,
        code: 1,
        location: 0x01,
        sequence: 0,
        position: 0x8,
    };
    let cards: &'static [Card] = Box::leak(vec![SPELL_HAND, deck].into_boxed_slice());
    run(&Scenario {
        name: "hand continuous",
        script,
        cards,
        responses: &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}
