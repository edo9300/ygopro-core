//! Differential test of the script layer: the same probe scripts run in the C++ oracle and in the
//! Rust core over the same cards, and every `Debug.Message` / error log line must match.
//! No `process()` is involved: scripts run directly against the freshly built duel.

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
fn card_getters_and_predicates_match_the_oracle() {
    compare(&[(
        "card state",
        &format!(
            "{PRELUDE}
local g = all()
msg('count', g:GetCount())
local c = g:GetFirst()
while c do
  msg('card', c:GetCode(), c:GetOriginalCode(), c:GetType(), c:GetOriginalType(), c:GetLevel(), c:GetRank(), c:GetAttribute(), c:GetRace(),
      c:GetAttack(), c:GetDefense(), c:GetBaseAttack(), c:GetBaseDefense(), c:GetOwner(), c:GetControler(), c:GetLocation(), c:GetSequence(), c:GetPosition())
  msg('orig', c:GetOriginalAttribute(), c:GetOriginalRace(), c:GetOriginalLevel(), c:GetOriginalRank(), c:GetLink(), c:GetLinkMarker(), c:GetOriginalLeftScale(), c:GetOriginalRightScale())
  msg('is', c:IsFaceup(), c:IsFacedown(), c:IsAttackPos(), c:IsDefensePos(), c:IsOnField(), c:IsLocation(0x4), c:IsLocation(0x8), c:IsLocation(0x2), c:IsControler(0), c:IsPosition(0x5))
  msg('is2', c:IsType(0x1), c:IsType(0x2), c:IsRace(0x1), c:IsAttribute(0x10), c:IsLevel(4), c:IsLevelBelow(4), c:IsLevelAbove(7), c:IsAttack(1800), c:IsAttackAbove(2000), c:IsDefense(0), c:IsStatus(0x1))
  msg('is3', c:IsCode(c:GetCode()), c:IsCode(1, 2), c:IsOriginalCode(c:GetCode()), c:IsOriginalType(0x1), c:IsOriginalRace(0x1), c:IsOriginalAttribute(0x10), c:IsReason(0x1), c:IsForbidden())
  local bits = {{}} for i = 0, 31 do if c:IsStatus(1 << i) then bits[#bits+1] = i end end msg('status', table.concat(bits, ','))
  msg('prev', c:GetPreviousControler(), c:GetPreviousLocation(), c:GetPreviousSequence(), c:GetPreviousPosition(), c:GetFieldID(), c:GetRealFieldID())
  c = g:GetNext()
end"
        ),
    )]);
}

#[test]
fn group_functions_match_the_oracle() {
    compare(&[(
        "groups",
        &format!(
            "{PRELUDE}
local g = all()
local cards = {{}}
local c = g:GetFirst()
while c do cards[#cards+1] = c c = g:GetNext() end
local function ids(grp) local t = {{}} local x = grp:GetFirst() while x do t[#t+1] = x:GetCode() x = grp:GetNext() end return table.concat(t, ',') end
msg('all', ids(g), g:GetCount(), #g)
local mons = g:Filter(Card.IsType, nil, 0x1)
msg('filter', ids(mons), mons:GetCount())
msg('filter_ex', ids(g:Filter(Card.IsType, cards[1], 0x1)), ids(g:Filter(Card.IsType, Group.FromCards(cards[1], cards[2]), 0x1)))
msg('count', g:FilterCount(Card.IsType, nil, 0x1), g:FilterCount(Card.IsLocation, cards[3], 0x4))
msg('exists', g:IsExists(Card.IsType, 1, nil, 0x1), g:IsExists(Card.IsType, 99, nil, 0x1), g:IsExists(Card.IsType, 1, g, 0x1))
local y, n = g:Split(Card.IsType, Group.FromCards(cards[7], cards[8]), 0x1)
msg('split', ids(y), ids(n))
local y2, n2 = g:Split(Card.IsType, cards[1], 0x1)
msg('split1', ids(y2), ids(n2))
msg('sum', g:GetSum(Card.GetLevel), g:GetBitwiseAnd(Card.GetAttack), g:GetBitwiseOr(Card.GetAttack))
local mg, mn = g:GetMinGroup(Card.GetAttack)
local xg, xn = g:GetMaxGroup(Card.GetAttack)
msg('minmax', ids(mg), mn, ids(xg), xn)
msg('search', g:SearchCard(Card.IsLocation, 0x10) and g:SearchCard(Card.IsLocation, 0x10):GetCode(), g:SearchCard(Card.IsLocation, 0x100))
local m1 = g:Clone():Match(Card.IsType, nil, 0x1) msg('match', ids(m1))
local m2 = g:Clone():Match(Card.IsType, Group.FromCards(cards[2], cards[3]), 0x1) msg('match_ex', ids(m2))
local m3 = g:Clone():Match(Card.IsType, Group.FromCards(Group.FromCards(cards[1]):GetFirst()), 0x1) msg('match_one', ids(m3))
local r1 = g:Clone():Remove(Card.IsType, nil, 0x1) msg('remove', ids(r1))
local r2 = g:Clone():Remove(Card.IsType, Group.FromCards(cards[1], cards[3]), 0x1) msg('remove_ex', ids(r2))
local r3 = g:Clone():Remove(Card.IsType, Group.FromCards(cards[1]), 0x1) msg('remove_ex1', ids(r3))
local sub = g:Clone():Sub(Group.FromCards(cards[2], cards[4])) msg('sub', ids(sub))
local a = Group.FromCards(cards[1], cards[2]); local b = Group.FromCards(cards[2], cards[3])
msg('ops', ids(a - b), (a == b), (a < b), (a <= b), a:Equal(a), g:Includes(a), a:Includes(g), g:IsContains(cards[2]), a:IsContains(cards[5]))
msg('take', a:TakeatPos(0) == cards[1], a:TakeatPos(5))
a:Merge(b) msg('merge', ids(a)) a:RemoveCard(cards[1]) msg('rem', ids(a)) a:Clear() msg('clear', a:GetCount())
msg('bad', pcall(function() return g:Filter(nil, nil) end))
msg('bad2', pcall(function() return g:Split(Card.IsType) end))
"
        ),
    )]);
}

#[test]
fn effect_functions_match_the_oracle() {
    compare(&[(
        "effects",
        &format!(
            "{PRELUDE}
local c = all():GetFirst()
local e = Effect.CreateEffect(c)
msg('fresh', e:GetCode(), e:GetType(), e:GetRange(), e:GetProperty(), e:GetCategory(), e:GetDescription(), e:GetOwnerPlayer(), e:GetHandler() == nil, e:GetOwner() == c)
msg('fresh2', e:GetFieldID(), e:GetLabel(), e:GetLabelObject() == nil, e:GetValue(), e:GetCondition() == nil, e:GetCountLimit())
msg('fresh3', e:GetReset())
e:SetCode(1234) e:SetType(0x10) e:SetRange(0x4) e:SetProperty(0x10, 0x2) e:SetCategory(0x30) e:SetDescription(99) e:SetHintTiming(5, 6)
e:SetTargetRange(1, 2) e:SetLabel(7, 8, 9) e:SetLabelObject(c) e:SetOwnerPlayer(1) e:SetCountLimit(2, {{555, 1}}, 8) e:SetReset(0x40000000, 3)
msg('set', e:GetCode(), e:GetType(), e:GetRange(), e:GetProperty(), e:GetCategory(), e:GetDescription(), e:GetOwnerPlayer())
msg('set2', e:GetTargetRange(), e:GetLabel(), e:GetLabelObject() == c, e:GetCountLimit())
msg('set3', e:GetReset(), e:GetHintTiming(), e:IsHasProperty(0x10), e:IsHasProperty(0x10, 0x4), e:IsHasProperty(0), e:IsHasCategory(0x20), e:IsHasType(0x10), e:IsHasType(0x1))
local f = function() return true end
e:SetCondition(f) e:SetTarget(f) e:SetCost(f) e:SetOperation(f) e:SetValue(f)
msg('fns', e:GetCondition() == f, e:GetTarget() == f, e:GetCost() == f, e:GetOperation() == f)
e:SetValue(5) msg('val', e:GetValue())
local d = e:Clone()
msg('clone', d ~= e, d:GetCode(), d:GetLabel(), d:GetHandler() == nil, d:GetFieldID(), d:GetCondition() == f, d:GetCountLimit())
msg('bad1', pcall(function() e:SetLabelObject(5) end))
msg('bad2', pcall(function() e:SetCountLimit(0) end))
msg('bad3', pcall(function() e:SetCountLimit(1, 0, 2) end))
msg('bad4', pcall(function() e:SetCondition(5) end))
local e2 = Effect.CreateEffect(c) e2:SetType(0x1) e2:SetCode(100) e2:SetValue(3)
msg('reg', c:RegisterEffect(e2), e2:GetHandler() == c, e2:GetFieldID(), e2:GetHandlerPlayer(), c:RegisterEffect(e2), e2:GetOwnerPlayer())
msg('reg2', pcall(function() return c:RegisterEffect(e) end))
"
        ),
    )]);
}

#[test]
fn duel_functions_match_the_oracle() {
    compare(&[(
        "duel",
        &format!(
            "{PRELUDE}
msg('lp', Duel.GetLP(0), Duel.GetLP(1), Duel.GetLP(2))
Duel.SetLP(0, 1234) Duel.SetLP(1, -5) Duel.SetLP(5, 7)
msg('lp2', Duel.GetLP(0), Duel.GetLP(1))
msg('turn', Duel.GetTurnPlayer(), Duel.IsTurnPlayer(0), Duel.IsTurnPlayer(1), Duel.GetTurnCount(), Duel.GetCurrentPhase(), Duel.IsMainPhase())
for _, a in ipairs({{{{0,0x4,0}},{{0,0x4,0x4}},{{0,0x1000,0x1000}},{{1,0x800,0}},{{0,0x2,0x2}},{{0,0x8,0}},{{0,0x100,0}},{{0,0x400,0}},{{0,0x10,0x10}},{{0,0x1,0x1}},{{0,0x20,0x20}},{{1,0xff,0xff}},{{2,0xff,0xff}},{{0,0,0}}}}) do
  msg('fg', a[1], a[2], a[3], Duel.GetFieldGroupCount(a[1], a[2], a[3]), Duel.GetFieldGroup(a[1], a[2], a[3]):GetCount())
end
msg('badlp', pcall(Duel.GetLP))
msg('loadscript', Duel.LoadScript('nonexistent.lua'), pcall(Duel.LoadScript, 'a/b.lua'), pcall(Duel.LoadScript, ''))
"
        ),
    )]);
}

#[test]
fn effect_modified_code_and_type_match_the_oracle() {
    compare(&[(
        "code and type effects",
        &format!(
            "{PRELUDE}
local g = all()
local cards = {{}}
local c = g:GetFirst()
while c do cards[#cards+1] = c c = g:GetNext() end
local function show(tag) for i, x in ipairs(cards) do msg(tag, i, x:GetCode(), x:GetType(), x:IsCode(111, 222), x:IsType(0x20), x:IsType(0x1)) end end
show('base')
local function single(card, code, value, props)
  local e = Effect.CreateEffect(card) e:SetType(0x1) e:SetCode(code) e:SetValue(value)
  if props then e:SetProperty(props) end
  msg('reg', code, card:RegisterEffect(e))
  return e
end
single(cards[1], 114, 111)
single(cards[2], 113, 222)
single(cards[3], 115, 0x20)
single(cards[4], 116, 0x1)
single(cards[5], 117, 0x4)
single(cards[6], 115, function(e, c) return c:GetType() & 0x2 ~= 0 and 0 or 0x40 end)
single(cards[7], 114, function(e, c) return c:GetCode() + 1 end)
single(cards[8], 115, 0x20) single(cards[8], 116, 0x1) single(cards[8], 117, 0x2)
show('effects')
local e9 = single(cards[1], 113, 222) show('again')
"
        ),
    )]);
}

#[test]
fn effect_modified_attribute_race_level_match_the_oracle() {
    compare(&[(
        "attribute race level effects",
        &format!(
            "{PRELUDE}
local g = all()
local cards = {{}}
local c = g:GetFirst()
while c do cards[#cards+1] = c c = g:GetNext() end
local function show(tag) for i, x in ipairs(cards) do msg(tag, i, x:GetAttribute(), x:GetRace(), x:GetLevel(), x:GetRank(), x:IsAttribute(0x20), x:IsRace(0x2000), x:IsLevel(5), x:IsLevelBelow(3)) end end
show('base')
local function single(card, code, value, props)
  local e = Effect.CreateEffect(card) e:SetType(0x1) e:SetCode(code) e:SetValue(value)
  if props then e:SetProperty(props) end
  msg('reg', code, card:RegisterEffect(e))
  return e
end
single(cards[1], 125, 0x20)
single(cards[2], 126, 0x20)
single(cards[3], 127, 0x40)
single(cards[4], 120, 0x2000)
single(cards[5], 121, 0x1) single(cards[5], 122, 0x4)
single(cards[6], 131, 5)
single(cards[7], 314, 2)
single(cards[8], 131, -3)
single(cards[1], 130, function(e, c) return c:GetCode() > 0 and 2 or 0 end, 0x20000):SetRange(0x4)
single(cards[2], 250, 1)
single(cards[3], 409, 1)
single(cards[4], 405, 1)
single(cards[5], 131, function(e, c) return c:GetLevel() + 1 end)
show('effects')
"
        ),
    )]);
}

#[test]
fn effect_modified_attack_and_defense_match_the_oracle() {
    compare(&[(
        "attack defense effects",
        &format!(
            "{PRELUDE}
local g = all()
local cards = {{}}
local c = g:GetFirst()
while c do cards[#cards+1] = c c = g:GetNext() end
local function show(tag) for i, x in ipairs(cards) do msg(tag, i, x:GetAttack(), x:GetDefense(), x:GetBaseAttack(), x:GetBaseDefense(), x:IsAttack(1800), x:IsDefense(1000), x:IsAttackAbove(1000), x:IsAttackBelow(2000), x:IsDefenseAbove(0), x:IsDefenseBelow(3000)) end end
show('base')
local function single(card, code, value, props)
  local e = Effect.CreateEffect(card) e:SetType(0x1) e:SetCode(code) e:SetValue(value)
  if props then e:SetProperty(props) end
  msg('reg', code, card:RegisterEffect(e))
  return e
end
local function ranged(card, code, value)
  local e = single(card, code, value, 0x20000) e:SetRange(0x4) return e
end
single(cards[1], 100, 500)
single(cards[2], 101, 3000)
single(cards[3], 102, 1234)
single(cards[4], 103, 2222)
single(cards[5], 104, -300) single(cards[5], 107, 800)
single(cards[6], 105, 100) single(cards[6], 106, function(e, c) return c:GetBaseAttack() + 7 end)
single(cards[7], 109, 0)
single(cards[8], 110, 0) single(cards[8], 100, 50)
ranged(cards[1], 102, 4321)
ranged(cards[2], 111, 9000)
ranged(cards[3], 108, 0) ranged(cards[3], 100, 200)
ranged(cards[4], 112, 777)
show('effects')
local f = Effect.CreateEffect(cards[1]) f:SetType(0x2) f:SetCode(100) f:SetRange(0x4) f:SetTargetRange(0x4, 0x4) f:SetValue(11)
msg('field', cards[1]:RegisterEffect(f))
show('field')
"
        ),
    )]);
}

#[test]
fn matching_queries_match_the_oracle() {
    compare(&[(
        "matching",
        &format!(
            "{PRELUDE}
local function order(g) local t = {{}} local c = g:GetFirst() while c do t[#t+1] = c:GetCode() c = g:GetNext() end return table.concat(t, ',') end
local mon = function(c, a) return c:IsType(0x1) and (a == nil or c:GetCode() ~= a) end
local locs = {{{{0,0x04,0}},{{0,0x04,0x04}},{{0,0x1e,0x1e}},{{1,0x7f,0x7f}},{{0,0x01,0x01}},{{0,0x02,0}},{{0,0x08,0x08}},{{2,0x7f,0}},{{0,0,0}},{{0,0x100,0}}}}
for i, a in ipairs(locs) do
  msg('grp', i, order(Duel.GetMatchingGroup(nil, a[1], a[2], a[3], nil)))
  msg('fn', i, order(Duel.GetMatchingGroup(mon, a[1], a[2], a[3], nil)))
  msg('cnt', i, Duel.GetMatchingGroupCount(mon, a[1], a[2], a[3], nil))
  local f = Duel.GetFirstMatchingCard(mon, a[1], a[2], a[3], nil)
  msg('first', i, f and f:GetCode())
  msg('ex', i, Duel.IsExistingMatchingCard(mon, a[1], a[2], a[3], 1, nil), Duel.IsExistingMatchingCard(mon, a[1], a[2], a[3], 3, nil))
end
local g = Duel.GetFieldGroup(0, 0x04, 0)
msg('exg', order(Duel.GetMatchingGroup(nil, 0, 0x7f, 0x7f, g)))
msg('exc', order(Duel.GetMatchingGroup(nil, 0, 0x7f, 0x7f, g:GetFirst())))
msg('args', order(Duel.GetMatchingGroup(mon, 0, 0x7f, 0x7f, nil, g:GetFirst():GetCode())))
msg('badf', pcall(Duel.GetMatchingGroup, 5, 0, 0x7f, 0x7f, nil))
msg('few', pcall(Duel.GetMatchingGroup, nil, 0, 0x7f))
"
        ),
    )]);
}

#[test]
fn field_card_and_deck_groups_match_the_oracle() {
    compare(&[(
        "field card",
        &format!(
            "{PRELUDE}
local function order(g) local t = {{}} local c = g:GetFirst() while c do t[#t+1] = c:GetCode() c = g:GetNext() end return table.concat(t, ',') end
for _, p in ipairs({{0, 1, 2}}) do
  for _, l in ipairs({{0x1,0x2,0x4,0x8,0x10,0x20,0x40,0x80,0x100,0x200,0x400,0x1000}}) do
    for s = 0, 7 do
      local c = Duel.GetFieldCard(p, l, s)
      msg('fc', p, l, s, c and c:GetCode())
    end
  end
end
for _, p in ipairs({{0, 1}}) do
  for _, n in ipairs({{0, 1, 2, 99}}) do
    msg('deck', p, n, order(Duel.GetDecktopGroup(p, n)), order(Duel.GetDeckbottomGroup(p, n)), order(Duel.GetExtraTopGroup(p, n)))
  end
end
msg('few', pcall(Duel.GetFieldCard, 0, 4))
"
        ),
    )]);
}

#[test]
fn location_counts_match_the_oracle() {
    compare(&[(
        "location count",
        &format!(
            "{PRELUDE}
local function show(tag)
  for _, p in ipairs({{0, 1}}) do
    for _, l in ipairs({{0x4, 0x8, 0x2}}) do
      msg(tag, p, l, Duel.GetLocationCount(p, l), Duel.GetLocationCount(p, l, 0), Duel.GetLocationCount(p, l, 1, 1, 0x0f), Duel.GetLocationCount(p, l, p, 1, 0x1))
    end
  end
  msg(tag, 'bad', Duel.GetLocationCount(2, 0x4))
end
show('plain')
local host = Duel.GetFieldGroup(0, 0x4, 0):GetFirst()
local function field(code, value, p, s, o, props, op)
  local e = Effect.CreateEffect(host) e:SetType(0x2) e:SetCode(code) e:SetProperty(props or 0x800)
  e:SetTargetRange(s, o) e:SetValue(value) e:SetRange(0x4)
  if op then e:SetOperation(op) end
  msg('reg', host:RegisterEffect(e))
  return e
end
field(263, 3, 0, 1, 0)
show('max3')
field(263, function(e, p, u, r) return 1 end, 0, 0, 1)
show('maxfn')
field(264, 2, 0, 1, 1)
show('smax')
field(265, 0x0c, 0, 1, 0)
show('forced')
field(265, function(e, p, u, r) return 0x1f0000 | 0x03 end, 0, 1, 1, 0x800, function() return true end)
show('forced2')
"
        ),
    )]);
}
