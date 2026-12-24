use ocg_harness::corpus::Corpus;
use ocg_harness::driver::Responder;
use ocg_harness::prompt::{self, Prompt};
use ocgcore::api::{CardData, Duel, Host, NewCard, PlayerConfig};
use ocgcore::types::{Location, Player, Position};
use ocgcore::Status;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

type Scripts = std::rc::Rc<HashMap<String, Option<Vec<u8>>>>;
struct MemHost {
    corpus: Corpus,
    scripts: Scripts,
    hide_cards: bool,
    logs: usize,
    lastlog: String,
}
impl Host for MemHost {
    fn card_data(&mut self, code: u32) -> Option<CardData> {
        self.corpus.card(code).map(CardData::from)
    }
    fn load_script(&mut self, name: &str) -> Option<Cow<'_, [u8]>> {
        let n = name.strip_prefix("./script/").unwrap_or(name);
        if self.hide_cards
            && n.starts_with('c')
            && n[1..].chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            return None;
        }
        match self.scripts.get(n) {
            Some(Some(v)) => Some(Cow::Borrowed(v.as_slice())),
            Some(None) => None,
            None => self.corpus.script(name).map(Cow::Owned),
        }
    }
    fn log(&mut self, _k: ocgcore::api::LogKind, m: &str) {
        self.logs += 1;
        LOGS.with(|l| l.set(l.get() + 1));
        if std::env::var_os("SHOWLOG").is_some() {
            eprintln!("LOG {m}");
        }
        self.lastlog = m.to_owned();
    }
}

extern "C" {
    fn clock_gettime(clk: i32, ts: *mut [i64; 2]) -> i32;
}
#[derive(Clone, Copy)]
struct Cpu(Duration);
impl Cpu {
    fn now() -> Self {
        let mut ts = [0i64; 2];
        unsafe { clock_gettime(3, &mut ts) };
        Cpu(Duration::new(ts[0] as u64, ts[1] as u32))
    }
    fn elapsed(&self) -> Duration {
        Cpu::now().0 - self.0
    }
}
fn env_num(name: &str, d: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(d)
}

fn answer(
    r: &mut Responder,
    pick: &mut Responder,
    frame: &[u8],
    active: bool,
) -> Result<Vec<u8>, String> {
    let i32r = |v: i32| v.to_le_bytes().to_vec();
    match frame[0] {
        0x0e | 0x8f => return Ok(i32r(pick.below(u32::from(frame[2]).max(1)) as i32)),
        0x1a => {
            let (fin, can) = (frame[2] != 0, frame[3] != 0);
            let count = u32::from_le_bytes([frame[12], frame[13], frame[14], frame[15]]);
            return Ok(if (fin || can) && (count == 0 || pick.below(2) == 0) {
                i32r(-1)
            } else {
                [1i32, pick.below(count.max(1)) as i32]
                    .iter()
                    .flat_map(|v| v.to_le_bytes())
                    .collect()
            });
        }
        0x19 | 0x15 => return Ok(i32r(-1)),
        0x84 => return Ok(i32r(1 + pick.below(3) as i32)),
        _ => {}
    }
    let p = prompt::decode(frame).map_err(|_| "undecodable".to_string())?;
    Ok(match p {
        Prompt::Other { id } => return Err(format!("unhandled prompt {id:#x}")),
        Prompt::Idle { activate, .. } if active && activate > 0 && pick.below(3) != 0 => {
            prompt::command_response(5, pick.below(activate))
        }
        Prompt::Idle { sset, .. } if active && sset > 0 && pick.below(2) == 0 => {
            prompt::command_response(4, pick.below(sset))
        }
        Prompt::Idle { spsummon, .. } if active && spsummon > 0 && pick.below(2) == 0 => {
            prompt::command_response(1, pick.below(spsummon))
        }
        Prompt::Battle { activate, .. } if active && activate > 0 && pick.below(3) == 0 => {
            prompt::command_response(0, pick.below(activate))
        }
        Prompt::Chain {
            forced, options, ..
        } if active && options > 0 && (forced || pick.below(2) == 0) => {
            i32r(pick.below(options) as i32)
        }
        _ => r.answer(&p),
    })
}

#[derive(Default, Clone)]
struct Stats {
    duels: usize,
    won: usize,
    capped: usize,
    failed: usize,
    responses: usize,
    process_calls: usize,
    bytes: usize,
    setup: Duration,
    play: Duration,
    proc_time: Duration,
    max_proc: Duration,
    fails: BTreeMap<String, usize>,
    turns: usize,
}

/// A random answer that is legal for `shape`, or `None` when the shape cannot be satisfied.
fn typed_answer(
    r: &mut Responder,
    request: &ocgcore::protocol::Request,
    corpus: &Corpus,
) -> Option<ocgcore::protocol::Response> {
    let shape = &request.shape;
    use ocgcore::protocol::{Response as R, RpsHand, Shape as S};
    let below = |r: &mut Responder, n: usize| r.below(n as u32) as usize;
    Some(match shape {
        S::Idle {
            counts,
            to_battle,
            to_end,
            shuffle,
        } => {
            let mut opts: Vec<R> = Vec::new();
            for (k, &n) in counts.iter().enumerate() {
                for i in 0..n {
                    opts.push(match k {
                        0 => R::Summon(i),
                        1 => R::SpecialSummon(i),
                        2 => R::Reposition(i),
                        3 => R::MonsterSet(i),
                        4 => R::SpellSet(i),
                        _ => R::Activate(i),
                    });
                }
            }
            if *to_battle {
                opts.push(R::ToBattle);
            }
            if *to_end {
                opts.push(R::ToEnd);
            }
            if *shuffle {
                opts.push(R::Shuffle);
            }
            if opts.is_empty() {
                return None;
            }
            let n = opts.len();
            opts.swap_remove(below(r, n))
        }
        S::Battle {
            activate,
            attack,
            to_main2,
            to_end,
        } => {
            let mut opts: Vec<R> = (0..*activate)
                .map(R::Activate)
                .chain((0..*attack).map(R::Attack))
                .collect();
            if *to_main2 {
                opts.push(R::ToMain2);
            }
            if *to_end {
                opts.push(R::ToEnd);
            }
            if opts.is_empty() {
                return None;
            }
            let n = opts.len();
            opts.swap_remove(below(r, n))
        }
        S::Chain { options, forced } => {
            let n = if *forced { *options } else { *options + 1 };
            if n == 0 {
                return None;
            }
            let i = below(r, n);
            if i == *options {
                R::Pass
            } else {
                R::Index(i)
            }
        }
        S::YesNo => R::Bool(r.below(2) == 1),
        S::Choice { n } => {
            if *n == 0 {
                return None;
            }
            R::Index(below(r, *n))
        }
        S::Cards {
            n,
            min,
            max,
            cancelable,
            worth,
        } => {
            let mut idx: Vec<usize> = (0..*n).collect();
            for i in (1..idx.len()).rev() {
                let j = below(r, i + 1);
                idx.swap(i, j);
            }
            let mut sel = Vec::new();
            if worth.is_empty() {
                let hi = (*max as usize).min(*n);
                let lo = (*min as usize).min(hi);
                let k = lo + below(r, hi - lo + 1);
                sel = idx[..k].to_vec();
                if sel.len() < *min as usize {
                    return if *cancelable { Some(R::Cancel) } else { None };
                }
            } else {
                let mut total = 0;
                for &i in &idx {
                    if total >= *min {
                        break;
                    }
                    if sel.len() as u32 >= *max {
                        break;
                    }
                    sel.push(i);
                    total += worth[i];
                }
                if total < *min {
                    return if *cancelable { Some(R::Cancel) } else { None };
                }
            }
            if *cancelable && r.below(8) == 0 {
                R::Cancel
            } else {
                R::Cards(sel)
            }
        }
        S::Unselect {
            selectable,
            selected,
            finishable,
            cancelable,
        } => {
            if *finishable && (*selectable == 0 || r.below(3) == 0) {
                R::Finish
            } else if *selectable > 0 {
                R::Pick(below(r, *selectable))
            } else if *finishable || *cancelable {
                R::Finish
            } else {
                let _ = selected;
                return None;
            }
        }
        S::Zones { count, available } => {
            if available.len() < *count {
                return None;
            }
            let mut v = available.clone();
            for i in (1..v.len()).rev() {
                let j = below(r, i + 1);
                v.swap(i, j);
            }
            v.truncate(*count);
            R::Zones(v)
        }
        S::Position { positions } => {
            let bits: Vec<u32> = (0..32)
                .map(|b| 1u32 << b)
                .filter(|b| positions & b != 0)
                .collect();
            if bits.is_empty() {
                return None;
            }
            R::Position(bits[below(r, bits.len())])
        }
        S::Counters { holders, total } => {
            let mut per = vec![0u16; holders.len()];
            let mut left = *total;
            while left > 0 {
                let mut moved = false;
                for (i, h) in holders.iter().enumerate() {
                    if left > 0 && per[i] < *h && r.below(2) == 0 {
                        per[i] += 1;
                        left -= 1;
                        moved = true;
                    }
                }
                if !moved && holders.iter().zip(&per).all(|(h, p)| p >= h) {
                    return None;
                }
            }
            R::Counters(per)
        }
        S::Order { n } => {
            if r.below(2) == 0 {
                R::KeepOrder
            } else {
                let mut v: Vec<usize> = (0..*n).collect();
                for i in (1..v.len()).rev() {
                    let j = below(r, i + 1);
                    v.swap(i, j);
                }
                R::Order(v)
            }
        }
        S::Mask {
            count, available, ..
        } => {
            let bits: Vec<u64> = (0..64)
                .map(|b| 1u64 << b)
                .filter(|b| available & b != 0)
                .collect();
            if (bits.len() as u32) < *count {
                return None;
            }
            let mut b = bits;
            for i in (1..b.len()).rev() {
                let j = below(r, i + 1);
                b.swap(i, j);
            }
            R::Mask(b[..*count as usize].iter().fold(0, |m, x| m | x))
        }
        S::Sum { params, .. } => {
            let n = params.len();
            let mut found: Vec<Vec<usize>> = Vec::new();
            if n <= 14 {
                for m in 0u32..(1 << n) {
                    let sel: Vec<usize> = (0..n).filter(|i| m >> i & 1 == 1).collect();
                    if request.encode(&R::Cards(sel.clone())).is_ok() {
                        found.push(sel);
                    }
                }
            } else {
                for _ in 0..2000 {
                    let k = 1 + below(r, 6);
                    let mut sel: Vec<usize> = Vec::new();
                    while sel.len() < k {
                        let i = below(r, n);
                        if !sel.contains(&i) {
                            sel.push(i);
                        }
                    }
                    if request.encode(&R::Cards(sel.clone())).is_ok() {
                        found.push(sel);
                        break;
                    }
                }
            }
            if found.is_empty() {
                return None;
            }
            let k = below(r, found.len());
            R::Cards(found.swap_remove(k))
        }
        S::Code => {
            let ocgcore::message::Message::AnnounceCard { options, .. } = &request.message else {
                return None;
            };
            let codes: Vec<u32> = corpus.codes().collect();
            (0..4000).find_map(|_| {
                let code = codes[below(r, codes.len())];
                corpus
                    .card(code)
                    .map(ocgcore::api::CardData::from)
                    .filter(|cd| ocgcore::protocol::is_declarable(cd, &options.0))
                    .map(|_| R::Code(code))
            })?
        }
        S::Hand => R::Hand([RpsHand::Scissors, RpsHand::Rock, RpsHand::Paper][below(r, 3)]),
    })
}

const SNAP_STEPS: usize = 60;
thread_local! { static SNAPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

fn run_duel(
    corpus: &Corpus,
    scripts: &Scripts,
    hide: bool,
    decks: [&[u32]; 2],
    extra: [&[u32]; 2],
    seed: u64,
    cap: usize,
    st: &mut Stats,
) {
    let cfg = PlayerConfig {
        life_points: 8000,
        starting_draw: 5,
        draw_per_turn: 1,
    };
    TRANSCRIPT.with(|h| h.set(0xcbf2_9ce4_8422_2325));
    place_check::reset();
    let t0 = Cpu::now();
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(bool, usize, usize, usize, Duration, Duration, Duration, usize), String> {
        let host = MemHost { corpus: corpus.clone(), scripts: scripts.clone(), hide_cards: hide, logs: 0, lastlog: String::new() };
        let mut d = Duel::builder(host).seed([seed, 2, 3, 4]).flags(0x100_0000 | 0x800).player(Player::One, cfg).player(Player::Two, cfg).build().map_err(|e| format!("{e:?}"))?;
        let t_build = t0.elapsed();
        for n in ["constant.lua", "utility.lua"] { if !d.load_script(n, scripts[n].as_ref().unwrap()) { return Err(format!("startup {n}")); } }
        let t_boot = t0.elapsed();
        let mut sh = Responder::new(seed ^ 0x5eed);
        for team in 0..2u8 {
            let t = Player::from_id(team).unwrap();
            let mut deck = decks[team as usize].to_vec();
            for i in (1..deck.len()).rev() { let j = sh.below(i as u32 + 1) as usize; deck.swap(i, j); }
            for code in deck { d.new_card(NewCard { team: t, duelist: 0, controller: t, code, location: Location::DECK, sequence: 0, position: Position::FACEDOWN_DEFENSE }).map_err(|e| format!("{e:?}"))?; }
            for &code in extra[team as usize] { d.new_card(NewCard { team: t, duelist: 0, controller: t, code, location: Location::EXTRA, sequence: 0, position: Position::FACEDOWN_DEFENSE }).map_err(|e| format!("{e:?}"))?; }
        }
        let t_cards = t0.elapsed();
        d.start();
        let setup = t0.elapsed();
        if std::env::var_os("PHASES").is_some() { eprintln!("phases: build {:.2} ms, utility {:.2} ms, cards {:.2} ms, start {:.2} ms", t_build.as_secs_f64() * 1e3, (t_boot - t_build).as_secs_f64() * 1e3, (t_cards - t_boot).as_secs_f64() * 1e3, (setup - t_cards).as_secs_f64() * 1e3); }
        let (mut r, mut pick) = (Responder::new(seed), Responder::new(seed ^ 0xABCD));
        let (mut responses, mut calls, mut bytes, mut ptime, mut maxp, mut turns) = (0, 0, 0, Duration::ZERO, Duration::ZERO, 0);
        let t1 = Cpu::now();
        let won = if std::env::var_os("TYPED").is_some() {
            use ocgcore::protocol::Progress;
            let mut won = true;
            let mut last_resp: Option<(String, String)> = None;
            let snap_at = std::env::var("SNAP").ok().and_then(|v| v.parse::<usize>().ok()).map(|n| n + (seed as usize * 7) % 97);
            loop {
                if Some(responses) == snap_at {
                    // save/restore check: the record survives a byte round trip, and the restored duel plays on in lockstep
                    let rec = ocgcore::record::DuelRecord::decode(&d.record().encode()).map_err(|e| format!("record decode: {e}"))?;
                    if &rec != d.record() { return Err("record round trip differs".into()); }
                    let host = MemHost { corpus: corpus.clone(), scripts: scripts.clone(), hide_cards: hide, logs: 0, lastlog: String::new() };
                    let mut twin = Duel::restore(&rec, host).map_err(|e| format!("restore: {e}"))?;
                    let (mut ra, mut rb) = (r.clone(), r.clone());
                    for k in 0..SNAP_STEPS {
                        let (pa, pb) = (d.next().map_err(|e| e.to_string())?, twin.next().map_err(|e| e.to_string())?);
                        if pa != pb { return Err(format!("restored duel diverged {k} steps after the restore")); }
                        let Progress::Prompt { request, .. } = pa else { break };
                        let (xa, xb) = (typed_answer(&mut ra, &request, corpus), typed_answer(&mut rb, &request, corpus));
                        if xa != xb { return Err("answers differ".into()); }
                        let Some(x) = xa else { break };
                        d.answer(&x).map_err(|e| e.to_string())?; twin.answer(&x).map_err(|e| e.to_string())?;
                    }
                    if d.record() != twin.record() { return Err("records differ after lockstep".into()); }
                    SNAPS.with(|c| c.set(c.get() + 1));
                }
                let tp = Instant::now();
                let p = d.next().map_err(|e| format!("{e}"))?;
                let e = tp.elapsed(); ptime += e; maxp = maxp.max(e); calls += 1;
                match p {
                    Progress::Finished { events } => { turns += events.iter().filter(|m| matches!(m, ocgcore::message::Message::NewTurn { .. })).count(); break; }
                    Progress::Prompt { events, request } => {
                        if events.iter().any(|m| matches!(m, ocgcore::message::Message::Retry)) { return Err(format!("MSG_RETRY after {:?}", std::mem::take(&mut last_resp))); }
                        turns += events.iter().filter(|m| matches!(m, ocgcore::message::Message::NewTurn { .. })).count();
                        if responses >= cap { won = false; break; }
                        let Some(resp) = typed_answer(&mut r, &request, corpus) else { return Err(format!("no legal answer for {:?}", request.shape)); };
                        d.answer(&resp).map_err(|e| format!("typed answer rejected: {e}: {resp:?} for {:?}", request.shape))?;
                        last_resp = Some((format!("{:?}", request.message).chars().take(300).collect::<String>(), format!("{resp:?}")));
                        responses += 1;
                    }
                }
            }
            won
        } else { loop {
            let tp = Instant::now();
            let status = d.process();
            let e = tp.elapsed(); ptime += e; maxp = maxp.max(e);
            calls += 1;
            let out = d.take_messages();
            mix(&[status as u8]);
            mix(&out);
            bytes += out.len();
            let frames = ocgcore::wire::frames(&out).map_err(|_| "frames".to_string())?;
            turns += frames.iter().filter(|f| f[0] == 40).count();
            if std::env::var_os("PLACEQ").is_some() { place_check::see(&frames); }
            if frames.iter().any(|f| f[0] == 0x01) { return Err("MSG_RETRY".into()); }
            if frames.iter().any(|f| f[0] == 0x05) { break true; }
            match status {
                Status::End => break true,
                Status::Continue => {}
                Status::Awaiting => {
                    if responses >= cap { break false; }
                    let frame = frames.iter().rev().find(|f| prompt::is_select(f[0])).ok_or("awaiting without prompt")?;
                    let placeq = std::env::var_os("PLACEQ").is_some();
                    if placeq { place_check::before(&mut d, frame); }
                    let resp = answer(&mut r, &mut pick, frame, !hide)?;
                    if placeq { place_check::after(frame, &resp); }
                    mix(&resp);
                    d.respond(&resp);
                    responses += 1;
                }
            }
        } };
        Ok((won, responses, calls, bytes, setup, t1.elapsed(), ptime, turns)).map(|mut x| { x.4 = setup; let _ = maxp; MAXP.with(|m| m.set(maxp)); x })
    }));
    st.duels += 1;
    let fail = match res {
        Ok(Ok((won, responses, calls, bytes, setup, play, ptime, turns))) => {
            if won {
                st.won += 1
            } else {
                st.capped += 1
            }
            st.responses += responses;
            st.process_calls += calls;
            st.bytes += bytes;
            st.setup += setup;
            st.play += play;
            st.proc_time += ptime;
            st.turns += turns;
            st.max_proc = st.max_proc.max(MAXP.with(|m| m.get()));
            return;
        }
        Ok(Err(e)) => e,
        Err(e) => e
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default(),
    };
    st.failed += 1;
    let key: String = fail.chars().take(env_num("FAILW", 110)).collect();
    *st.fails.entry(key).or_default() += 1;
}
/// FNV-1a over everything the host sees (status, messages, responses) of the current duel.
fn mix(bytes: &[u8]) {
    TRANSCRIPT.with(|h| {
        let mut v = h.get();
        for b in bytes {
            v = (v ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
        }
        h.set(v);
    });
}
thread_local! { static TRANSCRIPT: std::cell::Cell<u64> = const { std::cell::Cell::new(0xcbf2_9ce4_8422_2325) }; static LOGS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; static MAXP: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::ZERO) }; }

fn report(name: &str, st: &Stats) {
    let ok = st.won + st.capped;
    println!(
        "== {name}: {} duels: {} finished, {} hit response cap, {} failed",
        st.duels, st.won, st.capped, st.failed
    );
    if std::env::var_os("SNAP").is_some() {
        println!("   save/restore checks passed: {}", SNAPS.with(|c| c.get()));
    }
    if ok > 0 {
        let play = st.play.as_secs_f64();
        println!("   play {:.3}s total => {:.1} duels/s ({:.2} ms/duel); setup {:.2} ms/duel; {:.0} responses/duel, {:.1} turns/duel, {:.0} process() calls/duel, {:.2} us/process() mean, max {:.2} ms; {:.1} kB msgs/duel; {:.1} us/response",
            play, ok as f64 / play, play * 1e3 / ok as f64, st.setup.as_secs_f64() * 1e3 / ok as f64, st.responses as f64 / ok as f64, st.turns as f64 / ok as f64, st.process_calls as f64 / ok as f64,
            st.proc_time.as_secs_f64() * 1e6 / st.process_calls as f64, st.max_proc.as_secs_f64() * 1e3, st.bytes as f64 / ok as f64 / 1e3, play * 1e6 / st.responses.max(1) as f64);
    }
    let mut f: Vec<_> = st.fails.iter().collect();
    f.sort_by_key(|x| std::cmp::Reverse(*x.1));
    for (k, n) in f.iter().take(env_num("FAILN", 12)) {
        println!("   fail x{n}: {k}");
    }
    println!("   host log lines: {}", LOGS.with(|l| l.get()));
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (cs, cdb) = (
        r.join("corpus/CardScripts"),
        r.join("corpus/BabelCDB/cards.cdb"),
    );
    let corpus = Corpus::load(
        &[&cdb],
        vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
    )
    .unwrap();
    let mode = std::env::args().nth(1).unwrap_or_else(|| "vanilla".into());
    let (seeds, cap) = (env_num("SEEDS", 200), env_num("CAP", 3000));
    let mut scripts: Scripts = Scripts::default();
    for e in std::fs::read_dir(&cs).unwrap().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.ends_with(".lua") {
            std::rc::Rc::make_mut(&mut scripts).insert(n, std::fs::read(e.path()).ok());
        }
    }
    let load_card = |scripts: &mut Scripts, code: u32| {
        let n = format!("c{code}.lua");
        let v = corpus.script(&n);
        std::rc::Rc::make_mut(scripts).insert(n, v);
    };
    let mut vanilla: Vec<u32> = corpus
        .codes()
        .filter(|c| {
            corpus
                .card(*c)
                .is_some_and(|r| r.typ == 0x11 && r.level <= 4 && *c > 100_000)
        })
        .collect();
    vanilla.sort_unstable();
    match mode.as_str() {
        "vanilla" => {
            let mut st = Stats::default();
            for seed in 0..seeds as u64 {
                let mut p = Responder::new(seed * 77 + 1);
                let mk = |p: &mut Responder| {
                    (0..40)
                        .map(|_| vanilla[p.below(vanilla.len() as u32) as usize])
                        .collect::<Vec<_>>()
                };
                let (a, b) = (mk(&mut p), mk(&mut p));
                run_duel(
                    &corpus,
                    &scripts,
                    true,
                    [&a, &b],
                    [&[], &[]],
                    seed,
                    cap,
                    &mut st,
                );
            }
            report("vanilla 40-card decks (card scripts hidden)", &st);
        }
        "probe" => {
            // which single cards survive a duel when mixed 3x into a vanilla deck
            let arg = std::env::args().nth(2).unwrap();
            // `probe all`: every card that has a script (the offline support audit; run with TYPED=1 so a refusal is an error value)
            let list: Vec<u32> = if arg == "all" {
                let mut v: Vec<u32> = corpus
                    .codes()
                    .filter(|c| corpus.script(&format!("c{c}.lua")).is_some())
                    .collect();
                v.sort_unstable();
                v
            } else {
                std::fs::read_to_string(arg)
                    .unwrap()
                    .split(|c: char| !c.is_ascii_digit())
                    .filter_map(|s| s.parse().ok())
                    .collect()
            };
            let mut okc = Vec::new();
            for code in list {
                if corpus.card(code).is_none() {
                    println!("{code}: not in cdb");
                    continue;
                }
                load_card(&mut scripts, code);
                let mut st = Stats::default();
                let ext = corpus.card(code).is_some_and(|r| r.typ & 0x4802040 != 0);
                for seed in 0..env_num("PSEEDS", 6) as u64 {
                    let mut a: Vec<u32> = vanilla
                        .iter()
                        .cycle()
                        .skip(seed as usize * 13)
                        .take(31)
                        .copied()
                        .collect();
                    let e: Vec<u32> = if ext {
                        vec![code; 3]
                    } else {
                        a.extend([code; 9]);
                        vec![]
                    };
                    let a2 = a.clone();
                    run_duel(
                        &corpus,
                        &scripts,
                        false,
                        [&a, &a2],
                        [&e, &e],
                        seed,
                        cap,
                        &mut st,
                    );
                }
                let why = st
                    .fails
                    .iter()
                    .max_by_key(|x| x.1)
                    .map(|x| x.0.clone())
                    .unwrap_or_default();
                println!("{code}: ok {}/{} {}", st.won + st.capped, st.duels, why);
                if st.failed == 0 {
                    okc.push(code);
                }
            }
            println!(
                "OK: {}",
                okc.iter()
                    .map(|c| c.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            );
        }
        "golden" => {
            // golden transcripts: `golden write|check`. One line per (deck, seed): outcome and the FNV hash of everything the
            // host saw. A refactor that changes behaviour changes a hash; `check` lists the differences and exits 1.
            let write = std::env::args().nth(2).as_deref() == Some("write");
            let file = r.join("crates/ocg-harness/golden/transcripts.txt");
            let dir = r.join("crates/ocg-harness/golden/decks");
            let parse = |p: &std::path::Path| {
                let t = std::fs::read_to_string(p).unwrap();
                let (m, e) = t.split_once("extra:").unwrap_or((&t, ""));
                let f = |s: &str| {
                    s.split(|c: char| !c.is_ascii_digit())
                        .filter_map(|s| s.parse::<u32>().ok())
                        .collect::<Vec<_>>()
                };
                (f(m), f(e))
            };
            let mut names: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .collect();
            names.sort();
            let mut lines = Vec::new();
            let seeds = env_num("SEEDS", 6) as u64;
            for path in &names {
                let deck = parse(path);
                for c in deck.0.iter().chain(&deck.1) {
                    load_card(&mut scripts, *c);
                }
                for seed in 0..seeds {
                    let mut st = Stats::default();
                    run_duel(
                        &corpus,
                        &scripts,
                        false,
                        [&deck.0, &deck.0],
                        [&deck.1, &deck.1],
                        seed,
                        cap,
                        &mut st,
                    );
                    let outcome = if st.failed > 0 {
                        format!(
                            "fail:{}",
                            st.fails
                                .keys()
                                .next()
                                .cloned()
                                .unwrap_or_default()
                                .replace(' ', "_")
                        )
                    } else if st.won > 0 {
                        "won".into()
                    } else {
                        "capped".into()
                    };
                    lines.push(format!(
                        "{} {seed} {outcome} {:016x}",
                        path.file_stem().unwrap().to_string_lossy(),
                        TRANSCRIPT.with(std::cell::Cell::get)
                    ));
                }
            }
            for seed in 0..seeds {
                let mut p = Responder::new(seed * 77 + 1);
                let mk = |p: &mut Responder| {
                    (0..40)
                        .map(|_| vanilla[p.below(vanilla.len() as u32) as usize])
                        .collect::<Vec<_>>()
                };
                let (a, b) = (mk(&mut p), mk(&mut p));
                let mut st = Stats::default();
                run_duel(
                    &corpus,
                    &scripts,
                    true,
                    [&a, &b],
                    [&[], &[]],
                    seed,
                    cap,
                    &mut st,
                );
                let outcome = if st.failed > 0 {
                    "fail".to_string()
                } else if st.won > 0 {
                    "won".into()
                } else {
                    "capped".into()
                };
                lines.push(format!(
                    "vanilla {seed} {outcome} {:016x}",
                    TRANSCRIPT.with(std::cell::Cell::get)
                ));
            }
            let text = lines.join("\n") + "\n";
            if std::env::var_os("PLACEQ").is_some() {
                place_check::report();
            }
            if write {
                std::fs::write(&file, &text).unwrap();
                println!("wrote {} transcripts to {}", lines.len(), file.display());
            } else {
                let old = std::fs::read_to_string(&file)
                    .expect("no golden file: run `duelbench golden write` first");
                let (o, n): (Vec<_>, Vec<_>) = (old.lines().collect(), text.lines().collect());
                let diffs: Vec<_> = o.iter().zip(&n).filter(|(a, b)| a != b).collect();
                if o.len() != n.len() || !diffs.is_empty() {
                    for (a, b) in diffs.iter().take(20) {
                        println!("- {a}\n+ {b}");
                    }
                    println!(
                        "golden check FAILED: {} of {} transcripts differ",
                        diffs.len(),
                        o.len()
                    );
                    std::process::exit(1);
                }
                println!("golden check ok: {} transcripts identical", n.len());
            }
        }
        "deck" => {
            // deck file: main codes (with repeats); optional line "extra: ..." ; DECKB for the second player
            let parse = |p: &str| {
                let t = std::fs::read_to_string(p).unwrap();
                let (m, e) = t.split_once("extra:").unwrap_or((&t, ""));
                let f = |s: &str| {
                    s.split(|c: char| !c.is_ascii_digit())
                        .filter_map(|s| s.parse::<u32>().ok())
                        .collect::<Vec<_>>()
                };
                (f(m), f(e))
            };
            let a = parse(&std::env::args().nth(2).unwrap());
            let b = std::env::args()
                .nth(3)
                .map(|p| parse(&p))
                .unwrap_or_else(|| a.clone());
            for c in a.0.iter().chain(&a.1).chain(&b.0).chain(&b.1) {
                load_card(&mut scripts, *c);
            }
            let mut st = Stats::default();
            let reps = env_num("REPS", 1);
            for _ in 0..reps {
                for seed in 0..seeds as u64 {
                    run_duel(
                        &corpus,
                        &scripts,
                        false,
                        [&a.0, &b.0],
                        [&a.1, &b.1],
                        seed,
                        cap,
                        &mut st,
                    );
                }
            }
            report(
                &format!("scripted deck {} main / {} extra", a.0.len(), a.1.len()),
                &st,
            );
        }
        _ => panic!("mode"),
    }
}

/// `PLACEQ=1`: the hand place query (`Duel::query_hand_place`, md A17) checked against the duel. At every idle prompt
/// every hand command of the idle lists is queried; after the chosen command, the next `MSG_SELECT_PLACE` whose
/// `HINT_SELECTMSG` names the command's card (before the next idle prompt) is compared with the query's answer.
mod place_check {
    use ocgcore::api::{Duel, HandPlace, HandPlaceKind};
    use std::cell::RefCell;
    use std::collections::{BTreeMap, HashMap};

    #[derive(Default)]
    struct State {
        /// Answers of the current idle or battle prompt: response -> (outcome key, card code, answer).
        asked: HashMap<i32, (u32, u32, Option<HandPlace>)>,
        /// The chosen command waiting for its place prompt.
        pending: Option<(u32, u32, Option<HandPlace>)>,
        /// The card of the last `HINT_SELECTMSG` (the place step names its card with one).
        hint: Option<u32>,
        /// (command kind, outcome) -> count over the whole run.
        counts: BTreeMap<(u32, &'static str), usize>,
    }
    thread_local! { static ST: RefCell<State> = RefCell::new(State::default()); }

    pub fn reset() {
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.asked.clear();
            s.pending = None;
        });
    }

    fn u32_at(f: &[u8], at: usize) -> u32 {
        u32::from_le_bytes([f[at], f[at + 1], f[at + 2], f[at + 3]])
    }

    /// The (kind, index, code, location) of every command of an `MSG_SELECT_IDLECMD` frame (kinds 0, 1, 3, 4, 5).
    fn idle_commands(f: &[u8]) -> Vec<(u32, u32, u32, u8)> {
        let mut out = Vec::new();
        let mut at = 2;
        for kind in [0u32, 1, 2, 3, 4, 5] {
            let n = u32_at(f, at);
            at += 4;
            for i in 0..n {
                let code = u32_at(f, at);
                let loc = f[at + 5];
                at += match kind {
                    2 => 7,
                    5 => 19,
                    _ => 10,
                };
                if kind != 2 {
                    out.push((kind, i, code, loc));
                }
            }
        }
        out
    }

    /// The outcome key of a Battle Phase activation (its response kind, 0, is the idle Normal Summon's).
    const BATTLE_ACTIVATE: u32 = 100;
    /// The outcome key of an Extra Deck card's Special Summon.
    const EXTRA_SPSUMMON: u32 = 101;

    /// The (index, code, location) of every activation of an `MSG_SELECT_BATTLECMD` frame.
    fn battle_activations(f: &[u8]) -> Vec<(u32, u32, u8)> {
        (0..u32_at(f, 2))
            .map(|i| {
                let at = 6 + 19 * i as usize;
                (i, u32_at(f, at), f[at + 5])
            })
            .collect()
    }

    fn settle(s: &mut State, seen: Option<u32>) {
        let Some((kind, _code, ans)) = s.pending.take() else {
            return;
        };
        let outcome = match (ans, seen) {
            (None, None) => "none, no prompt",
            (None, Some(_)) => "none, prompted",
            (Some(a), None) => match a.kind {
                HandPlaceKind::Fixed => "fixed, no prompt",
                _ => "answered, no prompt",
            },
            (Some(a), Some(f)) => match a.kind {
                HandPlaceKind::Exact if a.flag == f => "exact, equal",
                HandPlaceKind::Exact => "exact, DIFFERENT",
                HandPlaceKind::Fixed => "fixed, PROMPTED",
                HandPlaceKind::Superset if a.flag & !f == 0 => "superset, contains",
                HandPlaceKind::Superset => "superset, MISSING A ZONE",
                HandPlaceKind::Current if a.flag == f => "current, equal",
                HandPlaceKind::Current => "current, different",
            },
        };
        *s.counts.entry((kind, outcome)).or_default() += 1;
    }

    /// Every message batch: remembers the card of the last `HINT_SELECTMSG`.
    pub fn see(frames: &[&[u8]]) {
        ST.with(|s| {
            let mut s = s.borrow_mut();
            for h in frames {
                if h[0] == 2 && h.len() >= 11 && h[1] == 3 {
                    s.hint = Some(u32_at(h, 3));
                } else if h[0] != 18 && h[0] != 2 {
                    s.hint = None;
                }
            }
        });
    }

    pub fn before(d: &mut Duel, frame: &[u8]) {
        ST.with(|s| {
            let mut s = s.borrow_mut();
            if frame[0] == 11 {
                settle(&mut s, None);
                s.asked.clear();
                let player = frame[1];
                for (kind, i, code, loc) in idle_commands(frame) {
                    // hand cards (LOCATION_HAND), and the Extra Deck's Special Summons
                    let extra = kind == 1 && loc == 0x40;
                    if loc != 2 && !extra {
                        continue;
                    }
                    let resp = (kind | i << 16) as i32;
                    let ans = d.query_hand_place(player, resp);
                    let key = if extra { EXTRA_SPSUMMON } else { kind };
                    s.asked.insert(resp, (key, code, ans));
                }
            }
            if frame[0] == 10 {
                settle(&mut s, None);
                s.asked.clear();
                for (i, code, loc) in battle_activations(frame) {
                    if loc != 2 {
                        continue;
                    }
                    let resp = (i << 16) as i32;
                    let ans = d.query_hand_place(frame[1], resp);
                    s.asked.insert(resp, (BATTLE_ACTIVATE, code, ans));
                }
            }
            if frame[0] == 18 && s.pending.is_some() {
                // the place prompt of the pending command: the hint right before it names the card
                let code = s.pending.as_ref().map(|p| p.1).unwrap_or(0);
                if s.hint == Some(code) {
                    settle(&mut s, Some(u32_at(frame, 3)));
                }
            }
        });
    }

    pub fn after(frame: &[u8], resp: &[u8]) {
        if !matches!(frame[0], 10 | 11) || resp.len() < 4 {
            return;
        }
        let r = i32::from_le_bytes([resp[0], resp[1], resp[2], resp[3]]);
        ST.with(|s| {
            let mut s = s.borrow_mut();
            if let Some(&(kind, code, ans)) = s.asked.get(&r) {
                s.pending = Some((kind, code, ans));
            }
        });
    }

    pub fn report() {
        ST.with(|s| {
            let mut s = s.borrow_mut();
            settle(&mut s, None);
            for ((kind, outcome), n) in &s.counts {
                println!("placeq kind {kind}: {outcome}: {n}");
            }
        });
    }
}
