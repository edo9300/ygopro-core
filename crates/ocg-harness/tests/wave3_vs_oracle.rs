//! Differential scenarios of the "wave3" work (docs/rust-ocgcore-census.md, data-pin results): real divergences found by
//! the random differential games on our data pins, each reduced to a scenario that must give the same messages in both cores.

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

#[test]
fn effects_leaving_with_their_card_send_the_remove_hints_newest_first() {
    // `card::reset` walks `card::indexer`, an `unordered_map` keyed by pointer: libstdc++ yields the newest insertion first
    // when the buckets do not collide. A card that leaves the field loses its RESET_EVENT effects in that order, and each
    // EFFECT_FLAG_CLIENT_HINT effect sends a MSG_CARD_HINT (CHINT_DESC_REMOVE) as it goes (the Vague Shadow Tokens of
    // Blackwing - Gofu the Vague Shadow carry 3303, 3303, 3310).
    let scenario = Scenario {
        name: "remove hints order",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local c = e:GetHandler()
    local a = Effect.CreateEffect(c)
    a:SetDescription(3303)
    a:SetType(EFFECT_TYPE_SINGLE)
    a:SetProperty(EFFECT_FLAG_CLIENT_HINT)
    a:SetCode(EFFECT_UNRELEASABLE_SUM)
    a:SetValue(1)
    a:SetReset(RESET_EVENT|RESETS_STANDARD)
    c:RegisterEffect(a)
    local b = a:Clone()
    b:SetCode(EFFECT_UNRELEASABLE_NONSUM)
    c:RegisterEffect(b)
    local d = b:Clone()
    d:SetDescription(3310)
    d:SetCode(EFFECT_CANNOT_BE_SYNCHRO_MATERIAL)
    c:RegisterEffect(d)
    Duel.SendtoGrave(c, REASON_EFFECT)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[card(0, 0, 0x04, 0, 0x1)],
        responses: &[resp(5), vec![0xfe]],
        expect: &[0xa0, 0x32],
        activations: None,
        draws: (0, 0),
    };
    // The order is address-dependent in the oracle (the pointer hash of an `unordered_map`): when two effects of the card land in
    // one bucket the oracle's order is not newest-first. So the port must match in most tries (newest-first is the common
    // case); an oldest-first port matches only in the rare tries with a collision.
    let passes = (0..12)
        .filter(|_| std::panic::catch_unwind(|| run(&scenario)).is_ok())
        .count();
    assert!(
        passes >= 8,
        "the port matched the oracle's remove-hint order in only {passes} of 12 tries"
    );
}

#[test]
fn is_chain_negatable_never_reads_its_parameter() {
    // upstream's `Duel.IsChainNegatable` only checks that a parameter was passed (`check_param_count(L, 1)`), never reads it
    // and answers true: Mist Valley Apex Avian's condition calls it with `ev`, a global that is nil in a condition function.
    // The port converted the parameter to an integer and raised "Parameter 1 should be Int but is nil".
    run(&Scenario {
        name: "chain negatable nil",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    Debug.Message('negatable', Duel.IsChainNegatable(ev), Duel.IsChainNegatable(nil), Duel.IsChainNegatable('x'))
    Duel.Draw(tp, 1, REASON_EFFECT)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[card(0, 0, 0x04, 0, 0x1), card(0, 1, 0x01, 0, 0x8)],
        responses: &[resp(5), vec![0xfe]],
        expect: &[0x5a],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn a_replaced_battle_destruction_restores_the_reason_the_card_had() {
    // `field::process(Processors::Battle)` step 28 saves `temp.reason*` of a monster that loses the battle before it sets
    // REASON_BATTLE, and a destruction that a destroy replacement cancels gives the saved values back. Duel start-up gave the
    // attacker REASON_DRAW|REASON_RULE here (Card.SetReason): both cores must show it again after the replaced destruction
    // (the port restored a zeroed reason, and a later MSG_MOVE of the card, a control change or a zone move, carried 0).
    run(&Scenario {
        name: "battle replace reason",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local mine = Duel.GetFieldCard(0, LOCATION_MZONE, 0)
    mine:SetReason(REASON_DRAW|REASON_RULE)
    local er = Effect.CreateEffect(mine)
    er:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS) er:SetCode(EFFECT_DESTROY_REPLACE) er:SetRange(LOCATION_MZONE)
    er:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk) if chk == 0 then return true end return true end)
    mine:RegisterEffect(er)
  end)
  Duel.RegisterEffect(e1, 0)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_BATTLED)
  e0:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    local a = Duel.GetAttacker()
    Debug.Message('battled', a:GetReason(), a:GetLocation(), Duel.GetAttackTarget() ~= nil)
  end)
  Duel.RegisterEffect(e0, 0)
end",
        cards: &[card(0, 0, 0x04, 0, 0x1), card(1, 1, 0x04, 0, 0x1)],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x6e, 0x6f],
        activations: None,
        draws: (0, 0),
    });
}
