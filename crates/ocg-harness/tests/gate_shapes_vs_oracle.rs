//! Effect-support gate shapes (`crates/ocgcore/src/gate.rs`) admitted together with the processor behaviour they need:
//! each shape has synthetic scenarios (the same scripted responses in both cores; message bytes, log lines and the visible
//! state at every prompt must agree) and a lockstep run of the real cards of the shape (`real_cards_diff::run_card`: one
//! card in hand, fillers, a seeded random player, both cores compared at every `process`).
//!
//! P3: continuous events (`EVENT_BREAK_EFFECT`, `EVENT_SPSUMMON_SUCCESS` with a range that includes the Deck and the Extra Deck).

mod common;
use common::*;

#[allow(dead_code)]
#[path = "real_cards_diff.rs"]
mod rcd;

/// Plays each real card of `codes` for `seeds` seeds in both cores; every disagreement, gate refusal or panic is a failure.
fn real_cards(label: &str, codes: &[u32], seeds: u64, responses: usize) {
    use ocg_harness::corpus::Corpus;
    use ocg_harness::oracle::OracleLib;
    let Some((lib, cs, cdb)) = setup() else { return };
    let base = Corpus::load(&[&cdb], vec![cs.clone(), cs.join("official"), cs.join("unofficial")]).unwrap();
    static ORACLE: std::sync::OnceLock<OracleLib> = std::sync::OnceLock::new();
    let lib: &OracleLib = ORACLE.get_or_init(|| OracleLib::load(&lib).unwrap());
    let mut failures = Vec::new();
    for &code in codes {
        for seed in 1..=seeds {
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rcd::run_card(lib, &base, code, seed, responses)));
            match run {
                Ok(Ok(_)) => {}
                Ok(Err(e)) => failures.push(format!("{code} seed {seed}: {}", e.chars().take(400).collect::<String>())),
                Err(_) => failures.push(format!("{code} seed {seed}: panicked")),
            }
        }
    }
    assert!(failures.is_empty(), "{label}: {} of {} runs failed:\n{}", failures.len(), codes.len() as u64 * seeds, failures.join("\n"));
}

const SPELL_HAND: Card = Card { team: 0, code: 0, location: 0x02, sequence: 0, position: 0x8 };
const SPELL_HAND_B: Card = Card { team: 0, code: 0, location: 0x02, sequence: 1, position: 0x8 };
const SPELL_DECK: Card = Card { team: 0, code: 0, location: 0x01, sequence: 0, position: 0x8 };
const SPELL_GRAVE: Card = Card { team: 0, code: 0, location: 0x10, sequence: 0, position: 0x1 };
const HAND_MON: Card = Card { team: 0, code: 1, location: 0x02, sequence: 2, position: 0x8 };
const OPP_MON: Card = Card { team: 1, code: 1, location: 0x04, sequence: 0, position: 0x1 };

fn leak<T>(v: Vec<T>) -> &'static [T] {
    Box::leak(v.into_boxed_slice())
}

/// A Normal Spell whose activation runs `body`, and which also registers `register` (extra effects) in `initial_effect`.
fn script(register: &str, body: &str) -> &'static str {
    let s = format!(
        "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local c = e:GetHandler()
    {body}
  end)
  c:RegisterEffect(e1)
  {register}
end"
    );
    Box::leak(s.into_boxed_str())
}

fn plain() -> Vec<Vec<u8>> {
    vec![resp(5), vec![0, 0x08, 0], AUTO_PASS.to_vec()]
}

fn scenario(name: &'static str, register: &str, body: &str, cards: Vec<Card>, responses: Vec<Vec<u8>>) {
    run(&Scenario { name, script: script(register, body), cards: leak(cards), responses: leak(responses), expect: &[0x0b], activations: None, draws: (0, 0) });
}

const BREAK_LISTENER: &str = "local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
  e2:SetCode(EVENT_BREAK_EFFECT)
  e2:SetRange(LOCATION_GRAVE)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('break seen by '..e:GetHandler():GetCode()..' at '..e:GetHandler():GetLocation()..' eg '..tostring(eg)..' re '..tostring(re)..' rp '..rp) end)
  c:RegisterEffect(e2)";

/// A Graveyard-ranged continuous listener on `EVENT_BREAK_EFFECT` (Dracotail Gulamel, Magical Meltdown, Branded Lost, Artmage Pact): the
/// spell's resolution draws, breaks the effect and draws again; the copy in the Graveyard hears every break.
#[test]
fn break_effect_reaches_a_graveyard_ranged_continuous_listener() {
    scenario(
        "break effect, ranged listener",
        BREAK_LISTENER,
        "Debug.Message('before') Duel.Draw(tp, 1, REASON_EFFECT) Duel.BreakEffect() Debug.Message('after') Duel.Draw(tp, 1, REASON_EFFECT) Duel.BreakEffect() Duel.BreakEffect()",
        vec![SPELL_HAND, SPELL_GRAVE],
        plain(),
    );
}

/// Two listeners, one for each player, and a break inside a chain of two links.
#[test]
fn break_effect_listeners_of_both_players_and_a_second_link() {
    let opp_grave = Card { team: 1, code: 0, location: 0x10, sequence: 0, position: 0x1 };
    scenario(
        "break effect, both players",
        BREAK_LISTENER,
        "Duel.Draw(tp, 1, REASON_EFFECT) Duel.BreakEffect() Duel.Draw(1-tp, 1, REASON_EFFECT) Duel.BreakEffect()",
        vec![SPELL_HAND, SPELL_GRAVE, opp_grave],
        plain(),
    );
}

/// A global continuous effect (`Duel.RegisterEffect`) on `EVENT_BREAK_EFFECT`, registered by the resolving spell.
#[test]
fn break_effect_reaches_a_global_continuous_effect() {
    scenario(
        "break effect, global listener",
        "",
        "local g = Effect.CreateEffect(c)
    g:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
    g:SetCode(EVENT_BREAK_EFFECT)
    g:SetOperation(function(e, tp2, eg, ep, ev, re, r, rp) Debug.Message('global break', tp2, rp, tostring(eg)) end)
    Duel.RegisterEffect(g, tp)
    Duel.Draw(tp, 1, REASON_EFFECT) Duel.BreakEffect() Duel.Draw(tp, 1, REASON_EFFECT) Duel.BreakEffect()",
        vec![SPELL_HAND],
        plain(),
    );
}

const SPSUMMON_LISTENER: &str = "local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS)
  e2:SetCode(EVENT_SPSUMMON_SUCCESS)
  e2:SetProperty(EFFECT_FLAG_CANNOT_DISABLE)
  e2:SetRange(LOCATION_ALL)
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) Debug.Message('spsummon seen by '..e:GetHandler():GetCode()..' at '..e:GetHandler():GetLocation()..' count '..eg:GetCount()..' ep '..ep) end)
  c:RegisterEffect(e2)";

const SUMMON_BODY: &str = "local mon = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(Card.IsType, nil, TYPE_MONSTER):GetFirst()
    Debug.Message('summon', Duel.SpecialSummon(mon, 0, tp, tp, false, false, POS_FACEUP_ATTACK))";

fn summon_answers() -> Vec<Vec<u8>> {
    vec![resp(5), vec![0, 0x08, 0], resp(-1), resp(-1), vec![0, 0x04, 0], AUTO_PASS.to_vec()]
}

/// `EVENT_SPSUMMON_SUCCESS` listener with `LOCATION_ALL` (Ghost Mourner & Moonlit Chill): copies in the hand, the Deck, the Graveyard and the
/// Spell/Trap Zone all hear the Special Summon; the range includes the Deck and the Extra Deck.
#[test]
fn spsummon_success_reaches_listeners_in_every_location() {
    scenario(
        "spsummon success, range all",
        SPSUMMON_LISTENER,
        SUMMON_BODY,
        vec![SPELL_HAND, SPELL_HAND_B, SPELL_DECK, SPELL_GRAVE, HAND_MON],
        summon_answers(),
    );
}

/// The opponent's copy hears the controller's summon too (`ep` is the summoning player).
#[test]
fn spsummon_success_listener_of_the_opponent_in_the_deck() {
    let opp_deck = Card { team: 1, code: 0, location: 0x01, sequence: 0, position: 0x8 };
    scenario("spsummon success, opponent deck", SPSUMMON_LISTENER, SUMMON_BODY, vec![SPELL_HAND, opp_deck, OPP_MON, HAND_MON], summon_answers());
}

/// Key Mouse: a Level 1 Tuner on the field.
const TUNER: Card = Card { team: 0, code: 135_598, location: 0x04, sequence: 0, position: 0x1 };

/// `EFFECT_NONTUNER` on the Tuner itself, `EFFECT_FLAG_SINGLE_RANGE` with a Monster Zone range (Zalen the Shackled Dragon, Centur-Ion
/// Atrii, Assault Lich, Phantom King Hydride, Visas Samsara): `Card.IsNotTuner` is read by the Synchro procedure
/// (`card::is_not_tuner`): no effect, a plain one, a value function that says no and then yes, and an effect outside its range.
#[test]
fn nontuner_single_range_effect_makes_a_tuner_count_as_a_non_tuner() {
    scenario(
        "nontuner",
        "",
        "local t = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    Debug.Message('plain tuner', t:IsType(TYPE_TUNER), t:IsNotTuner(t, tp))
    local function reg(range, value)
      local e = Effect.CreateEffect(t)
      e:SetType(EFFECT_TYPE_SINGLE)
      e:SetProperty(EFFECT_FLAG_SINGLE_RANGE)
      e:SetCode(EFFECT_NONTUNER)
      e:SetRange(range)
      if value then e:SetValue(value) end
      t:RegisterEffect(e)
      return e
    end
    local out = reg(LOCATION_GRAVE)
    Debug.Message('out of range', t:IsNotTuner(t, tp))
    local no = reg(LOCATION_MZONE, function(e, sc) Debug.Message('value for', sc:GetCode()) return false end)
    Debug.Message('value says no', t:IsNotTuner(t, tp), t:IsNotTuner(Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst(), tp))
    local yes = reg(LOCATION_MZONE, function(e, sc) return sc == t end)
    Debug.Message('value says yes for itself', t:IsNotTuner(t, tp), t:IsNotTuner(Duel.GetFieldGroup(tp, LOCATION_HAND, 0):GetFirst(), tp))
    yes:Reset()
    no:Reset()
    reg(LOCATION_MZONE)
    Debug.Message('plain effect', t:IsNotTuner(t, tp))
    Duel.ChangePosition(t, POS_FACEDOWN_DEFENSE)
    Debug.Message('face-down', t:IsNotTuner(t, tp))
    Duel.SendtoGrave(t, REASON_EFFECT)
    Debug.Message('in the grave', t:IsNotTuner(t, tp))",
        vec![SPELL_HAND, TUNER, HAND_MON],
        plain(),
    );
}

const HAND_SYNCHRO_BODY: &str = "local t = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(Card.IsType, nil, TYPE_MONSTER):GetFirst()
    local code = EFFECT_HAND_SYNCHRO+EFFECT_SYNCHRO_CHECK
    Debug.Message('code', code, 'has before', t:IsHasEffect(code) ~= nil)
    local e1 = Effect.CreateEffect(t)
    e1:SetType(EFFECT_TYPE_SINGLE)
    e1:SetCode(code)
    e1:SetLabel(77)
    e1:SetTarget(function(e, c, sc) return true end)
    t:RegisterEffect(e1)
    local e2 = e1:Clone()
    t:RegisterEffect(e2)
    local effs = {t:GetCardEffect(code)}
    Debug.Message('has after', t:IsHasEffect(code) ~= nil, #effs, effs[1]:GetLabel(), effs[1]:GetHandler() == t)
    local hg = Duel.GetMatchingGroup(Card.IsHasEffect, tp, LOCATION_HAND+LOCATION_GRAVE, 0, nil, code)
    Debug.Message('hand and grave holders', hg:GetCount())
    for _, v in ipairs(effs) do v:Reset() end
    Debug.Message('after reset', t:IsHasEffect(code) ~= nil)
    t:RegisterEffect(e1:Clone())
    Duel.SendtoGrave(t, REASON_EFFECT)
    Debug.Message('in the grave', t:IsHasEffect(code) ~= nil, t:GetLocation())
    Duel.Draw(tp, 1, REASON_EFFECT)
    Debug.Message('after a draw', t:IsHasEffect(code) ~= nil)";

/// The single effect with code 649 (`EFFECT_HAND_SYNCHRO + EFFECT_SYNCHRO_CHECK`) a Synchro-material value function registers on a hand
/// monster (Tatsunecro, Eccentric Boy, Tatsunoko, T.G. Cyber Magician, Mecha Phantom Beast Blue Impala, Mara of the Nordic Alfar,
/// Malefic Parallel Gear): registered, found, reset like `aux.ResetEffects` does, and left behind when the card moves.
#[test]
fn hand_synchro_check_effect_on_a_hand_monster() {
    scenario("hand synchro check", "", HAND_SYNCHRO_BODY, vec![SPELL_HAND, HAND_MON], plain());
}

/// The real cards of the shapes: Dracotail Gulamel / Arthalion / Shaulas, Magical Meltdown, Artmage Pact -Awakening-, Branded Lost
/// (`EVENT_BREAK_EFFECT`), Ghost Mourner & Moonlit Chill (`EVENT_SPSUMMON_SUCCESS`, `LOCATION_ALL`).
#[test]
fn p3_real_cards_play_the_same_in_both_cores() {
    real_cards("P3 real cards", &[79_755_671, 33_760_966, 42_125_140, 47_679_935, 23_599_634, 18_973_184, 52_038_441], 4, 80);
}
