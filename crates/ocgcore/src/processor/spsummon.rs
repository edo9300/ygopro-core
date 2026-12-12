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
    pub(crate) fn is_player_can_spsummon(&mut self, reason_effect: Option<EffectId>, sumtype: u32, sumpos: u32, playerid: u8, toplayer: u8, card: CardId) -> bool {
        self.is_player_can_spsummon_proc(reason_effect, sumtype, sumpos, playerid, toplayer, card, None)
    }

    /// Upstream: `field::is_player_can_spsummon` with the summon procedure's effect (`proc_effect`).
    pub(crate) fn is_player_can_spsummon_proc(&mut self, reason_effect: Option<EffectId>, sumtype: u32, mut sumpos: u32, playerid: u8, toplayer: u8, card: CardId, proc_effect: Option<EffectId>) -> bool {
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
            let args = [CArg::Effect(Some(eff)), CArg::Card(card), CArg::Int(i64::from(playerid)), CArg::Int(i64::from(sumtype)), CArg::Int(i64::from(sumpos)), CArg::Int(i64::from(toplayer)), CArg::Effect(reason_effect), CArg::Effect(proc_effect)];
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

const SUMMON_TYPE_SYNCHRO: i32 = 0x4600_0000;
const SUMMON_TYPE_XYZ: i32 = 0x4900_0000;
const SUMMON_TYPE_LINK: i32 = 0x4c00_0000;

impl<H: Host> Duel<H> {
    /// Upstream: `effect::is_spsummonable` (`card::is_spsummonable`): the procedure's condition.
    pub(crate) fn card_is_spsummonable(&mut self, card: CardId, proc_effect: EffectId) -> bool {
        let (oreason, op) = (self.core.reason_effect, self.core.reason_player);
        self.core.reason_effect = Some(proc_effect);
        self.core.reason_player = self.cards[card.0 as usize].controller.map_or(PLAYER_NONE, Player::id);
        let condition = self.effects[proc_effect.0 as usize].condition;
        let mut args = vec![CArg::Effect(Some(proc_effect)), CArg::Card(card), CArg::Group(self.core.must_use_mats), CArg::Group(self.core.only_use_mats)];
        if self.core.forced_summon_minc != 0 {
            args.push(CArg::Int(i64::from(self.core.forced_summon_minc)));
            args.push(CArg::Int(i64::from(self.core.forced_summon_maxc)));
        }
        let result = self.check_condition_args(condition, &args);
        self.core.reason_effect = oreason;
        self.core.reason_player = op;
        result
    }

    /// Upstream: `card::filter_spsummon_procedure` (the `EFFECT_SPSUMMON_PROC_G` form is refused by the support gate).
    pub(crate) fn card_filter_spsummon_procedure(&mut self, card: CardId, player: u8, summon_type: u32) -> Vec<EffectId> {
        let mut out = Vec::new();
        for e in self.cards[card.0 as usize].effects.field.range(t(c::EFFECT_SPSUMMON_PROC)) {
            let d = &self.effects[e.0 as usize];
            let (topos, toplayer) = if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 {
                (u32::from(d.s_range), if d.o_range == 0 { player } else { 1 - player })
            } else {
                (c::POS_FACEUP as u32, player)
            };
            if !self.effect_is_available(e) || !self.effect_check_count_limit(e, player) {
                continue;
            }
            let unique_ok = topos & c::POS_FACEDOWN as u32 != 0 || !crate::script::lua::DuelAccess::check_unique_onfield(self, card, toplayer, c::LOCATION_MZONE as u32, None);
            if !(self.card_is_spsummonable(card, e) && unique_ok) {
                continue;
            }
            let sumeffect = self.core.reason_effect.unwrap_or(e);
            let retval = self.effect_get_values(e, Some(card), &[]);
            let sumtype = retval.first().map_or(0, |&v| v as u32);
            let zone = retval.get(1).map_or(0xff, |&v| v as u32);
            let ignore_zone = retval.get(2).is_some_and(|&v| v != 0);
            if zone != 0xff && !ignore_zone && self.useable_count_other(Some(card), toplayer, MZONE, player, crate::zones::LOCATION_REASON_TOFIELD, zone).0 <= 0 {
                continue;
            }
            if summon_type != 0 && summon_type != sumtype {
                continue;
            }
            if !self.is_player_can_spsummon_proc(Some(sumeffect), sumtype, topos, player, toplayer, card, Some(e)) {
                continue;
            }
            out.push(e);
        }
        out
    }

    /// Upstream: `card::is_special_summonable`.
    pub(crate) fn card_is_special_summonable(&mut self, card: CardId, player: u8, summon_type: u32) -> bool {
        if u64::from(self.cards[card.0 as usize].data.card_type) & c::TYPE_MONSTER == 0 {
            return false;
        }
        if self.card_is_affected_by_effect(card, t(c::EFFECT_CANNOT_SPECIAL_SUMMON)).is_some() || self.cards[card.0 as usize].status & c::STATUS_FORBIDDEN as u32 != 0 {
            return false;
        }
        if !self.check_cost_condition(card, t(c::EFFECT_SPSUMMON_COST), player) {
            return false;
        }
        !self.card_filter_spsummon_procedure(card, player, summon_type).is_empty()
    }

    /// The cards of the turn player the idle command lists as special summonable by procedure.
    pub(crate) fn spsummonable_cards_for_idle(&mut self, tp: u8) -> Vec<CardId> {
        let mut out = Vec::new();
        let mut procs = Vec::new();
        for e in self.field.effects.aura.range(t(c::EFFECT_SPSUMMON_PROC)) {
            if self.effect_is_available(e) {
                procs.push(e);
            }
        }
        for peff in procs {
            let Some(card) = self.effects[peff.0 as usize].handler else { continue };
            let controller = self.cards[card.0 as usize].controller.map_or(PLAYER_NONE, Player::id);
            if !self.effect_check_count_limit(peff, controller) {
                continue;
            }
            if controller == tp && self.card_is_special_summonable(card, tp, 0) {
                out.push(card);
            }
        }
        out
    }

    /// Upstream: `field::process(Processors::SpSummonRule&)`, without the `EFFECT_SPSUMMON_PROC_G` steps.
    pub(super) fn sp_summon_rule(&mut self, sumplayer: u8, target: CardId, summon_type: u32, proc_effect: &mut Option<EffectId>, step: u16) -> Flow {
        let sp = Player::from_id(sumplayer).expect("a summoning player is 0 or 1");
        match step {
            0 => {
                let saved = (self.core.must_use_mats, self.core.only_use_mats, self.core.forced_summon_minc, self.core.forced_summon_maxc);
                let eset = self.card_filter_spsummon_procedure(target, sumplayer, summon_type);
                (self.core.must_use_mats, self.core.only_use_mats, self.core.forced_summon_minc, self.core.forced_summon_maxc) = saved;
                if eset.is_empty() {
                    return Flow::Done;
                }
                self.core.select_options = eset.iter().map(|&e| self.effects[e.0 as usize].description).collect();
                self.core.select_effects = eset;
                if self.core.select_options.len() == 1 {
                    self.set_returns_i32(0);
                } else {
                    self.proc.emplace(Unit::SelectOption { player: sp });
                }
                Flow::Next
            }
            1 => {
                let choice = usize::try_from(self.returns_i32()).unwrap_or(usize::MAX);
                let peffect = *self.core.select_effects.get(choice).expect("the selected option names a procedure");
                *proc_effect = Some(peffect);
                self.set_returns_i32(1);
                if self.effects[peffect.0 as usize].target != 0 {
                    self.core.proc_params = self.forced_material_params(target);
                    self.events.sub_solving_event.push(crate::chain::TEvent::default());
                    self.proc.emplace(Unit::ExecuteTarget { effect: peffect, player: sumplayer });
                }
                Flow::Next
            }
            2 => {
                if self.returns_i32() == 0 {
                    return Flow::Done;
                }
                assert!(self.card_filter_effect(target, t(c::EFFECT_SPSUMMON_COST), false).is_empty(), "EFFECT_SPSUMMON_COST is not ported yet");
                Flow::Next
            }
            3 => {
                let proc = proc_effect.expect("a procedure was chosen");
                self.cards[target.0 as usize].material_cards.clear();
                if self.effects[proc.0 as usize].operation != 0 {
                    self.core.proc_params = self.forced_material_params(target);
                    self.core.forced_summon_minc = 0;
                    self.core.forced_summon_maxc = 0;
                    self.events.sub_solving_event.push(crate::chain::TEvent::default());
                    self.proc.emplace(Unit::ExecuteOperation { effect: proc, player: sumplayer });
                }
                self.effect_dec_count(proc, sumplayer);
                Flow::Next
            }
            4 => {
                self.core.must_use_mats = None;
                self.core.only_use_mats = None;
                let proc = proc_effect.expect("a procedure was chosen");
                let d = &self.effects[proc.0 as usize];
                let (mut targetplayer, mut positions) = (sumplayer, c::POS_FACEUP as u32);
                if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 {
                    positions = u32::from(d.s_range);
                    targetplayer = if d.o_range == 0 { sumplayer } else { 1 - sumplayer };
                }
                if positions == 0 {
                    positions = c::POS_FACEUP_ATTACK as u32;
                }
                let retval = self.effect_get_values(proc, Some(target), &[]);
                let sumtype = (retval.first().map_or(0, |&v| v as u32) & 0x0f00_ffff) | SUMMON_TYPE_SPECIAL;
                let zone = retval.get(1).map_or(0xff, |&v| v as u32);
                {
                    let k = &mut self.cards[target.0 as usize];
                    k.summon_type = sumtype;
                    k.summon_location = k.location;
                    k.summon_sequence = k.sequence;
                }
                self.card_enable_field_effect(target, false);
                for eff in self.filter_player_effect(sumplayer, c::EFFECT_FORCE_SPSUMMON_POSITION) {
                    let ftarget = self.effects[eff.0 as usize].target;
                    if ftarget != 0 {
                        let args = [CArg::Effect(Some(eff)), CArg::Card(target), CArg::Int(i64::from(sumplayer)), CArg::Int(i64::from(sumtype)), CArg::Int(i64::from(positions)), CArg::Int(i64::from(targetplayer)), CArg::Effect(Some(proc))];
                        if !self.check_condition_args(ftarget, &args) {
                            continue;
                        }
                    }
                    positions &= self.effect_get_value(eff, None, &[]) as u32;
                }
                self.move_to_field(target, sp, Player::from_id(targetplayer).expect("a target player is 0 or 1"), MZONE, positions, false, zone);
                {
                    let k = &mut self.cards[target.0 as usize];
                    k.reason = c::REASON_SPSUMMON as u32;
                    k.reason_effect = Some(proc);
                    k.reason_player = Some(sp);
                    k.summon_player = Some(sp);
                }
                if self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    self.core.activity[usize::from(sumplayer)][super::ACT_SPSUMMON] += 1;
                    self.check_card_counter(target, 3, sumplayer);
                }
                if self.field.is_flag(c::DUEL_SPSUMMON_ONCE_OLD_NEGATE) && self.cards[target.0 as usize].spsummon_code != 0 {
                    self.count_spsummon_once(&[target]);
                }
                self.break_effect(true);
                Flow::Next
            }
            5 => {
                let proc = proc_effect.expect("a procedure was chosen");
                for p in [Player::One, Player::Two] {
                    if self.core.shuffle_hand_check[usize::from(p.id())] {
                        self.shuffle_hand(p);
                    }
                }
                for p in [Player::One, Player::Two] {
                    if self.core.shuffle_deck_check[usize::from(p.id())] {
                        self.shuffle_deck(p);
                    }
                }
                let controller = self.cards[target.0 as usize].controller.map_or(sumplayer, Player::id);
                self.set_control(target, controller, 0, 0);
                self.core.phase_action = true;
                self.cards[target.0 as usize].reason_effect = Some(proc);
                let k = &self.cards[target.0 as usize];
                let code = if u64::from(k.position) & c::POS_FACEDOWN == 0 { k.data.code } else { 0 };
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_SPSUMMONING as u8).u32(code);
                    k.write_info_location(w);
                });
                Flow::Next
            }
            6 => {
                let proc = proc_effect.expect("a procedure was chosen");
                let matreason = self.procedure_material_reason(proc);
                let mats = self.cards[target.0 as usize].material_cards.clone();
                for &m in &mats {
                    self.raise_single_event(m, None, c::EVENT_BE_PRE_MATERIAL as u32, Some(proc), matreason, sumplayer, sumplayer, 0);
                }
                self.raise_event_cards(Some(mats), c::EVENT_BE_PRE_MATERIAL as u32, Some(proc), matreason, sumplayer, sumplayer, 0);
                self.process_single_event();
                self.process_instant_event();
                Flow::Next
            }
            7 => {
                if self.core.current_chain.is_empty() && self.card_is_affected_by_effect(target, t(c::EFFECT_CANNOT_DISABLE_SPSUMMON)).is_none() {
                    Flow::Jump(9)
                } else {
                    Flow::Jump(14)
                }
            }
            10 => {
                let proc = proc_effect.expect("a procedure was chosen");
                let k = &mut self.cards[target.0 as usize];
                k.status |= c::STATUS_SUMMONING as u32;
                k.status &= !(c::STATUS_SUMMON_DISABLED as u32);
                self.raise_event(Some(target), c::EVENT_SPSUMMON as u32, Some(proc), 0, sumplayer, sumplayer, 0);
                self.process_instant_event();
                self.proc.emplace(Unit::PointEvent { skip_trigger: true, skip_freechain: true, skip_new: true });
                Flow::Next
            }
            11 => {
                let proc = proc_effect.expect("a procedure was chosen");
                if self.cards[target.0 as usize].status & c::STATUS_SUMMONING as u32 != 0 {
                    return Flow::Jump(14);
                }
                // negated (`Duel.NegateSummon`)
                if !self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    self.remove_oath_effect(proc);
                    let d = &self.effects[proc.0 as usize];
                    assert!(!(d.flag[0] & crate::chain::eflag::COUNT_LIMIT != 0 && u64::from(d.count_flag) & c::EFFECT_COUNT_CODE_OATH != 0), "oath count codes on a procedure are not ported yet");
                }
                if u64::from(self.cards[target.0 as usize].location) == c::LOCATION_MZONE {
                    self.send_to_grave(vec![target], c::REASON_RULE as u32, Some(sp), Some(sp));
                }
                self.adjust_instant();
                self.proc.emplace(Unit::PointEvent { skip_trigger: false, skip_freechain: false, skip_new: false });
                Flow::Done
            }
            15 => {
                let proc = proc_effect.expect("a procedure was chosen");
                self.release_oath_relation(proc);
                let k = &mut self.cards[target.0 as usize];
                k.status &= !(c::STATUS_SUMMONING as u32);
                k.status |= (c::STATUS_PROC_COMPLETE | c::STATUS_SPSUMMON_TURN) as u32;
                self.card_enable_field_effect(target, true);
                if self.cards[target.0 as usize].status & c::STATUS_DISABLED as u32 != 0 {
                    self.card_reset(target, c::RESET_DISABLE as u32, c::RESET_EVENT as u32);
                }
                Flow::Next
            }
            16 => {
                let proc = proc_effect.expect("a procedure was chosen");
                emit(&mut self.out, |w| {
                    w.u8(c::MSG_SPSUMMONED as u8);
                });
                self.adjust_instant();
                let matreason = self.procedure_material_reason(proc);
                let mats = self.cards[target.0 as usize].material_cards.clone();
                for &m in &mats {
                    self.raise_single_event(m, None, c::EVENT_BE_MATERIAL as u32, Some(proc), matreason, sumplayer, sumplayer, 0);
                }
                self.raise_event_cards(Some(mats), c::EVENT_BE_MATERIAL as u32, Some(proc), matreason, sumplayer, sumplayer, 0);
                self.process_single_event();
                self.process_instant_event();
                Flow::Next
            }
            17 => {
                let proc = proc_effect.expect("a procedure was chosen");
                if !self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    self.core.activity[usize::from(sumplayer)][super::ACT_SPSUMMON] += 1;
                    self.check_card_counter(target, 3, sumplayer);
                }
                if !self.field.is_flag(c::DUEL_SPSUMMON_ONCE_OLD_NEGATE) && self.cards[target.0 as usize].spsummon_code != 0 {
                    self.count_spsummon_once(&[target]);
                }
                self.raise_single_event(target, None, c::EVENT_SPSUMMON_SUCCESS as u32, Some(proc), 0, sumplayer, sumplayer, 0);
                self.process_single_event();
                self.raise_event(Some(target), c::EVENT_SPSUMMON_SUCCESS as u32, Some(proc), 0, sumplayer, sumplayer, 0);
                self.process_instant_event();
                if self.core.current_chain.is_empty() {
                    self.adjust_all();
                    self.core.hint_timing[usize::from(sumplayer)] |= timing::SPSUMMON;
                    self.proc.emplace(Unit::PointEvent { skip_trigger: false, skip_freechain: false, skip_new: false });
                }
                Flow::Done
            }
            _ => Flow::Next,
        }
    }

    /// The parameters after the event ones for a procedure's target/operation: `(card, must_use_mats, only_use_mats[, minc, maxc])`.
    fn forced_material_params(&self, target: CardId) -> Vec<super::ProcParam> {
        let mut v = vec![super::ProcParam::Card(target), super::ProcParam::Group(self.core.must_use_mats), super::ProcParam::Group(self.core.only_use_mats)];
        if self.core.forced_summon_minc != 0 {
            v.push(super::ProcParam::Int(i64::from(self.core.forced_summon_minc)));
            v.push(super::ProcParam::Int(i64::from(self.core.forced_summon_maxc)));
        }
        v
    }

    /// The material reason a procedure's `value` implies (`REASON_SPSUMMON` unless Synchro, Xyz or Link).
    fn procedure_material_reason(&self, proc: EffectId) -> u32 {
        match self.effects[proc.0 as usize].value {
            SUMMON_TYPE_SYNCHRO => c::REASON_SYNCHRO as u32,
            SUMMON_TYPE_XYZ => c::REASON_XYZ as u32,
            SUMMON_TYPE_LINK => c::REASON_LINK as u32,
            _ => c::REASON_SPSUMMON as u32,
        }
    }
}
