//! Special Summon by effect: `Duel.SpecialSummon`, `Duel.SpecialSummonStep` and
//! `Duel.SpecialSummonComplete`.
//!
//! Upstream: `field::special_summon`, `special_summon_step`, `special_summon_complete`,
//! `Processors::SpSummon` and `Processors::SpSummonStep`, plus `field::is_player_can_spsummon` and
//! `card::is_can_be_special_summoned`. Not ported (each asserts it is absent instead of guessing):
//! the Extra Monster Zone rules (`DUEL_EMZONE`), the old once-per-turn rules
//! (`DUEL_CANNOT_SUMMON_OATH_OLD`),
//! `EFFECT_SPSUMMON_COST`, `EFFECT_DEVINE_LIGHT`, the special-summon count limits, custom activity
//! counters and summon materials.

use super::{emit, timing, Flow, Unit};
use crate::api::{Duel, Host};
use crate::chain::PLAYER_NONE;
use crate::effects::CArg;
use crate::field::MZONE;
use crate::ids::{CardId, EffectId, GroupId};
use crate::types::constants as c;
use crate::types::Player;

const SUMMON_TYPE_SPECIAL: u32 = 0x4000_0000;

fn t(code: u64) -> u32 {
    u32::try_from(code).expect("an effect code fits u32")
}

impl<H: Host> Duel<H> {
    /// A read-only group of `cards`.
    fn new_readonly_group(&mut self, cards: Vec<CardId>) -> GroupId {
        self.new_event_group(cards)
    }

    /// Upstream: `field::is_player_can_spsummon`.
    pub(crate) fn is_player_can_spsummon(&mut self, reason_effect: Option<EffectId>, sumtype: u32, mut sumpos: u32, playerid: u8, toplayer: u8, card: CardId) -> bool {
        if self.card_is_affected_by_effect(card, t(c::EFFECT_CANNOT_SPECIAL_SUMMON)).is_some() {
            return false;
        }
        let k = &self.cards[card.0 as usize];
        if k.status & c::STATUS_FORBIDDEN as u32 != 0 {
            return false;
        }
        let ty = u64::from(k.data.card_type);
        if ty & c::TYPE_TOKEN != 0 && u64::from(k.location) & c::LOCATION_ONFIELD != 0 {
            return false;
        }
        if ty & c::TYPE_LINK != 0 && ty & c::TYPE_MONSTER != 0 {
            sumpos &= c::POS_FACEUP_ATTACK as u32;
        }
        if sumpos == 0 {
            return false;
        }
        let sumtype = sumtype | SUMMON_TYPE_SPECIAL;
        assert!(self.card_filter_effect(card, t(c::EFFECT_SPSUMMON_COST), false).is_empty(), "EFFECT_SPSUMMON_COST is not ported yet");
        assert!(self.filter_player_effect(playerid, c::EFFECT_DEVINE_LIGHT).is_empty(), "EFFECT_DEVINE_LIGHT is not ported yet");
        for eff in self.filter_player_effect(playerid, c::EFFECT_CANNOT_SPECIAL_SUMMON) {
            let target = self.effects[eff.0 as usize].target;
            if target == 0 {
                return false;
            }
            let args = [CArg::Effect(Some(eff)), CArg::Card(card), CArg::Int(i64::from(playerid)), CArg::Int(i64::from(sumtype)), CArg::Int(i64::from(sumpos)), CArg::Int(i64::from(toplayer)), CArg::Effect(reason_effect), CArg::Effect(None)];
            if self.check_condition_args(target, &args) {
                return false;
            }
        }
        for eff in self.filter_player_effect(playerid, c::EFFECT_FORCE_SPSUMMON_POSITION) {
            let target = self.effects[eff.0 as usize].target;
            if target != 0 {
                let args = [CArg::Effect(Some(eff)), CArg::Card(card), CArg::Int(i64::from(playerid)), CArg::Int(i64::from(sumtype)), CArg::Int(i64::from(sumpos)), CArg::Int(i64::from(toplayer)), CArg::Effect(reason_effect)];
                if !self.check_condition_args(target, &args) {
                    continue;
                }
            }
            sumpos &= self.effect_get_value(eff, None, &[]) as u32;
            if sumpos == 0 {
                return false;
            }
        }
        // `check_spsummon_once`; `check_spsummon_counter` needs the count-limit effects (not ported)
        self.check_spsummon_once(card, playerid)
    }

    /// Upstream: `field::check_spsummon_once`.
    pub(crate) fn check_spsummon_once(&self, card: CardId, player: u8) -> bool {
        let code = self.cards[card.0 as usize].spsummon_code;
        code == 0 || self.core.spsummon_once_map[usize::from(player)].get(&code).is_none_or(|&n| n == 0)
    }

    /// The `spsummon_once_map` increments shared by the old-negate and the normal count points of `SpSummon`.
    fn count_spsummon_once(&mut self, cards: &[CardId]) {
        let Some(sp) = cards.first().and_then(|&x| self.cards[x.0 as usize].summon_player) else { return };
        let codes: std::collections::BTreeSet<u32> = cards.iter().map(|&x| self.cards[x.0 as usize].spsummon_code).filter(|&n| n != 0).collect();
        for code in codes {
            *self.core.spsummon_once_map[usize::from(sp.id())].entry(code).or_insert(0) += 1;
        }
    }

    /// Upstream: `card::is_can_be_special_summoned`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn card_can_be_special_summoned(&mut self, card: CardId, reason_effect: EffectId, sumtype: u32, sumpos: u32, sumplayer: u8, toplayer: u8, nocheck: bool, nolimit: bool, zone: u32) -> bool {
        if self.effects[reason_effect.0 as usize].handler == Some(card) {
            self.effects[reason_effect.0 as usize].status |= c::EFFECT_STATUS_SUMMON_SELF as u16;
        }
        let k = &self.cards[card.0 as usize];
        if u64::from(k.location) == c::LOCATION_MZONE {
            return false;
        }
        if !nolimit && self.card_is_affected_by_effect(card, t(c::EFFECT_REVIVE_LIMIT)).is_some() && self.cards[card.0 as usize].status & c::STATUS_PROC_COMPLETE as u32 == 0 {
            let k = &self.cards[card.0 as usize];
            let (loc, ty) = (u64::from(k.location), u64::from(k.data.card_type));
            if loc & (c::LOCATION_GRAVE | c::LOCATION_REMOVED | c::LOCATION_SZONE) != 0 || (!nocheck && loc & (c::LOCATION_DECK | c::LOCATION_HAND) != 0) {
                return false;
            }
            if ty & c::TYPE_PENDULUM != 0 && loc == c::LOCATION_EXTRA && u64::from(k.position) & c::POS_FACEUP != 0 {
                return false;
            }
            if loc == c::LOCATION_OVERLAY {
                return false;
            }
        }
        let k = &self.cards[card.0 as usize];
        let ty = u64::from(k.data.card_type);
        let faceup_extra_pendulum = ty & c::TYPE_PENDULUM != 0 && u64::from(k.location) == c::LOCATION_EXTRA && u64::from(k.position) & c::POS_FACEUP != 0;
        let st = u64::from(sumtype);
        if faceup_extra_pendulum && (st == 0x4300_0000 || st == 0x4600_0000 || st == 0x4900_0000) {
            return false;
        }
        assert!(self.filter_player_effect(sumplayer.min(1), c::EFFECT_DEVINE_LIGHT).is_empty(), "EFFECT_DEVINE_LIGHT is not ported yet");
        let sumtype = sumtype | SUMMON_TYPE_SPECIAL;
        if sumplayer <= 1 && !self.is_player_can_spsummon(Some(reason_effect), sumtype, sumpos, sumplayer, toplayer, card) {
            return false;
        }
        if self.card_is_affected_by_effect(card, t(c::EFFECT_CANNOT_SPECIAL_SUMMON)).is_some() || self.cards[card.0 as usize].status & c::STATUS_FORBIDDEN as u32 != 0 {
            return false;
        }
        if zone != 0xff && self.useable_count_other(Some(card), toplayer, MZONE, sumplayer, crate::zones::LOCATION_REASON_TOFIELD, zone).0 <= 0 {
            return false;
        }
        assert!(self.card_filter_effect(card, t(c::EFFECT_SPSUMMON_COST), false).is_empty(), "EFFECT_SPSUMMON_COST is not ported yet");
        if !nocheck {
            if u64::from(self.cards[card.0 as usize].data.card_type) & c::TYPE_MONSTER == 0 {
                return false;
            }
            for e in self.card_filter_effect(card, t(c::EFFECT_SPSUMMON_CONDITION), false) {
                let args = [CArg::Effect(Some(reason_effect)), CArg::Int(i64::from(sumplayer)), CArg::Int(i64::from(sumtype)), CArg::Int(i64::from(sumpos)), CArg::Int(i64::from(toplayer))];
                if !self.effect_check_value_condition(e, &args) {
                    return false;
                }
            }
        }
        true
    }

    /// Records the special-summon parameters on `target` (the common part of `special_summon` and
    /// `special_summon_step`).
    #[allow(clippy::too_many_arguments)]
    fn prepare_special_summon(&mut self, target: CardId, sumtype: u32, sumplayer: u8, playerid: u8, nocheck: bool, nolimit: bool, positions: u32, forced: &[EffectId]) {
        let (reason_effect, reason_player) = (self.core.reason_effect, self.core.reason_player);
        let sumtype = (sumtype & 0x0f00_ffff) | SUMMON_TYPE_SPECIAL;
        let k = &mut self.cards[target.0 as usize];
        k.temp_reason = (k.reason, k.reason_effect, k.reason_player);
        k.summon_type = sumtype;
        k.summon_location = k.location;
        k.summon_sequence = k.sequence;
        k.summon_player = Player::from_id(sumplayer);
        k.reason = c::REASON_SPSUMMON as u32;
        k.reason_effect = reason_effect;
        k.reason_player = Player::from_id(reason_player);
        let mut pos = positions;
        for &eff in forced {
            let tgt = self.effects[eff.0 as usize].target;
            if tgt != 0 {
                let args = [CArg::Effect(Some(eff)), CArg::Card(target), CArg::Int(i64::from(reason_player)), CArg::Int(i64::from(sumtype)), CArg::Int(i64::from(pos)), CArg::Int(i64::from(playerid)), CArg::Effect(reason_effect)];
                if !self.check_condition_args(tgt, &args) {
                    continue;
                }
            }
            pos &= self.effect_get_value(eff, None, &[]) as u32;
        }
        self.cards[target.0 as usize].spsummon_param = (u32::from(playerid) << 24) | (u32::from(nocheck) << 16) | (u32::from(nolimit) << 8) | pos;
    }

    /// Upstream: `field::special_summon`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn special_summon(&mut self, targets: Vec<CardId>, sumtype: u32, sumplayer: u8, playerid: u8, nocheck: bool, nolimit: bool, positions: u32, zone: u32) {
        assert!(!self.field.is_flag(c::DUEL_EMZONE), "the Extra Monster Zone rules are not ported yet");
        assert!(!self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD), "the old special summon counting is not ported yet");
        assert!(positions & c::POS_FACEDOWN as u32 == 0 || self.filter_player_effect(sumplayer, c::EFFECT_DEVINE_LIGHT).is_empty(), "EFFECT_DEVINE_LIGHT is not ported yet");
        let forced = self.filter_player_effect(sumplayer, c::EFFECT_FORCE_SPSUMMON_POSITION);
        let mut sorted = targets;
        sorted.sort_unstable();
        sorted.dedup();
        for &target in &sorted {
            self.prepare_special_summon(target, sumtype, sumplayer, playerid, nocheck, nolimit, positions, &forced);
        }
        let group = self.new_readonly_group(sorted);
        let (reason_effect, reason_player) = (self.core.reason_effect, self.core.reason_player);
        self.proc.emplace(Unit::SpSummon { reason_effect, reason_player, targets: group, zone });
    }

    /// Upstream: `field::special_summon_step`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn special_summon_step(&mut self, target: CardId, sumtype: u32, sumplayer: u8, playerid: u8, nocheck: bool, nolimit: bool, positions: u32, zone: u32) {
        assert!(!self.field.is_flag(c::DUEL_EMZONE), "the Extra Monster Zone rules are not ported yet");
        assert!(!self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD), "the old special summon counting is not ported yet");
        assert!(positions & c::POS_FACEDOWN as u32 == 0 || self.filter_player_effect(sumplayer, c::EFFECT_DEVINE_LIGHT).is_empty(), "EFFECT_DEVINE_LIGHT is not ported yet");
        let forced = self.filter_player_effect(sumplayer, c::EFFECT_FORCE_SPSUMMON_POSITION);
        self.prepare_special_summon(target, sumtype, sumplayer, playerid, nocheck, nolimit, positions, &forced);
        self.proc.emplace(Unit::SpSummonStep { targets: None, target, zone });
    }

    /// Upstream: `field::special_summon_complete`.
    pub(crate) fn special_summon_complete(&mut self) {
        let cards = std::mem::take(&mut self.core.special_summoning);
        let group = self.new_readonly_group(cards);
        let (reason_effect, reason_player) = (self.core.reason_effect, self.core.reason_player);
        self.proc.emplace_at(Unit::SpSummon { reason_effect, reason_player, targets: group, zone: 0 }, 1);
    }

    /// Upstream: `field::process(Processors::SpSummonStep&)`.
    pub(super) fn sp_summon_step(&mut self, targets: Option<GroupId>, target: CardId, zone: u32, step: u16) -> Flow {
        let param = self.cards[target.0 as usize].spsummon_param;
        let (playerid, nocheck, positions) = (((param >> 24) & 0xf) as u8, (param >> 16) & 0xff != 0, param & 0xff);
        let sumplayer = self.cards[target.0 as usize].summon_player.expect("a summoned card has a summon player");
        match step {
            0 => {
                let sumtype = self.cards[target.0 as usize].summon_type & 0xff00_ffff;
                let loc = u64::from(self.cards[target.0 as usize].location);
                if self.card_is_affected_by_effect(target, t(c::EFFECT_REVIVE_LIMIT)).is_some() && self.cards[target.0 as usize].status & c::STATUS_PROC_COMPLETE as u32 == 0 {
                    let nolimit = (param >> 8) & 0xff != 0;
                    if (!nolimit && loc & 0x38 != 0) || (!nocheck && !nolimit && loc & 0x3 != 0) {
                        return Flow::Jump(4);
                    }
                }
                let reason_effect = self.core.reason_effect;
                let k = &self.cards[target.0 as usize];
                let (on_field, not_monster) = (u64::from(k.location) == c::LOCATION_MZONE, u64::from(k.data.card_type) & c::TYPE_MONSTER == 0);
                if on_field || !self.is_player_can_spsummon(reason_effect, sumtype, positions, sumplayer.id(), playerid, target) || (!nocheck && not_monster) {
                    return Flow::Jump(4);
                }
                if self.useable_count_other(Some(target), playerid, MZONE, sumplayer.id(), crate::zones::LOCATION_REASON_TOFIELD, zone).0 <= 0 {
                    if u64::from(self.cards[target.0 as usize].location) != c::LOCATION_GRAVE {
                        self.core.ss_tograve_set.push(target);
                    }
                    return Flow::Jump(4);
                }
                if !nocheck {
                    let (summon_type, reason) = (self.cards[target.0 as usize].summon_type & 0xff00_ffff, self.core.reason_effect);
                    for e in self.card_filter_effect(target, t(c::EFFECT_SPSUMMON_CONDITION), false) {
                        let args = [CArg::Effect(reason), CArg::Int(i64::from(sumplayer.id())), CArg::Int(i64::from(summon_type)), CArg::Int(i64::from(positions)), CArg::Int(i64::from(playerid))];
                        if !self.effect_check_value_condition(e, &args) {
                            return Flow::Jump(4);
                        }
                    }
                }
                assert!(self.card_filter_effect(target, t(c::EFFECT_SPSUMMON_COST), false).is_empty(), "EFFECT_SPSUMMON_COST is not ported yet");
                Flow::Next
            }
            1 => {
                if targets.is_none() {
                    self.core.special_summoning.push(target);
                }
                self.card_enable_field_effect(target, false);
                if self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    let sp = self.cards[target.0 as usize].summon_player.expect("a summoned card has a summon player").id();
                    self.check_card_counter(target, 3, sp);
                }
                self.move_to_field(target, sumplayer, Player::from_id(playerid).expect("a summon target player is 0 or 1"), MZONE, positions, false, zone);
                Flow::Next
            }
            2 => {
                let k = &self.cards[target.0 as usize];
                let code = if u64::from(k.position) & c::POS_FACEDOWN == 0 { k.data.code } else { 0 };
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_SPSUMMONING as u8).u32(code);
                    k.write_info_location(w);
                });
                Flow::Next
            }
            3 => {
                self.set_returns_i32(1);
                self.cards[target.0 as usize].status |= c::STATUS_SPSUMMON_STEP as u32;
                Flow::Done
            }
            5 => {
                self.set_returns_i32(0);
                let k = &mut self.cards[target.0 as usize];
                (k.reason, k.reason_effect, k.reason_player) = k.temp_reason;
                if let Some(g) = targets {
                    self.groups[g.0 as usize].container.retain(|&x| x != target);
                }
                Flow::Done
            }
            _ => Flow::Done,
        }
    }

    /// Upstream: `field::process(Processors::SpSummon&)`.
    pub(super) fn sp_summon(&mut self, reason_effect: Option<EffectId>, reason_player: u8, targets: GroupId, zone: u32, step: u16) -> Flow {
        let tp = self.infos.turn_player;
        match step {
            0 => {
                let cards = self.groups[targets.0 as usize].container.clone();
                let (mut cvs, mut cvo): (Vec<CardId>, Vec<CardId>) = cards.into_iter().partition(|&x| self.cards[x.0 as usize].summon_player == Some(tp));
                if !cvs.is_empty() {
                    cvs.sort_by(|&a, &b| self.card_operation_less(a, b));
                    self.core.hint_timing[usize::from(tp.id())] |= timing::SPSUMMON;
                    for pcard in cvs {
                        self.proc.emplace(Unit::SpSummonStep { targets: Some(targets), target: pcard, zone });
                    }
                }
                if !cvo.is_empty() {
                    cvo.sort_by(|&a, &b| self.card_operation_less(a, b));
                    self.core.hint_timing[usize::from(tp.opponent().id())] |= timing::SPSUMMON;
                    for pcard in cvo {
                        self.proc.emplace(Unit::SpSummonStep { targets: Some(targets), target: pcard, zone });
                    }
                }
                Flow::Next
            }
            1 => {
                if !self.core.ss_tograve_set.is_empty() {
                    let set = self.core.ss_tograve_set.clone();
                    self.send_to_grave(set, c::REASON_RULE as u32, None, None);
                }
                Flow::Next
            }
            2 => {
                self.core.ss_tograve_set.clear();
                let cards = self.groups[targets.0 as usize].container.clone();
                if cards.is_empty() {
                    self.set_returns_i32(0);
                    self.core.operated_set.clear();
                    return Flow::Done;
                }
                let (mut tp_seen, mut ntp_seen) = (false, false);
                for &x in &cards {
                    if self.cards[x.0 as usize].summon_player == Some(tp) {
                        tp_seen = true;
                    } else {
                        ntp_seen = true;
                    }
                }
                // `set_spsummon_counter` (without the count-limit effects, which are not ported)
                if tp_seen {
                    self.core.activity[usize::from(tp.id())][super::ACT_SPSUMMON] += 1;
                }
                if ntp_seen {
                    self.core.activity[usize::from(tp.opponent().id())][super::ACT_SPSUMMON] += 1;
                }
                if self.field.is_flag(c::DUEL_SPSUMMON_ONCE_OLD_NEGATE) {
                    self.count_spsummon_once(&cards);
                }
                for &x in &cards {
                    let k = &mut self.cards[x.0 as usize];
                    k.status &= !(c::STATUS_SPSUMMON_STEP as u32);
                    k.status |= c::STATUS_SPSUMMON_TURN as u32;
                    if u64::from(k.position) & c::POS_FACEUP != 0 {
                        self.card_enable_field_effect(x, true);
                    }
                }
                self.adjust_instant();
                Flow::Next
            }
            3 => {
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_SPSUMMONED as u8);
                });
                let cards = self.groups[targets.0 as usize].container.clone();
                if !self.field.is_flag(c::DUEL_SPSUMMON_ONCE_OLD_NEGATE) {
                    self.count_spsummon_once(&cards);
                }
                for &x in &cards {
                    if !self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                        let sp = self.cards[x.0 as usize].summon_player.expect("a summoned card has a summon player").id();
                        self.check_card_counter(x, 3, sp);
                    }
                    let k = &self.cards[x.0 as usize];
                    let (facedown, rp, re, sp) = (u64::from(k.position) & c::POS_FACEDOWN != 0, k.reason_player, k.reason_effect, k.summon_player);
                    if !facedown {
                        self.raise_single_event(x, None, c::EVENT_SPSUMMON_SUCCESS as u32, re, 0, rp.map_or(PLAYER_NONE, Player::id), sp.map_or(PLAYER_NONE, Player::id), 0);
                    }
                    // no summon materials are tracked: nothing to raise `EVENT_BE_MATERIAL` for
                    self.cards[x.0 as usize].status &= !(c::STATUS_FUTURE_FUSION as u32);
                }
                self.process_single_event();
                self.process_instant_event();
                Flow::Next
            }
            4 => {
                let cards = self.groups[targets.0 as usize].container.clone();
                self.raise_event_cards(Some(cards), c::EVENT_SPSUMMON_SUCCESS as u32, reason_effect, 0, reason_player, PLAYER_NONE, 0);
                self.process_instant_event();
                Flow::Next
            }
            _ => {
                let cards = self.groups[targets.0 as usize].container.clone();
                self.set_returns_i32(i32::try_from(cards.len()).unwrap_or(i32::MAX));
                self.core.operated_set = cards;
                Flow::Done
            }
        }
    }
}
