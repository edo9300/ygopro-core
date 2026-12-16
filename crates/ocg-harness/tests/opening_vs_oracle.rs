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
    // Card scripts are hidden from both cores: every card is inert, so any card can be used.
    let corpus = Corpus::load(
        &[&cdb],
        vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
    )
    .unwrap()
    .with_card_scripts_hidden();
    Some((OracleLib::load(&lib).unwrap(), corpus))
}

const NO_HAND_LIMIT: u64 = 0x100_0000;

fn script_free(corpus: &Corpus) -> Vec<u32> {
    let mut codes: Vec<u32> = corpus
        .codes()
        .filter(|c| {
            let data = ocgcore::api::CardData::from(corpus.card(*c).unwrap());
            corpus
                .script(&format!("c{}.lua", ocgcore::card::script_code(&data)))
                .is_none()
        })
        .collect();
    codes.sort_unstable();
    codes
}

/// Codes offered by each list of an idle prompt: summon, special summon, reposition, monster set,
/// spell/trap set (in prompt order).
fn idle_lists(prompt: &[u8]) -> [Vec<u32>; 5] {
    let u32_at = |at: usize| u32::from_le_bytes(prompt[at..at + 4].try_into().unwrap());
    let mut at = 2;
    let mut lists: [Vec<u32>; 5] = Default::default();
    for (i, entry) in [10usize, 10, 7, 10, 10].into_iter().enumerate() {
        let n = u32_at(at) as usize;
        lists[i] = (0..n).map(|k| u32_at(at + 4 + k * entry)).collect();
        at += 4 + n * entry;
    }
    lists
}

static KINDS: [std::sync::atomic::AtomicU32; 8] =
    [const { std::sync::atomic::AtomicU32::new(0) }; 8];
static DISCARDS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static REPLACED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static TRIBUTES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static BATTLES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static ATTACKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static BATTLE_MSGS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static DAMAGES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static WINS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static SETS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn name(s: OStatus) -> &'static str {
    match s {
        OStatus::End => "end",
        OStatus::Awaiting => "awaiting",
        OStatus::Continue => "continue",
    }
}

fn check(
    lib: &OracleLib,
    corpus: &Corpus,
    codes: &[u32],
    seed: u64,
    flags: u64,
    start: u32,
    per_turn: u32,
    max_turns: u32,
    sets_enabled: bool,
) {
    check_deck(
        lib,
        corpus,
        codes,
        seed,
        flags,
        start,
        per_turn,
        max_turns,
        sets_enabled,
        40,
    );
}

#[allow(clippy::too_many_arguments)]
fn check_deck(
    lib: &OracleLib,
    corpus: &Corpus,
    codes: &[u32],
    seed: u64,
    flags: u64,
    start: u32,
    per_turn: u32,
    max_turns: u32,
    sets_enabled: bool,
    deck: u32,
) {
    let mut turns = 0u32;
    let mut idle_prompts = 0u32;
    let spells: Vec<u32> = codes
        .iter()
        .copied()
        .filter(|c| {
            corpus
                .card(*c)
                .is_some_and(|r| r.typ & 0x6 != 0 && r.typ & 0x1 == 0)
        })
        .collect();
    let mut rng = Xoshiro256StarStar::new([seed, 2, 3, 4]);
    let duel_seed = [seed + 10, 2, 3, 4];
    let (status, duel) =
        lib.create_duel_with(corpus, duel_seed, flags, [(8000, start, per_turn); 2]);
    assert_eq!(status, 0);
    let mut oracle = duel.unwrap();
    assert!(oracle.load_script("constant.lua") && oracle.load_script("utility.lua"));
    let cfg = PlayerConfig {
        life_points: 8000,
        starting_draw: start,
        draw_per_turn: per_turn,
    };
    let mut rust = Duel::builder(CorpusHost(corpus.clone()))
        .seed(duel_seed)
        .flags(flags)
        .player(Player::One, cfg)
        .player(Player::Two, cfg)
        .build()
        .unwrap();
    for team in 0..2u8 {
        for _ in 0..deck {
            // set tests bias the deck toward Spells/Traps, which are rare among script-free cards
            let pool = if sets_enabled && rng.next_in_range(0, 1) == 0 {
                &spells
            } else {
                codes
            };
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
        // a MSG_MOVE from a spell/trap zone straight to the Graveyard
        REPLACED.fetch_add(
            u32::try_from(
                ocgcore::wire::frames(&ob)
                    .unwrap()
                    .iter()
                    .filter(|f| f[0] == 0x32 && f[6] == 0x08 && f[16] == 0x10)
                    .count(),
            )
            .unwrap(),
            std::sync::atomic::Ordering::Relaxed,
        );
        turns += u32::try_from(
            ocgcore::wire::frames(&ob)
                .unwrap()
                .iter()
                .filter(|f| f[0] == 0x28)
                .count(),
        )
        .unwrap();
        let label = format!("seed {seed} flags {flags:#x} call {call}");
        let rname = match rs {
            RStatus::End => "end",
            RStatus::Awaiting => "awaiting",
            RStatus::Continue => "continue",
        };
        if ob != rb {
            let at = ob
                .iter()
                .zip(&rb)
                .position(|(a, b)| a != b)
                .unwrap_or(ob.len().min(rb.len()));
            panic!("{label}: messages differ at byte {at} (oracle len {}, rust len {})\n oracle {:02x?}\n rust   {:02x?}", ob.len(), rb.len(), &ob[..ob.len().min(80)], &rb[..rb.len().min(80)]);
        }
        assert_eq!(name(os), rname, "{label}: status");
        for f in ocgcore::wire::frames(&ob).unwrap() {
            match f[0] {
                111 => {
                    BATTLE_MSGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    // a face-down target is flipped by the attack
                }
                91 => {
                    DAMAGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                _ => {}
            }
        }
        if ocgcore::wire::frames(&ob)
            .unwrap()
            .iter()
            .any(|f| f[0] == 5)
        {
            WINS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return; // MSG_WIN: the oracle keeps adjusting after it, which is not ported
        }
        if os == OStatus::Awaiting {
            let last = ocgcore::wire::frames(&ob).unwrap().last().map(|f| f[0]);
            if last == Some(0x0b) {
                // SELECT_IDLECMD: the opening is done; the resulting state must agree as well
                assert!(
                    oracle.query_field() == rust.query_field(),
                    "{label}: field query"
                );
                for team in 0..2u8 {
                    for loc in [0x01u32, 0x02] {
                        assert_eq!(
                            oracle.query_count(team, loc),
                            rust.query_count(team, loc),
                            "{label}: count"
                        );
                        assert!(
                            oracle.query_location(team, loc, 0x03ff_ffff)
                                == rust.query_location(team, loc, 0x03ff_ffff),
                            "{label}: team {team} loc {loc:#x} query"
                        );
                    }
                }
                if turns >= max_turns {
                    return;
                }
                // shuffle when the hand allows it (the idle prompt says so in its last byte), else end the turn
                let shuffle_offered = *ocgcore::wire::frames(&ob)
                    .unwrap()
                    .last()
                    .unwrap()
                    .last()
                    .unwrap()
                    == 1;
                idle_prompts += 1;
                // Not offered to the Rust core yet: monsters that need tributes, and repositioning.
                let lists = idle_lists(ocgcore::wire::frames(&ob).unwrap().last().unwrap());
                let asking = ocgcore::wire::frames(&ob).unwrap().last().unwrap()[1];
                // a full field cannot pick tributes yet (SelectUnselectCard is not ported)
                let roomy = oracle.query_count(asking, 0x04) < 5;
                let usable = |list: &[u32], monster: bool| -> Vec<usize> {
                    list.iter()
                        .enumerate()
                        .filter(|(_, code)| {
                            corpus
                                .card(**code)
                                .is_some_and(|r| !monster || r.level <= 4 || roomy)
                        })
                        .map(|(i, _)| i)
                        .collect()
                };
                let (summons, msets, ssets) = (
                    usable(&lists[0], true),
                    usable(&lists[3], true),
                    usable(&lists[4], false),
                );
                let pick = |v: &[usize]| (v[idle_prompts as usize % v.len()] << 16) as i32;
                let last_frame = *ocgcore::wire::frames(&ob).unwrap().last().unwrap();
                let bp_offered = last_frame[last_frame.len() - 3] == 1;
                let answer: i32 = if sets_enabled && bp_offered && idle_prompts % 3 == 0 {
                    6
                } else if sets_enabled && idle_prompts % 4 == 1 && !lists[2].is_empty() {
                    ((idle_prompts as usize % lists[2].len()) << 16) as i32 | 2
                } else if sets_enabled
                    && idle_prompts % 5 != 0
                    && !(summons.is_empty() && msets.is_empty() && ssets.is_empty())
                {
                    SETS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    match idle_prompts % 3 {
                        0 if !summons.is_empty() => pick(&summons),
                        1 if !msets.is_empty() => pick(&msets) | 3,
                        _ if !ssets.is_empty() => pick(&ssets) | 4,
                        _ if !summons.is_empty() => pick(&summons),
                        _ if !msets.is_empty() => pick(&msets) | 3,
                        _ => 7,
                    }
                } else if shuffle_offered && idle_prompts % 3 == 0 {
                    8
                } else {
                    7
                };
                KINDS[(answer & 7) as usize].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                oracle.set_response(&answer.to_le_bytes());
                rust.respond(&answer.to_le_bytes());
                continue;
            }
            if last == Some(0x12) {
                // SELECT_PLACE: take the first free spell/trap zone of the asking player
                let f = *ocgcore::wire::frames(&ob).unwrap().last().unwrap();
                let (who, flag) = (f[1], u32::from_le_bytes(f[3..7].try_into().unwrap()));
                let reply: [u8; 3] = if flag & 0xff != 0xff {
                    [
                        who,
                        4,
                        (0..5u8)
                            .find(|s| flag & (1 << s) == 0)
                            .expect("a free monster zone"),
                    ]
                } else {
                    [
                        who,
                        8,
                        (0..5u8)
                            .find(|s| flag & (0x100 << s) == 0)
                            .expect("a free spell zone"),
                    ]
                };
                oracle.set_response(&reply);
                rust.respond(&reply);
                continue;
            }
            if last == Some(0x0f) || last == Some(0x14) {
                // SELECT_CARD: take the first `min` cards (as u8 indices); varies the start with the call
                let f = *ocgcore::wire::frames(&ob).unwrap().last().unwrap();
                let min = u32::from_le_bytes(f[3..7].try_into().unwrap());
                let count = u32::from_le_bytes(f[11..15].try_into().unwrap());
                let mut reply = 2i32.to_le_bytes().to_vec();
                reply.extend_from_slice(&min.to_le_bytes());
                reply.extend((0..min).map(|i| ((i + call as u32) % count) as u8));
                oracle.set_response(&reply);
                rust.respond(&reply);
                if last == Some(0x14) {
                    TRIBUTES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                } else {
                    DISCARDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                continue;
            }
            if last == Some(0x0a) {
                // SELECT_BATTLECMD: attacking is not ported; go to Main Phase 2 or the End Phase
                let f = *ocgcore::wire::frames(&ob).unwrap().last().unwrap();
                let m2_offered = f[f.len() - 2] == 1;
                let attackers = u32::from_le_bytes(f[6..10].try_into().unwrap()) as usize;
                let answer: i32 = if attackers > 0 && call % 5 != 0 {
                    ATTACKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    (((call / 3) % attackers) << 16) as i32 | 1
                } else if m2_offered && call % 2 == 0 {
                    2
                } else {
                    3
                };
                BATTLES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                oracle.set_response(&answer.to_le_bytes());
                rust.respond(&answer.to_le_bytes());
                continue;
            }
            if last == Some(0x13) {
                // SELECT_POSITION: the lowest offered position
                let f = *ocgcore::wire::frames(&ob).unwrap().last().unwrap();
                let pos = i32::from(f[6] & f[6].wrapping_neg());
                oracle.set_response(&pos.to_le_bytes());
                rust.respond(&pos.to_le_bytes());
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
    for (n, flags) in [
        0u64,
        0x200,
        0x2000,
        0x10_0000,
        0x80_0000 | 0x200,
        0x200_0000,
        0x2000 | 0x200 | 0x200_0000,
    ]
    .into_iter()
    .enumerate()
    {
        for seed in 0..15u64 {
            check(
                &lib,
                &corpus,
                &codes,
                seed * 7 + n as u64,
                flags,
                5,
                1,
                1,
                false,
            );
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
        check(
            &lib,
            &corpus,
            &codes,
            seed + 500,
            NO_HAND_LIMIT,
            5,
            1,
            12,
            false,
        );
        check(
            &lib,
            &corpus,
            &codes,
            seed + 600,
            NO_HAND_LIMIT | 0x100000 | 0x4000000,
            5,
            2,
            12,
            false,
        );
    }
}

/// Summons and sets monsters and Spell/Traps from the idle prompt, picking zones and positions.
#[test]
fn summoning_and_setting_matches_the_oracle() {
    let Some((lib, corpus)) = setup() else { return };
    let codes = script_free(&corpus);
    for seed in 0..15u64 {
        check(&lib, &corpus, &codes, seed + 700, 0, 5, 1, 3, true);
        check(
            &lib,
            &corpus,
            &codes,
            seed + 800,
            NO_HAND_LIMIT | 0x200,
            5,
            2,
            10,
            true,
        );
        check(
            &lib,
            &corpus,
            &codes,
            seed + 900,
            NO_HAND_LIMIT | 0x10_0000_0000,
            5,
            2,
            10,
            true,
        ); // normal summons face-up defense or attack
        check(
            &lib,
            &corpus,
            &codes,
            seed + 1000,
            NO_HAND_LIMIT | 0x200_0000,
            5,
            2,
            10,
            true,
        ); // unlimited summons
    }
    let sets = SETS.load(std::sync::atomic::Ordering::Relaxed);
    eprintln!("spell/trap sets compared: {sets}");
    let kinds: Vec<u32> = KINDS
        .iter()
        .map(|k| k.load(std::sync::atomic::Ordering::Relaxed))
        .collect();
    eprintln!("idle answers by kind (0 summon, 2 reposition/flip, 3 monster set, 4 spell/trap set, 7 end phase, 8 shuffle): {kinds:?}");
    assert!(
        kinds[0] > 20 && kinds[2] > 20 && kinds[3] > 20 && kinds[4] > 20,
        "every kind of action must be exercised"
    );
    let replaced = REPLACED.load(std::sync::atomic::Ordering::Relaxed);
    eprintln!("Field Spell replacements compared: {replaced}");
    let tributes = TRIBUTES.load(std::sync::atomic::Ordering::Relaxed);
    eprintln!("tribute prompts compared: {tributes}");
    let battles = BATTLES.load(std::sync::atomic::Ordering::Relaxed);
    eprintln!(
        "battle prompts compared: {battles}, attacks declared: {}",
        ATTACKS.load(std::sync::atomic::Ordering::Relaxed)
    );
    eprintln!(
        "MSG_BATTLE {} MSG_DAMAGE {}",
        BATTLE_MSGS.load(std::sync::atomic::Ordering::Relaxed),
        DAMAGES.load(std::sync::atomic::Ordering::Relaxed)
    );
    assert!(
        ATTACKS.load(std::sync::atomic::Ordering::Relaxed) > 10,
        "attacks must be declared"
    );
    assert!(battles > 10, "the Battle Phase must be entered");
    assert!(tributes > 10, "Advance Summons and Sets must be exercised");
    assert!(replaced > 0, "a Field Spell must be replaced at least once");
    assert!(sets > 50, "the test must actually set cards");
}

/// Draw more than the hand limit allows and discard at the End Phase.
#[test]
fn the_end_phase_hand_limit_discard_matches_the_oracle() {
    let Some((lib, corpus)) = setup() else { return };
    let codes = script_free(&corpus);
    for seed in 0..15u64 {
        check(&lib, &corpus, &codes, seed + 1100, 0, 5, 2, 8, false);
        check(&lib, &corpus, &codes, seed + 1200, 0x200, 6, 3, 6, true);
    }
    let discards = DISCARDS.load(std::sync::atomic::Ordering::Relaxed);
    eprintln!("discard prompts compared: {discards}");
    assert!(discards > 20, "the test must make players discard");
}

/// Decks that run out: the loss is announced by the next adjust (`MSG_WIN`, reason 2).
#[test]
fn drawing_from_an_empty_deck_loses_like_the_oracle() {
    let Some((lib, corpus)) = setup() else { return };
    let codes = script_free(&corpus);
    for seed in 0..15u64 {
        check_deck(&lib, &corpus, &codes, seed + 1300, 0, 5, 1, 8, false, 8);
        check_deck(
            &lib,
            &corpus,
            &codes,
            seed + 1400,
            NO_HAND_LIMIT,
            5,
            2,
            8,
            false,
            9,
        );
    }
    let wins = WINS.load(std::sync::atomic::Ordering::Relaxed);
    eprintln!("decked-out duels compared: {wins}");
    assert!(wins > 10, "decks must run out");
}

/// The typed `Duel::advance` carries the same messages as the raw loop, up to the first prompt.
#[test]
fn typed_advance_carries_the_oracle_messages() {
    use ocgcore::api::Step;
    use ocgcore::message::Message;
    let Some((lib, corpus)) = setup() else { return };
    let codes = script_free(&corpus);
    for seed in 0..10u64 {
        let duel_seed = [seed + 5000, 2, 3, 4];
        let (_, oracle) = lib.create_duel_with(&corpus, duel_seed, 0, [(8000, 5, 1); 2]);
        let mut oracle = oracle.unwrap();
        assert!(oracle.load_script("constant.lua") && oracle.load_script("utility.lua"));
        let cfg = PlayerConfig {
            life_points: 8000,
            starting_draw: 5,
            draw_per_turn: 1,
        };
        let mut rust = Duel::builder(CorpusHost(corpus.clone()))
            .seed(duel_seed)
            .player(Player::One, cfg)
            .player(Player::Two, cfg)
            .build()
            .unwrap();
        for team in 0..2u8 {
            for i in 0..40usize {
                let code = codes[(i * 7 + usize::from(team) * 3 + seed as usize) % codes.len()];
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
        let mut expected: Vec<Vec<u8>> = Vec::new();
        loop {
            let status = oracle.process();
            let ob = oracle.messages();
            expected.extend(
                ocgcore::wire::frames(&ob)
                    .unwrap()
                    .into_iter()
                    .map(<[u8]>::to_vec),
            );
            if status != OStatus::Continue {
                break;
            }
        }
        let mut got: Vec<Vec<u8>> = Vec::new();
        let asked = loop {
            match rust.advance() {
                Step::Messages(ms) => got.extend(ms.iter().map(Message::encode)),
                Step::Awaiting(p) => break p,
                Step::Finished => panic!("seed {seed}: finished before the first prompt"),
            }
        };
        assert_eq!(got, expected, "seed {seed}");
        assert_eq!(asked, Player::One, "seed {seed}");
    }
}

/// The scale run of phase 9: `OCG_DUELS` (default 200) duels with seeds from `OCG_FIRST_SEED`, each a
/// whole multi-turn game with summons and sets compared frame by frame. `cargo test --release -- --ignored
/// scale` with `OCG_DUELS=1000000` is the million-duel run.
#[test]
#[ignore = "long: set OCG_DUELS to scale it up"]
fn scale_whole_duels_match_the_oracle() {
    let Some((lib, corpus)) = setup() else { return };
    let codes = script_free(&corpus);
    let n: u64 = std::env::var("OCG_DUELS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(200);
    let first: u64 = std::env::var("OCG_FIRST_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10_000);
    for seed in first..first + n {
        let flags = match seed % 4 {
            0 => NO_HAND_LIMIT,
            1 => NO_HAND_LIMIT | 0x200,
            2 => NO_HAND_LIMIT | 0x10_0000_0000,
            _ => 0,
        };
        check(&lib, &corpus, &codes, seed, flags, 5, 2, 10, true);
    }
}
