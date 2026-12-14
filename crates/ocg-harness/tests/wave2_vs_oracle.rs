//! Differential scenarios of the "wave2" work (docs/rust-ocgcore-census.md section 5): real divergences found by the
//! random differential games, each reduced to a scenario that must give the same messages in both cores.

mod common;
use common::*;

const fn card(team: u8, code: u32, location: u32, sequence: u32, position: u32) -> Card {
    Card { team, code, location, sequence, position }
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
            cards: &[card(1, 0, 0x04, 0, 0x1), card(0, 1, 0x04, 0, 0x1), card(0, 1, 0x04, 1, 0x1), card(1, 1, 0x04, 1, 0x1)],
            responses: &[resp(7), vec![0xfe], resp(5), vec![0xfe], resp(6), resp(-1), resp(0), vec![0xfe], ocg_harness::prompt::cards_response(&[0]), vec![0xfe], resp(3), vec![0xfe], resp(7), vec![0xfe], resp(5), vec![0xfe], resp(6), resp(-1)],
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
            responses: &[resp(5), ocg_harness::prompt::cards_response(&[0]), vec![0xfe], vec![0, 0x08, 0], vec![0xfe], resp(7), vec![0xfe]],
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
