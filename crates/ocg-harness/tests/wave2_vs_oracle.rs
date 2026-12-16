//! Differential scenarios of the "wave2" work (docs/rust-ocgcore-census.md section 5): real divergences found by the
//! random differential games, each reduced to a scenario that must give the same messages in both cores.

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
fn level_effects_apply_in_effect_id_order_across_update_and_change() {
    // `card::get_level` collects EFFECT_UPDATE_LEVEL, EFFECT_CHANGE_LEVEL and EFFECT_CHANGE_LEVEL_FINAL effects in one set and
    // `filter_effect(.., sort = TRUE)` sorts the whole set by effect id. E Stranger Big Bang raises its Level (UPDATE, e2),
    // then sets it to 5 (CHANGE, e3), then raises it again on a later turn: the second UPDATE is newer than the CHANGE and
    // counts (Level 8, so the Battle Start window offers e3 again). Both cores must show the same Level (field query) and window.
    run_with(
        &Scenario {
            name: "level effect order",
            script: "",
            cards: &[
                card(1, 0, 0x04, 0, 0x1),
                card(0, 1, 0x04, 0, 0x1),
                card(0, 1, 0x04, 1, 0x1),
                card(1, 1, 0x04, 1, 0x1),
            ],
            responses: &[
                resp(7),
                vec![0xfe],
                resp(5),
                vec![0xfe],
                resp(6),
                resp(-1),
                resp(0),
                vec![0xfe],
                ocg_harness::prompt::cards_response(&[0]),
                vec![0xfe],
                resp(3),
                vec![0xfe],
                resp(7),
                vec![0xfe],
                resp(5),
                vec![0xfe],
                resp(6),
                resp(-1),
            ],
            expect: &[0x10],
            activations: None,
            draws: (0, 0),
        },
        true,
        Some(49139666),
    );
}

#[test]
fn equip_type_self_destroy_effect_destroys_the_equip_card() {
    // Explossum (38210374) equips itself to a face-up Xyz monster the opponent controls and registers an
    // EFFECT_TYPE_EQUIP + EFFECT_SELF_DESTROY effect with a condition (the equipped monster has no Xyz material):
    // `adjust_self_destroy_set` finds it through `is_affected_by_effect` (equip effects count) and destroys the card.
    run_with(
        &Scenario {
            name: "equip self destroy",
            script: "",
            cards: &[card(0, 0, 0x02, 0, 0x8), card(1, 84013237, 0x04, 0, 0x1)],
            responses: &[
                resp(5),
                ocg_harness::prompt::cards_response(&[0]),
                vec![0xfe],
                vec![0, 0x08, 0],
                vec![0xfe],
                resp(7),
                vec![0xfe],
            ],
            expect: &[0x46, 0x5d, 0x32],
            activations: None,
            draws: (0, 0),
        },
        true,
        Some(38210374),
    );
}

#[test]
fn pendulum_goes_to_the_graveyard_when_it_cannot_go_to_the_extra_deck() {
    // `field::move_card` sends a Pendulum monster that leaves the field for the Graveyard to the Extra Deck only when
    // `card::is_capable_send_to_extra` allows it (an EFFECT_CANNOT_TO_DECK effect keeps it in the Graveyard).
    run(&Scenario {
        name: "pendulum cannot to deck",
        script: "-- pendulum
function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local c = e:GetHandler()
    local d = Effect.CreateEffect(c)
    d:SetType(EFFECT_TYPE_FIELD)
    d:SetCode(EFFECT_CANNOT_TO_DECK)
    d:SetTargetRange(LOCATION_MZONE, LOCATION_MZONE)
    Duel.RegisterEffect(d, tp)
    Debug.Message('sent', Duel.SendtoGrave(c, REASON_EFFECT), c:GetLocation())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[card(0, 0, 0x04, 0, 0x1)],
        responses: &[resp(5), vec![0xfe]],
        expect: &[0x32],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn replace_effects_keep_their_targets_in_the_continuous_chain() {
    // `field::get_chain(0)` is the newest link of `continuous_chain` while the reason effect is a continuous effect (and
    // there may be no chain link at all, as in a battle destruction): `Duel.SetTargetCard` / `Duel.SelectTarget` in the
    // target function of a replace effect store the cards there, and `Duel.GetFirstTarget` in its operation reads them
    // back (Muckraker From the Underworld).
    run(&Scenario {
        name: "replace targets",
        script: "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_SINGLE+EFFECT_TYPE_CONTINUOUS)
  e2:SetCode(EFFECT_DESTROY_REPLACE)
  e2:SetRange(LOCATION_MZONE)
  e2:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return true end
    Duel.SetTargetCard(Duel.GetFieldGroup(1 - tp, LOCATION_MZONE, 0))
    Debug.Message('targets', Duel.GetFirstTarget() ~= nil, Duel.GetChainInfo(0, CHAININFO_TARGET_CARDS) ~= nil)
    return true
  end)
  e2:SetOperation(function(e, tp)
    local tc = Duel.GetFirstTarget()
    Debug.Message('first', tc ~= nil and tc:GetControler())
    Duel.Hint(HINT_CARD, 0, 1)
  end)
  c:RegisterEffect(e2)
end",
        cards: &[card(0, 0, 0x04, 0, 0x1), card(1, 1, 0x04, 0, 0x1)],
        responses: &[resp(7), vec![0xfe], resp(6), vec![0xfe], resp(1), ocg_harness::prompt::cards_response(&[0]), vec![0xfe], resp(3), vec![0xfe]],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn registering_an_effect_on_a_card_immune_to_the_reason_effect_is_dropped() {
    // `Card.RegisterEffect` without `forced`: when a reason effect is running and the card is immune to it
    // (`!card::is_affect_by_effect(reason_effect)`), the effect is not registered and goes to `reseted_effects`
    // (Gingerbread House's +600 on a Dragunity attacker under Dragunity Draft).
    run(&Scenario {
        name: "register on immune card",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, 0, LOCATION_MZONE):GetFirst()
    local im = Effect.CreateEffect(e:GetHandler())
    im:SetType(EFFECT_TYPE_SINGLE)
    im:SetCode(EFFECT_IMMUNE_EFFECT)
    im:SetValue(function(e, te) return te:GetOwnerPlayer() == 0 end)
    g:RegisterEffect(im, true)
    Duel.AdjustInstantly(g)
    local before = g:GetAttack()
    local u = Effect.CreateEffect(e:GetHandler())
    u:SetType(EFFECT_TYPE_SINGLE)
    u:SetCode(EFFECT_UPDATE_ATTACK)
    u:SetValue(600)
    Debug.Message('reg', g:RegisterEffect(u))
    Debug.Message('atk', before, g:GetAttack())
    local f = Effect.CreateEffect(e:GetHandler())
    f:SetType(EFFECT_TYPE_SINGLE)
    f:SetCode(EFFECT_UPDATE_ATTACK)
    f:SetValue(300)
    Debug.Message('forced', g:RegisterEffect(f, true) ~= nil, g:GetAttack())
  end)
  c:RegisterEffect(e1)
end",
        cards: &[card(0, 0, 0x04, 0, 0x1), card(1, 1, 0x04, 0, 0x1)],
        responses: &[resp(5), vec![0xfe]],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn summon_location_remembers_the_pendulum_zone() {
    // `summon.pzone`: a Pendulum Special Summoned out of the Pendulum Zone is `IsSummonLocation(LOCATION_PZONE)` (Abyss
    // Actor - Liberty Dramatist's forced trigger depends on it).
    run_full(
        &Scenario {
            name: "summon from pzone",
            script: "-- pendulum
function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_HAND+LOCATION_PZONE)
  e1:SetOperation(function(e, tp)
    local c = e:GetHandler()
    if c:IsLocation(LOCATION_HAND) then
      Debug.Message('move', Duel.MoveToField(c, tp, tp, LOCATION_PZONE, POS_FACEUP, true), c:IsLocation(LOCATION_PZONE))
      return
    end
    Debug.Message('sp', Duel.SpecialSummon(c, 0, tp, tp, true, true, POS_FACEUP))
    if c:IsSummonLocation(LOCATION_PZONE) then Duel.Damage(tp, 700, REASON_EFFECT) end
  end)
  c:RegisterEffect(e1)
end",
            cards: &[card(0, 0, 0x02, 0, 0x8)],
            responses: &[resp(5), resp(-1), resp(-1), vec![0, 0x08, 0], vec![0xfe], resp(5), resp(-1), resp(-1), vec![0xfd, 1], resp(1), vec![0xfe]],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        false,
        None,
        0x100_0000 | 0x800,
    );
}

#[test]
fn add_counter_fails_on_a_card_immune_to_the_reason_effect() {
    // `Card.AddCounter` is `is_affect_by_effect(core.reason_effect) ? add_counter(..) : false` (Maiden in Love's counter).
    // The card is immune to its own described ignition effect, so the counter must not be placed (no damage follows).
    run(&Scenario {
        name: "counter on immune card",
        script: "
function s.initial_effect(c)
  c:EnableCounterPermit(0x1)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_SINGLE)
  e0:SetProperty(EFFECT_FLAG_SINGLE_RANGE)
  e0:SetRange(LOCATION_MZONE)
  e0:SetCode(EFFECT_IMMUNE_EFFECT)
  e0:SetValue(function(e, te) return te:GetDescription() == 1234 end)
  c:RegisterEffect(e0)
  local e1 = Effect.CreateEffect(c)
  e1:SetDescription(1234)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local c = e:GetHandler()
    Debug.Message('add', c:AddCounter(0x1, 1))
    if c:GetCounter(0x1) > 0 then Duel.Damage(tp, 700, REASON_EFFECT) end
  end)
  c:RegisterEffect(e1)
end",
        cards: &[card(0, 0, 0x04, 0, 0x1)],
        responses: &[resp(5), vec![0xfe]],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn check_activate_effect_runs_the_functions_with_the_reason_effect() {
    // `field::check_event_c` calls `peffect->is_activate_ready(core.reason_effect, ..)`: the trap's target function sees the
    // effect that is running (an ignition effect), not its own Activate effect. Traptrix Holeutea's target needs
    // `e:IsHasType(EFFECT_TYPE_ACTIVATE)`, so `CheckActivateEffect` is nil from an ignition effect (Traptrix Rafflesia's cost).
    run_with(
        &Scenario {
            name: "check activate effect",
            script: "-- keep scripts: 74577599
function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetMatchingGroup(function(c) return c:CheckActivateEffect(false, true, true) ~= nil end, tp, LOCATION_HAND, 0, nil)
    if #g > 0 then Duel.Damage(tp, 300, REASON_EFFECT) end
  end)
  c:RegisterEffect(e1)
end",
            cards: &[card(0, 0, 0x04, 0, 0x1), card(0, 74577599, 0x02, 0, 0x8)],
            responses: &[resp(5), vec![0xfe]],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn rock_paper_scissors_repeats_on_a_tie_by_default() {
    // `Duel.RockPaperScissors()` has `repeat = true` by default: after a tie (both show 1) the prompt is asked again
    // (Transmission Gear loops forever against an always-tying player in the oracle).
    run(&Scenario {
        name: "rps default repeat",
        script: "
function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local r = Duel.RockPaperScissors()
    Duel.Damage(tp, 100 + r, REASON_EFFECT)
  end)
  c:RegisterEffect(e1)
end",
        cards: &[card(0, 0, 0x04, 0, 0x1)],
        responses: &[
            resp(5),
            resp(-1),
            resp(-1),
            resp(1),
            resp(1),
            resp(1),
            resp(2),
            vec![0xfe],
        ],
        expect: &[0x0b, 0x85, 0x5b],
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn identical_copies_keep_the_idle_list_order() {
    // Identical copies (Gemini monsters in hand and on the field, two Utopia in the Extra Deck): the Summon /
    // Special Summon lists of `MSG_SELECT_IDLECMD` list them in the same order in both cores.
    run_with(
        &Scenario {
            name: "identical copies idle order",
            script: "-- keep scripts: 57549932, 84013237",
            cards: &[
                card(0, 57549932, 0x02, 0, 0x8),
                card(0, 57549932, 0x02, 1, 0x8),
                card(0, 57549932, 0x04, 0, 0x1),
                card(0, 57549932, 0x04, 1, 0x1),
                card(0, 84013237, 0x40, 0, 0x8),
                card(0, 84013237, 0x40, 1, 0x8),
            ],
            responses: &[resp(7), vec![0xfe]],
            expect: &[0x0b],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn copied_pendulum_activation_effect_on_a_monster_is_admitted() {
    // Neo-Spacian Dark Panther copies the Pendulum Effect Monster the opponent controls: the copy carries the
    // Pendulum Scale `EFFECT_TYPE_ACTIVATE` effect (speed 0 on a monster handler, range Hand), which the gate used to
    // refuse for a monster that is not a Pendulum Monster ("an effect (type 0x1a, code 1002) uses features ...").
    run_with(
        &Scenario {
            name: "panther copies a pendulum",
            script: "-- keep scripts: 43237273, 20409757",
            cards: &[
                card(0, 43237273, 0x04, 0, 0x1),
                card(1, 20409757, 0x04, 0, 0x1),
            ],
            responses: &[
                resp(5),
                ocg_harness::prompt::cards_response(&[0]),
                vec![0xfe],
                resp(7),
                vec![0xfe],
            ],
            expect: &[0x0b, 0x46],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn negate_attack_does_nothing_inside_an_effect_damage_step() {
    // `AttackDisable` (`Duel.NegateAttack`) returns false while `core.effect_damage_step != 0` (a Damage Step started by
    // `Duel.CalculateDamage`): the Damage Step quick effect negates the attack, which fails, so the 200 damage is not dealt.
    run(&Scenario {
        name: "negate attack in an effect damage step",
        script: "
function s.initial_effect(c)
  local e0 = Effect.CreateEffect(c)
  e0:SetType(EFFECT_TYPE_IGNITION)
  e0:SetRange(LOCATION_MZONE)
  e0:SetOperation(function(e, tp)
    local tc = Duel.GetFirstMatchingCard(nil, tp, 0, LOCATION_MZONE, nil)
    Duel.CalculateDamage(e:GetHandler(), tc)
  end)
  c:RegisterEffect(e0)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_QUICK_O)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetProperty(EFFECT_FLAG_DAMAGE_STEP)
  e1:SetRange(LOCATION_MZONE)
  e1:SetCondition(function() return Duel.GetCurrentPhase() == PHASE_DAMAGE end)
  e1:SetOperation(function(e, tp) if Duel.NegateAttack() then Duel.Damage(tp, 200, REASON_EFFECT) end end)
  c:RegisterEffect(e1)
end",
        cards: &[card(0, 0, 0x04, 0, 0x1), card(1, 1, 0x04, 0, 0x1)],
        responses: &[resp(5), resp(-1), resp(-1), resp(0), vec![0xfe]],
        expect: &[0x0b, 0x10],
        activations: None,
        draws: (0, 0),
    });
}
