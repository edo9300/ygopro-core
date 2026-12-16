//! The three extensions of the md fork of ocgcore (`QUERY_CANNOT_ATTACK`, the stat-change handler, the summon type on
//! `MSG_SUMMONING` / `MSG_SPSUMMONING` / `MSG_FLIPSUMMONING`) against the patched C++ core, which is what `oracle/build`
//! is (`oracle/` carries the fork's patch). `run_full` compares every message byte, the stat-change events of both
//! cores call by call, and every location query with `QUERY_CANNOT_ATTACK` requested, at every prompt.

mod common;
use common::*;

const MZONE0: Card = Card {
    team: 0,
    code: 0,
    location: 0x04,
    sequence: 0,
    position: 0x1,
};

/// Registers one `EFFECT_TYPE_SINGLE` effect `code` (with `value`) on the card itself, for as long as it stays face-up.
fn single(code: &str, value: &str) -> String {
    format!(
        "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_SINGLE)
  e1:SetCode({code})
  {value}
  e1:SetRange(LOCATION_MZONE)
  c:RegisterEffect(e1)
end"
    )
}

fn idle_only(name: &'static str, script: &'static str, position: u32, team: u8) {
    idle_then(name, script, position, team, &[resp(7)], &[0x0b]);
}

fn idle_then(
    name: &'static str,
    script: &'static str,
    position: u32,
    team: u8,
    responses: &[Vec<u8>],
    expect: &[u8],
) {
    // (the opponent's card for EFFECT_FORBIDDEN: the port does not offer our own forbidden monster the same idle commands)
    let (mine, theirs) = if team == 0 { (0, 1) } else { (1, 0) };
    run(&Scenario {
        name,
        script,
        cards: &[
            Card {
                team,
                position,
                ..MZONE0
            },
            Card {
                team: theirs,
                code: 1,
                location: 0x04,
                sequence: 0,
                position: 0x1,
            },
            Card {
                team: mine,
                code: 1,
                location: 0x04,
                sequence: 3,
                position: 0x1,
            },
        ],
        responses,
        expect,
        activations: None,
        draws: (0, 0),
    });
}

#[test]
fn cannot_attack_effects_set_the_query_field() {
    // leaked so the scenarios can borrow them as `&'static str`
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    for (name, code, extra) in [
        ("cannot attack", "EFFECT_CANNOT_ATTACK", ""),
        ("attack disabled", "EFFECT_ATTACK_DISABLED", ""),
        ("forbidden", "EFFECT_FORBIDDEN", ""),
        (
            "cannot attack, unstoppable",
            "EFFECT_CANNOT_ATTACK",
            "unstoppable",
        ),
        (
            "attack disabled, unstoppable",
            "EFFECT_ATTACK_DISABLED",
            "unstoppable",
        ),
        ("forbidden, unstoppable", "EFFECT_FORBIDDEN", "unstoppable"),
        ("unstoppable alone", "EFFECT_UNSTOPPABLE_ATTACK", ""),
    ] {
        let mut script = single(code, "");
        if extra == "unstoppable" {
            script = script.replace(
                "end",
                "  local e2 = Effect.CreateEffect(c)
  e2:SetType(EFFECT_TYPE_SINGLE)
  e2:SetCode(EFFECT_UNSTOPPABLE_ATTACK)
  e2:SetRange(LOCATION_MZONE)
  c:RegisterEffect(e2)
end",
            );
        }
        let script = leak(script);
        let team = u8::from(code == "EFFECT_FORBIDDEN");
        idle_only(leak(format!("{name} face-up attack")), script, 0x1, team);
        idle_only(leak(format!("{name} face-up defense")), script, 0x4, team);
        idle_only(leak(format!("{name} face-down")), script, 0xa, team);
    }
}

#[test]
fn cannot_attack_is_only_set_in_the_monster_zone() {
    // the same effect on a card in hand and in the Spell/Trap Zone area (a monster there is a Continuous-Spell-like card only if
    // it is one; here it just must not set the flag)
    run(&Scenario {
        name: "cannot attack in hand",
        script: "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_SINGLE)
  e1:SetCode(EFFECT_CANNOT_ATTACK)
  c:RegisterEffect(e1)
end",
        cards: &[
            Card {
                team: 0,
                code: 0,
                location: 0x02,
                sequence: 0,
                position: 0x8,
            },
            MZONE0,
        ],
        responses: &[resp(7)],
        expect: &[0x0b],
        activations: None,
        draws: (0, 0),
    });
}

/// An ignition effect that changes ATK, draws a card (a message), changes ATK and DEF again, then leaves the zone.
const STAT_SCRIPT: &str = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local c = e:GetHandler()
    local function upd(code, val)
      local e2 = Effect.CreateEffect(c)
      e2:SetType(EFFECT_TYPE_SINGLE)
      e2:SetCode(code)
      e2:SetValue(val)
      e2:SetReset(RESET_EVENT + RESETS_STANDARD)
      c:RegisterEffect(e2)
    end
    upd(EFFECT_UPDATE_ATTACK, 500)
    Duel.Draw(tp, 1, REASON_EFFECT)
    upd(EFFECT_UPDATE_ATTACK, -300)
    upd(EFFECT_UPDATE_DEFENSE, 200)
    Duel.Draw(tp, 1, REASON_EFFECT)
  end)
  c:RegisterEffect(e1)
end";

#[test]
fn stat_changes_between_messages_match_the_fork() {
    let n = run_full(
        &Scenario {
            name: "stat changes",
            script: STAT_SCRIPT,
            cards: &[MZONE0],
            responses: &[resp(5), resp(-1), resp(-1), resp(-1)],
            expect: &[0x0b, 0x5a],
            activations: Some(1),
            draws: (0, 0),
        },
        false,
        None,
        0x100_0000,
    );
    assert!(n >= 3, "the scenario must produce stat changes (got {n})");
}

#[test]
fn a_card_leaving_and_entering_the_zone_is_a_new_baseline() {
    // ATK changes, the card goes to the Graveyard and comes back: the second stay must not report against the first
    let script = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local c = e:GetHandler()
    local e2 = Effect.CreateEffect(c)
    e2:SetType(EFFECT_TYPE_SINGLE)
    e2:SetCode(EFFECT_UPDATE_ATTACK)
    e2:SetValue(700)
    c:RegisterEffect(e2)
    Duel.Draw(tp, 1, REASON_EFFECT)
    Duel.SendtoGrave(c, REASON_EFFECT)
    Duel.Draw(tp, 1, REASON_EFFECT)
    Duel.SpecialSummon(c, 0, tp, tp, false, false, POS_FACEUP_ATTACK)
    Duel.Draw(tp, 1, REASON_EFFECT)
  end)
  c:RegisterEffect(e1)
end";
    run_full(
        &Scenario {
            name: "stat baseline",
            script,
            cards: &[MZONE0],
            responses: &[resp(5), resp(-1), resp(-1), vec![0, 4, 0]],
            expect: &[0x0b, 0x32],
            activations: Some(1),
            draws: (0, 0),
        },
        false,
        None,
        0x100_0000,
    );
}

#[test]
fn a_field_effect_changing_the_opponents_monsters_is_reported_per_zone() {
    let script = "function s.initial_effect(c)
  local e1 = Effect.CreateEffect(c)
  e1:SetType(EFFECT_TYPE_IGNITION)
  e1:SetRange(LOCATION_MZONE)
  e1:SetOperation(function(e, tp)
    local e2 = Effect.CreateEffect(e:GetHandler())
    e2:SetType(EFFECT_TYPE_FIELD)
    e2:SetCode(EFFECT_UPDATE_DEFENSE)
    e2:SetTargetRange(LOCATION_MZONE, LOCATION_MZONE)
    e2:SetValue(-100)
    e2:SetReset(RESET_PHASE + PHASE_END)
    Duel.RegisterEffect(e2, tp)
    Duel.Draw(tp, 1, REASON_EFFECT)
  end)
  c:RegisterEffect(e1)
end";
    let n = run_full(
        &Scenario {
            name: "field stat change",
            script,
            cards: &[
                MZONE0,
                Card {
                    team: 0,
                    code: 1,
                    location: 0x04,
                    sequence: 2,
                    position: 0x1,
                },
                Card {
                    team: 1,
                    code: 1,
                    location: 0x04,
                    sequence: 1,
                    position: 0x1,
                },
            ],
            responses: &[resp(5), resp(-1), resp(-1), resp(-1)],
            expect: &[0x0b],
            activations: Some(1),
            draws: (0, 0),
        },
        false,
        None,
        0x100_0000,
    );
    assert!(n >= 3, "three monsters change (got {n})");
}
