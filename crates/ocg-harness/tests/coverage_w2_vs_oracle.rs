//! Slice W2: upstream `card::*`, `duel::*`, `interpreter::*` and `Debug.*` items that had no Rust tag or test.
//!
//! Same method as `script_vs_oracle.rs`: the same probe scripts run in the C++ oracle and in the Rust core over the same
//! cards, and every `Debug.Message` / error log line must match; probes that touch the message stream (`Debug.Reload*`,
//! `Card.SetTurnCounter`) also compare the bytes the duel queued. A probe that prints nothing fails, so a probe that
//! exercises nothing cannot pass vacuously.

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

/// (team, index into the chosen cards, location, sequence, position)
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

struct Probe<'a> {
    name: &'a str,
    script: &'a str,
    /// `(index into the chosen cards, script text)`: a card script both cores serve for that card.
    card_scripts: &'a [(usize, &'a str)],
    /// Also compare the framed messages the duel queued while the probe ran.
    messages: bool,
}

fn probe<'a>(name: &'a str, script: &'a str) -> Probe<'a> {
    Probe {
        name,
        script,
        card_scripts: &[],
        messages: false,
    }
}

const PRELUDE: &str = "
local function all() return Duel.GetFieldGroup(0, 0xff, 0xff) end
local function msg(...) local t = {} for i = 1, select('#', ...) do t[#t+1] = tostring((select(i, ...))) end Debug.Message(table.concat(t, ' ')) end
local function each(g, f) local c = g:GetFirst() while c do f(c) c = g:GetNext() end end
local function cards() local t = {} each(all(), function(c) t[#t+1] = c end) return t end
";

fn run(probes: &[Probe]) {
    let Some((lib, base)) = setup() else { return };
    let mut codes: Vec<u32> = base.codes().filter(|c| *c > 100_000).collect();
    codes.sort_unstable();
    let pick = |pred: &dyn Fn(&ocg_harness::corpus::CardRow) -> bool, skip: usize| -> u32 {
        *codes
            .iter()
            .filter(|c| pred(&base.card(**c).unwrap()))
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
    for p in probes {
        let mut corpus = base.clone();
        for (idx, text) in p.card_scripts {
            let code = chosen[*idx];
            corpus = corpus.with_script(
                &format!("c{code}.lua"),
                &format!(
                    "local s = self_table\n{}",
                    text.replace("CODE", &code.to_string())
                ),
            );
        }
        let script = p
            .script
            .replace("CODE7", &chosen[7].to_string())
            .replace("CODE0", &chosen[0].to_string());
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
        if p.messages {
            let _ = (oracle.messages(), rust.take_messages());
        }
        let before = (oracle.logs().len(), log.borrow().len());
        let (o_ok, r_ok) = (
            oracle.exec(&script, "=probe"),
            rust.load_script("=probe", script.as_bytes()),
        );
        let (o_log, r_log) = (
            oracle.logs()[before.0..].to_vec(),
            log.borrow()[before.1..].to_vec(),
        );
        if let Some(i) = (0..o_log.len().max(r_log.len())).find(|&i| o_log.get(i) != r_log.get(i)) {
            panic!("{}: first difference at line {i}\noracle: {:?}\nrust:   {:?}\n(oracle {} lines, rust {} lines)\nall oracle: {o_log:#?}\nall rust: {r_log:#?}", p.name, o_log.get(i), r_log.get(i), o_log.len(), r_log.len());
        }
        assert_eq!(o_ok, r_ok, "{}: load result differs", p.name);
        if p.messages {
            assert_eq!(
                oracle.messages(),
                rust.take_messages(),
                "{}: the queued messages differ",
                p.name
            );
        }
        if std::env::var_os("OCG_PROBE_PRINT").is_some() {
            eprintln!("{}:\n{}", p.name, o_log.join("\n"));
        }
        assert!(!o_log.is_empty(), "{}: the probe printed nothing", p.name);
        assert!(o_ok, "{}: the probe itself failed: {o_log:?}", p.name);
    }
}

/// `Card:SetUniqueOnField` with a function (`card::check_unique_code` with `unique_code == 1`, `unique_function`): the
/// predicate is called by `Card:CheckUniqueOnField`, in the oracle's order and with its error handling.
#[test]
fn set_unique_on_field_with_a_function_matches_the_oracle() {
    run(&[
        probe(
            "predicate returns a boolean",
            &format!(
                "{PRELUDE}
local mz = Duel.GetFieldGroup(0, LOCATION_MZONE, 0)
local c = mz:GetFirst()
local calls = 0
c:SetUniqueOnField(1, 1, function(tc) calls = calls + 1 msg('pred', tc:GetCode(), tc:GetControler()) return tc:IsType(TYPE_MONSTER) end, LOCATION_MZONE)
msg('after set', calls)
msg('check p0', c:CheckUniqueOnField(0, LOCATION_MZONE), calls)
msg('check p1', c:CheckUniqueOnField(1, LOCATION_MZONE), calls)
msg('check szone', c:CheckUniqueOnField(0, LOCATION_SZONE), calls)
local other = mz:GetNext()
msg('other', other:CheckUniqueOnField(0, LOCATION_MZONE), calls)
msg('other ignore', other:CheckUniqueOnField(0, LOCATION_MZONE, c), calls)
"
            ),
        ),
        probe(
            "predicate returns numbers and nil",
            &format!(
                "{PRELUDE}
local c = Duel.GetFieldGroup(0, LOCATION_MZONE, 0):GetFirst()
local n = 0
c:SetUniqueOnField(1, 0, function(tc) n = n + 1 if n % 3 == 0 then return nil elseif n % 3 == 1 then return 0 else return 7 end end, LOCATION_MZONE)
for i = 1, 4 do msg('round', i, c:CheckUniqueOnField(0, LOCATION_MZONE), n) end
"
            ),
        ),
        probe(
            "predicate raises",
            &format!(
                "{PRELUDE}
local c = Duel.GetFieldGroup(0, LOCATION_MZONE, 0):GetFirst()
c:SetUniqueOnField(1, 1, function(tc) error('boom ' .. tc:GetCode()) end, LOCATION_MZONE)
msg('check', c:CheckUniqueOnField(0, LOCATION_MZONE))
msg('check again', c:CheckUniqueOnField(1, LOCATION_MZONE))
"
            ),
        ),
        probe(
            "code and function side by side, bad arguments",
            &format!(
                "{PRELUDE}
local c = Duel.GetFieldGroup(0, LOCATION_MZONE, 0):GetFirst()
msg(pcall(c.SetUniqueOnField, c, 1, 1))
msg(pcall(c.SetUniqueOnField, c, 1, 1, 'x'))
c:SetUniqueOnField(1, 1, c:GetCode(), LOCATION_MZONE)
msg('code', c:CheckUniqueOnField(0, LOCATION_MZONE))
c:SetUniqueOnField(1, 1, function(tc) return tc == c end, LOCATION_MZONE)
msg('function replaces the code', c:CheckUniqueOnField(0, LOCATION_MZONE))
"
            ),
        ),
    ]);
}

/// `card::is_capable_cost_to_grave`, `is_capable_cost_to_hand`, `is_capable_cost_to_deck`, `is_capable_cost_to_extra`,
/// `is_removeable_as_cost`: with and without redirect and cost-restriction effects, a reason effect and a player.
#[test]
fn as_cost_predicates_match_the_oracle() {
    run(&[probe(
        "as cost",
        &format!(
            "{PRELUDE}
local function dump(tag)
  local t = {{}}
  for i, c in ipairs(cards()) do
    t[#t+1] = i .. ':' .. table.concat({{
      tostring(c:IsAbleToGraveAsCost()), tostring(c:IsAbleToHandAsCost()), tostring(c:IsAbleToDeckAsCost()),
      tostring(c:IsAbleToExtraAsCost()), tostring(c:IsAbleToDeckOrExtraAsCost()), tostring(c:IsAbleToRemoveAsCost()),
      tostring(c:IsAbleToRemoveAsCost(POS_FACEDOWN)), tostring(c:IsAbleToGraveAsCost(1)), tostring(c:IsAbleToHandAsCost(1)),
      tostring(c:IsAbleToRemoveAsCost(POS_FACEUP, 1))}}, ',')
  end
  msg(tag, table.concat(t, ' '))
end
dump('plain')
local cs = cards()
local function single(c, code, value, flag)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE)
  e:SetCode(code)
  if flag then e:SetProperty(flag) end
  if value then e:SetValue(value) end
  c:RegisterEffect(e)
  return e
end
-- a leave-field redirect to the banished zone on the field monsters, a to-grave redirect on the others
for i, c in ipairs(cs) do
  if c:IsOnField() then single(c, EFFECT_LEAVE_FIELD_REDIRECT, LOCATION_REMOVED, EFFECT_FLAG_CANNOT_DISABLE) end
end
dump('leave field redirect to removed')
for i, c in ipairs(cs) do
  if i % 2 == 0 then single(c, EFFECT_TO_GRAVE_REDIRECT, LOCATION_REMOVED, EFFECT_FLAG_CANNOT_DISABLE) end
  if i % 3 == 0 then single(c, EFFECT_TO_HAND_REDIRECT, LOCATION_GRAVE, EFFECT_FLAG_CANNOT_DISABLE) end
end
dump('destination redirects')
for i, c in ipairs(cs) do
  if i == 1 then single(c, EFFECT_CANNOT_USE_AS_COST, 1, EFFECT_FLAG_CANNOT_DISABLE) end
  if i == 3 then single(c, EFFECT_CANNOT_TO_GRAVE_AS_COST, 1, EFFECT_FLAG_CANNOT_DISABLE) end
  if i == 5 then single(c, EFFECT_CANNOT_TO_HAND, 1, EFFECT_FLAG_CANNOT_DISABLE) end
  if i == 6 then single(c, EFFECT_CANNOT_REMOVE, function(e, c, pos, p, r, re) Debug.Message('cannot remove value ' .. tostring(pos) .. ' ' .. tostring(p) .. ' ' .. tostring(r) .. ' ' .. tostring(re ~= nil)) return false end, EFFECT_FLAG_CANNOT_DISABLE) end
  if i == 7 then single(c, EFFECT_CANNOT_TO_DECK, function(e, c, p, r, re) Debug.Message('cannot deck value ' .. tostring(p) .. ' ' .. tostring(r) .. ' ' .. tostring(re ~= nil)) return false end, EFFECT_FLAG_CANNOT_DISABLE) end
end
dump('cost restrictions')
-- the reason effect argument reaches the value functions
local re = single(cs[8], EFFECT_UPDATE_ATTACK, 100)
msg('with reason effect', cs[6]:IsAbleToRemoveAsCost(POS_FACEUP, 0, re), cs[7]:IsAbleToDeckAsCost(0, re), cs[7]:IsAbleToExtraAsCost(1, re), cs[2]:IsAbleToDeckOrExtraAsCost(0, re))
"
        ),
    )]);
}

/// `card::is_not_tuner` (with the summon context of `get_type` and `EFFECT_NONTUNER`) and the `is_can_be_*_material`
/// family.
#[test]
fn tuner_and_material_predicates_match_the_oracle() {
    run(&[probe(
        "tuner and material",
        &format!(
            "{PRELUDE}
local cs = cards()
local function line(tag, f) local t = {{}} for i, c in ipairs(cs) do t[#t+1] = tostring(f(c)) end msg(tag, table.concat(t, ',')) end
local sc = cs[2]
line('not tuner', function(c) return c:IsNotTuner(sc, 0) end)
local function single(c, code, value)
  local e = Effect.CreateEffect(c)
  e:SetType(EFFECT_TYPE_SINGLE)
  e:SetCode(code)
  e:SetProperty(EFFECT_FLAG_CANNOT_DISABLE)
  if value ~= nil then e:SetValue(value) end
  c:RegisterEffect(e)
  return e
end
for i, c in ipairs(cs) do if c:IsType(TYPE_MONSTER) then single(c, EFFECT_ADD_TYPE, TYPE_TUNER) end end
line('tuners', function(c) return c:IsType(TYPE_TUNER) end)
line('not tuner (all tuners)', function(c) return c:IsNotTuner(sc, 0) end)
single(cs[1], EFFECT_NONTUNER, 1)
single(cs[3], EFFECT_NONTUNER)
single(cs[4], EFFECT_NONTUNER, function(e, scard) Debug.Message('nontuner value ' .. scard:GetCode()) return scard == sc end)
single(cs[7], EFFECT_NONTUNER, 0)
line('not tuner (nontuner effects)', function(c) return c:IsNotTuner(sc, 0) end)
line('not tuner (other summoner)', function(c) return c:IsNotTuner(cs[1], 1) end)
line('fusion', function(c) return c:IsCanBeFusionMaterial(sc, SUMMON_TYPE_FUSION, 0) end)
line('fusion nil', function(c) return c:IsCanBeFusionMaterial(nil) end)
line('synchro', function(c) return c:IsCanBeSynchroMaterial(sc, nil) end)
line('ritual', function(c) return c:IsCanBeRitualMaterial(sc, 0) end)
line('xyz', function(c) return c:IsCanBeXyzMaterial(sc, 0, REASON_XYZ + REASON_MATERIAL) end)
line('xyz effect', function(c) return c:IsCanBeXyzMaterial(sc, 1, REASON_EFFECT) end)
line('link', function(c) return c:IsCanBeLinkMaterial(sc, 0) end)
line('generic fusion', function(c) return c:IsCanBeMaterial(SUMMON_TYPE_FUSION, sc, 0) end)
line('generic synchro', function(c) return c:IsCanBeMaterial(SUMMON_TYPE_SYNCHRO, sc, 0) end)
line('generic ritual', function(c) return c:IsCanBeMaterial(SUMMON_TYPE_RITUAL, sc, 0) end)
line('generic xyz', function(c) return c:IsCanBeMaterial(SUMMON_TYPE_XYZ, sc, 0) end)
line('generic link', function(c) return c:IsCanBeMaterial(SUMMON_TYPE_LINK, sc, 0) end)
line('generic special', function(c) return c:IsCanBeMaterial(SUMMON_TYPE_SPECIAL, sc, 1) end)
-- a type that depends on the summon context: only visible to a Synchro Summon
local e = single(cs[5], EFFECT_REMOVE_TYPE, TYPE_MONSTER)
e:SetOperation(function(e, scard, sumtype, tp) Debug.Message('type op ' .. tostring(sumtype)) return sumtype == SUMMON_TYPE_SYNCHRO end)
line('synchro after conditional type', function(c) return c:IsCanBeSynchroMaterial(sc, nil) end)
line('xyz after conditional type', function(c) return c:IsCanBeXyzMaterial(sc, 0, REASON_XYZ + REASON_MATERIAL) end)
line('link after conditional type', function(c) return c:IsCanBeLinkMaterial(sc, 0) end)
"
        ),
    )]);
}

/// `card::create_relation`, `release_relation`, `is_has_relation` (card and effect overloads), `clear_relate_effect`,
/// `get_counter`, `get_union_count`, `get_old_union_count`, `is_link_marker`, `is_capable_turn_set`,
/// `is_capable_change_position_by_effect`, `reset_effect_count`, `set_material`, `count_turn`.
#[test]
fn relations_counters_and_simple_card_functions_match_the_oracle() {
    run(&[Probe {
        name: "simple card functions",
        script: &format!(
            "{PRELUDE}
local cs = cards()
local a, b, c = cs[1], cs[2], cs[3]
-- card relations
msg('rel0', a:IsRelateToCard(b), b:IsRelateToCard(a))
a:CreateRelation(b, RESET_EVENT + RESETS_STANDARD)
msg('rel1', a:IsRelateToCard(b), b:IsRelateToCard(a), a:IsRelateToCard(c))
a:CreateRelation(c, 0)
a:ReleaseRelation(b)
msg('rel2', a:IsRelateToCard(b), a:IsRelateToCard(c))
-- effect relations without a chain
local e = Effect.CreateEffect(a)
e:SetType(EFFECT_TYPE_SINGLE) e:SetCode(EFFECT_UPDATE_ATTACK) e:SetValue(1)
local f = Effect.CreateEffect(b)
f:SetType(EFFECT_TYPE_SINGLE) f:SetCode(EFFECT_UPDATE_DEFENSE) f:SetValue(1)
msg('erel0', a:IsRelateToEffect(e), a:IsRelateToEffect(f))
a:CreateEffectRelation(e) a:CreateEffectRelation(f)
msg('erel1', a:IsRelateToEffect(e), a:IsRelateToEffect(f), b:IsRelateToEffect(e))
a:ReleaseEffectRelation(e)
msg('erel2', a:IsRelateToEffect(e), a:IsRelateToEffect(f))
a:ClearEffectRelation()
msg('erel3', a:IsRelateToEffect(e), a:IsRelateToEffect(f))
-- counters
msg('counters0', a:GetCounter(0x1), a:GetCounter(0x1002), a:HasCounters())
Debug.PreAddCounter(a, 0x1, 3)
Debug.PreAddCounter(a, 0x1002, 2)
Debug.PreAddCounter(a, 0x1, 1)
msg('counters1', a:GetCounter(0x1), a:GetCounter(0x2), a:GetCounter(0x1002), a:GetCounter(0x77), a:HasCounters())
-- union counts
msg('union', a:GetUnionCount())
-- link markers of every card, in every direction
local t = {{}}
for i, k in ipairs(cs) do
  local bits = {{}}
  for d = 0, 8 do bits[#bits+1] = tostring(k:IsLinkMarker(1 << d)) end
  t[#t+1] = table.concat(bits, '')
end
msg('markers', table.concat(t, ' '))
-- turn set / position change
local u = {{}}
for i, k in ipairs(cs) do u[#u+1] = tostring(k:IsCanTurnSet()) .. tostring(k:IsCanChangePosition()) end
msg('turnset', table.concat(u, ' '))
local ce = Effect.CreateEffect(a)
ce:SetType(EFFECT_TYPE_SINGLE) ce:SetCode(EFFECT_CANNOT_TURN_SET) ce:SetProperty(EFFECT_FLAG_CANNOT_DISABLE)
a:RegisterEffect(ce)
msg('turnset2', a:IsCanTurnSet(), b:IsCanTurnSet())
-- a count-limited effect recharges
local cl = Effect.CreateEffect(a)
cl:SetType(EFFECT_TYPE_SINGLE) cl:SetCode(EFFECT_UPDATE_ATTACK) cl:SetValue(10) cl:SetCountLimit(2)
a:RegisterEffect(cl)
msg('count', cl:CheckCountLimit(0))
cl:UseCountLimit(0) cl:UseCountLimit(0)
msg('count used', cl:CheckCountLimit(0))
-- material set
a:SetMaterial(Group.FromCards(b, c))
msg('materials', a:GetMaterialCount(), b:GetReasonCard() == a, c:GetReasonCard() == a)
a:SetMaterial(nil)
msg('materials cleared', a:GetMaterialCount())
-- turn counter
a:SetTurnCounter(3)
msg('turn counter', a:GetTurnCounter())
",
        ),
        card_scripts: &[],
        messages: true,
    }]);
}

/// `card::copy_effect`, `replace_effect`, `recreate` and `duel::delete_effect`: the effects a copy refuses to register
/// (`EFFECT_FLAG_UNCOPYABLE`) are deleted afterwards, so a script still holding one sees a deleted object.
#[test]
fn copy_and_replace_effect_delete_the_uncopied_effects_like_the_oracle() {
    let src = "
function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_SINGLE)
  e1:SetCode(EFFECT_UPDATE_ATTACK)
  e1:SetValue(500)
  e1:SetProperty(EFFECT_FLAG_UNCOPYABLE)
  c:RegisterEffect(e1)
  LAST_E1 = e1
  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_SINGLE)
  e2:SetCode(EFFECT_UPDATE_DEFENSE)
  e2:SetValue(300)
  c:RegisterEffect(e2)
  LAST_E2 = e2
end
";
    run(&[Probe {
        name: "copy and replace",
        script: &format!(
            "{PRELUDE}
local cs = cards()
local a = cs[1]
msg('before', a:GetAttack(), a:GetDefense(), LAST_E1 and LAST_E1:IsDeleted(), LAST_E2 and LAST_E2:IsDeleted())
local own1, own2 = LAST_E1, LAST_E2
msg('own effects', own1:IsDeleted(), own2:IsDeleted())
local id = a:CopyEffect(CODE7, RESET_EVENT + RESETS_STANDARD, 1)
msg('copy id', id, a:GetAttack(), a:GetDefense())
msg('copied e1 deleted', LAST_E1:IsDeleted(), 'e2 deleted', LAST_E2:IsDeleted())
msg('use deleted', pcall(function() return LAST_E1:GetCode() end))
msg('use kept', pcall(function() return LAST_E2:GetCode() end))
local id2 = a:ReplaceEffect(CODE7, RESET_EVENT + RESETS_STANDARD)
msg('replace id', id2, a:GetAttack(), a:GetDefense())
msg('replaced e1 deleted', LAST_E1:IsDeleted(), 'e2 deleted', LAST_E2:IsDeleted())
local b = cs[2]
msg('recreate', b:Recreate(CODE7), b:GetCode(), b:GetOriginalCode(), b:GetAttack(), b:GetDefense())
msg('recreate 0', b:Recreate(0))
msg('copy normal', a:CopyEffect(CODE0, RESET_EVENT, 1))
",
        ),
        card_scripts: &[(7, src), (0, "function s.initial_effect(c) end")],
        messages: false,
    }]);
}

/// `Debug.ReloadFieldBegin` (`duel::clear`), `Debug.ReloadFieldEnd` (`field::reload_field_info`), the queued
/// `MSG_RELOAD_FIELD` and the objects the clear deletes.
#[test]
fn debug_reload_field_matches_the_oracle() {
    run(&[
        Probe {
            name: "reload field",
            script: &format!(
                "{PRELUDE}
local g = all()
local first = g:GetFirst()
local e = Effect.CreateEffect(first)
e:SetType(EFFECT_TYPE_SINGLE) e:SetCode(EFFECT_UPDATE_ATTACK) e:SetValue(1)
first:RegisterEffect(e)
local count_before = g:GetCount()
msg('before', count_before, Duel.GetLP(0), e:IsDeleted())
Debug.ReloadFieldBegin(DUEL_ATTACK_FIRST_TURN, 4)
msg('deleted effect', e:IsDeleted(), g:GetCount(), #g)
msg('use deleted effect', pcall(function() return e:GetCode() end))
msg('after clear', all():GetCount(), Duel.GetLP(0), Duel.GetLP(1))
Debug.SetPlayerInfo(0, 4000, 3, 2)
Debug.SetPlayerInfo(1, 5000, 4, 1)
local a = Debug.AddCard(CODE0, 0, 0, LOCATION_MZONE, 1, POS_FACEUP_ATTACK)
local b = Debug.AddCard(CODE7, 0, 0, LOCATION_HAND, 0, POS_FACEDOWN)
local d = Debug.AddCard(CODE7, 1, 1, LOCATION_SZONE, 2, POS_FACEDOWN)
local x = Debug.AddCard(CODE0, 1, 1, LOCATION_GRAVE, 0, POS_FACEUP)
Debug.ReloadFieldEnd()
msg('after add', all():GetCount(), Duel.GetLP(0), Duel.GetLP(1), a:GetCode() == CODE0, a:GetLocation(), a:GetSequence())
msg('counts', Duel.GetFieldGroupCount(0, LOCATION_HAND, 0), Duel.GetFieldGroupCount(1, LOCATION_SZONE, 0), Duel.GetFieldGroupCount(1, LOCATION_GRAVE, 0))
",
            ),
            card_scripts: &[],
            messages: true,
        },
        Probe {
            name: "reload field with a duel rule and build flag",
            script: &format!(
                "{PRELUDE}
Debug.ReloadFieldBegin(DUEL_ATTACK_FIRST_TURN + DUEL_SIMPLE_AI, 5)
Debug.AddCard(CODE7, 0, 0, LOCATION_MZONE, 0, POS_FACEUP_ATTACK)
Debug.AddCard(CODE7, 1, 1, LOCATION_MZONE, 4, POS_FACEUP_DEFENSE)
Debug.ReloadFieldEnd()
Debug.ReloadFieldBegin(DUEL_ATTACK_FIRST_TURN, 2, true)
Debug.AddCard(CODE0, 1, 1, LOCATION_DECK, 0, POS_FACEDOWN)
Debug.ReloadFieldEnd()
Debug.ReloadFieldBegin(DUEL_ATTACK_FIRST_TURN)
Debug.ReloadFieldEnd()
msg('done', all():GetCount())
",
            ),
            card_scripts: &[],
            messages: true,
        },
    ]);
}

/// `Debug.CardToStringWrapper`, the `__tostring` of every `c<code>` class table.
#[test]
fn debug_card_to_string_wrapper_matches_the_oracle() {
    run(&[Probe {
        name: "card to string",
        script: &format!(
            "{PRELUDE}
local cs = cards()
local code = cs[1]:GetCode()
local class = _G['c' .. code]
msg('class table', tostring(class):match('^table: 0x%x+$') ~= nil)
msg('wrapper on a card', Debug.CardToStringWrapper(cs[1]):match('^userdata: 0x%x+$') ~= nil)
msg('wrapper on nil', Debug.CardToStringWrapper(nil))
msg('wrapper on a number', Debug.CardToStringWrapper(5))
msg('wrapper on a group', Debug.CardToStringWrapper(all()):match('^userdata: 0x%x+$') ~= nil)
function Debug.CardToString(c) return 'CARD ' .. c:GetCode() end
msg('defined', Debug.CardToStringWrapper(cs[1]), Debug.CardToStringWrapper(cs[2]))
msg('defined, not a card', Debug.CardToStringWrapper(all()):match('^userdata: 0x%x+$') ~= nil, Debug.CardToStringWrapper(nil))
function Debug.CardToString(c) return nil end
msg('returns nil', Debug.CardToStringWrapper(cs[1]))
function Debug.CardToString(c) return 1, 2, 3 end
msg('returns many', Debug.CardToStringWrapper(cs[1]))
Debug.CardToString = nil
msg('undefined again', Debug.CardToStringWrapper(cs[1]):match('^userdata: 0x%x+$') ~= nil)
",
        ),
        card_scripts: &[],
        messages: false,
    }]);
}

/// `Group.__gc` (`duel::delete_group`): groups nobody references are collected by Lua's own collector (scripts have no
/// `collectgarbage`), referenced ones survive.
#[test]
fn group_gc_matches_the_oracle() {
    run(&[probe(
        "group gc",
        &format!(
            "{PRELUDE}
local held = Group.CreateGroup()
for i = 1, 30000 do local tmp = Group.CreateGroup() tmp:Merge(all()) end
local kept = all():Clone()
for i = 1, 30000 do local tmp = Group.CreateGroup() tmp:Merge(kept) end
msg('after gc', held:GetCount(), kept:GetCount(), all():GetCount(), held:IsDeleted(), kept:IsDeleted())
held:Merge(kept)
msg('still usable', held:GetCount(), held:GetFirst():GetCode() == kept:GetFirst():GetCode())
"
        ),
    )]);
}
