//! A script function the core calls back (a filter, an operation value, an effect's condition) that raises: what is logged, and that the
//! call it was made from goes on with its own arguments.

use crate::api::{CardData, Duel, Host, LogKind, NewCard};
use crate::types::{Location, Player, Position};
use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

struct Logging(Rc<RefCell<Vec<String>>>);
impl Host for Logging {
    fn card_data(&mut self, code: u32) -> Option<CardData> {
        Some(CardData {
            code,
            card_type: 0x11,
            level: 4,
            ..CardData::default()
        })
    }
    fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
        None
    }
    fn log(&mut self, kind: LogKind, m: &str) {
        self.0.borrow_mut().push(format!("{kind:?}: {m}"));
    }
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_raising_callback_is_logged_with_its_traceback_and_counts_as_no_match() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut builder = Duel::builder(Logging(log.clone())).seed([1, 2, 3, 4]);
    for (sequence, code) in [11, 12, 13].into_iter().enumerate() {
        builder = builder.card(NewCard {
            team: Player::One,
            duelist: 0,
            controller: Player::One,
            code,
            location: Location::DECK,
            sequence: sequence as u32,
            position: Position::FACEDOWN_DEFENSE,
        });
    }
    let mut d = builder.build().unwrap();
    let script = b"
        local function broken_on_12(c, a, b)
            if c:GetCode() == 12 then error('filter') end
            return a + b == 3
        end
        matched = Duel.GetMatchingGroupCount(broken_on_12, 0, 1, 0, nil, 1, 2)
        exists = Duel.IsExistingMatchingCard(broken_on_12, 0, 1, 0, 2, nil, 1, 2) and 1 or 0
        local g = Duel.GetFieldGroup(0, 1, 0)
        kept = g:Filter(broken_on_12, nil, 1, 2):GetCount()
        sum = g:GetSum(function(c, k) if c:GetCode() == 12 then error('value') end return c:GetCode() * k end, 2)
        local e = Effect.CreateEffect(g:GetFirst())
        e:SetType(1); e:SetCode(100)
        e:SetCondition(function(e) error('condition') end)
        g:GetFirst():RegisterEffect(e)
        affected = g:GetFirst():IsHasEffect(100) and 1 or 0
    ";
    assert!(d.load_script("=t", script), "{:?}", log.borrow());
    let mut got = |name| d.script_global_integer(name).unwrap();
    assert_eq!((got("matched"), got("exists"), got("kept")), (2, 1, 2));
    assert_eq!((got("sum"), got("affected")), (48, 0));
    let raised = |kind: &str, line: u32, func: u32, from: &str, at: u32, what: &str| {
        [
            format!("{kind}: stack traceback:\n\t[C]: in function 'error'\n\tt:{line}: in function <t:{func}>\n\t[C]: in {from}\n\tt:{at}: in main chunk"),
            format!("{kind}: t:{line}: {what}"),
        ]
    };
    let expected = [
        raised(
            "FromScript",
            3,
            2,
            "field 'GetMatchingGroupCount'",
            6,
            "filter",
        ),
        raised(
            "FromScript",
            3,
            2,
            "field 'IsExistingMatchingCard'",
            7,
            "filter",
        ),
        raised("FromScript", 3, 2, "method 'Filter'", 9, "filter"),
        raised("FromScript", 10, 10, "method 'GetSum'", 10, "value"),
        raised("Error", 13, 13, "method 'IsHasEffect'", 15, "condition"),
    ];
    assert_eq!(*log.borrow(), expected.concat());
}
