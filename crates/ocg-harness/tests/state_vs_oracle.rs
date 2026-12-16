//! Differential test of the Rust core's starting state against the oracle:
//! add the same cards in the same order to both, then compare every query byte for byte.

use ocg_harness::corpus::Corpus;
use ocg_harness::oracle::{Duel as OracleDuel, OracleLib};
use ocg_harness::rust_core::CorpusHost;
use ocgcore::api::{Duel, NewCard};
use ocgcore::rng::Xoshiro256StarStar;
use ocgcore::types::{Location, Player, Position};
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
    .unwrap();
    Some((OracleLib::load(&lib).unwrap(), corpus))
}

const LOCATIONS: [u32; 7] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40];
const ALL_FLAGS: u32 = 0x03ff_ffff; // every QUERY_* bit up to QUERY_COVER
const FLAG_SETS: [u32; 6] = [
    ALL_FLAGS,
    0x1,
    0x2 | 0x4 | 0x8,
    0x100 | 0x200 | 0x400 | 0x800,
    0x40000 | 0x80000 | 0x100000,
    0x2000 | 0x4000 | 0x8000 | 0x10000 | 0x20000,
];

struct Placement {
    team: u8,
    controller: u8,
    code: u32,
    location: u32,
    sequence: u32,
    position: u32,
}

/// Picks `n` placements of real cards without scripts, with varied locations and positions.
fn placements(corpus: &Corpus, n: usize, seed: [u64; 4]) -> Vec<Placement> {
    // Cards whose (alias-aware) script exists may register effects, which the Rust core rejects.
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
    let mut rng = Xoshiro256StarStar::new(seed);
    let mut next = |hi: usize| rng.next_in_range(0, i32::try_from(hi).unwrap() - 1) as u32;
    let mut used = std::collections::HashSet::new();
    let mut out = Vec::new();
    while out.len() < n {
        let code = codes[next(codes.len()) as usize];
        let location = LOCATIONS[next(LOCATIONS.len()) as usize];
        let controller = next(2) as u8;
        let sequence = match location {
            0x04 => next(7),
            0x08 => next(8),
            _ => next(4), // deck: 0 top, 1 bottom, others top; lists ignore it
        };
        // avoid colliding zone requests in the generator itself (the cores would both ignore them,
        // which is also fine, but varied accepted cards make a stronger test)
        if (location == 0x04 || location == 0x08) && !used.insert((controller, location, sequence))
        {
            continue;
        }
        out.push(Placement {
            team: next(2) as u8,
            controller,
            code,
            location,
            sequence,
            position: [1, 2, 4, 8][next(4) as usize],
        });
    }
    out
}

fn build_both<'a>(
    lib: &'a OracleLib,
    corpus: &'a Corpus,
    flags: u64,
    ps: &[Placement],
) -> (OracleDuel<'a>, Duel) {
    let (status, duel) = lib.create_duel(corpus, [1, 2, 3, 4], flags);
    assert_eq!(status, 0);
    let mut oracle = duel.unwrap();
    assert!(oracle.load_script("constant.lua") && oracle.load_script("utility.lua"));
    let mut rust = Duel::builder(CorpusHost(corpus.clone()))
        .seed([1, 2, 3, 4])
        .flags(flags)
        .build()
        .unwrap();
    for p in ps {
        oracle.new_card(
            p.team,
            p.code,
            p.controller,
            p.location,
            p.sequence,
            p.position,
        );
        rust.new_card(NewCard {
            team: Player::from_id(p.team).unwrap(),
            duelist: 0,
            controller: Player::from_id(p.controller).unwrap(),
            code: p.code,
            location: Location::from_bits_retain(p.location as u8),
            sequence: p.sequence,
            position: Position::from_bits_retain(p.position as u8),
        })
        .unwrap();
    }
    (oracle, rust)
}

/// Asserts byte equality, reporting only the first difference (buffers can be large).
fn same(label: &str, oracle: &[u8], rust: &[u8]) {
    if oracle == rust {
        return;
    }
    let at = oracle
        .iter()
        .zip(rust)
        .position(|(a, b)| a != b)
        .unwrap_or(oracle.len().min(rust.len()));
    let window = |v: &[u8]| v[at.saturating_sub(12)..(at + 12).min(v.len())].to_vec();
    panic!("{label}: differ at byte {at} (oracle len {}, rust len {})\n  oracle ...{:?}\n  rust   ...{:?}", oracle.len(), rust.len(), window(oracle), window(rust));
}

fn compare(oracle: &mut OracleDuel<'_>, rust: &mut Duel, label: &str) -> usize {
    let mut compared = 0;
    same(
        &format!("{label}: field query"),
        &oracle.query_field(),
        &rust.query_field(),
    );
    for team in 0..2u8 {
        for loc in LOCATIONS {
            assert_eq!(
                oracle.query_count(team, loc),
                rust.query_count(team, loc),
                "{label}: count team {team} loc {loc:#x}"
            );
            for flags in FLAG_SETS {
                let (o, r) = (
                    oracle.query_location(team, loc, flags),
                    rust.query_location(team, loc, flags),
                );
                same(
                    &format!("{label}: location query team {team} loc {loc:#x} flags {flags:#x}"),
                    &o,
                    &r,
                );
                compared += 1;
            }
            for seq in 0..10u32 {
                let (o, r) = (
                    oracle.query_card(team, loc, seq, ALL_FLAGS),
                    rust.query_card(team, loc, seq, ALL_FLAGS),
                );
                same(
                    &format!("{label}: card query team {team} loc {loc:#x} seq {seq}"),
                    &o.unwrap_or_default(),
                    &r.unwrap_or_default(),
                );
                compared += 1;
            }
        }
    }
    // invalid arguments
    for (team, loc) in [(2u8, 0x01u32), (0, 0x03), (0, 0), (0, 0x80), (1, 0x180)] {
        assert_eq!(
            oracle.query_count(team, loc),
            rust.query_count(team, loc),
            "{label}: invalid count {team} {loc:#x}"
        );
        same(
            &format!("{label}: invalid location query {team} {loc:#x}"),
            &oracle.query_location(team, loc, ALL_FLAGS),
            &rust.query_location(team, loc, ALL_FLAGS),
        );
    }
    compared
}

#[test]
fn starting_state_queries_match_the_oracle() {
    let Some((lib, corpus)) = setup() else { return };
    let mut total = 0;
    for (round, flags) in [0u64, 0x0200, 0x2000 | 0x800 | 0x1000]
        .into_iter()
        .enumerate()
    {
        let ps = placements(&corpus, 400, [round as u64 + 1, 7, 11, 13]);
        let (mut oracle, mut rust) = build_both(&lib, &corpus, flags, &ps);
        total += compare(
            &mut oracle,
            &mut rust,
            &format!("round {round} flags {flags:#x}"),
        );
        assert!(
            rust.card_count() > 100,
            "most placements should be accepted"
        );
    }
    eprintln!("compared {total} query buffers");
}

#[test]
#[ignore = "debug aid: lists monster-zone cards whose queried ATK differs"]
fn debug_attack_differences() {
    let Some((lib, corpus)) = setup() else { return };
    let ps = placements(&corpus, 400, [1, 7, 11, 13]);
    let (mut oracle, mut rust) = build_both(&lib, &corpus, 0, &ps);
    for team in 0..2u8 {
        for seq in 0..7u32 {
            let (o, r) = (
                oracle.query_card(team, 0x04, seq, 0x1 | 0x100 | 0x200),
                rust.query_card(team, 0x04, seq, 0x1 | 0x100 | 0x200),
            );
            if o != r {
                let code = u32::from_le_bytes(o.as_ref().unwrap()[6..10].try_into().unwrap());
                let row = corpus.card(code).unwrap();
                eprintln!("team {team} seq {seq} code {code}: type {:#x} atk {} def {} level {:#x}\n  oracle {:?}\n  rust   {:?}", row.typ, row.attack, row.defense, row.level, o, r);
            }
        }
    }
}
