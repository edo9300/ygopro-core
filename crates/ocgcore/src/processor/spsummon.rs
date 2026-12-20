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

use super::{
    timing, Flow, SpSummonRuleGroupStep, SpSummonRuleStep, SpSummonSingleStep, SpSummonStep, Unit,
};
use crate::api::Duel;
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

impl Duel {
    /// A read-only group of `cards`.
    fn new_readonly_group(&mut self, cards: Vec<CardId>) -> GroupId {
        self.new_event_group(cards)
    }

    /// Upstream: `field::is_player_can_spsummon`.
    pub(crate) fn is_player_can_spsummon(
        &mut self,
        reason_effect: Option<EffectId>,
        sumtype: u32,
        sumpos: u32,
        playerid: u8,
        toplayer: u8,
        card: CardId,
    ) -> bool {
        self.is_player_can_spsummon_proc(
            reason_effect,
            sumtype,
            sumpos,
            playerid,
            toplayer,
            card,
            None,
        )
    }

    /// Upstream: `field::is_player_can_spsummon` with the summon procedure's effect (`proc_effect`).
    pub(crate) fn is_player_can_spsummon_proc(
        &mut self,
        reason_effect: Option<EffectId>,
        sumtype: u32,
        mut sumpos: u32,
        playerid: u8,
        toplayer: u8,
        card: CardId,
        proc_effect: Option<EffectId>,
    ) -> bool {
        if self
            .card_is_affected_by_effect(card, t(c::EFFECT_CANNOT_SPECIAL_SUMMON))
            .is_some()
        {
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
        if !self.check_spsummon_cost_condition(card, playerid, sumtype) {
            return false;
        }
        if sumpos & c::POS_FACEDOWN as u32 != 0
            && !self
                .filter_player_effect(playerid, c::EFFECT_DEVINE_LIGHT)
                .is_empty()
        {
            sumpos = (sumpos & c::POS_FACEUP as u32) | ((sumpos & c::POS_FACEDOWN as u32) >> 1);
        }
        for eff in self.filter_player_effect(playerid, c::EFFECT_CANNOT_SPECIAL_SUMMON) {
            let target = self.effects[eff.0 as usize].target;
            if target == 0 {
                return false;
            }
            let args = [
                CArg::Effect(Some(eff)),
                CArg::Card(card),
                CArg::Int(i64::from(playerid)),
                CArg::Int(i64::from(sumtype)),
                CArg::Int(i64::from(sumpos)),
                CArg::Int(i64::from(toplayer)),
                CArg::Effect(reason_effect),
                CArg::Effect(proc_effect),
            ];
            if self.check_condition_args(target, &args) {
                return false;
            }
        }
        for eff in self.filter_player_effect(playerid, c::EFFECT_FORCE_SPSUMMON_POSITION) {
            let target = self.effects[eff.0 as usize].target;
            if target != 0 {
                let args = [
                    CArg::Effect(Some(eff)),
                    CArg::Card(card),
                    CArg::Int(i64::from(playerid)),
                    CArg::Int(i64::from(sumtype)),
                    CArg::Int(i64::from(sumpos)),
                    CArg::Int(i64::from(toplayer)),
                    CArg::Effect(reason_effect),
                ];
                if !self.check_condition_args(target, &args) {
                    continue;
                }
            }
            sumpos &= self.effect_get_value(eff, None, &[]) as u32;
            if sumpos == 0 {
                return false;
            }
        }
        self.check_spsummon_once(card, playerid) && self.check_spsummon_counter(playerid, 1)
    }

    /// Upstream: `field::set_spsummon_counter`: counts a Special Summon of `playerid` in the activity counter and in the
    /// counters of the `EFFECT_SPSUMMON_COUNT_LIMIT` effects. `add` is false to take a count back (`DUEL_CANNOT_SUMMON_OATH_OLD`
    /// only), `chain` marks the count as belonging to the chain link being built.
    pub(crate) fn set_spsummon_counter(&mut self, playerid: u8, add: bool, chain: bool) {
        let p = usize::from(playerid);
        let oath_old = self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD);
        if oath_old {
            if add {
                self.core.counts.activity[p][super::ACT_SPSUMMON] += 1;
                if chain {
                    self.core.summoning.spsummon_state_count_rst[p] += 1;
                }
            } else if chain {
                self.core.counts.activity[p][super::ACT_SPSUMMON] -=
                    u32::from(self.core.summoning.spsummon_state_count_rst[p]);
                self.core.summoning.spsummon_state_count_rst[p] = 0;
            } else {
                self.core.counts.activity[p][super::ACT_SPSUMMON] -= 1;
            }
        } else {
            self.core.counts.activity[p][super::ACT_SPSUMMON] += 1;
        }
        for peffect in self.field.effects.spsummon_count_eff.clone() {
            let Some(pcard) = self.effect_get_handler(peffect) else {
                continue;
            };
            if oath_old && !add {
                let k = &mut self.cards[pcard.0 as usize];
                k.spsummon_counter[p] =
                    k.spsummon_counter[p].wrapping_sub(k.spsummon_counter_rst[p]);
                k.spsummon_counter_rst[p] = 0;
                continue;
            }
            if !self.effect_is_available(peffect) {
                continue;
            }
            let controller = self.cards[pcard.0 as usize]
                .controller
                .map_or(PLAYER_NONE, |pl| pl.id());
            let d = &self.effects[peffect.0 as usize];
            if (playerid == controller && d.s_range != 0)
                || (playerid != controller && d.o_range != 0)
            {
                let k = &mut self.cards[pcard.0 as usize];
                k.spsummon_counter[p] = k.spsummon_counter[p].wrapping_add(1);
                if oath_old && chain {
                    k.spsummon_counter_rst[p] = k.spsummon_counter_rst[p].wrapping_add(1);
                }
            }
        }
    }

    /// Upstream: `field::check_spsummon_counter`: no available `EFFECT_SPSUMMON_COUNT_LIMIT` effect would be exceeded by
    /// `ct` more Special Summons of `playerid`.
    pub(crate) fn check_spsummon_counter(&mut self, playerid: u8, ct: u8) -> bool {
        for peffect in self.field.effects.spsummon_count_eff.clone() {
            let Some(pcard) = self.effect_get_handler(peffect) else {
                continue;
            };
            let val = self.effects[peffect.0 as usize].value as u16;
            if self.effect_is_available(peffect)
                && u32::from(self.cards[pcard.0 as usize].spsummon_counter[usize::from(playerid)])
                    + u32::from(ct)
                    > u32::from(val)
            {
                return false;
            }
        }
        true
    }

    /// Upstream: `field::check_spsummon_once`.
    pub(crate) fn check_spsummon_once(&self, card: CardId, player: u8) -> bool {
        let code = self.cards[card.0 as usize].spsummon_code;
        code == 0
            || self.core.summoning.spsummon_once_map[usize::from(player)]
                .get(&code)
                .is_none_or(|&n| n == 0)
    }

    /// The `spsummon_once_map` increments shared by the old-negate and the normal count points of `SpSummon`.
    fn count_spsummon_once(&mut self, cards: &[CardId]) {
        let Some(sp) = cards
            .first()
            .and_then(|&x| self.cards[x.0 as usize].summon_player)
        else {
            return;
        };
        let codes: std::collections::BTreeSet<u32> = cards
            .iter()
            .map(|&x| self.cards[x.0 as usize].spsummon_code)
            .filter(|&n| n != 0)
            .collect();
        for code in codes {
            *self.core.summoning.spsummon_once_map[usize::from(sp.id())]
                .entry(code)
                .or_insert(0) += 1;
        }
    }

    /// Upstream: `card::is_can_be_special_summoned`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn card_can_be_special_summoned(
        &mut self,
        card: CardId,
        reason_effect: EffectId,
        sumtype: u32,
        mut sumpos: u32,
        sumplayer: u8,
        toplayer: u8,
        nocheck: bool,
        nolimit: bool,
        zone: u32,
    ) -> bool {
        if self.effect_get_handler(reason_effect) == Some(card) {
            self.effects[reason_effect.0 as usize].status |= c::EFFECT_STATUS_SUMMON_SELF as u16;
        }
        let k = &self.cards[card.0 as usize];
        if u64::from(k.location) == c::LOCATION_MZONE {
            return false;
        }
        if !nolimit
            && self
                .card_is_affected_by_effect(card, t(c::EFFECT_REVIVE_LIMIT))
                .is_some()
            && self.cards[card.0 as usize].status & c::STATUS_PROC_COMPLETE as u32 == 0
        {
            let k = &self.cards[card.0 as usize];
            let (loc, ty) = (u64::from(k.location), u64::from(k.data.card_type));
            if loc & (c::LOCATION_GRAVE | c::LOCATION_REMOVED | c::LOCATION_SZONE) != 0
                || (!nocheck && loc & (c::LOCATION_DECK | c::LOCATION_HAND) != 0)
            {
                return false;
            }
            if ty & c::TYPE_PENDULUM != 0
                && loc == c::LOCATION_EXTRA
                && u64::from(k.position) & c::POS_FACEUP != 0
            {
                return false;
            }
            if loc == c::LOCATION_OVERLAY {
                return false;
            }
        }
        let k = &self.cards[card.0 as usize];
        let ty = u64::from(k.data.card_type);
        let faceup_extra_pendulum = ty & c::TYPE_PENDULUM != 0
            && u64::from(k.location) == c::LOCATION_EXTRA
            && u64::from(k.position) & c::POS_FACEUP != 0;
        let st = u64::from(sumtype);
        if faceup_extra_pendulum && (st == 0x4300_0000 || st == 0x4600_0000 || st == 0x4900_0000) {
            return false;
        }
        if sumpos & c::POS_FACEDOWN as u32 != 0
            && !self
                .filter_player_effect(sumplayer.min(1), c::EFFECT_DEVINE_LIGHT)
                .is_empty()
        {
            sumpos = (sumpos & c::POS_FACEUP as u32) | ((sumpos & c::POS_FACEDOWN as u32) >> 1);
        }
        let sumtype = sumtype | SUMMON_TYPE_SPECIAL;
        if sumplayer <= 1
            && !self.is_player_can_spsummon(
                Some(reason_effect),
                sumtype,
                sumpos,
                sumplayer,
                toplayer,
                card,
            )
        {
            return false;
        }
        if self
            .card_is_affected_by_effect(card, t(c::EFFECT_CANNOT_SPECIAL_SUMMON))
            .is_some()
            || self.cards[card.0 as usize].status & c::STATUS_FORBIDDEN as u32 != 0
        {
            return false;
        }
        if zone != 0xff
            && self
                .useable_count_card(
                    Some(card),
                    toplayer,
                    MZONE,
                    sumplayer,
                    crate::zones::LOCATION_REASON_TOFIELD,
                    zone,
                )
                .0
                <= 0
        {
            return false;
        }
        if !self.check_spsummon_cost_condition(card, sumplayer, sumtype) {
            return false;
        }
        if !nocheck {
            if u64::from(self.cards[card.0 as usize].data.card_type) & c::TYPE_MONSTER == 0 {
                return false;
            }
            for e in self.card_filter_effect(card, t(c::EFFECT_SPSUMMON_CONDITION), false) {
                let args = [
                    CArg::Effect(Some(reason_effect)),
                    CArg::Int(i64::from(sumplayer)),
                    CArg::Int(i64::from(sumtype)),
                    CArg::Int(i64::from(sumpos)),
                    CArg::Int(i64::from(toplayer)),
                ];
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
    fn prepare_special_summon(
        &mut self,
        target: CardId,
        sumtype: u32,
        sumplayer: u8,
        playerid: u8,
        nocheck: bool,
        nolimit: bool,
        positions: u32,
        forced: &[EffectId],
    ) {
        let (reason_effect, reason_player) = (self.core.reason_effect, self.core.reason_player);
        let sumtype = (sumtype & 0x0f00_ffff) | SUMMON_TYPE_SPECIAL;
        let k = &mut self.cards[target.0 as usize];
        k.temp_reason = (k.reason, k.reason_effect, k.reason_player);
        k.summon_type = sumtype;
        k.summon_location = k.location;
        k.summon_pzone = k.pzone;
        k.summon_sequence = k.sequence;
        k.summon_player = Player::from_id(sumplayer);
        k.reason = c::REASON_SPSUMMON as u32;
        k.reason_effect = reason_effect;
        k.reason_player = reason_player;
        let mut pos = positions;
        for &eff in forced {
            let tgt = self.effects[eff.0 as usize].target;
            if tgt != 0 {
                let args = [
                    CArg::Effect(Some(eff)),
                    CArg::Card(target),
                    CArg::Int(i64::from(reason_player)),
                    CArg::Int(i64::from(sumtype)),
                    CArg::Int(i64::from(pos)),
                    CArg::Int(i64::from(playerid)),
                    CArg::Effect(reason_effect),
                ];
                if !self.check_condition_args(tgt, &args) {
                    continue;
                }
            }
            pos &= self.effect_get_value(eff, None, &[]) as u32;
        }
        self.cards[target.0 as usize].spsummon_param = (u32::from(playerid) << 24)
            | (u32::from(nocheck) << 16)
            | (u32::from(nolimit) << 8)
            | pos;
    }

    /// Upstream: `field::special_summon`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn special_summon(
        &mut self,
        targets: Vec<CardId>,
        sumtype: u32,
        sumplayer: u8,
        playerid: u8,
        nocheck: bool,
        nolimit: bool,
        positions: u32,
        zone: u32,
    ) {
        if self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
            self.unsupported("the old special summon counting is not ported yet");
            return;
        }
        let mut positions = positions;
        if positions & c::POS_FACEDOWN as u32 != 0
            && !self
                .filter_player_effect(sumplayer, c::EFFECT_DEVINE_LIGHT)
                .is_empty()
        {
            positions =
                (positions & c::POS_FACEUP as u32) | ((positions & c::POS_FACEDOWN as u32) >> 1);
        }
        let forced = self.filter_player_effect(sumplayer, c::EFFECT_FORCE_SPSUMMON_POSITION);
        let mut sorted = targets;
        sorted.sort_unstable();
        sorted.dedup();
        for &target in &sorted {
            self.prepare_special_summon(
                target, sumtype, sumplayer, playerid, nocheck, nolimit, positions, &forced,
            );
        }
        let group = self.new_readonly_group(sorted);
        let (reason_effect, reason_player) = (self.core.reason_effect, self.core.reason_player);
        self.proc.emplace(Unit::SpSummon {
            reason_effect,
            reason_player,
            targets: group,
            zone,
        });
    }

    /// Upstream: `field::special_summon_step`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn special_summon_step(
        &mut self,
        target: CardId,
        sumtype: u32,
        sumplayer: u8,
        playerid: u8,
        nocheck: bool,
        nolimit: bool,
        positions: u32,
        zone: u32,
    ) {
        if self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
            self.unsupported("the old special summon counting is not ported yet");
            return;
        }
        let mut positions = positions;
        if positions & c::POS_FACEDOWN as u32 != 0
            && !self
                .filter_player_effect(sumplayer, c::EFFECT_DEVINE_LIGHT)
                .is_empty()
        {
            positions =
                (positions & c::POS_FACEUP as u32) | ((positions & c::POS_FACEDOWN as u32) >> 1);
        }
        let forced = self.filter_player_effect(sumplayer, c::EFFECT_FORCE_SPSUMMON_POSITION);
        self.prepare_special_summon(
            target, sumtype, sumplayer, playerid, nocheck, nolimit, positions, &forced,
        );
        self.proc.emplace(Unit::SpSummonStep {
            targets: None,
            target,
            zone,
        });
    }

    /// Upstream: `field::special_summon_complete`.
    pub(crate) fn special_summon_complete(&mut self) {
        let cards = std::mem::take(&mut self.core.summoning.special_summoning);
        let group = self.new_readonly_group(cards);
        let (reason_effect, reason_player) = (self.core.reason_effect, self.core.reason_player);
        self.proc.emplace_at(
            Unit::SpSummon {
                reason_effect,
                reason_player,
                targets: group,
                zone: 0,
            },
            1,
        );
    }

    /// Upstream: `field::process(Processors::SpSummonStep&)`.
    pub(super) fn sp_summon_step(
        &mut self,
        targets: Option<GroupId>,
        target: CardId,
        zone: u32,
        state: SpSummonSingleStep,
    ) -> Flow {
        let param = self.cards[target.0 as usize].spsummon_param;
        let (playerid, nocheck, positions) = (
            ((param >> 24) & 0xf) as u8,
            (param >> 16) & 0xff != 0,
            param & 0xff,
        );
        let sumplayer = self.cards[target.0 as usize]
            .summon_player
            .expect("a summoned card has a summon player");
        match state {
            SpSummonSingleStep::Check => {
                let sumtype = self.cards[target.0 as usize].summon_type & 0xff00_ffff;
                let loc = u64::from(self.cards[target.0 as usize].location);
                if self
                    .card_is_affected_by_effect(target, t(c::EFFECT_REVIVE_LIMIT))
                    .is_some()
                    && self.cards[target.0 as usize].status & c::STATUS_PROC_COMPLETE as u32 == 0
                {
                    let nolimit = (param >> 8) & 0xff != 0;
                    if (!nolimit && loc & 0x38 != 0) || (!nocheck && !nolimit && loc & 0x3 != 0) {
                        return Flow::goto(SpSummonSingleStep::Fail);
                    }
                }
                let reason_effect = self.core.reason_effect;
                let k = &self.cards[target.0 as usize];
                let (on_field, not_monster) = (
                    u64::from(k.location) == c::LOCATION_MZONE,
                    u64::from(k.data.card_type) & c::TYPE_MONSTER == 0,
                );
                if on_field
                    || !self.is_player_can_spsummon(
                        reason_effect,
                        sumtype,
                        positions,
                        sumplayer.id(),
                        playerid,
                        target,
                    )
                    || (!nocheck && not_monster)
                {
                    return Flow::goto(SpSummonSingleStep::Fail);
                }
                if self
                    .useable_count_card(
                        Some(target),
                        playerid,
                        MZONE,
                        sumplayer.id(),
                        crate::zones::LOCATION_REASON_TOFIELD,
                        zone,
                    )
                    .0
                    <= 0
                {
                    if u64::from(self.cards[target.0 as usize].location) != c::LOCATION_GRAVE {
                        self.core.summoning.ss_tograve_set.push(target);
                    }
                    return Flow::goto(SpSummonSingleStep::Fail);
                }
                if !nocheck {
                    let (summon_type, reason) = (
                        self.cards[target.0 as usize].summon_type & 0xff00_ffff,
                        self.core.reason_effect,
                    );
                    for e in self.card_filter_effect(target, t(c::EFFECT_SPSUMMON_CONDITION), false)
                    {
                        let args = [
                            CArg::Effect(reason),
                            CArg::Int(i64::from(sumplayer.id())),
                            CArg::Int(i64::from(summon_type)),
                            CArg::Int(i64::from(positions)),
                            CArg::Int(i64::from(playerid)),
                        ];
                        if !self.effect_check_value_condition(e, &args) {
                            return Flow::goto(SpSummonSingleStep::Fail);
                        }
                    }
                }
                let sp = self.cards[target.0 as usize]
                    .summon_player
                    .expect("a summoned card has a summon player")
                    .id();
                self.run_spsummon_cost_operations(target, sp);
                Flow::Next
            }
            SpSummonSingleStep::Cost => {
                for e in std::mem::take(&mut self.core.summoning.spsummon_cost_effects) {
                    self.release_oath_relation(e);
                }
                if targets.is_none() {
                    self.core.summoning.special_summoning.push(target);
                }
                self.card_enable_field_effect(target, false);
                if self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    let sp = self.cards[target.0 as usize]
                        .summon_player
                        .expect("a summoned card has a summon player")
                        .id();
                    self.check_card_counter(target, 3, sp);
                }
                let mut zone = zone;
                let target_player =
                    Player::from_id(playerid).expect("a summon target player is 0 or 1");
                let extra = zone & 0xff == 0;
                if let Some(group) = targets.filter(|_| self.field.is_flag(c::DUEL_EMZONE)) {
                    let sp = sumplayer.id();
                    let (mut ct1, flag1) = self.tofield_count(
                        Some(target),
                        playerid,
                        MZONE,
                        sp,
                        crate::zones::LOCATION_REASON_TOFIELD,
                        zone,
                    );
                    let (mut ct2, flag2) =
                        self.spsummonable_count_fromex(target, playerid, sp, zone);
                    for pcard in self.groups[group.0 as usize].container.clone() {
                        if u64::from(self.cards[pcard.0 as usize].location) == c::LOCATION_MZONE {
                            continue;
                        }
                        if u64::from(self.cards[pcard.0 as usize].location) != c::LOCATION_EXTRA {
                            ct1 -= 1;
                        } else {
                            ct2 -= 1;
                        }
                    }
                    if u64::from(self.cards[target.0 as usize].location) != c::LOCATION_EXTRA {
                        if ct2 == 0 {
                            zone &= flag2;
                            if !extra {
                                zone &= !0x60;
                            }
                        }
                    } else if ct1 == 0 {
                        zone &= flag1;
                    }
                }
                self.move_to_field_spsummon(
                    target,
                    sumplayer,
                    target_player,
                    positions,
                    zone,
                    false,
                );
                Flow::Next
            }
            SpSummonSingleStep::Move => {
                let k = &self.cards[target.0 as usize];
                let code = if u64::from(k.position) & c::POS_FACEDOWN == 0 {
                    k.data.code
                } else {
                    0
                };
                emit!(self, |w| {
                    w.u8(c::MSG_SPSUMMONING as u8).u32(code);
                    k.write_info_location_summon(w);
                    w.u32(0);
                    k.write_summoner(w);
                });
                Flow::Next
            }
            SpSummonSingleStep::Succeed => {
                self.set_returns_i32(1);
                if let Some(controller) = self.cards[target.0 as usize].controller {
                    self.set_control(target, controller.id(), 0, 0);
                }
                self.cards[target.0 as usize].status |= c::STATUS_SPSUMMON_STEP as u32;
                Flow::Done
            }
            SpSummonSingleStep::Fail => {
                self.set_returns_i32(0);
                let k = &mut self.cards[target.0 as usize];
                (k.reason, k.reason_effect, k.reason_player) = k.temp_reason;
                if let Some(g) = targets {
                    self.groups[g.0 as usize].container.retain(|&x| x != target);
                }
                Flow::Done
            }
            SpSummonSingleStep::Finish => Flow::Done,
        }
    }

    /// `card::check_cost_condition(EFFECT_SPSUMMON_COST, player, sumtype)`: the effect's cost function is its condition.
    pub(crate) fn check_spsummon_cost_condition(
        &mut self,
        card: CardId,
        player: u8,
        sumtype: u32,
    ) -> bool {
        let code = t(c::EFFECT_SPSUMMON_COST);
        let mut eset = self.filter_player_effect(player, u64::from(code));
        eset.extend(self.card_filter_effect(card, code, false));
        for e in eset {
            let f = self.effects[e.0 as usize].cost;
            let args = [
                CArg::Effect(Some(e)),
                CArg::Card(card),
                CArg::Int(i64::from(player)),
                CArg::Int(i64::from(sumtype)),
            ];
            if !self.check_condition_args(f, &args) {
                return false;
            }
        }
        true
    }

    /// The `arg.spsummon_cost_effects` bookkeeping of the summon units: the card's `EFFECT_SPSUMMON_COST` effects are
    /// remembered (here on the core, overwritten per card as upstream's per-unit list is) and their operations run.
    fn run_spsummon_cost_operations(&mut self, card: CardId, player: u8) {
        self.core.summoning.spsummon_cost_effects =
            self.card_filter_effect(card, t(c::EFFECT_SPSUMMON_COST), false);
        for e in self.core.summoning.spsummon_cost_effects.clone() {
            if self.effects[e.0 as usize].operation != 0 {
                self.events
                    .sub_solving_event
                    .push(crate::chain::TEvent::default());
                self.proc
                    .emplace(Unit::ExecuteOperation { effect: e, player });
            }
        }
    }

    /// Upstream: `field::process(Processors::SpSummon&)`.
    pub(super) fn sp_summon(
        &mut self,
        reason_effect: Option<EffectId>,
        reason_player: u8,
        targets: GroupId,
        zone: u32,
        state: SpSummonStep,
    ) -> Flow {
        let tp = self.infos.turn_player;
        match state {
            SpSummonStep::Plan => {
                let cards = self.groups[targets.0 as usize].container.clone();
                let (mut cvs, mut cvo): (Vec<CardId>, Vec<CardId>) = cards
                    .into_iter()
                    .partition(|&x| self.cards[x.0 as usize].summon_player == Some(tp));
                if !cvs.is_empty() {
                    cvs.sort_by(|&a, &b| self.card_operation_less(a, b));
                    self.core.hint_timing[usize::from(tp.id())] |= timing::SPSUMMON;
                    for pcard in cvs {
                        self.proc.emplace(Unit::SpSummonStep {
                            targets: Some(targets),
                            target: pcard,
                            zone,
                        });
                    }
                }
                if !cvo.is_empty() {
                    cvo.sort_by(|&a, &b| self.card_operation_less(a, b));
                    self.core.hint_timing[usize::from(tp.opponent().id())] |= timing::SPSUMMON;
                    for pcard in cvo {
                        self.proc.emplace(Unit::SpSummonStep {
                            targets: Some(targets),
                            target: pcard,
                            zone,
                        });
                    }
                }
                Flow::Next
            }
            SpSummonStep::Prune => {
                if !self.core.summoning.ss_tograve_set.is_empty() {
                    let set = self.core.summoning.ss_tograve_set.clone();
                    self.send_to_grave(set, c::REASON_RULE as u32, None, None);
                }
                Flow::Next
            }
            SpSummonStep::Announce => {
                self.core.summoning.ss_tograve_set.clear();
                let cards = self.groups[targets.0 as usize].container.clone();
                if cards.is_empty() {
                    self.set_returns_i32(0);
                    self.core.selection.operated_set.clear();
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
                if tp_seen {
                    self.set_spsummon_counter(tp.id(), true, false);
                }
                if ntp_seen {
                    self.set_spsummon_counter(tp.opponent().id(), true, false);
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
            SpSummonStep::Events => {
                emit!(self, |w| {
                    w.u8(c::MSG_SPSUMMONED as u8);
                });
                let cards = self.groups[targets.0 as usize].container.clone();
                if !self.field.is_flag(c::DUEL_SPSUMMON_ONCE_OLD_NEGATE) {
                    self.count_spsummon_once(&cards);
                }
                for &x in &cards {
                    if !self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                        let sp = self.cards[x.0 as usize]
                            .summon_player
                            .expect("a summoned card has a summon player")
                            .id();
                        self.check_card_counter(x, 3, sp);
                    }
                    let k = &self.cards[x.0 as usize];
                    let (facedown, rp, re, sp) = (
                        u64::from(k.position) & c::POS_FACEDOWN != 0,
                        k.reason_player,
                        k.reason_effect,
                        k.summon_player,
                    );
                    if !facedown {
                        self.raise_single_event(
                            x,
                            None,
                            c::EVENT_SPSUMMON_SUCCESS as u32,
                            re,
                            0,
                            rp,
                            sp.map_or(PLAYER_NONE, Player::id),
                            0,
                        );
                    }
                    let summontype = self.cards[x.0 as usize].summon_type & 0xff00_0000;
                    let mats = self.cards[x.0 as usize].material_cards.clone();
                    if summontype != 0
                        && !mats.is_empty()
                        && self.cards[x.0 as usize].status & c::STATUS_FUTURE_FUSION as u32 == 0
                    {
                        let matreason = match u64::from(summontype) {
                            0x4300_0000 => c::REASON_FUSION as u32,
                            0x4500_0000 => c::REASON_RITUAL as u32,
                            0x4900_0000 => c::REASON_XYZ as u32,
                            0x4c00_0000 => c::REASON_LINK as u32,
                            _ => 0,
                        };
                        let (re, rp, sp) = (
                            self.cards[x.0 as usize].reason_effect,
                            self.cards[x.0 as usize].reason_player,
                            self.cards[x.0 as usize].summon_player,
                        );
                        let sp = sp.map_or(PLAYER_NONE, Player::id);
                        for &m in &mats {
                            self.raise_single_event(
                                m,
                                Some(cards.clone()),
                                c::EVENT_BE_MATERIAL as u32,
                                re,
                                matreason,
                                rp,
                                sp,
                                0,
                            );
                        }
                        self.raise_event_cards(
                            Some(mats),
                            c::EVENT_BE_MATERIAL as u32,
                            reason_effect,
                            matreason,
                            reason_player,
                            sp,
                            0,
                        );
                    }
                    self.cards[x.0 as usize].status &= !(c::STATUS_FUTURE_FUSION as u32);
                }
                self.process_single_event();
                self.process_instant_event();
                Flow::Next
            }
            SpSummonStep::Raise => {
                let cards = self.groups[targets.0 as usize].container.clone();
                self.raise_event_cards(
                    Some(cards),
                    c::EVENT_SPSUMMON_SUCCESS as u32,
                    reason_effect,
                    0,
                    reason_player,
                    PLAYER_NONE,
                    0,
                );
                self.process_instant_event();
                Flow::Next
            }
            SpSummonStep::Report => {
                let cards = self.groups[targets.0 as usize].container.clone();
                self.set_returns_i32(i32::try_from(cards.len()).unwrap_or(i32::MAX));
                self.core.selection.operated_set = cards;
                Flow::Done
            }
        }
    }
}

const SUMMON_TYPE_SYNCHRO: i32 = 0x4600_0000;
const SUMMON_TYPE_XYZ: i32 = 0x4900_0000;
const SUMMON_TYPE_LINK: i32 = 0x4c00_0000;

impl Duel {
    /// Upstream: `effect::is_spsummonable` (`card::is_spsummonable`): the procedure's condition.
    pub(crate) fn card_is_spsummonable(&mut self, card: CardId, proc_effect: EffectId) -> bool {
        let (oreason, op) = (self.core.reason_effect, self.core.reason_player);
        self.core.reason_effect = Some(proc_effect);
        self.core.reason_player = self.cards[card.0 as usize]
            .controller
            .map_or(PLAYER_NONE, Player::id);
        let condition = self.effects[proc_effect.0 as usize].condition;
        let mut args = vec![
            CArg::Effect(Some(proc_effect)),
            CArg::Card(card),
            CArg::Group(self.core.selection.must_use_mats),
            CArg::Group(self.core.selection.only_use_mats),
        ];
        if self.core.selection.forced_summon_minc != 0 {
            args.push(CArg::Int(i64::from(self.core.selection.forced_summon_minc)));
            args.push(CArg::Int(i64::from(self.core.selection.forced_summon_maxc)));
        }
        let result = self.check_condition_args(condition, &args);
        self.core.reason_effect = oreason;
        self.core.reason_player = op;
        result
    }

    /// Fork extension (md A1): which of `card`'s own Special Summon procedures `proc` is, counted from 1 in the
    /// order the card registered them (`EFFECT_SPSUMMON_PROC` effects whose owner is the card); 0 when `proc` is
    /// not one of them (a procedure another card granted). The tail of `MSG_SPSUMMONING`, so the host can name
    /// the card-text effect the summon used.
    pub(crate) fn own_procedure_ordinal(&self, card: CardId, proc: EffectId) -> u32 {
        let mut n = 0;
        for e in self.cards[card.0 as usize]
            .effects
            .field
            .range(t(c::EFFECT_SPSUMMON_PROC))
        {
            if self.effects[e.0 as usize].owner != Some(card) {
                continue;
            }
            n += 1;
            if e == proc {
                return n;
            }
        }
        0
    }

    /// Upstream: `card::filter_spsummon_procedure` (the `EFFECT_SPSUMMON_PROC_G` form is refused by the support gate).
    pub(crate) fn card_filter_spsummon_procedure(
        &mut self,
        card: CardId,
        player: u8,
        summon_type: u32,
    ) -> Vec<EffectId> {
        let mut out = Vec::new();
        for e in self.cards[card.0 as usize]
            .effects
            .field
            .range(t(c::EFFECT_SPSUMMON_PROC))
        {
            let d = &self.effects[e.0 as usize];
            let (topos, toplayer) = if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 {
                (
                    u32::from(d.s_range),
                    if d.o_range == 0 { player } else { 1 - player },
                )
            } else {
                (c::POS_FACEUP as u32, player)
            };
            if !self.effect_is_available(e) || !self.effect_check_count_limit(e, player) {
                continue;
            }
            let unique_ok = topos & c::POS_FACEDOWN as u32 != 0
                || !self.check_unique_onfield(card, toplayer, c::LOCATION_MZONE as u32, None);
            if !(self.card_is_spsummonable(card, e) && unique_ok) {
                continue;
            }
            let sumeffect = self.core.reason_effect.unwrap_or(e);
            let retval = self.effect_get_values(e, Some(card), &[]);
            let sumtype = retval.first().map_or(0, |&v| v as u32);
            let zone = retval.get(1).map_or(0xff, |&v| v as u32);
            let ignore_zone = retval.get(2).is_some_and(|&v| v != 0);
            if zone != 0xff
                && !ignore_zone
                && self
                    .useable_count_card(
                        Some(card),
                        toplayer,
                        MZONE,
                        player,
                        crate::zones::LOCATION_REASON_TOFIELD,
                        zone,
                    )
                    .0
                    <= 0
            {
                continue;
            }
            if summon_type != 0 && summon_type != sumtype {
                continue;
            }
            if !self.is_player_can_spsummon_proc(
                Some(sumeffect),
                sumtype,
                topos,
                player,
                toplayer,
                card,
                Some(e),
            ) {
                continue;
            }
            out.push(e);
        }
        out
    }

    /// Upstream: `card::is_special_summonable`.
    pub(crate) fn card_is_special_summonable(
        &mut self,
        card: CardId,
        player: u8,
        summon_type: u32,
    ) -> bool {
        if u64::from(self.cards[card.0 as usize].data.card_type) & c::TYPE_MONSTER == 0 {
            return false;
        }
        if self
            .card_is_affected_by_effect(card, t(c::EFFECT_CANNOT_SPECIAL_SUMMON))
            .is_some()
            || self.cards[card.0 as usize].status & c::STATUS_FORBIDDEN as u32 != 0
        {
            return false;
        }
        if !self.check_spsummon_cost_condition(card, player, summon_type) {
            return false;
        }
        !self
            .card_filter_spsummon_procedure(card, player, summon_type)
            .is_empty()
    }

    /// The cards of the turn player the idle command lists as special summonable by procedure.
    pub(crate) fn spsummonable_cards_for_idle(&mut self, tp: u8) -> Vec<CardId> {
        let mut out = Vec::new();
        // `filter_field_effect` sorts the set by effect id (the order the effects were registered), not by the order they entered the field
        let procs = self.filter_field_effect(c::EFFECT_SPSUMMON_PROC);
        for peff in procs {
            let Some(card) = self.effect_get_handler(peff) else {
                continue;
            };
            let controller = self.cards[card.0 as usize]
                .controller
                .map_or(PLAYER_NONE, Player::id);
            if !self.effect_check_count_limit(peff, controller) {
                continue;
            }
            if controller == tp && self.card_is_special_summonable(card, tp, 0) {
                out.push(card);
            }
        }
        let group_procs: Vec<EffectId> = self.filter_field_effect(c::EFFECT_SPSUMMON_PROC_G);
        for peff in group_procs {
            let Some(card) = self.effect_get_handler(peff) else {
                continue;
            };
            if !self.effect_check_count_limit(peff, tp) {
                continue;
            }
            let controller = self.cards[card.0 as usize]
                .controller
                .map_or(PLAYER_NONE, Player::id);
            if controller != tp
                && self.effects[peff.0 as usize].flag[0] & crate::chain::eflag::BOTH_SIDE == 0
            {
                continue;
            }
            let (oreason, op) = (self.core.reason_effect, self.core.reason_player);
            self.core.reason_effect = Some(peff);
            self.core.reason_player = controller;
            let condition = self.effects[peff.0 as usize].condition;
            if self.check_condition_args(condition, &[CArg::Effect(Some(peff)), CArg::Card(card)]) {
                out.push(card);
            }
            self.core.reason_effect = oreason;
            self.core.reason_player = op;
        }
        out
    }

    /// Upstream: `field::process(Processors::SpSummonRule&)`, without the `EFFECT_SPSUMMON_PROC_G` steps.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn sp_summon_rule(
        &mut self,
        sumplayer: u8,
        target: CardId,
        summon_type: u32,
        proc_effect: &mut Option<EffectId>,
        is_mid_chain: bool,
        group: &mut Option<GroupId>,
        it: &mut usize,
        state: SpSummonRuleStep,
    ) -> Flow {
        let sp = Player::from_id(sumplayer).expect("a summoning player is 0 or 1");
        match state {
            SpSummonRuleStep::Begin => {
                let saved = (
                    self.core.selection.must_use_mats,
                    self.core.selection.only_use_mats,
                    self.core.selection.forced_summon_minc,
                    self.core.selection.forced_summon_maxc,
                );
                let eset = self.card_filter_spsummon_procedure(target, sumplayer, summon_type);
                let mut eset = eset;
                eset.extend(self.card_filter_spsummon_procedure_g(target, sumplayer));
                (
                    self.core.selection.must_use_mats,
                    self.core.selection.only_use_mats,
                    self.core.selection.forced_summon_minc,
                    self.core.selection.forced_summon_maxc,
                ) = saved;
                if eset.is_empty() {
                    return Flow::Done;
                }
                self.core.selection.select_options = eset
                    .iter()
                    .map(|&e| self.effects[e.0 as usize].description)
                    .collect();
                self.core.selection.select_effects = eset;
                if self.core.selection.select_options.len() == 1 {
                    self.set_returns_i32(0);
                } else {
                    self.proc.emplace(Unit::SelectOption { player: sp });
                }
                Flow::Next
            }
            SpSummonRuleStep::Choice => {
                let choice = usize::try_from(self.returns_i32()).unwrap_or(usize::MAX);
                let peffect = *self
                    .core
                    .selection
                    .select_effects
                    .get(choice)
                    .expect("the selected option names a procedure");
                *proc_effect = Some(peffect);
                if u64::from(self.effects[peffect.0 as usize].code) == c::EFFECT_SPSUMMON_PROC_G {
                    return Flow::goto(SpSummonRuleStep::GroupBegin);
                }
                self.set_returns_i32(1);
                if self.effects[peffect.0 as usize].target != 0 {
                    self.core.proc_params = self.forced_material_params(target);
                    self.events
                        .sub_solving_event
                        .push(crate::chain::TEvent::default());
                    self.proc.emplace(Unit::ExecuteTarget {
                        effect: peffect,
                        player: sumplayer,
                    });
                }
                Flow::Next
            }
            SpSummonRuleStep::Check => {
                if self.returns_i32() == 0 {
                    return Flow::Done;
                }
                self.run_spsummon_cost_operations(target, sumplayer);
                Flow::Next
            }
            SpSummonRuleStep::Prepare => {
                let proc = proc_effect.expect("a procedure was chosen");
                self.cards[target.0 as usize].material_cards.clear();
                if self.effects[proc.0 as usize].operation != 0 {
                    self.core.proc_params = self.forced_material_params(target);
                    self.core.selection.forced_summon_minc = 0;
                    self.core.selection.forced_summon_maxc = 0;
                    self.events
                        .sub_solving_event
                        .push(crate::chain::TEvent::default());
                    self.proc.emplace(Unit::ExecuteOperation {
                        effect: proc,
                        player: sumplayer,
                    });
                }
                self.effect_dec_count(proc, sumplayer);
                Flow::Next
            }
            SpSummonRuleStep::Materials => {
                self.core.selection.must_use_mats = None;
                self.core.selection.only_use_mats = None;
                let proc = proc_effect.expect("a procedure was chosen");
                let d = &self.effects[proc.0 as usize];
                let (mut targetplayer, mut positions) = (sumplayer, c::POS_FACEUP as u32);
                if d.flag[0] & crate::effect_logic::flag::SPSUM_PARAM != 0 {
                    positions = u32::from(d.s_range);
                    targetplayer = if d.o_range == 0 {
                        sumplayer
                    } else {
                        1 - sumplayer
                    };
                }
                if positions == 0 {
                    positions = c::POS_FACEUP_ATTACK as u32;
                }
                let retval = self.effect_get_values(proc, Some(target), &[]);
                let sumtype =
                    (retval.first().map_or(0, |&v| v as u32) & 0x0f00_ffff) | SUMMON_TYPE_SPECIAL;
                let zone = retval.get(1).map_or(0xff, |&v| v as u32);
                {
                    let k = &mut self.cards[target.0 as usize];
                    k.summon_type = sumtype;
                    k.summon_location = k.location;
                    k.summon_pzone = k.pzone;
                    k.summon_sequence = k.sequence;
                }
                self.card_enable_field_effect(target, false);
                for eff in self.filter_player_effect(sumplayer, c::EFFECT_FORCE_SPSUMMON_POSITION) {
                    let ftarget = self.effects[eff.0 as usize].target;
                    if ftarget != 0 {
                        let args = [
                            CArg::Effect(Some(eff)),
                            CArg::Card(target),
                            CArg::Int(i64::from(sumplayer)),
                            CArg::Int(i64::from(sumtype)),
                            CArg::Int(i64::from(positions)),
                            CArg::Int(i64::from(targetplayer)),
                            CArg::Effect(Some(proc)),
                        ];
                        if !self.check_condition_args(ftarget, &args) {
                            continue;
                        }
                    }
                    positions &= self.effect_get_value(eff, None, &[]) as u32;
                }
                self.move_to_field_spsummon(
                    target,
                    sp,
                    Player::from_id(targetplayer).expect("a target player is 0 or 1"),
                    positions,
                    zone,
                    true,
                );
                {
                    let k = &mut self.cards[target.0 as usize];
                    k.reason = c::REASON_SPSUMMON as u32;
                    k.reason_effect = Some(proc);
                    k.reason_player = sp.id();
                    k.summon_player = Some(sp);
                }
                if self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    self.set_spsummon_counter(sumplayer, true, false);
                    self.check_card_counter(target, 3, sumplayer);
                }
                if self.field.is_flag(c::DUEL_SPSUMMON_ONCE_OLD_NEGATE)
                    && self.cards[target.0 as usize].spsummon_code != 0
                {
                    self.count_spsummon_once(&[target]);
                }
                self.break_effect(true);
                Flow::Next
            }
            SpSummonRuleStep::Shuffle => {
                let proc = proc_effect.expect("a procedure was chosen");
                for p in [Player::One, Player::Two] {
                    if self.core.adjust.shuffle_hand_check[usize::from(p.id())] {
                        self.shuffle_hand(p);
                    }
                }
                for p in [Player::One, Player::Two] {
                    if self.core.adjust.shuffle_deck_check[usize::from(p.id())] {
                        self.shuffle_deck(p);
                    }
                }
                let controller = self.cards[target.0 as usize]
                    .controller
                    .map_or(sumplayer, Player::id);
                self.set_control(target, controller, 0, 0);
                self.core.phase_action = true;
                self.cards[target.0 as usize].reason_effect = Some(proc);
                let procedure = self.own_procedure_ordinal(target, proc);
                let k = &self.cards[target.0 as usize];
                let code = if u64::from(k.position) & c::POS_FACEDOWN == 0 {
                    k.data.code
                } else {
                    0
                };
                emit!(self, |w| {
                    w.u8(c::MSG_SPSUMMONING as u8).u32(code);
                    k.write_info_location_summon(w);
                    w.u32(procedure);
                    k.write_summoner(w);
                });
                Flow::Next
            }
            SpSummonRuleStep::Pay => {
                let proc = proc_effect.expect("a procedure was chosen");
                let matreason = self.procedure_material_reason(proc);
                let mats = self.cards[target.0 as usize].material_cards.clone();
                for &m in &mats {
                    self.raise_single_event(
                        m,
                        None,
                        c::EVENT_BE_PRE_MATERIAL as u32,
                        Some(proc),
                        matreason,
                        sumplayer,
                        sumplayer,
                        0,
                    );
                }
                self.raise_event_cards(
                    Some(mats),
                    c::EVENT_BE_PRE_MATERIAL as u32,
                    Some(proc),
                    matreason,
                    sumplayer,
                    sumplayer,
                    0,
                );
                self.process_single_event();
                self.process_instant_event();
                Flow::Next
            }
            SpSummonRuleStep::Window => {
                if self.core.chains.current_chain.is_empty()
                    && self
                        .card_is_affected_by_effect(target, t(c::EFFECT_CANNOT_DISABLE_SPSUMMON))
                        .is_none()
                {
                    Flow::goto(SpSummonRuleStep::Summoning)
                } else {
                    Flow::goto(SpSummonRuleStep::Oath)
                }
            }
            SpSummonRuleStep::Summoning => {
                let proc = proc_effect.expect("a procedure was chosen");
                let k = &mut self.cards[target.0 as usize];
                k.status |= c::STATUS_SUMMONING as u32;
                k.status &= !(c::STATUS_SUMMON_DISABLED as u32);
                self.raise_event(
                    Some(target),
                    c::EVENT_SPSUMMON as u32,
                    Some(proc),
                    0,
                    sumplayer,
                    sumplayer,
                    0,
                );
                self.process_instant_event();
                self.proc.emplace(Unit::PointEvent {
                    skip_trigger: true,
                    skip_freechain: true,
                    skip_new: true,
                });
                Flow::Next
            }
            SpSummonRuleStep::Negated => {
                let proc = proc_effect.expect("a procedure was chosen");
                if self.cards[target.0 as usize].status & c::STATUS_SUMMONING as u32 != 0 {
                    return Flow::goto(SpSummonRuleStep::Oath);
                }
                // negated (`Duel.NegateSummon`)
                for e in self.core.summoning.spsummon_cost_effects.clone() {
                    self.remove_oath_effect(e);
                }
                if !self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    self.remove_oath_effect(proc);
                    self.dec_oath_procedure_count(proc, sp.id());
                }
                if u64::from(self.cards[target.0 as usize].location) == c::LOCATION_MZONE {
                    self.send_to_grave(vec![target], c::REASON_RULE as u32, Some(sp), Some(sp));
                }
                self.adjust_instant();
                self.proc.emplace(Unit::PointEvent {
                    skip_trigger: false,
                    skip_freechain: false,
                    skip_new: false,
                });
                Flow::Done
            }
            SpSummonRuleStep::Oath => {
                let proc = proc_effect.expect("a procedure was chosen");
                self.release_oath_relation(proc);
                for e in std::mem::take(&mut self.core.summoning.spsummon_cost_effects) {
                    self.release_oath_relation(e);
                }
                let k = &mut self.cards[target.0 as usize];
                k.status &= !(c::STATUS_SUMMONING as u32);
                k.status |= (c::STATUS_PROC_COMPLETE | c::STATUS_SPSUMMON_TURN) as u32;
                self.card_enable_field_effect(target, true);
                if self.cards[target.0 as usize].status & c::STATUS_DISABLED as u32 != 0 {
                    self.card_reset(target, c::RESET_DISABLE as u32, c::RESET_EVENT as u32);
                }
                Flow::Next
            }
            SpSummonRuleStep::Summoned => {
                let proc = proc_effect.expect("a procedure was chosen");
                emit!(self, |w| {
                    w.u8(c::MSG_SPSUMMONED as u8);
                });
                self.adjust_instant();
                let matreason = self.procedure_material_reason(proc);
                let mats = self.cards[target.0 as usize].material_cards.clone();
                for &m in &mats {
                    self.raise_single_event(
                        m,
                        None,
                        c::EVENT_BE_MATERIAL as u32,
                        Some(proc),
                        matreason,
                        sumplayer,
                        sumplayer,
                        0,
                    );
                }
                self.raise_event_cards(
                    Some(mats),
                    c::EVENT_BE_MATERIAL as u32,
                    Some(proc),
                    matreason,
                    sumplayer,
                    sumplayer,
                    0,
                );
                self.process_single_event();
                self.process_instant_event();
                Flow::Next
            }
            SpSummonRuleStep::Counter => {
                let proc = proc_effect.expect("a procedure was chosen");
                if !self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    self.set_spsummon_counter(sumplayer, true, false);
                    self.check_card_counter(target, 3, sumplayer);
                }
                if !self.field.is_flag(c::DUEL_SPSUMMON_ONCE_OLD_NEGATE)
                    && self.cards[target.0 as usize].spsummon_code != 0
                {
                    self.count_spsummon_once(&[target]);
                }
                self.raise_single_event(
                    target,
                    None,
                    c::EVENT_SPSUMMON_SUCCESS as u32,
                    Some(proc),
                    0,
                    sumplayer,
                    sumplayer,
                    0,
                );
                self.process_single_event();
                self.raise_event(
                    Some(target),
                    c::EVENT_SPSUMMON_SUCCESS as u32,
                    Some(proc),
                    0,
                    sumplayer,
                    sumplayer,
                    0,
                );
                self.process_instant_event();
                if self.core.chains.current_chain.is_empty() {
                    self.adjust_all();
                    self.core.hint_timing[usize::from(sumplayer)] |= timing::SPSUMMON;
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                }
                Flow::Done
            }
            SpSummonRuleStep::GroupBegin => {
                let proc = proc_effect.expect("a procedure was chosen");
                let g = self.new_proc_group();
                *group = Some(g);
                if self.effects[proc.0 as usize].operation != 0 {
                    self.events
                        .sub_solving_event
                        .push(crate::chain::TEvent::default());
                    self.core.proc_params = vec![
                        super::ProcParam::Card(target),
                        super::ProcParam::Group(Some(g)),
                        super::ProcParam::Bool(is_mid_chain),
                    ];
                    self.proc.emplace(Unit::ExecuteOperation {
                        effect: proc,
                        player: sumplayer,
                    });
                }
                self.effect_dec_count(proc, sumplayer);
                Flow::Next
            }
            SpSummonRuleStep::GroupLoop => {
                let g = group.expect("the group was created at step 20");
                for pcard in self.groups[g.0 as usize].container.clone() {
                    let k = &self.cards[pcard.0 as usize];
                    let bad = u64::from(k.data.card_type) & c::TYPE_MONSTER == 0
                        || u64::from(k.location) == c::LOCATION_MZONE
                        || self.check_unique_onfield(
                            pcard,
                            sumplayer,
                            c::LOCATION_MZONE as u32,
                            None,
                        )
                        || self
                            .card_is_affected_by_effect(pcard, t(c::EFFECT_CANNOT_SPECIAL_SUMMON))
                            .is_some();
                    if bad {
                        self.groups[g.0 as usize].container.retain(|&x| x != pcard);
                        continue;
                    }
                    self.run_spsummon_cost_operations(pcard, sumplayer);
                }
                Flow::Next
            }
            SpSummonRuleStep::GroupCheck => {
                let g = group.expect("the group was created at step 20");
                if self.groups[g.0 as usize].container.is_empty() {
                    return Flow::Done;
                }
                self.core.phase_action = true;
                *it = 0;
                Flow::Next
            }
            SpSummonRuleStep::GroupCost => {
                let proc = proc_effect.expect("a procedure was chosen");
                let g = group.expect("the group was created at step 20");
                let container = self.groups[g.0 as usize].container.clone();
                let pcard = container[*it];
                self.card_enable_field_effect(pcard, false);
                {
                    let k = &mut self.cards[pcard.0 as usize];
                    k.reason = c::REASON_SPSUMMON as u32;
                    k.reason_effect = Some(proc);
                    k.reason_player = sp.id();
                    k.summon_player = Some(sp);
                }
                let sumtype = (self.effect_get_value(proc, Some(pcard), &[]) as u32 & 0xff00_ffff)
                    | SUMMON_TYPE_SPECIAL;
                {
                    let k = &mut self.cards[pcard.0 as usize];
                    k.summon_type = sumtype;
                    k.summon_location = k.location;
                    k.summon_pzone = k.pzone;
                    k.summon_sequence = k.sequence;
                }
                let mut positions = c::POS_FACEUP as u32;
                for eff in self.filter_player_effect(sumplayer, c::EFFECT_FORCE_SPSUMMON_POSITION) {
                    let ftarget = self.effects[eff.0 as usize].target;
                    if ftarget != 0 {
                        let args = [
                            CArg::Effect(Some(eff)),
                            CArg::Card(pcard),
                            CArg::Int(i64::from(sumplayer)),
                            CArg::Int(i64::from(sumtype)),
                            CArg::Int(i64::from(positions)),
                            CArg::Int(i64::from(sumplayer)),
                            CArg::Effect(Some(proc)),
                        ];
                        if !self.check_condition_args(ftarget, &args) {
                            continue;
                        }
                    }
                    positions &= self.effect_get_value(eff, None, &[]) as u32;
                }
                if self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    self.check_card_counter(pcard, 3, sumplayer);
                }
                let mut zone = 0xffu32;
                let (mut ct1, flag1) = self.tofield_count(
                    Some(pcard),
                    sumplayer,
                    MZONE,
                    sumplayer,
                    crate::zones::LOCATION_REASON_TOFIELD,
                    zone,
                );
                let (mut ct2, flag2) =
                    self.spsummonable_count_fromex(pcard, sumplayer, sumplayer, zone);
                for &x in &container[*it..] {
                    if u64::from(self.cards[x.0 as usize].location) != c::LOCATION_EXTRA {
                        ct1 -= 1;
                    } else {
                        ct2 -= 1;
                    }
                }
                if u64::from(self.cards[pcard.0 as usize].location) != c::LOCATION_EXTRA {
                    if ct2 == 0 {
                        zone = flag2;
                    }
                } else if ct1 == 0 {
                    zone = flag1;
                }
                self.move_to_field_spsummon(pcard, sp, sp, positions, zone, true);
                Flow::Next
            }
            SpSummonRuleStep::GroupNext => {
                let g = group.expect("the group was created at step 20");
                let pcard = self.groups[g.0 as usize].container[*it];
                *it += 1;
                let k = &self.cards[pcard.0 as usize];
                let code = if u64::from(k.position) & c::POS_FACEDOWN == 0 {
                    k.data.code
                } else {
                    0
                };
                emit!(self, |w| {
                    w.u8(c::MSG_SPSUMMONING as u8).u32(code);
                    k.write_info_location_summon(w);
                    w.u32(0);
                    k.write_summoner(w);
                });
                let controller = self.cards[pcard.0 as usize]
                    .controller
                    .map_or(sumplayer, Player::id);
                self.set_control(pcard, controller, 0, 0);
                self.cards[pcard.0 as usize].status |= c::STATUS_SPSUMMON_STEP as u32;
                if *it != self.groups[g.0 as usize].container.len() {
                    return Flow::goto(SpSummonRuleStep::GroupCost);
                }
                Flow::Next
            }
            SpSummonRuleStep::GroupPick => {
                let proc = proc_effect.expect("a procedure was chosen");
                let g = group.expect("the group was created at step 20");
                let container = self.groups[g.0 as usize].container.clone();
                if self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    self.set_spsummon_counter(sumplayer, true, false);
                }
                if self.field.is_flag(c::DUEL_SPSUMMON_ONCE_OLD_NEGATE) {
                    self.count_spsummon_once_codes(sumplayer, &container);
                }
                if self.core.chains.current_chain.is_empty() {
                    let mut cset = Vec::new();
                    for &pcard in &container {
                        let k = &mut self.cards[pcard.0 as usize];
                        k.status |= c::STATUS_SUMMONING as u32;
                        k.status &= !(c::STATUS_SPSUMMON_STEP as u32);
                        if self
                            .card_is_affected_by_effect(pcard, t(c::EFFECT_CANNOT_DISABLE_SPSUMMON))
                            .is_none()
                        {
                            cset.push(pcard);
                        }
                    }
                    if !cset.is_empty() {
                        self.raise_event_cards(
                            Some(cset),
                            c::EVENT_SPSUMMON as u32,
                            Some(proc),
                            0,
                            sumplayer,
                            sumplayer,
                            0,
                        );
                        self.process_instant_event();
                        self.proc.emplace(Unit::PointEvent {
                            skip_trigger: true,
                            skip_freechain: true,
                            skip_new: true,
                        });
                    }
                    Flow::Next
                } else {
                    for &pcard in &container {
                        self.cards[pcard.0 as usize].status &= !(c::STATUS_SPSUMMON_STEP as u32);
                    }
                    Flow::goto(SpSummonRuleStep::GroupApply)
                }
            }
            SpSummonRuleStep::GroupRun => {
                let proc = proc_effect.expect("a procedure was chosen");
                let g = group.expect("the group was created at step 20");
                let mut cset = Vec::new();
                for pcard in self.groups[g.0 as usize].container.clone() {
                    if self.cards[pcard.0 as usize].status & c::STATUS_SUMMONING as u32 == 0 {
                        self.groups[g.0 as usize].container.retain(|&x| x != pcard);
                        if u64::from(self.cards[pcard.0 as usize].location) == c::LOCATION_MZONE {
                            cset.push(pcard);
                        }
                    }
                }
                if !cset.is_empty() {
                    self.send_to_grave(cset, c::REASON_RULE as u32, Some(sp), Some(sp));
                    self.adjust_instant();
                }
                if self.groups[g.0 as usize].container.is_empty() {
                    if !self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                        self.remove_oath_effect(proc);
                        self.dec_oath_procedure_count(proc, sumplayer);
                    }
                    for e in self.core.summoning.spsummon_cost_effects.clone() {
                        self.remove_oath_effect(e);
                    }
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                    return Flow::Done;
                }
                Flow::Next
            }
            SpSummonRuleStep::GroupApply => {
                let proc = proc_effect.expect("a procedure was chosen");
                let g = group.expect("the group was created at step 20");
                self.release_oath_relation(proc);
                for e in std::mem::take(&mut self.core.summoning.spsummon_cost_effects) {
                    self.release_oath_relation(e);
                }
                for pcard in self.groups[g.0 as usize].container.clone() {
                    let k = &mut self.cards[pcard.0 as usize];
                    k.status &= !(c::STATUS_SUMMONING as u32);
                    k.status |= c::STATUS_SPSUMMON_TURN as u32;
                    self.card_enable_field_effect(pcard, true);
                    if self.cards[pcard.0 as usize].status & c::STATUS_DISABLED as u32 != 0 {
                        self.card_reset(pcard, c::RESET_DISABLE as u32, c::RESET_EVENT as u32);
                    }
                }
                Flow::Next
            }
            SpSummonRuleStep::GroupFinish => {
                let proc = proc_effect.expect("a procedure was chosen");
                let g = group.expect("the group was created at step 20");
                let container = self.groups[g.0 as usize].container.clone();
                emit!(self, |w| {
                    w.u8(c::MSG_SPSUMMONED as u8);
                });
                if !self.field.is_flag(c::DUEL_CANNOT_SUMMON_OATH_OLD) {
                    self.set_spsummon_counter(sumplayer, true, false);
                    for &pcard in &container {
                        self.check_card_counter(pcard, 3, sumplayer);
                    }
                }
                if !self.field.is_flag(c::DUEL_SPSUMMON_ONCE_OLD_NEGATE) {
                    self.count_spsummon_once_codes(sumplayer, &container);
                }
                for &pcard in &container {
                    let k = &self.cards[pcard.0 as usize];
                    let (re, rp, sp2) = (k.reason_effect, k.reason_player, k.summon_player);
                    self.raise_single_event(
                        pcard,
                        None,
                        c::EVENT_SPSUMMON_SUCCESS as u32,
                        re,
                        0,
                        rp,
                        sp2.map_or(PLAYER_NONE, Player::id),
                        0,
                    );
                }
                self.process_single_event();
                self.raise_event_cards(
                    Some(container),
                    c::EVENT_SPSUMMON_SUCCESS as u32,
                    Some(proc),
                    0,
                    sumplayer,
                    sumplayer,
                    0,
                );
                self.process_instant_event();
                if self.core.chains.current_chain.is_empty() {
                    self.adjust_all();
                    self.core.hint_timing[usize::from(sumplayer)] |= timing::SPSUMMON;
                    self.proc.emplace(Unit::PointEvent {
                        skip_trigger: false,
                        skip_freechain: false,
                        skip_new: false,
                    });
                }
                Flow::Done
            }
            SpSummonRuleStep::Finish => Flow::Next,
        }
    }

    /// `++core.summoning.spsummon_once_map[player][code]` once per distinct `spsummon_code` among the cards.
    fn count_spsummon_once_codes(&mut self, player: u8, cards: &[CardId]) {
        let mut codes: Vec<u32> = cards
            .iter()
            .map(|&x| self.cards[x.0 as usize].spsummon_code)
            .filter(|&k| k != 0)
            .collect();
        codes.sort_unstable();
        codes.dedup();
        for code in codes {
            *self.core.summoning.spsummon_once_map[usize::from(player)]
                .entry(code)
                .or_insert(0) += 1;
        }
    }

    /// A writable group a procedure's operation fills (`pduel->new_group()`).
    fn new_proc_group(&mut self) -> GroupId {
        self.groups.push(crate::script::GroupData::new(Vec::new()));
        let id = GroupId(u32::try_from(self.groups.len() - 1).expect("group count fits u32"));
        let handle =
            self.lua_mut()
                .register_object(crate::script::lua::ObjKind::Group, id.0, false);
        self.groups[id.0 as usize].lua = handle;
        id
    }

    /// Upstream: `card::filter_spsummon_procedure_g`.
    pub(crate) fn card_filter_spsummon_procedure_g(
        &mut self,
        card: CardId,
        player: u8,
    ) -> Vec<EffectId> {
        let mut out = Vec::new();
        for e in self.cards[card.0 as usize]
            .effects
            .field
            .range(t(c::EFFECT_SPSUMMON_PROC_G))
        {
            if !self.effect_is_available(e) || !self.effect_check_count_limit(e, player) {
                continue;
            }
            let controller = self.cards[card.0 as usize]
                .controller
                .map_or(PLAYER_NONE, Player::id);
            if controller != player
                && self.effects[e.0 as usize].flag[0] & crate::chain::eflag::BOTH_SIDE == 0
            {
                continue;
            }
            let (oreason, op) = (self.core.reason_effect, self.core.reason_player);
            self.core.reason_effect = Some(e);
            self.core.reason_player = controller;
            let condition = self.effects[e.0 as usize].condition;
            if self.check_condition_args(condition, &[CArg::Effect(Some(e)), CArg::Card(card)]) {
                out.push(e);
            }
            self.core.reason_effect = oreason;
            self.core.reason_player = op;
        }
        out
    }

    /// The `EFFECT_SPSUMMON_PROC_G` effects of `summon_type` whose condition holds for `sumplayer`; with
    /// `first_only` the search stops at the first one (`Duel.IsPlayerCanProcedureSummonGroup`).
    pub(crate) fn procedure_group_candidates(
        &mut self,
        sumplayer: u8,
        summon_type: u32,
        first_only: bool,
    ) -> Vec<EffectId> {
        let mut found = Vec::new();
        let procs: Vec<EffectId> = self.filter_field_effect(c::EFFECT_SPSUMMON_PROC_G);
        for peff in procs {
            if self.effect_get_value(peff, None, &[]) as u32 != summon_type {
                continue;
            }
            let Some(pcard) = self.effect_get_handler(peff) else {
                continue;
            };
            let controller = self.cards[pcard.0 as usize]
                .controller
                .map_or(PLAYER_NONE, Player::id);
            if controller != sumplayer
                && self.effects[peff.0 as usize].flag[0] & crate::chain::eflag::BOTH_SIDE == 0
            {
                continue;
            }
            let (oreason, op) = (self.core.reason_effect, self.core.reason_player);
            self.core.reason_effect = Some(peff);
            self.core.reason_player = controller;
            let condition = self.effects[peff.0 as usize].condition;
            let args = [
                CArg::Effect(Some(peff)),
                CArg::Card(pcard),
                CArg::Bool(true),
                CArg::Effect(oreason),
                CArg::Int(i64::from(sumplayer)),
            ];
            let ok = self.check_condition_args(condition, &args);
            self.core.reason_effect = oreason;
            self.core.reason_player = op;
            if ok {
                found.push(peff);
                if first_only {
                    break;
                }
            }
        }
        found
    }

    /// Upstream: `field::process(Processors::SpSummonRuleGroup&)`.
    pub(super) fn sp_summon_rule_group(
        &mut self,
        sumplayer: u8,
        summon_type: u32,
        state: SpSummonRuleGroupStep,
    ) -> Flow {
        match state {
            SpSummonRuleGroupStep::Choose => {
                let found = self.procedure_group_candidates(sumplayer, summon_type, false);
                self.core.selection.select_options = found
                    .iter()
                    .map(|&e| self.effects[e.0 as usize].description)
                    .collect();
                self.core.selection.select_effects = found;
                if self.core.selection.select_options.is_empty() {
                    return Flow::Done;
                }
                if self.core.selection.select_options.len() == 1 {
                    self.set_returns_i32(0);
                } else {
                    self.proc.emplace(Unit::SelectOption {
                        player: Player::from_id(sumplayer).expect("a summoning player is 0 or 1"),
                    });
                }
                Flow::Next
            }
            SpSummonRuleGroupStep::Run => {
                let choice = usize::try_from(self.returns_i32()).unwrap_or(usize::MAX);
                let peffect = *self
                    .core
                    .selection
                    .select_effects
                    .get(choice)
                    .expect("the selected option names a procedure");
                let handler = self
                    .effect_get_handler(peffect)
                    .expect("a procedure has a handler");
                self.proc.emplace_at(
                    Unit::SpSummonRule {
                        sumplayer,
                        target: handler,
                        summon_type,
                        proc_effect: Some(peffect),
                        is_mid_chain: true,
                        group: None,
                        it: 0,
                    },
                    20,
                );
                Flow::Done
            }
            SpSummonRuleGroupStep::Finish => Flow::Done,
        }
    }

    /// The parameters after the event ones for a procedure's target/operation: `(card, must_use_mats, only_use_mats[, minc, maxc])`.
    fn forced_material_params(&self, target: CardId) -> Vec<super::ProcParam> {
        let mut v = vec![
            super::ProcParam::Card(target),
            super::ProcParam::Group(self.core.selection.must_use_mats),
            super::ProcParam::Group(self.core.selection.only_use_mats),
        ];
        if self.core.selection.forced_summon_minc != 0 {
            v.push(super::ProcParam::Int(i64::from(
                self.core.selection.forced_summon_minc,
            )));
            v.push(super::ProcParam::Int(i64::from(
                self.core.selection.forced_summon_maxc,
            )));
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
