//! Moving a card onto the field and the prompts that go with it.
//!
//! Upstream: `Processors::SpellSet`, `MoveToField`, `SelectPlace`, `SelectPosition`, and
//! `field::move_card`, effect-free.

use super::{emit, timing, Flow, Unit};
use crate::api::{Duel, Host};
use crate::card::CardId;
use crate::field::{HAND, MZONE, SZONE};
use crate::types::constants as c;
use crate::types::Player;

/// Result of `field::get_useable_count`: free zones and the list of taken ones.
pub(super) struct Useable {
    pub(super) count: i32,
    pub(super) flag: u32,
}

impl<H: Host> Duel<H> {
    pub(super) fn set_returns_byte(&mut self, index: usize, value: u8) {
        if self.returns.len() <= index {
            self.returns.resize(index + 1, 0);
        }
        self.returns[index] = value;
    }

    /// `returns.at<uint8_t>(index)`; zero when out of range (the C++ reads past the buffer).
    pub(super) fn returns_byte(&self, index: usize) -> u8 {
        self.returns.get(index).copied().unwrap_or(0)
    }

    /// Upstream: `field::get_useable_count` without effects, for a card not in the Extra Deck.
    pub(super) fn useable_count(&self, player: Player, location: u8, zone: u32) -> Useable {
        let pf = &self.field.players[usize::from(player.id())];
        let taken = pf.disabled_location | pf.used_location;
        if location == MZONE {
            let forced = 0xff7f_ff7fu32;
            let flag = ((taken | !forced | !zone) & 0x1f) as u32;
            let count = 5 - flag.count_ones() as i32;
            let mut used = (pf.used_location & 0x1f).count_ones() as i32;
            let mut zones = 5;
            if self.field.is_flag(c::DUEL_EMZONE) {
                zones = 7;
                used += i32::from(pf.mzone[5].is_some()) + i32::from(pf.mzone[6].is_some());
            }
            Useable { count: count.min(zones - used), flag: flag | (1 << 5) | (1 << 6) }
        } else {
            let flag = (((taken >> 8) | !zone) & 0x1f) as u32;
            let count = 5 - flag.count_ones() as i32;
            let used = ((pf.used_location >> 8) & 0x1f).count_ones() as i32;
            Useable { count: count.min(5 - used), flag }
        }
    }

    /// Upstream: `field::move_to_field` for the zones used so far.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn move_to_field(&mut self, target: CardId, move_player: Player, player: Player, location: u8, positions: u32, enable: bool, zone: u32) {
        if positions == 0 {
            return;
        }
        let card = &self.cards[target.0 as usize];
        if location == card.location && Some(player) == card.controller {
            return;
        }
        self.proc.emplace(Unit::MoveToField { target, move_player, player, location, positions, enable, zone });
    }

    /// Upstream: `field::move_card`, only for a card that changes location.
    pub(super) fn move_card_public(&mut self, player: Player, id: CardId, location: u8, sequence: u32) -> bool {
        self.move_card(player, id, location, sequence)
    }

    /// Upstream: `field::move_card`, only for a card that changes location.
    fn move_card(&mut self, player: Player, id: CardId, location: u8, sequence: u32) -> bool {
        if !self.field.is_location_useable(player, location, sequence) {
            return false;
        }
        let card = &self.cards[id.0 as usize];
        let mut location = location;
        if card.location != 0 {
            assert!(card.location != location, "moving within a location is not ported yet");
            // a Pendulum leaving the field for the Graveyard goes face-up to the Extra Deck
            let on_field = (card.location == MZONE && card.status as u64 & c::STATUS_SUMMON_DISABLED == 0)
                || (card.location == SZONE && card.status as u64 & c::STATUS_ACTIVATE_DISABLED == 0);
            if card.is_pendulum() && location == crate::field::GRAVE && on_field {
                location = crate::field::EXTRA;
                self.cards[id.0 as usize].sendto.position = c::POS_FACEUP_DEFENSE as u32;
            }
            self.unplace_card(id);
        }
        self.place_card(player, id, location, sequence)
    }

    /// Upstream: `field::process(Processors::SpellSet&)`, effect-free.
    pub(super) fn spell_set(&mut self, setplayer: Player, toplayer: Player, target: CardId, step: u16) -> Flow {
        let card = &self.cards[target.0 as usize];
        let is_field = u64::from(card.data.card_type) & c::TYPE_FIELD != 0;
        match step {
            0 => {
                if !is_field && self.useable_count(toplayer, SZONE, 0xff).count <= 0 {
                    return Flow::Done;
                }
                if u64::from(card.data.card_type) & c::TYPE_MONSTER != 0 || card.location == SZONE {
                    return Flow::Done;
                }
                Flow::Next
            }
            1 => {
                let zone = if is_field { 1 << 5 } else { 0xff };
                self.card_enable_field_effect(target, false);
                self.move_to_field(target, setplayer, toplayer, SZONE, c::POS_FACEDOWN as u32, false, zone);
                Flow::Next
            }
            _ => {
                self.core.phase_action = true;
                self.cards[target.0 as usize].status |= c::STATUS_SET_TURN as u32;
                let card = &self.cards[target.0 as usize];
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_SET as u8).u32(card.data.code);
                    card.write_info_location(w);
                });
                self.adjust_all();
                self.core.hint_timing[usize::from(setplayer.id())] |= timing::SSET;
                self.proc.emplace(Unit::PointEvent { skip_trigger: false, skip_freechain: false, skip_new: false });
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::MoveToField&)`, effect-free, a fresh card (`ret == 0`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn move_to_field_unit(&mut self, target: CardId, move_player: Player, player: Player, location: u8, positions: u32, enable: bool, zone: u32, step: u16) -> Flow {
        let card = &self.cards[target.0 as usize];
        let is_field_spell = u64::from(card.data.card_type) & c::TYPE_FIELD != 0 && u64::from(card.data.card_type) & (c::TYPE_SPELL | c::TYPE_TRAP) != 0;
        match step {
            0 => {
                self.set_returns_i32(0);
                if location == SZONE && zone == 1 << 5 && is_field_spell {
                    if let Some(old) = self.field.players[usize::from(player.id())].szone[5] {
                        assert!(!self.field.is_flag(c::DUEL_1_FACEUP_FIELD), "destroying the old Field Spell is not ported yet");
                        let controller = self.cards[old.0 as usize].controller.expect("on the field");
                        self.send_to_grave(vec![old], c::REASON_RULE as u32, Some(controller), None);
                        self.adjust_all();
                    }
                    // the zone is fixed (step 1 uses sequence 5): no count, no prompt
                    return Flow::Next;
                }
                let Useable { count, mut flag } = self.useable_count(player, location, zone);
                // `zone & 0x60` only matters for explicit extra zones; not requested yet
                assert!(location != MZONE || zone & 0x60 == 0 || zone == 0xff, "extra monster zone requests are not ported yet");
                if location == SZONE {
                    flag |= !zone;
                }
                if count <= 0 || !flag == 0 {
                    return Flow::Done;
                }
                // a single allowed zone needs no prompt
                if zone & zone.wrapping_sub(1) == 0 {
                    let seq = zone.trailing_zeros() as u8;
                    self.set_returns_byte(2, seq);
                    return Flow::Next;
                }
                let flag = if move_player == player {
                    if location == SZONE { ((flag & 0xff) << 8) | 0xffff_00ff } else { (flag & 0xff) | 0xffff_ff00 }
                } else if location == SZONE {
                    ((flag & 0xff) << 24) | 0xff_ffff
                } else {
                    ((flag & 0xff) << 16) | 0xff00_ffff
                } | 0xe080_e080;
                let code = self.cards[target.0 as usize].data.code;
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_HINT as u8).u8(c::HINT_SELECTMSG as u8).u8(move_player.id()).u64(u64::from(code));
                });
                self.proc.emplace(Unit::SelectPlace { player: move_player, flag, count: 1, disable_field: false });
                Flow::Next
            }
            1 => {
                let mut seq = u32::from(self.returns_byte(2));
                if location == SZONE && zone == 1 << 5 && is_field_spell {
                    seq = 5;
                }
                let card = &mut self.cards[target.0 as usize];
                if location != card.location {
                    card.status &= !((c::STATUS_SUMMON_TURN | c::STATUS_FLIP_SUMMON_TURN | c::STATUS_SPSUMMON_TURN | c::STATUS_SET_TURN | c::STATUS_FORM_CHANGED) as u32);
                }
                card.temp_sequence = seq;
                if location != MZONE {
                    self.set_returns_i32(positions as i32);
                    return Flow::Next;
                }
                if u64::from(card.data.card_type) & c::TYPE_LINK != 0 && u64::from(card.data.card_type) & c::TYPE_MONSTER != 0 {
                    self.set_returns_i32(c::POS_FACEUP_ATTACK as i32);
                    return Flow::Next;
                }
                let code = card.data.code;
                self.proc.emplace(Unit::SelectPosition { player: move_player, code, positions });
                Flow::Next
            }
            2 => {
                let before = self.cards[target.0 as usize].clone();
                let seq = before.temp_sequence;
                let moved = self.move_card(player, target, location, seq);
                debug_assert!(moved, "the chosen zone was validated by SelectPlace");
                let position = self.returns_i32() as u32;
                let card = &mut self.cards[target.0 as usize];
                card.position = position;
                card.status &= !(c::STATUS_LEAVE_CONFIRMED as u32);
                let card = &self.cards[target.0 as usize];
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_MOVE as u8).u32(before.data.code);
                    before.write_info_location(w);
                    card.write_info_location(w);
                    w.u32(card.reason);
                });
                if enable {
                    self.card_enable_field_effect(target, true);
                }
                Flow::Next
            }
            _ => {
                self.set_returns_i32(1);
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::SelectPlace&)`.
    pub(super) fn select_place(&mut self, player: Player, flag: u32, count: u8, disable_field: bool, step: u16) -> Flow {
        if step == 0 {
            if count == 0 {
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_HINT as u8).u8(c::HINT_SELECTMSG as u8).u8(player.id()).u64(0);
                });
                return Flow::Done;
            }
            assert!(!(player == Player::Two && self.field.is_flag(c::DUEL_SIMPLE_AI)), "the simple AI is not ported yet");
            let msg = if disable_field { c::MSG_SELECT_DISFIELD } else { c::MSG_SELECT_PLACE };
            emit(&mut self.out, |w| {
                w.u8(msg as u8).u8(player.id()).u8(count).u32(flag);
            });
            self.set_returns_byte(0, 0);
            return Flow::Next;
        }
        let mut taken = flag;
        let mut at = 0usize;
        for _ in 0..count {
            let who = self.returns_byte(at);
            let location = self.returns_byte(at + 1);
            let sequence = self.returns_byte(at + 2);
            let ok = who <= 1 && (location == MZONE || location == SZONE) && sequence <= 7 - u8::from(location == MZONE) && {
                let mut bit = 1u32 << sequence;
                if location == SZONE {
                    bit <<= 8;
                }
                if who != player.id() {
                    bit <<= 16;
                }
                let free = bit & taken == 0;
                taken |= bit;
                free
            };
            if !ok {
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_RETRY as u8);
                });
                return Flow::Next;
            }
            at += 3;
        }
        Flow::Done
    }

    /// Upstream: `field::process(Processors::SelectPosition&)`.
    pub(super) fn select_position(&mut self, player: Player, code: u32, positions: u32, step: u16) -> Flow {
        if step == 0 {
            if positions == 0 {
                self.set_returns_i32(c::POS_FACEUP_ATTACK as i32);
                return Flow::Done;
            }
            let positions = positions & 0xf;
            if matches!(positions, 1 | 2 | 4 | 8) {
                self.set_returns_i32(positions as i32);
                return Flow::Done;
            }
            assert!(!(player == Player::Two && self.field.is_flag(c::DUEL_SIMPLE_AI)), "the simple AI is not ported yet");
            emit(&mut self.out, |w| {
                w.u8(c::MSG_SELECT_POSITION as u8).u8(player.id()).u32(code).u8(positions as u8);
            });
            self.set_returns_i32(0);
            return Flow::Next;
        }
        let pos = self.returns_i32() as u32;
        if !matches!(pos, 1 | 2 | 4 | 8) || pos & positions == 0 {
            emit(&mut self.out, |w| {
                w.u8(c::MSG_RETRY as u8);
            });
            return Flow::Next;
        }
        Flow::Done
    }
}

#[allow(dead_code)]
const _: u8 = HAND; // HAND is used by callers in the parent module
