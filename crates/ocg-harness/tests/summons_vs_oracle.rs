//! Differential scenarios for the summon procedures: Ritual, Xyz, Fusion and Pendulum. Real card
//! scripts (and the real `utility.lua` with its `proc_*.lua` libraries) are served to both cores,
//! scripted responses drive the prompts, and every `process` call must give the same status and
//! message bytes. Each scenario names the message ids the oracle must produce.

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
fn ritual_summon_with_a_field_monster() {
    run_with(
        &Scenario {
            name: "ritual summon",
            script: "-- keep scripts: 41426869, 64631466",
            cards: &[
                card(0, 41426869, 0x02, 0, 0x8),
                card(0, 64631466, 0x02, 1, 0x8),
                card(0, 1, 0x04, 0, 0x1),
            ],
            responses: &[
                resp(5),
                vec![0, 0x08, 0],
                resp(-1),
                resp(-1),
                vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0],
                vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0],
                vec![0, 0x04, 0],
                resp(1),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b, 0x0f, 0x17, 0x32, 0x3e, 0x3f],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn ritual_summon_with_extra_material_from_the_deck() {
    // Advanced Ritual Art: the Normal Monster material comes from the Deck (`extrafil` / `extraop`).
    run_with(
        &Scenario {
            name: "ritual deck material",
            script: "-- keep scripts: 46052429",
            cards: &[
                card(0, 46052429, 0x02, 0, 0x8),
                card(0, 8805651, 0x02, 1, 0x8),
                card(0, 549481, 0x01, 0, 0x8),
            ],
            responses: &[
                resp(5),
                vec![0, 0x08, 0],
                resp(-1),
                resp(-1),
                vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0],
                vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0],
                vec![0, 0x04, 0],
                resp(1),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b, 0x0f, 0x17, 0x20, 0x32, 0x3e, 0x3f],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn fusion_summon_with_materials_on_the_field() {
    run_with(
        &Scenario {
            name: "fusion field materials",
            script: "-- keep scripts: 24094653, 1641882",
            cards: &[
                card(0, 24094653, 0x02, 0, 0x8),
                card(0, 38142739, 0x04, 0, 0x1),
                card(0, 83464209, 0x04, 1, 0x1),
                card(0, 1641882, 0x40, 0, 0x8),
            ],
            responses: &[
                resp(5),
                vec![0, 0x08, 0],
                resp(-1),
                resp(-1),
                vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0],
                vec![1, 0, 0, 0, 0, 0, 0, 0],
                vec![1, 0, 0, 0, 0, 0, 0, 0],
                vec![0, 0x04, 2],
                resp(1),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b, 0x0f, 0x1a, 0x32, 0x3e, 0x3f],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn xyz_summon_then_detach_a_material_as_cost() {
    run_with(
        &Scenario {
            name: "xyz detach",
            script: "-- keep scripts: 11398059",
            cards: &[
                card(0, 11398059, 0x40, 0, 0x8),
                card(0, 1, 0x04, 0, 0x1),
                card(0, 1, 0x04, 1, 0x1),
                card(0, 561300, 0x01, 0, 0x8),
            ],
            responses: &[
                resp(1),
                vec![1, 0, 0, 0, 0, 0, 0, 0],
                vec![1, 0, 0, 0, 0, 0, 0, 0],
                vec![0, 0x04, 2],
                resp(1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(5),
                vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0],
                resp(-1),
                resp(-1),
                vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0],
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b, 0x0f, 0x1a, 0x32, 0x3e, 0x3f, 0x46, 0x47, 0x48],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
    );
}

#[test]
fn pendulum_summon_from_the_hand_and_the_extra_deck() {
    run_full(
        &Scenario {
            name: "pendulum summon",
            script: "-- keep scripts: 48940337, 75195825, 17390179, 83980492",
            cards: &[
                card(0, 48940337, 0x02, 0, 0x8),
                card(0, 75195825, 0x02, 1, 0x8),
                card(0, 17390179, 0x02, 2, 0x8),
                card(0, 83980492, 0x02, 3, 0x8),
                card(0, 83980492, 0x02, 4, 0x8),
            ],
            responses: &[
                resp(5),
                vec![0, 0x08, 0],
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(5),
                vec![0, 0x08, 4],
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(5),
                vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0],
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(5),
                vec![0, 0x08, 0],
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(1),
                vec![1, 0, 0, 0, 0, 0, 0, 0],
                vec![1, 0, 0, 0, 1, 0, 0, 0],
                resp(-1),
                vec![0, 0x04, 0],
                resp(1),
                vec![0, 0x04, 1],
                resp(1),
                resp(-1),
                resp(-1),
                resp(-1),
                resp(-1),
            ],
            expect: &[0x0b, 0x0f, 0x1a, 0x32, 0x3e, 0x3f, 0x46, 0x50, 0x53],
            activations: None,
            draws: (0, 0),
        },
        true,
        None,
        0x100_0000 | 0x800,
    );
}
