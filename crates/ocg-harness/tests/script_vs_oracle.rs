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
    let (lib, cs, cdb) = (r.join("oracle/build/libocgcore.so"), r.join("corpus/CardScripts"), r.join("corpus/BabelCDB/cards.cdb"));
    if !(lib.exists() && cs.exists() && cdb.exists()) {
        assert!(std::env::var_os("OCG_SKIP_ORACLE_TESTS").is_some(), "oracle or corpus missing: run oracle/build.sh and tools/fetch_corpus.sh");
        return None;
    }
    let corpus = Corpus::load(&[&cdb], vec![cs.clone(), cs.join("official"), cs.join("unofficial")]).unwrap().with_card_scripts_hidden();
    Some((OracleLib::load(&lib).unwrap(), corpus))
}

/// A corpus host that also records the log.
struct Recording<'a> {
    inner: CorpusHost<'a>,
    log: Rc<RefCell<Vec<String>>>,
}

impl Host for Recording<'_> {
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
        *codes.iter().filter(|c| pred(&corpus.card(**c).unwrap())).nth(skip).unwrap()
    };
    let chosen = [
        pick(&|r| r.typ & 0x1 != 0 && r.typ & 0x20 == 0 && r.level == 4, 3),
        pick(&|r| r.typ & 0x1 != 0 && r.typ & 0x20 != 0, 1),
        pick(&|r| r.typ & 0x2 != 0 && r.typ & 0x1 == 0, 2),
        pick(&|r| r.typ & 0x1 != 0 && r.level == 7, 5),
        pick(&|r| r.typ & 0x1 != 0 && r.typ & 0x20 == 0 && r.level == 3, 8),
        pick(&|r| r.typ & 0x4 != 0, 4),
        pick(&|r| r.typ & 0x1 != 0 && r.attack > 2000, 6),
        pick(&|r| r.typ & 0x1 != 0 && r.level == 2, 9),
    ];
    for (name, probe) in probes {
        let (status, duel) = lib.create_duel(&corpus, [1, 2, 3, 4], 0);
        assert_eq!(status, 0);
        let mut oracle = duel.unwrap();
        assert!(oracle.load_script("constant.lua"), "{:?}", oracle.logs());
        let cfg = PlayerConfig { life_points: 8000, starting_draw: 5, draw_per_turn: 1 };
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut rust = Duel::builder(Recording { inner: CorpusHost(&corpus), log: log.clone() })
            .seed([1, 2, 3, 4])
            .player(Player::One, cfg)
            .player(Player::Two, cfg)
            .build()
            .unwrap();
        let constants = corpus.script("constant.lua").unwrap();
        assert!(rust.load_script("constant.lua", &constants), "{:?}", log.borrow());
        for &(team, idx, loc, seq, pos) in &PLACEMENT {
            oracle.new_card(team, chosen[idx], team, loc, seq, pos);
            let t = Player::from_id(team).unwrap();
            rust.new_card(NewCard {
                team: t, duelist: 0, controller: t, code: chosen[idx],
                location: Location::from_bits_truncate(loc as u8), sequence: seq, position: Position::from_bits_truncate(pos as u8),
            })
            .unwrap();
        }
        let before = (oracle.logs().len(), log.borrow().len());
        let (o_ok, r_ok) = (oracle.exec(probe, "=probe"), rust.load_script("=probe", probe.as_bytes()));
        let (o_log, r_log) = (oracle.logs()[before.0..].to_vec(), log.borrow()[before.1..].to_vec());
        if let Some(i) = (0..o_log.len().max(r_log.len())).find(|&i| o_log.get(i) != r_log.get(i)) {
            panic!("{name}: first difference at line {i}\noracle: {:?}\nrust:   {:?}\n(oracle {} lines, rust {} lines)", o_log.get(i), r_log.get(i), o_log.len(), r_log.len());
        }
        assert_eq!(o_log, r_log, "{name}: log differs\noracle: {o_log:#?}\nrust:   {r_log:#?}");
        assert_eq!(o_ok, r_ok, "{name}: load result differs");
        assert!(!o_log.is_empty(), "{name}: the probe printed nothing");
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
  msg('prev', c:GetPreviousControler(), c:GetPreviousLocation(), c:GetPreviousSequence(), c:GetPreviousPosition(), c:GetFieldID(), c:GetRealFieldID())
  c = g:GetNext()
end"
        ),
    )]);
}
