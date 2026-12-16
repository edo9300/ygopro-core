//! Response fuzzing (phase 9): at every request the same random bytes go to the oracle and to the
//! Rust core. Neither may hang, the Rust core may not panic, and the answers (usually `MSG_RETRY`
//! for garbage) must agree frame for frame.

use ocg_harness::corpus::Corpus;
use ocg_harness::oracle::{OracleLib, Status as OStatus};
use ocg_harness::rust_core::CorpusHost;
use ocgcore::api::{Duel, NewCard, PlayerConfig};
use ocgcore::rng::Xoshiro256StarStar;
use ocgcore::types::{Location, Player, Position};
use ocgcore::Status as RStatus;
use std::path::PathBuf;

fn setup() -> Option<(OracleLib, Corpus)> {
    let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (lib, cs, cdb) = (
        r.join("oracle/build/libocgcore.so"),
        r.join("corpus/CardScripts"),
        r.join("corpus/BabelCDB/cards.cdb"),
    );
    if !(lib.exists() && cs.exists() && cdb.exists()) {
        assert!(
            std::env::var_os("OCG_SKIP_ORACLE_TESTS").is_some(),
            "oracle or corpus missing: run oracle/build.sh and tools/fetch_corpus.sh"
        );
        return None;
    }
    let corpus = Corpus::load(
        &[&cdb],
        vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
    )
    .unwrap()
    .with_card_scripts_hidden();
    Some((OracleLib::load(&lib).unwrap(), corpus))
}

fn fuzz_one(lib: &OracleLib, corpus: &Corpus, codes: &[u32], seed: u64, responses: usize) -> usize {
    let mut rng = Xoshiro256StarStar::new([seed, 7, 8, 9]);
    let duel_seed = [seed + 10, 2, 3, 4];
    let flags = 0x100_0000;
    let (status, duel) = lib.create_duel_with(corpus, duel_seed, flags, [(8000, 5, 2); 2]);
    assert_eq!(status, 0);
    let mut oracle = duel.unwrap();
    assert!(oracle.load_script("constant.lua") && oracle.load_script("utility.lua"));
    let cfg = PlayerConfig {
        life_points: 8000,
        starting_draw: 5,
        draw_per_turn: 2,
    };
    let mut rust = Duel::builder(CorpusHost(corpus.clone()))
        .seed(duel_seed)
        .flags(flags)
        .player(Player::One, cfg)
        .player(Player::Two, cfg)
        .build()
        .unwrap();
    for team in 0..2u8 {
        for _ in 0..40 {
            let code =
                codes[rng.next_in_range(0, i32::try_from(codes.len()).unwrap() - 1) as usize];
            oracle.new_card(team, code, team, 0x01, 0, 0x8);
            rust.new_card(NewCard {
                team: Player::from_id(team).unwrap(),
                duelist: 0,
                controller: Player::from_id(team).unwrap(),
                code,
                location: Location::DECK,
                sequence: 0,
                position: Position::FACEDOWN_DEFENSE,
            })
            .unwrap();
        }
    }
    oracle.start();
    rust.start();
    let (mut answered, mut retries) = (0usize, 0usize);
    let mut last: (u8, Vec<u8>) = (0, Vec::new());
    let mut prompt: Vec<u8> = vec![0];
    for call in 0..20_000 {
        let (os, rs) = (oracle.process(), rust.process());
        let (ob, rb) = (oracle.messages(), rust.take_messages());
        assert!(ob == rb, "seed {seed} call {call}: messages differ after prompt {:#x} answered {:02x?}\n prompt {:02x?}\n oracle {:02x?}\n rust   {:02x?}", last.0, last.1, &prompt[..prompt.len().min(80)], &ob[..ob.len().min(60)], &rb[..rb.len().min(60)]);
        let _ = &prompt;
        let rname = match rs {
            RStatus::End => OStatus::End,
            RStatus::Awaiting => OStatus::Awaiting,
            RStatus::Continue => OStatus::Continue,
        };
        assert_eq!(os, rname, "seed {seed} call {call}: status");
        let frames = ocgcore::wire::frames(&ob).unwrap();
        retries += frames.iter().filter(|f| f[0] == 1).count();
        if os == OStatus::End || frames.iter().any(|f| f[0] == 5) {
            return retries;
        }
        if os == OStatus::Awaiting {
            if answered == responses {
                return retries;
            }
            answered += 1;
            let reply: Vec<u8> = match rng.next_in_range(0, 3) {
                0 => {
                    let len = [0usize, 1, 2, 3, 5, 8, 13][rng.next_in_range(0, 6) as usize];
                    (0..len).map(|_| rng.next_in_range(0, 255) as u8).collect()
                }
                1 => ((rng.next_in_range(0, 12) as u32) | ((rng.next_in_range(0, 9) as u32) << 16))
                    .to_le_bytes()
                    .to_vec(),
                2 => (rng.next_in_range(-3, 3)).to_le_bytes().to_vec(),
                _ => {
                    let mut v = (rng.next_in_range(0, 3) as u32).to_le_bytes().to_vec();
                    v.extend((0..rng.next_in_range(0, 6)).map(|_| rng.next_in_range(0, 7) as u8));
                    v
                }
            };
            if let Some(f) = frames.iter().rev().find(|f| f[0] != 1) {
                prompt = f.to_vec();
            }
            last = (prompt[0], reply.clone());
            oracle.set_response(&reply);
            rust.respond(&reply);
        }
    }
    panic!("seed {seed}: no end within 20000 calls");
}

/// `OCG_FUZZ_DUELS` (default 30) duels, each answering up to 300 requests with garbage.
#[test]
fn random_responses_do_not_break_the_core_or_diverge_from_the_oracle() {
    let Some((lib, corpus)) = setup() else { return };
    let mut codes: Vec<u32> = corpus
        .codes()
        .filter(|c| corpus.card(*c).is_some_and(|r| r.typ & 0x1 != 0))
        .collect();
    codes.sort_unstable();
    let n: u64 = std::env::var("OCG_FUZZ_DUELS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    let first: u64 = std::env::var("OCG_FUZZ_FIRST_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let mut retries = 0;
    for seed in first..first + n {
        retries += fuzz_one(&lib, &corpus, &codes, seed, 300);
    }
    assert!(retries > 0, "the fuzz never provoked a MSG_RETRY");
    eprintln!("{n} duels, {retries} MSG_RETRY frames");
}
