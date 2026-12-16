//! Plays one vanilla duel on the C++ oracle and prints a hash of its transcript.
//! Usage: `oracle_run <duel_seed> <deck_seed> <responder_seed>`.
//! Run in separate processes to check the oracle is deterministic across address layouts.

use ocg_harness::corpus::Corpus;
use ocg_harness::driver::{play, vanilla_oracle_duel, Responder};
use ocg_harness::oracle::OracleLib;
use std::path::PathBuf;

fn main() {
    let args: Vec<u64> = std::env::args()
        .skip(1)
        .map(|a| a.parse().expect("numeric seed"))
        .collect();
    let [duel_seed, deck_seed, responder_seed] = args[..] else {
        eprintln!("usage: oracle_run <duel_seed> <deck_seed> <responder_seed>");
        std::process::exit(2);
    };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cs = root.join("corpus/CardScripts");
    let corpus = Corpus::load(
        &[&root.join("corpus/BabelCDB/cards.cdb")],
        vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
    )
    .expect("card database");
    let lib = OracleLib::load(&root.join("oracle/build/libocgcore.so")).expect("oracle library");
    let mut duel = vanilla_oracle_duel(&lib, &corpus, [duel_seed, 2, 3, 4], deck_seed);
    let t = play(&mut duel, &mut Responder::new(responder_seed), 20_000);
    println!(
        "{:016x} responses={} win={:?} bytes={}",
        t.hash(),
        t.responses,
        t.win,
        t.bytes.len()
    );
}
