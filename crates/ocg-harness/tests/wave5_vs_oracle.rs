//! Differential scenarios of the "wave5" work: items that earlier waves refused with an assert or a script error.
//! Each scenario must give the same messages in both cores.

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

const SPELL: Card = card(0, 0, 0x02, 0, 0x8);

fn spell_script(body: &str) -> &'static str {
    Box::leak(
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
{body}
  end)
  c:RegisterEffect(e1)
end"
        )
        .into_boxed_str(),
    )
}

fn run_spell_flags(name: &str, body: &str, cards: &[Card], flags: u64) {
    run_full(
        &Scenario {
            name,
            script: spell_script(body),
            cards,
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
        },
        true,
        None,
        flags,
    );
}

fn run_spell(name: &str, body: &str, cards: &[Card]) {
    run_spell_flags(name, body, cards, 0x100_0000);
}

#[test]
fn become_linked_zone_adds_its_value_to_the_linked_zone() {
    // `field::get_linked_zone` (not `actually_linked`): every EFFECT_BECOME_LINKED_ZONE value adds its player's half (low 7 bits
    // for player 0, bits 16.. for player 1). `Duel.GetLinkedZone` / `GetFreeLinkedZone` read it.
    run_spell(
        "become linked zone",
        "    Debug.Message('before', Duel.GetLinkedZone(tp), Duel.GetLinkedZone(1 - tp))
    local a = Effect.CreateEffect(e:GetHandler())
    a:SetType(EFFECT_TYPE_FIELD) a:SetCode(EFFECT_BECOME_LINKED_ZONE) a:SetValue(0x00430005)
    Duel.RegisterEffect(a, tp)
    Debug.Message('one', Duel.GetLinkedZone(tp), Duel.GetLinkedZone(1 - tp), Duel.GetFreeLinkedZone(tp))
    local b = Effect.CreateEffect(e:GetHandler())
    b:SetType(EFFECT_TYPE_FIELD) b:SetCode(EFFECT_BECOME_LINKED_ZONE) b:SetValue(function(e) Debug.Message('value fn') return 0x0008 end)
    Duel.RegisterEffect(b, 1 - tp)
    Debug.Message('two', Duel.GetLinkedZone(tp), Duel.GetLinkedZone(1 - tp))
    a:Reset()
    Debug.Message('reset', Duel.GetLinkedZone(tp), Duel.GetLinkedZone(1 - tp))",
        &[SPELL, card(0, 1, 0x04, 0, 0x1)],
    );
}

#[test]
fn readjust_after_the_third_call_sends_the_handler_to_the_grave() {
    // `Duel.Readjust` counts its calls per handler in `core.readjust_map`; the fourth one sends the handler to the
    // Graveyard (`REASON_RULE`, no reason effect) and yields until that move is done.
    run_spell(
        "readjust fourth",
        "    local h = e:GetHandler()
    for i = 1, 5 do
      Debug.Message('call', i, h:GetLocation(), h:GetReason())
      Duel.Readjust()
    end
    Debug.Message('after', h:GetLocation(), h:GetReason(), h:GetReasonEffect() == nil, h:GetPreviousLocation())",
        &[SPELL, card(0, 1, 0x04, 0, 0x1)],
    );
}

const UMI: u32 = 22702055;
const YAMI: u32 = 59197169;
const FACEUP_FIELD: u64 = 0x100_0000 | 0x400;

#[test]
fn faceup_field_ruling_destroys_the_old_field_spell_on_move_to_field() {
    // `MoveToField` step 0: with DUEL_1_FACEUP_FIELD the Field Spell already in the zone is destroyed (`destroy`, REASON_RULE),
    // without it sent to the Graveyard (`send_to`).
    for (name, flags) in [
        ("faceup field move", FACEUP_FIELD),
        ("faceup field move off", 0x100_0000),
    ] {
        run_spell_flags(
            name,
            "    local f = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(function(c) return c:IsCode(22702055) end, nil):GetFirst()
    Debug.Message('move', Duel.MoveToField(f, tp, tp, LOCATION_FZONE, POS_FACEUP, true))
    local old = Duel.GetFieldCard(tp, LOCATION_GRAVE, 0)
    Debug.Message('old', old and old:GetCode(), old and old:GetReason())",
            &[SPELL, card(0, UMI, 0x02, 1, 0x8), card(0, YAMI, 0x08, 5, 0x1)],
            flags,
        );
    }
}

#[test]
fn faceup_field_ruling_removes_the_opponents_faceup_field_spell_on_activation() {
    // activating a Field Spell with DUEL_1_FACEUP_FIELD: the opponent's face-up Field Spell stops working when the activation
    // starts to resolve (`enable_field_effect(false)`) and is destroyed (REASON_RULE) when it is done.
    for (name, flags) in [
        ("faceup field activation", FACEUP_FIELD),
        ("faceup field activation off", 0x100_0000),
    ] {
        run_full(
            &Scenario {
                name,
                script: "",
                cards: &[card(0, 0, 0x02, 0, 0x8), card(1, YAMI, 0x08, 5, 0x1)],
                responses: &[resp(5), resp(-1), resp(-1), resp(-1)],
                expect: &[0x0b],
                activations: Some(1),
                draws: (0, 0),
            },
            true,
            Some(UMI),
            flags,
        );
    }
}

#[test]
fn six_step_battle_step_skips_empty_battle_start_and_confirm_windows() {
    // DUEL_6_STEP_BATLLE_STEP (Goat format): the damage-step windows at the start of the damage step and before the damage
    // calculation only open when triggers are pending; the window after the damage calculation (45) opens by itself.
    for (name, flags) in [
        ("six step", 0x100_0000 | 0x08),
        ("six step off", 0x100_0000),
    ] {
        run_full(
            &Scenario {
                name,
                script: "function s.initial_effect(c) end",
                cards: &[card(0, 1, 0x04, 0, 0x1), card(1, 1, 0x04, 0, 0x1)],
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
                ],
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
fn six_step_battle_step_opens_the_windows_when_a_trigger_is_pending() {
    // a forced EVENT_BATTLE_START trigger is pending at the start of the damage step, so the windows that the 6-step ruling
    // skips when nothing waits do open (`previous_point_event_had_any_trigger_to_resolve` gates the confirm window).
    for (name, flags) in [
        ("six step trigger", 0x100_0000 | 0x08),
        ("six step trigger off", 0x100_0000),
    ] {
        run_full(
            &Scenario {
                name,
                script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_F) e1:SetCode(EVENT_BATTLE_START)
  e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e) Debug.Message('battle start trigger') end)
  c:RegisterEffect(e1)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_F) e2:SetCode(EVENT_BATTLED)
  e2:SetRange(LOCATION_MZONE)
  e2:SetOperation(function(e) Debug.Message('battled trigger') end)
  c:RegisterEffect(e2)
end",
                cards: &[card(0, 0, 0x04, 0, 0x1), card(1, 1, 0x04, 0, 0x1)],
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
                ],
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

fn oath_proc_script(kind: &str) -> String {
    let (code, extra) = match kind {
        "summon" => ("EFFECT_SUMMON_PROC", "EVENT_SUMMON"),
        _ => ("EFFECT_SPSUMMON_PROC", "EVENT_SPSUMMON"),
    };
    format!(
        "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_FIELD)
  e1:SetCode({code})
  e1:SetProperty(EFFECT_FLAG_UNCOPYABLE+EFFECT_FLAG_CANNOT_DISABLE)
  e1:SetRange(LOCATION_HAND)
  e1:SetCountLimit(1, id, EFFECT_COUNT_CODE_OATH)
  e1:SetCondition(function(e, c) Debug.Message('cond', c ~= nil) return c == nil or Duel.GetLocationCount(c:GetControler(), LOCATION_MZONE) > 0 end)
  c:RegisterEffect(e1)
  local e3 = Effect.CreateEffect(c)
  e3:SetType(EFFECT_TYPE_IGNITION) e3:SetRange(LOCATION_HAND)
  e3:SetCountLimit(1, id, EFFECT_COUNT_CODE_OATH)
  e3:SetOperation(function() end)
  c:RegisterEffect(e3)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode({extra})
  e2:SetOperation(function(e, tp, eg, ep, ev, re, r, rp)
    Debug.Message('negating', eg:GetCount(), ep)
    Duel.NegateSummon(eg)
  end)
  Duel.RegisterEffect(e2, 0)
end"
    )
}

#[test]
fn a_negated_summon_gives_back_the_oath_count_of_its_procedure() {
    // `SpSummonRule` / `SummonRule` negated path (DUEL_CANNOT_SUMMON_OATH_OLD off): an EFFECT_COUNT_CODE_OATH count of the
    // procedure effect is taken back (`dec_effect_code`), so the same procedure is offered again.
    for (name, kind, responses) in [
        (
            "oath normal summon proc",
            "summon",
            vec![
                resp(0),
                vec![0, 0x04, 0],
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(7),
            ],
        ),
        (
            "oath special summon proc",
            "spsummon",
            vec![
                resp(1),
                vec![0, 0x04, 0],
                resp(1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(7),
            ],
        ),
    ] {
        let script = Box::leak(oath_proc_script(kind).into_boxed_str());
        let responses: &'static [Vec<u8>] = Box::leak(responses.into_boxed_slice());
        run(&Scenario {
            name,
            script,
            cards: &[card(0, 0, 0x02, 0, 0x8), card(0, 0, 0x02, 1, 0x8)],
            responses,
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        });
    }
}

fn run_spell_responses(
    name: &str,
    body: &str,
    cards: &[Card],
    flags: u64,
    responses: &'static [Vec<u8>],
) {
    run_full(
        &Scenario {
            name,
            script: spell_script(body),
            cards,
            responses,
            expect: &[0x0b],
            activations: Some(1),
            draws: (0, 0),
        },
        true,
        None,
        flags,
    );
}

#[test]
fn move_to_field_takes_the_symbolic_monster_and_spell_zones() {
    // `field::move_to_field` turns LOCATION_MMZONE / EMZONE / STZONE into a location and a zone mask before the processor runs
    // (the old port refused these constants); an Extra Monster Zone mask is offered even without the rule bit.
    let responses: &'static [Vec<u8>] = Box::leak(Box::new([
        resp(5),
        vec![0, 0x08, 0],
        resp(-1),
        resp(-1),
        vec![0, 0x04, 2],
        vec![0, 0x04, 5],
        vec![0, 0x04, 6],
        vec![0, 0x04, 1],
        resp(-1),
        resp(-1),
    ]));
    run_spell_responses(
        "move to field symbolic",
        "    local hand = Duel.GetFieldGroup(tp, LOCATION_HAND, 0):Filter(function(c) return c ~= e:GetHandler() end, nil)
    local m1, m2, st = hand:GetFirst(), hand:GetNext(), nil
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local onfield = g:GetFirst()
    Debug.Message('mmzone', Duel.MoveToField(m1, tp, tp, LOCATION_MMZONE, POS_FACEUP_ATTACK, true), m1:GetLocation(), m1:GetSequence())
    Debug.Message('emzone', Duel.MoveToField(m2, tp, tp, LOCATION_EMZONE, POS_FACEUP_ATTACK, true), m2:GetLocation(), m2:GetSequence())
    Debug.Message('mzone to emzone', Duel.MoveToField(onfield, tp, tp, LOCATION_EMZONE, POS_FACEUP_ATTACK, true), onfield:GetLocation(), onfield:GetSequence())
    Debug.Message('mzone to mmzone again', Duel.MoveToField(m1, tp, tp, LOCATION_MMZONE, POS_FACEUP_ATTACK, true), m1:GetSequence())",
        &[SPELL, card(0, 1, 0x02, 1, 0x8), card(0, 1, 0x02, 2, 0x8), card(0, 1, 0x04, 0, 0x1)],
        0x100_0000 | 0x2000,
        responses,
    );
}

#[test]
fn move_to_field_takes_the_symbolic_spell_pendulum_and_field_zones() {
    // LOCATION_STZONE (zone mask 0x1f), LOCATION_PZONE (a Pendulum card goes through the Pendulum Zone prompt) and LOCATION_FZONE
    // with a Spell already in the Spell/Trap Zone (the destination is compared as given, so the move is not skipped).
    const POT: u32 = 55144522;
    const PENDULUM: u32 = 16178681;
    let responses: &'static [Vec<u8>] = Box::leak(Box::new([
        resp(5),
        vec![0, 0x08, 0],
        resp(-1),
        resp(-1),
        vec![0, 0x08, 3],
        vec![0, 0x08, 4],
        resp(-1),
        resp(-1),
    ]));
    run_spell_responses(
        "move to field spell zones",
        "    local hand = Duel.GetFieldGroup(tp, LOCATION_HAND, 0)
    local pot = hand:Filter(function(c) return c:IsCode(55144522) end, nil):GetFirst()
    local pend = hand:Filter(function(c) return c:IsCode(16178681) end, nil):GetFirst()
    local umi = hand:Filter(function(c) return c:IsCode(22702055) end, nil):GetFirst()
    Debug.Message('stzone', Duel.MoveToField(pot, tp, tp, LOCATION_STZONE, POS_FACEUP, true), pot:GetLocation(), pot:GetSequence())
    Debug.Message('pzone', Duel.MoveToField(pend, tp, tp, LOCATION_PZONE, POS_FACEUP, true), pend:GetLocation(), pend:GetSequence())
    Debug.Message('fzone', Duel.MoveToField(umi, tp, tp, LOCATION_FZONE, POS_FACEUP, true), umi:GetLocation(), umi:GetSequence())
    Debug.Message('stzone again', Duel.MoveToField(pot, tp, tp, LOCATION_FZONE, POS_FACEUP, true), pot:GetLocation(), pot:GetSequence())",
        &[SPELL, card(0, POT, 0x02, 1, 0x8), card(0, PENDULUM, 0x02, 2, 0x8), card(0, UMI, 0x02, 3, 0x8)],
        0x100_0000 | 0x800,
        responses,
    );
}

#[test]
fn copy_and_replace_effect_of_a_card_without_a_loaded_script() {
    // `card::copy_effect` / `replace_effect` go through `interpreter::call_code_function`, which creates the class `c<code>`
    // and reads its script; with no script the call logs "attempt to call an error function" and the copy still counts
    // (copy id, the EFFECT_ADD_TYPE effect of a Normal Monster). The old port stopped the duel with a script error.
    run_spell(
        "copy without script",
        "    local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local n = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE):GetFirst()
    Debug.Message('type', m:GetType())
    Debug.Message('copy', m:CopyEffect(16178681, RESET_EVENT + RESETS_STANDARD, 1))
    Debug.Message('after copy', m:GetType(), #{m:GetCardEffect()})
    Debug.Message('copy missing code', m:CopyEffect(99999999, RESET_EVENT + RESETS_STANDARD, 1))
    Debug.Message('replace', n:ReplaceEffect(16178681, RESET_EVENT + RESETS_STANDARD, 1))
    Debug.Message('after replace', n:GetType(), #{n:GetCardEffect()})
    Debug.Message('replace missing code', n:ReplaceEffect(99999998, RESET_EVENT + RESETS_STANDARD))",
        &[SPELL, card(0, 1, 0x04, 0, 0x1), card(1, 1, 0x04, 0, 0x1)],
    );
}

#[test]
fn getters_take_summon_context_arguments() {
    // `GetCode` / `GetType` / `GetAttribute` / `GetRace` / `GetSetCard` / `IsSetCard` / `IsSummonCode` and the property predicates with
    // `(scard, sumtype, playerid)`; the stat getters (`GetLevel`, `GetRank`, `GetLink`) ignore extra arguments. A property effect
    // with an operation only applies when the operation accepts the summon context.
    run_spell(
        "summon context getters",
        "    local m = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    local sc = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE):GetFirst()
    local function reg(code, value, accept)
      local x = Effect.CreateEffect(m)
      x:SetType(EFFECT_TYPE_SINGLE) x:SetCode(code) x:SetValue(value)
      x:SetOperation(function(e, scard, sumtype, player) Debug.Message('op', code, scard == sc, sumtype, player) return accept end)
      m:RegisterEffect(x)
    end
    reg(EFFECT_ADD_CODE, 4444, true) reg(EFFECT_ADD_TYPE, TYPE_TUNER, true) reg(EFFECT_ADD_RACE, RACE_DRAGON, false)
    reg(EFFECT_ADD_ATTRIBUTE, ATTRIBUTE_LIGHT, true) reg(EFFECT_ADD_SETCODE, 0x123, true)
    local function show(tag, ...) Debug.Message(tag, ...) end
    show('code', m:GetCode(), m:GetCode(sc, SUMMON_TYPE_FUSION, tp), m:GetCode(sc, SUMMON_TYPE_SYNCHRO))
    show('type', m:GetType(), m:GetType(sc, SUMMON_TYPE_SYNCHRO, tp), m:GetType(nil, SUMMON_TYPE_FUSION))
    show('race', m:GetRace(), m:GetRace(sc, SUMMON_TYPE_LINK, tp), m:GetAttribute(), m:GetAttribute(sc, SUMMON_TYPE_XYZ, tp))
    show('set', m:IsSetCard(0x123), m:IsSetCard(0x123, sc, SUMMON_TYPE_SYNCHRO, tp), m:IsSetCard({0x1, 0x123}, sc, SUMMON_TYPE_XYZ), #{m:GetSetCard(sc, SUMMON_TYPE_SYNCHRO, tp)})
    show('summon code', m:IsSummonCode(sc, SUMMON_TYPE_SYNCHRO, tp, 4444), m:IsSummonCode(sc, SUMMON_TYPE_SYNCHRO, tp, 1, 2), m:IsSummonCode(nil, 0, 2, 4444, 9))
    show('is', m:IsType(TYPE_TUNER, sc, SUMMON_TYPE_SYNCHRO, tp), m:IsRace(RACE_DRAGON, sc, SUMMON_TYPE_LINK, tp), m:IsAttribute(ATTRIBUTE_LIGHT, sc, SUMMON_TYPE_XYZ, tp), m:IsExactType(TYPE_TUNER, sc, SUMMON_TYPE_SYNCHRO, tp))
    show('stats', m:GetLevel(sc, SUMMON_TYPE_SYNCHRO, tp), m:GetRank(sc), m:GetLink(sc, 1, 2), m:GetLinkMarker(sc))",
        &[SPELL, card(0, 1, 0x04, 0, 0x1), card(1, 1, 0x04, 0, 0x1)],
    );
}

fn force_activate_script(value: &str, extra: &str) -> &'static str {
    Box::leak(
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetProperty(0, EFFECT_FLAG2_FORCE_ACTIVATE_LOCATION)
  e1:SetValue({value})
  e1:SetOperation(function(e, tp)
    local h = e:GetHandler()
    Debug.Message('resolving', h:GetLocation(), h:GetSequence(), h:GetPosition(), h:GetType())
{extra}
  end)
  c:RegisterEffect(e1)
end"
        )
        .into_boxed_str(),
    )
}

fn force_activate(name: &str, value: &str, responses: Vec<Vec<u8>>) {
    let responses: &'static [Vec<u8>] = Box::leak(responses.into_boxed_slice());
    run_full(
        &Scenario {
            name,
            script: force_activate_script(value, ""),
            cards: &[SPELL],
            responses,
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
        0x100_0000,
    );
}

// EFFECT_FLAG2_FORCE_ACTIVATE_LOCATION: AddChain puts the activated card into the location the effect's value names (a Spell card
// into the Monster Zone face-up attack, with the zone check of `is_activateable`); a value of 0 ends the step without activating (the oracle then loops forever, so that case has no test).
#[test]
fn force_activate_location_into_the_monster_zone() {
    force_activate(
        "force activate mzone",
        "LOCATION_MZONE",
        vec![
            resp(5),
            vec![0, 0x04, 2],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
    );
}

#[test]
fn force_activate_location_into_the_spell_zone() {
    force_activate(
        "force activate szone",
        "LOCATION_SZONE",
        vec![
            resp(5),
            vec![0, 0x08, 2],
            resp(-1),
            resp(-1),
            resp(-1),
            resp(-1),
        ],
    );
}
