//! Differential scenarios for divergences found by the client-path differential `ocg-diff`
//! (random duels played on the C core and on this port). Real card scripts and the real
//! `utility.lua` are served to both cores; every `process` call must give the same status and message bytes.

mod common;
use common::*;

const fn card(team: u8, code: u32, location: u32, sequence: u32, position: u32) -> Card {
    Card { team, code, location, sequence, position }
}

#[test]
fn spell_counter_on_a_spell_activation() {
    // Mythical Beast Cerberus puts a Spell Counter on itself when a Spell resolves (EVENT_CHAIN_SOLVED, a
    // continuous effect of a monster on the field): the oracle sends MSG_ADD_COUNTER before MSG_CHAIN_SOLVED's end.
    run_with(&Scenario {
        name: "jackal king counter",
        script: "-- keep scripts: 27354732, 70368879",
        cards: &[card(0, 27354732, 0x04, 0, 0x1), card(0, 70368879, 0x02, 0, 0x8)],
        responses: &[resp(5), vec![0, 0x08, 0], AUTO_PASS.to_vec()],
        expect: &[0x0b, 0x65],
        activations: None, draws: (0, 0),
    }, true, None);
}

#[test]
fn delayed_continuous_effect_on_a_draw_during_a_chain() {
    // Solemn Wishes: a continuous EVENT_DRAW effect with EFFECT_FLAG_DELAY recovers 500 LP after the
    // controller draws by an effect (Upstart Goblin): the oracle sends MSG_RECOVER (0x5c).
    run_with(&Scenario {
        name: "solemn wishes",
        script: "-- keep scripts: 35346968, 70368879",
        cards: &[card(0, 35346968, 0x08, 0, 0x1), card(0, 70368879, 0x02, 0, 0x8)],
        responses: &[resp(5), vec![0, 0x08, 1], AUTO_PASS.to_vec()],
        expect: &[0x0b, 0x5a, 0x5c],
        activations: None, draws: (0, 0),
    }, true, None);
}
