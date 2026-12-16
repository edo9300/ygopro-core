//! Phase 9 differential run over real card scripts: each card is put in hand with filler monsters on the
//! field and in the decks, a seeded random player drives both cores in lockstep, and every `process` call
//! must give the same status, message bytes and log lines. A worklist generator, so the test is ignored.
//!
//! `DIFF_ALL=<card type mask>` (2 Normal Spell, 4 Normal Trap, 0x21 Effect Monster...) runs every card whose type
//! is exactly the mask, up to `DIFF_LIMIT` (default 100) after `DIFF_SKIP`; `DIFF_CODES=1,2` runs those codes.
//! `DIFF_SEEDS` (default 3) seeds per card, `DIFF_RESPONSES` (default 60) responses per run.

use ocg_harness::corpus::Corpus;
use ocg_harness::driver::Responder;
use ocg_harness::oracle::{OracleLib, Status as OStatus};
use ocg_harness::prompt::{self, Prompt};
use ocg_harness::rust_core::{CorpusHost, RecordingHost};
use ocgcore::api::{Duel, NewCard, PlayerConfig};
use ocgcore::types::{Location, Player, Position};
use ocgcore::Status as RStatus;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn env_num(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

/// Biased towards using the card: activates when offered, chains half of the time.
fn answer(r: &mut Responder, pick: &mut Responder, p: &Prompt) -> Vec<u8> {
    match *p {
        Prompt::Idle { activate, .. } if activate > 0 && pick.below(3) != 0 => {
            prompt::command_response(5, pick.below(activate))
        }
        Prompt::Idle { sset, .. } if sset > 0 && pick.below(2) == 0 => {
            prompt::command_response(4, pick.below(sset))
        }
        Prompt::Idle { spsummon, .. } if spsummon > 0 && pick.below(2) == 0 => {
            prompt::command_response(1, pick.below(spsummon))
        }
        Prompt::Idle { reposition, .. } if reposition > 0 && pick.below(4) == 0 => {
            prompt::command_response(2, pick.below(reposition))
        }
        Prompt::Chain {
            forced, options, ..
        } if options > 0 && (forced || pick.below(2) == 0) => i32::try_from(pick.below(options))
            .unwrap()
            .to_le_bytes()
            .to_vec(),
        _ => r.answer(p),
    }
}

/// One card, one seed. `Ok(frames_seen)` when both cores agreed to the end of the run.
pub fn run_card(
    lib: &OracleLib,
    base: &Corpus,
    code: u32,
    seed: u64,
    max_responses: usize,
) -> Result<usize, String> {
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
    let filler = monsters[1];
    let text = base.script(&format!("c{code}.lua")).ok_or("no script")?;
    let mut text = String::from_utf8_lossy(&text).into_owned();
    // DIFF_SCRIPT_FILE=<path>: that Lua source replaces the card's script (synthetic scenarios for a real card's data)
    if let Some(path) = std::env::var_os("DIFF_SCRIPT_FILE") {
        text = std::fs::read_to_string(path).map_err(|e| format!("DIFF_SCRIPT_FILE: {e}"))?;
    }
    let mut corpus = base
        .clone()
        .with_card_scripts_hidden()
        .with_script(&format!("c{code}.lua"), &text);
    // DIFF_OPP=<code>: that card, with its script, is also Set in the opponent's Spell/Trap Zone, so that a
    // chain started by `code` can be answered (Counter Traps, quick effects).
    let opp: Option<u32> = std::env::var("DIFF_OPP").ok().and_then(|v| v.parse().ok());
    if let Some(o) = opp {
        let t = base
            .script(&format!("c{o}.lua"))
            .ok_or("no script for DIFF_OPP")?;
        corpus = corpus.with_script(&format!("c{o}.lua"), &String::from_utf8_lossy(&t));
    }
    let duel_seed = [seed, 2, 3, 4];
    // DIFF_PZONE=1 turns the Pendulum Zones on (DUEL_PZONE)
    let duel_flags: u64 = 0x100_0000
        | if std::env::var("DIFF_PZONE").is_ok() {
            0x800
        } else {
            0
        };
    let (status, duel) =
        lib.create_duel_with(&corpus, duel_seed, duel_flags as _, [(8000, 0, 1); 2]);
    if status != 0 {
        return Err("oracle duel creation failed".into());
    }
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
    .flags(duel_flags)
    .player(Player::One, cfg)
    .player(Player::Two, cfg)
    .build()
    .unwrap();
    for name in ["constant.lua", "utility.lua"] {
        if !(oracle.load_script(name) && rust.load_script(name, &corpus.script(name).unwrap())) {
            return Err("startup scripts failed".into());
        }
    }
    let mut cards: Vec<(u8, u32, u32, u32, u32)> = vec![
        (0, code, 0x02, 0, 0x8),
        (0, filler, 0x04, 0, 0x1),
        (1, filler, 0x04, 0, 0x1),
    ];
    if let Some(o) = opp {
        cards.push((1, o, 0x08, 0, 0x8));
    }
    for team in 0..2u8 {
        for _ in 0..10 {
            cards.push((team, filler, 0x01, 0, 0x8));
        }
    }
    for (team, code, loc, seq, pos) in cards {
        oracle.new_card(team, code, team, loc, seq, pos);
        let t = Player::from_id(team).unwrap();
        let Ok(_) = rust.new_card(NewCard {
            team: t,
            duelist: 0,
            controller: t,
            code,
            location: Location::from_bits_truncate(loc as u8),
            sequence: seq,
            position: Position::from_bits_truncate(pos as u8),
        }) else {
            return Err("rust new_card failed".into());
        };
    }
    oracle.start();
    rust.start();
    let (mut responder, mut pick) = (Responder::new(seed), Responder::new(seed ^ 0xABCD));
    let fuzz = std::env::var_os("DIFF_FUZZ").is_some();
    let mut pending: Vec<u8> = Vec::new();
    let mut responses = 0;
    let mut frames_seen = std::collections::BTreeSet::new();
    for call in 0..2000 {
        let os = oracle.process();
        let rs = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rust.process())) {
            Ok(s) => s,
            Err(e) => {
                return Err(format!(
                    "rust panicked: {}",
                    e.downcast_ref::<String>()
                        .cloned()
                        .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                        .unwrap_or_default()
                ))
            }
        };
        let (ob, rb) = (oracle.messages(), rust.take_messages());
        if std::env::var_os("DIFF_TRACE").is_some() {
            let ids = |b: &[u8]| {
                ocgcore::wire::frames(b)
                    .map(|f| f.iter().map(|x| x[0]).collect::<Vec<_>>())
                    .unwrap_or_default()
            };
            eprintln!(
                "call {call}: oracle {:02x?} rust {:02x?}",
                ids(&ob),
                ids(&rb)
            );
        }
        if ob != rb {
            let at = ob
                .iter()
                .zip(&rb)
                .position(|(a, b)| a != b)
                .unwrap_or(ob.len().min(rb.len()));
            let ids = |b: &[u8]| {
                ocgcore::wire::frames(b)
                    .map(|f| f.iter().map(|x| x[0]).collect::<Vec<_>>())
                    .unwrap_or_default()
            };
            if let Some(path) = std::env::var_os("DIFF_LOG_FILE") {
                let strip = |v: Vec<String>| {
                    v.into_iter()
                        .filter(|l| !l.contains("attempt to call an error function"))
                        .collect::<Vec<_>>()
                };
                let _ = std::fs::write(
                    path,
                    format!(
                        "oracle {:#?}\nrust {:#?}\n",
                        strip(oracle.logs()),
                        strip(log.borrow().clone())
                    ),
                );
            }
            return Err(format!("messages differ (call {call}, byte {at}); oracle frames {:02x?} rust frames {:02x?}{}", ids(&ob), ids(&rb), if std::env::var_os("DIFF_BYTES").is_some() { format!("\n oracle {ob:02x?}\n rust   {rb:02x?}\n oracle logs {:?}\n rust logs {:?}", oracle.logs(), log.borrow()) } else { String::new() }));
        }
        if oracle.logs() != *log.borrow() {
            let (o, r) = (oracle.logs(), log.borrow().clone());
            let first = o
                .iter()
                .zip(&r)
                .position(|(a, b)| a != b)
                .unwrap_or(o.len().min(r.len()));
            return Err(format!("log lines differ at {first}: oracle {:?} rust {:?} (call {call}; rust tail {:?}; oracle tail {:?})", o.get(first), r.get(first), &r[first..r.len().min(first + 3)], &o[o.len().saturating_sub(2)..]));
        }
        let rname = match rs {
            RStatus::End => OStatus::End,
            RStatus::Awaiting => OStatus::Awaiting,
            RStatus::Continue => OStatus::Continue,
        };
        if os != rname {
            return Err(format!(
                "status differs at call {call}: oracle {os:?} rust {rname:?}"
            ));
        }
        let frames = ocgcore::wire::frames(&ob).unwrap();
        for f in &frames {
            frames_seen.insert(f[0]);
            if f[0] == 0x01 && !fuzz {
                return Err("oracle sent MSG_RETRY (harness responder bug)".into());
            }
            if f[0] == 0x05 {
                return Ok(frames_seen.len());
            }
        }
        match os {
            OStatus::End => return Ok(frames_seen.len()),
            OStatus::Continue => {}
            OStatus::Awaiting => {
                if responses >= max_responses {
                    return Ok(frames_seen.len());
                }
                if let Some(f) = frames.iter().rev().find(|f| prompt::is_select(f[0])) {
                    pending = f.to_vec();
                }
                if fuzz && !pending.is_empty() && pick.below(3) == 0 {
                    // DIFF_FUZZ: garbage instead of an answer; both cores must react identically (usually MSG_RETRY)
                    let len = [0u32, 1, 2, 3, 4, 5, 8, 13][pick.below(8) as usize];
                    let resp: Vec<u8> = (0..len).map(|_| pick.below(256) as u8).collect();
                    if std::env::var_os("DIFF_TRACE").is_some() {
                        eprintln!("  fuzz response {resp:02x?} to prompt {:#x}", pending[0]);
                    }
                    oracle.set_response(&resp);
                    rust.respond(&resp);
                    responses += 1;
                    continue;
                }
                if pending.is_empty() {
                    return Err("awaiting without a prompt".into());
                }
                let frame: &[u8] = &pending;
                if frame[0] == 0x0e {
                    // MSG_SELECT_OPTION: player, count, then the options; the answer is an option index
                    let resp = i32::try_from(pick.below(u32::from(frame[2]).max(1)))
                        .unwrap()
                        .to_le_bytes()
                        .to_vec();
                    oracle.set_response(&resp);
                    rust.respond(&resp);
                    responses += 1;
                    continue;
                }
                if frame[0] == 0x8f {
                    // MSG_ANNOUNCE_NUMBER: player, count, then the numbers; the answer is an index
                    let count = u32::from(frame[2]).max(1);
                    let resp = i32::try_from(pick.below(count))
                        .unwrap()
                        .to_le_bytes()
                        .to_vec();
                    oracle.set_response(&resp);
                    rust.respond(&resp);
                    responses += 1;
                    continue;
                }
                if frame[0] == 0x1a {
                    // MSG_SELECT_UNSELECT_CARD: finishable, cancelable, min, max, count of candidates
                    if std::env::var_os("DIFF_TRACE").is_some() {
                        eprintln!("unselect prompt {frame:02x?}");
                    }
                    let (finishable, cancelable) = (frame[2] != 0, frame[3] != 0);
                    let count = u32::from_le_bytes([frame[12], frame[13], frame[14], frame[15]]);
                    let resp = if (finishable || cancelable) && (count == 0 || pick.below(2) == 0) {
                        (-1i32).to_le_bytes().to_vec()
                    } else {
                        [1i32, i32::try_from(pick.below(count.max(1))).unwrap()]
                            .iter()
                            .flat_map(|v| v.to_le_bytes())
                            .collect()
                    };
                    oracle.set_response(&resp);
                    rust.respond(&resp);
                    responses += 1;
                    continue;
                }
                if frame[0] == 0x19 {
                    // MSG_SORT_CARD: keep the order
                    let resp = (-1i32).to_le_bytes().to_vec();
                    oracle.set_response(&resp);
                    rust.respond(&resp);
                    responses += 1;
                    continue;
                }
                if frame[0] == 0x8e {
                    // MSG_ANNOUNCE_CARD: player, count, opcodes; declare the lowest declarable code
                    let n = usize::from(frame[2]);
                    let ops: Vec<u64> = (0..n)
                        .map(|i| {
                            u64::from_le_bytes(frame[3 + 8 * i..11 + 8 * i].try_into().unwrap())
                        })
                        .collect();
                    let mut codes: Vec<u32> = base.codes().collect();
                    codes.sort_unstable();
                    let found = codes.into_iter().find(|c| {
                        base.card(*c).is_some_and(|r| {
                            let d = ocgcore::api::CardData {
                                code: r.code,
                                alias: r.alias,
                                setcodes: r.setcodes.clone(),
                                card_type: r.typ,
                                level: r.level,
                                attribute: r.attribute,
                                race: r.race,
                                attack: r.attack,
                                defense: r.defense,
                                left_scale: r.lscale,
                                right_scale: r.rscale,
                                link_marker: r.link_marker,
                            };
                            ocgcore::api::is_declarable(&d, &ops)
                        })
                    });
                    let resp = found.unwrap_or(0).to_le_bytes().to_vec();
                    oracle.set_response(&resp);
                    rust.respond(&resp);
                    responses += 1;
                    continue;
                }
                if frame[0] == 0x8c || frame[0] == 0x8d {
                    // MSG_ANNOUNCE_RACE (64-bit mask) / MSG_ANNOUNCE_ATTRIB (32-bit): player, count, available; declare the lowest `count` bits
                    let race = frame[0] == 0x8c;
                    let count = frame[2];
                    let avail = if race {
                        u64::from_le_bytes(frame[3..11].try_into().unwrap())
                    } else {
                        u64::from(u32::from_le_bytes(frame[3..7].try_into().unwrap()))
                    };
                    let (mut mask, mut left) = (0u64, count);
                    for bit in 0..64 {
                        if left > 0 && avail & (1 << bit) != 0 {
                            mask |= 1 << bit;
                            left -= 1;
                        }
                    }
                    let resp = if race {
                        mask.to_le_bytes().to_vec()
                    } else {
                        (mask as u32).to_le_bytes().to_vec()
                    };
                    oracle.set_response(&resp);
                    rust.respond(&resp);
                    responses += 1;
                    continue;
                }
                if frame[0] == 0x84 {
                    // MSG_ROCK_PAPER_SCISSORS: a hand 1..=3 as a 32-bit answer, varying with the response count
                    let resp = (1 + (responses as i32 + i32::from(frame[1])) % 3)
                        .to_le_bytes()
                        .to_vec();
                    oracle.set_response(&resp);
                    rust.respond(&resp);
                    responses += 1;
                    continue;
                }
                if frame[0] == 0x17 {
                    // MSG_SELECT_SUM: player, mode (1 when max == 0), acc, min, max, the mandatory cards, the candidates (code, location info, sum parameter)
                    let rd = |o: usize| u32::from_le_bytes(frame[o..o + 4].try_into().unwrap());
                    let (exact_mode, acc, min, max, mcount) = (
                        frame[2] != 0,
                        rd(3) as i32,
                        rd(7) as i32,
                        rd(11) as i32,
                        rd(15) as usize,
                    );
                    let params_at = |base: usize, n: usize| -> Vec<i32> {
                        (0..n).map(|i| rd(base + 18 * i + 14) as i32).collect()
                    };
                    let must = params_at(19, mcount);
                    let ccount = rd(19 + 18 * mcount) as usize;
                    let cands = params_at(23 + 18 * mcount, ccount);
                    // upstream `select_sum_check1`
                    fn check1(oparam: &[i32], index: usize, acc: i32) -> bool {
                        if acc == 0 || index == oparam.len() {
                            return false;
                        }
                        let (o1, o2) = (oparam[index] & 0xffff, oparam[index] >> 16);
                        if index == oparam.len() - 1 {
                            return acc == o1 || acc == o2;
                        }
                        (acc > o1 && check1(oparam, index + 1, acc - o1))
                            || (o2 > 0 && acc > o2 && check1(oparam, index + 1, acc - o2))
                    }
                    let mut valid: Vec<Vec<usize>> = Vec::new();
                    for mask in 1u32..(1 << ccount.min(16)) {
                        let chosen: Vec<usize> = (0..ccount.min(16))
                            .filter(|i| mask & (1 << i) != 0)
                            .collect();
                        let tot = chosen.len() as i32;
                        let oparam: Vec<i32> = must
                            .iter()
                            .copied()
                            .chain(chosen.iter().map(|&i| cands[i]))
                            .collect();
                        let ok = if !exact_mode {
                            let max = max.max(min);
                            tot >= min && tot <= max && check1(&oparam, 0, acc)
                        } else {
                            let (mut sum, mut mx, mut mn) = (0i32, 0i32, i32::MAX);
                            for &op in &oparam {
                                let (o1, o2) = (op & 0xffff, op >> 16);
                                let ms = if o2 != 0 && o2 < o1 { o2 } else { o1 };
                                sum += ms;
                                mx += if o2 > o1 { o2 } else { o1 };
                                mn = mn.min(ms);
                            }
                            !(mx < acc || sum - mn >= acc)
                        };
                        if ok {
                            valid.push(chosen);
                        }
                    }
                    if valid.is_empty() {
                        return Err("harness found no valid MSG_SELECT_SUM answer".into());
                    }
                    let chosen = &valid[pick.below(valid.len() as u32) as usize];
                    let mut resp = vec![2u8, 0, 0, 0];
                    resp.extend((chosen.len() as u32).to_le_bytes());
                    resp.extend(chosen.iter().map(|&i| i as u8));
                    oracle.set_response(&resp);
                    rust.respond(&resp);
                    responses += 1;
                    continue;
                }
                let p = prompt::decode(frame).map_err(|_| "undecodable prompt")?;
                if let Prompt::Other { id } = p {
                    return Err(format!("harness does not answer prompt {id:#x}"));
                }
                let resp = answer(&mut responder, &mut pick, &p);
                if std::env::var_os("DIFF_TRACE").is_some() {
                    eprintln!("  answer {resp:02x?} to {p:?}");
                }
                oracle.set_response(&resp);
                rust.respond(&resp);
                responses += 1;
            }
        }
    }
    Ok(frames_seen.len())
}

#[test]
#[ignore = "probe"]
fn real_cards_diff() {
    std::panic::set_hook(Box::new(|_| {}));
    let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (lib, cs, cdb) = (
        r.join("oracle/build/libocgcore.so"),
        r.join("corpus/CardScripts"),
        r.join("corpus/BabelCDB/cards.cdb"),
    );
    let base = Corpus::load(
        &[&cdb],
        vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
    )
    .unwrap();
    let lib = OracleLib::load(&lib).unwrap();
    let codes: Vec<u32> = if let Ok(list) = std::env::var("DIFF_CODES") {
        list.split(',').filter_map(|s| s.parse().ok()).collect()
    } else {
        let mask: u32 = std::env::var("DIFF_ALL")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(2);
        let mut v: Vec<u32> = base
            .codes()
            .filter(|x| {
                *x > 100_000
                    && base.card(*x).is_some_and(|r| r.typ == mask)
                    && base.script(&format!("c{x}.lua")).is_some()
            })
            .collect();
        v.sort_unstable();
        v.into_iter()
            .skip(env_num("DIFF_SKIP", 0))
            .take(env_num("DIFF_LIMIT", 100))
            .collect()
    };
    let seeds = env_num("DIFF_SEEDS", 3);
    let max = env_num("DIFF_RESPONSES", 60);
    let mut histogram: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for code in codes {
        for seed in 0..seeds as u64 {
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_card(&lib, &base, code, seed + 1, max)
            }));
            let verdict = match run {
                Ok(Ok(_)) => "agree".to_owned(),
                Ok(Err(e)) => e
                    .chars()
                    .take(if std::env::var_os("DIFF_BYTES").is_some() {
                        20_000
                    } else {
                        900
                    })
                    .collect(),
                Err(e) => format!(
                    "harness/oracle panicked: {}",
                    e.downcast_ref::<String>()
                        .cloned()
                        .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                        .unwrap_or_default()
                )
                .chars()
                .take(300)
                .collect(),
            };
            histogram.entry(verdict).or_default().push(code);
        }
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
