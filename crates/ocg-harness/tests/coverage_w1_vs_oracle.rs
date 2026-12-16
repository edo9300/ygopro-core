//! Slice W1: the `field::*` / `effect::*` / `Processors::*` entries of the coverage baseline that turned out to be ported
//! under another name, inlined, or missing. Each scenario runs a Normal Spell whose operation exercises the Lua natives
//! that reach the upstream function and prints the results with `Debug.Message`; both cores must give the same message
//! bytes, log lines and visible state at every prompt.
//!
//! Ported here (new code): `field::set_spsummon_counter` / `check_spsummon_counter` / `is_player_can_spsummon_count`
//! (`EFFECT_SPSUMMON_COUNT_LIMIT`, `EFFECT_LEFT_SPSUMMON_COUNT`), `field::is_player_can_place_counter`, the
//! `EFFECT_TO_GRAVE_REDIRECT` branch of `field::is_player_can_discard_deck_as_cost`, and the `reason` of `Card.RemoveCounter`.
//! The rest of the scenarios cover functions that existed as inlined code and now carry the upstream name.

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
const DECK2: Card = Card {
    team: 0,
    code: 1,
    location: 0x01,
    sequence: 2,
    position: 0x8,
};

/// A Normal Spell whose activation runs `body` (`e`, `tp` and `c` in scope).
fn spell_script(body: &str) -> &'static str {
    let script = format!(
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
    );
    Box::leak(script.into_boxed_str())
}

fn cards(list: Vec<Card>) -> &'static [Card] {
    Box::leak(list.into_boxed_slice())
}

/// Activate the spell (place prompt for its zone), then pass every window; `yes` answers a yes/no prompt.
fn run_spell_flags(name: &'static str, body: &str, list: Vec<Card>, yes: u8, flags: u64) {
    run_full(
        &Scenario {
            name,
            script: spell_script(body),
            cards: cards(list),
            responses: &[resp(5), vec![0, 0x08, 0], vec![0xff, yes]],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        false,
        None,
        flags,
    );
}

fn run_spell(name: &'static str, body: &str, list: Vec<Card>, yes: u8) {
    run_spell_flags(name, body, list, yes, 0x100_0000);
}

/// A Spell whose operation Special Summons monsters: a Monster Zone prompt follows the two chain windows of the activation.
fn run_spell_summoning(name: &'static str, body: &str, list: Vec<Card>, zones: usize) {
    let mut responses = vec![resp(5), vec![0, 0x08, 0], resp(-1), resp(-1)];
    for i in 0..zones {
        responses.push(vec![0, 0x04, i as u8]);
        responses.push(resp(1));
    }
    responses.push(vec![0xff, 0]);
    let responses: &'static [Vec<u8>] = Box::leak(responses.into_boxed_slice());
    run(&Scenario {
        name,
        script: spell_script(body),
        cards: cards(list),
        responses,
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

// ---- field::is_player_can_* ----

const PLAYER_CHECKS: &str = "local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local h = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    local function dump(tag)
      Debug.Message(tag, 'draw', Duel.IsPlayerCanDraw(tp), Duel.IsPlayerCanDraw(tp, 1), 'discdeck', Duel.IsPlayerCanDiscardDeck(tp, 1),
        Duel.IsPlayerCanDiscardDeckAsCost(tp, 1), Duel.IsPlayerCanDiscardDeckAsCost(tp, 2))
      Debug.Message(tag, 'summon', Duel.IsPlayerCanSummon(tp), Duel.IsPlayerCanSummon(tp, SUMMON_TYPE_NORMAL, h), 'mset', Duel.CanPlayerSetMonster(tp),
        Duel.CanPlayerSetMonster(tp, SUMMON_TYPE_NORMAL, h), 'flip', Duel.IsPlayerCanFlipSummon(tp), Duel.IsPlayerCanFlipSummon(tp, m))
      Debug.Message(tag, 'send', Duel.IsPlayerCanSendtoGrave(tp), Duel.IsPlayerCanSendtoGrave(tp, h), Duel.IsPlayerCanSendtoHand(tp), Duel.IsPlayerCanSendtoHand(tp, m),
        Duel.IsPlayerCanSendtoDeck(tp), Duel.IsPlayerCanSendtoDeck(tp, m), Duel.IsPlayerCanRemove(tp), Duel.IsPlayerCanRemove(tp, m))
      Debug.Message(tag, 'counter', Duel.IsCanAddCounter(tp), Duel.IsCanAddCounter(tp, 0x1, 1, m), m:IsCanAddCounter(0x1, 1), 'discard', h:IsDiscardable(REASON_EFFECT))
    end
    m:EnableCounterPermit(0x1)
    dump('open')
    local function ban(code, f)
      local e = Effect.CreateEffect(c)
      e:SetType(EFFECT_TYPE_FIELD)
      e:SetCode(code)
      e:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
      e:SetTargetRange(1, 0)
      if f then e:SetTarget(f) end
      Duel.RegisterEffect(e, tp)
    end
    ban(EFFECT_CANNOT_SUMMON, function(e, tc, sp, st, pos, tg) Debug.Message('summon target', tc == nil, sp, st, pos, tg) return true end)
    ban(EFFECT_CANNOT_MSET, function(e, tc, sp, st, tg, pos) Debug.Message('mset target', tc == nil, sp, st, tg, pos) return true end)
    ban(EFFECT_CANNOT_FLIP_SUMMON, function(e, tc, sp) Debug.Message('flip target', tc == nil, sp) return true end)
    ban(EFFECT_CANNOT_TO_GRAVE, function(e, tc, sp, re, r) Debug.Message('grave target', tc == nil, sp, r) return true end)
    ban(EFFECT_CANNOT_TO_HAND, function(e, tc, sp, re, r) Debug.Message('hand target', tc == nil, sp, r) return false end)
    ban(EFFECT_CANNOT_TO_DECK, function(e, tc, sp, re, r) Debug.Message('deck target', tc == nil, sp, r) return false end)
    ban(EFFECT_CANNOT_REMOVE, function(e, tc, sp, re, r) Debug.Message('remove target', tc == nil, sp, r) return true end)
    ban(EFFECT_CANNOT_PLACE_COUNTER, function(e, tc, sp, ct, n) Debug.Message('counter target', tc == nil, sp, ct, n) return true end)
    ban(EFFECT_CANNOT_DISCARD_HAND, function(e, tc, re, r) Debug.Message('discard target', tc == nil, r) return true end)
    dump('targeted')
    ban(EFFECT_CANNOT_DRAW)
    ban(EFFECT_CANNOT_DISCARD_DECK)
    ban(EFFECT_CANNOT_SUMMON)
    dump('plain')";

#[test]
fn player_restrictions_with_target_functions() {
    run_spell(
        "player checks",
        PLAYER_CHECKS,
        vec![SPELL_HAND, MZONE0, HAND1, DECK0, DECK1],
        0,
    );
}

#[test]
fn discard_deck_as_cost_sees_graveyard_redirects() {
    let body = "local function dump(tag) Debug.Message(tag, Duel.IsPlayerCanDiscardDeckAsCost(tp, 1), Duel.IsPlayerCanDiscardDeckAsCost(tp, 2), Duel.IsPlayerCanDiscardDeckAsCost(1 - tp, 2)) end
    dump('plain')
    local r = Effect.CreateEffect(c)
    r:SetType(EFFECT_TYPE_FIELD)
    r:SetCode(EFFECT_TO_GRAVE_REDIRECT)
    r:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    r:SetTargetRange(LOCATION_DECK, 0)
    r:SetValue(LOCATION_REMOVED)
    Duel.RegisterEffect(r, tp)
    dump('redirect to banished')
    local nr = Effect.CreateEffect(c)
    nr:SetType(EFFECT_TYPE_FIELD)
    nr:SetCode(EFFECT_CANNOT_REMOVE)
    nr:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    nr:SetTargetRange(1, 0)
    Duel.RegisterEffect(nr, tp)
    dump('banish forbidden')
    local d = Effect.CreateEffect(c)
    d:SetType(EFFECT_TYPE_FIELD)
    d:SetCode(EFFECT_TO_GRAVE_REDIRECT)
    d:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    d:SetTargetRange(LOCATION_DECK, 0)
    d:SetValue(LOCATION_HAND)
    Duel.RegisterEffect(d, tp)
    dump('redirect to hand')";
    run_spell(
        "discard deck as cost",
        body,
        vec![SPELL_HAND, MZONE0, DECK0, DECK1, DECK2],
        0,
    );
}

// ---- Special Summon counters ----

const COUNT_LIMIT_BODY: &str = "local function dump(tag) Debug.Message(tag, Duel.IsPlayerCanSpecialSummon(tp), Duel.IsPlayerCanSpecialSummonCount(tp, 1), Duel.IsPlayerCanSpecialSummonCount(tp, 2),
      Duel.IsPlayerCanSpecialSummonCount(1 - tp, 2), Duel.GetActivityCount(tp, ACTIVITY_SPSUMMON)) end
    dump('open')
    local l = Effect.CreateEffect(c)
    l:SetType(EFFECT_TYPE_FIELD)
    l:SetCode(EFFECT_SPSUMMON_COUNT_LIMIT)
    l:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    l:SetTargetRange(1, 0)
    l:SetValue(2)
    Duel.RegisterEffect(l, tp)
    dump('limit 2')
    local g = Duel.GetFieldGroup(tp, LOCATION_HAND, 0)
    local h1, h2 = g:GetFirst(), g:GetNext()
    Debug.Message('first', Duel.SpecialSummon(h1, 0, tp, tp, false, false, POS_FACEUP))
    dump('after one')
    Debug.Message('second', Duel.SpecialSummon(h2, 0, tp, tp, false, false, POS_FACEUP))
    dump('after two')
    Debug.Message('can summon a third', Duel.IsPlayerCanSpecialSummon(tp), Duel.GetLocationCount(tp, LOCATION_MZONE))";

#[test]
fn spsummon_count_limit_counts_special_summons() {
    run_spell_summoning(
        "count limit",
        COUNT_LIMIT_BODY,
        vec![SPELL_HAND, HAND1, HAND2],
        2,
    );
}

#[test]
fn spsummon_count_limit_of_one_blocks_the_second_summon() {
    let body = "local l = Effect.CreateEffect(c)
    l:SetType(EFFECT_TYPE_FIELD)
    l:SetCode(EFFECT_SPSUMMON_COUNT_LIMIT)
    l:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    l:SetTargetRange(1, 1)
    l:SetValue(1)
    Duel.RegisterEffect(l, tp)
    Debug.Message('mine', Duel.IsPlayerCanSpecialSummonCount(tp, 1), 'theirs', Duel.IsPlayerCanSpecialSummonCount(1 - tp, 1), Duel.IsPlayerCanSpecialSummonCount(1 - tp, 2))
    local h1 = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    Debug.Message('summoned', Duel.SpecialSummon(h1, 0, tp, tp, false, false, POS_FACEUP))
    Debug.Message('after', Duel.IsPlayerCanSpecialSummonCount(tp, 1), Duel.IsPlayerCanSpecialSummonCount(1 - tp, 1), Duel.IsPlayerCanSpecialSummon(tp), Duel.GetActivityCount(tp, ACTIVITY_SPSUMMON))";
    run_spell_summoning("count limit one", body, vec![SPELL_HAND, HAND1, HAND2], 1);
}

#[test]
fn left_spsummon_count_effects_cap_the_summons() {
    let body = "local function dump(tag) Debug.Message(tag, Duel.IsPlayerCanSpecialSummonCount(tp, 1), Duel.IsPlayerCanSpecialSummonCount(tp, 2), Duel.IsPlayerCanSpecialSummonCount(tp, 3),
      Duel.IsPlayerCanSpecialSummonCount(1 - tp, 3)) end
    dump('open')
    local l = Effect.CreateEffect(c)
    l:SetType(EFFECT_TYPE_FIELD)
    l:SetCode(EFFECT_LEFT_SPSUMMON_COUNT)
    l:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    l:SetTargetRange(1, 0)
    l:SetValue(function(e, re, p) Debug.Message('left value', re == nil, p) return 2 end)
    Duel.RegisterEffect(l, tp)
    dump('left 2')";
    run_spell("left spsummon count", body, vec![SPELL_HAND, MZONE0], 0);
}

// ---- counters ----

#[test]
fn card_remove_counter_passes_its_reason_to_the_replacement() {
    let body = "local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    m:AddCounter(0x1, 2)
    local er = Effect.CreateEffect(c)
    er:SetDescription(1234)
    er:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
    er:SetCode(EFFECT_RCOUNTER_REPLACE+0x1)
    er:SetCondition(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('rcon', tp, ep, ev, r, rp) return ev >= 3 end)
    er:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('rop', tp, ep, ev, r, rp) end)
    Duel.RegisterEffect(er, tp)
    Debug.Message('removed', m:RemoveCounter(tp, 0x1, 3, REASON_COST))
    Debug.Message('left', m:GetCounter(0x1))
    Debug.Message('removed2', m:RemoveCounter(tp, 0x1, 2, REASON_EFFECT))
    Debug.Message('left2', m:GetCounter(0x1))";
    run_spell(
        "card remove counter reason",
        body,
        vec![SPELL_HAND, MZONE0],
        1,
    );
    run_spell(
        "card remove counter reason declined",
        body,
        vec![SPELL_HAND, MZONE0],
        0,
    );
}

// ---- chain and effect helpers ----

#[test]
fn change_target_player_and_param_rewrite_the_chain_link() {
    let script = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return true end
    Duel.SetTargetPlayer(tp)
    Duel.SetTargetParam(1000)
  end)
  e1:SetOperation(function(e, tp)
    Debug.Message('before', Duel.GetChainInfo(0, CHAININFO_TARGET_PLAYER, CHAININFO_TARGET_PARAM))
    Duel.ChangeTargetPlayer(1, 1 - tp)
    Duel.ChangeTargetParam(1, 500)
    Debug.Message('after', Duel.GetChainInfo(0, CHAININFO_TARGET_PLAYER, CHAININFO_TARGET_PARAM))
    Duel.ChangeTargetPlayer(0, tp)
    Duel.ChangeTargetParam(7, 42)
    Debug.Message('clamped', Duel.GetChainInfo(0, CHAININFO_TARGET_PLAYER, CHAININFO_TARGET_PARAM))
    Duel.ChangeTargetPlayer(1, 5)
    Debug.Message('ignored', Duel.GetChainInfo(0, CHAININFO_TARGET_PLAYER, CHAININFO_TARGET_PARAM))
  end)
  c:RegisterEffect(e1)
end";
    run(&Scenario {
        name: "change target",
        script,
        cards: cards(vec![SPELL_HAND, MZONE0]),
        responses: &[resp(5), vec![0, 0x08, 0], vec![0xff, 0]],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn battle_phase_entry_and_player_effect_lookup() {
    let body = "Debug.Message('bp', Duel.IsAbleToEnterBP(), Duel.GetTurnCount())
    local function add(code, label)
      local e = Effect.CreateEffect(c)
      e:SetType(EFFECT_TYPE_FIELD)
      e:SetCode(code)
      e:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
      e:SetTargetRange(1, 0)
      e:SetLabel(label)
      Duel.RegisterEffect(e, tp)
    end
    add(EFFECT_BP_FIRST_TURN, 1)
    Debug.Message('bp first turn', Duel.IsAbleToEnterBP())
    add(EFFECT_CANNOT_BP, 2)
    add(EFFECT_CANNOT_BP, 3)
    local f = Duel.IsPlayerAffectedByEffect(tp, EFFECT_CANNOT_BP)
    Debug.Message('bp cannot', Duel.IsAbleToEnterBP(), f and f:GetLabel(), Duel.IsPlayerAffectedByEffect(1 - tp, EFFECT_CANNOT_BP) == nil)
    local second = Duel.GetPlayerEffect(tp, EFFECT_CANNOT_BP)
    Debug.Message('first and all', f:GetLabel(), second and #second)";
    run_spell("bp and player effects", body, vec![SPELL_HAND, MZONE0], 0);
}

// ---- overlay units ----

#[test]
fn overlay_count_attach_and_detach() {
    let body = "local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local x, m1, m2 = g:GetFirst(), g:GetNext(), nil
    local gm = Duel.GetFieldGroup(tp, LOCATION_HAND, 0)
    Debug.Message('before', Duel.GetOverlayCount(tp, 1, 0), Duel.GetOverlayCount(tp, 1, 1), Duel.CheckRemoveOverlayCard(tp, 1, 0, 1, REASON_COST))
    Duel.Overlay(x, gm)
    Debug.Message('attached', Duel.GetOverlayCount(tp, 1, 0), Duel.GetOverlayCount(1 - tp, 1, 0), Duel.GetOverlayCount(1 - tp, 1, 1), Duel.GetOverlayCount(tp, 0, 0, g),
      Duel.GetOverlayGroup(tp, 1, 0):GetCount(), x:GetOverlayCount())
    Debug.Message('can remove', Duel.CheckRemoveOverlayCard(tp, 1, 0, 2, REASON_COST), Duel.CheckRemoveOverlayCard(tp, 1, 0, 3, REASON_COST))
    Debug.Message('left', Duel.GetOverlayCount(tp, 1, 0), x:GetOverlayCount())";
    run_spell(
        "overlay count",
        body,
        vec![SPELL_HAND, MZONE0, HAND1, HAND2],
        0,
    );
}

// ---- deck, grave and lifepoints ----

#[test]
fn swap_deck_and_grave_damage_and_recover() {
    let body = "Debug.Message('deck/grave', Duel.GetFieldGroupCount(tp, LOCATION_DECK, 0), Duel.GetFieldGroupCount(tp, LOCATION_GRAVE, 0))
    Duel.SwapDeckAndGrave(tp)
    Debug.Message('swapped', Duel.GetFieldGroupCount(tp, LOCATION_DECK, 0), Duel.GetFieldGroupCount(tp, LOCATION_GRAVE, 0))
    Debug.Message('damage', Duel.Damage(tp, 300, REASON_EFFECT), Duel.GetLP(tp))
    Debug.Message('recover', Duel.Recover(tp, 500, REASON_EFFECT), Duel.GetLP(tp))
    local rr = Effect.CreateEffect(c)
    rr:SetType(EFFECT_TYPE_FIELD)
    rr:SetCode(EFFECT_REVERSE_RECOVER)
    rr:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    rr:SetTargetRange(1, 0)
    rr:SetValue(function(e, re, r, rp) Debug.Message('reverse value', re == nil, r, rp) return true end)
    Duel.RegisterEffect(rr, tp)
    Debug.Message('reversed recover', Duel.Recover(tp, 400, REASON_EFFECT), Duel.GetLP(tp))
    Debug.Message('zero', Duel.Recover(tp, 0, REASON_EFFECT), Duel.GetLP(tp))
    Debug.Message('lp cost', Duel.CheckLPCost(tp, 100), Duel.CheckLPCost(tp, 100000))";
    run_spell(
        "swap and lp",
        body,
        vec![SPELL_HAND, MZONE0, DECK0, DECK1, DECK2],
        0,
    );
}

// ---- zones ----

#[test]
fn field_zone_prompt_flags_follow_the_pendulum_zone_layout() {
    // `field::get_pzone_zones_flag` and `has_separate_pzone`: bits 14 and 15 of each side are blocked unless the
    // Pendulum Zones are separate. The prompt after the activation shows the mask in both cores.
    let body = "Duel.SelectFieldZone(tp, 1, LOCATION_SZONE, 0, 0)";
    for (name, flags) in [
        ("pzone shared", 0x100_0000 | 0x800),
        ("pzone separate", 0x100_0000 | 0x800 | 0x1000),
        ("pzone none", 0x100_0000),
    ] {
        run_full(
            &Scenario {
                name,
                script: spell_script(body),
                cards: cards(vec![SPELL_HAND, MZONE0]),
                responses: &[resp(5), vec![0, 0x08, 0]],
                expect: &[0x0b],
                activations: None,
                draws: (0, 0),
            },
            false,
            None,
            flags,
        );
    }
}

#[test]
fn extra_deck_zone_count_is_capped_by_the_zone_limit() {
    // `field::get_useable_count_fromex_rule4` (reached with `DUEL_EMZONE`): a Link Monster in the Extra Deck, with and
    // without an `EFFECT_MAX_MZONE` limit.
    let body = "local lk = Duel.GetFieldGroup(tp, LOCATION_EXTRA, 0):GetFirst()
    Debug.Message('count', Duel.GetLocationCountFromEx(tp, tp, nil, lk), Duel.GetLocationCount(tp, LOCATION_MZONE))
    local l = Effect.CreateEffect(c)
    l:SetType(EFFECT_TYPE_FIELD)
    l:SetCode(EFFECT_MAX_MZONE)
    l:SetProperty(EFFECT_FLAG_PLAYER_TARGET)
    l:SetTargetRange(1, 0)
    l:SetValue(function(e, fp, rp, r) Debug.Message('max value', fp, rp, r) return 0 end)
    Duel.RegisterEffect(l, tp)
    Debug.Message('limited', Duel.GetLocationCountFromEx(tp, tp, nil, lk), Duel.GetLocationCount(tp, LOCATION_MZONE))";
    let extra = || Card {
        team: 0,
        code: 98978921,
        location: 0x40,
        sequence: 0,
        position: 0x8,
    };
    run_spell_flags(
        "fromex rule4",
        body,
        vec![SPELL_HAND, MZONE0, extra()],
        0,
        0x100_0000 | 0x800 | 0x2000,
    );
    run_spell_flags(
        "fromex without emzone",
        body,
        vec![SPELL_HAND, MZONE0, extra()],
        0,
        0x100_0000,
    );
}

#[test]
fn linked_groups_follow_link_monsters() {
    let body = "local lk = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    Debug.Message('linked', Duel.GetLinkedGroupCount(tp, 1, 1), Duel.GetLinkedZone(tp), Duel.GetLinkedGroup(tp, 1, 0):GetCount(), Duel.GetLinkedGroup(tp, 0, 1):GetCount(), lk:GetCode())";
    let link = Card {
        team: 0,
        code: 98978921,
        location: 0x04,
        sequence: 0,
        position: 0x1,
    };
    let other = Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: 1,
        position: 0x1,
    };
    run_spell_flags(
        "linked cards",
        body,
        vec![SPELL_HAND, link, other],
        0,
        0x100_0000 | 0x800 | 0x2000,
    );
}

#[test]
fn debug_add_card_rejects_an_invalid_sequence() {
    let body = "Debug.Message('added', Debug.AddCard(1, 0, 0, LOCATION_MZONE, 7, POS_FACEUP_ATTACK) ~= nil)";
    run_spell("debug add card", body, vec![SPELL_HAND, MZONE0], 0);
    let body =
        "Debug.Message('added', Debug.AddCard(1, 0, 0, LOCATION_SZONE, 8, POS_FACEUP) ~= nil)";
    run_spell("debug add card szone", body, vec![SPELL_HAND, MZONE0], 0);
}
