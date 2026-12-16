//! Slice S5: battle scenarios that no other differential test names. `EFFECT_ATTACK_ALL` was ported
//! but never compared with the oracle. The scenario shape (synthetic card script served to both
//! cores, scripted responses, byte-identical frames at every `process` call) is the one of
//! `effects_vs_oracle.rs`; this file only adds scenarios, it does not edit that one.

mod common;
use common::*;

const MZONE0: Card = Card {
    team: 0,
    code: 0,
    location: 0x04,
    sequence: 0,
    position: 0x1,
};

#[test]
fn attack_all_allows_one_attack_on_each_opposing_monster() {
    run(&Scenario {
        name: "attack all",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e1:SetCode(EVENT_STARTUP)
  e1:SetOperation(function(e)
    local mine = Duel.GetFieldCard(0, LOCATION_MZONE, 0)
    local ea = Effect.CreateEffect(mine)
    ea:SetType(EFFECT_TYPE_SINGLE) ea:SetCode(EFFECT_ATTACK_ALL) ea:SetValue(1)
    mine:RegisterEffect(ea)
  end)
  Duel.RegisterEffect(e1, 0)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e0:SetCode(EVENT_ATTACK_ANNOUNCE)
  e0:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    local a = Duel.GetAttacker()
    local g, d = a:GetAttackableTarget()
    Debug.Message('announce', Duel.GetAttackTarget():GetSequence(), a:GetAttackAnnouncedCount(), g:GetCount(), d, a:IsHasEffect(EFFECT_ATTACK_ALL) ~= nil, a:CanChainAttack())
  end)
  Duel.RegisterEffect(e0, 0)
end",
        cards: &[MZONE0, Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x4 }, Card { team: 1, code: 1, location: 0x04, sequence: 1, position: 0x4 }],
        responses: &[resp(7), resp(-1), resp(7), resp(-1), resp(6), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(1), vec![2, 0, 0, 0, 1, 0, 0, 0, 0], resp(-1), resp(-1), resp(-1), resp(-1), resp(-1), resp(-1)],
        expect: &[0x0b, 0x6e, 0x6f],
        activations: None, draws: (0, 0),
    });
}
