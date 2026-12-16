#![allow(dead_code)]
//! Process-level differential tests of effects: a synthetic card script is served to both cores,
//! the same scripted responses are fed, and every `process` call must give the same status and
//! message bytes. Each scenario also names the message ids the oracle must have produced, so a
//! scenario that exercises nothing fails instead of passing vacuously.

use ocg_harness::corpus::Corpus;
use ocg_harness::oracle::{OracleLib, Status as OStatus};
use ocg_harness::rust_core::{CorpusHost, RecordingHost};
use ocgcore::api::{Duel, NewCard, PlayerConfig};
use ocgcore::types::{Location, Player, Position};
use ocgcore::Status as RStatus;
use std::path::PathBuf;

pub struct Card {
    pub team: u8,
    pub code: u32,
    pub location: u32,
    pub sequence: u32,
    pub position: u32,
}

pub struct Scenario<'a> {
    pub name: &'a str,
    /// Body of `c<code>.lua` for the synthetic card (code 0 slot of `cards`), or none.
    pub script: &'a str,
    /// Placements; `code` of `0` means the synthetic card, `1` a plain filler monster, any other value that real card.
    pub cards: &'a [Card],
    /// Responses to successive prompts, as raw bytes; the run ends when they are used up and the
    /// next prompt arrives.
    pub responses: &'a [Vec<u8>],
    /// Message ids that must appear in the oracle's stream.
    pub expect: &'a [u8],
    /// How many activations the first idle prompt offers, when the scenario cares.
    pub activations: Option<u32>,
    /// `(starting draw, draw per turn)` for both teams.
    pub draws: (u32, u32),
}

pub fn setup() -> Option<(PathBuf, PathBuf, PathBuf)> {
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
    Some((lib, cs, cdb))
}

pub fn idle_activations(frame: &[u8]) -> u32 {
    // SELECT_IDLECMD: player, then the lists; the activation list is the fifth
    let u32_at = |at: usize| u32::from_le_bytes(frame[at..at + 4].try_into().unwrap());
    let mut at = 2;
    for entry in [10usize, 10, 7, 10, 10] {
        at += 4 + u32_at(at) as usize * entry;
    }
    u32_at(at)
}

pub fn run(s: &Scenario) {
    run_with(s, false, None);
}

/// Runs a scenario with the real `utility.lua` loaded in both cores (`utility`), and with the
/// real script of card `real` standing in for the synthetic one.
pub fn run_with(s: &Scenario, utility: bool, real: Option<u32>) {
    run_full(s, utility, real, 0x100_0000);
}

/// `run_with` with explicit duel flags (the base is `DUEL_NO_HAND_LIMIT`).
/// Returns how many stat-change events both cores reported (they agree call by call).
pub fn run_full(s: &Scenario, utility: bool, real: Option<u32>, flags: u64) -> usize {
    let Some((lib, cs, cdb)) = setup() else {
        return 0;
    };
    let base = Corpus::load(
        &[&cdb],
        vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
    )
    .unwrap();
    let mut monsters: Vec<u32> = base
        .codes()
        .filter(|c| {
            *c > 100_000
                && base
                    .card(*c)
                    .is_some_and(|r| r.typ == 0x21 && r.level == 4 && r.attack == 1000)
        })
        .collect();
    monsters.sort_unstable();
    let (mut card, filler) = (monsters[0], monsters[1]);
    // a script that registers an `EFFECT_TYPE_ACTIVATE` effect needs a card that can be activated
    if s.script.contains("EFFECT_TYPE_ACTIVATE") {
        let mut spells: Vec<u32> = base
            .codes()
            .filter(|c| *c > 100_000 && base.card(*c).is_some_and(|r| r.typ == 0x2))
            .collect();
        spells.sort_unstable();
        card = spells[0];
    }
    // a script marked `-- pendulum` stands in for a Pendulum Effect Monster
    if s.script.contains("-- pendulum") {
        let mut pend: Vec<u32> = base
            .codes()
            .filter(|c| {
                *c > 100_000
                    && base.card(*c).is_some_and(|r| {
                        r.typ & 0x100_0021 == 0x100_0021 && r.lscale == 1 && r.rscale == 1
                    })
            })
            .collect();
        pend.sort_unstable();
        card = pend[0];
    }
    if let Some(code) = real {
        card = code;
    }
    // a script starting `-- keep scripts: <codes>` keeps those real card scripts visible
    let corpus = if let Some(list) = s.script.strip_prefix("-- keep scripts:") {
        let texts: Vec<(u32, String)> = list
            .lines()
            .next()
            .unwrap_or("")
            .split(',')
            .filter_map(|t| t.trim().parse::<u32>().ok())
            .map(|code| {
                (
                    code,
                    String::from_utf8_lossy(
                        &base
                            .script(&format!("c{code}.lua"))
                            .expect("a listed script exists"),
                    )
                    .into_owned(),
                )
            })
            .collect();
        let mut c = base.with_card_scripts_hidden();
        for (code, text) in texts {
            c = c.with_script(&format!("c{code}.lua"), &text);
        }
        // the lines after the `-- keep scripts:` line, when there are any, are the synthetic card's script (next to the real ones)
        let rest: Vec<&str> = list.lines().skip(1).collect();
        if rest.iter().any(|l| !l.trim().is_empty()) {
            c = c.with_script(
                &format!("c{card}.lua"),
                &format!("local s = self_table\n{}", rest.join("\n")),
            );
        }
        c
    } else if let Some(code) = real {
        let text = base
            .script(&format!("c{code}.lua"))
            .expect("the real card has a script");
        let text = String::from_utf8_lossy(&text).into_owned();
        base.with_card_scripts_hidden()
            .with_script(&format!("c{code}.lua"), &text)
    } else {
        base.with_card_scripts_hidden().with_script(
            &format!("c{card}.lua"),
            &format!("local s = self_table\n{}", s.script),
        )
    };
    let seed = [7u64, 2, 3, 4];
    // One process-wide handle: the scenarios run on parallel test threads, and loading (and later
    // closing) the same shared object once per scenario races with other threads' duels.
    static ORACLE: std::sync::OnceLock<OracleLib> = std::sync::OnceLock::new();
    let lib: &OracleLib = ORACLE.get_or_init(|| OracleLib::load(&lib).unwrap());
    let (status, duel) =
        lib.create_duel_with(&corpus, seed, flags, [(8000, s.draws.0, s.draws.1); 2]);
    assert_eq!(status, 0);
    let mut oracle = duel.unwrap();
    assert!(
        oracle.enable_stat_changes(),
        "oracle/build is not the fork build (no OCG_DuelSetStatChangeHandler): run oracle/build.sh"
    );
    // utility.lua is loaded only for scenarios that ask for it (`run_with`); the synthetic scripts only
    // need the constants.
    assert!(oracle.load_script("constant.lua"), "{:?}", oracle.logs());
    if utility {
        assert!(oracle.load_script("utility.lua"), "{:?}", oracle.logs());
    }
    let cfg = PlayerConfig {
        life_points: 8000,
        starting_draw: s.draws.0,
        draw_per_turn: s.draws.1,
    };
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut rust = Duel::builder(RecordingHost {
        inner: CorpusHost(corpus.clone()),
        log: log.clone(),
    })
    .seed(seed)
    .flags(flags)
    .player(Player::One, cfg)
    .player(Player::Two, cfg)
    .build()
    .unwrap();
    assert!(rust.load_script("constant.lua", &corpus.script("constant.lua").unwrap()));
    if utility {
        assert!(
            rust.load_script("utility.lua", &corpus.script("utility.lua").unwrap()),
            "{:?}",
            log.borrow()
        );
    }
    let code_of = |c: u32| match c {
        0 => card,
        1 => filler,
        real => real,
    };
    // a deck so that nobody decks out
    let mut all: Vec<(u8, u32, u32, u32, u32)> = s
        .cards
        .iter()
        .map(|c| (c.team, code_of(c.code), c.location, c.sequence, c.position))
        .collect();
    for team in 0..2u8 {
        for _ in 0..5 {
            all.push((team, filler, 0x01, 0, 0x8));
        }
    }
    for (team, code, loc, seq, pos) in all {
        // bits 24-31 of a scenario location name the tag-team duelist (0 = the main one)
        let (duelist, loc) = ((loc >> 24) as u8, loc & 0x00ff_ffff);
        oracle.new_card_duelist(team, duelist, code, team, loc, seq, pos);
        let t = Player::from_id(team).unwrap();
        rust.new_card(NewCard {
            team: t,
            duelist,
            controller: t,
            code,
            location: Location::from_bits_truncate(loc as u8),
            sequence: seq,
            position: Position::from_bits_truncate(pos as u8),
        })
        .unwrap();
    }
    let rust_stats = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = rust_stats.clone();
    rust.set_stat_change_handler(Some(Box::new(move |c| {
        sink.borrow_mut().push(ocg_harness::oracle::StatEvent {
            serial: c.msg_serial,
            controller: c.controller,
            location: c.location,
            sequence: c.sequence,
            code: c.code,
            kind: u8::from(c.kind == ocgcore::api::StatKind::Defense),
            old: c.old_value,
            new: c.new_value,
        });
    })));
    let mut stat_events = 0;
    oracle.start();
    rust.start();
    // OCG_ORACLE_ONLY=1 prints the oracle's message ids per call and skips the Rust core
    if std::env::var_os("OCG_ORACLE_ONLY").is_some() {
        let mut next = 0;
        let mut seen_logs = 0;
        for i in 0..200 {
            let st = oracle.process();
            let frames = ocgcore::wire::frames(&oracle.messages())
                .unwrap()
                .iter()
                .map(|f| f.to_vec())
                .collect::<Vec<_>>();
            let ids: Vec<String> = frames.iter().map(|f| format!("{:#x}", f[0])).collect();
            eprintln!("call {i}: {st:?} {ids:?}");
            let all = oracle.logs();
            for l in all
                .iter()
                .skip(seen_logs)
                .filter(|l| !l.contains("error function"))
            {
                eprintln!("   log {l}");
            }
            seen_logs = all.len();
            if let Some(f) = frames.last() {
                eprintln!("   last frame {:02x?}", &f[..f.len().min(400)]);
            }
            match st {
                OStatus::Awaiting if next < s.responses.len() => {
                    oracle.set_response(&s.responses[next]);
                    next += 1;
                }
                OStatus::Continue => {}
                _ => break,
            }
        }
        return 0;
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut next = 0;
    let mut first_idle = true;
    for call in 0..400 {
        let (os, rs) = (oracle.process(), rust.process());
        let (ob, rb) = (oracle.messages(), rust.take_messages());
        let label = format!("{}: call {call}", s.name);
        if ob != rb && std::env::var_os("OCG_SHOW_LOGS").is_some() {
            eprintln!(
                "{label}: oracle logs {:?}\n{label}: rust logs {:?}",
                oracle.logs(),
                log.borrow()
            );
        }
        if ob != rb {
            let at = ob
                .iter()
                .zip(&rb)
                .position(|(a, b)| a != b)
                .unwrap_or(ob.len().min(rb.len()));
            panic!("{label}: messages differ at byte {at} (oracle len {}, rust len {})\n oracle {:02x?}\n rust   {:02x?}", ob.len(), rb.len(), &ob[at.saturating_sub(8)..ob.len().min(at + 48)], &rb[at.saturating_sub(8)..rb.len().min(at + 48)]);
        }
        // log lines the cores wrote during this call must agree (a Lua error in one core only)
        let (o_log, r_log) = (oracle.logs(), log.borrow().clone());
        if std::env::var_os("OCG_SHOW_LOGS").is_some() && !o_log.is_empty() {
            eprintln!("{label}: {o_log:?}");
        }
        assert_eq!(o_log, r_log, "{label}: log lines differ");
        let rname = match rs {
            RStatus::End => OStatus::End,
            RStatus::Awaiting => OStatus::Awaiting,
            RStatus::Continue => OStatus::Continue,
        };
        assert_eq!(os, rname, "{label}: status");
        // the fork's stat-change handler: the same changes, in the same order, with the same message serials
        let (oe, re) = (
            oracle.take_stat_changes(),
            std::mem::take(&mut *rust_stats.borrow_mut()),
        );
        assert_eq!(oe, re, "{label}: stat changes differ");
        stat_events += oe.len();
        for f in ocgcore::wire::frames(&ob).unwrap() {
            seen.insert(f[0]);
            if std::env::var_os("OCG_TRACE_FRAMES").is_some() {
                eprintln!("{label}: frame {:#04x}", f[0]);
                if f[0] == 0x0a || std::env::var("OCG_TRACE_FRAMES").is_ok_and(|v| v == "2") {
                    eprintln!("{label}: frame bytes {f:02x?}");
                }
            }
            if f[0] == 0x0b && std::env::var_os("OCG_SHOW_LOGS").is_some() {
                eprintln!(
                    "{label}: idle prompt offers {} activations",
                    idle_activations(f)
                );
            }
            if f[0] == 0x0b && first_idle {
                first_idle = false;
                if let Some(n) = s.activations {
                    assert_eq!(
                        idle_activations(f),
                        n,
                        "{label}: activations offered by the first idle prompt"
                    );
                }
            }
        }
        if os == OStatus::End {
            break;
        }
        if os == OStatus::Awaiting {
            // the visible state must agree at every prompt
            let (of, rf) = (oracle.query_field(), rust.query_field());
            let at = of
                .iter()
                .zip(&rf)
                .position(|(a, b)| a != b)
                .unwrap_or(of.len().min(rf.len()));
            assert!(of == rf, "{label}: field query differs at byte {at} (oracle len {}, rust len {})\n oracle {:02x?}\n rust   {:02x?}", of.len(), rf.len(), &of[at.saturating_sub(16)..of.len().min(at + 32)], &rf[at.saturating_sub(16)..rf.len().min(at + 32)]);
            for team in 0..2u8 {
                for loc in [0x01u32, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40] {
                    assert_eq!(
                        oracle.query_count(team, loc),
                        rust.query_count(team, loc),
                        "{label}: team {team} location {loc:#x} count"
                    );
                    let (oq, rq) = (
                        oracle.query_location(team, loc, 0x07ff_ffff),
                        rust.query_location(team, loc, 0x07ff_ffff),
                    );
                    let at = oq
                        .iter()
                        .zip(&rq)
                        .position(|(a, b)| a != b)
                        .unwrap_or(oq.len().min(rq.len()));
                    assert!(oq == rq, "{label}: team {team} location {loc:#x} query differs at byte {at} (oracle len {}, rust len {})\n oracle {:02x?}\n rust   {:02x?}", oq.len(), rq.len(), &oq[at.saturating_sub(120)..oq.len().min(at + 24)], &rq[at.saturating_sub(120)..rq.len().min(at + 24)]);
                }
            }
            // a response `[0xfe]` passes every chain window (a `-1` answer, however many there are) and, at the first prompt
            // that is not a chain window, is dropped: the next response answers that prompt
            if next < s.responses.len() && s.responses[next] == [0xfe] {
                let frames = ocgcore::wire::frames(&ob).unwrap();
                let frame = frames
                    .iter()
                    .rev()
                    .find(|f| ocg_harness::prompt::is_select(f[0]))
                    .expect("a prompt frame");
                if matches!(
                    ocg_harness::prompt::decode(frame),
                    Ok(ocg_harness::prompt::Prompt::Chain { .. })
                ) {
                    let answer = resp(-1);
                    oracle.set_response(&answer);
                    rust.respond(&answer);
                    continue;
                }
                next += 1;
            }
            // a response `[0xfd, which]` answers a zone prompt with the first (`which == 0`), the last (`1`) or the first Extra
            // Monster Zone (`2`) free Monster Zone of the asking player (the mask is the oracle's), and a position prompt with the first allowed position
            // (an answer the oracle's prompt does not ask for is dropped: the scenario then has fewer prompts than answers)
            while next < s.responses.len() && s.responses[next].first() == Some(&0xfd) {
                let frames = ocgcore::wire::frames(&ob).unwrap();
                let fits = frames
                    .iter()
                    .rev()
                    .find(|f| ocg_harness::prompt::is_select(f[0]))
                    .and_then(|f| ocg_harness::prompt::decode(f).ok())
                    .is_some_and(|p| {
                        matches!(
                            p,
                            ocg_harness::prompt::Prompt::Place { .. }
                                | ocg_harness::prompt::Prompt::Position { .. }
                        )
                    });
                if fits {
                    break;
                }
                next += 1;
            }
            if next < s.responses.len() && s.responses[next].first() == Some(&0xfd) {
                let which = s.responses[next].get(1).copied().unwrap_or(0);
                let frames = ocgcore::wire::frames(&ob).unwrap();
                let frame = frames
                    .iter()
                    .rev()
                    .find(|f| ocg_harness::prompt::is_select(f[0]))
                    .expect("a prompt frame");
                let answer = match ocg_harness::prompt::decode(frame).expect("decodable prompt") {
                    ocg_harness::prompt::Prompt::Place { player, flag, .. } => {
                        let free: Vec<u8> = (0..7u8)
                            .filter(|seq| flag & (1u32 << u32::from(*seq)) == 0)
                            .collect();
                        let seq = match which {
                            0 => free.first(),
                            1 => free.last(),
                            _ => free.iter().find(|s| **s >= 5).or(free.first()),
                        }
                        .copied()
                        .unwrap_or_else(|| {
                            panic!("{label}: no free Monster Zone in the mask {flag:#x}")
                        });
                        vec![player, 0x04, seq]
                    }
                    ocg_harness::prompt::Prompt::Position { positions, .. } => {
                        resp(i32::from(positions & positions.wrapping_neg()))
                    }
                    other => panic!("{label}: response 0xfd does not fit {other:?}"),
                };
                oracle.set_response(&answer);
                rust.respond(&answer);
                next += 1;
                continue;
            }
            // a response `[0xff]` means "pass every chain window (forced ones take the first option) until the next idle prompt";
            // `[0xff, yes]` also answers a yes/no prompt with `yes` and a battle command prompt with "to Main Phase 2"
            if next < s.responses.len()
                && s.responses[next].first() == Some(&0xff)
                && s.responses[next].len() <= 2
            {
                let yes = s.responses[next].get(1).copied().unwrap_or(0);
                let frames = ocgcore::wire::frames(&ob).unwrap();
                let frame = frames
                    .iter()
                    .rev()
                    .find(|f| ocg_harness::prompt::is_select(f[0]))
                    .expect("a prompt frame");
                let answer = match ocg_harness::prompt::decode(frame).expect("decodable prompt") {
                    ocg_harness::prompt::Prompt::Idle { .. } => {
                        next += 1;
                        break;
                    }
                    ocg_harness::prompt::Prompt::Chain { forced: true, .. } => resp(0),
                    ocg_harness::prompt::Prompt::YesNo { .. } => resp(i32::from(yes)),
                    ocg_harness::prompt::Prompt::Battle { .. } if s.responses[next].len() > 1 => {
                        resp(2)
                    }
                    _ => resp(-1),
                };
                oracle.set_response(&answer);
                rust.respond(&answer);
                continue;
            }
            if next == s.responses.len() {
                break;
            }
            oracle.set_response(&s.responses[next]);
            rust.respond(&s.responses[next]);
            next += 1;
        }
    }
    assert_eq!(
        next,
        s.responses.len(),
        "{}: responses were not all consumed",
        s.name
    );
    assert!(
        !seen.contains(&0x01),
        "{}: the oracle answered a response with MSG_RETRY (a scenario response is invalid)",
        s.name
    );
    for m in s.expect {
        assert!(
            seen.contains(m),
            "{}: the oracle never produced message {m:#x} (saw {seen:02x?})",
            s.name
        );
    }
    stat_events
}

/// Response marker handled by `run_full`: pass chain windows automatically until the next idle prompt.
pub const AUTO_PASS: [u8; 1] = [0xff];

pub fn resp(v: i32) -> Vec<u8> {
    v.to_le_bytes().to_vec()
}
