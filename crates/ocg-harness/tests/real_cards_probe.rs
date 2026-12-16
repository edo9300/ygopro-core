//! Probe: real card scripts on the Rust core alone; reports what each one stops on first. A
//! worklist generator, not an assertion, so the tests are ignored.
//!
//! `PROBE_CODES=1,2,3` runs those codes; `PROBE_ALL=<card type mask>` runs every card whose type
//! is exactly the mask (2 = Normal Spell, 4 = Normal Trap), up to `PROBE_LIMIT`.

use ocg_harness::corpus::Corpus;
use ocg_harness::rust_core::{CorpusHost, RecordingHost};
use ocgcore::api::{Duel, NewCard, PlayerConfig};
use ocgcore::types::{Location, Player, Position};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn resp(v: i32) -> Vec<u8> {
    v.to_le_bytes().to_vec()
}

fn run_card(code: u32, verbose: bool) -> String {
    let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (cs, cdb) = (
        r.join("corpus/CardScripts"),
        r.join("corpus/BabelCDB/cards.cdb"),
    );
    let load = || {
        Corpus::load(
            &[&cdb],
            vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
        )
        .unwrap()
    };
    let probe = load();
    let filler = {
        let mut m: Vec<u32> = probe
            .codes()
            .filter(|c| {
                *c > 100_000
                    && probe
                        .card(*c)
                        .is_some_and(|r| r.typ == 0x21 && r.level == 4 && r.attack == 1000)
            })
            .collect();
        m.sort_unstable();
        m[0]
    };
    let text = probe.script(&format!("c{code}.lua")).unwrap_or_default();
    let corpus = load()
        .with_card_scripts_hidden()
        .with_script(&format!("c{code}.lua"), &String::from_utf8_lossy(&text));
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let cfg = PlayerConfig {
        life_points: 8000,
        starting_draw: 0,
        draw_per_turn: 0,
    };
    let mut d = Duel::builder(RecordingHost {
        inner: CorpusHost(corpus.clone()),
        log: log.clone(),
    })
    .seed([7, 2, 3, 4])
    .flags(0x100_0000)
    .player(Player::One, cfg)
    .player(Player::Two, cfg)
    .build()
    .unwrap();
    if !(d.load_script("constant.lua", &corpus.script("constant.lua").unwrap())
        && d.load_script("utility.lua", &corpus.script("utility.lua").unwrap()))
    {
        return "startup scripts failed".to_owned();
    }
    let mut add = |team: Player, code: u32, loc: Location, seq: u32, pos: Position| {
        d.new_card(NewCard {
            team,
            duelist: 0,
            controller: team,
            code,
            location: loc,
            sequence: seq,
            position: pos,
        })
        .unwrap();
    };
    add(
        Player::One,
        code,
        Location::HAND,
        0,
        Position::FACEDOWN_ATTACK,
    );
    for _ in 0..5 {
        add(
            Player::One,
            filler,
            Location::DECK,
            0,
            Position::FACEDOWN_DEFENSE,
        );
        add(
            Player::Two,
            filler,
            Location::DECK,
            0,
            Position::FACEDOWN_DEFENSE,
        );
    }
    add(
        Player::Two,
        filler,
        Location::MZONE,
        0,
        Position::FACEUP_ATTACK,
    );
    add(
        Player::One,
        filler,
        Location::MZONE,
        0,
        Position::FACEUP_ATTACK,
    );
    if verbose {
        for line in d
            .registered_effects_summary()
            .iter()
            .filter(|l| l.contains("supported=false"))
        {
            eprintln!("{code}: unsupported effect: {line}");
        }
    }
    d.start();
    let responses = [
        resp(5),
        vec![0, 0x08, 0],
        resp(-1),
        resp(-1),
        resp(-1),
        resp(-1),
        resp(-1),
    ];
    let mut next = 0;
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        for _ in 0..400 {
            match d.process() {
                ocgcore::Status::Continue => {}
                ocgcore::Status::Awaiting => {
                    if next >= responses.len() {
                        return "ran to the end of the responses".to_owned();
                    }
                    d.respond(&responses[next]);
                    next += 1;
                }
                ocgcore::Status::End => return "duel ended".to_owned(),
            }
            let frames = ocgcore::wire::frames(&d.take_messages())
                .map(|f| f.iter().map(|x| x[0]).collect::<Vec<_>>())
                .unwrap_or_default();
            if frames.contains(&0x01) {
                return "retry (no activation offered)".to_owned();
            }
        }
        "no prompt in 400 calls".to_owned()
    }));
    let verdict = match outcome {
        Ok(s) => s,
        Err(e) => e
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default(),
    };
    if verbose {
        let logs: Vec<String> = log
            .borrow()
            .iter()
            .filter(|l| !l.contains("attempt to call an error function"))
            .cloned()
            .collect();
        eprintln!("{code}: logs={logs:?}");
    }
    verdict
}

fn codes() -> Vec<u32> {
    if let Ok(list) = std::env::var("PROBE_CODES") {
        return list.split(',').filter_map(|s| s.parse().ok()).collect();
    }
    let mask: u32 = std::env::var("PROBE_ALL")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(2);
    let limit: usize = std::env::var("PROBE_LIMIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(200);
    let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (cs, cdb) = (
        r.join("corpus/CardScripts"),
        r.join("corpus/BabelCDB/cards.cdb"),
    );
    let c = Corpus::load(
        &[&cdb],
        vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
    )
    .unwrap();
    let mut v: Vec<u32> = c
        .codes()
        .filter(|x| {
            *x > 100_000
                && c.card(*x).is_some_and(|r| r.typ == mask)
                && c.script(&format!("c{x}.lua")).is_some()
        })
        .collect();
    v.sort_unstable();
    v.truncate(limit);
    v
}

#[test]
#[ignore = "probe"]
fn real_cards() {
    std::panic::set_hook(Box::new(|_| {}));
    let verbose = std::env::var_os("PROBE_VERBOSE").is_some();
    let mut histogram: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for code in codes() {
        let verdict = run_card(code, verbose);
        histogram.entry(verdict).or_default().push(code);
    }
    let mut rows: Vec<_> = histogram.into_iter().collect();
    rows.sort_by_key(|(_, v)| std::cmp::Reverse(v.len()));
    for (verdict, cards) in rows {
        eprintln!(
            "{:4} x {verdict}   e.g. {:?}",
            cards.len(),
            &cards[..cards.len().min(3)]
        );
    }
}
