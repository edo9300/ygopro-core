//! Probe: real card scripts on the Rust core alone; prints what each hits first. Ignored by
//! default (it is a worklist generator, not an assertion).

use ocg_harness::corpus::Corpus;
use ocg_harness::rust_core::{CorpusHost, RecordingHost};
use ocgcore::api::{Duel, NewCard, PlayerConfig};
use ocgcore::types::{Location, Player, Position};
use std::path::PathBuf;

#[test]
#[ignore = "probe"]
fn real_cards() {
    let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (cs, cdb) = (r.join("corpus/CardScripts"), r.join("corpus/BabelCDB/cards.cdb"));
    let corpus = Corpus::load(&[&cdb], vec![cs.clone(), cs.join("official"), cs.join("unofficial")]).unwrap();
    let codes: Vec<u32> = std::env::var("PROBE_CODES").unwrap_or_default().split(',').filter_map(|s| s.parse().ok()).collect();
    let filler = {
        let mut m: Vec<u32> = corpus.codes().filter(|c| *c > 100_000 && corpus.card(*c).is_some_and(|r| r.typ == 0x21 && r.level == 4 && r.attack == 1000)).collect();
        m.sort_unstable();
        m[0]
    };
    let load = || Corpus::load(&[&cdb], vec![cs.clone(), cs.join("official"), cs.join("unofficial")]).unwrap();
    let base = corpus;
    for code in codes {
        let text = base.script(&format!("c{code}.lua")).unwrap_or_default();
        let corpus = load().with_card_scripts_hidden().with_script(&format!("c{code}.lua"), &String::from_utf8_lossy(&text));
        let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let cfg = PlayerConfig { life_points: 8000, starting_draw: 0, draw_per_turn: 0 };
        let mut d = Duel::builder(RecordingHost { inner: CorpusHost(&corpus), log: log.clone() }).seed([7, 2, 3, 4]).flags(0x100_0000).player(Player::One, cfg).player(Player::Two, cfg).build().unwrap();
        let c_ok = d.load_script("constant.lua", &corpus.script("constant.lua").unwrap());
        let u_ok = d.load_script("utility.lua", &corpus.script("utility.lua").unwrap());
        eprintln!("after load: unported={:?}", d.unported_calls());
        let mut add = |team: Player, code: u32, loc: Location, seq: u32, pos: Position| {
            d.new_card(NewCard { team, duelist: 0, controller: team, code, location: loc, sequence: seq, position: pos }).unwrap();
        };
        add(Player::One, code, Location::HAND, 0, Position::FACEDOWN_ATTACK);
        for _ in 0..5 {
            add(Player::One, filler, Location::DECK, 0, Position::FACEDOWN_DEFENSE);
            add(Player::Two, filler, Location::DECK, 0, Position::FACEDOWN_DEFENSE);
        }
        add(Player::Two, filler, Location::MZONE, 0, Position::FACEUP_ATTACK);
        for line in d.registered_effects_summary() {
            eprintln!("  effect: {line}");
        }
        d.start();
        eprintln!("after start: unported={:?}", d.unported_calls());
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for _ in 0..40 {
                if d.process() != ocgcore::Status::Continue {
                    break;
                }
            }
        }));
        if let Err(e) = outcome {
            let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned())).unwrap_or_default();
            eprintln!("{code}: STOPPED: {msg}");
        }
        let logs: Vec<String> = log.borrow().iter().filter(|l| !l.contains("attempt to call an error function")).cloned().collect();
        eprintln!("{code}: constant={c_ok} utility={u_ok} unported={:?} logs={logs:?}", d.unported_calls());
    }
}
