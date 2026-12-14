//! Differential scenarios of the "wave2" work (docs/rust-ocgcore-census.md section 5): real divergences found by the
//! random differential games, each reduced to a scenario that must give the same messages in both cores.

mod common;
use common::*;

const fn card(team: u8, code: u32, location: u32, sequence: u32, position: u32) -> Card {
    Card { team, code, location, sequence, position }
}

#[test]
fn battle_start_window_offers_a_free_chain_quick_effect_of_the_turn_player() {
    // E Stranger Big Bang (Level 8+, Quick Effect FREE_CHAIN usable in the turn player's Battle Phase): entering the
    // Battle Phase opens the PhaseEvent window (`MSG_HINT` HINT_EVENT 28, then SELECT_CHAIN) in the C core.
    run_with(
        &Scenario {
            name: "battle start window",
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
