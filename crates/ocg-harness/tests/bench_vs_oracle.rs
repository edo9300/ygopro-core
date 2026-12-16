//! Throughput comparison (phase 9): the same scripted opening is built and advanced to the first
//! prompt `OCG_BENCH_DUELS` times in the oracle and in the Rust core, timed separately.
//! `cargo test --release -p ocg-harness --test bench_vs_oracle -- --ignored --nocapture`.

use ocg_harness::corpus::Corpus;
use ocg_harness::oracle::OracleLib;
use ocg_harness::rust_core::CorpusHost;
use ocgcore::api::{Duel, NewCard, PlayerConfig};
use ocgcore::types::{Location, Player, Position};
use std::path::PathBuf;
use std::time::Instant;

#[test]
#[ignore = "timing run"]
fn rust_core_throughput_against_the_oracle() {
    let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (lib, cs, cdb) = (
        r.join("oracle/build/libocgcore.so"),
        r.join("corpus/CardScripts"),
        r.join("corpus/BabelCDB/cards.cdb"),
    );
    if !(lib.exists() && cs.exists() && cdb.exists()) {
        return;
    }
    let corpus = Corpus::load(
        &[&cdb],
        vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
    )
    .unwrap()
    .with_card_scripts_hidden();
    let lib = OracleLib::load(&lib).unwrap();
    let mut codes: Vec<u32> = corpus
        .codes()
        .filter(|c| corpus.card(*c).is_some_and(|r| r.typ == 0x11))
        .collect();
    codes.sort_unstable();
    let n: u64 = std::env::var("OCG_BENCH_DUELS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2000);
    let deck = |i: usize| codes[(i * 7919) % codes.len()];
    let t = Instant::now();
    for seed in 0..n {
        let (_, duel) =
            lib.create_duel_with(&corpus, [seed, 2, 3, 4], 0x100_0000, [(8000, 5, 1); 2]);
        let mut d = duel.unwrap();
        assert!(d.load_script("constant.lua") && d.load_script("utility.lua"));
        for team in 0..2u8 {
            for i in 0..40 {
                d.new_card(
                    team,
                    deck(i + usize::from(team) * 40 + seed as usize),
                    team,
                    0x01,
                    0,
                    0x8,
                );
            }
        }
        d.start();
        let _ = d.process();
    }
    let oracle = t.elapsed();
    let cfg = PlayerConfig {
        life_points: 8000,
        starting_draw: 5,
        draw_per_turn: 1,
    };
    let t = Instant::now();
    for seed in 0..n {
        let mut d = Duel::builder(CorpusHost(corpus.clone()))
            .seed([seed, 2, 3, 4])
            .flags(0x100_0000)
            .player(Player::One, cfg)
            .player(Player::Two, cfg)
            .build()
            .unwrap();
        for team in 0..2u8 {
            for i in 0..40 {
                d.new_card(NewCard {
                    team: Player::from_id(team).unwrap(),
                    duelist: 0,
                    controller: Player::from_id(team).unwrap(),
                    code: deck(i + usize::from(team) * 40 + seed as usize),
                    location: Location::DECK,
                    sequence: 0,
                    position: Position::FACEDOWN_DEFENSE,
                })
                .unwrap();
            }
        }
        d.start();
        let _ = d.process();
    }
    let rust = t.elapsed();
    eprintln!("{n} openings: oracle {oracle:?} ({:.0}/s), rust {rust:?} ({:.0}/s), ratio rust/oracle {:.2}", n as f64 / oracle.as_secs_f64(), n as f64 / rust.as_secs_f64(), rust.as_secs_f64() / oracle.as_secs_f64());
}
