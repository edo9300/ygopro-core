//! Slice Z2: the two Lua FFI gaps. (1) An allocation failure under a script's `pcall` is an ordinary `not enough memory` error in both
//! cores, also after natives ran, inside coroutines and inside effect operations; an unprotected one is a script error with the same
//! log line. (2) Table arguments (`Card:IsSetCard({...})`) are traversed the same way for sequences, holes and hash tables.
//! Each scenario runs in both cores with the same responses; message bytes and log lines must agree.

mod common;
use common::*;

const SPELL_HAND: Card = Card {
    team: 0,
    code: 0,
    location: 0x02,
    sequence: 0,
    position: 0x8,
};
const MZONE0: Card = Card {
    team: 0,
    code: 1,
    location: 0x04,
    sequence: 0,
    position: 0x1,
};

fn spell_script(body: &str) -> &'static str {
    let script = format!(
        "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_ACTIVATE)
  e1:SetCode(EVENT_FREE_CHAIN)
  e1:SetOperation(function(e, tp)
    local c = e:GetHandler()
    local mz = Duel.GetFieldGroup(tp, LOCATION_MZONE, 0):GetFirst()
    {body}
  end)
  c:RegisterEffect(e1)
end"
    );
    Box::leak(script.into_boxed_str())
}

fn scenario(name: &'static str, body: &str) {
    let cards: &'static [Card] = Box::leak(vec![SPELL_HAND, MZONE0].into_boxed_slice());
    let responses: &'static [Vec<u8>] =
        Box::leak(vec![resp(5), vec![0, 0x08, 0], AUTO_PASS.to_vec()].into_boxed_slice());
    run(&Scenario {
        name,
        script: spell_script(body),
        cards,
        responses,
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

/// Runs the scenario in a child of this test binary whose address space is limited (`ulimit -v`), so that a 2 GiB `string.rep`
/// (the largest this Lua accepts) really fails to allocate in both cores. The limit is process-wide, hence the child.
fn under_address_limit(test: &'static str, name: &'static str, body: &str) {
    if std::env::var_os("OCG_Z2_LIMITED_CHILD").is_some() {
        scenario(name, body);
        return;
    }
    if setup().is_none() {
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let out = std::process::Command::new("sh")
        .args([
            "-c",
            "ulimit -v 1800000 && exec \"$0\" --exact \"$1\" --test-threads=1 --nocapture",
            exe.to_str().unwrap(),
            test,
        ])
        .env("OCG_Z2_LIMITED_CHILD", "1")
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.status.success(),
        "child failed ({:?}):\n{text}",
        out.status
    );
    assert!(
        text.contains("1 passed"),
        "child did not run the scenario:\n{text}"
    );
    eprintln!("{text}");
}

const HUGE: &str = "0x7fffffff";

#[test]
fn pcall_of_an_impossible_allocation_returns_not_enough_memory() {
    under_address_limit(
        "pcall_of_an_impossible_allocation_returns_not_enough_memory",
        "pcall string.rep",
        &format!(
            "local ok, err = pcall(string.rep, 'x', {HUGE})
    Debug.Message('rep', ok, err)
    local ok1, err1 = pcall(string.rep, 'x', 1 << 40)
    Debug.Message('rep too large', ok1, err1)
    local ok2, err2 = pcall(string.rep, 'abc', {HUGE} // 4, ',')
    Debug.Message('rep sep', ok2, err2)"
        ),
    );
}

#[test]
fn the_state_keeps_working_after_a_handled_memory_error() {
    under_address_limit(
        "the_state_keeps_working_after_a_handled_memory_error",
        "after memory error",
        &format!(
            "Debug.Message('first', pcall(string.rep, 'x', {HUGE}))
    Debug.Message('count', Duel.GetFieldGroupCount(tp, LOCATION_MZONE, 0), ('ab'):rep(3), #tostring(mz):gsub('0x%x+', '0x'))
    local t = {{}}
    for i = 1, 100 do t[i] = ('x'):rep(i) end
    Debug.Message('built', #t, #t[100])"
        ),
    );
}

#[test]
fn memory_error_after_natives_and_in_nested_calls() {
    under_address_limit(
        "memory_error_after_natives_and_in_nested_calls",
        "memory error nested",
        &format!(
            "Debug.Message('mz', mz:GetCode(), mz:IsSetCard(0x1234))
    local function inner()
      local ok, err = pcall(string.rep, 'x', {HUGE})
      Debug.Message('inner', ok, err)
      return Duel.GetFieldGroupCount(tp, LOCATION_MZONE, 0)
    end
    Debug.Message('after inner', inner(), pcall(inner))
    local ok, err = pcall(function() return string.rep(('x'):rep(1 << 20), 1 << 11) end)
    Debug.Message('big', ok, err)"
        ),
    );
}

#[test]
fn an_unprotected_memory_error_is_a_script_error_with_the_same_log() {
    under_address_limit(
        "an_unprotected_memory_error_is_a_script_error_with_the_same_log",
        "unprotected string.rep",
        &format!("Debug.Message('before')\n    local s = string.rep('x', {HUGE})\n    Debug.Message('after', #s)"),
    );
}

#[test]
fn set_card_with_table_arguments() {
    scenario(
        "IsSetCard tables",
        "local function show(name, ...) Debug.Message(name, ...) end
    show('seq', mz:IsSetCard({0x1, 0x2, 0x3}), mz:IsSetCard({}), mz:IsSetCard({0x8, 0x1234}))
    show('hash', mz:IsSetCard({a = 0x1, b = 0x2}), mz:IsSetCard({x = 0x1, 7, 9, [20] = 0x44}))
    show('holes', mz:IsSetCard({1, nil, 3}), mz:IsSetCard({[5] = 0x55, [100] = 0x66}))
    show('nested nil', mz:IsSetCard({nil}), mz:IsSetCard(0x1), mz:IsSetCard(0x1, 0x2, 0x3))
    local t = {}
    for i = 1, 200 do t[i] = 0x1000 + i end
    show('large', mz:IsSetCard(t), mz:IsSetCard(mz:GetSetCard()))",
    );
}
