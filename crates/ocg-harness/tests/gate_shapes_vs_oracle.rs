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
    let Some((lib, cs, cdb)) = setup() else {
        return;
    };
    let base = Corpus::load(
        &[&cdb],
        vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
    )
    .unwrap();
    static ORACLE: std::sync::OnceLock<OracleLib> = std::sync::OnceLock::new();
    let lib: &OracleLib = ORACLE.get_or_init(|| OracleLib::load(&lib).unwrap());
    let mut failures = Vec::new();
    for &code in codes {
        for seed in 1..=seeds {
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                rcd::run_card(lib, &base, code, seed, responses)
            }));
            match run {
                Ok(Ok(_)) => {}
                Ok(Err(e)) => failures.push(format!(
                    "{code} seed {seed}: {}",
                    e.chars().take(400).collect::<String>()
                )),
                Err(_) => failures.push(format!("{code} seed {seed}: panicked")),
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{label}: {} of {} runs failed:\n{}",
        failures.len(),
        codes.len() as u64 * seeds,
        failures.join("\n")
    );
}

const SPELL_HAND: Card = Card {
    team: 0,
    code: 0,
    location: 0x02,
    sequence: 0,
    position: 0x8,
};
const SPELL_HAND_B: Card = Card {
    team: 0,
    code: 0,
    location: 0x02,
    sequence: 1,
    position: 0x8,
};
const SPELL_DECK: Card = Card {
    team: 0,
    code: 0,
    location: 0x01,
    sequence: 0,
    position: 0x8,
};
const SPELL_GRAVE: Card = Card {
    team: 0,
    code: 0,
    location: 0x10,
    sequence: 0,
    position: 0x1,
};
const HAND_MON: Card = Card {
    team: 0,
    code: 1,
    location: 0x02,
    sequence: 2,
    position: 0x8,
};
const OPP_MON: Card = Card {
    team: 1,
    code: 1,
    location: 0x04,
    sequence: 0,
    position: 0x1,
};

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

fn scenario(
    name: &'static str,
    register: &str,
    body: &str,
    cards: Vec<Card>,
    responses: Vec<Vec<u8>>,
) {
    run(&Scenario {
        name,
        script: script(register, body),
        cards: leak(cards),
        responses: leak(responses),
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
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
    let opp_grave = Card {
        team: 1,
        code: 0,
        location: 0x10,
        sequence: 0,
        position: 0x1,
    };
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
    vec![
        resp(5),
        vec![0, 0x08, 0],
        resp(-1),
        resp(-1),
        vec![0, 0x04, 0],
        AUTO_PASS.to_vec(),
    ]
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
    let opp_deck = Card {
        team: 1,
        code: 0,
        location: 0x01,
        sequence: 0,
        position: 0x8,
    };
    scenario(
        "spsummon success, opponent deck",
        SPSUMMON_LISTENER,
        SUMMON_BODY,
        vec![SPELL_HAND, opp_deck, OPP_MON, HAND_MON],
        summon_answers(),
    );
}

/// Key Mouse: a Level 1 Tuner on the field.
const TUNER: Card = Card {
    team: 0,
    code: 135_598,
    location: 0x04,
    sequence: 0,
    position: 0x1,
};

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
    scenario(
        "hand synchro check",
        "",
        HAND_SYNCHRO_BODY,
        vec![SPELL_HAND, HAND_MON],
        plain(),
    );
}

// ---- P1: Flip effects (`EFFECT_TYPE_SINGLE | EFFECT_TYPE_FLIP | EFFECT_TYPE_TRIGGER_F/O`, code `EVENT_FLIP`) ----

/// Absorbing Jar, Morphing Jar, Dice Jar, Worm Noble: real Flip monsters (forced, no target to choose).
const ABSORBING_JAR: u32 = 3_900_605;
const MORPHING_JAR: u32 = 33_508_719;
const DICE_JAR: u32 = 3_549_275;
const WORM_NOBLE: u32 = 7_700_132;

fn fd_mon(team: u8, code: u32, sequence: u32) -> Card {
    Card {
        team,
        code,
        location: 0x04,
        sequence,
        position: 0x8,
    }
}

/// A spell that turns every face-down monster on the field face-up (`ChangePosition`, reason: a resolving chain link) next to the real
/// Flip monsters whose scripts are kept.
fn flip_spell(keep: &str) -> &'static str {
    let s = format!(
        "-- keep scripts: {keep}
function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, LOCATION_MZONE):Filter(Card.IsFacedown, nil)
    Debug.Message('flipping', g:GetCount(), Duel.ChangePosition(g, POS_FACEUP_DEFENSE))
  end)
  c:RegisterEffect(e1)
end"
    );
    Box::leak(s.into_boxed_str())
}

fn flip_scenario(
    name: &'static str,
    script: &'static str,
    cards: Vec<Card>,
    responses: Vec<Vec<u8>>,
) {
    run_with(
        &Scenario {
            name,
            script,
            cards: leak(cards),
            responses: leak(responses),
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

/// A forced Flip effect, the monster turned face-up by an effect (`ChangePosition`: `EVENT_FLIP` on the card, `EVENT_CHANGE_POS`, the
/// trigger after the chain link, `delayed_enable_set`).
#[test]
fn flip_effect_of_a_monster_turned_up_by_a_spell() {
    let spell = Card {
        team: 0,
        code: 0,
        location: 0x02,
        sequence: 0,
        position: 0x8,
    };
    flip_scenario(
        "flip, by spell",
        flip_spell("3900605"),
        vec![spell, fd_mon(0, ABSORBING_JAR, 0)],
        vec![resp(5), vec![0, 0x08, 0], AUTO_PASS.to_vec()],
    );
}

/// Two Flip monsters turned up by one spell: two simultaneous Flip triggers of one player (chain order chosen), and one of each player.
#[test]
fn several_flip_effects_from_one_event_form_one_chain() {
    let spell = Card {
        team: 0,
        code: 0,
        location: 0x02,
        sequence: 0,
        position: 0x8,
    };
    flip_scenario(
        "flip twice",
        flip_spell("3900605, 33508719"),
        vec![
            spell,
            fd_mon(0, ABSORBING_JAR, 0),
            fd_mon(0, MORPHING_JAR, 1),
        ],
        vec![resp(5), vec![0, 0x08, 0], AUTO_PASS.to_vec()],
    );
    let spell = Card {
        team: 0,
        code: 0,
        location: 0x02,
        sequence: 0,
        position: 0x8,
    };
    flip_scenario(
        "flip, both players",
        flip_spell("3900605, 33508719"),
        vec![
            spell,
            fd_mon(0, ABSORBING_JAR, 0),
            fd_mon(1, MORPHING_JAR, 0),
        ],
        vec![resp(5), vec![0, 0x08, 0], AUTO_PASS.to_vec()],
    );
}

/// Flip Summon from the idle prompt (`EVENT_FLIP` on the card, `EVENT_FLIP_SUMMON_SUCCESS`, then the Flip trigger).
#[test]
fn flip_effect_when_flip_summoned() {
    flip_scenario(
        "flip summon",
        "-- keep scripts: 3900605, 3549275",
        vec![fd_mon(0, ABSORBING_JAR, 0), fd_mon(0, DICE_JAR, 1)],
        vec![resp(2), AUTO_PASS.to_vec()],
    );
}

/// A face-down Flip monster attacked: it is turned face-up at the damage step (`EVENT_FLIP` raised with `flip_delayed` bookkeeping), and
/// Worm Noble's Flip effect resolves in the Damage Step.
#[test]
fn flip_effect_of_an_attacked_monster() {
    let attacker = Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: 0,
        position: 0x1,
    };
    flip_scenario(
        "flip, attacked",
        "-- keep scripts: 7700132, 3900605",
        vec![
            attacker,
            fd_mon(1, WORM_NOBLE, 0),
            fd_mon(1, ABSORBING_JAR, 1),
        ],
        vec![
            resp(7),
            resp(-1),
            resp(7),
            resp(-1),
            resp(6),
            resp(-1),
            resp(1),
            vec![2, 0, 0, 0, 1, 0, 0, 0, 0],
            vec![0xff, 1],
        ],
    );
}

/// The real cards of the shapes: Dracotail Gulamel / Arthalion / Shaulas, Magical Meltdown, Artmage Pact -Awakening-, Branded Lost
/// (`EVENT_BREAK_EFFECT`), Ghost Mourner & Moonlit Chill (`EVENT_SPSUMMON_SUCCESS`, `LOCATION_ALL`).
#[test]
fn p3_real_cards_play_the_same_in_both_cores() {
    real_cards(
        "P3 real cards",
        &[
            79_755_671, 33_760_966, 42_125_140, 47_679_935, 23_599_634, 18_973_184, 52_038_441,
        ],
        4,
        80,
    );
}

/// The 192 Flip monsters of the pool that have a script (`SINGLE | FLIP | TRIGGER_F/O` on `EVENT_FLIP`; the census list), one card in hand, fillers,
/// 3 seeds of 120 responses each.
const P1_CARDS: [u32; 192] = [
    62121, 759393, 1347977, 1571945, 2088870, 3056267, 3549275, 3900605, 5010422, 5257687, 6783559,
    7089711, 7392745, 7700132, 7802006, 7914843, 8634636, 9076207, 10389794, 11159464, 11677278,
    13409151, 13532663, 14506878, 14618326, 14644902, 16226786, 16768387, 19327348, 21502796,
    23920796, 23927567, 24140059, 24317029, 27132350, 28118128, 28465301, 28933734, 29216198,
    30069398, 31440542, 31560081, 32362575, 33066139, 33508719, 34124316, 35195612, 35209994,
    37101832, 37620434, 37744402, 37970940, 38247752, 38815069, 39180960, 40267580, 42679662,
    43066927, 43716289, 44072894, 45141844, 45702357, 46461247, 47985614, 49144107, 50074522,
    50122883, 50415441, 51043243, 51371017, 54652250, 54747648, 55763552, 56605802, 56839613,
    57346400, 57409948, 58760121, 60694662, 61831093, 62437709, 63018132, 65878864, 67248304,
    67646312, 69579761, 71283180, 72053645, 72427512, 72439556, 73318863, 73414375, 73431236,
    74364659, 74713516, 75946257, 76593718, 77491079, 78636495, 78706415, 79106360, 80551022,
    81522098, 81843628, 81863068, 81873903, 81985784, 82099401, 82176812, 82933935, 83994646,
    84550200, 84926738, 85401123, 85489096, 86801871, 87557188, 87621407, 88438982, 88650530,
    89732524, 90020065, 90147755, 93730409, 96384007, 98263709, 1151281, 3717252, 4939890, 5220687,
    6104968, 6361316, 10698416, 11375683, 12678601, 15710054, 16428514, 16769305, 20281581,
    21607304, 24158464, 24635329, 27189308, 28357177, 30328508, 30608985, 31118030, 31759689,
    32231618, 37445295, 41255165, 42713844, 42921475, 42932862, 46083111, 47556396, 48468330,
    48659020, 49919798, 51023024, 51205763, 52551211, 53620899, 64734090, 64977888, 65976795,
    66069967, 66675911, 67284107, 67503139, 67744384, 67853262, 68625727, 68860936, 71315423,
    77723643, 78202553, 79279397, 79627627, 83293307, 85586937, 88316955, 91501248, 92079625,
    92784374, 92970404, 93920745, 94142993, 94230224, 95072744, 95218695, 97518132,
];

#[test]
fn p1_real_flip_cards_play_the_same_in_both_cores() {
    real_cards("P1 real cards", &P1_CARDS, 3, 120);
}

// ---- P2: Gemini summon (`EFFECT_GEMINI_SUMMONABLE`, `SUMMON_TYPE_GEMINI`, `EFFECT_GEMINI_STATUS`) ----

fn hand_card(code: u32, sequence: u32) -> Card {
    Card {
        team: 0,
        code,
        location: 0x02,
        sequence,
        position: 0x8,
    }
}

fn gemini_scenario(
    name: &'static str,
    script: &'static str,
    cards: Vec<Card>,
    responses: Vec<Vec<u8>>,
) {
    run_with(
        &Scenario {
            name,
            script,
            cards: leak(cards),
            responses: leak(responses),
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

fn field_card(code: u32, sequence: u32, position: u32) -> Card {
    Card {
        team: 0,
        code,
        location: 0x04,
        sequence,
        position,
    }
}

/// A face-up Gemini monster on the field is offered again by the Idle prompt and summoned again (no zone prompt, `SUMMON_TYPE_GEMINI`,
/// `EFFECT_GEMINI_STATUS`), once.
#[test]
fn gemini_monster_is_summoned_again_from_the_field() {
    gemini_scenario(
        "gemini twice",
        "-- keep scripts: 16984449",
        vec![field_card(16_984_449, 0, 0x1)],
        vec![resp(0), AUTO_PASS.to_vec()],
    );
}

/// The summon count is spent by a Normal Summon of the hand, so the field Gemini monster is not offered; with the count free, both the
/// hand card (index 0) and the field card (index 1) are; a face-down one is not.
#[test]
fn gemini_resummon_respects_the_summon_count_and_position() {
    gemini_scenario(
        "gemini count",
        "-- keep scripts: 16984449, 15767889",
        vec![hand_card(15_767_889, 0), field_card(16_984_449, 0, 0x1)],
        vec![resp(0), vec![0xfd, 0], AUTO_PASS.to_vec()],
    );
    gemini_scenario(
        "gemini field second",
        "-- keep scripts: 16984449, 15767889",
        vec![hand_card(15_767_889, 0), field_card(16_984_449, 0, 0x1)],
        vec![resp(1 << 16), AUTO_PASS.to_vec()],
    );
    gemini_scenario(
        "gemini facedown",
        "-- keep scripts: 16984449",
        vec![field_card(16_984_449, 0, 0x8)],
        vec![AUTO_PASS.to_vec()],
    );
}

/// The 45 Gemini monsters of the pool (`SINGLE | EFFECT_GEMINI_SUMMONABLE`), one in the hand, 4 seeds of 120 responses.
#[test]
fn p2_gemini_cards_play_the_same_in_both_cores() {
    let codes: Vec<u32> = include_str!("gemini_codes.txt")
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect();
    assert_eq!(codes.len(), 45);
    real_cards("Gemini", &codes, 4, 120);
}

/// The 7 monsters that register `EFFECT_CANNOT_DISABLE_SPSUMMON` on themselves (`SINGLE`), read by the Special Summon units.
#[test]
fn p2_cannot_disable_spsummon_cards_play_the_same_in_both_cores() {
    real_cards(
        "CANNOT_DISABLE_SPSUMMON",
        &[
            17_469_113, 24_643_913, 41_517_789, 4_335_427, 52_653_092, 91_588_074, 93_368_494,
        ],
        4,
        120,
    );
}

/// The 23 Union monsters (`EFFECT_UNION_STATUS` / `EFFECT_OLDUNION_STATUS` singles, registered when one is equipped / unequipped): played with
/// fillers, the random client equips them to a filler (`get_union_count`, `CheckEquipTarget`, `CheckUnionTarget` read the markers).
#[test]
fn p2_union_cards_play_the_same_in_both_cores() {
    let codes = [
        6_355_563u32,
        7_369_217,
        19_190_082,
        23_265_594,
        30_012_506,
        31_768_112,
        33_744_268,
        38_783_169,
        39_299_733,
        39_890_958,
        42_940_404,
        48_568_432,
        63_676_256,
        64_500_000,
        70_298_454,
        77_411_244,
        78_349_103,
        79_538_761,
        81_951_640,
        87_564_935,
        87_798_440,
        89_357_740,
        99_249_638,
    ];
    real_cards("Union", &codes, 8, 200);
}

/// The 22 cards that register a `SINGLE` `EFFECT_CANNOT_ACTIVATE` (inert: only `filter_player_effect` reads the code, and only for aura effects).
#[test]
fn p2_single_cannot_activate_cards_play_the_same_in_both_cores() {
    let codes = [
        712_559u32, 7_044_562, 8_820_526, 10_928_224, 12_152_769, 16_938_770, 21_862_633,
        29_369_059, 32_061_744, 33_438_666, 39_695_323, 48_422_921, 48_940_337, 49_904_658,
        53_989_821, 57_775_790, 60_709_218, 60_822_251, 79_759_861, 81_000_306, 98_570_539,
    ];
    real_cards("CANNOT_ACTIVATE", &codes, 8, 200);
}

/// The remaining one-card shapes: Vicious Claw (`FIELD` `EFFECT_CANNOT_USE_AS_COST`), Forbidden Ritual Art (`FIELD` `EFFECT_EXTRA_RITUAL_MATERIAL`),
/// Number 26: Spaceway Octobypass (`SINGLE` `EFFECT_CANNOT_SELECT_BATTLE_TARGET`), Explossum, Mistaken Accusation. The random lockstep
/// rarely reaches the runtime registration of these; the card-targeted `ocg-diff` pool (`docs`) is the measurement that does.
#[test]
fn p2_one_card_shapes_play_the_same_in_both_cores() {
    real_cards(
        "one-card shapes",
        &[75_524_092, 12_157_563, 39_622_156, 38_210_374, 89_883_517],
        20,
        300,
    );
}
