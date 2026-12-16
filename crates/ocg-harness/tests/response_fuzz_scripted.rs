//! Slice S5: response fuzzing with real card scripts. `response_fuzz.rs` only uses vanilla monsters
//! with every card script hidden, so the chain, target-selection and effect-operation prompts are
//! never reached with garbage. Here a few real Normal Spells/Traps (real `utility.lua` loaded) are in
//! both decks and hands, a third of the answers are random bytes and the rest come from the
//! harness's seeded responder. Both cores must agree on status, message bytes and log lines at every
//! `process` call. A duel in which the Rust core stops with the effect gate's "not ported yet"
//! panic is skipped (that is the documented refusal, not a divergence); any other panic fails.

use ocg_harness::corpus::Corpus;
use ocg_harness::driver::Responder;
use ocg_harness::oracle::{OracleLib, Status as OStatus};
use ocg_harness::prompt;
use ocg_harness::rust_core::{CorpusHost, RecordingHost};
use ocgcore::api::{Duel, NewCard, PlayerConfig};
use ocgcore::types::{Location, Player, Position};
use ocgcore::Status as RStatus;
use std::path::PathBuf;

/// Pot of Greed, Dark Hole, Raigeki, Mirror Force, Monster Reborn, Mystical Space Typhoon, Heavy Storm, Fissure.
const SPELLS: [u32; 8] = [
    55144522, 53129443, 12580477, 44095762, 83764718, 5318639, 19613556, 66788016,
];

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
    let base = Corpus::load(
        &[&cdb],
        vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
    )
    .unwrap();
    // every card script is hidden (fillers such as c425934 are refused by the effect gate), then the spells' own scripts come back
    let mut corpus = base.clone().with_card_scripts_hidden();
    for code in SPELLS {
        let text = base
            .script(&format!("c{code}.lua"))
            .expect("the spell has a script");
        corpus = corpus.with_script(&format!("c{code}.lua"), &String::from_utf8_lossy(&text));
    }
    Some((OracleLib::load(&lib).unwrap(), corpus))
}

/// Every query path at the current state: the field summary, each location's count and card list
/// (all `QUERY_*` flags and a reduced set), and every single card by sequence.
fn compare_queries(
    oracle: &mut ocg_harness::oracle::Duel<'_>,
    rust: &mut Duel,
    seed: u64,
    call: usize,
) {
    assert_eq!(
        oracle.query_field(),
        rust.query_field(),
        "seed {seed} call {call}: query_field"
    );
    for team in 0..2u8 {
        for loc in [0x01u32, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x100, 0x200] {
            assert_eq!(
                oracle.query_count(team, loc),
                rust.query_count(team, loc),
                "seed {seed} call {call}: count {team} {loc:#x}"
            );
            for flags in [0x03ff_ffffu32, 0x1 | 0x2 | 0x4 | 0x100 | 0x200] {
                assert_eq!(
                    oracle.query_location(team, loc, flags),
                    rust.query_location(team, loc, flags),
                    "seed {seed} call {call}: location {team} {loc:#x} {flags:#x}"
                );
            }
            for sequence in 0..8u32 {
                assert_eq!(
                    oracle.query_card(team, loc, sequence, 0x03ff_ffff),
                    rust.query_card(team, loc, sequence, 0x03ff_ffff),
                    "seed {seed} call {call}: card {team} {loc:#x} {sequence}"
                );
            }
        }
    }
}

enum Outcome {
    /// Both cores agreed to the end of the run; carries the garbage answers sent and the `MSG_RETRY` frames seen.
    Agreed { garbage: usize, retries: usize },
    /// The Rust core refused an unported effect shape.
    Refused,
}

fn run_one(lib: &OracleLib, corpus: &Corpus, seed: u64, max_responses: usize) -> Outcome {
    let mut monsters: Vec<u32> = corpus
        .codes()
        .filter(|c| {
            *c > 100_000
                && corpus
                    .card(*c)
                    .is_some_and(|r| r.typ == 0x21 && r.level == 4 && r.attack == 1000)
        })
        .collect();
    monsters.sort_unstable();
    let filler = monsters[1];
    let duel_seed = [seed, 2, 3, 4];
    let flags: u64 = 0x100_0000;
    let (status, duel) = lib.create_duel_with(corpus, duel_seed, flags as _, [(8000, 0, 1); 2]);
    assert_eq!(status, 0);
    let mut oracle = duel.unwrap();
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let cfg = PlayerConfig {
        life_points: 8000,
        starting_draw: 0,
        draw_per_turn: 1,
    };
    let mut rust = Duel::builder(RecordingHost {
        inner: CorpusHost(corpus.clone()),
        log: log.clone(),
    })
    .seed(duel_seed)
    .flags(flags)
    .player(Player::One, cfg)
    .player(Player::Two, cfg)
    .build()
    .unwrap();
    for name in ["constant.lua", "utility.lua"] {
        assert!(
            oracle.load_script(name) && rust.load_script(name, &corpus.script(name).unwrap()),
            "startup script {name}"
        );
    }
    let mut pick = Responder::new(seed ^ 0x5eed);
    let mut cards: Vec<(u8, u32, u32, u32, u32)> =
        vec![(0, filler, 0x04, 0, 0x1), (1, filler, 0x04, 0, 0x1)];
    for team in 0..2u8 {
        // three spells/traps in hand, the rest of a ten-card deck filler
        for i in 0..3 {
            cards.push((
                team,
                SPELLS[pick.below(SPELLS.len() as u32) as usize],
                0x02,
                i,
                0x8,
            ));
        }
        for _ in 0..10 {
            cards.push((
                team,
                if pick.below(3) == 0 {
                    SPELLS[pick.below(SPELLS.len() as u32) as usize]
                } else {
                    filler
                },
                0x01,
                0,
                0x8,
            ));
        }
    }
    for (team, code, loc, seq, pos) in cards {
        oracle.new_card(team, code, team, loc, seq, pos);
        let t = Player::from_id(team).unwrap();
        rust.new_card(NewCard {
            team: t,
            duelist: 0,
            controller: t,
            code,
            location: Location::from_bits_truncate(loc as u8),
            sequence: seq,
            position: Position::from_bits_truncate(pos as u8),
        })
        .unwrap();
    }
    oracle.start();
    rust.start();
    let mut responder = Responder::new(seed);
    let (mut responses, mut garbage, mut retries) = (0usize, 0usize, 0usize);
    let mut pending: Vec<u8> = Vec::new();
    for call in 0..4000 {
        let os = oracle.process();
        let rs = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rust.process())) {
            Ok(s) => s,
            Err(e) => {
                let text = e
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default();
                assert!(text.contains("port yet") || text.contains("not supported"), "seed {seed} call {call}: Rust panicked with something other than the effect gate: {text}");
                return Outcome::Refused;
            }
        };
        let (ob, rb) = (oracle.messages(), rust.take_messages());
        assert!(
            ob == rb,
            "seed {seed} call {call}: messages differ\n oracle {:02x?}\n rust   {:02x?}",
            &ob[..ob.len().min(80)],
            &rb[..rb.len().min(80)]
        );
        assert_eq!(
            oracle.logs(),
            *log.borrow(),
            "seed {seed} call {call}: log lines differ"
        );
        let rname = match rs {
            RStatus::End => OStatus::End,
            RStatus::Awaiting => OStatus::Awaiting,
            RStatus::Continue => OStatus::Continue,
        };
        assert_eq!(os, rname, "seed {seed} call {call}: status");
        let frames = ocgcore::wire::frames(&ob).unwrap();
        retries += frames.iter().filter(|f| f[0] == 0x01).count();
        if os == OStatus::End || frames.iter().any(|f| f[0] == 0x05) {
            break;
        }
        if os == OStatus::Awaiting {
            if responses >= max_responses {
                break;
            }
            responses += 1;
            compare_queries(&mut oracle, &mut rust, seed, call);
            if let Some(f) = frames.iter().rev().find(|f| prompt::is_select(f[0])) {
                pending = f.to_vec();
            }
            let reply: Vec<u8> = match prompt::decode(&pending) {
                Ok(p) if pick.below(3) != 0 => responder.answer(&p),
                _ => {
                    garbage += 1;
                    let len = [0u32, 1, 2, 3, 4, 5, 8, 13][pick.below(8) as usize];
                    (0..len).map(|_| pick.below(256) as u8).collect()
                }
            };
            oracle.set_response(&reply);
            rust.respond(&reply);
        }
    }
    Outcome::Agreed { garbage, retries }
}

/// `OCG_FUZZ_DUELS` (default 40) duels of up to 150 answers each.
#[test]
fn garbage_and_valid_answers_with_real_scripts_agree_with_the_oracle() {
    let Some((lib, corpus)) = setup() else { return };
    let n: u64 = std::env::var("OCG_FUZZ_DUELS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40);
    let first: u64 = std::env::var("OCG_FUZZ_FIRST_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let (mut agreed, mut refused, mut garbage, mut retries) = (0, 0, 0, 0);
    for seed in first..first + n {
        match run_one(&lib, &corpus, seed, 150) {
            Outcome::Agreed {
                garbage: g,
                retries: r,
            } => {
                agreed += 1;
                garbage += g;
                retries += r;
            }
            Outcome::Refused => refused += 1,
        }
    }
    eprintln!("{n} duels: {agreed} agreed, {refused} refused by the effect gate, {garbage} garbage answers, {retries} MSG_RETRY frames");
    assert!(
        agreed * 2 >= n,
        "most duels must run to the end (only {agreed} of {n} did, {refused} refused)"
    );
    assert!(
        garbage > 0 && retries > 0,
        "the fuzz never sent garbage that provoked a MSG_RETRY"
    );
}
