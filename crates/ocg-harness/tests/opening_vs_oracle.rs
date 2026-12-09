//! Differential test of the Rust processor: a random effect-free deck for each player is dealt,
//! and every `process` call up to the first prompt must give the same status and bytes as the oracle.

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
    let (lib, cs, cdb) = (r.join("oracle/build/libocgcore.so"), r.join("corpus/CardScripts"), r.join("corpus/BabelCDB/cards.cdb"));
    if !(lib.exists() && cs.exists() && cdb.exists()) {
        assert!(std::env::var_os("OCG_SKIP_ORACLE_TESTS").is_some(), "oracle or corpus missing: run oracle/build.sh and tools/fetch_corpus.sh");
        return None;
    }
    let corpus = Corpus::load(&[&cdb], vec![cs.clone(), cs.join("official"), cs.join("unofficial")]).unwrap();
    Some((OracleLib::load(&lib).unwrap(), corpus))
}

const NO_HAND_LIMIT: u64 = 0x100_0000;

fn script_free(corpus: &Corpus) -> Vec<u32> {
    let mut codes: Vec<u32> = corpus
        .codes()
        .filter(|c| {
            let data = ocgcore::api::CardData::from(corpus.card(*c).unwrap());
            corpus.script(&format!("c{}.lua", ocgcore::card::script_code(&data))).is_none()
        })
        .collect();
    codes.sort_unstable();
    codes
}

fn name(s: OStatus) -> &'static str {
    match s {
        OStatus::End => "end",
        OStatus::Awaiting => "awaiting",
        OStatus::Continue => "continue",
    }
}

fn check(lib: &OracleLib, corpus: &Corpus, codes: &[u32], seed: u64, flags: u64, start: u32, per_turn: u32, max_turns: u32) {
    let mut turns = 0u32;
    let mut rng = Xoshiro256StarStar::new([seed, 2, 3, 4]);
    let duel_seed = [seed + 10, 2, 3, 4];
    let (status, duel) = lib.create_duel_with(corpus, duel_seed, flags, [(8000, start, per_turn); 2]);
    assert_eq!(status, 0);
    let mut oracle = duel.unwrap();
    assert!(oracle.load_script("constant.lua") && oracle.load_script("utility.lua"));
    let cfg = PlayerConfig { life_points: 8000, starting_draw: start, draw_per_turn: per_turn };
    let mut rust = Duel::builder(CorpusHost(corpus)).seed(duel_seed).flags(flags).player(Player::One, cfg).player(Player::Two, cfg).build().unwrap();
    for team in 0..2u8 {
        for _ in 0..40u32 {
            let code = codes[rng.next_in_range(0, i32::try_from(codes.len()).unwrap() - 1) as usize];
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
    for call in 0..2000 {
        let (os, rs) = (oracle.process(), rust.process());
        let (ob, rb) = (oracle.messages(), rust.take_messages());
        turns += u32::try_from(ocgcore::wire::frames(&ob).unwrap().iter().filter(|f| f[0] == 0x28).count()).unwrap();
        let label = format!("seed {seed} flags {flags:#x} call {call}");
        let rname = match rs {
            RStatus::End => "end",
            RStatus::Awaiting => "awaiting",
            RStatus::Continue => "continue",
        };
        if ob != rb {
            let at = ob.iter().zip(&rb).position(|(a, b)| a != b).unwrap_or(ob.len().min(rb.len()));
            panic!("{label}: messages differ at byte {at} (oracle len {}, rust len {})\n oracle {:02x?}\n rust   {:02x?}", ob.len(), rb.len(), &ob[..ob.len().min(80)], &rb[..rb.len().min(80)]);
        }
        assert_eq!(name(os), rname, "{label}: status");
        if os == OStatus::Awaiting {
            let last = ocgcore::wire::frames(&ob).unwrap().last().map(|f| f[0]);
            if last == Some(0x0b) {
                // SELECT_IDLECMD: the opening is done; the resulting state must agree as well
                assert!(oracle.query_field() == rust.query_field(), "{label}: field query");
                for team in 0..2u8 {
                    for loc in [0x01u32, 0x02] {
                        assert_eq!(oracle.query_count(team, loc), rust.query_count(team, loc), "{label}: count");
                        assert!(oracle.query_location(team, loc, 0x03ff_ffff) == rust.query_location(team, loc, 0x03ff_ffff), "{label}: team {team} loc {loc:#x} query");
                    }
                }
                if turns >= max_turns {
                    return;
                }
                // end the turn
                oracle.set_response(&7i32.to_le_bytes());
                rust.respond(&7i32.to_le_bytes());
                continue;
            }
            assert_eq!(last, Some(0x10), "{label}: unexpected prompt");
            oracle.set_response(&(-1i32).to_le_bytes());
            rust.respond(&(-1i32).to_le_bytes());
        }
    }
    panic!("seed {seed}: no prompt within 2000 calls");
}

#[test]
fn the_opening_up_to_the_first_prompt_matches_the_oracle() {
    let Some((lib, corpus)) = setup() else { return };
    let codes = script_free(&corpus);
    // flags: none, first-turn draw, extra monster zones, no standby phase, draw until 5, unlimited summons
    for (n, flags) in [0u64, 0x200, 0x2000, 0x10_0000, 0x80_0000 | 0x200, 0x200_0000, 0x2000 | 0x200 | 0x200_0000].into_iter().enumerate() {
        for seed in 0..15u64 {
            check(&lib, &corpus, &codes, seed * 7 + n as u64, flags, 5, 1, 1);
        }
    }
    check(&lib, &corpus, &codes, 99, 0x200, 6, 2, 1);
    check(&lib, &corpus, &codes, 98, 0, 0, 1, 1);
}

/// Ends the turn at every idle prompt for several turns. Hands stay at or below 6 cards, or the
/// no-hand-limit rule is on, because the discard prompt is not ported yet.
#[test]
fn turns_ending_at_the_idle_prompt_match_the_oracle() {
    let Some((lib, corpus)) = setup() else { return };
    let codes = script_free(&corpus);
    for seed in 0..10u64 {
        check(&lib, &corpus, &codes, seed + 300, 0, 5, 1, 3);
        check(&lib, &corpus, &codes, seed + 400, 0x200, 5, 1, 2);
        check(&lib, &corpus, &codes, seed + 500, NO_HAND_LIMIT, 5, 1, 12);
        check(&lib, &corpus, &codes, seed + 600, NO_HAND_LIMIT | 0x100000 | 0x4000000, 5, 2, 12);
    }
}
