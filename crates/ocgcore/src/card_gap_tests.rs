//! Effect shapes and card moves only a few cards use: Skill cards, "Command Duel" spells, Madolche Chateau, Soul Crossing...

use crate::api::{CardData, Duel, Host, NewCard};
use crate::field;
use crate::types::constants as c;
use crate::types::{Location, Player, Position};
use std::borrow::Cow;

const SPELL_TOKEN: u32 = 50;

/// Every card is a Level 4 Normal Monster, except [`SPELL_TOKEN`].
struct Data;
impl Host for Data {
    fn card_data(&mut self, code: u32) -> Option<CardData> {
        let card_type = if code == SPELL_TOKEN {
            c::TYPE_SPELL | c::TYPE_TOKEN
        } else {
            c::TYPE_MONSTER | c::TYPE_NORMAL
        };
        Some(CardData {
            code,
            card_type: card_type as u32,
            level: 4,
            ..CardData::default()
        })
    }
    fn load_script(&mut self, _: &str) -> Option<Cow<'_, [u8]>> {
        None
    }
}

/// Player 1 has the card `c0` (code `code`) at `location`, a card `c1` in the Monster Zone 3 and a Deck. `script` runs before the duel; its
/// function `startup` runs at the start of it. The idle prompts get `idle` in turn, the position prompts `position`, and a chain is passed.
fn play(
    code: u32,
    location: Location,
    pos: Position,
    script: &str,
    idle: &[i32],
    position: i32,
) -> Duel {
    let card = |code, location, sequence, position| NewCard {
        team: Player::One,
        duelist: 0,
        controller: Player::One,
        code,
        location,
        sequence,
        position,
    };
    let mut d = Duel::builder(Data)
        .seed([1, 2, 3, 4])
        .card(card(code, location, 0, pos))
        .card(card(2, Location::MZONE, 3, Position::FACEUP_ATTACK))
        .card(card(3, Location::DECK, 0, Position::FACEDOWN_DEFENSE))
        .card(card(4, Location::DECK, 0, Position::FACEDOWN_DEFENSE))
        .build()
        .unwrap();
    for (i, name) in ["c0", "c1"].into_iter().enumerate() {
        let h = d.cards[i].lua.clone();
        d.lua_mut().set_global_object(name, &h);
    }
    let src = format!(
        "ran = 0
         function count() ran = ran + 1 end
         function effect(kind, code, operation)
             local e = Effect.CreateEffect(c0); e:SetType(kind); e:SetCode(code)
             if operation then e:SetOperation(operation) end
             return e
         end
         {script}
         local e = Effect.GlobalEffect(); e:SetType({kind}); e:SetCode({code})
         e:SetOperation(function() if startup then startup() end end)
         Duel.RegisterEffect(e, 0)",
        kind = c::EFFECT_TYPE_FIELD | c::EFFECT_TYPE_CONTINUOUS,
        code = c::EVENT_STARTUP,
    );
    assert!(d.load_script("=t", src.as_bytes()), "{:?}", d.error());
    d.start();
    let mut idle = idle.iter();
    for _ in 0..300 {
        let status = d.process();
        let messages = d.take_messages();
        match status {
            crate::Status::Continue => {}
            crate::Status::Awaiting => {
                let prompt = crate::wire::frames(&messages).unwrap().last().unwrap()[0];
                let answer = match u64::from(prompt) {
                    c::MSG_SELECT_IDLECMD => match idle.next() {
                        Some(&answer) => answer,
                        None => break,
                    },
                    c::MSG_SELECT_POSITION => position,
                    c::MSG_SELECT_CHAIN => -1,
                    // player 1, Spell/Trap Zone, sequence 0
                    c::MSG_SELECT_PLACE => i32::from_le_bytes([0, field::SZONE, 0, 0]),
                    other => panic!("unexpected prompt {other}"),
                };
                d.respond(&answer.to_le_bytes());
            }
            _ => break,
        }
    }
    assert_eq!(d.error(), None);
    d
}

fn at_startup(location: Location, script: &str) -> Duel {
    play(1, location, Position::FACEUP_ATTACK, script, &[], 0)
}

fn ran(d: &mut Duel) -> i64 {
    d.script_global_integer("ran").unwrap()
}

const FIELD: u64 = c::EFFECT_TYPE_FIELD;
const SINGLE: u64 = c::EFFECT_TYPE_SINGLE;
const CONTINUOUS: u64 = c::EFFECT_TYPE_CONTINUOUS;

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_card_sent_to_the_deck_at_minus_two_leaves_the_game() {
    for location in [Location::DECK, Location::HAND, Location::MZONE] {
        let d = at_startup(
            location,
            &format!(
                "function startup() ran = Duel.SendtoDeck(c0, 0, -2, {}) end",
                c::REASON_RULE
            ),
        );
        let mut d = d;
        assert_eq!(ran(&mut d), 1, "one card was sent from {location:?}");
        assert_eq!(d.cards[0].location, 0, "from {location:?}");
        let p = &d.field.players[0];
        let id = crate::ids::CardId(0);
        assert!(!p.main.contains(&id) && !p.hand.contains(&id));
        assert_eq!(p.mzone[0], None);
    }
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_card_that_left_the_game_can_come_back() {
    let d = at_startup(
        Location::MZONE,
        &format!(
            "function startup()
                 Duel.SendtoDeck(c0, 0, -2, {rule})
                 Duel.SendtoHand(c0, 0, {rule})
             end",
            rule = c::REASON_RULE
        ),
    );
    assert_eq!(d.cards[0].location, field::HAND);
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_card_in_the_deck_hears_the_start_of_the_duel_and_a_destruction() {
    // Skill cards, Dark Paladin - Wave-Motion
    for code in [c::EVENT_STARTUP, c::EVENT_DESTROYED] {
        let mut d = at_startup(
            Location::DECK,
            &format!(
                "local e = effect({}, {code}, count); e:SetRange(0x5f); c0:RegisterEffect(e)
                 function startup() Duel.Destroy(c1, {}) end",
                FIELD | CONTINUOUS,
                c::REASON_EFFECT
            ),
        );
        assert_eq!(ran(&mut d), 1, "event {code}");
    }
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_single_effect_does_not_hear_an_event_raised_for_a_group_only() {
    // Soul Crossing, Turbo-Tainted Hot Rod GT19, Speedroid Maliciousmagnet: upstream raises these with `raise_event` alone
    for code in [c::EVENT_MSET, c::EVENT_SPSUMMON_NEGATED] {
        let mut d = at_startup(
            Location::MZONE,
            &format!(
                "c0:RegisterEffect(effect({}, {code}, count))
                 function startup() Duel.RaiseEvent(c0, {code}, nil, 0, 0, 0, 0) end",
                SINGLE | CONTINUOUS
            ),
        );
        assert_eq!(ran(&mut d), 0, "event {code}");
    }
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_single_effect_registered_for_a_player_hears_the_group_event() {
    // Basiltrice, Familiar of the Evil Eye: `Duel.RegisterEffect` files it with the field effects
    let mut d = at_startup(
        Location::MZONE,
        &format!(
            "Duel.RegisterEffect(effect({}, {code}, count), 0)
             function startup() Duel.RaiseEvent(c1, {code}, nil, 0, 0, 0, 0) end",
            SINGLE | CONTINUOUS,
            code = c::EVENT_SPSUMMON
        ),
    );
    assert_eq!(ran(&mut d), 1);
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_card_can_go_to_the_hand_instead_of_the_deck() {
    // Madolche Chateau
    let d = at_startup(
        Location::GRAVE,
        &format!(
            "local e = effect({SINGLE}, {}); e:SetValue({}); c0:RegisterEffect(e)
             function startup() Duel.SendtoDeck(c0, nil, 0, {}) end",
            c::EFFECT_TO_DECK_REDIRECT,
            c::LOCATION_HAND,
            c::REASON_EFFECT
        ),
    );
    assert_eq!(d.cards[0].location, field::HAND);
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_monster_can_forbid_its_own_turn_set() {
    // Ghostrick Master Alucard
    let d = at_startup(
        Location::MZONE,
        &format!(
            "local e = effect({SINGLE}, {}); e:SetProperty({}); e:SetRange(4); c0:RegisterEffect(e)
             function startup() Duel.ChangePosition(Group.FromCards(c0, c1), {}) end",
            c::EFFECT_CANNOT_TURN_SET,
            0x0002_0000, // EFFECT_FLAG_SINGLE_RANGE
            c::POS_FACEDOWN_DEFENSE
        ),
    );
    assert_eq!(u64::from(d.cards[0].position), c::POS_FACEUP_ATTACK);
    assert_eq!(u64::from(d.cards[1].position), c::POS_FACEDOWN_DEFENSE);
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_spell_that_is_a_token_is_activated_then_leaves_the_game() {
    // Command Duel 11, 12, 13 and JP2
    let script = format!(
        "c0:RegisterEffect(effect({}, {}, count))",
        c::EFFECT_TYPE_ACTIVATE,
        c::EVENT_FREE_CHAIN
    );
    let hand = Location::HAND;
    let down = Position::FACEDOWN_DEFENSE;
    let mut d = play(SPELL_TOKEN, hand, down, &script, &[5], 0);
    assert_eq!(ran(&mut d), 1);
    assert_eq!(d.cards[0].location, 0);
    assert_eq!(d.field.players[0].szone, [None; 8]);
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_face_down_attack_monster_is_flipped_or_turned_to_defense() {
    for to in [c::POS_FACEUP_ATTACK, c::POS_FACEDOWN_DEFENSE] {
        let d = play(
            1,
            Location::MZONE,
            Position::FACEDOWN_ATTACK,
            "",
            &[2],
            to as i32,
        );
        assert_eq!(u64::from(d.cards[0].position), to);
        let changed = c::STATUS_FORM_CHANGED as u32;
        assert_ne!(d.cards[0].status & changed, 0, "once per turn");
    }
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn debug_add_card_attaches_to_an_occupied_zone_and_knows_the_named_zones() {
    let add = |location, sequence| format!("Debug.AddCard(9, 0, 0, {location}, {sequence}, 1)\n");
    let script = [
        add(c::LOCATION_MZONE, 3), // under `c1`
        add(c::LOCATION_MMZONE, 1),
        add(c::LOCATION_EMZONE, 1),
        add(c::LOCATION_STZONE, 2),
        add(c::LOCATION_FZONE, 0),
        // upstream attaches only to the plain zones
        format!(
            "ran = Debug.AddCard(9, 0, 0, {}, 0, 1) == nil and 1 or 0",
            c::LOCATION_FZONE
        ),
    ]
    .concat();
    let mut d = at_startup(Location::GRAVE, &script);
    let id = |n| crate::ids::CardId(n);
    let p = &d.field.players[0];
    assert_eq!((p.mzone[1], p.mzone[6]), (Some(id(5)), Some(id(6))));
    assert_eq!((p.szone[2], p.szone[5]), (Some(id(7)), Some(id(8))));
    assert_eq!(d.cards[1].xyz_materials, [id(4)]);
    assert_eq!(d.cards[4].overlay_target, Some(id(1)));
    assert_eq!(ran(&mut d), 1);
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_player_can_have_an_ignition_effect() {
    // Victory of the Shadow Riders
    let script = format!(
        "Duel.RegisterEffect(effect({}, 0, count), 0)",
        c::EFFECT_TYPE_IGNITION
    );
    let up = Position::FACEUP_ATTACK;
    let mut d = play(1, Location::MZONE, up, &script, &[5], 0);
    assert_eq!(ran(&mut d), 1);
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_skill_card_can_use_its_id_as_a_marker() {
    let id = 300_205_004;
    let mut d = at_startup(
        Location::MZONE,
        &format!(
            "c0:RegisterEffect(effect({SINGLE}, {id}))
             local e = effect({FIELD}, {id} + 1); e:SetRange(4); e:SetTargetRange(4, 0); c0:RegisterEffect(e)
             -- a player hint: no type
             e = effect(0, {id} + 2); e:SetProperty({hint}); e:SetTargetRange(1, 0); Duel.RegisterEffect(e, 0)
             function startup()
                 if c0:IsHasEffect({id}) then ran = ran + 1 end
                 if c1:IsHasEffect({id} + 1) then ran = ran + 2 end
                 if Duel.IsPlayerAffectedByEffect(0, {id} + 2) then ran = ran + 4 end
             end",
            hint = 0x0400_0800, // EFFECT_FLAG_PLAYER_TARGET | EFFECT_FLAG_CLIENT_HINT
        ),
    );
    assert_eq!(ran(&mut d), 7);
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_restriction_registered_as_a_continuous_effect_restricts_nothing() {
    // Archfiend's Conscription
    let mut d = at_startup(
        Location::HAND,
        &format!(
            "local e = effect({}, {}); e:SetProperty(0x800); e:SetTargetRange(1, 0); Duel.RegisterEffect(e, 0)
             function startup() ran = Duel.IsPlayerCanSpecialSummon(0) and 1 or 0 end",
            FIELD | CONTINUOUS,
            c::EFFECT_CANNOT_SPECIAL_SUMMON
        ),
    );
    assert_eq!(ran(&mut d), 1);
}

/// A battle with `DUEL_SINGLE_CHAIN_IN_DAMAGE_SUBSTEP` on or off: player 1's monster attacks
/// player 2's, which hears `EVENT_BATTLE_START` in the first damage substep window. The flag
/// must not stop the battle (it used to be asserted) and must not change what the trigger does;
/// it only suppresses activation windows that follow a chain inside a damage substep.
#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn the_single_chain_damage_step_flag_runs_the_battle_either_way() {
    for flag in [0u64, c::DUEL_SINGLE_CHAIN_IN_DAMAGE_SUBSTEP] {
        let card = |team, controller, code, sequence| NewCard {
            team,
            duelist: 0,
            controller,
            code,
            location: Location::MZONE,
            sequence,
            position: Position::FACEUP_ATTACK,
        };
        let mut d = Duel::builder(Data)
            .seed([1, 2, 3, 4])
            // attack on the first turn so the battle phase is reachable
            .flags(flag | c::DUEL_ATTACK_FIRST_TURN)
            .card(card(Player::One, Player::One, 1, 0))
            .card(card(Player::Two, Player::Two, 2, 0))
            .build()
            .unwrap();
        let h = d.cards[1].lua.clone();
        d.lua_mut().set_global_object("c1", &h);
        let script = format!(
            "ran = 0
             local e = Effect.CreateEffect(c1); e:SetType({t}); e:SetCode({ev})
             e:SetOperation(function() ran = ran + 1 end)
             c1:RegisterEffect(e)",
            t = c::EFFECT_TYPE_TRIGGER_O | c::EFFECT_TYPE_SINGLE,
            ev = c::EVENT_BATTLE_START
        );
        assert!(d.load_script("=t", script.as_bytes()), "{:?}", d.error());
        d.start();
        let mut attacked = false;
        let mut went_to_bp = false;
        for _ in 0..500 {
            let status = d.process();
            let messages = d.take_messages();
            match status {
                crate::Status::Continue => {}
                crate::Status::Awaiting => {
                    let frame = crate::wire::frames(&messages).unwrap().pop().unwrap();
                    let prompt = frame[0];
                    let answer: Vec<u8> = match u64::from(prompt) {
                        c::MSG_SELECT_IDLECMD => {
                            let cmd: i32 = if went_to_bp {
                                7 // to the End Phase
                            } else {
                                went_to_bp = true;
                                6 // to the Battle Phase
                            };
                            cmd.to_le_bytes().to_vec()
                        }
                        c::MSG_SELECT_BATTLECMD if !attacked => {
                            attacked = true;
                            // command 1 (attack), attacker index 0
                            1i32.to_le_bytes().to_vec()
                        }
                        c::MSG_SELECT_BATTLECMD => 3i32.to_le_bytes().to_vec(), // to the End Phase
                        c::MSG_SELECT_CHAIN => (-1i32).to_le_bytes().to_vec(),  // pass the window
                        c::MSG_SELECT_EFFECTYN | c::MSG_SELECT_YESNO => {
                            1i32.to_le_bytes().to_vec() // yes
                        }
                        c::MSG_SELECT_CARD | c::MSG_SELECT_TRIBUTE => {
                            // type 2, one card, the first candidate
                            let mut v = 2i32.to_le_bytes().to_vec();
                            v.extend_from_slice(&1u32.to_le_bytes());
                            v.push(0);
                            v
                        }
                        other => panic!("flag {flag:#x}: unexpected prompt {other}"),
                    };
                    d.respond(&answer);
                }
                _ => break,
            }
        }
        assert!(attacked, "flag {flag:#x}: the battle never started");
        assert_eq!(d.error(), None, "flag {flag:#x}");
        assert_eq!(ran(&mut d), 1, "flag {flag:#x}: the trigger did not fire");
    }
}

/// An ignition effect offered as a free-chain candidate by the obsolete-ignition ruling:
/// `DUEL_TCG_FAST_EFFECT_IGNITION` offers it after any point event with an empty chain,
/// `DUEL_OCG_OBSOLETE_IGNITION` after a summon the turn player caused (and after every chain
/// end). The effect used to be refused up front; it must now be activatable from that window.
#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn an_ignition_effect_is_a_free_chain_candidate_under_its_flags() {
    struct Logging(std::rc::Rc<std::cell::RefCell<Vec<String>>>);
    impl Host for Logging {
        fn card_data(&mut self, code: u32) -> Option<CardData> {
            Data.card_data(code)
        }
        fn load_script(&mut self, _: &str) -> Option<std::borrow::Cow<'_, [u8]>> {
            None
        }
        fn log(&mut self, kind: crate::api::LogKind, m: &str) {
            self.0.borrow_mut().push(format!("{kind:?}: {m}"));
        }
    }
    for flag in [
        c::DUEL_OCG_OBSOLETE_IGNITION,
        c::DUEL_TCG_FAST_EFFECT_IGNITION,
    ] {
        let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let card = |team, controller, code, location, sequence| NewCard {
            team,
            duelist: 0,
            controller,
            code,
            location,
            sequence,
            position: Position::FACEUP_ATTACK,
        };
        let mut d = Duel::builder(Logging(log.clone()))
            .seed([1, 2, 3, 4])
            .flags(flag)
            // the monster starts in the hand so the OCG ruling has a summon to react to
            .card(card(Player::One, Player::One, 1, Location::HAND, 0))
            .card(card(Player::Two, Player::Two, 2, Location::MZONE, 0))
            .build()
            .unwrap();
        let h = d.cards[0].lua.clone();
        d.lua_mut().set_global_object("c0", &h);
        let script = format!(
            "ran = 0
             local e = Effect.CreateEffect(c0); e:SetType({t}); e:SetCode({ev})
             e:SetRange({r})
             e:SetOperation(function() ran = ran + 1 end)
             c0:RegisterEffect(e)",
            t = c::EFFECT_TYPE_IGNITION | c::EFFECT_TYPE_ACTIONS,
            ev = c::EVENT_BATTLE_START,
            r = c::LOCATION_MZONE
        );
        assert!(d.load_script("=t", script.as_bytes()), "{:?}", d.error());
        d.start();
        let mut summoned = false;
        for _ in 0..500 {
            let status = d.process();
            let messages = d.take_messages();
            match status {
                crate::Status::Continue => {}
                crate::Status::Awaiting => {
                    let frame = crate::wire::frames(&messages).unwrap().pop().unwrap();
                    let answer: Vec<u8> = match u64::from(frame[0]) {
                        c::MSG_SELECT_IDLECMD => {
                            let cmd: i32 = if summoned {
                                7 // to the End Phase
                            } else {
                                summoned = true;
                                0 // summon the first monster
                            };
                            cmd.to_le_bytes().to_vec()
                        }
                        c::MSG_SELECT_CHAIN => {
                            // byte 12 is the option count: activate the first, else pass
                            let count =
                                u32::from_le_bytes([frame[12], frame[13], frame[14], frame[15]]);
                            if count > 0 { 0i32 } else { -1i32 }.to_le_bytes().to_vec()
                        }
                        c::MSG_SELECT_PLACE => {
                            // [who, location, sequence]: the first player, Monster Zone, sequence 0
                            vec![0u8, u8::try_from(c::LOCATION_MZONE).expect("small"), 0, 0]
                        }
                        c::MSG_SELECT_BATTLECMD => 3i32.to_le_bytes().to_vec(),
                        c::MSG_SELECT_EFFECTYN | c::MSG_SELECT_YESNO => {
                            1i32.to_le_bytes().to_vec() // yes
                        }
                        other => panic!("flag {flag:#x}: unexpected prompt {other}"),
                    };
                    d.respond(&answer);
                }
                _ => break,
            }
        }
        assert!(summoned, "flag {flag:#x}: the monster was never summoned");
        assert_eq!(d.error(), None, "flag {flag:#x}");
        let logged = log.borrow().clone();
        assert!(logged.is_empty(), "flag {flag:#x}: {logged:?}");
        // the ruling re-offers the effect after every chain end, so it may run more than once
        assert!(
            ran(&mut d) >= 1,
            "flag {flag:#x}: the ignition effect never ran"
        );
    }
}

#[test]
#[cfg_attr(
    miri,
    ignore = "creates a Lua state: Miri cannot execute the C Lua library"
)]
fn a_player_effect_lets_monsters_attack_from_defense() {
    // Chillin' Outback
    let mut d = at_startup(
        Location::MZONE,
        &format!(
            "local e = effect({FIELD}, {code}); e:SetTargetRange(4, 0); Duel.RegisterEffect(e, 0)
             function startup() ran = c0:IsHasEffect({code}) and 1 or 0 end",
            code = c::EFFECT_DEFENSE_ATTACK
        ),
    );
    assert_eq!(ran(&mut d), 1);
}
