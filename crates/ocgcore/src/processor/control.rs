//! Control change: `Duel.GetControl`, `field::set_control` and the control step of `Adjust`.
//!
//! Upstream: `field::get_control`, `field::process(Processors::GetControl&)`, `field::set_control`,
//! `card::refresh_control_status` and `Processors::Adjust` step 4. Not ported (each asserts it is
//! absent instead of guessing):
//! `SelectCard` is ported, `filter_disable_related_cards` (nothing the gate admits is disable-related),
//! `SwapControl` and `ControlAdjust`.

use super::{Flow, GetControlStep, SwapControlStep, TrapAdjustStep, Unit};
use crate::api::Duel;
use crate::chain::PLAYER_NONE;
use crate::field::{MZONE, ONFIELD};
use crate::ids::{CardId, EffectId};
use crate::script::effect::EffectData;
use crate::types::constants as c;
use crate::types::Player;

impl Duel {
    /// Upstream: `card::refresh_control_status` (without `EFFECT_REMOVE_BRAINWASHING`): the owner, or the value of
    /// the newest `EFFECT_SET_CONTROL`.
    pub(crate) fn card_refresh_control_status(&mut self, card: CardId) -> (u8, Option<EffectId>) {
        let mut control = self.cards[card.0 as usize].owner.id();
        let mut source = None;
        let mut last_id = 0;
        if self.core.adjust.remove_brainwashing
            && self
                .card_is_affected_by_effect(card, c::EFFECT_REMOVE_BRAINWASHING as u32)
                .is_some()
        {
            last_id = self.core.adjust.last_control_changed_id;
        }
        if let Some(&e) = self
            .card_filter_effect(
                card,
                u32::try_from(c::EFFECT_SET_CONTROL).expect("fits"),
                true,
            )
            .last()
        {
            if self.effects[e.0 as usize].id >= last_id {
                control = self.effect_get_value(e, Some(card), &[]) as u8;
                source = Some(e);
            }
        }
        (control, source)
    }

    /// Upstream: `card::is_capable_change_control`.
    pub(crate) fn card_is_capable_change_control(&mut self, card: CardId) -> bool {
        self.card_is_affected_by_effect(
            card,
            u32::try_from(c::EFFECT_CANNOT_CHANGE_CONTROL).expect("fits"),
        )
        .is_none()
    }

    /// Upstream: `card::is_control_can_be_changed`.
    pub(crate) fn card_is_control_can_be_changed(
        &mut self,
        card: CardId,
        ignore_mzone: bool,
        zone: u32,
    ) -> bool {
        let k = &self.cards[card.0 as usize];
        let Some(ctl) = k.controller else {
            return false;
        };
        if k.location != MZONE {
            return false;
        }
        if !ignore_mzone
            && self
                .useable_count_card(
                    Some(card),
                    1 - ctl.id(),
                    MZONE,
                    ctl.id(),
                    crate::zones::LOCATION_REASON_CONTROL,
                    zone,
                )
                .0
                <= 0
        {
            return false;
        }
        if !self.field.is_flag(c::DUEL_TRAP_MONSTERS_NOT_USE_ZONE)
            && u64::from(self.card_get_type(card)) & c::TYPE_TRAPMONSTER != 0
            && self
                .useable_count_other(
                    Some(card),
                    1 - ctl.id(),
                    crate::field::SZONE,
                    ctl.id(),
                    crate::zones::LOCATION_REASON_CONTROL,
                    0xff,
                )
                .0
                <= 0
        {
            return false;
        }
        self.card_is_capable_change_control(card)
    }

    /// Upstream: `field::set_control`: adds the `EFFECT_SET_CONTROL` that makes the new controller stick.
    pub(crate) fn set_control(
        &mut self,
        card: CardId,
        player: u8,
        reset_phase: u16,
        reset_count: u8,
    ) {
        if (self.core.adjust.remove_brainwashing
            && self
                .card_is_affected_by_effect(card, c::EFFECT_REMOVE_BRAINWASHING as u32)
                .is_some())
            || self.card_refresh_control_status(card).0 == player
        {
            return;
        }
        let owner = self
            .core
            .reason_effect
            .and_then(|e| self.effect_get_handler(e))
            .unwrap_or(card);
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
        self.register_pushed_effect();
        let id = EffectId(u32::try_from(self.effects.len() - 1).expect("effect count fits u32"));
        self.card_add_effect(card, id)
            .expect("a control effect is always registrable");
        self.cards[card.0 as usize].controller = Player::from_id(player);
    }

    /// Upstream: `field::get_control`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn get_control(
        &mut self,
        mut targets: Vec<CardId>,
        reason_effect: Option<EffectId>,
        chose_player: u8,
        player: u8,
        reset_phase: u16,
        reset_count: u8,
        zone: u32,
    ) {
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

    /// Upstream: `field::swap_control`.
    pub(crate) fn swap_control(
        &mut self,
        reason_effect: Option<EffectId>,
        reason_player: u8,
        mut targets1: Vec<CardId>,
        mut targets2: Vec<CardId>,
        reset_phase: u16,
        reset_count: u8,
    ) {
        targets1.sort_unstable();
        targets2.sort_unstable();
        self.proc.emplace(Unit::SwapControl {
            reason_effect,
            reason_player,
            targets1,
            targets2,
            reset_phase,
            reset_count,
            self_selected_sequence: 0,
            index: 0,
        });
    }

    /// Upstream: `field::swap_card(pcard1, pcard2, new_sequence1, new_sequence2)` for two monsters of different controllers.
    fn swap_card_mzone(&mut self, card1: CardId, card2: CardId, new_s1: u8, new_s2: u8) {
        let (k1, k2) = (
            self.cards[card1.0 as usize].clone(),
            self.cards[card2.0 as usize].clone(),
        );
        let (Some(p1), Some(p2)) = (k1.controller, k2.controller) else {
            return;
        };
        let (s1, s2) = (k1.sequence, k2.sequence);
        assert!(
            p1 != p2 && k1.location == MZONE && k2.location == MZONE,
            "swap_card is ported for monsters of different controllers"
        );
        if (u32::from(new_s1) != s1
            && !self.field.is_location_useable(p1, MZONE, u32::from(new_s1)))
            || (u32::from(new_s2) != s2
                && !self.field.is_location_useable(p2, MZONE, u32::from(new_s2)))
        {
            return;
        }
        for (id, prev) in [(card1, &k1), (card2, &k2)] {
            let k = &mut self.cards[id.0 as usize];
            k.previous.controller = prev.controller;
            k.previous.location = prev.location;
            k.previous.sequence = prev.sequence;
            k.previous.position = prev.position;
        }
        let (f1, f2) = (self.field.next_field_id(), self.field.next_field_id());
        {
            let k = &mut self.cards[card1.0 as usize];
            k.controller = Some(p2);
            k.sequence = u32::from(new_s2);
            k.fieldid = f1;
            let k = &mut self.cards[card2.0 as usize];
            k.controller = Some(p1);
            k.sequence = u32::from(new_s1);
            k.fieldid = f2;
        }
        let (i1, i2) = (usize::from(p1.id()), usize::from(p2.id()));
        self.field.players[i1].mzone[s1 as usize] = None;
        self.field.players[i1].used_location &= !(1 << s1);
        self.field.players[i2].mzone[s2 as usize] = None;
        self.field.players[i2].used_location &= !(1 << s2);
        self.field.players[i2].mzone[new_s2 as usize] = Some(card1);
        self.field.players[i2].used_location |= 1 << new_s2;
        self.field.players[i1].mzone[new_s1 as usize] = Some(card2);
        self.field.players[i1].used_location |= 1 << new_s1;
        let (a1, a2) = (
            self.cards[card1.0 as usize].clone(),
            self.cards[card2.0 as usize].clone(),
        );
        if s1 == u32::from(new_s1) && s2 == u32::from(new_s2) {
            emit!(self, |w| {
                w.u8(c::MSG_SWAP as u8).u32(k1.data.code);
                k1.write_info_location(w);
                w.u32(k2.data.code);
                k2.write_info_location(w);
            });
        } else {
            let order: [(&crate::card::Card, &crate::card::Card); 2] = if s1 == u32::from(new_s1) {
                [(&k1, &a1), (&k2, &a2)]
            } else {
                [(&k2, &a2), (&k1, &a1)]
            };
            for (before, after) in order {
                emit!(self, |w| {
                    w.u8(c::MSG_MOVE as u8).u32(before.data.code);
                    before.write_info_location(w);
                    after.write_info_location(w);
                    w.u32(0);
                });
            }
        }
    }

    /// Upstream: `field::process(Processors::SwapControl&)`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn swap_control_unit(
        &mut self,
        reason_effect: Option<EffectId>,
        reason_player: u8,
        targets1: &mut Vec<CardId>,
        targets2: &mut Vec<CardId>,
        reset_phase: u16,
        reset_count: u8,
        self_selected_sequence: &mut u8,
        index: &mut usize,
        state: SwapControlStep,
    ) -> Flow {
        match state {
            SwapControlStep::Validate => {
                if targets1.is_empty() || targets2.is_empty() || targets1.len() != targets2.len() {
                    return Flow::goto(SwapControlStep::Fail);
                }
                let (Some(p1), Some(p2)) = (
                    self.cards[targets1[0].0 as usize].controller,
                    self.cards[targets2[0].0 as usize].controller,
                ) else {
                    return Flow::goto(SwapControlStep::Fail);
                };
                if p1 == p2 {
                    return Flow::goto(SwapControlStep::Fail);
                }
                for (list, owner) in [(targets1.clone(), p1), (targets2.clone(), p2)] {
                    for card in list {
                        let k = &self.cards[card.0 as usize];
                        if k.overlay_target.is_some()
                            || k.controller != Some(owner)
                            || k.location != MZONE
                            || !self.card_is_capable_change_control(card)
                        {
                            return Flow::goto(SwapControlStep::Fail);
                        }
                        if let Some(e) = reason_effect {
                            if !self.card_is_affected_by(card, Some(e)) {
                                return Flow::goto(SwapControlStep::Fail);
                            }
                        }
                    }
                }
                for (list, owner) in [(&*targets1, p1), (&*targets2, p2)] {
                    let mut ct = self
                        .useable_count_other(
                            None,
                            owner.id(),
                            MZONE,
                            reason_player,
                            crate::zones::LOCATION_REASON_CONTROL,
                            0xff,
                        )
                        .0;
                    ct -= list
                        .iter()
                        .filter(|&&t| self.cards[t.0 as usize].sequence >= 5)
                        .count() as i32;
                    if ct < 0 {
                        return Flow::goto(SwapControlStep::Fail);
                    }
                }
                for &t in targets1.iter().chain(targets2.iter()) {
                    let k = &self.cards[t.0 as usize];
                    if k.unique_code != 0 && u64::from(k.unique_location) & c::LOCATION_MZONE != 0 {
                        self.remove_unique_card(t);
                    }
                }
                *index = 0;
                Flow::goto(SwapControlStep::NextPair)
            }
            SwapControlStep::NextPair => {
                if *index >= targets1.len() {
                    return Flow::goto(SwapControlStep::Settle);
                }
                let (card1, card2) = (targets1[*index], targets2[*index]);
                let k1 = &self.cards[card1.0 as usize];
                let (p1, s1) = (k1.controller.expect("on the field"), k1.sequence);
                let flag = self
                    .useable_count_other(
                        None,
                        p1.id(),
                        MZONE,
                        reason_player,
                        crate::zones::LOCATION_REASON_CONTROL,
                        0xff,
                    )
                    .1;
                let flag = (flag & !(1u32 << s1) & 0xff) | !0x1f;
                let code = self.cards[card2.0 as usize].data.code;
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(p1.id())
                        .u64(u64::from(code));
                });
                self.proc.emplace(Unit::SelectPlace {
                    player: p1,
                    flag,
                    count: 1,
                    disable_field: false,
                });
                Flow::Next
            }
            SwapControlStep::TakeZone => {
                *self_selected_sequence = self.returns_byte(2);
                let (card1, card2) = (targets1[*index], targets2[*index]);
                let k2 = &self.cards[card2.0 as usize];
                let (p2, s2) = (k2.controller.expect("on the field"), k2.sequence);
                let flag = self
                    .useable_count_other(
                        None,
                        p2.id(),
                        MZONE,
                        reason_player,
                        crate::zones::LOCATION_REASON_CONTROL,
                        0xff,
                    )
                    .1;
                let flag = (flag & !(1u32 << s2) & 0xff) | !0x1f;
                let code = self.cards[card1.0 as usize].data.code;
                emit!(self, |w| {
                    w.u8(c::MSG_HINT as u8)
                        .u8(c::HINT_SELECTMSG as u8)
                        .u8(p2.id())
                        .u64(u64::from(code));
                });
                self.proc.emplace(Unit::SelectPlace {
                    player: p2,
                    flag,
                    count: 1,
                    disable_field: false,
                });
                Flow::Next
            }
            SwapControlStep::Swap => {
                let (card1, card2) = (targets1[*index], targets2[*index]);
                let (p1, p2) = (
                    self.cards[card1.0 as usize]
                        .controller
                        .expect("on the field"),
                    self.cards[card2.0 as usize]
                        .controller
                        .expect("on the field"),
                );
                let new_s2 = self.returns_byte(2);
                self.swap_card_mzone(card1, card2, *self_selected_sequence, new_s2);
                self.card_reset(card1, c::RESET_CONTROL as u32, c::RESET_EVENT as u32);
                self.card_reset(card2, c::RESET_CONTROL as u32, c::RESET_EVENT as u32);
                self.set_control(card1, p2.id(), reset_phase, reset_count);
                self.set_control(card2, p1.id(), reset_phase, reset_count);
                self.cards[card1.0 as usize].status |= c::STATUS_ATTACK_CANCELED as u32;
                self.cards[card2.0 as usize].status |= c::STATUS_ATTACK_CANCELED as u32;
                *index += 1;
                Flow::goto(SwapControlStep::NextPair)
            }
            SwapControlStep::Settle => {
                targets1.extend(targets2.iter().copied());
                targets1.sort_unstable();
                for &card in targets1.iter() {
                    let k = &self.cards[card.0 as usize];
                    if k.unique_code != 0 && u64::from(k.unique_location) & c::LOCATION_MZONE != 0 {
                        self.add_unique_card(card);
                    }
                    let controller = self.cards[card.0 as usize]
                        .controller
                        .map_or(PLAYER_NONE, |p| p.id());
                    self.raise_single_event(
                        card,
                        None,
                        c::EVENT_CONTROL_CHANGED as u32,
                        reason_effect,
                        c::REASON_EFFECT as u32,
                        reason_player,
                        controller,
                        0,
                    );
                    self.raise_single_event(
                        card,
                        None,
                        c::EVENT_MOVE as u32,
                        reason_effect,
                        c::REASON_EFFECT as u32,
                        reason_player,
                        controller,
                        0,
                    );
                }
                self.raise_event_cards(
                    Some(targets1.clone()),
                    c::EVENT_CONTROL_CHANGED as u32,
                    reason_effect,
                    c::REASON_EFFECT as u32,
                    reason_player,
                    0,
                    0,
                );
                self.raise_event_cards(
                    Some(targets1.clone()),
                    c::EVENT_MOVE as u32,
                    reason_effect,
                    c::REASON_EFFECT as u32,
                    reason_player,
                    0,
                    0,
                );
                self.process_single_event();
                self.process_instant_event();
                Flow::Next
            }
            SwapControlStep::Succeed => {
                self.core.selection.operated_set = targets1.clone();
                self.set_returns_i32(1);
                Flow::Done
            }
            SwapControlStep::Fail => {
                self.core.selection.operated_set.clear();
                self.set_returns_i32(0);
                Flow::Done
            }
            SwapControlStep::Finish => Flow::Done,
        }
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
        state: GetControlStep,
    ) -> Flow {
        let pid = player.id();
        match state {
            GetControlStep::Filter => {
                destroy_set.clear();
                let mut kept = Vec::new();
                for &card in targets.iter() {
                    let k = &self.cards[card.0 as usize];
                    let mut change = k.controller != Some(player)
                        && k.controller.is_some()
                        && k.location == MZONE;
                    change &= self
                        .card_is_affected_by_effect(
                            card,
                            u32::try_from(c::EFFECT_CANNOT_CHANGE_CONTROL).expect("fits"),
                        )
                        .is_none();
                    if let Some(e) = reason_effect {
                        change &= self.card_is_affected_by(card, Some(e));
                    }
                    if !self.field.is_flag(c::DUEL_TRAP_MONSTERS_NOT_USE_ZONE)
                        && u64::from(self.card_get_type(card)) & c::TYPE_TRAPMONSTER != 0
                        && self
                            .useable_count_other(
                                Some(card),
                                pid,
                                crate::field::SZONE,
                                pid,
                                crate::zones::LOCATION_REASON_CONTROL,
                                0xff,
                            )
                            .0
                            <= 0
                    {
                        change = false;
                    }
                    if change {
                        kept.push(card);
                    }
                }
                *targets = kept;
                let fcount = self
                    .useable_count_other(
                        None,
                        pid,
                        MZONE,
                        pid,
                        crate::zones::LOCATION_REASON_CONTROL,
                        zone,
                    )
                    .0;
                if fcount <= 0 {
                    std::mem::swap(destroy_set, targets);
                    return Flow::goto(GetControlStep::Destroy);
                }
                if targets.len() as i32 > fcount {
                    self.core.selection.select_cards = targets.clone();
                    emit!(self, |w| {
                        w.u8(c::MSG_HINT as u8)
                            .u8(c::HINT_SELECTMSG as u8)
                            .u8(pid)
                            .u64(502);
                    });
                    let ct = u8::try_from(targets.len() as i32 - fcount).unwrap_or(u8::MAX);
                    self.proc.emplace(Unit::SelectCard {
                        player,
                        cancelable: false,
                        min: ct,
                        max: ct,
                    });
                    Flow::Next
                } else {
                    Flow::goto(GetControlStep::Reset)
                }
            }
            GetControlStep::Prune => {
                let returned = self.return_cards.list.clone();
                destroy_set.extend(returned.iter().copied());
                targets.retain(|t| !returned.contains(t));
                for &t in targets.iter() {
                    let k = &self.cards[t.0 as usize];
                    if k.unique_code != 0 && u64::from(k.unique_location) & c::LOCATION_MZONE != 0 {
                        self.remove_unique_card(t);
                    }
                }
                Flow::Next
            }
            GetControlStep::Reset => {
                *index = 0;
                Flow::Next
            }
            GetControlStep::Loop => {
                if *index >= targets.len() {
                    self.adjust_instant();
                    return Flow::goto(GetControlStep::Reason);
                }
                let card = targets[*index];
                let position = self.cards[card.0 as usize].position;
                let mover = if chose_player == PLAYER_NONE {
                    player
                } else {
                    Player::from_id(chose_player).expect("a chosen player is 0 or 1")
                };
                self.move_to_field(card, mover, player, MZONE, position, false, zone);
                Flow::Next
            }
            GetControlStep::Take => {
                let card = targets[*index];
                self.cards[card.0 as usize].status |= c::STATUS_ATTACK_CANCELED as u32;
                self.set_control(card, pid, reset_phase, reset_count);
                self.card_reset(card, c::RESET_CONTROL as u32, c::RESET_EVENT as u32);
                *index += 1;
                Flow::goto(GetControlStep::Loop)
            }
            GetControlStep::Reason => {
                let reason_player = if chose_player == PLAYER_NONE {
                    PLAYER_NONE
                } else {
                    self.core.reason_player
                };
                targets.retain(|&t| {
                    u64::from(self.cards[t.0 as usize].location) & c::LOCATION_ONFIELD != 0
                });
                let _ = ONFIELD;
                for &card in targets.iter() {
                    let k = &self.cards[card.0 as usize];
                    if k.unique_code != 0 && u64::from(k.unique_location) & c::LOCATION_MZONE != 0 {
                        self.add_unique_card(card);
                    }
                    self.raise_single_event(
                        card,
                        None,
                        c::EVENT_CONTROL_CHANGED as u32,
                        reason_effect,
                        c::REASON_EFFECT as u32,
                        reason_player,
                        pid,
                        0,
                    );
                    self.raise_single_event(
                        card,
                        None,
                        c::EVENT_MOVE as u32,
                        reason_effect,
                        c::REASON_EFFECT as u32,
                        reason_player,
                        pid,
                        0,
                    );
                }
                if !targets.is_empty() {
                    self.raise_event_cards(
                        Some(targets.clone()),
                        c::EVENT_CONTROL_CHANGED as u32,
                        reason_effect,
                        c::REASON_EFFECT as u32,
                        reason_player,
                        pid,
                        0,
                    );
                    self.raise_event_cards(
                        Some(targets.clone()),
                        c::EVENT_MOVE as u32,
                        reason_effect,
                        c::REASON_EFFECT as u32,
                        reason_player,
                        pid,
                        0,
                    );
                }
                self.process_single_event();
                self.process_instant_event();
                Flow::Next
            }
            GetControlStep::Destroy => {
                if !destroy_set.is_empty() {
                    self.destroy_cards(
                        std::mem::take(destroy_set),
                        None,
                        c::REASON_RULE as u32,
                        PLAYER_NONE,
                        0,
                    );
                }
                Flow::Next
            }
            GetControlStep::Finish => {
                self.core.selection.operated_set = targets.clone();
                self.set_returns_i32(i32::try_from(targets.len()).unwrap_or(i32::MAX));
                Flow::Done
            }
        }
    }

    /// Upstream: `field::process(Processors::TrapMonsterAdjust&)`: the Trap Monsters of `core.adjust.trap_monster_adjust_set` return to
    /// the Spell/Trap Zone (the player chooses which stay when there are too few zones; the rest go to the Graveyard).
    pub(super) fn trap_monster_adjust_unit(
        &mut self,
        to_grave: &mut Vec<CardId>,
        oppo_selection: &mut bool,
        state: TrapAdjustStep,
    ) -> Flow {
        let check_player = |this: &Self, oppo: bool| {
            if oppo {
                this.infos.turn_player.opponent()
            } else {
                this.infos.turn_player
            }
        };
        match state {
            TrapAdjustStep::Begin => {
                if !self.field.is_flag(c::DUEL_TRAP_MONSTERS_NOT_USE_ZONE) {
                    return Flow::goto(TrapAdjustStep::Finish);
                }
                to_grave.clear();
                Flow::Next
            }
            TrapAdjustStep::Count => {
                let cp = check_player(self, *oppo_selection);
                let ci = usize::from(cp.id());
                self.refresh_location_info_instant();
                let fcount = self
                    .useable_count_other(None, cp.id(), crate::field::SZONE, cp.id(), 0, 0xff)
                    .0;
                if fcount <= 0 {
                    to_grave.extend(std::mem::take(
                        &mut self.core.adjust.trap_monster_adjust_set[ci],
                    ));
                    to_grave.sort_unstable();
                    to_grave.dedup();
                    Flow::goto(TrapAdjustStep::AfterSend)
                } else if self.core.adjust.trap_monster_adjust_set[ci].len() as i32 > fcount {
                    let ct = u8::try_from(
                        self.core.adjust.trap_monster_adjust_set[ci].len() as i32 - fcount,
                    )
                    .unwrap_or(u8::MAX);
                    self.core.selection.select_cards =
                        self.core.adjust.trap_monster_adjust_set[ci].clone();
                    emit!(self, |w| {
                        w.u8(c::MSG_HINT as u8)
                            .u8(c::HINT_SELECTMSG as u8)
                            .u8(cp.id())
                            .u64(502);
                    });
                    self.proc.emplace(Unit::SelectCard {
                        player: cp,
                        cancelable: false,
                        min: ct,
                        max: ct,
                    });
                    Flow::Next
                } else {
                    Flow::goto(TrapAdjustStep::AfterSend)
                }
            }
            TrapAdjustStep::AfterSelect | TrapAdjustStep::AfterSend => {
                if state == TrapAdjustStep::AfterSelect {
                    let ci = usize::from(check_player(self, *oppo_selection).id());
                    for card in self.return_cards.list.clone() {
                        if !to_grave.contains(&card) {
                            to_grave.push(card);
                            to_grave.sort_unstable();
                        }
                        self.core.adjust.trap_monster_adjust_set[ci].retain(|&k| k != card);
                    }
                }
                if !*oppo_selection {
                    *oppo_selection = true;
                    return Flow::goto(TrapAdjustStep::Count);
                }
                Flow::Next
            }
            TrapAdjustStep::Finish => {
                let mut tp = self.infos.turn_player;
                for _ in 0..2 {
                    for card in std::mem::take(
                        &mut self.core.adjust.trap_monster_adjust_set[usize::from(tp.id())],
                    ) {
                        self.card_reset(card, c::RESET_TURN_SET as u32, c::RESET_EVENT as u32);
                        if !self.field.is_flag(c::DUEL_TRAP_MONSTERS_NOT_USE_ZONE) {
                            self.refresh_location_info_instant();
                        }
                        let position = self.cards[card.0 as usize].position;
                        self.move_trap_monster_back(card, tp, position);
                    }
                    tp = tp.opponent();
                }
                if !to_grave.is_empty() {
                    self.send_to_grave(std::mem::take(to_grave), c::REASON_RULE as u32, None, None);
                }
                Flow::Done
            }
        }
    }

    /// Upstream: `Processors::Adjust` step 4: a monster whose controller differs from what its effects say goes back.
    pub(super) fn control_adjust(&mut self) {
        let mut sets: [Vec<CardId>; 2] = [Vec::new(), Vec::new()];
        let mut reason_cards: Vec<CardId> = Vec::new();
        for p in 0..2usize {
            let zone = self.field.players[p].mzone.clone();
            for card in zone.into_iter().flatten() {
                let current = self.cards[card.0 as usize]
                    .controller
                    .map_or(PLAYER_NONE, Player::id);
                let (wanted, source) = self.card_refresh_control_status(card);
                if current != wanted && self.card_is_capable_change_control(card) {
                    sets[p].push(card);
                    if let Some(e) = source {
                        let d = &self.effects[e.0 as usize];
                        if d.kind as u64 & c::EFFECT_TYPE_SINGLE == 0 || d.condition != 0 {
                            if let Some(h) = self.effects[e.0 as usize].handler {
                                if !reason_cards.contains(&h) {
                                    reason_cards.push(h);
                                }
                            }
                        }
                    }
                }
            }
        }
        if !sets[0].is_empty() || !sets[1].is_empty() {
            self.core.adjust.re_adjust = true;
            let tp = self.infos.turn_player.id();
            self.get_control(
                std::mem::take(&mut sets[usize::from(1 - tp)]),
                None,
                PLAYER_NONE,
                tp,
                0,
                0,
                0xff,
            );
            self.get_control(
                std::mem::take(&mut sets[usize::from(tp)]),
                None,
                PLAYER_NONE,
                1 - tp,
                0,
                0,
                0xff,
            );
            reason_cards.sort_unstable();
            let mut destroy = Vec::new();
            for r in reason_cards {
                let n = self.core.adjust.readjust_map.entry(r).or_insert(0);
                *n += 1;
                if *n > 3 {
                    destroy.push(r);
                }
            }
            if !destroy.is_empty() {
                self.destroy_cards(destroy, None, c::REASON_RULE as u32, PLAYER_NONE, 0);
            }
        }
        self.core.adjust.last_control_changed_id = self.field.field_id;
    }

    /// Upstream: `Processors::Adjust` step 5, "remove brainwashing": under `EFFECT_REMOVE_BRAINWASHING` the control effects
    /// without a condition are removed and the monsters go back to their owners.
    pub(super) fn remove_brainwashing_adjust(&mut self) {
        if !self.core.adjust.brainwashing_check {
            return;
        }
        let mut sets: [Vec<CardId>; 2] = [Vec::new(), Vec::new()];
        let eset = self.filter_field_effect(c::EFFECT_REMOVE_BRAINWASHING);
        self.core.adjust.remove_brainwashing = !eset.is_empty();
        if self.core.adjust.remove_brainwashing {
            for p in 0..2usize {
                let zone = self.field.players[p].mzone.clone();
                for card in zone.into_iter().flatten() {
                    if self
                        .card_is_affected_by_effect(card, c::EFFECT_REMOVE_BRAINWASHING as u32)
                        .is_none()
                    {
                        continue;
                    }
                    let list: Vec<EffectId> = self.cards[card.0 as usize]
                        .effects
                        .single
                        .range(c::EFFECT_SET_CONTROL as u32)
                        .into_iter()
                        .collect();
                    for e in list {
                        if self.effects[e.0 as usize].condition == 0 {
                            self.card_remove_effect(card, e)
                                .expect("a control effect is removable");
                        }
                    }
                    if self.cards[card.0 as usize].owner.id() as usize != p
                        && self.card_is_capable_change_control(card)
                    {
                        sets[p].push(card);
                    }
                }
            }
        }
        if !sets[0].is_empty() || !sets[1].is_empty() {
            self.core.adjust.re_adjust = true;
            let tp = self.infos.turn_player.id();
            self.get_control(
                std::mem::take(&mut sets[usize::from(1 - tp)]),
                None,
                PLAYER_NONE,
                tp,
                0,
                0,
                0xff,
            );
            self.get_control(
                std::mem::take(&mut sets[usize::from(tp)]),
                None,
                PLAYER_NONE,
                1 - tp,
                0,
                0,
                0xff,
            );
        }
    }
}
