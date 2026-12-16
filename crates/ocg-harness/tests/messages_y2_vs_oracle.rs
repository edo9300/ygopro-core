//! Slice Y2: oracle-verified layouts for the typed messages that the X3 capture never saw.
//!
//! Each scenario runs a small synthetic script in the oracle and in the Rust core with the same
//! driven responses. Every call must give byte-identical messages, every captured frame of a typed
//! id must decode to its typed variant (never `Raw`) and re-encode byte for byte, and the ids the
//! scenario exists for must have appeared.

mod common;
use common::resp;
use common::setup;
use ocg_harness::corpus::Corpus;
use ocg_harness::oracle::{OracleLib, Status as OStatus};
use ocg_harness::prompt::{self, Prompt};
use ocg_harness::rust_core::{CorpusHost, RecordingHost};
use ocgcore::api::{Duel, NewCard, PlayerConfig};
use ocgcore::message::Message;
use ocgcore::types::{Location, Player, Position};
use ocgcore::Status as RStatus;

#[derive(Clone, Copy, PartialEq)]
enum Plan {
    /// Activate the spell once, stop at the next idle prompt.
    Spell,
    /// Stop at the first idle prompt.
    Phase,
    /// Spell plan; the opponent chains its first option.
    OppChain,
    /// Pass two turns, enter the battle phase, attack with the first monster.
    Attack,
    /// Flip summon the first repositionable card (idle command 2), stop at the next idle prompt.
    Flip,
    /// Answer the first prompt invalidly, stop at the next one.
    Retry,
}

struct Sc {
    name: &'static str,
    /// Lua of the activation operation (locals: `tp`, `g`, `a`, `b`, `e`).
    body: &'static str,
    /// Full script of the synthetic spell (replaces `body`).
    full: Option<&'static str>,
    /// Script of every filler monster.
    filler_script: &'static str,
    /// (team, code (0 spell, 1 filler), location | duelist << 24, sequence, position)
    cards: Vec<(u8, u32, u32, u32, u32)>,
    plan: Plan,
    lp1: u32,
    expect: Vec<u64>,
}

fn oracle_lib(path: &std::path::Path) -> &'static OracleLib {
    static ORACLE: std::sync::OnceLock<OracleLib> = std::sync::OnceLock::new();
    ORACLE.get_or_init(|| OracleLib::load(path).unwrap())
}

fn std_cards() -> Vec<(u8, u32, u32, u32, u32)> {
    vec![
        (0, 0, 0x02, 0, 0x8),
        (0, 1, 0x04, 0, 0x1),
        (0, 1, 0x04, 1, 0x1),
        (0, 1, 0x04, 2, 0x8),
        (0, 2, 0x40, 0, 0x8),
        (0, 2, 0x40, 1, 0x8),
        (0, 2, 0x40, 2, 0x8),
        (0, 1, 0x02, 1, 0x8),
        (0, 1, 0x02, 2, 0x8),
        (1, 1, 0x04, 0, 0x1),
    ]
}

fn sc(name: &'static str, body: &'static str, expect: &[u64]) -> Sc {
    Sc {
        name,
        body,
        full: None,
        filler_script: "function s.initial_effect(c) end",
        cards: std_cards(),
        plan: Plan::Spell,
        lp1: 8000,
        expect: expect.to_vec(),
    }
}

struct State {
    activated: bool,
    idles: u32,
    battles: u32,
    rps: u32,
    sent_bad: bool,
}

fn first_free(flag: u32, count: u8, player: u8) -> Vec<u8> {
    let mut out = Vec::new();
    let mut used = flag;
    for _ in 0..count {
        let bit = (0..16).find(|b| used & (1 << b) == 0).expect("a free zone");
        used |= 1 << bit;
        out.extend_from_slice(&if bit < 8 {
            [player, 0x04, bit as u8]
        } else {
            [player, 0x08, bit as u8 - 8]
        });
    }
    out
}

fn reply(frame: &[u8], st: &mut State, plan: Plan, filler: u32) -> Option<Vec<u8>> {
    if let Ok(p) = prompt::decode(frame) {
        match p {
            Prompt::Idle {
                activate,
                reposition,
                ..
            } => {
                st.idles += 1;
                return match plan {
                    Plan::Phase => None,
                    Plan::Spell | Plan::OppChain => {
                        if !st.activated && activate > 0 {
                            st.activated = true;
                            Some(prompt::command_response(5, 0))
                        } else {
                            None
                        }
                    }
                    Plan::Flip => {
                        if !st.activated && reposition > 0 {
                            st.activated = true;
                            Some(prompt::command_response(2, 0))
                        } else {
                            None
                        }
                    }
                    Plan::Retry => {
                        if !st.sent_bad {
                            st.sent_bad = true;
                            Some(resp(0x7777))
                        } else {
                            None
                        }
                    }
                    Plan::Attack => match st.idles {
                        1 | 2 => Some(resp(7)),
                        3 => Some(resp(6)),
                        _ => None,
                    },
                };
            }
            Prompt::Battle { .. } => {
                st.battles += 1;
                return Some(if st.battles == 1 { resp(1) } else { resp(3) });
            }
            Prompt::Chain {
                player,
                forced,
                options,
            } => {
                return Some(
                    if forced || (plan == Plan::OppChain && player == 1 && options > 0) {
                        resp(0)
                    } else {
                        resp(-1)
                    },
                );
            }
            Prompt::YesNo { .. } => return Some(resp(1)),
            Prompt::Cards {
                cancelable, min, ..
            } => {
                return Some(if min > 0 {
                    prompt::cards_response(&(0..min as u8).collect::<Vec<_>>())
                } else if cancelable {
                    resp(-1)
                } else {
                    prompt::cards_response(&[0])
                });
            }
            Prompt::Position { positions, .. } => {
                return Some(
                    u32::from(positions & positions.wrapping_neg())
                        .to_le_bytes()
                        .to_vec(),
                )
            }
            Prompt::Place { .. } | Prompt::Other { .. } => {}
        }
    }
    Some(match Message::decode(frame).unwrap() {
        Message::SelectPlace {
            player,
            count,
            flag,
        }
        | Message::SelectDisfield {
            player,
            count,
            flag,
        } => first_free(flag, count, player),
        Message::AnnounceRace { available, .. } => (available & available.wrapping_neg())
            .to_le_bytes()
            .to_vec(),
        Message::AnnounceAttrib { available, .. } => (available & available.wrapping_neg())
            .to_le_bytes()
            .to_vec(),
        Message::AnnounceCard { .. } => filler.to_le_bytes().to_vec(),
        Message::SelectCounter { count, cards, .. } => {
            let mut left = count;
            let mut out = Vec::new();
            for c in &cards {
                let n = left.min(c.counters);
                left -= n;
                out.extend_from_slice(&n.to_le_bytes());
            }
            out
        }
        Message::SelectSum { .. } => prompt::cards_response(&[0]),
        Message::SelectUnselectCard { .. } => [1i32.to_le_bytes(), 0i32.to_le_bytes()].concat(),
        Message::RockPaperScissors { .. } => {
            st.rps += 1;
            resp(if st.rps == 1 { 1 } else { 3 })
        }
        Message::SortCard { .. } | Message::SortChain { .. } => resp(-1),
        _ => resp(0),
    })
}

fn run(s: &Sc) -> Vec<Vec<u8>> {
    let Some((lib, cs, cdb)) = setup() else {
        return Vec::new();
    };
    let lib = oracle_lib(&lib);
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
    let filler = monsters[1];
    let mut extras: Vec<u32> = base
        .codes()
        .filter(|c| {
            *c > 100_000
                && base
                    .card(*c)
                    .is_some_and(|r| r.typ & 0x40 != 0 && r.typ & 0x1000000 == 0)
        })
        .collect();
    extras.sort_unstable();
    let extra = extras[0];
    let mut spells: Vec<u32> = base
        .codes()
        .filter(|c| *c > 100_000 && base.card(*c).is_some_and(|r| r.typ == 0x2))
        .collect();
    spells.sort_unstable();
    let spell = spells[0];
    let script = s.full.map(str::to_owned).unwrap_or_else(|| {
        format!(
            "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    local b = g:GetNext()
    {}
  end)
  c:RegisterEffect(e1)
end",
            s.body
        )
    });
    if std::env::var_os("Y2_LOGS").is_some() {
        eprintln!("spell {spell} filler {filler} extra {extra}");
    }
    let corpus = base
        .with_card_scripts_hidden()
        .with_script(
            &format!("c{spell}.lua"),
            &format!("local s = self_table\n{script}"),
        )
        .with_script(
            &format!("c{filler}.lua"),
            &format!("local s = self_table\n{}", s.filler_script),
        )
        .with_script(
            &format!("c{extra}.lua"),
            "local s = self_table\nfunction s.initial_effect(c) end",
        );
    let seed = [7u64, 2, 3, 4];
    let flags = 0x100_0000u64;
    let (status, duel) = lib.create_duel_with(&corpus, seed, flags, [(8000, 0, 0), (s.lp1, 0, 0)]);
    assert_eq!(status, 0);
    let mut oracle = duel.unwrap();
    assert!(oracle.load_script("constant.lua"));
    assert!(oracle.load_script("utility.lua"));
    let cfg = |lp| PlayerConfig {
        life_points: lp,
        starting_draw: 0,
        draw_per_turn: 0,
    };
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut rust = Duel::builder(RecordingHost {
        inner: CorpusHost(corpus.clone()),
        log: log.clone(),
    })
    .seed(seed)
    .flags(flags)
    .player(Player::One, cfg(8000))
    .player(Player::Two, cfg(s.lp1))
    .build()
    .unwrap();
    assert!(rust.load_script("constant.lua", &corpus.script("constant.lua").unwrap()));
    assert!(rust.load_script("utility.lua", &corpus.script("utility.lua").unwrap()));
    let mut all: Vec<(u8, u32, u32, u32, u32)> = s
        .cards
        .iter()
        .map(|&(t, c, l, q, p)| {
            (
                t,
                match c {
                    0 => spell,
                    2 => extra,
                    _ => filler,
                },
                l,
                q,
                p,
            )
        })
        .collect();
    for team in 0..2u8 {
        for _ in 0..5 {
            all.push((team, filler, 0x01, 0, 0x8));
        }
    }
    for (team, code, loc, seq, pos) in all {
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
    oracle.start();
    rust.start();
    let mut st = State {
        activated: false,
        idles: 0,
        battles: 0,
        rps: 0,
        sent_bad: false,
    };
    let mut frames = Vec::new();
    for call in 0..600 {
        let (os, rs) = (oracle.process(), rust.process());
        let (ob, rb) = (oracle.messages(), rust.take_messages());
        assert_eq!(
            ob,
            rb,
            "{}: call {call}: messages (oracle logs {:?}, rust logs {:?})",
            s.name,
            oracle.logs(),
            log.borrow()
        );
        if std::env::var_os("Y2_LOGS").is_some() {
            eprintln!("{}: call {call}: logs {:?}", s.name, oracle.logs());
        }
        let rname = match rs {
            RStatus::End => OStatus::End,
            RStatus::Awaiting => OStatus::Awaiting,
            RStatus::Continue => OStatus::Continue,
        };
        assert_eq!(os, rname, "{}: call {call}: status", s.name);
        let these: Vec<Vec<u8>> = ocgcore::wire::frames(&ob)
            .unwrap()
            .iter()
            .map(|f| f.to_vec())
            .collect();
        let prompt = these
            .iter()
            .rev()
            .find(|f| prompt::is_select(f[0]))
            .cloned();
        frames.extend(these);
        match os {
            OStatus::End => break,
            OStatus::Continue => {}
            OStatus::Awaiting => {
                let Some(prompt) = prompt else {
                    assert!(
                        frames.iter().any(|f| f[0] == 0x01),
                        "{}: awaiting without a prompt",
                        s.name
                    );
                    break;
                };
                let Some(a) = reply(&prompt, &mut st, s.plan, filler) else {
                    break;
                };
                oracle.set_response(&a);
                rust.respond(&a);
            }
        }
    }
    frames
}

fn check(s: &Sc) {
    let frames = run(s);
    if frames.is_empty() {
        return;
    }
    let mut seen = std::collections::BTreeSet::new();
    for f in &frames {
        let m = Message::decode(f)
            .unwrap_or_else(|e| panic!("{}: frame {f:02x?} does not decode: {e:?}", s.name));
        assert_eq!(m.encode(), *f, "{}: round trip of {f:02x?}", s.name);
        if Message::TYPED_IDS.contains(&u64::from(f[0])) {
            assert!(
                m.is_typed(),
                "{}: frame of typed id {:#04x} fell back to Raw: {f:02x?}",
                s.name,
                f[0]
            );
        }
        seen.insert(u64::from(f[0]));
    }
    if std::env::var_os("Y2_SEEN").is_some() {
        eprintln!(
            "SEEN {}",
            seen.iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    for id in &s.expect {
        assert!(
            seen.contains(id),
            "{}: the oracle never produced message {id} (saw {seen:?})",
            s.name
        );
    }
}

macro_rules! scenario {
    ($fn:ident, $name:expr, $body:expr, [$($id:expr),*]) => {
        #[test]
        fn $fn() {
            check(&sc($name, $body, &[$($id),*]));
        }
    };
}
use ocgcore::types::constants as c;

scenario!(
    announce_race,
    "announce race",
    "Duel.AnnounceRace(tp, 1, RACE_ALL)",
    [c::MSG_ANNOUNCE_RACE]
);
scenario!(
    announce_attribute,
    "announce attribute",
    "Duel.AnnounceAttribute(tp, 1, ATTRIBUTE_ALL)",
    [c::MSG_ANNOUNCE_ATTRIB]
);
scenario!(
    announce_card,
    "announce card",
    "Duel.AnnounceCard(tp)",
    [c::MSG_ANNOUNCE_CARD]
);
scenario!(
    announce_number,
    "announce number",
    "Duel.AnnounceNumber(tp, 1, 2, 3)",
    [c::MSG_ANNOUNCE_NUMBER]
);
#[test]
fn remove_counter_select_counter() {
    let mut s = sc("counters", "a:AddCounter(0x1, 2) b:AddCounter(0x1, 2) Duel.RemoveCounter(tp, 1, 0, 0x1, 3, REASON_EFFECT)", &[c::MSG_SELECT_COUNTER, c::MSG_REMOVE_COUNTER, c::MSG_ADD_COUNTER]);
    s.filler_script = "function s.initial_effect(c) c:EnableCounterPermit(0x1) end";
    check(&s);
}
scenario!(
    select_sum_equal,
    "sum equal",
    "g:SelectWithSumEqual(tp, function(c) return c:GetLevel() end, 4, 1, 1)",
    [c::MSG_SELECT_SUM]
);
scenario!(
    select_sum_greater,
    "sum greater",
    "g:SelectWithSumGreater(tp, function(c) return c:GetLevel() end, 3)",
    [c::MSG_SELECT_SUM]
);
scenario!(select_disable_field, "disable field", "local f = Duel.SelectDisableField(tp, 1, LOCATION_MZONE, 0, 0) local e2 = Effect.CreateEffect(e:GetHandler()) e2:SetType(EFFECT_TYPE_FIELD) e2:SetCode(EFFECT_DISABLE_FIELD) e2:SetValue(f) Duel.RegisterEffect(e2, tp)", [c::MSG_SELECT_DISFIELD, c::MSG_FIELD_DISABLED]);
scenario!(
    sort_decktop,
    "sort decktop",
    "Duel.SortDecktop(tp, tp, 3)",
    [c::MSG_SORT_CARD]
);
scenario!(
    select_unselect,
    "unselect",
    "g:SelectUnselect(Group.CreateGroup(), tp, false, true, 1, 1)",
    [c::MSG_SELECT_UNSELECT_CARD]
);
scenario!(reverse_deck, "reverse deck", "local e2 = Effect.CreateEffect(e:GetHandler()) e2:SetType(EFFECT_TYPE_FIELD) e2:SetCode(EFFECT_REVERSE_DECK) e2:SetProperty(EFFECT_FLAG_PLAYER_TARGET) e2:SetTargetRange(1, 1) Duel.RegisterEffect(e2, tp) Duel.GetDecktopGroup(tp, 1):GetFirst():ReverseInDeck()", [c::MSG_REVERSE_DECK, c::MSG_DECK_TOP]);
scenario!(
    shuffle_extra,
    "shuffle extra",
    "Duel.ShuffleExtra(tp)",
    [c::MSG_SHUFFLE_EXTRA]
);
scenario!(
    confirm_extratop,
    "confirm extratop",
    "Duel.ConfirmExtratop(tp, 2)",
    [c::MSG_CONFIRM_EXTRATOP]
);
scenario!(
    confirm_decktop_and_shuffle_hand,
    "decktop",
    "Duel.ConfirmDecktop(tp, 2) Duel.ShuffleHand(tp)",
    [c::MSG_CONFIRM_DECKTOP, c::MSG_SHUFFLE_HAND]
);
scenario!(
    card_selected_random_hint,
    "selected",
    "Duel.HintSelection(g, true) g:RandomSelect(tp, 1) a:SetHint(1, 5)",
    [
        c::MSG_CARD_SELECTED,
        c::MSG_RANDOM_SELECTED,
        c::MSG_CARD_HINT
    ]
);
scenario!(win, "win", "Duel.Win(tp, 0x10)", [c::MSG_WIN]);
scenario!(
    rock_paper_scissors,
    "rps",
    "Duel.RockPaperScissors()",
    [c::MSG_ROCK_PAPER_SCISSORS, c::MSG_HAND_RES]
);
scenario!(
    coin_dice_swap,
    "coin dice swap",
    "Duel.TossCoin(tp, 3) Duel.TossDice(tp, 2) Duel.SwapSequence(a, b)",
    [c::MSG_TOSS_COIN, c::MSG_TOSS_DICE, c::MSG_SWAP]
);

#[test]
fn flip_summon() {
    let mut s = sc(
        "flip summon",
        "",
        &[c::MSG_FLIPSUMMONING, c::MSG_FLIPSUMMONED],
    );
    s.plan = Plan::Flip;
    s.cards = vec![(0, 0, 0x02, 0, 0x8), (0, 1, 0x04, 0, 0x8)];
    check(&s);
}

#[test]
fn invalid_response_is_a_retry() {
    let mut s = sc("retry", "", &[c::MSG_RETRY]);
    s.plan = Plan::Retry;
    check(&s);
}

#[test]
fn chain_negated_and_disabled() {
    for (name, call, id) in [
        (
            "negate activation",
            "Duel.NegateActivation(Duel.GetCurrentChain() - 1)",
            c::MSG_CHAIN_NEGATED,
        ),
        (
            "negate effect",
            "Duel.NegateEffect(Duel.GetCurrentChain() - 1)",
            c::MSG_CHAIN_DISABLED,
        ),
    ] {
        let filler_script: &'static str = Box::leak(
            format!("function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_QUICK_O) e:SetCode(EVENT_FREE_CHAIN) e:SetRange(LOCATION_MZONE) e:SetCountLimit(1)
  e:SetCondition(function(e, tp) return tp == 1 and Duel.GetCurrentChain() > 0 end)
  e:SetOperation(function(e, tp) {call} end)
  c:RegisterEffect(e)
end")
            .into_boxed_str(),
        );
        let mut s = sc(name, "Debug.Message('spell')", &[id]);
        s.plan = Plan::OppChain;
        s.filler_script = filler_script;
        check(&s);
    }
}

#[test]
fn sort_chain_of_attack_costs() {
    let mut s = sc("sort chain", "", &[c::MSG_SORT_CHAIN]);
    s.filler_script = "function s.initial_effect(c)
  for i = 1, 2 do
    local e = Effect.CreateEffect(c)
    e:SetType(EFFECT_TYPE_SINGLE) e:SetCode(EFFECT_ATTACK_COST)
    e:SetCost(function(e, c, tp) return true end)
    e:SetOperation(function(e, tp) Debug.Message('attack cost') end)
    c:RegisterEffect(e)
  end
end";
    s.plan = Plan::Attack;
    s.cards = vec![(0, 0, 0x02, 0, 0x8), (0, 1, 0x04, 0, 0x1)];
    check(&s);
}

#[test]
fn missed_effect() {
    let mut s = sc(
        "missed effect",
        "Duel.Draw(tp, 1, REASON_EFFECT) Duel.BreakEffect()",
        &[c::MSG_MISSED_EFFECT],
    );
    s.filler_script = "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_TRIGGER_O) e:SetCode(EVENT_DRAW) e:SetRange(LOCATION_MZONE)
  e:SetOperation(function(e, tp) Debug.Message('trigger') end)
  c:RegisterEffect(e)
end";
    check(&s);
}

#[test]
fn tag_swap() {
    let mut s = sc("tag swap", "", &[c::MSG_TAG_SWAP]);
    s.full = Some(
        "function s.initial_effect(c)
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_FIELD+EFFECT_TYPE_CONTINUOUS) e2:SetCode(EVENT_PHASE_START+PHASE_MAIN1)
  e2:SetOperation(function(e, tp) Duel.TagSwap(0) Duel.TagSwap(0) end)
  Duel.RegisterEffect(e2, 0)
end",
    );
    s.plan = Plan::Phase;
    s.cards = vec![
        (0, 0, 0x02, 0, 0x8),
        (0, 1, 0x04, 0, 0x1),
        (0, 1, 0x0100_0001, 0, 0x8),
        (0, 1, 0x0100_0001, 1, 0x8),
        (0, 1, 0x0100_0002, 0, 0x8),
    ];
    check(&s);
}

#[test]
fn match_kill_and_win_by_battle() {
    let mut s = sc("match kill", "", &[c::MSG_MATCH_KILL, c::MSG_WIN]);
    s.filler_script = "function s.initial_effect(c)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE) e:SetCode(EFFECT_MATCH_KILL)
  c:RegisterEffect(e)
end";
    s.plan = Plan::Attack;
    s.lp1 = 500;
    s.cards = vec![(0, 0, 0x02, 0, 0x8), (0, 1, 0x04, 0, 0x1)];
    check(&s);
}
