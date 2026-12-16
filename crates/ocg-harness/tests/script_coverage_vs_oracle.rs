//! Slice S5: script-layer differential probes for natives that no other harness test names
//! (rank/link comparison predicates, previous-state predicates, count-limit use/restore,
//! `SetAbsoluteRange`, `Group.KeepAlive/DeleteGroup`, `Duel.IsPlayerCanDraw`). Same method as
//! `script_vs_oracle.rs`: each probe runs in the C++ oracle and in the Rust core over the same
//! cards and every `Debug.Message` / error log line must match. No `process()` is involved.

use ocg_harness::corpus::Corpus;
use ocg_harness::oracle::OracleLib;
use ocg_harness::rust_core::CorpusHost;
use ocgcore::api::{Duel, Host, LogKind, NewCard, PlayerConfig};
use ocgcore::types::{Location, Player, Position};
use std::borrow::Cow;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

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
    .unwrap()
    .with_card_scripts_hidden();
    Some((OracleLib::load(&lib).unwrap(), corpus))
}

/// A corpus host that also records the log.
struct Recording {
    inner: CorpusHost,
    log: Rc<RefCell<Vec<String>>>,
}

impl Host for Recording {
    fn card_data(&mut self, code: u32) -> Option<ocgcore::api::CardData> {
        self.inner.card_data(code)
    }
    fn load_script(&mut self, name: &str) -> Option<Cow<'_, [u8]>> {
        self.inner.load_script(name)
    }
    fn log(&mut self, _kind: LogKind, message: &str) {
        self.log.borrow_mut().push(message.to_owned());
    }
}

/// A few real cards of different kinds, placed in different locations: (team, code index, location, sequence, position).
const PLACEMENT: [(u8, usize, u32, u32, u32); 8] = [
    (0, 0, 0x04, 0, 0x1),
    (0, 1, 0x04, 2, 0x4),
    (0, 2, 0x08, 1, 0x1),
    (0, 3, 0x02, 0, 0x1),
    (1, 4, 0x04, 1, 0x1),
    (1, 5, 0x10, 0, 0x1),
    (1, 6, 0x01, 0, 0x8),
    (0, 7, 0x01, 0, 0x8),
];

/// Runs each probe in both cores and compares the log lines.
fn compare(probes: &[(&str, &str)]) {
    let Some((lib, corpus)) = setup() else { return };
    // one monster of each broad kind, the rest spells/traps/others
    let mut codes: Vec<u32> = corpus.codes().filter(|c| *c > 100_000).collect();
    codes.sort_unstable();
    let pick = |pred: &dyn Fn(&ocg_harness::corpus::CardRow) -> bool, skip: usize| -> u32 {
        *codes
            .iter()
            .filter(|c| pred(&corpus.card(**c).unwrap()))
            .nth(skip)
            .unwrap()
    };
    let chosen = [
        pick(
            &|r| r.typ & 0x1 != 0 && r.typ & 0x20 == 0 && r.level == 4,
            3,
        ),
        pick(&|r| r.typ & 0x1 != 0 && r.typ & 0x20 != 0, 1),
        pick(&|r| r.typ & 0x2 != 0 && r.typ & 0x1 == 0, 2),
        pick(&|r| r.typ & 0x1 != 0 && r.level == 7, 5),
        pick(
            &|r| r.typ & 0x1 != 0 && r.typ & 0x20 == 0 && r.level == 3,
            8,
        ),
        pick(&|r| r.typ & 0x4 != 0, 4),
        pick(&|r| r.typ & 0x1 != 0 && r.attack > 2000, 6),
        pick(&|r| r.typ & 0x1 != 0 && r.level == 2, 9),
    ];
    for (name, probe) in probes {
        // OCG_PROBE_LINES=n runs only the first n lines of each probe (to bisect a crash)
        let truncated: String;
        let probe = match std::env::var("OCG_PROBE_LINES")
            .ok()
            .and_then(|n| n.parse::<usize>().ok())
        {
            Some(n) => {
                truncated = probe.lines().take(n).collect::<Vec<_>>().join("\n");
                truncated.as_str()
            }
            None => probe,
        };
        let (status, duel) = lib.create_duel(&corpus, [1, 2, 3, 4], 0);
        assert_eq!(status, 0);
        let mut oracle = duel.unwrap();
        assert!(oracle.load_script("constant.lua"), "{:?}", oracle.logs());
        let cfg = PlayerConfig {
            life_points: 8000,
            starting_draw: 5,
            draw_per_turn: 1,
        };
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut rust = Duel::builder(Recording {
            inner: CorpusHost(corpus.clone()),
            log: log.clone(),
        })
        .seed([1, 2, 3, 4])
        .player(Player::One, cfg)
        .player(Player::Two, cfg)
        .build()
        .unwrap();
        let constants = corpus.script("constant.lua").unwrap();
        assert!(
            rust.load_script("constant.lua", &constants),
            "{:?}",
            log.borrow()
        );
        for &(team, idx, loc, seq, pos) in &PLACEMENT {
            oracle.new_card(team, chosen[idx], team, loc, seq, pos);
            let t = Player::from_id(team).unwrap();
            rust.new_card(NewCard {
                team: t,
                duelist: 0,
                controller: t,
                code: chosen[idx],
                location: Location::from_bits_truncate(loc as u8),
                sequence: seq,
                position: Position::from_bits_truncate(pos as u8),
            })
            .unwrap();
        }
        let before = (oracle.logs().len(), log.borrow().len());
        let (o_ok, r_ok) = (
            oracle.exec(probe, "=probe"),
            rust.load_script("=probe", probe.as_bytes()),
        );
        let (o_log, r_log) = (
            oracle.logs()[before.0..].to_vec(),
            log.borrow()[before.1..].to_vec(),
        );
        if let Some(i) = (0..o_log.len().max(r_log.len())).find(|&i| o_log.get(i) != r_log.get(i)) {
            panic!("{name}: first difference at line {i}\noracle: {:?}\nrust:   {:?}\n(oracle {} lines, rust {} lines)", o_log.get(i), r_log.get(i), o_log.len(), r_log.len());
        }
        assert_eq!(
            o_log, r_log,
            "{name}: log differs\noracle: {o_log:#?}\nrust:   {r_log:#?}"
        );
        assert_eq!(o_ok, r_ok, "{name}: load result differs");
        if std::env::var_os("OCG_PROBE_PRINT").is_some() {
            eprintln!("{name}:\n{}", o_log.join("\n"));
        }
        assert!(!o_log.is_empty(), "{name}: the probe printed nothing");
        assert!(o_ok, "{name}: the probe itself failed: {o_log:?}");
    }
}

/// A helper every probe starts with: all cards of both players, in a stable order.
const PRELUDE: &str = "
local function all() return Duel.GetFieldGroup(0, 0xff, 0xff) end
local function msg(...) local t = {} for i = 1, select('#', ...) do t[#t+1] = tostring((select(i, ...))) end Debug.Message(table.concat(t, ' ')) end
";

#[test]
fn rank_link_predicates_and_previous_state_match_the_oracle() {
    compare(&[(
        "rank link previous",
        &format!(
            "{PRELUDE}
local g = all()
local c = g:GetFirst()
while c do
  msg('c', c:GetCode(), c:IsRank(4), c:IsRank(4, 3, 8), c:IsRank(0), c:IsRankBelow(4), c:IsRankAbove(4), c:IsRankBelow(0), c:IsRankAbove(0))
  msg('l', c:IsLink(1), c:IsLink(1, 2, 3), c:IsLinkBelow(2), c:IsLinkAbove(2), c:IsLinkBelow(0), c:IsLinkAbove(0))
  msg('p', c:IsPublic(), c:IsPreviousPosition(0x1), c:IsPreviousPosition(0x1 | 0x4), c:IsPreviousControler(0), c:IsPreviousControler(1), c:IsPreviousLocation(0x4), c:IsPreviousLocation(0x1f))
  msg('s', c:GetSummonPlayer(), c:IsSummonPlayer(0), c:IsSummonPlayer(1))
  c = g:GetNext()
end
local f = g:GetFirst()
msg('bad', pcall(f.IsRank, f, 'x'))
msg('bad2', pcall(f.IsPreviousLocation, f))
msg('bad3', pcall(f.IsLinkBelow, f))
"
        ),
    )]);
}

#[test]
fn unsummonable_flag_matches_the_oracle() {
    // `IsSummonable`/`IsMSetable` are not probed here: outside `process` upstream's
    // `core.reason_player` is PLAYER_NONE, and `is_can_be_summoned(2, ...)` indexes the
    // two-player arrays out of bounds (the oracle's answer is incidental, Rust answers false).
    compare(&[(
        "enable unsummonable",
        &format!(
            "{PRELUDE}
local g = all()
local c = g:GetFirst()
while c do
  msg('b', c:GetCode(), c:IsHasEffect(336) ~= nil, c:GetCardEffect(336) == nil)
  c:EnableUnsummonable()
  c:EnableUnsummonable()
  local own = {{c:GetOwnEffects()}} local oe = own[#own]
  msg('dbg', #own, oe and oe:GetCode(), oe and oe:GetHandler() == c, oe and oe:GetOwner() == c, oe and oe:GetType(), oe and oe:GetOwnerPlayer())
  local e = c:IsHasEffect(336)
  msg('a', c:GetCode(), c:GetControler(), c:GetLocation(), c:GetSequence(), c:GetPosition(), e ~= nil, e and e:GetType(), e and e:GetProperty(), e and e:GetOwner() == c, c:IsSpecialSummonable())
  c = g:GetNext()
end
"
        ),
    )]);
}

#[test]
fn count_limit_use_and_restore_match_the_oracle() {
    compare(&[(
        "count limit",
        &format!(
            "{PRELUDE}
local host = Duel.GetFieldGroup(0, 0x4, 0):GetFirst()
local function show(tag, e) local a, b = e:GetCountLimit() msg(tag, a, b) end
local plain = Effect.CreateEffect(host) plain:SetType(0x1) plain:SetCode(1) plain:SetCountLimit(3)
local oath = Effect.CreateEffect(host) oath:SetType(0x1) oath:SetCode(2) oath:SetCountLimit(2, 0, 0x10000)
for _, e in ipairs({{plain, oath}}) do
  show('start', e)
  e:UseCountLimit(0) show('use1', e)
  e:UseCountLimit(0, 2) show('use2', e)
  e:UseCountLimit(0, 5) show('use5', e)
  e:RestoreCountLimit(0) show('rest1', e)
  e:RestoreCountLimit(0, 9) show('rest9', e)
  e:UseCountLimit(0, 1, true) show('useoath', e)
  e:RestoreCountLimit(0, 1, true) show('restoath', e)
  e:UseCountLimit(1) show('use p1', e)
  e:RestoreCountLimit(1, 2) show('rest p1', e)
end
msg('noarg', pcall(plain.UseCountLimit, plain))
msg('noarg2', pcall(plain.RestoreCountLimit, plain))
"
        ),
    )]);
}

#[test]
fn absolute_range_matches_the_oracle() {
    compare(&[(
        "absolute range",
        &format!(
            "{PRELUDE}
local host = Duel.GetFieldGroup(0, 0x4, 0):GetFirst()
local e = Effect.CreateEffect(host) e:SetType(0x2) e:SetCode(263)
for _, a in ipairs({{{{0, 1, 0}}, {{1, 0x1f, 0x3}}, {{0, 0, 0}}, {{1, 0xffffffff, 0}}, {{1, 0x7f, 0x7f}}}}) do
  e:SetAbsoluteRange(a[1], a[2], a[3])
  local s, o = e:GetTargetRange()
  msg('abs', a[1], a[2], a[3], s, o, e:IsHasProperty(0x80000), e:GetProperty())
end
msg('noarg', pcall(e.SetAbsoluteRange, e))
"
        ),
    )]);
}

#[test]
fn group_keepalive_and_delete_match_the_oracle() {
    compare(&[(
        "keepalive delete",
        &format!(
            "{PRELUDE}
local g = all()
local k = g:KeepAlive()
msg('same', k == g, k:GetCount(), rawequal(k, g))
msg('del', g:DeleteGroup(), k:GetCount())
local n = Group.CreateGroup()
n:KeepAlive() n:DeleteGroup()
msg('empty', n:GetCount(), n:KeepAlive() == n)
local c = Group.FromCards(g:GetFirst())
c:DeleteGroup()
msg('after', c:GetCount(), c:IsContains(g:GetFirst()))
"
        ),
    )]);
}

#[test]
fn can_draw_checks_match_the_oracle() {
    compare(&[(
        "can draw",
        &format!(
            "{PRELUDE}
for _, p in ipairs({{0, 1}}) do
  msg('d', p, Duel.IsPlayerCanDraw(p), Duel.IsPlayerCanDraw(p, 0), Duel.IsPlayerCanDraw(p, 1), Duel.IsPlayerCanDraw(p, 2), Duel.IsPlayerCanDraw(p, 100))
end
msg('bad', pcall(Duel.IsPlayerCanDraw, 2))
local host = Duel.GetFieldGroup(0, 0x4, 0):GetFirst()
local e = Effect.CreateEffect(host) e:SetType(0x2) e:SetCode(25) e:SetProperty(0x800) e:SetTargetRange(1, 0)
host:RegisterEffect(e)
for _, p in ipairs({{0, 1}}) do msg('cd', p, Duel.IsPlayerCanDraw(p), Duel.IsPlayerCanDraw(p, 3)) end
"
        ),
    )]);
}

#[test]
fn core_built_effects_are_visible_to_scripts_like_in_the_oracle() {
    // Gemini, counter-permit and counter-limit effects are created by the core; scripts must see
    // them as Effect objects in `GetOwnEffects`/`GetCardEffect`.
    compare(&[(
        "core built effects",
        &format!(
            "{PRELUDE}
local g = Duel.GetFieldGroup(0, 0x4, 0)
local c = g:GetFirst()
c:EnableGeminiState()
c:EnableCounterPermit(0x1)
c:SetCounterLimit(0x1, 3)
local own = {{c:GetOwnEffects()}}
msg('n', #own)
for i, e in ipairs(own) do msg('e', i, e:GetCode(), e:GetType(), e:GetProperty(), e:GetOwner() == c, e:GetHandler() == c) end
msg('card', c:IsGeminiState())
"
        ),
    )]);
}
