//! Differential scenarios for divergences found by the client-path differential `ocg-diff`
//! (random duels played on the C core and on this port). Real card scripts and the real
//! `utility.lua` are served to both cores; every `process` call must give the same status and message bytes.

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
fn spell_counter_on_a_spell_activation() {
    // Mythical Beast Cerberus puts a Spell Counter on itself when a Spell resolves (EVENT_CHAIN_SOLVED, a
    // continuous effect of a monster on the field): the oracle sends MSG_ADD_COUNTER before MSG_CHAIN_SOLVED's end.
    run_with(
        &Scenario {
            name: "jackal king counter",
            script: "-- keep scripts: 27354732, 70368879",
            cards: &[
                card(0, 27354732, 0x04, 0, 0x1),
                card(0, 70368879, 0x02, 0, 0x8),
            ],
            responses: &[resp(5), vec![0, 0x08, 0], AUTO_PASS.to_vec()],
            expect: &[0x0b, 0x65],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn delayed_continuous_effect_on_a_draw_during_a_chain() {
    // Solemn Wishes: a continuous EVENT_DRAW effect with EFFECT_FLAG_DELAY recovers 500 LP after the
    // controller draws by an effect (Upstart Goblin): the oracle sends MSG_RECOVER (0x5c).
    run_with(
        &Scenario {
            name: "solemn wishes",
            script: "-- keep scripts: 35346968, 70368879",
            cards: &[
                card(0, 35346968, 0x08, 0, 0x1),
                card(0, 70368879, 0x02, 0, 0x8),
            ],
            responses: &[resp(5), vec![0, 0x08, 1], AUTO_PASS.to_vec()],
            expect: &[0x0b, 0x5a, 0x5c],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn different_dimension_ground_banishes_instead_of_the_graveyard() {
    // Different Dimension Ground (a Normal Trap, chained to Dark Hole): an EFFECT_TO_GRAVE_REDIRECT field effect
    // (value LOCATION_REMOVED) for both players; Dark Hole then destroys the monsters and the oracle banishes them.
    run_with(
        &Scenario {
            name: "different dimension ground",
            script: "-- keep scripts: 31849106, 53129443",
            cards: &[
                card(0, 31849106, 0x08, 0, 0x8),
                card(0, 53129443, 0x02, 0, 0x8),
                card(0, 1, 0x04, 0, 0x1),
                card(1, 1, 0x04, 0, 0x1),
            ],
            responses: &[
                resp(-1),
                resp(-1),
                resp(5),
                vec![0, 0x08, 1],
                resp(-1),
                resp(0),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                AUTO_PASS.to_vec(),
            ],
            expect: &[0x0b, 0x32, 0x10],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn different_dimension_ground_banishes_a_card_sent_from_the_deck() {
    // The same redirect for a card sent from the Deck to the Graveyard by an effect (Foolish Burial).
    run_with(
        &Scenario {
            name: "different dimension ground, deck to grave",
            script: "-- keep scripts: 31849106, 81439173",
            cards: &[
                card(0, 31849106, 0x08, 0, 0x8),
                card(0, 81439173, 0x02, 0, 0x8),
            ],
            responses: &[
                resp(-1),
                resp(-1),
                resp(5),
                vec![0, 0x08, 1],
                resp(-1),
                resp(0),
                resp(-1),
                resp(-1),
                ocg_harness::prompt::cards_response(&[0]),
                AUTO_PASS.to_vec(),
            ],
            expect: &[0x0b, 0x32, 0x10],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn not_flip_summonable_after_attacking_and_turning_face_down() {
    // Ghostrick Skeleton attacks directly, then (Main Phase 2) turns itself face-down; `announce_count > 0`
    // keeps it out of the flip-summonable (repositionable) list of the idle prompt in the oracle.
    run_with(
        &Scenario {
            name: "attacked then turned face-down",
            script: "-- keep scripts: 51196805",
            cards: &[card(1, 51196805, 0x04, 0, 0x1)],
            responses: &[
                resp(7),
                vec![0xfe],
                resp(6),
                vec![0xfe],
                resp(1),
                vec![0xfe],
                resp(2),
                vec![0xfe],
                resp(5),
                vec![0xfe],
                AUTO_PASS.to_vec(),
            ],
            expect: &[0x0b, 0x35],
            activations: None,
            draws: (0, 1),
        },
        true,
        None,
    );
}

#[test]
fn different_dimension_ground_banishes_a_card_discarded_from_the_deck() {
    // Duel.DiscardDeck (That Grass Looks Greener) puts the card straight into the Graveyard unless a
    // redirect effect (Different Dimension Ground) sends it elsewhere: the oracle banishes it (Shield Worm's mill).
    run_with(
        &Scenario {
            name: "different dimension ground, discard deck",
            script: "-- keep scripts: 31849106, 11110587",
            cards: &[
                card(0, 31849106, 0x08, 0, 0x8),
                card(0, 11110587, 0x02, 0, 0x8),
                card(0, 1, 0x01, 0, 0x8),
            ],
            responses: &[
                resp(-1),
                resp(-1),
                resp(5),
                vec![0, 0x08, 1],
                resp(-1),
                resp(0),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                AUTO_PASS.to_vec(),
            ],
            expect: &[0x0b, 0x32, 0x10],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn counter_trap_offered_in_the_damage_step() {
    // Blue-Eyes White Dragon (the opponent's) destroys Wandering Titan of Tartarus in battle; the Titan's Graveyard
    // trigger (a discard as cost) is chained during the Damage Step and the Set Solemn Strike (a Counter Trap, so exempt
    // from the Damage Step restriction) is offered in response in the oracle.
    run_with(
        &Scenario {
            name: "counter trap in the damage step",
            script: "-- keep scripts: 43363035, 40605147",
            cards: &[
                card(0, 43363035, 0x04, 0, 0x1),
                card(0, 1, 0x02, 0, 0x8),
                card(1, 89631139, 0x04, 0, 0x1),
                card(1, 40605147, 0x08, 0, 0x8),
            ],
            responses: &[
                resp(7),
                vec![0xfe],
                resp(6),
                vec![0xfe],
                resp(1),
                vec![0xfe],
                ocg_harness::prompt::cards_response(&[0]),
                vec![0xfe],
                resp(1),
                ocg_harness::prompt::cards_response(&[0]),
                vec![0xfe],
            ],
            expect: &[0x0b, 0x32, 0x10],
            activations: None,
            draws: (0, 1),
        },
        true,
        None,
    );
}
