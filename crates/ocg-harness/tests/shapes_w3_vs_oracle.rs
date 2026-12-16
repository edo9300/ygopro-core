//! Slice W3: the global `EVENT_FREE_CHAIN` continuous effect (Idle, Battle and Phase windows), `EFFECT_FLAG_EVENT_PLAYER` on
//! events other than the ones stock cards use, and the option / count-limit branch of the out-of-place activation
//! (`AddChain` steps 10/11). Each scenario runs in both cores with the same scripted responses; message bytes, log lines and the
//! visible state at every prompt must agree.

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
const OPP_MZONE0: Card = Card {
    team: 1,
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

const FLAGS: u64 = 0x100_0000 | 0x02;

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

fn responses(list: Vec<Vec<u8>>) -> &'static [Vec<u8>] {
    Box::leak(list.into_boxed_slice())
}

/// A global continuous `EVENT_FREE_CHAIN` effect registered by the spell for `player` (`tp` or `1 - tp`), with a count limit.
fn free_chain_body(player: &str, limit: &str) -> String {
    format!(
        "local g = Effect.CreateEffect(c)
    g:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
    g:SetCode(EVENT_FREE_CHAIN)
    {limit}
    g:SetCondition(function(e, tp2) Debug.Message('fc cond', tp2, Duel.GetCurrentPhase()) return true end)
    g:SetOperation(function(e, tp2) Debug.Message('fc op', tp2, Duel.GetCurrentPhase()) end)
    Duel.RegisterEffect(g, {player})"
    )
}

fn scenario(name: &'static str, body: &str, list: Vec<Card>, responses: &'static [Vec<u8>]) {
    run_full(
        &Scenario {
            name,
            script: spell_script(body),
            cards: cards(list),
            responses,
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        false,
        None,
        FLAGS,
    );
}

#[test]
fn free_chain_continuous_is_offered_in_the_idle_window() {
    let body = free_chain_body("tp", "g:SetCountLimit(1)");
    scenario(
        "free chain idle",
        &body,
        vec![SPELL_HAND, MZONE0],
        responses(vec![
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(5),
            resp(-1),
            resp(-1),
        ]),
    );
}

#[test]
fn free_chain_continuous_in_phase_and_battle_windows() {
    let body = free_chain_body("tp", "");
    scenario(
        "free chain phases",
        &body,
        vec![SPELL_HAND, MZONE0, OPP_MZONE0],
        responses(vec![
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(6),
            resp(-1),
            resp(0),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(0),
            resp(-1),
            resp(-1),
            resp(2),
            resp(-1),
            resp(-1),
        ]),
    );
}

#[test]
fn free_chain_continuous_of_the_opponent() {
    let body = free_chain_body("1 - tp", "");
    scenario(
        "free chain opponent",
        &body,
        vec![SPELL_HAND, MZONE0, OPP_MZONE0],
        responses(vec![
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(6),
            resp(-1),
            resp(0),
            resp(-1),
            resp(-1),
            resp(-1),
            resp(2),
        ]),
    );
}

// ---- EFFECT_FLAG_EVENT_PLAYER ----

const EVENT_PLAYER_BODY: &str = "local function reg(code, name)
      local g = Effect.CreateEffect(c)
      g:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_F)
      g:SetCode(code)
      g:SetProperty(EFFECT_FLAG_EVENT_PLAYER)
      g:SetOperation(function(e, tp2, eg, ep, ev, re, r, rp) Debug.Message('event player trigger', name, tp2, ep, ev, r, rp) end)
      Duel.RegisterEffect(g, tp)
    end
    reg(EVENT_SPSUMMON_SUCCESS, 'spsummon')
    reg(EVENT_TO_GRAVE, 'to grave')
    reg(EVENT_MOVE, 'move')
    local h = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst()
    Debug.Message('summoned', Duel.SpecialSummon(h, 0, tp, tp, false, false, POS_FACEUP))
    Debug.Message('sent', Duel.SendtoGrave(h, REASON_EFFECT))";

#[test]
fn event_player_flag_on_other_events() {
    run(&Scenario {
        name: "event player",
        script: spell_script(EVENT_PLAYER_BODY),
        cards: cards(vec![SPELL_HAND, HAND1]),
        responses: &[
            resp(5),
            vec![0, 0x08, 0],
            resp(-1),
            resp(-1),
            vec![0, 0x04, 0],
            resp(1),
            vec![0xff, 1],
        ],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

// ---- the out-of-place activation: option and count-limit branch (AddChain steps 10 and 11) ----

/// A Normal Spell made quick (`EFFECT_BECOME_QUICK`) so that it may be activated the turn it was Set when an
/// `EFFECT_QP_ACT_IN_SET_TURN` allowance is available. `allowances` are the Lua lines that build and register the allowances.
fn set_turn_script(allowances: &str) -> &'static str {
    let script = format!(
        "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp) Debug.Message('activated', e:GetHandler():IsFacedown()) end)
  c:RegisterEffect(e1)
  local q = Effect.CreateEffect(c)
  q:SetType(EFFECT_TYPE_SINGLE)
  q:SetCode(EFFECT_BECOME_QUICK)
  q:SetProperty(EFFECT_FLAG_SET_AVAILABLE)
  c:RegisterEffect(q)
  {allowances}
end"
    );
    Box::leak(script.into_boxed_str())
}

fn allowance(var: &str, desc: u32, extra: &str) -> String {
    format!(
        "local {var} = Effect.CreateEffect(c)
  {var}:SetType(EFFECT_TYPE_SINGLE)
  {var}:SetCode(EFFECT_QP_ACT_IN_SET_TURN)
  {var}:SetDescription({desc})
  {var}:SetProperty(EFFECT_FLAG_SET_AVAILABLE)
  {extra}
  c:RegisterEffect({var})
"
    )
}

fn set_turn(name: &'static str, allowances: String, resp_list: Vec<Vec<u8>>) {
    run_full(
        &Scenario {
            name,
            script: set_turn_script(&allowances),
            cards: cards(vec![SPELL_HAND]),
            responses: responses(resp_list),
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        false,
        None,
        FLAGS,
    );
}

fn three_allowances() -> String {
    format!(
        "{}{}{}",
        allowance("a1", 100, "a1:SetCountLimit(1)"),
        allowance("a2", 101, "a2:SetValue(function(e, re, c2) Debug.Message('value', c2 ~= nil, re ~= nil) return 1 end)"),
        allowance("a3", 102, "")
    )
}

/// Set the spell, pass the windows, activate it (`pick`: the answers to the option prompts, if any), pass the rest.
fn set_then_activate(pick: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    let mut v = vec![
        resp(-1),
        resp(-1),
        resp(4),
        vec![0, 0x08, 0],
        resp(-1),
        resp(-1),
        resp(5),
    ];
    v.extend(pick);
    v.extend([resp(-1), resp(-1)]);
    v
}

#[test]
fn out_of_place_activation_offers_count_limited_and_function_allowances() {
    // options: the plain allowance (99), the count-limited one (100) and the function-valued one (101)
    for (i, name) in [
        "set-turn plain option",
        "set-turn count-limited option",
        "set-turn function-valued option",
    ]
    .into_iter()
    .enumerate()
    {
        set_turn(
            name,
            three_allowances(),
            set_then_activate(vec![resp(i as i32)]),
        );
    }
}

#[test]
fn out_of_place_activation_with_a_single_spendable_allowance_skips_the_prompt() {
    // a count-limited allowance alone: one option, answered without a prompt, and spent
    set_turn(
        "set-turn single count-limited",
        allowance("a1", 100, "a1:SetCountLimit(1)"),
        set_then_activate(vec![]),
    );
    // a function-valued allowance alone
    set_turn("set-turn single function", allowance("a2", 101, "a2:SetValue(function(e, re, c2) Debug.Message('value', c2 ~= nil, re ~= nil) return 1 end)"), set_then_activate(vec![]));
}

#[test]
fn out_of_place_activation_with_only_a_plain_allowance_has_no_prompt() {
    set_turn(
        "set-turn plain only",
        allowance("a3", 102, ""),
        set_then_activate(vec![]),
    );
}
