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
    // Card scripts are hidden from both cores: every card is inert, so any card can be used.
    let corpus = Corpus::load(&[&cdb], vec![cs.clone(), cs.join("official"), cs.join("unofficial")]).unwrap().with_card_scripts_hidden();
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

/// Codes of the Spell/Trap cards the idle prompt offers to set, in prompt order.
fn sset_codes(prompt: &[u8]) -> Vec<u32> {
    let u32_at = |at: usize| u32::from_le_bytes(prompt[at..at + 4].try_into().unwrap());
    let mut at = 2;
    for entry in [10, 10, 7, 10] {
        at += 4 + u32_at(at) as usize * entry;
    }
    (0..u32_at(at) as usize).map(|i| u32_at(at + 4 + i * 10)).collect()
}

static SETS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn name(s: OStatus) -> &'static str {
    match s {
        OStatus::End => "end",
        OStatus::Awaiting => "awaiting",
        OStatus::Continue => "continue",
    }
}

fn check(lib: &OracleLib, corpus: &Corpus, codes: &[u32], seed: u64, flags: u64, start: u32, per_turn: u32, max_turns: u32, sets_enabled: bool) {
    let mut turns = 0u32;
    let mut idle_prompts = 0u32;
    let spells: Vec<u32> = codes.iter().copied().filter(|c| corpus.card(*c).is_some_and(|r| r.typ & 0x6 != 0 && r.typ & 0x1 == 0)).collect();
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
            // set tests bias the deck toward Spells/Traps, which are rare among script-free cards
            let pool = if sets_enabled && rng.next_in_range(0, 1) == 0 { &spells } else { codes };
            let code = pool[rng.next_in_range(0, i32::try_from(pool.len()).unwrap() - 1) as usize];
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
                // shuffle when the hand allows it (the idle prompt says so in its last byte), else end the turn
                let shuffle_offered = *ocgcore::wire::frames(&ob).unwrap().last().unwrap().last().unwrap() == 1;
                idle_prompts += 1;
                // Field Spells are skipped: replacing one needs the send-to-grave machinery
                let ssets: Vec<usize> = sset_codes(ocgcore::wire::frames(&ob).unwrap().last().unwrap())
                    .iter()
                    .enumerate()
                    .filter(|(_, code)| corpus.card(**code).is_some_and(|r| r.typ & 0x8_0000 == 0))
                    .map(|(i, _)| i)
                    .collect();
                let answer: i32 = if !ssets.is_empty() && sets_enabled && idle_prompts % 4 != 0 {
                    SETS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    (ssets[idle_prompts as usize % ssets.len()] << 16) as i32 | 4
                } else if shuffle_offered && idle_prompts % 3 == 0 {
                    8
                } else {
                    7
                };
                oracle.set_response(&answer.to_le_bytes());
                rust.respond(&answer.to_le_bytes());
                continue;
            }
            if last == Some(0x12) {
                // SELECT_PLACE: take the first free spell/trap zone of the asking player
                let f = *ocgcore::wire::frames(&ob).unwrap().last().unwrap();
                let (who, flag) = (f[1], u32::from_le_bytes(f[3..7].try_into().unwrap()));
                let seq = (0..5u8).find(|s| flag & (0x100 << s) == 0).expect("a free zone");
                oracle.set_response(&[who, 8, seq]);
                rust.respond(&[who, 8, seq]);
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
            check(&lib, &corpus, &codes, seed * 7 + n as u64, flags, 5, 1, 1, false);
        }
    }
    check(&lib, &corpus, &codes, 99, 0x200, 6, 2, 1, false);
    check(&lib, &corpus, &codes, 98, 0, 0, 1, 1, false);
}

/// Ends the turn at every idle prompt for several turns. Hands stay at or below 6 cards, or the
/// no-hand-limit rule is on, because the discard prompt is not ported yet.
#[test]
fn turns_ending_at_the_idle_prompt_match_the_oracle() {
    let Some((lib, corpus)) = setup() else { return };
    let codes = script_free(&corpus);
    for seed in 0..10u64 {
        check(&lib, &corpus, &codes, seed + 300, 0, 5, 1, 3, false);
        check(&lib, &corpus, &codes, seed + 400, 0x200, 5, 1, 2, false);
        check(&lib, &corpus, &codes, seed + 500, NO_HAND_LIMIT, 5, 1, 12, false);
        check(&lib, &corpus, &codes, seed + 600, NO_HAND_LIMIT | 0x100000 | 0x4000000, 5, 2, 12, false);
    }
}

/// Sets Spell/Traps from the idle prompt, picking zones, and keeps playing.
#[test]
fn setting_spells_and_traps_matches_the_oracle() {
    let Some((lib, corpus)) = setup() else { return };
    let codes = script_free(&corpus);
    for seed in 0..15u64 {
        check(&lib, &corpus, &codes, seed + 700, 0, 5, 1, 3, true);
        check(&lib, &corpus, &codes, seed + 800, NO_HAND_LIMIT | 0x200, 5, 2, 10, true);
    }
    let sets = SETS.load(std::sync::atomic::Ordering::Relaxed);
    eprintln!("spell/trap sets compared: {sets}");
    assert!(sets > 50, "the test must actually set cards");
}
