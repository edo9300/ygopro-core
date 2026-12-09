//! Ordinary Summon and Set of a monster without tributes.
//!
//! Upstream: `Processors::SummonRule` and `Processors::MonsterSet`, effect-free. An Advance
//! Summon or Set (a monster of level 5 or more) needs tribute selection, which is not ported:
//! those steps panic with `unimplemented!`.

use super::{emit, timing, Flow, Unit};
use crate::api::{Duel, Host};
use crate::card::CardId;
use crate::field::MZONE;
use crate::types::constants as c;
use crate::types::Player;

impl<H: Host> Duel<H> {
    /// Upstream: `field::break_effect` with nothing queued: only the timing hints are cleared
    /// (and the win conditions are checked by the caller's units, not ported yet).
    fn break_effect(&mut self) {
        self.core.hint_timing[0] &= timing::DAMAGE_STEP | timing::DAMAGE_CAL;
        self.core.hint_timing[1] &= timing::DAMAGE_STEP | timing::DAMAGE_CAL;
    }

    /// Upstream: `field::process(Processors::SummonRule&)`.
    pub(super) fn summon_rule(&mut self, player: Player, target: CardId, zone: u32, step: u16) -> Flow {
        let p = usize::from(player.id());
        match step {
            0 => {
                if !self.is_can_be_summoned(target, player) {
                    return Flow::Done;
                }
                self.returns = 0i32.to_le_bytes().to_vec(); // the only option: the ordinary Summon
                Flow::Next
            }
            1 => Flow::Next,
            2 => {
                let (_, max) = self.tribute_count(target);
                assert!(max == 0, "Advance Summon (tribute selection) is not ported yet");
                Flow::Jump(4) // no tributes
            }
            5 | 13 => Flow::Next,
            6 => {
                self.cards[target.0 as usize].reason_player = Some(player);
                Flow::Jump(7)
            }
            8 => {
                self.break_effect();
                self.core.summon_count[p] += 1;
                Flow::Next
            }
            9 => {
                let positions = if self.field.is_flag(c::DUEL_NORMAL_SUMMON_FACEUP_DEF) { c::POS_FACEUP } else { c::POS_FACEUP_ATTACK };
                self.move_to_field(target, player, player, MZONE, positions as u32, false, zone);
                Flow::Jump(11)
            }
            12 => {
                self.core.phase_action = true;
                let card = &mut self.cards[target.0 as usize];
                card.reason = c::REASON_SUMMON as u32;
                card.summon_player = Some(player);
                let card = &self.cards[target.0 as usize];
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_SUMMONING as u8).u32(card.data.code);
                    card.write_info_location(w);
                });
                Flow::Next
            }
            14 => {
                let card = &mut self.cards[target.0 as usize];
                card.status |= c::STATUS_SUMMONING as u32;
                card.status &= !(c::STATUS_SUMMON_DISABLED as u32);
                self.proc.emplace(Unit::PointEvent { skip_trigger: true, skip_freechain: true, skip_new: true });
                Flow::Next
            }
            15 => Flow::Jump(15), // still summoning: nothing negated it
            16 => {
                let card = &mut self.cards[target.0 as usize];
                card.status &= !(c::STATUS_SUMMONING as u32);
                card.status |= c::STATUS_SUMMON_TURN as u32;
                Flow::Next
            }
            17 => {
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_SUMMONED as u8);
                });
                Flow::Next
            }
            18 => {
                self.core.hint_timing[p] |= timing::SUMMON;
                self.proc.emplace(Unit::PointEvent { skip_trigger: false, skip_freechain: false, skip_new: false });
                Flow::Done
            }
            _ => Flow::Next, // steps that only look at effects
        }
    }

    /// Upstream: `field::process(Processors::MonsterSet&)`.
    pub(super) fn monster_set(&mut self, player: Player, target: CardId, zone: u32, step: u16) -> Flow {
        let p = usize::from(player.id());
        match step {
            0 => {
                let card = &self.cards[target.0 as usize];
                if card.location != crate::field::HAND || u64::from(card.data.card_type) & c::TYPE_MONSTER == 0 {
                    return Flow::Done;
                }
                self.returns = 0i32.to_le_bytes().to_vec();
                Flow::Next
            }
            1 => Flow::Next,
            2 => {
                let (_, max) = self.tribute_count(target);
                assert!(max == 0, "Advance Set (tribute selection) is not ported yet");
                Flow::Jump(3)
            }
            5 => {
                self.cards[target.0 as usize].reason_player = Some(player);
                Flow::Jump(7)
            }
            8 => {
                self.break_effect();
                self.core.summon_count[p] += 1;
                Flow::Next
            }
            9 => {
                self.move_to_field(target, player, player, MZONE, c::POS_FACEDOWN_DEFENSE as u32, false, zone);
                Flow::Next
            }
            10 => {
                self.core.phase_action = true;
                let card = &mut self.cards[target.0 as usize];
                card.status |= c::STATUS_SUMMON_TURN as u32;
                card.summon_player = Some(player);
                let card = &self.cards[target.0 as usize];
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_SET as u8).u32(card.data.code);
                    card.write_info_location(w);
                });
                self.core.hint_timing[p] |= timing::MSET;
                self.proc.emplace(Unit::PointEvent { skip_trigger: false, skip_freechain: false, skip_new: false });
                Flow::Done
            }
            _ => Flow::Next,
        }
    }
}
