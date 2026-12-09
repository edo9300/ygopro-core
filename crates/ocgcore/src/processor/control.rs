//! Control change: `Duel.GetControl`, `field::set_control` and the control step of `Adjust`.
//!
//! Upstream: `field::get_control`, `field::process(Processors::GetControl&)`, `field::set_control`,
//! `card::refresh_control_status` and `Processors::Adjust` step 4. Not ported (each asserts it is
//! absent instead of guessing): `EFFECT_REMOVE_BRAINWASHING`, trap monsters, `unique_code` cards,
//! `SelectCard` is ported, `filter_disable_related_cards` (nothing the gate admits is disable-related),
//! `SwapControl` and `ControlAdjust`.

use super::{Flow, Unit};
use crate::api::{Duel, Host};
use crate::chain::PLAYER_NONE;
use crate::field::{MZONE, ONFIELD};
use crate::ids::{CardId, EffectId};
use crate::script::effect::EffectData;
use crate::types::constants as c;
use crate::types::Player;

impl<H: Host> Duel<H> {
    /// Upstream: `card::refresh_control_status` (without `EFFECT_REMOVE_BRAINWASHING`): the owner, or the value of
    /// the newest `EFFECT_SET_CONTROL`.
    pub(crate) fn card_refresh_control_status(&mut self, card: CardId) -> (u8, Option<EffectId>) {
        let mut control = self.cards[card.0 as usize].owner.id();
        let mut source = None;
        if let Some(&e) = self.card_filter_effect(card, u32::try_from(c::EFFECT_SET_CONTROL).expect("fits"), true).last() {
            control = self.effect_get_value(e, Some(card), &[]) as u8;
            source = Some(e);
        }
        (control, source)
    }

    /// Upstream: `card::is_capable_change_control`.
    pub(crate) fn card_is_capable_change_control(&mut self, card: CardId) -> bool {
        self.card_is_affected_by_effect(card, u32::try_from(c::EFFECT_CANNOT_CHANGE_CONTROL).expect("fits")).is_none()
    }

    /// Upstream: `card::is_control_can_be_changed`.
    pub(crate) fn card_is_control_can_be_changed(&mut self, card: CardId, ignore_mzone: bool, zone: u32) -> bool {
        let k = &self.cards[card.0 as usize];
        let Some(ctl) = k.controller else { return false };
        if k.location != MZONE {
            return false;
        }
        assert!(k.data.card_type as u64 & c::TYPE_TRAPMONSTER == 0, "trap monsters in control changes are not ported yet");
        if !ignore_mzone && self.useable_count_other(Some(card), 1 - ctl.id(), MZONE, ctl.id(), crate::zones::LOCATION_REASON_CONTROL, zone).0 <= 0 {
            return false;
        }
        self.card_is_capable_change_control(card)
    }

    /// Upstream: `field::set_control`: adds the `EFFECT_SET_CONTROL` that makes the new controller stick.
    pub(crate) fn set_control(&mut self, card: CardId, player: u8, reset_phase: u16, reset_count: u8) {
        if self.card_refresh_control_status(card).0 == player {
            return;
        }
        let owner = self.core.reason_effect.and_then(|e| self.effects[e.0 as usize].handler).unwrap_or(card);
        let mut e = EffectData::new(Some(owner), PLAYER_NONE);
        e.handler = Some(card);
        e.kind = u16::try_from(c::EFFECT_TYPE_SINGLE).expect("fits");
        e.code = u32::try_from(c::EFFECT_SET_CONTROL).expect("fits");
        e.value = i32::from(player) as _;
        e.flag[0] = 0x0000_0400; // CANNOT_DISABLE
        e.reset_flag = (c::RESET_EVENT | 0xc6c_0000) as u32;
        if reset_count != 0 {
            e.reset_flag |= (c::RESET_PHASE as u32) | u32::from(reset_phase);
            if e.reset_flag & (c::RESET_SELF_TURN | c::RESET_OPPO_TURN) as u32 == 0 {
                e.reset_flag |= (c::RESET_SELF_TURN | c::RESET_OPPO_TURN) as u32;
            }
            e.reset_count = u16::from(reset_count);
        }
        self.effects.push(e);
        let id = EffectId(u32::try_from(self.effects.len() - 1).expect("effect count fits u32"));
        self.card_add_effect(card, id).expect("a control effect is always registrable");
        self.cards[card.0 as usize].controller = Player::from_id(player);
    }

    /// Upstream: `field::get_control`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn get_control(&mut self, mut targets: Vec<CardId>, reason_effect: Option<EffectId>, chose_player: u8, player: u8, reset_phase: u16, reset_count: u8, zone: u32) {
        targets.sort_unstable();
        self.proc.emplace(Unit::GetControl {
            reason_effect,
            chose_player,
            targets,
            player: Player::from_id(player).expect("a controlling player is 0 or 1"),
            reset_phase,
            reset_count,
            zone,
            destroy_set: Vec::new(),
            index: 0,
        });
    }

    /// Upstream: `field::process(Processors::GetControl&)`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn get_control_unit(
        &mut self,
        reason_effect: Option<EffectId>,
        chose_player: u8,
        targets: &mut Vec<CardId>,
        player: Player,
        reset_phase: u16,
        reset_count: u8,
        zone: u32,
        destroy_set: &mut Vec<CardId>,
        index: &mut usize,
        step: u16,
    ) -> Flow {
        let pid = player.id();
        match step {
            0 => {
                destroy_set.clear();
                let mut kept = Vec::new();
                for &card in targets.iter() {
                    let k = &self.cards[card.0 as usize];
                    assert!(k.data.card_type as u64 & c::TYPE_TRAPMONSTER == 0, "trap monsters in control changes are not ported yet");
                    let mut change = k.controller != Some(player) && k.controller.is_some() && k.location == MZONE;
                    change &= self.card_is_affected_by_effect(card, u32::try_from(c::EFFECT_CANNOT_CHANGE_CONTROL).expect("fits")).is_none();
                    if let Some(e) = reason_effect {
                        change &= self.card_is_affected_by(card, Some(e));
                    }
                    if change {
                        kept.push(card);
                    }
                }
                *targets = kept;
                let fcount = self.useable_count_other(None, pid, MZONE, pid, crate::zones::LOCATION_REASON_CONTROL, zone).0;
                if fcount <= 0 {
                    std::mem::swap(destroy_set, targets);
                    return Flow::Jump(5);
                }
                if targets.len() as i32 > fcount {
                    self.core.select_cards = targets.clone();
                    super::emit(&mut self.out, |w| {
                        w.u8(c::MSG_HINT as u8).u8(c::HINT_SELECTMSG as u8).u8(pid).u64(502);
                    });
                    let ct = u8::try_from(targets.len() as i32 - fcount).unwrap_or(u8::MAX);
                    self.proc.emplace(Unit::SelectCard { player, cancelable: false, min: ct, max: ct });
                    Flow::Next
                } else {
                    Flow::Jump(1)
                }
            }
            1 => {
                let returned = self.return_cards.list.clone();
                destroy_set.extend(returned.iter().copied());
                targets.retain(|t| !returned.contains(t));
                Flow::Next
            }
            2 => {
                *index = 0;
                Flow::Next
            }
            3 => {
                if *index >= targets.len() {
                    self.adjust_instant();
                    return Flow::Jump(4);
                }
                let card = targets[*index];
                let position = self.cards[card.0 as usize].position;
                let mover = if chose_player == PLAYER_NONE { player } else { Player::from_id(chose_player).expect("a chosen player is 0 or 1") };
                self.move_to_field(card, mover, player, MZONE, position, false, zone);
                Flow::Next
            }
            4 => {
                let card = targets[*index];
                self.cards[card.0 as usize].status |= c::STATUS_ATTACK_CANCELED as u32;
                self.set_control(card, pid, reset_phase, reset_count);
                self.card_reset(card, c::RESET_CONTROL as u32, c::RESET_EVENT as u32);
                *index += 1;
                Flow::Jump(2)
            }
            5 => {
                let reason_player = if chose_player == PLAYER_NONE { PLAYER_NONE } else { self.core.reason_player };
                targets.retain(|&t| u64::from(self.cards[t.0 as usize].location) & c::LOCATION_ONFIELD != 0);
                let _ = ONFIELD;
                for &card in targets.iter() {
                    self.raise_single_event(card, None, c::EVENT_CONTROL_CHANGED as u32, reason_effect, c::REASON_EFFECT as u32, reason_player, pid, 0);
                    self.raise_single_event(card, None, c::EVENT_MOVE as u32, reason_effect, c::REASON_EFFECT as u32, reason_player, pid, 0);
                }
                if !targets.is_empty() {
                    self.raise_event_cards(Some(targets.clone()), c::EVENT_CONTROL_CHANGED as u32, reason_effect, c::REASON_EFFECT as u32, reason_player, pid, 0);
                    self.raise_event_cards(Some(targets.clone()), c::EVENT_MOVE as u32, reason_effect, c::REASON_EFFECT as u32, reason_player, pid, 0);
                }
                self.process_single_event();
                self.process_instant_event();
                Flow::Next
            }
            6 => {
                if !destroy_set.is_empty() {
                    self.destroy_cards(std::mem::take(destroy_set), None, c::REASON_RULE as u32, PLAYER_NONE, 0);
                }
                Flow::Next
            }
            _ => {
                self.core.operated_set = targets.clone();
                self.set_returns_i32(i32::try_from(targets.len()).unwrap_or(i32::MAX));
                Flow::Done
            }
        }
    }

    /// Upstream: `Processors::Adjust` step 4: a monster whose controller differs from what its effects say goes back.
    pub(super) fn control_adjust(&mut self) {
        let mut sets: [Vec<CardId>; 2] = [Vec::new(), Vec::new()];
        for p in 0..2usize {
            let zone = self.field.players[p].mzone.clone();
            for card in zone.into_iter().flatten() {
                let current = self.cards[card.0 as usize].controller.map_or(PLAYER_NONE, Player::id);
                let (wanted, source) = self.card_refresh_control_status(card);
                if current != wanted && self.card_is_affected_by_effect(card, u32::try_from(c::EFFECT_CANNOT_CHANGE_CONTROL).expect("fits")).is_none() {
                    assert!(source.is_none_or(|e| self.effects[e.0 as usize].kind as u64 & c::EFFECT_TYPE_SINGLE != 0 && self.effects[e.0 as usize].condition == 0), "conditional or field control effects are not ported yet");
                    sets[p].push(card);
                }
            }
        }
        if !sets[0].is_empty() || !sets[1].is_empty() {
            self.core.re_adjust = true;
            let tp = self.infos.turn_player.id();
            self.get_control(std::mem::take(&mut sets[usize::from(1 - tp)]), None, PLAYER_NONE, tp, 0, 0, 0xff);
            self.get_control(std::mem::take(&mut sets[usize::from(tp)]), None, PLAYER_NONE, 1 - tp, 0, 0, 0xff);
        }
    }
}
