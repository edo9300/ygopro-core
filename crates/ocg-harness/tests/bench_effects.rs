//! Effect-heavy throughput comparison of the Rust core against the C++ oracle.
//!
//! Each scenario is one synthetic card script served to both cores, a 30-card deck per player made of copies of
//! that card, and a seeded random player (biased towards activating) that drives full duels. The two cores are
//! timed separately (whole duel, `process` + message drain + response, no lockstep comparison), and the run first
//! checks that both cores produce the *same transcript hash* for every seed, so the numbers compare identical work.
//!
//! `cargo test --release -p ocg-harness --test bench_effects -- --ignored --nocapture`
//! Knobs: `OCG_BENCH_SEEDS` (duels per scenario, default 20), `OCG_BENCH_RESPONSES` (response cap per duel,
//! default 400), `OCG_BENCH_ONLY=<scenario name substring>`.

use ocg_harness::core::Core;
use ocg_harness::corpus::Corpus;
use ocg_harness::driver::Responder;
use ocg_harness::oracle::{OracleLib, Status as OStatus};
use ocg_harness::prompt::{self, Prompt};
use ocg_harness::rust_core::{CorpusHost, RecordingHost};
use ocgcore::api::{Duel, NewCard, PlayerConfig};
use ocgcore::types::{Location, Player, Position};
use ocgcore::Status as RStatus;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn env_num(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

/// Adapter so the Rust core can be driven through the harness `Core` trait.
struct RustCore(Duel, std::rc::Rc<std::cell::RefCell<Vec<String>>>);

impl Core for RustCore {
    fn process(&mut self) -> OStatus {
        match self.0.process() {
            RStatus::End => OStatus::End,
            RStatus::Awaiting => OStatus::Awaiting,
            RStatus::Continue => OStatus::Continue,
        }
    }
    fn take_messages(&mut self) -> Vec<u8> {
        self.0.take_messages()
    }
    fn respond(&mut self, bytes: &[u8]) {
        self.0.respond(bytes);
    }
    fn query_field(&mut self) -> Vec<u8> {
        self.0.query_field()
    }
    fn logs(&self) -> Vec<String> {
        self.1.borrow().clone()
    }
}

/// Biased towards using effects: activates when offered, chains half of the time.
fn answer(r: &mut Responder, pick: &mut Responder, p: &Prompt) -> Vec<u8> {
    match *p {
        Prompt::Idle { activate, .. } if activate > 0 && pick.below(3) != 0 => {
            prompt::command_response(5, pick.below(activate))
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

struct Outcome {
    hash: u64,
    responses: usize,
    process_calls: usize,
    bytes: usize,
}

/// Plays a duel to its end or the response cap; returns an FNV hash of everything the core said.
fn play<C: Core>(core: &mut C, seed: u64, cap: usize) -> Outcome {
    let (mut r, mut pick) = (Responder::new(seed), Responder::new(seed ^ 0xABCD));
    let (mut hash, mut o) = (
        0xcbf2_9ce4_8422_2325u64,
        Outcome {
            hash: 0,
            responses: 0,
            process_calls: 0,
            bytes: 0,
        },
    );
    let eat = |h: &mut u64, b: &[u8]| {
        for x in b {
            *h = (*h ^ u64::from(*x)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    loop {
        let st = core.process();
        o.process_calls += 1;
        let out = core.take_messages();
        o.bytes += out.len();
        eat(&mut hash, &out);
        let frames = ocgcore::wire::frames(&out).expect("frames");
        if frames.iter().any(|f| f[0] == 0x05) {
            break; // MSG_WIN
        }
        match st {
            OStatus::End => break,
            OStatus::Continue => {}
            OStatus::Awaiting => {
                if o.responses >= cap {
                    break;
                }
                let frame = frames
                    .iter()
                    .rev()
                    .find(|f| prompt::is_select(f[0]))
                    .expect("awaiting without a prompt");
                let p = prompt::decode(frame).expect("decodable prompt");
                let resp = answer(&mut r, &mut pick, &p);
                eat(&mut hash, &resp);
                core.respond(&resp);
                o.responses += 1;
            }
        }
    }
    o.hash = hash;
    o
}

/// Common script prologue: the same helper for every scenario, `N_GLOBAL` global effects registered once per duel.
fn script(per_copy: &str, global: &str) -> String {
    format!(
        "local s = self_table
function s.initial_effect(c)
{per_copy}
  if s.done then return end -- the globals are registered by the first copy only
  s.done = true
{global}
end"
    )
}

/// Ignition effect that draws (raising EVENT_DRAW), once per turn.
const DRAW_IGNITION: &str = "  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION) e1:SetRange(LOCATION_MZONE) e1:SetCountLimit(1)
  e1:SetOperation(function(e, tp) Duel.Draw(tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(e1)";

fn scenarios() -> Vec<(&'static str, String)> {
    // 1. baseline: one ignition effect per card, nothing else
    let baseline = script(DRAW_IGNITION, "");
    // 2. many continuous global effects on chain/draw/phase events, each with a (cheap) Lua operation
    let continuous = script(
        DRAW_IGNITION,
        "  for i = 1, 60 do
    local g = Effect.GlobalEffect()
    g:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_CONTINUOUS)
    g:SetCode(({EVENT_CHAINING, EVENT_CHAIN_SOLVING, EVENT_CHAIN_SOLVED, EVENT_DRAW, EVENT_PHASE_START + PHASE_MAIN1, EVENT_PHASE_START + PHASE_BATTLE_START})[i % 6 + 1])
    g:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) local x = 0 for k = 1, 10 do x = x + k end end)
    Duel.RegisterEffect(g, i % 2)
  end",
    );
    // 3. many field auras that every summon / activation / attack / battle-target check has to evaluate through
    //    Lua target and value functions (global ones, plus one aura per card in a monster zone)
    let auras = script(
        &format!(
            "{DRAW_IGNITION}
  local a = Effect.CreateEffect(c)
  a:SetType(EFFECT_TYPE_FIELD) a:SetCode(EFFECT_CANNOT_BE_BATTLE_TARGET) a:SetRange(LOCATION_MZONE)
  a:SetTargetRange(LOCATION_MZONE, LOCATION_MZONE) a:SetValue(function(e, tc) return false end)
  c:RegisterEffect(a)"
        ),
        "  for i = 1, 40 do
    local g = Effect.GlobalEffect()
    g:SetType(EFFECT_TYPE_FIELD)
    local k = i % 3
    if k == 0 then
      g:SetCode(EFFECT_CANNOT_SUMMON) g:SetProperty(EFFECT_FLAG_PLAYER_TARGET) g:SetTargetRange(1, 1)
      g:SetTarget(function(e, tc, sump, sumtype, sumpos, targetp, se) return false end)
    elseif k == 1 then
      g:SetCode(EFFECT_CANNOT_ATTACK_ANNOUNCE) g:SetTargetRange(LOCATION_MZONE, LOCATION_MZONE)
      g:SetTarget(function(e, tc) return false end)
    else
      g:SetCode(EFFECT_CANNOT_ACTIVATE) g:SetProperty(EFFECT_FLAG_PLAYER_TARGET) g:SetTargetRange(1, 1)
      g:SetValue(function(e, re, tp) return false end)
    end
    Duel.RegisterEffect(g, 0)
  end",
    );
    // 4. chain-heavy: every copy has a forced draw trigger and a continuous chain listener, so each ignition draws
    //    and builds a chain of triggers; plus 20 global chain listeners
    let chains = script(
        &format!(
            "{DRAW_IGNITION}
  local t = Effect.CreateEffect(c)
  t:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_TRIGGER_F) t:SetCode(EVENT_DRAW) t:SetRange(LOCATION_MZONE)
  t:SetOperation(function(e, tp) Duel.Draw(1 - tp, 1, REASON_EFFECT) end)
  c:RegisterEffect(t)
  local l = Effect.CreateEffect(c)
  l:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_CONTINUOUS) l:SetCode(EVENT_CHAINING) l:SetRange(LOCATION_MZONE)
  l:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) local x = Duel.GetCurrentChain() end)
  c:RegisterEffect(l)"
        ),
        "  for i = 1, 20 do
    local g = Effect.GlobalEffect()
    g:SetType(EFFECT_TYPE_FIELD + EFFECT_TYPE_CONTINUOUS)
    g:SetCode(i % 2 == 0 and EVENT_CHAIN_SOLVING or EVENT_CHAINING)
    g:SetOperation(function(e, tp, eg, ep, ev, re, r, rp) local x = Duel.GetCurrentChain() end)
    Duel.RegisterEffect(g, 0)
  end",
    );
    vec![
        ("baseline (1 ignition per card)", baseline),
        ("60 continuous global effects", continuous),
        ("40 global + per-card auras", auras),
        ("chain heavy (forced triggers)", chains),
    ]
}

fn fmt(d: Duration) -> String {
    format!("{:.3}s", d.as_secs_f64())
}

#[test]
#[ignore = "timing run"]
fn effect_heavy_duels_rust_vs_oracle() {
    let r = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (lib, cs, cdb) = (
        r.join("oracle/build/libocgcore.so"),
        r.join("corpus/CardScripts"),
        r.join("corpus/BabelCDB/cards.cdb"),
    );
    if !(lib.exists() && cs.exists() && cdb.exists()) {
        eprintln!("oracle or corpus missing, skipping");
        return;
    }
    let base = Corpus::load(
        &[&cdb],
        vec![cs.clone(), cs.join("official"), cs.join("unofficial")],
    )
    .unwrap();
    let lib = OracleLib::load(&lib).unwrap();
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
    let code = monsters[0];
    let (seeds, cap) = (
        env_num("OCG_BENCH_SEEDS", 20),
        env_num("OCG_BENCH_RESPONSES", 400),
    );
    let only = std::env::var("OCG_BENCH_ONLY").ok();
    eprintln!("{seeds} duels per scenario, up to {cap} responses each, card {code}");
    eprintln!(
        "{:<34} {:>9} {:>9} {:>9} {:>9} {:>8} {:>7}",
        "scenario", "oracle", "rust", "ratio", "responses", "kB/duel", "same?"
    );
    for (name, text) in scenarios() {
        if only.as_deref().is_some_and(|o| !name.contains(o)) {
            continue;
        }
        let corpus = base
            .clone()
            .with_card_scripts_hidden()
            .with_script(&format!("c{code}.lua"), &text);
        let flags = 0x100_0000u64;
        let build_oracle = |seed: u64| {
            let (st, d) = lib.create_duel_with(&corpus, [seed, 2, 3, 4], flags, [(8000, 5, 1); 2]);
            assert_eq!(st, 0);
            let mut d = d.unwrap();
            assert!(d.load_script("constant.lua") && d.load_script("utility.lua"));
            for team in 0..2u8 {
                for _ in 0..30 {
                    d.new_card(team, code, team, 0x01, 0, 0x8);
                }
            }
            d.start();
            d
        };
        let cfg = PlayerConfig {
            life_points: 8000,
            starting_draw: 5,
            draw_per_turn: 1,
        };
        let build_rust = |seed: u64| {
            let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let mut d = Duel::builder(RecordingHost {
                inner: CorpusHost(corpus.clone()),
                log: log.clone(),
            })
            .seed([seed, 2, 3, 4])
            .flags(flags)
            .player(Player::One, cfg)
            .player(Player::Two, cfg)
            .build()
            .unwrap();
            for n in ["constant.lua", "utility.lua"] {
                assert!(d.load_script(n, &corpus.script(n).unwrap()));
            }
            for team in 0..2u8 {
                let t = Player::from_id(team).unwrap();
                for _ in 0..30 {
                    d.new_card(NewCard {
                        team: t,
                        duelist: 0,
                        controller: t,
                        code,
                        location: Location::DECK,
                        sequence: 0,
                        position: Position::FACEDOWN_DEFENSE,
                    })
                    .unwrap();
                }
            }
            d.start();
            RustCore(d, log)
        };
        // time only the play phase (duel creation and script load are reported by the separate "opening" bench)
        let (mut t_oracle, mut t_rust) = (Duration::ZERO, Duration::ZERO);
        let (mut same, mut responses, mut bytes) = (0, 0, 0);
        for seed in 0..seeds as u64 {
            let mut o = build_oracle(seed);
            let t = Instant::now();
            let po = play(&mut o, seed, cap);
            t_oracle += t.elapsed();
            let ologs = o.logs();
            drop(o);
            let mut ru = build_rust(seed);
            let t = Instant::now();
            let pr = play(&mut ru, seed, cap);
            t_rust += t.elapsed();
            let rlogs = ru.logs();
            if po.hash == pr.hash && ologs == rlogs {
                same += 1;
            } else {
                eprintln!("  seed {seed}: transcripts differ (oracle {} responses {} bytes, rust {} responses {} bytes; logs {}/{})", po.responses, po.bytes, pr.responses, pr.bytes, ologs.len(), rlogs.len());
            }
            responses += po.responses;
            bytes += po.bytes;
            let _ = (po.process_calls, pr.process_calls);
        }
        eprintln!(
            "{name:<34} {:>9} {:>9} {:>8.2}x {:>9} {:>8.1} {:>4}/{}",
            fmt(t_oracle),
            fmt(t_rust),
            t_rust.as_secs_f64() / t_oracle.as_secs_f64(),
            responses / seeds,
            bytes as f64 / seeds as f64 / 1000.0,
            same,
            seeds
        );
    }
}
