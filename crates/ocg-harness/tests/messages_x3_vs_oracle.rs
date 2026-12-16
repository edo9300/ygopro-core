//! Slice X3: typed messages and overlay queries.
//!
//! * `typed_messages_round_trip_over_oracle_output`: messages captured from real oracle runs (random
//!   players over real card scripts, plus a synthetic script that provokes the rare messages) decode
//!   to their typed variant (never to the `Raw` fallback: a layout mistake would show there) and
//!   `encode(decode(bytes)) == bytes`.
//! * the overlay and location-alias query tests compare `OCG_DuelQuery`, `OCG_DuelQueryLocation` and
//!   `OCG_DuelQueryCount` of the oracle with the Rust core for cards that hold Xyz Materials.

mod common;
use common::{resp, setup, Card};
use ocg_harness::corpus::Corpus;
use ocg_harness::driver::Responder;
use ocg_harness::oracle::{Duel as OracleDuel, OracleLib, Status as OStatus};
use ocg_harness::prompt::{self, Prompt};
use ocg_harness::rust_core::{CorpusHost, RecordingHost};
use ocgcore::api::{Duel, NewCard, PlayerConfig};
use ocgcore::message::Message;
use ocgcore::types::{Location, Player, Position};
use ocgcore::Status as RStatus;
use std::collections::BTreeMap;

fn oracle_lib(path: &std::path::Path) -> &'static OracleLib {
    static ORACLE: std::sync::OnceLock<OracleLib> = std::sync::OnceLock::new();
    ORACLE.get_or_init(|| OracleLib::load(path).unwrap())
}

fn base_corpus(cs: &std::path::Path, cdb: &std::path::Path) -> Corpus {
    Corpus::load(
        &[cdb],
        vec![cs.to_path_buf(), cs.join("official"), cs.join("unofficial")],
    )
    .unwrap()
}

fn fillers(base: &Corpus) -> Vec<u32> {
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
    monsters
}

fn spells(base: &Corpus) -> Vec<u32> {
    let mut spells: Vec<u32> = base
        .codes()
        .filter(|c| *c > 100_000 && base.card(*c).is_some_and(|r| r.typ == 0x2))
        .collect();
    spells.sort_unstable();
    spells
}

/// Answers a prompt, going through the typed message decoder for the prompts the harness responder
/// does not know. Wrong answers are fine: the oracle's `MSG_RETRY` is a message to capture too.
fn answer(responder: &mut Responder, frame: &[u8], filler: u32) -> Vec<u8> {
    if let Ok(p) = prompt::decode(frame) {
        // the stock responder never activates: do it half of the time so effect messages appear
        if let Prompt::Idle { activate, .. } = p {
            if activate > 0 && responder.below(2) == 0 {
                return prompt::command_response(5, responder.below(activate));
            }
        }
        if !matches!(p, Prompt::Other { .. }) {
            return responder.answer(&p);
        }
    }
    match Message::decode(frame).unwrap() {
        Message::AnnounceRace { available, .. } => (available & available.wrapping_neg())
            .to_le_bytes()
            .to_vec(),
        Message::AnnounceAttrib { available, .. } => (available & available.wrapping_neg())
            .to_le_bytes()
            .to_vec(),
        Message::AnnounceCard { .. } => filler.to_le_bytes().to_vec(),
        Message::SelectCounter { count, cards, .. } => {
            let mut out = Vec::new();
            for (i, c) in cards.iter().enumerate() {
                let n = if i == 0 { count.min(c.counters) } else { 0 };
                out.extend_from_slice(&n.to_le_bytes());
            }
            out
        }
        Message::SortCard { .. } | Message::SortChain { .. } => vec![0xff],
        Message::SelectOption { .. }
        | Message::AnnounceNumber { .. }
        | Message::RockPaperScissors { .. } => resp(0),
        _ => resp(-1),
    }
}

/// A duel in the oracle only: places the cards, then plays `max_responses` answers and returns every frame.
fn capture(
    lib: &OracleLib,
    corpus: &Corpus,
    flags: u64,
    seed: u64,
    cards: &[(u8, u32, u32, u32, u32)],
    max_responses: usize,
    filler: u32,
) -> Vec<Vec<u8>> {
    let (status, duel) = lib.create_duel_with(corpus, [seed, 2, 3, 4], flags, [(8000, 0, 1); 2]);
    assert_eq!(status, 0);
    let mut duel = duel.unwrap();
    for name in ["constant.lua", "utility.lua"] {
        assert!(duel.load_script(name), "{:?}", duel.logs());
    }
    for &(team, code, loc, seq, pos) in cards {
        duel.new_card(team, code, team, loc, seq, pos);
    }
    for team in 0..2u8 {
        for _ in 0..10 {
            duel.new_card(team, filler, team, 0x01, 0, 0x8);
        }
    }
    duel.start();
    let mut responder = Responder::new(seed);
    let mut frames = Vec::new();
    let mut answered = 0;
    for _ in 0..3000 {
        let status = duel.process();
        let out = duel.messages();
        let these: Vec<Vec<u8>> = ocgcore::wire::frames(&out)
            .unwrap()
            .iter()
            .map(|f| f.to_vec())
            .collect();
        let prompt = these
            .iter()
            .rev()
            .find(|f| prompt::is_select(f[0]))
            .cloned();
        let won = these.iter().any(|f| f[0] == 0x05);
        frames.extend(these);
        match status {
            OStatus::End => break,
            OStatus::Continue => {}
            OStatus::Awaiting => {
                if won || answered >= max_responses {
                    break;
                }
                let a = answer(&mut responder, &prompt.expect("a prompt"), filler);
                duel.set_response(&a);
                answered += 1;
            }
        }
    }
    frames
}

const PROVOKE: &[&str] = &[
    "Debug.ShowHint('hello')",
    "Debug.SetAIName('bot')",
    "Duel.Hint(HINT_SELECTMSG, tp, 500)",
    "Duel.Hint(HINT_CARD, tp, 12345)",
    "Duel.TossCoin(tp, 3)",
    "Duel.TossDice(tp, 2)",
    "Duel.TossDice(tp, 2, 1)",
    "a:AddCounter(0x1, 2)",
    "a:RemoveCounter(tp, 0x1, 1, REASON_EFFECT)",
    "Duel.ConfirmCards(1 - tp, g)",
    "Duel.ConfirmCards(tp, Duel.GetFieldGroup(1 - tp, LOCATION_HAND, 0))",
    "Duel.ConfirmDecktop(tp, 2)",
    "Duel.ShuffleHand(tp)",
    "Duel.ShuffleHand(1 - tp)",
    "Duel.ShuffleDeck(tp)",
    "Duel.ShuffleExtra(tp)",
    "Duel.SetLP(tp, 7000)",
    "Duel.PayLPCost(tp, 500)",
    "Duel.Damage(tp, 300, REASON_EFFECT)",
    "Duel.Recover(tp, 200, REASON_EFFECT)",
    "Duel.ChangePosition(a, POS_FACEUP_DEFENSE)",
    "Duel.ChangePosition(b, POS_FACEDOWN_DEFENSE)",
    "Duel.SwapSequence(a, b)",
    "Duel.MoveSequence(a, 4)",
    "Duel.ShuffleSetCard(Duel.GetMatchingGroup(Card.IsFacedown, tp, LOCATION_MZONE, 0, nil))",
    "Duel.Equip(tp, e:GetHandler(), a)",
    "e:GetHandler():SetCardTarget(a)",
    "e:GetHandler():CancelCardTarget(a)",
    "Duel.RemoveCards(Group.FromCards(b))",
    "Duel.SwapDeckAndGrave(tp)",
    "Duel.MatchKill(a)",
    "Debug.ReloadFieldBegin(DUEL_MODE_MR5) Debug.ReloadFieldEnd()",
    "Duel.Overlay(a, Group.FromCards(b))",
    "Duel.Draw(tp, 2, REASON_EFFECT)",
    "Duel.SendtoGrave(Duel.GetFieldGroup(tp, LOCATION_HAND, 0), REASON_EFFECT)",
    "Duel.SendtoDeck(a, nil, SEQ_DECKTOP, REASON_EFFECT)",
    "Duel.SpecialSummon(Duel.GetFieldGroup(tp, LOCATION_GRAVE, 0), 0, tp, tp, false, false, POS_FACEUP)",
    "Duel.DiscardDeck(tp, 2, REASON_EFFECT)",
    "Duel.SelectOption(tp, 500, 501)",
    "Duel.AnnounceNumber(tp, 1, 2, 3)",
    "Duel.AnnounceRace(tp, 1, RACE_ALL)",
    "Duel.AnnounceAttribute(tp, 1, ATTRIBUTE_ALL)",
    "Duel.AnnounceCard(tp)",
    "Duel.SelectPosition(tp, a, POS_FACEUP)",
    "Duel.SelectDisableField(tp, 1, LOCATION_MZONE, 0, 0)",
    "Duel.SelectYesNo(tp, 500)",
    "Duel.SelectEffectYesNo(tp, e:GetHandler())",
    "Duel.SortDecktop(tp, tp, 3)",
    "Duel.SelectCardsFromCodes(tp, 1, 1, false, false, 1, 2, 3)",
    "Duel.SelectUnselectGroup(g, e, tp, 1, 2, function() return true end, 1, tp, 0)",
    "Duel.SelectTribute(tp, a, 1, 1)",
    "Duel.SelectWithSumEqual(tp, function(c) return c:GetLevel() end, 8, 1, 2)",
    "Duel.RockPaperScissors()",
];

/// The script of a spell whose activation runs every `PROVOKE` statement, each guarded by `pcall` so
/// one failing call does not hide the rest.
fn provoking_script() -> String {
    let mut body = String::new();
    for stmt in PROVOKE {
        body.push_str(&format!("    pcall(function() {stmt} end)\n"));
    }
    format!(
        "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetTarget(function(e, tp, eg, ep, ev, re, r, rp, chk)
    if chk == 0 then return true end
    Duel.SelectTarget(tp, function() return true end, tp, LOCATION_MZONE, 0, 1, 1, nil)
  end)
  e1:SetOperation(function(e, tp)
    local g = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local a = g:GetFirst()
    local b = g:GetNext()
{body}  end)
  c:RegisterEffect(e1)
end"
    )
}

#[test]
fn typed_messages_round_trip_over_oracle_output() {
    let Some((lib, cs, cdb)) = setup() else {
        return;
    };
    let lib = oracle_lib(&lib);
    let base = base_corpus(&cs, &cdb);
    let monsters = fillers(&base);
    let filler = monsters[1];
    let spell_codes = spells(&base);
    let mut frames: Vec<Vec<u8>> = Vec::new();

    // (a) real card scripts, one card in hand, a monster each on the field, a random player
    let mut codes: Vec<u32> = Vec::new();
    for mask in [
        0x2u32, 0x4, 0x21, 0x11, 0x41, 0x1_0021, 0x2_0021, 0x80_0021, 0x4_0002,
    ] {
        let mut v: Vec<u32> = base
            .codes()
            .filter(|c| {
                *c > 100_000
                    && base.card(*c).is_some_and(|r| r.typ == mask)
                    && base.script(&format!("c{c}.lua")).is_some()
            })
            .collect();
        v.sort_unstable();
        codes.extend(v.into_iter().take(28));
    }
    for (i, code) in codes.iter().enumerate() {
        let text =
            String::from_utf8_lossy(&base.script(&format!("c{code}.lua")).unwrap()).into_owned();
        let corpus = base
            .clone()
            .with_card_scripts_hidden()
            .with_script(&format!("c{code}.lua"), &text);
        for seed in 1..=2u64 {
            let cards = [
                (0, *code, 0x02, 0, 0x8),
                (0, filler, 0x04, 0, 0x1),
                (0, filler, 0x04, 1, 0x1),
                (1, filler, 0x04, 0, 0x1),
            ];
            frames.extend(capture(
                lib,
                &corpus,
                0x100_0000,
                seed + i as u64,
                &cards,
                80,
                filler,
            ));
        }
    }

    // (b) the synthetic script that provokes the rare messages
    let spell = spell_codes[0];
    let script = provoking_script();
    let corpus = base.clone().with_card_scripts_hidden().with_script(
        &format!("c{spell}.lua"),
        &format!("local s = self_table\n{script}"),
    );
    let m = |seq, pos| (0u8, filler, 0x04u32, seq, pos);
    let cards = [
        (0, spell, 0x02, 0, 0x8),
        m(0, 0x1),
        m(1, 0x1),
        m(2, 0x8),
        m(3, 0x8),
        (0, spell_codes[1], 0x08, 0, 0x8),
        (0, spell_codes[2], 0x08, 1, 0x8),
        (1, filler, 0x04, 0, 0x1),
        (1, filler, 0x02, 0, 0x8),
    ];
    for seed in 1..=6u64 {
        frames.extend(capture(lib, &corpus, 0x100_0000, seed, &cards, 120, filler));
    }
    // a plain duel with the pendulum / link zone rules and the rest of the starting-hand flow
    for seed in 1..=4u64 {
        frames.extend(capture(
            lib,
            &corpus,
            0x100_0000 | 0x800,
            seed,
            &cards,
            120,
            filler,
        ));
    }

    let mut seen: BTreeMap<u8, (usize, usize)> = BTreeMap::new();
    for f in &frames {
        let m =
            Message::decode(f).unwrap_or_else(|e| panic!("frame {f:02x?} does not decode: {e:?}"));
        assert_eq!(m.encode(), *f, "round trip of {f:02x?}");
        let e = seen.entry(f[0]).or_default();
        e.0 += 1;
        if m.is_typed() {
            e.1 += 1;
        }
    }
    eprintln!("frames {}, ids seen {}", frames.len(), seen.len());
    let untyped: Vec<String> = seen
        .iter()
        .filter(|(id, (n, typed))| typed < n && Message::TYPED_IDS.contains(&u64::from(**id)))
        .map(|(id, (n, t))| format!("{id:#04x}: {t}/{n} typed"))
        .collect();
    assert!(
        untyped.is_empty(),
        "frames of a typed message id did not fit their layout: {untyped:?}"
    );
    let typed_seen = seen
        .keys()
        .filter(|id| Message::TYPED_IDS.contains(&u64::from(**id)))
        .count();
    let missing: Vec<String> = Message::TYPED_IDS
        .iter()
        .filter(|id| !seen.contains_key(&(**id as u8)))
        .map(|id| format!("{id}"))
        .collect();
    eprintln!(
        "typed ids observed {typed_seen} of {}; never produced by the captures: {missing:?}",
        Message::TYPED_IDS.len()
    );
    // the common ones must all have been exercised, so the round trip cannot pass vacuously
    for id in [
        0x02u8, 0x0b, 0x0f, 0x10, 0x28, 0x29, 0x32, 0x35, 0x3c, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x5a,
        0x5b, 0x5c, 0x5e, 0x64, 0x6e, 0x82, 0x83,
    ] {
        assert!(
            seen.contains_key(&id),
            "message {id:#04x} was never produced"
        );
    }
    assert!(
        typed_seen >= 50,
        "only {typed_seen} typed ids were exercised"
    );
}

/// Both cores at the prompt after the scripted responses, with the same cards and scripts.
fn with_duels(
    script: &str,
    cards: &[Card],
    responses: &[Vec<u8>],
    f: impl FnOnce(&mut OracleDuel<'_>, &mut Duel),
) {
    let Some((lib, cs, cdb)) = setup() else {
        return;
    };
    let lib = oracle_lib(&lib);
    let base = base_corpus(&cs, &cdb);
    let filler = fillers(&base)[1];
    let card = if script.contains("EFFECT_TYPE_ACTIVATE") {
        spells(&base)[0]
    } else {
        fillers(&base)[0]
    };
    let corpus = base.with_card_scripts_hidden().with_script(
        &format!("c{card}.lua"),
        &format!("local s = self_table\n{script}"),
    );
    let seed = [7u64, 2, 3, 4];
    let flags = 0x100_0000 | 0x800;
    let (status, duel) = lib.create_duel_with(&corpus, seed, flags, [(8000, 0, 0); 2]);
    assert_eq!(status, 0);
    let mut oracle = duel.unwrap();
    assert!(oracle.load_script("constant.lua"));
    let cfg = PlayerConfig {
        life_points: 8000,
        starting_draw: 0,
        draw_per_turn: 0,
    };
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut rust = Duel::builder(RecordingHost {
        inner: CorpusHost(corpus.clone()),
        log,
    })
    .seed(seed)
    .flags(flags)
    .player(Player::One, cfg)
    .player(Player::Two, cfg)
    .build()
    .unwrap();
    assert!(rust.load_script("constant.lua", &corpus.script("constant.lua").unwrap()));
    let code_of = |c: u32| match c {
        0 => card,
        1 => filler,
        real => real,
    };
    let mut all: Vec<(u8, u32, u32, u32, u32)> = cards
        .iter()
        .map(|c| (c.team, code_of(c.code), c.location, c.sequence, c.position))
        .collect();
    for team in 0..2u8 {
        for _ in 0..5 {
            all.push((team, filler, 0x01, 0, 0x8));
        }
    }
    for (team, code, loc, seq, pos) in all {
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
    let mut next = 0;
    for call in 0..400 {
        let (os, rs) = (oracle.process(), rust.process());
        let (ob, rb) = (oracle.messages(), rust.take_messages());
        assert_eq!(ob, rb, "call {call}: messages");
        let rname = match rs {
            RStatus::End => OStatus::End,
            RStatus::Awaiting => OStatus::Awaiting,
            RStatus::Continue => OStatus::Continue,
        };
        assert_eq!(os, rname, "call {call}: status");
        if os == OStatus::Awaiting {
            if next == responses.len() {
                f(&mut oracle, &mut rust);
                return;
            }
            oracle.set_response(&responses[next]);
            rust.respond(&responses[next]);
            next += 1;
        } else if os == OStatus::End {
            break;
        }
    }
    panic!("the scenario never reached its final prompt");
}

const ALL_FLAGS: u32 = 0x03ff_ffff;

/// Every query entry point, for one location argument (including the overlay bit and the aliases).
fn compare_location(oracle: &mut OracleDuel<'_>, rust: &mut Duel, team: u8, loc: u32) {
    let label = format!("team {team} location {loc:#x}");
    assert_eq!(
        oracle.query_count(team, loc),
        rust.query_count(team, loc),
        "{label}: count"
    );
    for flags in [ALL_FLAGS, 0x1, 0x10000, 0x30000, 0x2] {
        assert_eq!(
            oracle.query_location(team, loc, flags),
            rust.query_location(team, loc, flags),
            "{label}: location query, flags {flags:#x}"
        );
        for seq in 0..9u32 {
            assert_eq!(
                oracle.query_card(team, loc, seq, flags),
                rust.query_card(team, loc, seq, flags),
                "{label}: card {seq} flags {flags:#x}"
            );
        }
    }
    // an overlay sequence changes nothing upstream (the oracle ignores it for non-overlay locations
    // and never resolves an overlay location)
    for seq in 0..3u32 {
        let (o, r) = (
            oracle.query_card_overlay(team, loc, 0, seq, ALL_FLAGS),
            rust.query_card(team, loc, 0, ALL_FLAGS),
        );
        assert_eq!(o, r, "{label}: overlay sequence {seq}");
    }
}

fn mzone(seq: u32) -> Card {
    Card {
        team: 0,
        code: 1,
        location: 0x04,
        sequence: seq,
        position: 0x1,
    }
}

const ATTACH: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local all = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0)
    local a = all:GetFirst()
    local b = all:GetNext()
    local c = all:GetNext()
    Duel.Overlay(a, Group.FromCards(b, c))
    local o = Duel.GetFieldGroup(1 - tp, LOCATION_MZONE, 0):GetFirst()
    Duel.Overlay(o, Duel.GetFieldGroup(tp, LOCATION_HAND, 0))
  end)
  c:RegisterEffect(e1)
end";

#[test]
fn overlay_locations_and_xyz_materials_query_like_the_oracle() {
    let cards = [
        Card {
            team: 0,
            code: 0,
            location: 0x02,
            sequence: 0,
            position: 0x8,
        },
        mzone(0),
        mzone(1),
        mzone(2),
        Card {
            team: 1,
            code: 1,
            location: 0x04,
            sequence: 0,
            position: 0x1,
        },
        Card {
            team: 1,
            code: 1,
            location: 0x04,
            sequence: 3,
            position: 0x1,
        },
    ];
    // activate the spell (command 5), choose its zone, pass the chain windows
    with_duels(
        ATTACH,
        &cards,
        &[resp(5), vec![0, 0x08, 0], resp(-1), resp(-1)],
        |oracle, rust| {
            // the holders report their material counts and codes
            let held = oracle
                .query_card(0, 0x04, 0, ALL_FLAGS)
                .expect("the holder");
            assert_eq!(held, rust.query_card(0, 0x04, 0, ALL_FLAGS).unwrap());
            let held_by_opponent = oracle
                .query_card(1, 0x04, 0, ALL_FLAGS)
                .expect("the opponent's holder");
            assert_eq!(
                held_by_opponent,
                rust.query_card(1, 0x04, 0, ALL_FLAGS).unwrap()
            );
            assert_ne!(
                held,
                oracle.query_card(0, 0x04, 1, ALL_FLAGS).unwrap_or_default(),
                "the holder differs from a bare monster"
            );
            // the overlay location itself (alone, or combined with a zone), for every sequence and overlay sequence
            let overlay = 0x80u32;
            for team in 0..2u8 {
                for loc in [
                    overlay,
                    overlay | 0x04,
                    overlay | 0x02,
                    overlay | 0x08,
                    overlay | 0x10,
                    overlay | 0x20,
                    overlay | 0x40,
                    overlay | 0x06,
                    0x04,
                    0x02,
                    0x10,
                    0x08,
                    0x40,
                    0x20,
                    0x01,
                ] {
                    compare_location(oracle, rust, team, loc);
                }
                for oseq in 0..3u32 {
                    for seq in 0..7u32 {
                        for loc in [overlay | 0x04, overlay] {
                            let o = oracle.query_card_overlay(team, loc, seq, oseq, ALL_FLAGS);
                            assert_eq!(o, rust.query_card(team, loc, seq, ALL_FLAGS), "overlay card: team {team} loc {loc:#x} seq {seq} overlay seq {oseq}");
                        }
                    }
                }
            }
        },
    );
}

#[test]
fn zone_alias_locations_query_like_the_oracle() {
    let cards = [
        Card {
            team: 0,
            code: 0,
            location: 0x02,
            sequence: 0,
            position: 0x8,
        },
        mzone(0),
        mzone(1),
        Card {
            team: 0,
            code: 1,
            location: 0x04,
            sequence: 5,
            position: 0x1,
        },
        Card {
            team: 1,
            code: 1,
            location: 0x04,
            sequence: 6,
            position: 0x1,
        },
        Card {
            team: 0,
            code: 0,
            location: 0x08,
            sequence: 1,
            position: 0x8,
        },
    ];
    // the spell stays in hand; the field holds two monsters in the main zones, one in each Extra Monster Zone
    with_duels(ATTACH, &cards, &[], |oracle, rust| {
        for team in 0..2u8 {
            // LOCATION_FZONE, PZONE, STZONE, MMZONE, EMZONE and the multi-bit combinations upstream rejects
            for loc in [
                0x100u32,
                0x200,
                0x400,
                0x800,
                0x1000,
                0x04 | 0x08,
                0x04 | 0x100,
                0x1000 | 0x800,
                0x2000,
                0x4000,
                0x8000,
                0x0,
                0xffff,
            ] {
                compare_location(oracle, rust, team, loc);
            }
        }
        // an out-of-range team yields nothing (`OCG_DuelQuery` itself indexes `player[team]` unchecked, so it is not probed)
        assert_eq!(
            oracle.query_location(2, 0x04, ALL_FLAGS),
            rust.query_location(2, 0x04, ALL_FLAGS)
        );
        assert_eq!(oracle.query_count(2, 0x04), rust.query_count(2, 0x04));
    });
}
